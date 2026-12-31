//! UserNotifications, through the Swift half in native/Bridge.swift: build.rs compiles it into
//! a static library that is linked in. macOS knows the app's notifications by its bundle, so a
//! copy that is no app bundle (`cargo run`, `tauri dev`) has none.

use std::ffi::{c_char, CStr, CString};
use std::sync::{Mutex, OnceLock, PoisonError};

use serde_json::{json, Value};

use crate::{Links, Notice, NotifyError, Permission, Pressed};

extern "C" {
    fn shuo_notify_listen(callback: extern "C" fn(*const c_char, *const c_char));
    fn shuo_notify_permission() -> i32;
    fn shuo_notify_ask() -> i32;
    fn shuo_notify_post(payload: *const c_char) -> *mut c_char;
    fn shuo_notify_withdraw(payload: *const c_char);
    fn shuo_notify_free(text: *mut c_char);
}

static HANDLER: OnceLock<Box<dyn Fn(Pressed) + Send + Sync>> = OnceLock::new();

extern "C" fn pressed(tag: *const c_char, action: *const c_char) {
    if tag.is_null() || action.is_null() {
        return;
    }
    // SAFETY: the Swift half passes two NUL-terminated strings that live until this returns.
    let text = |pointer: *const c_char| {
        unsafe { CStr::from_ptr(pointer) }
            .to_string_lossy()
            .into_owned()
    };
    if let Some(handler) = HANDLER.get() {
        handler(Pressed {
            tag: text(tag),
            action: text(action),
        });
    }
}

pub fn listen(handler: Box<dyn Fn(Pressed) + Send + Sync>) {
    if HANDLER.set(handler).is_ok() {
        // SAFETY: `pressed` matches the callback's C signature and is never unloaded.
        unsafe { shuo_notify_listen(pressed) };
    }
}

fn permission_of(answer: i32) -> Permission {
    match answer {
        0 => Permission::Allowed,
        1 => Permission::Denied,
        2 => Permission::NotAsked,
        _ => Permission::Unavailable,
    }
}

/// What is told to the Swift half. JSON writes a NUL out as an escape, so there is none in it.
fn payload(value: &Value) -> CString {
    CString::new(value.to_string()).expect("JSON holds no NUL")
}

pub struct Center {
    /// One notification at a time: showing one registers its buttons with the system by
    /// rewriting the whole list of them, and the first one waits for the user's permission.
    posting: Mutex<()>,
}

impl Center {
    pub fn new(_app_id: &str, _links: Links) -> Self {
        Self {
            posting: Mutex::new(()),
        }
    }

    pub fn permission(&self) -> Permission {
        // SAFETY: takes nothing and returns a plain number.
        permission_of(unsafe { shuo_notify_permission() })
    }

    pub fn ask_permission(&self) -> Permission {
        // SAFETY: as above.
        permission_of(unsafe { shuo_notify_ask() })
    }

    pub fn post(&self, notice: &Notice) -> Result<(), NotifyError> {
        // The topic names a message that has no title of its own; one that has shows the topic
        // below its title.
        let group_title = notice.group.as_ref().map(|group| group.title.as_str());
        let (title, subtitle) = match notice.title.as_deref().filter(|title| !title.is_empty()) {
            Some(title) => (title, group_title),
            None => (group_title.unwrap_or_default(), None),
        };
        let buttons: Vec<Value> = notice
            .buttons
            .iter()
            .map(|button| json!({ "action": button.action, "label": button.label }))
            .collect();
        let payload = payload(&json!({
            "tag": notice.tag,
            "thread": notice.group.as_ref().map(|group| group.id.as_str()),
            "title": title,
            "subtitle": subtitle,
            "body": notice.body,
            "image": notice.image.as_ref().map(|image| image.to_string_lossy()),
            "buttons": buttons,
        }));
        let _turn = self.posting.lock().unwrap_or_else(PoisonError::into_inner);
        // SAFETY: the payload is a NUL-terminated string that lives until the call returns. What
        // comes back is either null or a string the Swift half allocated, freed below.
        let failure = unsafe {
            let answer = shuo_notify_post(payload.as_ptr());
            if answer.is_null() {
                return Ok(());
            }
            let failure = CStr::from_ptr(answer).to_string_lossy().into_owned();
            shuo_notify_free(answer);
            failure
        };
        Err(match failure.as_str() {
            "unavailable" => NotifyError::Unavailable,
            "denied" => NotifyError::Denied,
            _ => NotifyError::System(failure),
        })
    }

    pub fn withdraw(&self, tags: &[String]) {
        let payload = payload(&json!({ "tags": tags }));
        // SAFETY: the payload is a NUL-terminated string that lives until the call returns.
        unsafe { shuo_notify_withdraw(payload.as_ptr()) };
    }

    pub fn withdraw_group(&self, group: &str) {
        let payload = payload(&json!({ "thread": group }));
        // SAFETY: as above.
        unsafe { shuo_notify_withdraw(payload.as_ptr()) };
    }
}
