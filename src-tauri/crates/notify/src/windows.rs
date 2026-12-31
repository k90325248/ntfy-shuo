//! Toast notifications. Windows shows them under the name and icon of the Start menu shortcut
//! that carries the app's AppUserModelID, which the installer makes; a copy that was not
//! installed has none, and Windows shows nothing for it.

use windows::core::HSTRING;
use windows::Data::Xml::Dom::XmlDocument;
use windows::UI::Notifications::{
    NotificationSetting, ToastNotification, ToastNotificationManager, ToastNotifier,
};

use crate::toast::toast_xml;
use crate::{Links, Notice, NotifyError, Permission, Pressed, NO_GROUP};

pub struct Center {
    app_id: HSTRING,
    links: Links,
}

impl From<windows::core::Error> for NotifyError {
    fn from(error: windows::core::Error) -> Self {
        Self::System(error.to_string())
    }
}

impl Center {
    pub fn new(app_id: &str, links: Links) -> Self {
        Self {
            app_id: HSTRING::from(app_id),
            links,
        }
    }

    fn notifier(&self) -> windows::core::Result<ToastNotifier> {
        ToastNotificationManager::CreateToastNotifierWithId(&self.app_id)
    }

    pub fn permission(&self) -> Permission {
        match self.notifier().and_then(|notifier| notifier.Setting()) {
            Ok(NotificationSetting::Enabled) => Permission::Allowed,
            Ok(_) => Permission::Denied,
            // Windows does not know the app: there is no shortcut with its id.
            Err(_) => Permission::Unavailable,
        }
    }

    /// Windows asks nobody: an app's notifications are on until the user turns them off.
    pub fn ask_permission(&self) -> Permission {
        self.permission()
    }

    pub fn post(&self, notice: &Notice) -> Result<(), NotifyError> {
        let document = XmlDocument::new()?;
        document.LoadXml(&HSTRING::from(toast_xml(notice, &self.links)))?;
        let toast = ToastNotification::CreateToastNotification(&document)?;
        // A toast with the tag and group of one that is there takes its place.
        toast.SetTag(&HSTRING::from(notice.tag.as_str()))?;
        let group = notice.group.as_ref().map_or(NO_GROUP, |group| &group.id);
        toast.SetGroup(&HSTRING::from(group))?;
        self.notifier()?.Show(&toast)?;
        Ok(())
    }

    /// A toast can only be removed by its tag together with its group, so the notification
    /// center is asked what it holds: at most a few dozen toasts, however many tags there are.
    fn remove(&self, tags: &[String]) -> windows::core::Result<()> {
        let history = ToastNotificationManager::History()?;
        for toast in history.GetHistoryWithId(&self.app_id)? {
            let tag = toast.Tag()?;
            if tags.iter().any(|wanted| tag == wanted.as_str()) {
                history.RemoveGroupedTagWithId(&tag, &toast.Group()?, &self.app_id)?;
            }
        }
        Ok(())
    }

    pub fn withdraw(&self, tags: &[String]) {
        // A toast that stays is a small matter, and there is nobody to tell.
        let _ = self.remove(tags);
    }

    pub fn withdraw_group(&self, group: &str) {
        let _ = ToastNotificationManager::History()
            .and_then(|history| history.RemoveGroupWithId(&HSTRING::from(group), &self.app_id));
    }
}

/// Windows reports a press by opening a link.
pub fn listen(_handler: Box<dyn Fn(Pressed) + Send + Sync>) {}
