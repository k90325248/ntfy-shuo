//! The desktop shell of Ntfy Shuo: its window and the commands the pages call. What needs no
//! window is in `crates/core`.

mod backend;
mod commands;
mod error;
mod notifications;
mod presence;
mod releases;
mod secrets;
mod texts;
mod updates;

use std::sync::Arc;

use ntfy_shuo_core::notifications::Activation;
use tauri::Manager;
use tauri_plugin_deep_link::DeepLinkExt;
use tokio::sync::mpsc;

/// Prints what the app has to say to the terminal it was started from.
struct TerminalLog;

impl log::Log for TerminalLog {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        // The app's own messages; its dependencies only when something is wrong.
        metadata.level() <= log::Level::Warn || metadata.target().starts_with("ntfy_shuo")
    }

    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            eprintln!(
                "{:5} {}: {}",
                record.level(),
                record.target(),
                record.args()
            );
        }
    }

    fn flush(&self) {}
}

/// Whether the window may go to an address: only to the app's own pages. Everything else a page
/// might be made to open (a link in a message, above all) is refused here and opened in the
/// browser instead, by the command for that.
fn is_app_page(url: &tauri::Url) -> bool {
    match url.scheme() {
        // The pages as a release build serves them: tauri://localhost on macOS,
        // http://tauri.localhost on Windows.
        "tauri" => true,
        "http" | "https" => match url.host_str() {
            Some("tauri.localhost") => true,
            // The development server (build.devUrl in tauri.conf.json).
            Some("localhost") => cfg!(debug_assertions),
            _ => false,
        },
        _ => false,
    }
}

/// Whether a copy of the app was started to hand over a link, going by its arguments: the
/// program's own name, then the link.
fn carries_a_link(arguments: &[String]) -> bool {
    let scheme = format!("{}:", notifications::SCHEME);
    arguments
        .iter()
        .skip(1)
        .any(|argument| argument.starts_with(&scheme))
}

/// What the running app does when it is started a second time. A link the second copy carried
/// has been passed on already; without one it was the user who started the app again, and the
/// window is what they are after.
#[cfg_attr(not(all(windows, not(debug_assertions))), allow(dead_code))]
fn started_again(app: &tauri::AppHandle, arguments: &[String]) {
    if !carries_a_link(arguments) {
        presence::show_main_window(app);
    }
}

/// `--self-check` prints what this build is and exits without opening a window: for checking that
/// a build starts on a machine nobody is sitting at (scripts/release/check-macos.sh).
pub fn self_check() {
    let report = serde_json::json!({
        "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        // Whether the system would show this copy's notifications.
        "notifications": notifications::permission_now(),
    });
    println!("{report:#}");
}

pub fn run() {
    if log::set_logger(&TerminalLog).is_ok() {
        log::set_max_level(if cfg!(debug_assertions) {
            log::LevelFilter::Debug
        } else {
            log::LevelFilter::Info
        });
    }
    // macOS reports the press on a notification that started the app only to an app that was
    // listening before it finished launching, which is long before there is anything to act on
    // the press with. So the listening starts here, and what is heard waits in a queue.
    let (presses, mut waiting) = mpsc::unbounded_channel::<Activation>();
    let heard = presses.clone();
    ntfy_shuo_notify::listen(move |pressed| {
        match Activation::parse(&pressed.tag, &pressed.action) {
            Some(activation) => {
                let _ = heard.send(activation);
            }
            None => log::warn!("a press on a notification the app does not know was ignored"),
        }
    });

    let builder = tauri::Builder::default();
    // Before every other plugin, as it asks. Windows opens a link of the app's by starting the app
    // again with the link as its argument: this makes that second copy hand the link to the one
    // that is running and leave before it shows a window. A development build is left out, or it
    // would hand itself over to the installed app.
    #[cfg(all(windows, not(debug_assertions)))]
    let builder = builder.plugin(tauri_plugin_single_instance::init(
        |app, arguments, _directory| started_again(app, &arguments),
    ));
    builder
        .plugin(
            tauri::plugin::Builder::<tauri::Wry>::new("navigation-guard")
                .on_navigation(|_, url| {
                    let allowed = is_app_page(url);
                    if !allowed {
                        log::warn!("the window was kept from leaving the app");
                    }
                    allowed
                })
                .build(),
        )
        // Links are opened by the `open_link` command, which checks them first, and not by the
        // plugin's own handling of clicks.
        .plugin(
            tauri_plugin_opener::Builder::new()
                .open_js_links_on_click(false)
                .build(),
        )
        .plugin(tauri_plugin_clipboard_manager::init())
        // The pages are given no permission to use these two: links are read here only, and
        // starting at login is set through the app's own commands.
        .plugin(tauri_plugin_deep_link::init())
        .plugin(autostart_plugin())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .on_window_event(presence::on_window_event)
        .setup(move |app| {
            let state = backend::Backend::start(app.handle());
            if let Ok(backend) = state.backend() {
                // A link is only read if it carries the code of the app's own notifications:
                // any program and any web page can open a link of the app's scheme.
                let (reader, links) = (Arc::clone(backend), presses.clone());
                let read = move |urls: Vec<tauri::Url>| {
                    for url in urls {
                        match reader.notifier.read_link(url.as_str()) {
                            Some(activation) => {
                                let _ = links.send(activation);
                            }
                            None => log::warn!("a link the app did not issue was ignored"),
                        }
                    }
                };
                // The link the app was started with, or one that came before this listens.
                if let Ok(Some(urls)) = app.deep_link().get_current() {
                    read(urls);
                }
                app.deep_link().on_open_url(move |event| read(event.urls()));

                let (backend, handle) = (Arc::clone(backend), app.handle().clone());
                tauri::async_runtime::spawn(async move {
                    while let Some(activation) = waiting.recv().await {
                        // From the system or from a link, on either platform. It names the app's
                        // own numbers only, never what a message says.
                        log::info!("a press on a notification asks for {activation:?}");
                        // Each on its own: a button's request may take its time.
                        let (backend, handle) = (Arc::clone(&backend), handle.clone());
                        tauri::async_runtime::spawn(async move {
                            backend.activate(&handle, activation).await;
                        });
                    }
                });
            }
            app.manage(state);
            updates::start(app.handle());
            releases::start(app.handle());
            // Started by the system, the app keeps to the background; but not when it is starting
            // again because the user had it updated.
            let in_background = presence::started_at_login(std::env::args())
                && !updates::restarted_after_update(app.handle());
            presence::start(app, in_background);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::desktop_platform,
            commands::startup,
            commands::onboarding_finish,
            commands::gaps,
            presence::autostart,
            presence::autostart_set,
            updates::update_status,
            updates::update_check,
            updates::update_install,
            releases::release_history,
            commands::sources,
            commands::server_add,
            commands::server_sign_in,
            commands::server_remove,
            commands::subscription_add,
            commands::subscription_remove,
            commands::subscription_clear,
            commands::messages,
            commands::message,
            commands::messages_set_read,
            commands::messages_mark_all_read,
            commands::message_set_starred,
            commands::messages_delete,
            commands::settings,
            commands::settings_set,
            commands::attachment_state,
            commands::attachment_download,
            commands::attachment_bytes,
            commands::attachment_open,
            commands::open_link,
            commands::copy_text,
            commands::message_action,
            commands::external_image,
            commands::reconnect,
            commands::notification_permission,
            commands::notification_allow,
            commands::notification_test,
            commands::notification_settings_open,
            commands::open_request_take,
        ])
        .build(tauri::generate_context!())
        .expect("cannot start Ntfy Shuo")
        .run(|app, event| presence::on_run_event(app, &event));
}

/// Starting at login: a LaunchAgent on macOS, the registry's Run key on Windows
/// (docs/requirements.md §9). Either starts the app with a word that keeps its window closed.
fn autostart_plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    let builder = tauri_plugin_autostart::Builder::new()
        .app_name(presence::AUTOSTART_NAME)
        .arg(presence::AUTOSTART_FLAG);
    #[cfg(target_os = "macos")]
    let builder = builder.macos_launcher(tauri_plugin_autostart::MacosLauncher::LaunchAgent);
    builder.build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_start_is_told_from_a_link_being_handed_over() {
        let started = |arguments: &[&str]| {
            carries_a_link(&arguments.iter().map(|&a| a.to_owned()).collect::<Vec<_>>())
        };
        assert!(started(&[
            r"C:\Program Files\Ntfy Shuo\ntfy-shuo.exe",
            "ntfyshuo://notification/code/m7/open"
        ]));
        assert!(!started(&[r"C:\Program Files\Ntfy Shuo\ntfy-shuo.exe"]));
        assert!(!started(&["ntfyshuo-app.exe", "--flag"]));
        assert!(!started(&[]));
    }

    #[test]
    fn the_window_stays_on_the_apps_own_pages() {
        let page = |url: &str| is_app_page(&url.parse().unwrap());
        assert!(page("tauri://localhost/settings"));
        assert!(page("http://tauri.localhost/"));
        assert_eq!(page("http://localhost:3210/"), cfg!(debug_assertions));
        for elsewhere in [
            "https://example.com/",
            "http://tauri.localhost.example.com/",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,hello",
        ] {
            assert!(!page(elsewhere), "{elsewhere}");
        }
    }
}
