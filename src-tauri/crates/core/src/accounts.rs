//! Signing in to servers, and keeping what that takes.
//!
//! A password is used once: the server is asked for an access token in exchange, and from then on
//! only the token is kept. A token can be revoked on its own, and losing it does not give away
//! the password. The password is kept only for a server that issues no tokens, and only when the
//! user agrees to that.
//!
//! Secrets are not in the database. They go to a [`SecretStore`], which the desktop shell backs
//! with what the system offers. They are filed under the server's address and not under its
//! number in the database, so that a secret left behind by a database that is gone can never be
//! sent to another server.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::client::{Client, ClientError, Credentials};
use crate::engine::{unix_now, CredentialSource};
use crate::server::{ServerUrl, ServerUrlError};
use crate::store::{AuthKind, Server, Store, StoreError};

/// How long a token the app has issued lasts. The engine extends it while the app runs.
pub const TOKEN_LIFETIME: Duration = Duration::from_secs(90 * 24 * 60 * 60);

/// How long removing a server waits for the server to revoke its token.
const REVOKE_TIMEOUT: Duration = Duration::from_secs(10);

/// Why a secret could not be read or written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct SecretError(pub String);

/// Where passwords and tokens are kept, one for each server.
pub trait SecretStore: Send + Sync + 'static {
    fn get(&self, server: &ServerUrl) -> Result<Option<String>, SecretError>;
    fn set(&self, server: &ServerUrl, secret: &str) -> Result<(), SecretError>;
    /// Forgets a server's secret. Having none is not an error.
    fn remove(&self, server: &ServerUrl) -> Result<(), SecretError>;
}

/// Secrets that last as long as the program runs. For tests.
#[derive(Debug, Clone, Default)]
pub struct MemorySecrets(Arc<Mutex<HashMap<String, String>>>);

impl MemorySecrets {
    fn secrets(&self) -> std::sync::MutexGuard<'_, HashMap<String, String>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl SecretStore for MemorySecrets {
    fn get(&self, server: &ServerUrl) -> Result<Option<String>, SecretError> {
        Ok(self.secrets().get(server.as_str()).cloned())
    }

    fn set(&self, server: &ServerUrl, secret: &str) -> Result<(), SecretError> {
        self.secrets()
            .insert(server.as_str().to_owned(), secret.to_owned());
        Ok(())
    }

    fn remove(&self, server: &ServerUrl) -> Result<(), SecretError> {
        self.secrets().remove(server.as_str());
        Ok(())
    }
}

/// What the user gave to sign in with.
#[derive(Clone, PartialEq, Eq)]
pub enum SignIn {
    Anonymous,
    Password {
        username: String,
        password: String,
        /// Whether the password may be kept if the server issues no token for it.
        keep_password: bool,
    },
    /// An access token the user made on the server.
    Token(String),
}

impl fmt::Debug for SignIn {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never the secrets: this ends up in logs.
        match self {
            Self::Anonymous => formatter.write_str("Anonymous"),
            Self::Password { username, .. } => formatter
                .debug_struct("Password")
                .field("username", username)
                .finish_non_exhaustive(),
            Self::Token(_) => formatter.write_str("Token(..)"),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum AccountError {
    #[error(transparent)]
    InvalidAddress(#[from] ServerUrlError),
    #[error("the server has been added before")]
    AlreadyAdded,
    #[error("there is no such server")]
    NotFound,
    #[error(transparent)]
    Client(#[from] ClientError),
    /// The server issues no access tokens, so signing in means keeping the password.
    #[error("the server issues no access tokens")]
    TokensUnsupported,
    #[error("the sign-in details could not be kept: {0}")]
    Secrets(#[from] SecretError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// What became of a removed server's token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Revocation {
    /// There was no token of the app's own to revoke.
    NotNeeded,
    Revoked,
    /// The server could not be told. The token works until it runs out.
    Failed,
}

/// How a server is signed in to, once the server has agreed.
struct Verified {
    auth: AuthKind,
    username: Option<String>,
    secret: Option<String>,
    token_expires_at: Option<i64>,
}

/// Signs in to servers and hands their secrets to the connections.
#[derive(Clone)]
pub struct Accounts {
    store: Store,
    http: reqwest::Client,
    secrets: Arc<dyn SecretStore>,
    token_label: String,
}

impl Accounts {
    /// `device` names this computer in the label of the tokens issued, so that the user can tell
    /// them apart on the server.
    pub fn new(
        store: Store,
        http: reqwest::Client,
        secrets: impl SecretStore,
        device: &str,
    ) -> Self {
        let device = device.trim();
        Self {
            store,
            http,
            secrets: Arc::new(secrets),
            token_label: if device.is_empty() {
                "Ntfy Shuo".to_owned()
            } else {
                format!("Ntfy Shuo ({device})")
            },
        }
    }

    /// Adds a server, once it has answered as a ntfy server and accepted the sign-in details.
    pub async fn add_server(&self, address: &str, sign_in: SignIn) -> Result<Server, AccountError> {
        let url = ServerUrl::parse(address)?;
        if self.store.servers()?.iter().any(|server| server.url == url) {
            return Err(AccountError::AlreadyAdded);
        }
        let verified = self.verify(&url, sign_in).await?;
        let kept = self.keep_secret(&url, &verified).and_then(|()| {
            let server = self
                .store
                .add_server(&url, unix_now())
                .map_err(|error| match error {
                    StoreError::Duplicate => AccountError::AlreadyAdded,
                    other => other.into(),
                })?;
            self.record(server.id, &verified).inspect_err(|_| {
                let _ = self.store.remove_server(server.id);
            })
        });
        if kept.is_err() {
            self.discard(&url, &verified).await;
        }
        kept
    }

    /// Changes how an added server is signed in to.
    pub async fn sign_in(&self, server_id: i64, sign_in: SignIn) -> Result<Server, AccountError> {
        let server = self
            .store
            .server(server_id)?
            .ok_or(AccountError::NotFound)?;
        let before = self.issued_token(&server);
        let verified = self.verify(&server.url, sign_in).await?;
        let kept = self
            .keep_secret(&server.url, &verified)
            .and_then(|()| self.record(server_id, &verified));
        match &kept {
            Ok(_) => {
                // The token of the sign-in this one replaces has no use any more.
                if let Some(before) =
                    before.filter(|before| Some(before) != verified.secret.as_ref())
                {
                    self.revoke(&server.url, &before).await;
                }
            }
            Err(_) => {
                if let Some(token) = issued(&verified) {
                    self.revoke(&server.url, token).await;
                }
            }
        }
        kept
    }

    /// Removes a server with all the history has from it, and has the server revoke the token
    /// the app held for it.
    pub async fn remove_server(&self, server_id: i64) -> Result<Revocation, AccountError> {
        let server = self
            .store
            .server(server_id)?
            .ok_or(AccountError::NotFound)?;
        let token = self.issued_token(&server);
        self.store.remove_server(server_id)?;
        if let Err(error) = self.secrets.remove(&server.url) {
            log::error!(
                "the secret for {} could not be removed: {error}",
                server.url
            );
        }
        Ok(match token {
            None => Revocation::NotNeeded,
            Some(token) if self.revoke(&server.url, &token).await => Revocation::Revoked,
            Some(_) => Revocation::Failed,
        })
    }

    /// What to sign in to a server with, or `None` when it is to be signed in to and the secret
    /// for that is gone.
    pub fn credentials_of(&self, server: &Server) -> Option<Credentials> {
        match server.auth {
            AuthKind::None => Some(Credentials::Anonymous),
            AuthKind::Basic => Some(Credentials::Basic {
                username: server.username.clone()?,
                password: self.secret(&server.url)?,
            }),
            AuthKind::Token | AuthKind::Issued => {
                Some(Credentials::Token(self.secret(&server.url)?))
            }
        }
    }

    fn secret(&self, url: &ServerUrl) -> Option<String> {
        self.secrets.get(url).unwrap_or_else(|error| {
            log::error!("the secret for {url} could not be read: {error}");
            None
        })
    }

    /// The token the app had issued for a server, if it signs in with one.
    fn issued_token(&self, server: &Server) -> Option<String> {
        (server.auth == AuthKind::Issued)
            .then(|| self.secret(&server.url))
            .flatten()
    }

    /// Asks the server whether it is a ntfy server and accepts the sign-in details, and turns a
    /// password into a token.
    async fn verify(&self, url: &ServerUrl, sign_in: SignIn) -> Result<Verified, AccountError> {
        let client =
            |credentials: Credentials| Client::new(self.http.clone(), url.clone(), credentials);
        // Asked as nobody, so that a wrong address is not taken for a wrong password.
        client(Credentials::Anonymous).health().await?;
        match sign_in {
            SignIn::Anonymous => Ok(Verified {
                auth: AuthKind::None,
                username: None,
                secret: None,
                token_expires_at: None,
            }),
            SignIn::Token(token) => {
                let token = token.trim().to_owned();
                let account = client(Credentials::Token(token.clone())).account().await?;
                Ok(Verified {
                    auth: AuthKind::Token,
                    username: (!account.is_anonymous()).then_some(account.username),
                    secret: Some(token),
                    token_expires_at: None,
                })
            }
            SignIn::Password {
                username,
                password,
                keep_password,
            } => {
                let username = username.trim().to_owned();
                let with_password = client(Credentials::Basic {
                    username: username.clone(),
                    password: password.clone(),
                });
                let now = unix_now();
                let lifetime = TOKEN_LIFETIME.as_secs() as i64;
                // The account is asked for first: it says plainly when the password is wrong.
                let issued = match with_password.account().await {
                    Ok(_) => {
                        with_password
                            .create_token(&self.token_label, now + lifetime)
                            .await
                    }
                    Err(error) => Err(error),
                };
                match issued {
                    Ok(issued) => Ok(Verified {
                        auth: AuthKind::Issued,
                        username: Some(username),
                        secret: Some(issued.token.clone()),
                        token_expires_at: issued
                            .expires
                            .filter(|expires| *expires > 0)
                            .or(Some(now + lifetime)),
                    }),
                    Err(error) if no_tokens(&error) => {
                        if keep_password {
                            Ok(Verified {
                                auth: AuthKind::Basic,
                                username: Some(username),
                                secret: Some(password),
                                token_expires_at: None,
                            })
                        } else {
                            Err(AccountError::TokensUnsupported)
                        }
                    }
                    Err(error) => Err(error.into()),
                }
            }
        }
    }

    fn keep_secret(&self, url: &ServerUrl, verified: &Verified) -> Result<(), AccountError> {
        match &verified.secret {
            Some(secret) => self.secrets.set(url, secret)?,
            None => self.secrets.remove(url)?,
        }
        Ok(())
    }

    fn record(&self, server_id: i64, verified: &Verified) -> Result<Server, AccountError> {
        self.store.set_server_auth(
            server_id,
            verified.auth,
            verified.username.as_deref(),
            verified.token_expires_at,
        )?;
        self.store.server(server_id)?.ok_or(AccountError::NotFound)
    }

    /// Undoes a sign-in that could not be kept after all.
    async fn discard(&self, url: &ServerUrl, verified: &Verified) {
        if let Err(error) = self.secrets.remove(url) {
            log::error!("the secret for {url} could not be removed: {error}");
        }
        if let Some(token) = issued(verified) {
            self.revoke(url, token).await;
        }
    }

    /// Has a server revoke a token, and says whether it did.
    async fn revoke(&self, url: &ServerUrl, token: &str) -> bool {
        let client = Client::new(
            self.http.clone(),
            url.clone(),
            Credentials::Token(token.to_owned()),
        );
        match tokio::time::timeout(REVOKE_TIMEOUT, client.revoke_token(token)).await {
            Ok(Ok(())) => true,
            Ok(Err(error)) => {
                log::warn!("{url} did not revoke the token: {error}");
                false
            }
            Err(_) => {
                log::warn!("{url} did not revoke the token in time");
                false
            }
        }
    }
}

impl CredentialSource for Accounts {
    fn credentials(&self, server_id: i64) -> Option<Credentials> {
        let server = match self.store.server(server_id) {
            Ok(server) => server?,
            Err(error) => {
                log::error!("the history could not be read: {error}");
                return None;
            }
        };
        self.credentials_of(&server)
    }
}

/// The token a sign-in had the server issue, if it did.
fn issued(verified: &Verified) -> Option<&str> {
    (verified.auth == AuthKind::Issued)
        .then_some(verified.secret.as_deref())
        .flatten()
}

/// Whether an answer means that the server has no access tokens to give: it is older than they
/// are, or keeps them switched off.
fn no_tokens(error: &ClientError) -> bool {
    matches!(
        error,
        ClientError::NotFound
            | ClientError::Server {
                status: 405 | 501,
                ..
            }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_filed_by_address() {
        let secrets = MemorySecrets::default();
        let first = ServerUrl::parse("https://ntfy.example.com").unwrap();
        let second = ServerUrl::parse("https://ntfy.example.org").unwrap();
        assert_eq!(secrets.get(&first), Ok(None));
        secrets.set(&first, "tk_first").unwrap();
        secrets.set(&second, "tk_second").unwrap();
        secrets.set(&first, "tk_newer").unwrap();
        assert_eq!(secrets.get(&first), Ok(Some("tk_newer".to_owned())));
        secrets.remove(&first).unwrap();
        secrets.remove(&first).unwrap();
        assert_eq!(secrets.get(&first), Ok(None));
        assert_eq!(secrets.get(&second), Ok(Some("tk_second".to_owned())));
    }

    #[test]
    fn a_sign_in_is_printed_without_its_secrets() {
        let printed = format!(
            "{:?} {:?}",
            SignIn::Password {
                username: "phil".into(),
                password: "hunter2".into(),
                keep_password: false,
            },
            SignIn::Token("tk_secret".into())
        );
        assert!(printed.contains("phil"));
        assert!(!printed.contains("hunter2"));
        assert!(!printed.contains("tk_secret"));
    }

    #[test]
    fn credentials_come_from_the_store_and_the_secrets() {
        let store = Store::open_in_memory().unwrap();
        let secrets = MemorySecrets::default();
        let accounts = Accounts::new(
            store.clone(),
            crate::client::http_client().unwrap(),
            secrets.clone(),
            " Workshop ",
        );
        assert_eq!(accounts.token_label, "Ntfy Shuo (Workshop)");

        let url = ServerUrl::parse("https://ntfy.example.com").unwrap();
        let server = store.add_server(&url, 0).unwrap().id;
        assert_eq!(accounts.credentials(server), Some(Credentials::Anonymous));
        assert_eq!(accounts.credentials(server + 1), None);

        // Signed in, with the secret gone: nothing to sign in with, and not "as nobody" either.
        store
            .set_server_auth(server, AuthKind::Issued, Some("phil"), Some(1))
            .unwrap();
        assert_eq!(accounts.credentials(server), None);
        secrets.set(&url, "tk_issued").unwrap();
        assert_eq!(
            accounts.credentials(server),
            Some(Credentials::Token("tk_issued".into()))
        );

        store
            .set_server_auth(server, AuthKind::Basic, Some("phil"), None)
            .unwrap();
        secrets.set(&url, "hunter2").unwrap();
        assert_eq!(
            accounts.credentials(server),
            Some(Credentials::Basic {
                username: "phil".into(),
                password: "hunter2".into()
            })
        );
    }
}
