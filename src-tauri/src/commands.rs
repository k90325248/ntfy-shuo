//! What the pages can ask for. Every command takes ids and looks things up itself: a page never
//! says what address to call or what file to open, only which message it means.

use std::sync::Arc;

use ntfy_shuo_core::accounts::{Revocation, SignIn};
use ntfy_shuo_core::actions::{openable_link, send_http};
use ntfy_shuo_core::attachments::fetch_image;
use ntfy_shuo_core::client::MAX_TOPICS;
use ntfy_shuo_core::engine::{unix_now, ConnectionState};
use ntfy_shuo_core::message::ActionKind;
use ntfy_shuo_core::store::{
    Counts, Cursor, Gap, MessageFilter, Retention, Server, StoredMessage, Subscription,
};
use serde::{Deserialize, Serialize};
use tauri::ipc::Response;
use tauri::{AppHandle, State};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_opener::OpenerExt;

use crate::backend::{AppState, Backend};
use crate::error::{CommandError, CommandResult};
use crate::notifications::{permission_name, OpenRequest, APP_ID, OUTAGE_NOTICE_KEY};

/// The most messages handed over at a time.
const PAGE_LIMIT: usize = 200;

/// The largest file handed to the window to show as a picture, in bytes.
const PREVIEW_LIMIT: u64 = 50 * 1024 * 1024;

const EXTERNAL_IMAGES_KEY: &str = "external_images";

/// Where the history keeps that the user has been through the first-run guide, or skipped it.
const ONBOARDED_KEY: &str = "onboarded";

/// Which system draws the window: the pages lay out their title bar after it.
#[tauri::command]
pub fn desktop_platform() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else {
        "windows"
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Startup {
    /// Whether to walk the user through setting the app up (docs/requirements.md §3.12): nobody
    /// has been through it to its end, or skipped it.
    first_run: bool,
}

/// Fails with the reason when the app could not set itself up, for the window to show.
#[tauri::command]
pub async fn startup(state: State<'_, AppState>) -> CommandResult<Startup> {
    let backend = state.backend()?;
    Ok(Startup {
        first_run: backend.store.setting(ONBOARDED_KEY)?.is_none(),
    })
}

/// The user finished the first-run guide, or skipped it: it is not shown again.
#[tauri::command]
pub async fn onboarding_finish(state: State<'_, AppState>) -> CommandResult<()> {
    Ok(state.backend()?.store.set_setting(ONBOARDED_KEY, "1")?)
}

/// The stretches of time in which messages may have been missed, the latest first.
#[tauri::command]
pub async fn gaps(state: State<'_, AppState>) -> CommandResult<Vec<Gap>> {
    Ok(state.backend()?.store.gaps()?)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerView {
    #[serde(flatten)]
    server: Server,
    /// Whether what is exchanged with the server is encrypted.
    encrypted: bool,
    connection: ConnectionState,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sources {
    servers: Vec<ServerView>,
    subscriptions: Vec<Subscription>,
    counts: Counts,
}

impl Backend {
    fn view(&self, server: Server) -> ServerView {
        let connection = self
            .engine
            .states()
            .into_iter()
            .find(|(id, _)| *id == server.id)
            .map_or(ConnectionState::Idle, |(_, state)| state);
        ServerView {
            encrypted: server.url.is_encrypted(),
            server,
            connection,
        }
    }

    fn message(&self, id: i64) -> CommandResult<StoredMessage> {
        self.store.message(id)?.ok_or_else(CommandError::not_found)
    }
}

/// The servers, their topics and how many messages wait in each.
#[tauri::command]
pub async fn sources(state: State<'_, AppState>) -> CommandResult<Sources> {
    let backend = state.backend()?;
    Ok(Sources {
        servers: backend
            .store
            .servers()?
            .into_iter()
            .map(|server| backend.view(server))
            .collect(),
        subscriptions: backend.store.subscriptions()?,
        counts: backend.store.counts()?,
    })
}

/// What the user filled in to sign in with.
#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "camelCase")]
pub enum SignInInput {
    Anonymous,
    #[serde(rename_all = "camelCase")]
    Password {
        username: String,
        password: String,
        #[serde(default)]
        keep_password: bool,
    },
    Token {
        token: String,
    },
}

impl From<SignInInput> for SignIn {
    fn from(input: SignInInput) -> Self {
        match input {
            SignInInput::Anonymous => Self::Anonymous,
            SignInInput::Password {
                username,
                password,
                keep_password,
            } => Self::Password {
                username,
                password,
                keep_password,
            },
            SignInInput::Token { token } => Self::Token(token),
        }
    }
}

#[tauri::command]
pub async fn server_add(
    state: State<'_, AppState>,
    address: String,
    sign_in: SignInInput,
) -> CommandResult<ServerView> {
    let backend = state.backend()?;
    let server = backend
        .accounts
        .add_server(&address, sign_in.into())
        .await?;
    backend.engine.sync()?;
    Ok(backend.view(server))
}

/// Changes how a server is signed in to.
#[tauri::command]
pub async fn server_sign_in(
    state: State<'_, AppState>,
    server_id: i64,
    sign_in: SignInInput,
) -> CommandResult<ServerView> {
    let backend = state.backend()?;
    let server = backend.accounts.sign_in(server_id, sign_in.into()).await?;
    backend.engine.sync()?;
    Ok(backend.view(server))
}

fn sweep_later(backend: &Arc<Backend>) {
    let backend = Arc::clone(backend);
    tauri::async_runtime::spawn_blocking(move || backend.sweep());
}

/// Removes a server with its topics and messages. Returns whether the access token the app had
/// the server issue could be revoked: `notNeeded`, `revoked` or `failed`.
#[tauri::command]
pub async fn server_remove(
    state: State<'_, AppState>,
    server_id: i64,
) -> CommandResult<&'static str> {
    let backend = state.backend()?;
    let topics = backend.store.subscriptions_of(server_id)?;
    let revocation = backend.accounts.remove_server(server_id).await?;
    backend.engine.sync()?;
    backend.end_outage(server_id);
    for topic in topics {
        backend.withdraw_subscription(topic.id);
    }
    backend.touch();
    sweep_later(backend);
    Ok(match revocation {
        Revocation::NotNeeded => "notNeeded",
        Revocation::Revoked => "revoked",
        Revocation::Failed => "failed",
    })
}

#[tauri::command]
pub async fn subscription_add(
    state: State<'_, AppState>,
    server_id: i64,
    topic: String,
) -> CommandResult<Subscription> {
    let backend = state.backend()?;
    // All of a server's topics go into one request, and the server limits how many that takes.
    if backend.store.subscriptions_of(server_id)?.len() >= MAX_TOPICS {
        return Err(CommandError::new(
            "tooManyTopics",
            format!("a server takes at most {MAX_TOPICS} topics"),
        ));
    }
    let subscription = backend
        .store
        .add_subscription(server_id, topic.trim(), unix_now())?;
    backend.engine.sync()?;
    Ok(subscription)
}

/// Stops following a topic and removes its messages.
#[tauri::command]
pub async fn subscription_remove(
    state: State<'_, AppState>,
    subscription_id: i64,
) -> CommandResult<()> {
    let backend = state.backend()?;
    backend.store.remove_subscription(subscription_id)?;
    backend.engine.sync()?;
    backend.withdraw_subscription(subscription_id);
    sweep_later(backend);
    Ok(())
}

/// Removes every message of a topic, starred ones included.
#[tauri::command]
pub async fn subscription_clear(
    state: State<'_, AppState>,
    subscription_id: i64,
) -> CommandResult<Vec<i64>> {
    let backend = state.backend()?;
    let removed = backend.store.clear_subscription(subscription_id)?;
    backend.withdraw_subscription(subscription_id);
    sweep_later(backend);
    Ok(removed)
}

/// A page of the history, newest first. `before` is where the page before it ended.
#[tauri::command]
pub async fn messages(
    state: State<'_, AppState>,
    filter: MessageFilter,
    before: Option<Cursor>,
    limit: usize,
) -> CommandResult<Vec<StoredMessage>> {
    let backend = state.backend()?;
    Ok(backend
        .store
        .messages(&filter, before, limit.clamp(1, PAGE_LIMIT))?)
}

#[tauri::command]
pub async fn message(state: State<'_, AppState>, id: i64) -> CommandResult<Option<StoredMessage>> {
    Ok(state.backend()?.store.message(id)?)
}

/// Returns the messages that changed. A message that is read needs no notification any more.
#[tauri::command]
pub async fn messages_set_read(
    state: State<'_, AppState>,
    ids: Vec<i64>,
    read: bool,
) -> CommandResult<Vec<i64>> {
    let backend = state.backend()?;
    let changed = backend.store.set_read(&ids, read)?;
    if read {
        backend.withdraw(&ids);
    }
    backend.touch();
    Ok(changed)
}

/// Marks everything the filter lists as read. Returns the messages that changed.
#[tauri::command]
pub async fn messages_mark_all_read(
    state: State<'_, AppState>,
    filter: MessageFilter,
) -> CommandResult<Vec<i64>> {
    let backend = state.backend()?;
    let changed = backend.store.mark_all_read(&filter)?;
    backend.withdraw(&changed);
    Ok(changed)
}

#[tauri::command]
pub async fn message_set_starred(
    state: State<'_, AppState>,
    id: i64,
    starred: bool,
) -> CommandResult<()> {
    Ok(state.backend()?.store.set_starred(id, starred)?)
}

#[tauri::command]
pub async fn messages_delete(state: State<'_, AppState>, ids: Vec<i64>) -> CommandResult<()> {
    let backend = state.backend()?;
    backend.store.delete_messages(&ids)?;
    backend.withdraw(&ids);
    for id in ids {
        backend.attachments.remove(id);
    }
    Ok(())
}

/// The settings that are the same for every server and topic.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// How many days messages are kept. Without a number they are kept for good.
    retention_days: Option<u32>,
    /// Whether the pictures messages point to (an icon, an image in Markdown) are fetched.
    external_images: bool,
    /// Whether a notification says so when a server has been out of reach for a while.
    disconnect_notice: bool,
}

impl Backend {
    fn shows_external_images(&self) -> CommandResult<bool> {
        Ok(self.store.setting(EXTERNAL_IMAGES_KEY)?.as_deref() != Some("0"))
    }
}

#[tauri::command]
pub async fn settings(state: State<'_, AppState>) -> CommandResult<Settings> {
    let backend = state.backend()?;
    Ok(Settings {
        retention_days: match backend.store.retention()? {
            Retention::Days(days) => Some(days),
            Retention::Forever => None,
        },
        external_images: backend.shows_external_images()?,
        disconnect_notice: backend.store.setting(OUTAGE_NOTICE_KEY)?.as_deref() != Some("0"),
    })
}

#[tauri::command]
pub async fn settings_set(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: Settings,
) -> CommandResult<()> {
    let backend = state.backend()?;
    backend.store.set_retention(
        settings
            .retention_days
            .map_or(Retention::Forever, Retention::Days),
    )?;
    backend.store.set_setting(
        EXTERNAL_IMAGES_KEY,
        if settings.external_images { "1" } else { "0" },
    )?;
    backend.store.set_setting(
        OUTAGE_NOTICE_KEY,
        if settings.disconnect_notice { "1" } else { "0" },
    )?;
    // A shorter period applies at once, not at the next full hour.
    let backend = Arc::clone(backend);
    tauri::async_runtime::spawn_blocking(move || backend.housekeep(&app));
    Ok(())
}

/// Where a message's attachment is: `downloaded`, `downloading`, `remote` (still on the server)
/// or `expired` (no longer anywhere).
#[tauri::command]
pub async fn attachment_state(
    state: State<'_, AppState>,
    message_id: i64,
) -> CommandResult<&'static str> {
    let backend = state.backend()?;
    let message = backend.message(message_id)?;
    let attachment = message
        .attachment
        .as_ref()
        .ok_or_else(CommandError::not_found)?;
    Ok(if backend.attachments.downloaded(&message).is_some() {
        "downloaded"
    } else if backend.is_downloading(message_id) {
        "downloading"
    } else if attachment
        .expires
        .is_some_and(|expires| expires > 0 && expires <= unix_now())
    {
        "expired"
    } else {
        "remote"
    })
}

/// Fetches a message's attachment because the user asked for it, whatever its size.
#[tauri::command]
pub async fn attachment_download(
    app: AppHandle,
    state: State<'_, AppState>,
    message_id: i64,
) -> CommandResult<()> {
    let backend = state.backend()?;
    let message = backend.message(message_id)?;
    backend.download(&app, &message, None).await?;
    Ok(())
}

/// The downloaded attachment of a message, for the window to show as a picture.
#[tauri::command]
pub async fn attachment_bytes(
    state: State<'_, AppState>,
    message_id: i64,
) -> CommandResult<Response> {
    let backend = state.backend()?;
    let message = backend.message(message_id)?;
    let path = backend
        .attachments
        .downloaded(&message)
        .ok_or_else(CommandError::not_found)?;
    let bytes = tauri::async_runtime::spawn_blocking(move || {
        let size = std::fs::metadata(&path)?.len();
        if size > PREVIEW_LIMIT {
            return Ok(None);
        }
        std::fs::read(&path).map(Some)
    })
    .await
    .map_err(|error| CommandError::new("storage", error))?
    .map_err(|error: std::io::Error| CommandError::new("storage", error))?
    .ok_or_else(|| CommandError::new("tooLarge", "the file is too large to show"))?;
    Ok(Response::new(bytes))
}

/// Whether the system may be asked to open a file of this name. Only kinds of file that are
/// shown or played are opened; anything that might run (a program, a script, an installer, a
/// shortcut) is pointed out in its folder instead, for the user to decide about.
fn opens_as_a_document(name: &str) -> bool {
    const SHOWN: &[&str] = &[
        "7z", "aac", "avi", "avif", "bmp", "csv", "doc", "docx", "epub", "flac", "gif", "gz",
        "heic", "ics", "jpeg", "jpg", "json", "log", "m4a", "m4v", "md", "mkv", "mov", "mp3",
        "mp4", "odp", "ods", "odt", "ogg", "opus", "pdf", "png", "ppt", "pptx", "rar", "rtf",
        "tar", "tif", "tiff", "txt", "wav", "webm", "webp", "xls", "xlsx", "xml", "yaml", "yml",
        "zip",
    ];
    name.rsplit_once('.')
        .is_some_and(|(_, extension)| SHOWN.contains(&extension.to_ascii_lowercase().as_str()))
}

/// Opens a message's attachment with the system's app for it, fetching it first if need be.
/// Returns `opened`, or `revealed` when the file was only pointed out in its folder.
#[tauri::command]
pub async fn attachment_open(
    app: AppHandle,
    state: State<'_, AppState>,
    message_id: i64,
    reveal: bool,
) -> CommandResult<&'static str> {
    let backend = state.backend()?;
    let message = backend.message(message_id)?;
    let path = backend.download(&app, &message, None).await?;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let opener = app.opener();
    if !reveal && opens_as_a_document(&name) {
        opener
            .open_path(path.to_string_lossy(), None::<&str>)
            .map_err(|error| CommandError::new("notOpened", error))?;
        Ok("opened")
    } else {
        opener
            .reveal_item_in_dir(&path)
            .map_err(|error| CommandError::new("notOpened", error))?;
        Ok("revealed")
    }
}

pub(crate) fn open_link_with(app: &AppHandle, link: &str) -> CommandResult<()> {
    let link = openable_link(link).ok_or_else(|| {
        CommandError::new(
            "notOpenable",
            "only web pages and mail addresses are opened",
        )
    })?;
    app.opener()
        .open_url(link, None::<&str>)
        .map_err(|error| CommandError::new("notOpened", error))
}

/// Opens a web page or a mail address with the system's app for it.
#[tauri::command]
pub async fn open_link(app: AppHandle, link: String) -> CommandResult<()> {
    open_link_with(&app, &link)
}

fn copy(app: &AppHandle, text: &str) -> CommandResult<()> {
    app.clipboard()
        .write_text(text)
        .map_err(|error| CommandError::new("notCopied", error))
}

#[tauri::command]
pub async fn copy_text(app: AppHandle, text: String) -> CommandResult<()> {
    copy(&app, &text)
}

/// What became of a button's press.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionOutcome {
    /// The status an `http` button's request was answered with.
    status: Option<u16>,
    /// Whether the message was marked as read because the button asks for that.
    read: bool,
}

impl Backend {
    /// Does what one of a message's buttons stands for. The button is named by its place among
    /// the message's buttons; what it does is read from the history, not taken from whoever asks:
    /// the window, or a notification.
    pub async fn run_action(
        self: &Arc<Self>,
        app: &AppHandle,
        message_id: i64,
        index: usize,
    ) -> CommandResult<ActionOutcome> {
        let message = self.message(message_id)?;
        let action = message
            .actions
            .get(index)
            .ok_or_else(CommandError::not_found)?;
        let status = match &action.kind {
            ActionKind::View { url } => {
                open_link_with(app, url)?;
                None
            }
            ActionKind::Http {
                url,
                method,
                headers,
                body,
            } => Some(send_http(&self.http, url, method, headers, body.as_deref()).await?),
            ActionKind::Copy { value } => {
                copy(app, value)?;
                None
            }
        };
        // ntfy's `clear` dismisses the notification once the button has done its work; in the
        // history that is the message being read.
        let read = action.clear && self.mark_read(app, message_id)?;
        Ok(ActionOutcome { status, read })
    }

    /// Opens the address a message links to.
    pub fn open_click_link(&self, app: &AppHandle, message_id: i64) -> CommandResult<()> {
        let message = self.message(message_id)?;
        let link = message
            .click
            .as_deref()
            .ok_or_else(CommandError::not_found)?;
        open_link_with(app, link)
    }
}

#[tauri::command]
pub async fn message_action(
    app: AppHandle,
    state: State<'_, AppState>,
    message_id: i64,
    index: usize,
) -> CommandResult<ActionOutcome> {
    state.backend()?.run_action(&app, message_id, index).await
}

/// Whether the system shows the app's notifications: `allowed`, `denied`, `notAsked` (macOS has
/// not asked the user yet) or `unavailable` (this copy cannot show any: a development build).
#[tauri::command]
pub async fn notification_permission(state: State<'_, AppState>) -> CommandResult<&'static str> {
    let backend = Arc::clone(state.backend()?);
    tauri::async_runtime::spawn_blocking(move || permission_name(backend.notifier.permission()))
        .await
        .map_err(|error| CommandError::new("unknown", error))
}

/// Has macOS ask the user whether the app may show notifications, and waits for the answer.
#[tauri::command]
pub async fn notification_allow(state: State<'_, AppState>) -> CommandResult<&'static str> {
    let backend = Arc::clone(state.backend()?);
    tauri::async_runtime::spawn_blocking(move || permission_name(backend.notifier.ask_permission()))
        .await
        .map_err(|error| CommandError::new("unknown", error))
}

/// Shows a notification that is about nothing, for the user to see that they arrive.
#[tauri::command]
pub async fn notification_test(state: State<'_, AppState>) -> CommandResult<()> {
    let backend = Arc::clone(state.backend()?);
    tauri::async_runtime::spawn_blocking(move || backend.notifier.test())
        .await
        .map_err(|error| CommandError::new("unknown", error))??;
    Ok(())
}

/// Opens the system's settings where the app's notifications are turned on and off.
#[tauri::command]
pub async fn notification_settings_open(app: AppHandle) -> CommandResult<()> {
    let address = if cfg!(target_os = "macos") {
        format!("x-apple.systempreferences:com.apple.Notifications-Settings.extension?id={APP_ID}")
    } else {
        "ms-settings:notifications".to_owned()
    };
    app.opener()
        .open_url(address, None::<&str>)
        .map_err(|error| CommandError::new("notOpened", error))
}

/// What a press on a notification asked the window to show, if anything. It is handed over once.
#[tauri::command]
pub async fn open_request_take(state: State<'_, AppState>) -> CommandResult<Option<OpenRequest>> {
    Ok(state.backend()?.notifier.take_open_request())
}

/// A picture a message points to, for the window to show. The window cannot fetch it itself: its
/// content security policy lets it load nothing from outside the app.
#[tauri::command]
pub async fn external_image(state: State<'_, AppState>, url: String) -> CommandResult<Response> {
    let backend = state.backend()?;
    if !backend.shows_external_images()? {
        return Err(CommandError::new(
            "disabled",
            "external images are turned off",
        ));
    }
    Ok(Response::new(fetch_image(&backend.http, &url).await?))
}

/// Reopens every connection now, without waiting for the next attempt.
#[tauri::command]
pub async fn reconnect(state: State<'_, AppState>) -> CommandResult<()> {
    state.backend()?.engine.reconnect();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_documents_are_opened_directly() {
        for shown in ["report.pdf", "Photo.JPG", "notes.tar.gz", "年度報告.xlsx"] {
            assert!(opens_as_a_document(shown), "{shown}");
        }
        for pointed_out in [
            "setup.exe",
            "run.command",
            "script.sh",
            "invoice.pdf.exe",
            "Installer.pkg",
            "shortcut.lnk",
            "page.html",
            "macro.docm",
            "picture.svg",
            "README",
            "",
        ] {
            assert!(!opens_as_a_document(pointed_out), "{pointed_out}");
        }
    }

    #[test]
    fn the_sign_in_form_is_read() {
        let password: SignInInput = serde_json::from_value(serde_json::json!({
            "method": "password", "username": "phil", "password": "hunter2", "keepPassword": true
        }))
        .unwrap();
        assert_eq!(
            SignIn::from(password),
            SignIn::Password {
                username: "phil".into(),
                password: "hunter2".into(),
                keep_password: true
            }
        );
        let token: SignInInput =
            serde_json::from_value(serde_json::json!({ "method": "token", "token": "tk_abc" }))
                .unwrap();
        assert_eq!(SignIn::from(token), SignIn::Token("tk_abc".into()));
        let nobody: SignInInput =
            serde_json::from_value(serde_json::json!({ "method": "anonymous" })).unwrap();
        assert_eq!(SignIn::from(nobody), SignIn::Anonymous);
    }
}
