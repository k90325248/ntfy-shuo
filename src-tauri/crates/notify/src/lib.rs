//! System notifications, each system's own way: UserNotifications on macOS, through a Swift half
//! (native/Bridge.swift), and toast notifications on Windows. Tauri's notification plugin is not
//! used: it shows no pictures on a desktop.
//!
//! The two systems report a press differently. macOS calls back into the app that is running,
//! and starts it first if it is not: [`listen`]. On Windows a notification can only bring the
//! app back reliably by opening a link, so the notification itself and each of its buttons are
//! links of the app's own scheme ([`Links`]), which reach the app like any other link.
//!
//! Everything here may wait for the system, so none of it belongs on the main thread.

mod links;
#[cfg_attr(not(windows), allow(dead_code))]
mod toast;

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod system;
#[cfg(windows)]
#[path = "windows.rs"]
mod system;
#[cfg(not(any(target_os = "macos", windows)))]
mod system {
    //! A system the app is not made for: there are no notifications.
    use super::*;

    pub struct Center;

    impl Center {
        pub fn new(_app_id: &str, _links: Links) -> Self {
            Self
        }

        pub fn permission(&self) -> Permission {
            Permission::Unavailable
        }

        pub fn ask_permission(&self) -> Permission {
            Permission::Unavailable
        }

        pub fn post(&self, _notice: &Notice) -> Result<(), NotifyError> {
            Err(NotifyError::Unavailable)
        }

        pub fn withdraw(&self, _tags: &[String]) {}

        pub fn withdraw_group(&self, _group: &str) {}
    }

    pub fn listen(_handler: Box<dyn Fn(Pressed) + Send + Sync>) {}
}

use std::path::PathBuf;

pub use links::{new_code, Links};

/// What a press on the notification itself is called, as opposed to one on a button.
pub const OPEN: &str = "open";

/// The group of the notifications that belong to none.
#[cfg(windows)]
pub(crate) const NO_GROUP: &str = "app";

/// A notification to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// Names the notification. One with the same tag takes the place of the one that is shown.
    pub tag: String,
    /// What the notification is shown together with in the notification center.
    pub group: Option<Group>,
    /// Without one, the group's title is the title.
    pub title: Option<String>,
    pub body: String,
    /// A picture to show: a PNG, JPEG or GIF file, named as one.
    pub image: Option<PathBuf>,
    pub buttons: Vec<Button>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Button {
    /// What a press on the button is reported as.
    pub action: String,
    pub label: String,
}

/// A press on a notification or on one of its buttons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pressed {
    pub tag: String,
    /// [`OPEN`] for the notification itself, otherwise the button's action.
    pub action: String,
}

/// Whether the system shows the app's notifications.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    Allowed,
    /// Turned off, by the user or by whoever manages the computer.
    Denied,
    /// macOS has not asked the user yet.
    NotAsked,
    /// This copy cannot show any: on macOS one that is not an app bundle, on Windows one that
    /// was not installed. Both are what a development build is.
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NotifyError {
    #[error("this copy of the app cannot show notifications")]
    Unavailable,
    #[error("notifications are turned off for the app")]
    Denied,
    #[error("{0}")]
    System(String),
}

/// The system's notification center, as the app uses it.
pub struct Center(system::Center);

impl Center {
    /// `app_id` is what Windows knows the app's notifications by: the AppUserModelID the
    /// installer gave the Start menu shortcut. `links` are what a press opens on Windows.
    pub fn new(app_id: &str, links: Links) -> Self {
        Self(system::Center::new(app_id, links))
    }

    pub fn permission(&self) -> Permission {
        self.0.permission()
    }

    /// Has macOS ask the user, if it has not yet, and waits for the answer. Windows asks nobody.
    pub fn ask_permission(&self) -> Permission {
        self.0.ask_permission()
    }

    /// Shows a notification, in place of the one with the same tag if there is one. On macOS
    /// the first one makes the system ask the user for permission, and this waits for the answer.
    pub fn post(&self, notice: &Notice) -> Result<(), NotifyError> {
        self.0.post(notice)
    }

    /// Takes notifications away, shown or kept in the notification center.
    pub fn withdraw(&self, tags: &[String]) {
        if !tags.is_empty() {
            self.0.withdraw(tags);
        }
    }

    /// Takes away every notification of a group.
    pub fn withdraw_group(&self, group: &str) {
        self.0.withdraw_group(group);
    }
}

/// Has presses on macOS notifications reported to `handler`. To hear the press that started the
/// app, this must be called before the app has finished launching: first thing in `main`. Only
/// the first call counts. On Windows presses arrive as links instead ([`Links::read`]).
pub fn listen(handler: impl Fn(Pressed) + Send + Sync + 'static) {
    system::listen(Box::new(handler));
}
