//! What Ntfy Shuo does without a window: ntfy servers, the messages they send and the history
//! kept of them. Nothing here depends on Tauri, so all of it builds and is tested on any system.

pub mod client;
pub mod engine;
pub mod message;
pub mod server;
pub mod store;
