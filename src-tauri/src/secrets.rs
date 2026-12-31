//! Hands the core the system's place for passwords and tokens.

use ntfy_shuo_core::accounts::{SecretError, SecretStore};
use ntfy_shuo_core::server::ServerUrl;
use ntfy_shuo_secrets::{Vault, VaultError};

/// The secrets of the servers, each kept under its server's address.
pub struct VaultSecrets(pub Vault);

fn failed(error: VaultError) -> SecretError {
    SecretError(error.to_string())
}

impl SecretStore for VaultSecrets {
    fn get(&self, server: &ServerUrl) -> Result<Option<String>, SecretError> {
        match self.0.get(server.as_str()) {
            // Kept on another computer, or damaged: as good as not kept. The server then asks
            // the user to sign in again, which writes the secrets anew.
            Err(VaultError::Unreadable) => Ok(None),
            other => other.map_err(failed),
        }
    }

    fn set(&self, server: &ServerUrl, secret: &str) -> Result<(), SecretError> {
        self.0.set(server.as_str(), secret).map_err(failed)
    }

    fn remove(&self, server: &ServerUrl) -> Result<(), SecretError> {
        self.0.remove(server.as_str()).map_err(failed)
    }
}
