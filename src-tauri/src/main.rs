//! Verification build: answers whether an app signed without an Apple Developer ID can show
//! notifications with buttons and images and feed a desktop widget (docs/requirements.md §7).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod native;

use serde_json::{json, Value};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_deep_link::DeepLinkExt;
use tauri_plugin_updater::UpdaterExt;

static APP: OnceLock<AppHandle> = OnceLock::new();
/// Windows: whether the `ntfyshuo://` scheme already pointed at this copy when it started, which
/// is the installer's doing.
static SCHEME_AT_START: OnceLock<bool> = OnceLock::new();
static WRITES: AtomicU64 = AtomicU64::new(0);

/// The image attached to the test notification.
const TEST_IMAGE: &[u8] = include_bytes!("../icons/128x128@2x.png");

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

async fn blocking(work: impl FnOnce() -> Value + Send + 'static) -> Value {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .unwrap_or_else(|error| json!({ "ok": false, "error": error.to_string() }))
}

/// A notification's click or button, from the system: shown in the window's log.
pub fn notification_action(id: String, action: String) {
    let Some(app) = APP.get() else { return };
    if action == "default" {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.show();
            let _ = window.set_focus();
        }
    }
    let _ = app.emit("notify-action", json!({ "id": id, "action": action }));
}

fn run(program: &str, args: &[&str]) -> String {
    let mut command = Command::new(program);
    command.args(args);
    #[cfg(windows)]
    {
        // No console window flashing up behind the app (CREATE_NO_WINDOW)
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    match command.output() {
        Ok(out) => format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
        .trim()
        .to_owned(),
        Err(error) => error.to_string(),
    }
}

/// Where this copy runs from and how it is signed, for the tester to report.
#[tauri::command]
async fn environment(app: AppHandle) -> Value {
    let version = app.package_info().version.to_string();
    let identifier = app.config().identifier.clone();
    blocking(move || {
        let executable = std::env::current_exe().unwrap_or_default();
        let bundle = if cfg!(target_os = "macos") {
            // <bundle>.app/Contents/MacOS/<executable>
            executable.ancestors().nth(3).unwrap_or(&executable).to_string_lossy().into_owned()
        } else {
            executable.to_string_lossy().into_owned()
        };
        let mut out = json!({ "version": version, "identifier": identifier, "os": std::env::consts::OS, "bundle": bundle });
        if let Some(registered) = SCHEME_AT_START.get() {
            out["scheme"] = json!(if *registered { "安裝檔已註冊" } else { "安裝檔沒有註冊，由 App 補上" });
        }
        if cfg!(windows) {
            // `ver` prints "Microsoft Windows [Version 10.0.x.y]" with the word in the system's own
            // code page, which is not UTF-8 on every system, so only the number is kept.
            let ver = run("cmd", &["/C", "ver"]);
            let number = ver.rsplit(' ').next().unwrap_or_default().trim_end_matches(']');
            out["osVersion"] = json!(format!("Windows {number}"));
        }
        if cfg!(target_os = "macos") {
            let signature = run("/usr/bin/codesign", &["-dvv", &bundle]);
            let pick = |key: &str| {
                signature.lines().filter_map(|line| line.strip_prefix(key)).map(str::to_owned).collect::<Vec<_>>().join(", ")
            };
            out["osVersion"] = json!(run("/usr/bin/sw_vers", &["-productVersion"]));
            out["signature"] = json!(pick("Signature="));
            out["authority"] = json!(pick("Authority="));
            out["teamIdentifier"] = json!(pick("TeamIdentifier="));
            out["quarantine"] = json!(run("/usr/bin/xattr", &["-p", "com.apple.quarantine", &bundle]));
        }
        out
    })
    .await
}

#[tauri::command]
async fn notify_status() -> Value {
    blocking(native::notify_status).await
}

#[tauri::command]
async fn notify_authorize() -> Value {
    blocking(native::notify_authorize).await
}

/// A sample alert with up to three buttons and, if asked, an image. Windows only: `powershell`
/// sends it as PowerShell, to tell a toast Windows refuses from this app apart from one it cannot
/// show; `links` makes its body and buttons open `ntfyshuo://` links instead of calling back.
#[tauri::command]
async fn notify_test(
    app: AppHandle,
    buttons: usize,
    image: bool,
    powershell: Option<bool>,
    links: Option<bool>,
) -> Value {
    let identifier = app.config().identifier.clone();
    let cache = app
        .path()
        .app_cache_dir()
        .map_err(|error| error.to_string());
    blocking(move || {
        let mut payload = json!({
            "id": format!("test-{}", now_ms()),
            "title": "資料庫連線數超過上限",
            "subtitle": "系統告警",
            "body": "db-prod-01 目前 480/500，請盡快處理。",
            "thread": "alerts",
            // Windows only: the toast's source
            "appId": identifier,
            "powershell": powershell.unwrap_or(false),
            "links": links.unwrap_or(false),
        });
        let actions = [("view", "開啟連結"), ("http", "確認收到"), ("copy", "複製編號")];
        payload["actions"] = actions.iter().take(buttons).map(|(id, title)| json!({ "id": id, "title": title })).collect();
        if image {
            let path = match cache.and_then(|dir| {
                std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
                let path = dir.join("test-image.png");
                std::fs::write(&path, TEST_IMAGE).map_err(|error| error.to_string())?;
                Ok(path)
            }) {
                Ok(path) => path,
                Err(error) => return json!({ "ok": false, "error": format!("cannot write the test image: {error}") }),
            };
            payload["image"] = json!(path.to_string_lossy());
        }
        let mut out = native::notify_post(&payload);
        out["id"] = payload["id"].clone();
        out
    })
    .await
}

/// Writes the widget's data and asks macOS to redraw it. Each call changes the numbers, so a
/// redraw is visible.
#[tauri::command]
async fn widget_write(app: AppHandle) -> Value {
    let dir = app.path().app_data_dir().map_err(|error| error.to_string());
    blocking(move || {
        let count = WRITES.fetch_add(1, Ordering::Relaxed) + 1;
        let now = now_ms();
        let data = json!({
            "updatedAt": now,
            "unread": count,
            "messages": [
                { "id": "m3", "title": format!("第 {count} 次寫入：資料庫連線數超過上限"), "topic": "系統告警", "priority": 5, "time": now },
                { "id": "m2", "title": "每日弱點掃描：3 項高風險", "topic": "弱點掃描", "priority": 4, "time": now - 3_600_000 },
                { "id": "m1", "title": "新的使用者回饋", "topic": "使用者回饋", "priority": 3, "time": now - 86_400_000 },
            ],
        });
        let written = dir.and_then(|dir| {
            std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
            let path = dir.join("widget.json");
            std::fs::write(&path, data.to_string()).map_err(|error| error.to_string())?;
            Ok(path)
        });
        match written {
            Ok(path) => {
                native::widget_reload();
                json!({ "ok": true, "path": path.to_string_lossy(), "unread": count })
            }
            Err(error) => json!({ "ok": false, "error": error }),
        }
    })
    .await
}

#[tauri::command]
async fn widget_state() -> Value {
    blocking(native::widget_state).await
}

/// Whether a newer version is published (docs/requirements.md §7: does an update bring back the
/// security warning).
#[tauri::command]
async fn update_check(app: AppHandle) -> Value {
    let updater = match app.updater() {
        Ok(updater) => updater,
        Err(error) => return json!({ "ok": false, "error": error.to_string() }),
    };
    match updater.check().await {
        Ok(Some(update)) => {
            json!({ "ok": true, "available": true, "current": update.current_version, "version": update.version })
        }
        Ok(None) => json!({ "ok": true, "available": false }),
        Err(error) => json!({ "ok": false, "error": error.to_string() }),
    }
}

/// Downloads and installs the newer version, then restarts into it. Returns only on failure.
#[tauri::command]
async fn update_install(app: AppHandle) -> Value {
    let update = match app.updater() {
        Ok(updater) => updater.check().await,
        Err(error) => Err(error),
    };
    let update = match update {
        Ok(Some(update)) => update,
        Ok(None) => return json!({ "ok": false, "error": "no newer version" }),
        Err(error) => return json!({ "ok": false, "error": error.to_string() }),
    };
    match update.download_and_install(|_, _| {}, || {}).await {
        Ok(()) => app.restart(),
        Err(error) => json!({ "ok": false, "error": error.to_string() }),
    }
}

/// The links this copy was started with: a notification or a widget clicked while the app was
/// not running. The page asks once it has loaded, since it cannot hear a link that came before.
#[tauri::command]
fn launch_links(app: AppHandle) -> Value {
    match app.deep_link().get_current() {
        Ok(urls) => json!(urls.unwrap_or_default().iter().map(ToString::to_string).collect::<Vec<_>>()),
        Err(error) => json!({ "ok": false, "error": error.to_string() }),
    }
}

/// `--self-check` prints what the system says about notifications and widgets and exits, without
/// opening a window: for checking a build on a machine nobody is sitting at.
fn self_check() {
    let report = json!({
        "version": env!("CARGO_PKG_VERSION"),
        "notifications": native::notify_status(),
        "widgets": native::widget_state(),
    });
    println!("{report:#}");
}

fn main() {
    if std::env::args().any(|argument| argument == "--self-check") {
        return self_check();
    }
    let builder = tauri::Builder::default();
    // Before every other plugin, as it asks. Windows opens an ntfyshuo:// link by starting the
    // app again with the link as its argument: this makes that second copy hand the link to the
    // running one, which reports it like any opened link, and exit before it shows a window.
    #[cfg(windows)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|_app, _arguments, _directory| {}));
    builder
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let _ = APP.set(app.handle().clone());
            native::init();
            #[cfg(windows)]
            {
                // The installer registers the scheme. Registering again keeps the link test
                // meaningful if it did not; what it did is kept for the report.
                let _ = SCHEME_AT_START.set(app.deep_link().is_registered("ntfyshuo").unwrap_or(false));
                let _ = app.deep_link().register_all();
            }
            let handle = app.handle().clone();
            app.deep_link().on_open_url(move |event| {
                let urls: Vec<String> = event.urls().iter().map(ToString::to_string).collect();
                // A notification's body brings the app forward; its buttons do not
                if urls.iter().any(|url| url.starts_with("ntfyshuo://notification/") && url.ends_with("/default")) {
                    if let Some(window) = handle.get_webview_window("main") {
                        let _ = window.unminimize();
                        let _ = window.show();
                        let _ = window.set_focus();
                    }
                }
                let _ = handle.emit("deep-link", urls);
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            environment,
            notify_status,
            notify_authorize,
            notify_test,
            widget_write,
            widget_state,
            update_check,
            update_install,
            launch_links
        ])
        .run(tauri::generate_context!())
        .expect("cannot start Ntfy Shuo");
}
