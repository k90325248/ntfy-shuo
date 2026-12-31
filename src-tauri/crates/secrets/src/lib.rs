//! Where passwords and access tokens are kept (docs/requirements.md §4.1).
//!
//! - **Windows**: the Credential Manager, where the user can see and remove them.
//! - **macOS**: a file encrypted with a key made from this computer's hardware id. The Keychain
//!   is not used, because it asks for the user's password after every update of an app that is
//!   not signed with a paid certificate. The file keeps the secrets out of backups and out of a
//!   settings folder passed on by mistake: it cannot be read on another computer. It does not
//!   keep them from a program that runs as the user on this one.

use std::path::Path;

#[cfg(not(windows))]
mod file;
#[cfg(windows)]
mod windows;

#[cfg(not(windows))]
use file::FileVault as Platform;
#[cfg(windows)]
use windows::CredentialManager as Platform;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum VaultError {
    /// What is kept cannot be read: it was written on another computer, or has been damaged.
    #[error("the kept secrets cannot be read on this computer")]
    Unreadable,
    #[error("{0}")]
    System(String),
    #[error("the secret is too long to keep")]
    TooLong,
}

/// The secrets of this app, each under a key of the caller's choosing.
pub struct Vault(Platform);

impl Vault {
    /// `folder` is where the secrets go on a system that has no store of its own for them.
    /// `name` sets this app's secrets apart from others', and a development build's from the
    /// installed app's.
    pub fn open(folder: &Path, name: &str) -> Self {
        Self(Platform::open(folder, name))
    }

    pub fn get(&self, key: &str) -> Result<Option<String>, VaultError> {
        self.0.get(key)
    }

    pub fn set(&self, key: &str, secret: &str) -> Result<(), VaultError> {
        self.0.set(key, secret)
    }

    /// Forgets a secret. Having none under the key is not an error.
    pub fn remove(&self, key: &str) -> Result<(), VaultError> {
        self.0.remove(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same on every system, against the real thing: the Credential Manager on Windows.
    #[test]
    fn a_secret_is_kept_replaced_and_forgotten() {
        let folder =
            std::env::temp_dir().join(format!("ntfy-shuo-vault-{:016x}", fastrand::u64(..)));
        std::fs::create_dir_all(&folder).unwrap();
        let name = format!("Ntfy Shuo test {:08x}", fastrand::u32(..));
        let vault = Vault::open(&folder, &name);
        let first = "https://ntfy.example.com";
        let second = "https://ntfy.example.org:8443";

        assert_eq!(vault.get(first), Ok(None));
        vault.set(first, "tk_first").unwrap();
        vault
            .set(second, "密碼 with spaces & symbols \u{1f511}")
            .unwrap();
        assert_eq!(vault.get(first), Ok(Some("tk_first".to_owned())));
        vault.set(first, "tk_newer").unwrap();
        assert_eq!(vault.get(first), Ok(Some("tk_newer".to_owned())));

        // Another program run finds them again.
        let reopened = Vault::open(&folder, &name);
        assert_eq!(reopened.get(first), Ok(Some("tk_newer".to_owned())));
        assert_eq!(
            reopened.get(second),
            Ok(Some("密碼 with spaces & symbols \u{1f511}".to_owned()))
        );
        // Under another name they are not there.
        assert_eq!(
            Vault::open(&folder, &format!("{name} (dev)")).get(first),
            Ok(None)
        );

        vault.remove(first).unwrap();
        vault.remove(first).unwrap();
        assert_eq!(vault.get(first), Ok(None));
        assert_eq!(Vault::open(&folder, &name).get(first), Ok(None));
        vault.remove(second).unwrap();
        assert_eq!(vault.get(second), Ok(None));
        let _ = std::fs::remove_dir_all(&folder);
    }
}
