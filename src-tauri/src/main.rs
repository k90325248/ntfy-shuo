// No console window behind the app on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if std::env::args().any(|argument| argument == "--self-check") {
        return ntfy_shuo_lib::self_check();
    }
    ntfy_shuo_lib::run()
}
