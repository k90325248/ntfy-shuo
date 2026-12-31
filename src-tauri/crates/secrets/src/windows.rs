//! The Windows Credential Manager: one generic credential per secret, kept on this computer.

use std::path::Path;
use std::ptr;

use windows_sys::Win32::Foundation::{ERROR_NOT_FOUND, FILETIME};
use windows_sys::Win32::Security::Credentials::{
    CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_MAX_CREDENTIAL_BLOB_SIZE,
    CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
};

use crate::VaultError;

pub struct CredentialManager {
    /// What the credentials are listed under in the Credential Manager, before their key.
    name: String,
}

/// A string as Windows takes it: UTF-16, ended by a zero.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn system_error() -> std::io::Error {
    std::io::Error::last_os_error()
}

fn not_found(error: &std::io::Error) -> bool {
    error.raw_os_error() == Some(ERROR_NOT_FOUND as i32)
}

impl CredentialManager {
    pub fn open(_folder: &Path, name: &str) -> Self {
        Self {
            name: name.to_owned(),
        }
    }

    fn target(&self, key: &str) -> Vec<u16> {
        wide(&format!("{}: {key}", self.name))
    }

    pub fn get(&self, key: &str) -> Result<Option<String>, VaultError> {
        let target = self.target(key);
        let mut credential: *mut CREDENTIALW = ptr::null_mut();
        // SAFETY: `target` is a zero-ended string that outlives the call, and `credential` is a
        // valid place for the pointer the call hands back.
        let read = unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut credential) };
        if read == 0 {
            let error = system_error();
            return if not_found(&error) {
                Ok(None)
            } else {
                Err(VaultError::System(error.to_string()))
            };
        }
        // SAFETY: the call succeeded, so `credential` points to a credential whose blob is
        // `CredentialBlobSize` bytes long, until it is freed below. The bytes are copied first.
        let secret = unsafe {
            let credential = &*credential;
            if credential.CredentialBlob.is_null() {
                Vec::new()
            } else {
                std::slice::from_raw_parts(
                    credential.CredentialBlob,
                    credential.CredentialBlobSize as usize,
                )
                .to_vec()
            }
        };
        // SAFETY: `credential` came from CredReadW and is freed exactly once.
        unsafe { CredFree(credential.cast()) };
        String::from_utf8(secret)
            .map(Some)
            .map_err(|_| VaultError::Unreadable)
    }

    pub fn set(&self, key: &str, secret: &str) -> Result<(), VaultError> {
        if secret.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
            return Err(VaultError::TooLong);
        }
        let mut target = self.target(key);
        let mut user = wide(&self.name);
        let mut blob = secret.as_bytes().to_vec();
        let credential = CREDENTIALW {
            Flags: 0,
            Type: CRED_TYPE_GENERIC,
            TargetName: target.as_mut_ptr(),
            Comment: ptr::null_mut(),
            LastWritten: FILETIME {
                dwLowDateTime: 0,
                dwHighDateTime: 0,
            },
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_mut_ptr(),
            // On this computer only: it does not follow the user to another one.
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            AttributeCount: 0,
            Attributes: ptr::null_mut(),
            TargetAlias: ptr::null_mut(),
            UserName: user.as_mut_ptr(),
        };
        // SAFETY: every pointer in `credential` is to a buffer that outlives the call, the
        // strings are zero-ended and the blob is as long as `CredentialBlobSize` says.
        if unsafe { CredWriteW(&credential, 0) } == 0 {
            return Err(VaultError::System(system_error().to_string()));
        }
        Ok(())
    }

    pub fn remove(&self, key: &str) -> Result<(), VaultError> {
        let target = self.target(key);
        // SAFETY: `target` is a zero-ended string that outlives the call.
        if unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 {
            let error = system_error();
            if !not_found(&error) {
                return Err(VaultError::System(error.to_string()));
            }
        }
        Ok(())
    }
}
