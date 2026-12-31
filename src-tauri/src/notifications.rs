//! The app's notifications: what is shown when a message arrives, and what a press on one does.
//! What a message looks like is the core's part (`ntfy_shuo_core::notifications`) and showing it
//! each system's (`ntfy_shuo_notify`); this ties the two to the history and the window.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use ntfy_shuo_core::engine::{ConnectionState, CoreEvent};
use ntfy_shuo_core::notifications::{describe, shows_image, Activation, Subject};
use ntfy_shuo_core::store::{Store, StoredMessage};
use ntfy_shuo_notify::{Button, Center, Group, Links, Notice, NotifyError, Permission};
use serde::Serialize;
use tauri::AppHandle;
use tokio::sync::oneshot;

use crate::backend::{emit, Backend, ShellEvent};
use crate::error::CommandError;
use crate::presence::show_main_window;
use crate::texts::{self, Texts};

/// The scheme of the app's own links (plugins.deep-link in tauri.conf.json).
pub const SCHEME: &str = "ntfyshuo";

/// The app's identifier (tauri.conf.json), which is also what Windows knows its notifications by:
/// the installer gives it to the Start menu shortcut.
pub const APP_ID: &str = "com.k90325248.ntfy-shuo";

/// Where the history keeps the code that marks the links the app's notifications open.
const CODE_KEY: &str = "notification_code";

/// How long a notification waits for its message's picture to be fetched. A picture that takes
/// longer comes too late: the message is announced without it.
const IMAGE_WAIT: Duration = Duration::from_secs(5);

/// How long a server may be out of reach before the user is told (docs/requirements.md §3.2).
/// Shorter breaks are an everyday thing, and the icon shows them.
const OUTAGE_NOTICE_AFTER: Duration = Duration::from_secs(5 * 60);

/// How often the wait for that looks at the clock.
const OUTAGE_TICK: Duration = Duration::from_secs(15);

/// Where the history keeps whether the user wants to be told of an outage.
pub const OUTAGE_NOTICE_KEY: &str = "disconnect_notice";

/// What the window is asked to show because of a press on a notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum OpenRequest {
    #[serde(rename_all = "camelCase")]
    Message { message_id: i64 },
    #[serde(rename_all = "camelCase")]
    Subscription { subscription_id: i64 },
    /// The settings, where the servers and their connections are.
    Settings,
    /// The newer version of the app, and the button that installs it.
    Update,
}

/// A server that is out of reach, as the notifications follow it.
struct Outage {
    /// Since when, as the engine says: what tells one outage from the next.
    since: i64,
    /// Whether the user has been told of it.
    told: bool,
}

pub struct Notifier {
    center: Center,
    links: Links,
    texts: Texts,
    /// What the window was asked to show and has not asked about yet.
    open_request: Mutex<Option<OpenRequest>>,
    outages: Mutex<HashMap<i64, Outage>>,
}

/// The installation's code, made the first time it is needed. Without one that could be kept no
/// link is read: the notifications are still shown, and a press on one does nothing.
fn link_code(store: &Store) -> String {
    match store.setting(CODE_KEY) {
        Ok(Some(code)) if !code.is_empty() => return code,
        Ok(_) => {}
        Err(error) => {
            log::error!("the code of the notifications' links could not be read: {error}");
            return String::new();
        }
    }
    let kept = ntfy_shuo_notify::new_code().and_then(|code| {
        store
            .set_setting(CODE_KEY, &code)
            .map(|()| code)
            .map_err(|error| error.to_string())
    });
    kept.unwrap_or_else(|error| {
        log::error!("no code for the notifications' links could be made: {error}");
        String::new()
    })
}

pub fn permission_name(permission: Permission) -> &'static str {
    match permission {
        Permission::Allowed => "allowed",
        Permission::Denied => "denied",
        Permission::NotAsked => "notAsked",
        Permission::Unavailable => "unavailable",
    }
}

impl From<NotifyError> for CommandError {
    fn from(error: NotifyError) -> Self {
        let kind = match error {
            NotifyError::Unavailable => "notificationsUnavailable",
            NotifyError::Denied => "notificationsDenied",
            NotifyError::System(_) => "notificationFailed",
        };
        Self::new(kind, error)
    }
}

/// Whether the system shows the app's notifications, for a copy that only reports on itself
/// (`--self-check`) and has no history to open.
pub fn permission_now() -> &'static str {
    permission_name(Center::new(APP_ID, Links::new(SCHEME, "")).permission())
}

impl Notifier {
    pub fn new(store: &Store) -> Self {
        let links = Links::new(SCHEME, &link_code(store));
        Self {
            center: Center::new(APP_ID, links.clone()),
            links,
            texts: Texts::for_system(),
            open_request: Mutex::new(None),
            outages: Mutex::new(HashMap::new()),
        }
    }

    fn outages(&self) -> MutexGuard<'_, HashMap<i64, Outage>> {
        self.outages.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the server is still out of reach in the outage that began at `since`.
    fn is_out(&self, server_id: i64, since: i64) -> bool {
        self.outages()
            .get(&server_id)
            .is_some_and(|outage| outage.since == since)
    }

    /// What a link asks for, if it is one of the app's own notifications'.
    pub fn read_link(&self, link: &str) -> Option<Activation> {
        let pressed = self.links.read(link)?;
        Activation::parse(&pressed.tag, &pressed.action)
    }

    pub fn permission(&self) -> Permission {
        self.center.permission()
    }

    pub fn ask_permission(&self) -> Permission {
        self.center.ask_permission()
    }

    fn post(&self, notice: &Notice) -> Result<(), NotifyError> {
        let posted = self.center.post(notice);
        match &posted {
            Ok(()) => log::info!("the notification {} was handed to the system", notice.tag),
            // The user's choice, or a development build: neither is a failure.
            Err(error @ (NotifyError::Denied | NotifyError::Unavailable)) => {
                log::info!("the notification {} was not shown: {error}", notice.tag);
            }
            Err(NotifyError::System(error)) => {
                log::warn!("the notification {} was not shown: {error}", notice.tag);
            }
        }
        posted
    }

    /// A notification that is about nothing, for the user to see that they arrive.
    pub fn test(&self) -> Result<(), NotifyError> {
        self.post(&Notice {
            tag: Subject::App.tag(),
            group: None,
            title: Some(self.texts.get(texts::TEST_TITLE)),
            body: self.texts.get(texts::TEST_BODY),
            image: None,
            buttons: Vec::new(),
        })
    }

    /// Says that there is a newer version of the app. Waits for the system.
    pub fn announce_update(&self, version: &str) -> Result<(), NotifyError> {
        self.post(&Notice {
            tag: Subject::Update.tag(),
            group: None,
            title: Some(
                self.texts
                    .fill(texts::UPDATE_TITLE, &[("version", version)]),
            ),
            body: self.texts.get(texts::UPDATE_BODY),
            image: None,
            buttons: Vec::new(),
        })
    }

    /// Takes back what was said about a newer version: the app is that version now.
    pub fn withdraw_update(&self) {
        self.center.withdraw(&[Subject::Update.tag()]);
    }

    fn of_message(&self, message: &StoredMessage, group: Group, image: Option<PathBuf>) -> Notice {
        let described = describe(message, &self.texts.get(texts::OPEN_LINK));
        Notice {
            tag: Subject::Message(message.id).tag(),
            group: Some(group),
            title: described.title,
            body: described.body,
            image,
            buttons: described
                .buttons
                .into_iter()
                .map(|button| Button {
                    action: button.press.name(),
                    label: button.label,
                })
                .collect(),
        }
    }

    /// What the window was asked to show, once.
    pub fn take_open_request(&self) -> Option<OpenRequest> {
        self.open_request
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }
}

impl Backend {
    /// The group a message's notifications belong to: its topic's.
    fn group_of(&self, message: &StoredMessage) -> Group {
        let named = self
            .store
            .subscriptions_of(message.server_id)
            .ok()
            .and_then(|topics| {
                topics
                    .into_iter()
                    .find(|topic| topic.id == message.subscription_id)
            })
            .and_then(|topic| topic.display_name)
            .filter(|name| !name.trim().is_empty());
        Group {
            id: Subject::Subscription(message.subscription_id).tag(),
            title: named.unwrap_or_else(|| message.topic.clone()),
        }
    }

    /// Shows the notification for a message as the history has it now. The message may have
    /// changed since it arrived, or the user may have read it already. Waits for the system.
    fn show(&self, message_id: i64) {
        let message = match self.store.message(message_id) {
            Ok(Some(message)) if !message.read => message,
            Ok(_) => return,
            Err(error) => {
                log::warn!("a message could not be read to announce it: {error}");
                return;
            }
        };
        let image = shows_image(&message)
            .then(|| self.attachments.downloaded(&message))
            .flatten();
        let notice = self
            .notifier
            .of_message(&message, self.group_of(&message), image);
        let _ = self.notifier.post(&notice);
    }

    /// Announces a message that just arrived. `fetching` ends when the message's attachment has
    /// been fetched or given up on, if it is being fetched.
    pub fn announce(
        self: &Arc<Self>,
        message: &StoredMessage,
        fetching: Option<oneshot::Receiver<()>>,
    ) {
        let backend = Arc::clone(self);
        let message_id = message.id;
        // Only a picture is worth waiting for: no other file is shown.
        let picture = fetching.filter(|_| shows_image(message));
        tauri::async_runtime::spawn(async move {
            if let Some(picture) = picture {
                let _ = tokio::time::timeout(IMAGE_WAIT, picture).await;
            }
            let _ = tauri::async_runtime::spawn_blocking(move || backend.show(message_id)).await;
        });
    }

    /// Takes away the notifications of messages: they were read, or are no longer there.
    pub fn withdraw(self: &Arc<Self>, message_ids: &[i64]) {
        // What takes a notification away also changes what is unread.
        self.touch();
        if message_ids.is_empty() {
            return;
        }
        let tags: Vec<String> = message_ids
            .iter()
            .flat_map(|&id| [Subject::Message(id).tag(), Subject::Failure(id).tag()])
            .collect();
        let backend = Arc::clone(self);
        tauri::async_runtime::spawn_blocking(move || backend.notifier.center.withdraw(&tags));
    }

    /// Takes away every notification of a topic.
    pub fn withdraw_subscription(self: &Arc<Self>, subscription_id: i64) {
        self.touch();
        let backend = Arc::clone(self);
        tauri::async_runtime::spawn_blocking(move || {
            backend
                .notifier
                .center
                .withdraw_group(&Subject::Subscription(subscription_id).tag());
        });
    }

    /// Marks a message as read because of something done outside the window, and lets the
    /// window know.
    pub fn mark_read(
        self: &Arc<Self>,
        app: &AppHandle,
        message_id: i64,
    ) -> Result<bool, CommandError> {
        let changed = !self.store.set_read(&[message_id], true)?.is_empty();
        if changed {
            self.withdraw(&[message_id]);
            if let Some(message) = self.store.message(message_id)? {
                emit(
                    app,
                    CoreEvent::MessageCleared {
                        message: Box::new(message),
                    },
                );
            }
        }
        Ok(changed)
    }

    pub fn request_open(&self, app: &AppHandle, request: OpenRequest) {
        *self
            .notifier
            .open_request
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(request);
        show_main_window(app);
        // The window asks what to show when it hears this, and when it loads: it may not be
        // listening yet if the press is what started the app.
        emit(app, ShellEvent::OpenRequested);
    }

    /// Tells the user that a button of a notification did not do its work: there is no window
    /// in front of them to say so.
    fn report_failure(self: &Arc<Self>, message_id: i64, title: String, error: &CommandError) {
        log::info!("a notification's button failed: {}", error.detail);
        let group = match self.store.message(message_id) {
            Ok(Some(message)) => Some(self.group_of(&message)),
            _ => None,
        };
        let notice = Notice {
            tag: Subject::Failure(message_id).tag(),
            group,
            title: Some(title),
            body: self.notifier.texts.error(error.kind),
            image: None,
            buttons: Vec::new(),
        };
        let backend = Arc::clone(self);
        tauri::async_runtime::spawn_blocking(move || backend.notifier.post(&notice));
    }

    /// Follows a server's connection: the user is told when it has been down for a while, and
    /// what they were told is taken back when it is up again.
    pub fn watch_connection(self: &Arc<Self>, server_id: i64, state: &ConnectionState) {
        let ConnectionState::Disconnected { since, .. } = state else {
            self.end_outage(server_id);
            return;
        };
        let since = *since;
        {
            let mut outages = self.notifier.outages();
            if outages
                .get(&server_id)
                .is_some_and(|outage| outage.since == since)
            {
                // Each failed attempt says so again: this outage is being waited on already.
                return;
            }
            outages.insert(server_id, Outage { since, told: false });
        }
        let backend = Arc::clone(self);
        tauri::async_runtime::spawn(async move {
            // Only time awake counts. A computer that slept through an outage has missed nothing
            // it could have been told about, and on waking it needs a moment to connect.
            let mut awake = Duration::ZERO;
            while awake < OUTAGE_NOTICE_AFTER {
                let before = SystemTime::now();
                tokio::time::sleep(OUTAGE_TICK).await;
                let passed = before.elapsed().unwrap_or(OUTAGE_TICK);
                awake = if passed > OUTAGE_TICK * 3 {
                    Duration::ZERO
                } else {
                    awake + OUTAGE_TICK
                };
                if !backend.notifier.is_out(server_id, since) {
                    return;
                }
            }
            let _ =
                tauri::async_runtime::spawn_blocking(move || backend.tell_outage(server_id, since))
                    .await;
        });
    }

    /// Forgets a server's outage and takes back what was said about it: the server is up again,
    /// or gone.
    pub fn end_outage(self: &Arc<Self>, server_id: i64) {
        let told = self
            .notifier
            .outages()
            .remove(&server_id)
            .is_some_and(|outage| outage.told);
        if told {
            let backend = Arc::clone(self);
            tauri::async_runtime::spawn_blocking(move || {
                backend
                    .notifier
                    .center
                    .withdraw(&[Subject::Server(server_id).tag()]);
            });
        }
    }

    /// Tells the user that a server has been out of reach for a while, if it still is and they
    /// want to know. Waits for the system.
    fn tell_outage(self: &Arc<Self>, server_id: i64, since: i64) {
        let state = self
            .engine
            .states()
            .into_iter()
            .find_map(|(id, state)| (id == server_id).then_some(state));
        let problem = match state {
            Some(ConnectionState::Disconnected {
                since: now_since,
                problem,
                ..
            }) if now_since == since => problem,
            _ => return,
        };
        // Told unless they said no: a setting that cannot be read is not a no.
        let wanted = !matches!(
            self.store.setting(OUTAGE_NOTICE_KEY),
            Ok(Some(answer)) if answer == "0"
        );
        let Ok(Some(server)) = self.store.server(server_id) else {
            return;
        };
        if !wanted {
            return;
        }
        match self.notifier.outages().get_mut(&server_id) {
            Some(outage) if outage.since == since => outage.told = true,
            _ => return,
        }
        let texts = &self.notifier.texts;
        let notice = Notice {
            tag: Subject::Server(server_id).tag(),
            group: None,
            title: Some(texts.fill(texts::DISCONNECTED_TITLE, &[("server", server.url.host())])),
            body: texts.fill(
                texts::DISCONNECTED_BODY,
                &[("problem", &texts.connection_problem(problem.name()))],
            ),
            image: None,
            buttons: Vec::new(),
        };
        let _ = self.notifier.post(&notice);
        // The server may have come back while the system was taking the notification.
        if !self.notifier.is_out(server_id, since) {
            self.notifier.center.withdraw(&[notice.tag]);
        }
    }

    /// Does what a press on a notification asks for.
    pub async fn activate(self: &Arc<Self>, app: &AppHandle, activation: Activation) {
        match activation {
            Activation::ShowApp => show_main_window(app),
            Activation::ShowUpdate => self.request_open(app, OpenRequest::Update),
            Activation::ShowSubscription(subscription_id) => {
                self.request_open(app, OpenRequest::Subscription { subscription_id });
            }
            Activation::ShowMessage(message_id) => {
                self.request_open(app, OpenRequest::Message { message_id });
            }
            // The settings are where a server's connection is shown and mended.
            Activation::ShowServer(_) => self.request_open(app, OpenRequest::Settings),
            Activation::OpenLink(message_id) => {
                if let Err(error) = self.open_click_link(app, message_id) {
                    let title = self.notifier.texts.get(texts::LINK_FAILED);
                    self.report_failure(message_id, title, &error);
                }
            }
            Activation::Action { message_id, index } => {
                if let Err(error) = self.run_action(app, message_id, index).await {
                    // The button's name, as far as the message can still be asked for it.
                    let label = self
                        .store
                        .message(message_id)
                        .ok()
                        .flatten()
                        .and_then(|message| message.actions.get(index).map(|a| a.label.clone()))
                        .unwrap_or_default();
                    let title = self
                        .notifier
                        .texts
                        .fill(texts::ACTION_FAILED, &[("label", label.trim())]);
                    self.report_failure(message_id, title, &error);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ntfy_shuo_core::notifications::Press;

    #[test]
    fn the_core_and_the_systems_agree_on_what_a_press_is_called() {
        assert_eq!(Press::Open.name(), ntfy_shuo_notify::OPEN);
    }

    #[test]
    fn the_identifier_and_the_scheme_are_the_configured_ones() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(config["identifier"], APP_ID);
        assert_eq!(
            config["plugins"]["deep-link"]["desktop"]["schemes"],
            serde_json::json!([SCHEME])
        );
    }

    #[test]
    fn the_code_is_made_once_and_kept() {
        let store = Store::open_in_memory().unwrap();
        let code = link_code(&store);
        assert_eq!(code.len(), 32);
        assert_eq!(link_code(&store), code);
        assert_eq!(
            store.setting(CODE_KEY).unwrap().as_deref(),
            Some(code.as_str())
        );
    }

    #[test]
    fn only_the_apps_own_links_ask_for_something() {
        let store = Store::open_in_memory().unwrap();
        let notifier = Notifier::new(&store);
        let code = store.setting(CODE_KEY).unwrap().unwrap();
        let link = |rest: &str| format!("{SCHEME}://notification/{rest}");
        assert_eq!(
            notifier.read_link(&link(&format!("{code}/m7/open"))),
            Some(Activation::ShowMessage(7))
        );
        assert_eq!(
            notifier.read_link(&link(&format!("{code}/m7/a1"))),
            Some(Activation::Action {
                message_id: 7,
                index: 1
            })
        );
        assert_eq!(
            notifier.read_link(&link(&format!("{code}/s3/open"))),
            Some(Activation::ShowSubscription(3))
        );
        // Without the code, with another one, or for something no notification offers.
        assert_eq!(notifier.read_link(&link("m7/a1")), None);
        assert_eq!(
            notifier.read_link(&link("00000000000000000000000000000000/m7/a1")),
            None
        );
        assert_eq!(notifier.read_link(&link(&format!("{code}/m7/a9"))), None);
        assert_eq!(
            notifier.read_link(&link(&format!("{code}/m7/delete"))),
            None
        );
        assert_eq!(notifier.read_link("ntfyshuo://settings"), None);
    }

    #[test]
    fn a_press_tells_the_window_what_to_show_once() {
        let store = Store::open_in_memory().unwrap();
        let notifier = Notifier::new(&store);
        assert_eq!(notifier.take_open_request(), None);
        *notifier.open_request.lock().unwrap() = Some(OpenRequest::Message { message_id: 7 });
        assert_eq!(
            serde_json::to_value(notifier.take_open_request()).unwrap(),
            serde_json::json!({ "kind": "message", "messageId": 7 })
        );
        assert_eq!(notifier.take_open_request(), None);
    }
}
