//! The system's notification and widget APIs. On macOS they are in native/macos/Bridge.swift,
//! linked as a static library by build.rs. Every call here may block, so none belongs on the main
//! thread.
use serde_json::{json, Value};

#[cfg(target_os = "macos")]
mod imp {
    use super::*;
    use std::ffi::{c_char, CStr, CString};

    extern "C" {
        fn shuo_free(text: *mut c_char);
        fn shuo_notify_init(callback: extern "C" fn(*const c_char, *const c_char));
        fn shuo_notify_status() -> *mut c_char;
        fn shuo_notify_authorize() -> *mut c_char;
        fn shuo_notify_post(payload: *const c_char) -> *mut c_char;
        fn shuo_widget_reload();
        fn shuo_widget_state() -> *mut c_char;
    }

    /// The bridge's JSON reply, freeing its string.
    fn reply(text: *mut c_char) -> Value {
        if text.is_null() {
            return json!({ "ok": false, "error": "no reply" });
        }
        let owned = unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned();
        unsafe { shuo_free(text) };
        serde_json::from_str(&owned)
            .unwrap_or_else(|_| json!({ "ok": false, "error": "invalid reply" }))
    }

    extern "C" fn on_action(id: *const c_char, action: *const c_char) {
        let text = |pointer: *const c_char| {
            unsafe { CStr::from_ptr(pointer) }
                .to_string_lossy()
                .into_owned()
        };
        crate::notification_action(text(id), text(action));
    }

    pub fn init() {
        unsafe { shuo_notify_init(on_action) };
    }

    pub fn notify_status() -> Value {
        reply(unsafe { shuo_notify_status() })
    }

    pub fn notify_authorize() -> Value {
        reply(unsafe { shuo_notify_authorize() })
    }

    pub fn notify_post(payload: &Value) -> Value {
        let payload = CString::new(payload.to_string()).expect("JSON has no NUL");
        reply(unsafe { shuo_notify_post(payload.as_ptr()) })
    }

    pub fn widget_reload() {
        unsafe { shuo_widget_reload() };
    }

    pub fn widget_state() -> Value {
        reply(unsafe { shuo_widget_state() })
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::*;

    fn missing() -> Value {
        json!({ "ok": false, "error": "not implemented on this platform yet" })
    }

    pub fn init() {}

    pub fn notify_status() -> Value {
        missing()
    }

    pub fn notify_authorize() -> Value {
        missing()
    }

    pub fn notify_post(_payload: &Value) -> Value {
        missing()
    }

    pub fn widget_reload() {}

    pub fn widget_state() -> Value {
        missing()
    }
}

pub use imp::*;
