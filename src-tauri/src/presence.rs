//! The app while its window is closed (docs/requirements.md §3.2, §3.9): the icon in the menu
//! bar (macOS) or the tray (Windows), which says how the connections are doing and how much is
//! unread; the window, which comes and goes while the app keeps running; and starting with the
//! system.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
#[cfg(target_os = "macos")]
use std::time::Instant;

use ntfy_shuo_core::engine::ConnectionState;
use serde::Serialize;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, RunEvent, Wry};
use tauri_plugin_autostart::ManagerExt;

use crate::backend::{AppState, Backend};
use crate::error::{CommandError, CommandResult};
use crate::notifications::OpenRequest;
use crate::texts::{self, Texts};

pub const MAIN_WINDOW: &str = "main";

/// What the system starts the app with at login. The app then stays in the background.
pub const AUTOSTART_FLAG: &str = "--autostart";

/// The name the app is registered under to start at login: the file of the LaunchAgent on macOS,
/// the value in the registry's Run key on Windows.
pub const AUTOSTART_NAME: &str = "Ntfy Shuo";

/// How long the icon waits after something changed before it is drawn again: changes come in
/// bursts, and one drawing serves them all.
const SETTLE: Duration = Duration::from_millis(150);

/// How often the icon is brought up to date whether or not anything is known to have changed.
const RECHECK: Duration = Duration::from_secs(60);

/// macOS says "resized" twice while a window leaves the full screen: at once, and when it is done
/// (about 0.6 s later). Only one that comes at least this long after the start is the second.
#[cfg(target_os = "macos")]
const FULL_SCREEN_EXIT_AT_LEAST: Duration = Duration::from_millis(200);

/// How long the window may take to leave the full screen before it is put away regardless.
#[cfg(target_os = "macos")]
const FULL_SCREEN_EXIT_LIMIT: Duration = Duration::from_secs(3);

/// How the connections are doing, all of them taken together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Link {
    /// Nothing to connect to.
    #[default]
    Idle,
    /// There are topics, and none that can be read.
    TopicsRefused,
    Connecting,
    Connected,
    /// Servers are out of reach: this many, which may be all there are.
    Down {
        servers: usize,
        all: bool,
    },
}

impl Link {
    pub fn of<'a>(states: impl IntoIterator<Item = &'a ConnectionState>) -> Self {
        let (mut down, mut connecting, mut connected, mut refused) = (0, 0, 0, 0);
        for state in states {
            match state {
                ConnectionState::Disconnected { .. } => down += 1,
                ConnectionState::Connecting => connecting += 1,
                ConnectionState::Connected => connected += 1,
                ConnectionState::TopicsRefused => refused += 1,
                ConnectionState::Idle => {}
            }
        }
        if down > 0 {
            Self::Down {
                servers: down,
                all: connecting + connected == 0,
            }
        } else if connecting > 0 {
            Self::Connecting
        } else if connected > 0 {
            Self::Connected
        } else if refused > 0 {
            Self::TopicsRefused
        } else {
            Self::Idle
        }
    }
}

/// What the icon has to say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Status {
    pub link: Link,
    /// How many messages are unread.
    pub unread: u64,
}

impl Status {
    fn of(backend: &Backend) -> Self {
        let states = backend.engine.states();
        let unread = match backend.store.counts() {
            Ok(counts) => u64::try_from(counts.unread).unwrap_or(0),
            Err(error) => {
                log::warn!("the unread messages could not be counted: {error}");
                0
            }
        };
        Self {
            link: Link::of(states.iter().map(|(_, state)| state)),
            unread,
        }
    }

    fn is_down(&self) -> bool {
        matches!(self.link, Link::Down { .. })
    }

    /// The connections in a few words.
    fn line(&self, texts: &Texts) -> String {
        match self.link {
            Link::Idle => texts.get(texts::CONNECTION_IDLE),
            Link::TopicsRefused => texts.get(texts::CONNECTION_TOPICS_REFUSED),
            Link::Connecting => texts.get(texts::CONNECTION_CONNECTING),
            Link::Connected => texts.get(texts::CONNECTION_CONNECTED),
            Link::Down { all: true, .. } => texts.get(texts::TRAY_DOWN),
            Link::Down { servers, .. } => {
                texts.fill(texts::TRAY_DOWN_SOME, &[("count", &servers.to_string())])
            }
        }
    }

    /// What the icon says when it is pointed at.
    fn tooltip(&self, texts: &Texts) -> String {
        let mut lines = vec![texts.get(texts::APP_NAME), self.line(texts)];
        if self.unread > 0 {
            lines.push(texts.fill(texts::TRAY_UNREAD, &[("count", &self.unread.to_string())]));
        }
        lines.join("\n")
    }

    /// The number next to the icon in the macOS menu bar, which has room for little.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    fn badge(&self) -> Option<String> {
        match self.unread {
            0 => None,
            unread if unread > 99 => Some("99+".to_owned()),
            unread => Some(unread.to_string()),
        }
    }
}

/// The picture for the macOS menu bar, and whether macOS is to colour it itself. It does that to
/// the usual one, to suit a light or a dark menu bar; the one for a lost connection keeps its own
/// colour, which is what sets it apart.
#[cfg(target_os = "macos")]
fn picture(status: &Status) -> (Image<'static>, bool) {
    if status.is_down() {
        (tauri::include_image!("icons/tray/mac-down.png"), false)
    } else {
        (tauri::include_image!("icons/tray/mac.png"), true)
    }
}

/// The picture for the Windows tray. The tray has no room for a number: a dot says that
/// something is unread.
#[cfg(not(target_os = "macos"))]
fn picture(status: &Status) -> Image<'static> {
    match (status.is_down(), status.unread > 0) {
        (false, false) => tauri::include_image!("icons/tray/win.png"),
        (false, true) => tauri::include_image!("icons/tray/win-unread.png"),
        (true, false) => tauri::include_image!("icons/tray/win-down.png"),
        (true, true) => tauri::include_image!("icons/tray/win-down-unread.png"),
    }
}

/// The app's icon outside its window, and what it last said.
pub struct Presence {
    /// Missing when the system would not take the icon. The window then closes like any other
    /// app's: without the icon there would be no way back to a hidden one.
    icon: Option<(TrayIcon, MenuItem<Wry>)>,
    texts: Texts,
    shown: Mutex<Status>,
    /// Since when the window has been leaving the full screen in order to be put away.
    #[cfg(target_os = "macos")]
    leaving_full_screen: Mutex<Option<Instant>>,
}

impl Presence {
    pub fn new(app: &AppHandle) -> Self {
        let texts = Texts::for_system();
        let icon = match build_icon(app, &texts) {
            Ok(icon) => Some(icon),
            Err(error) => {
                log::error!("the icon could not be put next to the clock: {error}");
                None
            }
        };
        Self {
            icon,
            texts,
            shown: Mutex::new(Status::default()),
            #[cfg(target_os = "macos")]
            leaving_full_screen: Mutex::new(None),
        }
    }

    pub fn has_icon(&self) -> bool {
        self.icon.is_some()
    }

    #[cfg(target_os = "macos")]
    fn leaving_full_screen(&self) -> std::sync::MutexGuard<'_, Option<Instant>> {
        self.leaving_full_screen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Makes the icon say `status`, if it does not already.
    fn show(&self, status: Status) {
        let mut shown = self.shown.lock().unwrap_or_else(PoisonError::into_inner);
        if *shown == status {
            return;
        }
        *shown = status;
        let Some((tray, line)) = &self.icon else {
            return;
        };
        if let Err(error) = draw(tray, &status) {
            log::warn!("the icon could not be changed: {error}");
        }
        let _ = tray.set_tooltip(Some(status.tooltip(&self.texts)));
        let _ = line.set_text(status.line(&self.texts));
    }
}

#[cfg(target_os = "macos")]
fn draw(tray: &TrayIcon, status: &Status) -> tauri::Result<()> {
    let (picture, coloured_by_the_system) = picture(status);
    if coloured_by_the_system {
        tray.set_icon_templated(Some(picture))?;
    } else {
        tray.set_icon(Some(picture))?;
    }
    tray.set_title(status.badge())
}

#[cfg(not(target_os = "macos"))]
fn draw(tray: &TrayIcon, status: &Status) -> tauri::Result<()> {
    tray.set_icon(Some(picture(status)))
}

fn build_icon(app: &AppHandle, texts: &Texts) -> tauri::Result<(TrayIcon, MenuItem<Wry>)> {
    let status = Status::default();
    // The first entry only says how things are: it cannot be chosen.
    let line = MenuItem::with_id(app, "status", status.line(texts), false, None::<&str>)?;
    let open = MenuItem::with_id(app, "open", texts.get(texts::TRAY_OPEN), true, None::<&str>)?;
    let settings = MenuItem::with_id(
        app,
        "settings",
        texts.get(texts::TRAY_SETTINGS),
        true,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "quit", texts.get(texts::TRAY_QUIT), true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &line,
            &PredefinedMenuItem::separator(app)?,
            &open,
            &settings,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;

    let builder = TrayIconBuilder::with_id("main")
        .menu(&menu)
        // A click opens the window; the menu is for the other button (the panel that a click is
        // to open comes with 0.2).
        .show_menu_on_left_click(false)
        .tooltip(status.tooltip(texts))
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show_main_window(app),
            "settings" => open_settings(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });
    #[cfg(target_os = "macos")]
    let builder = builder.icon_templated(picture(&status).0);
    #[cfg(not(target_os = "macos"))]
    let builder = builder.icon(picture(&status));
    Ok((builder.build(app)?, line))
}

/// Brings the window to the front. On macOS the app gets its place in the Dock back with it.
pub fn show_main_window(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    {
        // Asked for while it was on its way out: it stays.
        app.state::<Presence>().leaving_full_screen().take();
        let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    }
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Puts the window away while the app keeps running. On macOS the app leaves the Dock with it:
/// it is in the Dock only while its window is open.
pub fn hide_main_window(app: &AppHandle) {
    let Some(window) = app.get_webview_window(MAIN_WINDOW) else {
        return;
    };
    #[cfg(target_os = "macos")]
    {
        let presence = app.state::<Presence>();
        let mut leaving = presence.leaving_full_screen();
        if leaving.is_some() {
            return;
        }
        // A hidden window that fills the screen would leave an empty screen behind, so it leaves
        // the full screen first. That takes macOS a moment, and a window hidden in the middle of
        // it comes back the size of the screen, its title bar under the menu bar: it is put away
        // once that is over (`on_window_event`), or at the limit.
        if window.is_fullscreen().unwrap_or(false) {
            let since = Instant::now();
            *leaving = Some(since);
            drop(leaving);
            let _ = window.set_fullscreen(false);
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(FULL_SCREEN_EXIT_LIMIT).await;
                let presence = app.state::<Presence>();
                let mut leaving = presence.leaving_full_screen();
                // Still this request: not one that came after the window was shown again.
                if *leaving == Some(since) {
                    *leaving = None;
                    drop(leaving);
                    put_away(&app);
                }
            });
            return;
        }
    }
    #[cfg(not(target_os = "macos"))]
    if window.is_fullscreen().unwrap_or(false) {
        let _ = window.set_fullscreen(false);
    }
    put_away(app);
}

/// Hides the window; on macOS the app leaves the Dock with it.
fn put_away(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let _ = window.hide();
    }
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Accessory);
}

/// Shows the settings, by way of the backend if there is one: it keeps the request until the
/// page asks for it.
fn open_settings(app: &AppHandle) {
    match app.state::<AppState>().backend() {
        Ok(backend) => backend.request_open(app, OpenRequest::Settings),
        Err(_) => show_main_window(app),
    }
}

/// Whether the app was started by the system at login, going by its arguments.
pub fn started_at_login(arguments: impl IntoIterator<Item = String>) -> bool {
    arguments
        .into_iter()
        .skip(1)
        .any(|argument| argument == AUTOSTART_FLAG)
}

/// Sets up the icon and the window as the app starts. Started at login, the app keeps to the
/// background; started by the user, it shows its window.
pub fn start(app: &mut tauri::App, in_background: bool) {
    let presence = Presence::new(app.handle());
    // Without the icon there is nothing to bring a hidden window back with.
    let in_background = in_background && presence.has_icon();
    app.manage(presence);
    if !in_background {
        show_main_window(app.handle());
    }
    // Before the app has finished starting, so that it never shows in the Dock.
    #[cfg(target_os = "macos")]
    if in_background {
        app.set_activation_policy(tauri::ActivationPolicy::Accessory);
    }

    let handle = app.handle().clone();
    let backend = app.state::<AppState>().backend().ok().map(Arc::clone);
    tauri::async_runtime::spawn(async move {
        let Some(backend) = backend else {
            return;
        };
        loop {
            let status = {
                let backend = Arc::clone(&backend);
                tauri::async_runtime::spawn_blocking(move || Status::of(&backend)).await
            };
            if let Ok(status) = status {
                handle.state::<Presence>().show(status);
            }
            // Until something changes; and now and then anyway, should a change go untold.
            let _ = tokio::time::timeout(RECHECK, backend.changed.notified()).await;
            tokio::time::sleep(SETTLE).await;
        }
    });
}

/// What a window's closing means: the main window is put away and the app keeps receiving.
pub fn on_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    // macOS: the window has left the full screen it was leaving in order to be put away.
    #[cfg(target_os = "macos")]
    if window.label() == MAIN_WINDOW && matches!(event, tauri::WindowEvent::Resized(_)) {
        let app = window.app_handle();
        let presence = app.state::<Presence>();
        let mut leaving = presence.leaving_full_screen();
        if leaving.is_some_and(|since| since.elapsed() >= FULL_SCREEN_EXIT_AT_LEAST) {
            *leaving = None;
            drop(leaving);
            put_away(app);
        }
    }
    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
        let app = window.app_handle();
        if window.label() == MAIN_WINDOW && app.state::<Presence>().has_icon() {
            api.prevent_close();
            hide_main_window(app);
        }
    }
}

/// What the app does about the system's own events.
pub fn on_run_event(app: &AppHandle, event: &RunEvent) {
    match event {
        // macOS: the app was opened again while it runs, from the Finder or the Dock.
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => show_main_window(app),
        // No window is left, and nobody asked the app to quit: it stays, for its icon.
        RunEvent::ExitRequested { api, code, .. }
            if code.is_none() && app.state::<Presence>().has_icon() =>
        {
            api.prevent_exit();
        }
        _ => {}
    }
}

/// Whether the app starts when the user logs in, and whether this copy can be set to.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Autostart {
    enabled: bool,
    /// A development build cannot: the system would start a program that is rebuilt and moved.
    available: bool,
}

fn autostart_failed(error: impl std::fmt::Display) -> CommandError {
    CommandError::new("autostart", error)
}

#[tauri::command]
pub async fn autostart(app: AppHandle) -> CommandResult<Autostart> {
    if cfg!(debug_assertions) {
        return Ok(Autostart {
            enabled: false,
            available: false,
        });
    }
    Ok(Autostart {
        enabled: app.autolaunch().is_enabled().map_err(autostart_failed)?,
        available: true,
    })
}

#[tauri::command]
pub async fn autostart_set(app: AppHandle, enabled: bool) -> CommandResult<Autostart> {
    if cfg!(debug_assertions) {
        return Err(CommandError::new(
            "autostartUnavailable",
            "a development build does not start at login",
        ));
    }
    let launcher = app.autolaunch();
    if enabled {
        launcher.enable().map_err(autostart_failed)?;
    } else if launcher.is_enabled().map_err(autostart_failed)? {
        // Turning it off twice is an error to the system; to the user it is the same as once.
        launcher.disable().map_err(autostart_failed)?;
    }
    Ok(Autostart {
        enabled: launcher.is_enabled().map_err(autostart_failed)?,
        available: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ntfy_shuo_core::engine::ConnectionProblem;

    fn down() -> ConnectionState {
        ConnectionState::Disconnected {
            since: 0,
            problem: ConnectionProblem::Unreachable,
            detail: String::new(),
        }
    }

    #[test]
    fn the_worst_connection_decides_what_the_icon_says() {
        use ConnectionState::{Connected, Connecting, Idle, TopicsRefused};
        assert_eq!(Link::of(&[]), Link::Idle);
        assert_eq!(Link::of(&[Idle, Idle]), Link::Idle);
        assert_eq!(Link::of(&[Idle, Connected]), Link::Connected);
        // Topics that cannot be read are not the same as none, and only matter when nothing else
        // arrives: the list of sources shows which ones they are.
        assert_eq!(Link::of(&[Idle, TopicsRefused]), Link::TopicsRefused);
        assert_eq!(Link::of(&[TopicsRefused, Connected]), Link::Connected);
        assert_eq!(Link::of(&[Connected, Connecting]), Link::Connecting);
        assert_eq!(
            Link::of(&[Connected, down(), Connecting]),
            Link::Down {
                servers: 1,
                all: false
            }
        );
        // A server without topics is not one that could be reached.
        assert_eq!(
            Link::of(&[down(), down(), Idle]),
            Link::Down {
                servers: 2,
                all: true
            }
        );
    }

    #[test]
    fn the_icon_says_it_in_words_too() {
        let texts = Texts::english();
        let status = |link, unread| Status { link, unread };
        assert_eq!(
            status(Link::Connected, 0).tooltip(&texts),
            "Ntfy Shuo\nConnected"
        );
        assert_eq!(
            status(Link::TopicsRefused, 0).tooltip(&texts),
            "Ntfy Shuo\nNo readable topics"
        );
        assert_eq!(
            status(Link::Connected, 3).tooltip(&texts),
            "Ntfy Shuo\nConnected\nUnread: 3"
        );
        let all = Link::Down {
            servers: 2,
            all: true,
        };
        let some = Link::Down {
            servers: 2,
            all: false,
        };
        assert_eq!(status(all, 0).line(&texts), "Disconnected");
        assert_eq!(status(some, 0).line(&texts), "Servers out of reach: 2");
        assert!(status(some, 0).is_down() && !status(Link::Connecting, 0).is_down());
    }

    #[test]
    fn the_menu_bar_gets_a_short_number() {
        let badge = |unread| {
            Status {
                link: Link::Connected,
                unread,
            }
            .badge()
        };
        assert_eq!(badge(0), None);
        assert_eq!(badge(7).as_deref(), Some("7"));
        assert_eq!(badge(99).as_deref(), Some("99"));
        assert_eq!(badge(100).as_deref(), Some("99+"));
    }

    #[test]
    fn a_start_at_login_is_told_by_its_argument() {
        let started =
            |arguments: &[&str]| started_at_login(arguments.iter().map(|&a| a.to_owned()));
        assert!(started(&["ntfy-shuo", "--autostart"]));
        assert!(!started(&["ntfy-shuo"]));
        assert!(
            !started(&["--autostart"]),
            "the program's own name is no argument"
        );
        assert!(!started(&[
            "ntfy-shuo",
            "ntfyshuo://notification/code/m1/open"
        ]));
    }
}
