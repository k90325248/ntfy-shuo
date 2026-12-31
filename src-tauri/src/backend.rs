//! Everything behind the window: the history, the connections, the sign-in details and the
//! downloaded files, set up once when the app starts.

use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ntfy_shuo_core::accounts::Accounts;
use ntfy_shuo_core::attachments::{AttachmentError, Attachments};
use ntfy_shuo_core::client::http_client;
use ntfy_shuo_core::engine::{unix_now, CoreEvent, Engine, EngineOptions};
use ntfy_shuo_core::store::{Store, StoredMessage};
use ntfy_shuo_secrets::Vault;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{oneshot, Notify, Semaphore};

use crate::error::{CommandError, CommandResult};
use crate::notifications::Notifier;
use crate::secrets::VaultSecrets;
use crate::updates::UpdateStatus;

/// The one event the pages listen to. Its payload says what happened: the core's own events, and
/// [`ShellEvent`].
pub const EVENT: &str = "backend-event";

/// How often what has been kept long enough is removed.
const HOUSEKEEPING_INTERVAL: Duration = Duration::from_secs(60 * 60);

/// How many attachments are fetched at a time without having been asked for.
const UNASKED_DOWNLOADS: usize = 2;

/// What the shell tells the pages besides the core's events.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ShellEvent {
    /// Events were missed: everything shown should be read afresh.
    Resync,
    /// The fetching of a message's attachment began or ended.
    #[serde(rename_all = "camelCase")]
    Attachment { message_id: i64 },
    /// Messages were removed because they had been kept long enough.
    #[serde(rename_all = "camelCase")]
    MessagesRemoved { message_ids: Vec<i64> },
    /// A press on a notification asks the window to show something: `open_request_take` says what.
    OpenRequested,
    /// What the app knows about a newer version of itself has changed.
    Update { status: UpdateStatus },
}

pub fn emit(app: &AppHandle, event: impl Serialize + Clone) {
    if let Err(error) = app.emit(EVENT, event) {
        log::warn!("an event did not reach the window: {error}");
    }
}

pub struct Backend {
    pub store: Store,
    pub engine: Engine,
    pub accounts: Accounts,
    pub attachments: Attachments,
    pub notifier: Notifier,
    pub http: reqwest::Client,
    /// How many downloads are under way for each message's attachment.
    downloading: Mutex<HashMap<i64, usize>>,
    unasked: Arc<Semaphore>,
    /// Told whenever what the app's icon shows may have changed: a connection, or what is unread.
    pub changed: Notify,
}

/// What the app keeps of the backend: the backend, or why there is none. The window opens either
/// way, to say so.
pub struct AppState(Result<Arc<Backend>, CommandError>);

impl AppState {
    pub fn backend(&self) -> CommandResult<&Arc<Backend>> {
        self.0.as_ref().map_err(Clone::clone)
    }
}

/// The folder the app keeps its data in. `NTFY_SHUO_DATA_DIR` names another one, for trying a
/// build without touching the installed app's data. A development build keeps to a folder of its
/// own for the same reason.
fn data_folder(app: &AppHandle) -> Result<PathBuf, CommandError> {
    if let Some(folder) = std::env::var_os("NTFY_SHUO_DATA_DIR").filter(|folder| !folder.is_empty())
    {
        return Ok(PathBuf::from(folder));
    }
    let folder = app
        .path()
        .app_local_data_dir()
        .map_err(|error| CommandError::new("storage", error))?;
    Ok(if cfg!(debug_assertions) {
        folder.join("dev")
    } else {
        folder
    })
}

/// This computer's name, as it goes into the label of the access tokens.
fn device_name() -> String {
    let name = gethostname::gethostname().to_string_lossy().into_owned();
    name.trim_end_matches(".local").to_owned()
}

impl Backend {
    fn open(folder: &Path) -> Result<Self, CommandError> {
        std::fs::create_dir_all(folder).map_err(|error| CommandError::new("storage", error))?;
        let store = Store::open(&folder.join("history.db"))?;
        let http = http_client()?;
        // A development build's secrets are apart from the installed app's, like its data.
        let vault = Vault::open(
            folder,
            if cfg!(debug_assertions) {
                "Ntfy Shuo (dev)"
            } else {
                "Ntfy Shuo"
            },
        );
        let accounts = Accounts::new(
            store.clone(),
            http.clone(),
            VaultSecrets(vault),
            &device_name(),
        );
        let engine = Engine::new(
            tauri::async_runtime::handle().inner().clone(),
            store.clone(),
            http.clone(),
            accounts.clone(),
            EngineOptions::default(),
        );
        Ok(Self {
            attachments: Attachments::new(folder.join("attachments"), http.clone()),
            notifier: Notifier::new(&store),
            store,
            engine,
            accounts,
            http,
            downloading: Mutex::new(HashMap::new()),
            unasked: Arc::new(Semaphore::new(UNASKED_DOWNLOADS)),
            changed: Notify::new(),
        })
    }

    /// Sets everything up and starts connecting.
    pub fn start(app: &AppHandle) -> AppState {
        let backend = data_folder(app).and_then(|folder| {
            log::info!("data is kept in {}", folder.display());
            Self::open(&folder)
        });
        let backend = match backend {
            Ok(backend) => Arc::new(backend),
            Err(error) => {
                log::error!("the app cannot start: {}", error.detail);
                return AppState(Err(error));
            }
        };

        // Listening before the first connection is made, so that nothing it says is missed.
        let mut events = backend.engine.events();
        let listener = Arc::clone(&backend);
        let window = app.clone();
        tauri::async_runtime::spawn(async move {
            loop {
                match events.recv().await {
                    Ok(event) => {
                        listener.follow(&window, &event);
                        emit(&window, event);
                    }
                    Err(RecvError::Lagged(missed)) => {
                        log::warn!("{missed} events were missed");
                        emit(&window, ShellEvent::Resync);
                    }
                    Err(RecvError::Closed) => return,
                }
            }
        });

        let keeper = Arc::clone(&backend);
        let window = app.clone();
        tauri::async_runtime::spawn(async move {
            let mut clock = tokio::time::interval(HOUSEKEEPING_INTERVAL);
            loop {
                clock.tick().await;
                let (keeper, window) = (Arc::clone(&keeper), window.clone());
                let _ =
                    tauri::async_runtime::spawn_blocking(move || keeper.housekeep(&window)).await;
            }
        });

        if let Err(error) = backend.engine.sync() {
            log::error!("the connections could not be started: {error}");
        }
        AppState(Ok(backend))
    }

    /// Says that what the app's icon shows may have changed.
    pub fn touch(&self) {
        self.changed.notify_one();
    }

    /// What the shell itself does about an event of the core's.
    fn follow(self: &Arc<Self>, app: &AppHandle, event: &CoreEvent) {
        self.touch();
        match event {
            CoreEvent::Connection { server_id, state } => {
                self.watch_connection(*server_id, state);
            }
            CoreEvent::Message {
                message,
                updated,
                notify,
            } => {
                if *updated {
                    self.attachments.remove_other_versions(message);
                }
                let fetching = (Attachments::fetches_unasked(message)
                    && self.attachments.downloaded(message).is_none())
                .then(|| self.fetch_unasked(app, message));
                // A new version of a message is announced like a new message: its notification
                // takes the place of the one that is there.
                if *notify {
                    self.announce(message, fetching);
                }
            }
            // The publisher took the message back, or marked it as dealt with.
            CoreEvent::MessageCleared { message } => self.withdraw(&[message.id]),
            CoreEvent::MessageDeleted { message_id, .. } => {
                self.attachments.remove(*message_id);
                self.withdraw(&[*message_id]);
            }
            _ => {}
        }
    }

    /// Fetches a message's attachment without having been asked to. What is returned ends when
    /// the fetching does, whichever way.
    fn fetch_unasked(
        self: &Arc<Self>,
        app: &AppHandle,
        message: &StoredMessage,
    ) -> oneshot::Receiver<()> {
        let (done, ended) = oneshot::channel();
        let (backend, app) = (Arc::clone(self), app.clone());
        let message = message.clone();
        tauri::async_runtime::spawn(async move {
            // Dropped when this ends, which is what tells whoever waits.
            let _done = done;
            let Ok(_turn) = Arc::clone(&backend.unasked).acquire_owned().await else {
                return;
            };
            let fetching = backend.attachments.download_unasked(&message);
            let fetched = backend.while_downloading(&app, message.id, fetching).await;
            if let Err(error) = fetched {
                log::info!("an attachment was not fetched: {error}");
            }
        });
        ended
    }

    fn downloading(&self) -> std::sync::MutexGuard<'_, HashMap<i64, usize>> {
        self.downloading
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub fn is_downloading(&self, message_id: i64) -> bool {
        self.downloading().contains_key(&message_id)
    }

    /// Fetches a message's attachment because the user asked for it, whatever its size.
    pub async fn download(
        &self,
        app: &AppHandle,
        message: &StoredMessage,
    ) -> Result<PathBuf, AttachmentError> {
        let fetching = self.attachments.download(message, None);
        self.while_downloading(app, message.id, fetching).await
    }

    /// Sees a download through and lets the window know when it begins and ends.
    async fn while_downloading(
        &self,
        app: &AppHandle,
        message_id: i64,
        fetching: impl Future<Output = Result<PathBuf, AttachmentError>>,
    ) -> Result<PathBuf, AttachmentError> {
        let event = ShellEvent::Attachment { message_id };
        *self.downloading().entry(message_id).or_default() += 1;
        emit(app, event.clone());
        let fetched = fetching.await;
        {
            let mut downloading = self.downloading();
            match downloading.get_mut(&message_id) {
                Some(count) if *count > 1 => *count -= 1,
                _ => {
                    downloading.remove(&message_id);
                }
            }
        }
        emit(app, event);
        fetched
    }

    /// Removes the files of messages the history no longer has.
    pub fn sweep(&self) {
        // A message that cannot be looked up is taken to be there: its files stay.
        self.attachments
            .sweep(|message_id| !matches!(self.store.message(message_id), Ok(None)));
    }

    /// Removes what has been kept long enough.
    pub fn housekeep(self: &Arc<Self>, app: &AppHandle) {
        match self.store.prune(unix_now()) {
            Ok(removed) if removed.is_empty() => {}
            Ok(removed) => {
                self.withdraw(&removed);
                emit(
                    app,
                    ShellEvent::MessagesRemoved {
                        message_ids: removed,
                    },
                );
            }
            Err(error) => log::warn!("old messages could not be removed: {error}"),
        }
        self.sweep();
    }
}
