//! The system's notification and widget APIs. On macOS they are in native/macos/Bridge.swift,
//! linked as a static library by build.rs; on Windows, toasts through tauri-winrt-notification. Every call here may block, so none belongs on the main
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

#[cfg(windows)]
mod imp {
    use super::*;
    use std::path::Path;
    use tauri_winrt_notification::{Duration, Toast, ToastDismissalReason};

    pub fn init() {}

    /// Windows asks the user for no permission.
    pub fn notify_status() -> Value {
        json!({ "ok": true, "status": "notRequired" })
    }

    pub fn notify_authorize() -> Value {
        json!({ "ok": true, "granted": true })
    }

    /// A toast's source is `appId`, the AppUserModelID the installer gave the Start menu shortcut,
    /// or PowerShell's when `powershell` is set: Windows shows no toast from an unregistered source.
    /// Clicks and dismissals arrive only while this process runs and the toast is on screen: once
    /// it has moved to the notification center, a click removes it and tells the app nothing.
    /// With `links`, the clicks come back as links instead (`post_with_links`).
    pub fn notify_post(payload: &Value) -> Value {
        let text = |key: &str| payload[key].as_str().unwrap_or_default();
        if payload["links"] == json!(true) {
            return match post_with_links(payload) {
                Ok(()) => json!({ "ok": true, "source": text("appId"), "links": true }),
                Err(error) => json!({ "ok": false, "error": error.to_string() }),
            };
        }
        let source = if payload["powershell"] == json!(true) {
            Toast::POWERSHELL_APP_ID
        } else {
            text("appId")
        };
        let mut toast = Toast::new(source)
            .title(text("title"))
            .text1(text("subtitle"))
            .text2(text("body"))
            .duration(Duration::Short)
            .launch("default");
        if let Some(image) = payload["image"].as_str() {
            toast = toast.hero(Path::new(image), "");
        }
        for action in payload["actions"].as_array().into_iter().flatten() {
            let field = |key: &str| action[key].as_str().unwrap_or_default();
            toast = toast.add_button(field("title"), field("id"));
        }
        let (clicked, dismissed) = (text("id").to_owned(), text("id").to_owned());
        let shown = toast
            .on_activated(move |action| {
                crate::notification_action(
                    clicked.clone(),
                    action.unwrap_or_else(|| "default".to_owned()),
                );
                Ok(())
            })
            .on_dismissed(move |reason| {
                let reason = if reason == Some(ToastDismissalReason::UserCanceled) {
                    "dismiss"
                } else if reason == Some(ToastDismissalReason::TimedOut) {
                    "timeout"
                } else {
                    "hidden"
                };
                crate::notification_action(dismissed.clone(), reason.to_owned());
                Ok(())
            })
            .show();
        match shown {
            Ok(()) => json!({ "ok": true, "source": source }),
            Err(error) => json!({ "ok": false, "error": error.to_string() }),
        }
    }

    /// The same toast, except that its body and its buttons open `ntfyshuo://notification/<id>/<action>`
    /// links instead of calling back into this process. Windows opens a link whether the toast is
    /// on screen or in the notification center, and starts the app if it is not running; the link
    /// then arrives like any other link to the app.
    fn post_with_links(payload: &Value) -> windows::core::Result<()> {
        use windows::core::{h, HSTRING};
        use windows::Data::Xml::Dom::XmlDocument;
        use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};

        let text = |key: &str| payload[key].as_str().unwrap_or_default();
        let link = |action: &str| {
            HSTRING::from(format!("ntfyshuo://notification/{}/{action}", text("id")))
        };

        let document = XmlDocument::new()?;
        let toast = document.CreateElement(h!("toast"))?;
        toast.SetAttribute(h!("duration"), h!("short"))?;
        toast.SetAttribute(h!("activationType"), h!("protocol"))?;
        toast.SetAttribute(h!("launch"), &link("default"))?;

        let visual = document.CreateElement(h!("visual"))?;
        let binding = document.CreateElement(h!("binding"))?;
        binding.SetAttribute(h!("template"), h!("ToastGeneric"))?;
        if let Some(image) = payload["image"].as_str() {
            let element = document.CreateElement(h!("image"))?;
            element.SetAttribute(h!("src"), &HSTRING::from(format!("file:///{image}")))?;
            element.SetAttribute(h!("placement"), h!("Hero"))?;
            binding.AppendChild(&element)?;
        }
        for key in ["title", "subtitle", "body"] {
            let element = document.CreateElement(h!("text"))?;
            element.SetInnerText(&HSTRING::from(text(key)))?;
            binding.AppendChild(&element)?;
        }
        visual.AppendChild(&binding)?;
        toast.AppendChild(&visual)?;

        let buttons = payload["actions"].as_array().map(Vec::as_slice).unwrap_or_default();
        if !buttons.is_empty() {
            let actions = document.CreateElement(h!("actions"))?;
            for button in buttons {
                let field = |key: &str| button[key].as_str().unwrap_or_default();
                let element = document.CreateElement(h!("action"))?;
                element.SetAttribute(h!("content"), &HSTRING::from(field("title")))?;
                element.SetAttribute(h!("activationType"), h!("protocol"))?;
                element.SetAttribute(h!("arguments"), &link(field("id")))?;
                actions.AppendChild(&element)?;
            }
            toast.AppendChild(&actions)?;
        }
        document.AppendChild(&toast)?;

        let notification = ToastNotification::CreateToastNotification(&document)?;
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(text("appId")))?
            .Show(&notification)
    }

    pub fn widget_reload() {}

    pub fn widget_state() -> Value {
        json!({ "ok": false, "error": "no widget on Windows" })
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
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
