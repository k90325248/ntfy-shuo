//! One encrypted file for all the secrets kept under a name, for a system whose own store cannot
//! be used.
//!
//! The key is not kept anywhere. It is made anew each time from this computer's hardware id and
//! a random salt in the file, so the file is of no use on another computer. A program that runs
//! as the user on this one can make the same key.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use base64::Engine as _;
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, CHACHA20_POLY1305, NONCE_LEN};
use ring::hkdf::{Salt, HKDF_SHA256};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};

use crate::VaultError;

const FILE_SUFFIX: &str = ".secrets.json";
const VERSION: u32 = 1;
const SALT_LEN: usize = 32;
/// Ties a key to its purpose: this file, in this version.
const PURPOSE: &[u8] = b"ntfy-shuo secrets file v1";

/// The file as it is written.
#[derive(Serialize, Deserialize)]
struct Sealed {
    version: u32,
    salt: String,
    nonce: String,
    /// The secrets as JSON, encrypted.
    secrets: String,
}

type Secrets = BTreeMap<String, String>;

pub struct FileVault {
    path: PathBuf,
    name: String,
    machine: Vec<u8>,
    /// The secrets once read, so that the file is read once.
    secrets: Mutex<Option<Secrets>>,
}

fn base64() -> base64::engine::GeneralPurpose {
    base64::engine::general_purpose::STANDARD
}

fn system(error: impl std::fmt::Display) -> VaultError {
    VaultError::System(error.to_string())
}

impl FileVault {
    pub fn open(folder: &Path, name: &str) -> Self {
        Self::for_machine(folder, name, machine_id())
    }

    fn for_machine(folder: &Path, name: &str, machine: Vec<u8>) -> Self {
        Self {
            path: folder.join(file_name(name)),
            name: name.to_owned(),
            machine,
            secrets: Mutex::new(None),
        }
    }

    fn key(&self, salt: &[u8]) -> Result<LessSafeKey, VaultError> {
        let material = [self.machine.as_slice(), self.name.as_bytes()].concat();
        let key = Salt::new(HKDF_SHA256, salt)
            .extract(&material)
            .expand(&[PURPOSE], &CHACHA20_POLY1305)
            .map(UnboundKey::from)
            .map_err(|_| system("no key could be made"))?;
        Ok(LessSafeKey::new(key))
    }

    fn read(&self) -> Result<Secrets, VaultError> {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Secrets::new()),
            Err(error) => return Err(system(error)),
        };
        let sealed: Sealed = serde_json::from_str(&text).map_err(|_| VaultError::Unreadable)?;
        if sealed.version != VERSION {
            return Err(VaultError::Unreadable);
        }
        let decode = |text: &str| base64().decode(text).map_err(|_| VaultError::Unreadable);
        let salt = decode(&sealed.salt)?;
        let nonce = Nonce::try_assume_unique_for_key(&decode(&sealed.nonce)?)
            .map_err(|_| VaultError::Unreadable)?;
        let mut secrets = decode(&sealed.secrets)?;
        let opened = self
            .key(&salt)?
            .open_in_place(nonce, Aad::from(PURPOSE), &mut secrets)
            .map_err(|_| VaultError::Unreadable)?;
        serde_json::from_slice(opened).map_err(|_| VaultError::Unreadable)
    }

    fn write(&self, secrets: &Secrets) -> Result<(), VaultError> {
        let random = SystemRandom::new();
        // A new salt, and so a new key, for every writing: no nonce is ever used twice.
        let mut salt = [0u8; SALT_LEN];
        let mut nonce = [0u8; NONCE_LEN];
        random
            .fill(&mut salt)
            .and_then(|()| random.fill(&mut nonce))
            .map_err(|_| system("no random numbers to be had"))?;
        let mut sealed = serde_json::to_vec(secrets).map_err(system)?;
        self.key(&salt)?
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(PURPOSE),
                &mut sealed,
            )
            .map_err(|_| system("the secrets could not be encrypted"))?;
        let file = serde_json::to_string(&Sealed {
            version: VERSION,
            salt: base64().encode(salt),
            nonce: base64().encode(nonce),
            secrets: base64().encode(sealed),
        })
        .map_err(system)?;

        if let Some(folder) = self.path.parent() {
            fs::create_dir_all(folder).map_err(system)?;
        }
        // Written beside the file and moved over it, so that a crash leaves the old one whole.
        let partial = self.path.with_extension("json.new");
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            // For the user's eyes only.
            options.mode(0o600);
        }
        let written = options
            .open(&partial)
            .and_then(|mut partial| {
                partial.write_all(file.as_bytes())?;
                partial.sync_all()
            })
            .and_then(|()| fs::rename(&partial, &self.path));
        written.map_err(|error| {
            let _ = fs::remove_file(&partial);
            system(error)
        })
    }

    /// Runs `change` on the secrets, and writes them back if it says they changed. `forgiving`
    /// lets a file that cannot be read count as empty.
    fn with<T>(
        &self,
        forgiving: bool,
        change: impl FnOnce(&mut Secrets) -> (T, bool),
    ) -> Result<T, VaultError> {
        let mut kept = self.secrets.lock().unwrap_or_else(PoisonError::into_inner);
        let mut secrets = match self.read() {
            Ok(secrets) => secrets,
            // What cannot be read cannot be kept either: writing starts afresh.
            Err(VaultError::Unreadable) if forgiving => Secrets::new(),
            Err(error) => return Err(error),
        };
        let (result, changed) = change(&mut secrets);
        if changed {
            self.write(&secrets)?;
        }
        *kept = Some(secrets);
        Ok(result)
    }

    pub fn get(&self, key: &str) -> Result<Option<String>, VaultError> {
        if let Some(secrets) = &*self.secrets.lock().unwrap_or_else(PoisonError::into_inner) {
            return Ok(secrets.get(key).cloned());
        }
        self.with(false, |secrets| (secrets.get(key).cloned(), false))
    }

    pub fn set(&self, key: &str, secret: &str) -> Result<(), VaultError> {
        self.with(true, |secrets| {
            let changed =
                secrets.insert(key.to_owned(), secret.to_owned()).as_deref() != Some(secret);
            ((), changed)
        })
    }

    pub fn remove(&self, key: &str) -> Result<(), VaultError> {
        self.with(true, |secrets| ((), secrets.remove(key).is_some()))
    }
}

/// The file for the secrets kept under `name`: the name in lower case, with whatever is neither
/// a letter nor a digit turned into dashes.
fn file_name(name: &str) -> String {
    let mut slug = String::new();
    for character in name.chars().flat_map(char::to_lowercase) {
        if character.is_alphanumeric() {
            slug.push(character);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    format!("{}{FILE_SUFFIX}", slug.trim_end_matches('-'))
}

/// What tells this computer from every other. Empty when the system will not say, which leaves
/// the file readable anywhere: scrambled, and no more.
#[cfg(target_os = "macos")]
fn machine_id() -> Vec<u8> {
    use std::ffi::{c_int, c_long};

    #[repr(C)]
    struct Timespec {
        seconds: c_long,
        nanoseconds: c_long,
    }
    extern "C" {
        /// The hardware UUID, as System Information shows it.
        fn gethostuuid(id: *mut u8, wait: *const Timespec) -> c_int;
    }

    let mut id = [0u8; 16];
    let wait = Timespec {
        seconds: 5,
        nanoseconds: 0,
    };
    // SAFETY: `id` is the 16 bytes the call fills in, and `wait` is a valid timespec; both
    // outlive the call.
    if unsafe { gethostuuid(id.as_mut_ptr(), &wait) } == 0 {
        id.to_vec()
    } else {
        Vec::new()
    }
}

/// The app is not released for these systems; this serves development and the tests.
#[cfg(not(target_os = "macos"))]
fn machine_id() -> Vec<u8> {
    fs::read("/etc/machine-id").unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The file of a vault named "Ntfy Shuo".
    const TEST_FILE: &str = "ntfy-shuo.secrets.json";

    fn folder() -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("ntfy-shuo-file-vault-{:016x}", fastrand::u64(..)));
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn every_name_has_a_file_of_its_own() {
        assert_eq!(file_name("Ntfy Shuo"), TEST_FILE);
        assert_eq!(file_name("Ntfy Shuo (dev)"), "ntfy-shuo-dev.secrets.json");
        assert_eq!(file_name("../../etc"), "etc.secrets.json");
        assert_eq!(file_name(""), ".secrets.json");
    }

    #[test]
    fn this_computer_can_be_told_from_others() {
        let id = machine_id();
        assert!(!id.is_empty());
        assert_eq!(id, machine_id());
        assert!(id.iter().any(|byte| *byte != 0));
    }

    #[test]
    fn the_file_shows_neither_secrets_nor_where_they_are_for() {
        let folder = folder();
        let vault = FileVault::open(&folder, "Ntfy Shuo");
        vault
            .set("https://ntfy.example.com", "tk_veryrecognisable")
            .unwrap();
        let file = fs::read_to_string(folder.join(TEST_FILE)).unwrap();
        assert!(!file.contains("tk_veryrecognisable"));
        assert!(!file.contains("ntfy.example.com"));
        assert!(!file.contains(&base64().encode("tk_veryrecognisable")));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(folder.join(TEST_FILE))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        // Writing the same secret again leaves the file alone; a new one rewrites all of it.
        vault
            .set("https://ntfy.example.com", "tk_veryrecognisable")
            .unwrap();
        assert_eq!(fs::read_to_string(folder.join(TEST_FILE)).unwrap(), file);
        vault.set("https://ntfy.example.com", "tk_another").unwrap();
        let rewritten: Sealed =
            serde_json::from_str(&fs::read_to_string(folder.join(TEST_FILE)).unwrap()).unwrap();
        let before: Sealed = serde_json::from_str(&file).unwrap();
        assert_ne!(rewritten.salt, before.salt);
        assert_ne!(rewritten.nonce, before.nonce);
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_file_from_another_computer_cannot_be_read() {
        let folder = folder();
        let here = FileVault::for_machine(&folder, "Ntfy Shuo", b"this computer".to_vec());
        here.set("https://ntfy.example.com", "tk_here").unwrap();

        let elsewhere = FileVault::for_machine(&folder, "Ntfy Shuo", b"another computer".to_vec());
        assert_eq!(
            elsewhere.get("https://ntfy.example.com"),
            Err(VaultError::Unreadable)
        );
        // Signing in again there starts the file afresh.
        elsewhere
            .set("https://ntfy.example.com", "tk_elsewhere")
            .unwrap();
        assert_eq!(
            elsewhere.get("https://ntfy.example.com"),
            Ok(Some("tk_elsewhere".to_owned()))
        );
        let back = FileVault::for_machine(&folder, "Ntfy Shuo", b"this computer".to_vec());
        assert_eq!(
            back.get("https://ntfy.example.com"),
            Err(VaultError::Unreadable)
        );
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_damaged_file_is_not_taken_for_an_empty_one() {
        let folder = folder();
        let vault = FileVault::open(&folder, "Ntfy Shuo");
        vault.set("https://ntfy.example.com", "tk_kept").unwrap();
        let path = folder.join(TEST_FILE);
        for damaged in [
            String::from("not json"),
            fs::read_to_string(&path)
                .unwrap()
                .replacen("\"version\":1", "\"version\":2", 1),
            {
                // One character of the encrypted part changed.
                let mut sealed: Sealed =
                    serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
                let flipped = if sealed.secrets.starts_with('A') {
                    "B"
                } else {
                    "A"
                };
                sealed.secrets.replace_range(0..1, flipped);
                serde_json::to_string(&sealed).unwrap()
            },
        ] {
            fs::write(&path, &damaged).unwrap();
            let reopened = FileVault::open(&folder, "Ntfy Shuo");
            assert_eq!(
                reopened.get("https://ntfy.example.com"),
                Err(VaultError::Unreadable),
                "{damaged}"
            );
        }
        let _ = fs::remove_dir_all(&folder);
    }
}
