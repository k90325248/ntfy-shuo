//! Updates (docs/requirements.md §2.1, §9): the app looks for a newer version when it starts and
//! every six hours, says so when there is one, and downloads and installs it only when the user
//! asks. What it downloads is checked against the key in tauri.conf.json before it is used.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::backend::{emit, AppState, ShellEvent};
use crate::error::{CommandError, CommandResult};

/// How long after its start the app first looks: once its own start is out of the way.
const FIRST_CHECK_AFTER: Duration = Duration::from_secs(20);

const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

/// How often at most the window is told how far a download is.
const PROGRESS_EVERY: Duration = Duration::from_millis(250);

/// Where the history keeps the version the user has been told about: each is announced once.
const TOLD_KEY: &str = "update_told";

/// Where the history keeps that the app is starting again because it was updated. It then shows
/// its window, even if it was the system that had started it: the user who asked for the update
/// is waiting to see it done.
const RESTART_KEY: &str = "update_restart";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    #[default]
    Idle,
    Checking,
    Downloading,
    Installing,
}

/// Which of the two things the app does about updates went wrong. The pages say it differently:
/// a look that failed has updated nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Step {
    Check,
    Install,
}

/// What the app knows about updates, as the pages show it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    /// Whether this copy updates itself. A development build does not.
    pub supported: bool,
    /// The version that is running.
    pub current: String,
    /// The newer version, once one was found.
    pub available: Option<String>,
    pub phase: Phase,
    /// When the app last looked and got an answer, in Unix seconds.
    pub checked_at: Option<i64>,
    /// How much of the update has been downloaded, in bytes, and how much there is if known.
    pub downloaded: u64,
    pub total: Option<u64>,
    /// Why the last look or the last installation failed, in the program's own words.
    pub failure: Option<String>,
    /// Which of the two failed, while `failure` is set.
    pub failed_step: Option<Step>,
}

pub struct Updates {
    status: Mutex<UpdateStatus>,
    /// The update that was found, kept for installing it.
    found: tokio::sync::Mutex<Option<Update>>,
}

impl Updates {
    pub fn new(app: &AppHandle) -> Self {
        Self {
            status: Mutex::new(UpdateStatus {
                supported: !cfg!(debug_assertions),
                current: app.package_info().version.to_string(),
                ..UpdateStatus::default()
            }),
            found: tokio::sync::Mutex::new(None),
        }
    }

    pub fn status(&self) -> UpdateStatus {
        self.status
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Changes what is known, and tells the window.
    fn change(&self, app: &AppHandle, change: impl FnOnce(&mut UpdateStatus)) -> UpdateStatus {
        let status = {
            let mut status = self.status.lock().unwrap_or_else(PoisonError::into_inner);
            change(&mut status);
            status.clone()
        };
        emit(
            app,
            ShellEvent::Update {
                status: status.clone(),
            },
        );
        status
    }

    /// Starts on `phase`, unless this copy does not update itself or something is under way
    /// already: one look or one installation at a time.
    fn begin(&self, app: &AppHandle, phase: Phase) -> bool {
        {
            let mut status = self.status.lock().unwrap_or_else(PoisonError::into_inner);
            if !status.supported || status.phase != Phase::Idle {
                return false;
            }
            status.phase = phase;
        }
        self.change(app, |_| {});
        true
    }
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
        })
}

/// Looks for a newer version. `asked` says that the user asked and is looking at the answer.
pub async fn check(app: &AppHandle, asked: bool) -> UpdateStatus {
    let updates = app.state::<Updates>();
    if !updates.begin(app, Phase::Checking) {
        return updates.status();
    }
    let looked = match app.updater() {
        Ok(updater) => updater.check().await,
        Err(error) => Err(error),
    };
    match looked {
        Ok(found) => {
            let version = found.as_ref().map(|update| update.version.clone());
            match &version {
                Some(version) => log::info!("version {version} is available"),
                None => log::info!("there is no newer version"),
            }
            *updates.found.lock().await = found;
            tell(app, version.clone(), asked);
            updates.change(app, |status| {
                status.phase = Phase::Idle;
                status.available = version;
                status.checked_at = Some(unix_now());
                status.failure = None;
                status.failed_step = None;
            })
        }
        Err(error) => {
            log::warn!("looking for an update failed: {error}");
            updates.change(app, |status| {
                status.phase = Phase::Idle;
                status.failure = Some(error.to_string());
                status.failed_step = Some(Step::Check);
            })
        }
    }
}

/// Says with a notification that there is a newer version, once for each version: the app may
/// run for weeks with its window closed. With nothing newer, takes back what was said.
fn tell(app: &AppHandle, version: Option<String>, asked: bool) {
    let Ok(backend) = app.state::<AppState>().backend().map(Arc::clone) else {
        return;
    };
    tauri::async_runtime::spawn_blocking(move || {
        let Some(version) = version else {
            backend.notifier.withdraw_update();
            return;
        };
        if backend.store.setting(TOLD_KEY).ok().flatten().as_deref() == Some(version.as_str()) {
            return;
        }
        // The user who asked has the answer in front of them.
        if asked || backend.notifier.announce_update(&version).is_ok() {
            if let Err(error) = backend.store.set_setting(TOLD_KEY, &version) {
                log::warn!("the history could not be written: {error}");
            }
        }
    });
}

/// Downloads the newer version and installs it, then starts the app again. Returns only if that
/// failed.
pub async fn install(app: &AppHandle) -> CommandResult<()> {
    let updates = app.state::<Updates>();
    if !updates.begin(app, Phase::Downloading) {
        return if updates.status().supported {
            // Under way already: whoever started it is told how it goes.
            Ok(())
        } else {
            Err(CommandError::new(
                "updateUnavailable",
                "a development build does not update itself",
            ))
        };
    }
    let failed = |error: String| {
        mark_restart(app, false);
        updates.change(app, |status| {
            status.phase = Phase::Idle;
            status.failure = Some(error.clone());
            status.failed_step = Some(Step::Install);
        });
        CommandError::new("update", error)
    };

    // The look that found it may have been made by a copy of the app that has ended since.
    let kept = updates.found.lock().await.take();
    let update = match kept {
        Some(update) => update,
        None => {
            let looked = match app.updater() {
                Ok(updater) => updater.check().await,
                Err(error) => Err(error),
            };
            match looked {
                Ok(Some(update)) => update,
                Ok(None) => {
                    updates.change(app, |status| status.available = None);
                    return Err(failed("there is no newer version".to_owned()));
                }
                Err(error) => return Err(failed(error.to_string())),
            }
        }
    };

    updates.change(app, |status| {
        status.available = Some(update.version.clone());
        status.downloaded = 0;
        status.total = None;
        status.failure = None;
        status.failed_step = None;
    });
    let mut downloaded = 0_u64;
    let mut told_at = Instant::now();
    let installed = update
        .download_and_install(
            |chunk, total| {
                downloaded += chunk as u64;
                if told_at.elapsed() >= PROGRESS_EVERY {
                    told_at = Instant::now();
                    updates.change(app, |status| {
                        status.downloaded = downloaded;
                        status.total = total;
                    });
                }
            },
            || {
                // From here on the app may end at any moment: on Windows the installer ends it.
                mark_restart(app, true);
                updates.change(app, |status| status.phase = Phase::Installing);
            },
        )
        .await;
    match installed {
        // Windows does not get here: its installer has ended the app and starts the new one.
        Ok(()) => app.restart(),
        Err(error) => {
            *updates.found.lock().await = Some(update);
            Err(failed(error.to_string()))
        }
    }
}

/// Notes that the app is about to start again because of an update, or that it is not after all.
fn mark_restart(app: &AppHandle, restarting: bool) {
    let Ok(backend) = app.state::<AppState>().backend().map(Arc::clone) else {
        return;
    };
    let written = backend
        .store
        .set_setting(RESTART_KEY, if restarting { "1" } else { "0" });
    if let Err(error) = written {
        log::warn!("the history could not be written: {error}");
    }
}

/// Whether the app is starting because it was just updated. Asked once: the answer is forgotten.
pub fn restarted_after_update(app: &AppHandle) -> bool {
    let Ok(backend) = app.state::<AppState>().backend().map(Arc::clone) else {
        return false;
    };
    let restarted = backend.store.setting(RESTART_KEY).ok().flatten().as_deref() == Some("1");
    if restarted {
        let _ = backend.store.set_setting(RESTART_KEY, "0");
    }
    restarted
}

/// Looks for a newer version shortly after the app's start and every six hours from then on.
pub fn start(app: &AppHandle) {
    app.manage(Updates::new(app));
    if cfg!(debug_assertions) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK_AFTER).await;
        loop {
            check(&app, false).await;
            tokio::time::sleep(CHECK_EVERY).await;
        }
    });
}

#[tauri::command]
pub async fn update_status(app: AppHandle) -> CommandResult<UpdateStatus> {
    Ok(app.state::<Updates>().status())
}

#[tauri::command]
pub async fn update_check(app: AppHandle) -> CommandResult<UpdateStatus> {
    Ok(check(&app, true).await)
}

#[tauri::command]
pub async fn update_install(app: AppHandle) -> CommandResult<()> {
    install(&app).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pages read these names (app/types/backend.ts).
    #[test]
    fn the_status_is_spelled_as_the_pages_read_it() {
        let status = UpdateStatus {
            supported: true,
            current: "0.1.0".to_owned(),
            available: Some("0.1.1".to_owned()),
            phase: Phase::Downloading,
            checked_at: Some(1_800_000_000),
            downloaded: 512,
            total: Some(2048),
            failure: Some("no route to host".to_owned()),
            failed_step: Some(Step::Check),
        };
        assert_eq!(
            serde_json::json!(ShellEvent::Update { status }),
            serde_json::json!({
                "type": "update",
                "status": {
                    "supported": true,
                    "current": "0.1.0",
                    "available": "0.1.1",
                    "phase": "downloading",
                    "checkedAt": 1_800_000_000,
                    "downloaded": 512,
                    "total": 2048,
                    "failure": "no route to host",
                    "failedStep": "check",
                },
            })
        );
    }
}
