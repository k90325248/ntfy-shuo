//! The desktop shell of Ntfy Shuo: its window and the commands the pages call. What needs no
//! window is in `crates/core`.

/// Which system draws the window: the pages lay out their title bar after it.
#[tauri::command]
fn desktop_platform() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else {
        "windows"
    }
}

/// `--self-check` prints what this build is and exits without opening a window: for checking that
/// a build starts on a machine nobody is sitting at (scripts/release/check-macos.sh).
pub fn self_check() {
    let report = serde_json::json!({
        "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
    });
    println!("{report:#}");
}

pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![desktop_platform])
        .run(tauri::generate_context!())
        .expect("cannot start Ntfy Shuo");
}
