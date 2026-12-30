//! What the app keeps on disk, in one SQLite database: the servers and topics it follows, the
//! messages they sent, and its settings. Passwords and tokens are not in it.
//!
//! Every call is short and runs to its end, so the store is safe to use from asynchronous code as
//! it is.

mod messages;
mod sources;
#[cfg(test)]
mod tests;

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rusqlite::{Connection, OptionalExtension};

pub use messages::{
    Applied, Counts, Cursor, MessageFilter, Origin, StoredMessage, SubscriptionCount,
};
pub use sources::{AuthKind, Gap, Server, Subscription, SubscriptionProblem};

/// The database as each version of the app left it, oldest first. A released entry never changes;
/// a change to the database is a new entry.
const MIGRATIONS: &[&str] = &[include_str!("schema.sql")];

const RETENTION_KEY: &str = "retention_days";

/// Why the store could not do what was asked.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("the database failed: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// The server or the subscription is already there.
    #[error("it is already there")]
    Duplicate,
    #[error("there is no such entry")]
    NotFound,
    #[error("not a topic name")]
    InvalidTopic,
    /// The database was written by a later version of the app.
    #[error("the database was made by a newer version of the app")]
    TooNew,
    #[error("the database holds something that cannot be read: {0}")]
    Damaged(String),
}

/// How long messages are kept before they are removed. Starred ones are kept regardless.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Retention {
    Days(u32),
    Forever,
}

impl Retention {
    /// What a new installation keeps.
    pub const DEFAULT: Self = Self::Days(30);
}

/// The database. Cloning gives another handle to the same one.
#[derive(Debug, Clone)]
pub struct Store {
    connection: Arc<Mutex<Connection>>,
}

impl Store {
    /// Opens the database at `path`, creating or upgrading it as needed.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        let connection = Connection::open(path)?;
        // Readers do not wait for the writer, and a crash loses at most the last moments.
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        Self::prepare(connection)
    }

    /// A database that lives only as long as the store, for tests.
    pub fn open_in_memory() -> Result<Self, StoreError> {
        Self::prepare(Connection::open_in_memory()?)
    }

    fn prepare(mut connection: Connection) -> Result<Self, StoreError> {
        connection.pragma_update(None, "foreign_keys", true)?;
        connection.busy_timeout(std::time::Duration::from_secs(5))?;
        migrate(&mut connection)?;
        Ok(Self {
            connection: Arc::new(Mutex::new(connection)),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        // A panic while the lock was held leaves the database itself intact: SQLite rolled back
        // whatever was not committed.
        self.connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// A setting's value, if it has been set.
    pub fn setting(&self, key: &str) -> Result<Option<String>, StoreError> {
        Ok(self
            .lock()
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
                row.get(0)
            })
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), StoreError> {
        self.lock().execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            [key, value],
        )?;
        Ok(())
    }

    pub fn retention(&self) -> Result<Retention, StoreError> {
        Ok(match self.setting(RETENTION_KEY)?.as_deref() {
            None => Retention::DEFAULT,
            Some("forever") => Retention::Forever,
            Some(days) => days
                .parse()
                .ok()
                .filter(|days| *days > 0)
                .map_or(Retention::DEFAULT, Retention::Days),
        })
    }

    pub fn set_retention(&self, retention: Retention) -> Result<(), StoreError> {
        let value = match retention {
            Retention::Days(days) => days.max(1).to_string(),
            Retention::Forever => "forever".to_owned(),
        };
        self.set_setting(RETENTION_KEY, &value)
    }
}

/// Brings the database up to the version this build expects.
fn migrate(connection: &mut Connection) -> Result<(), StoreError> {
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    let mut version = version as usize;
    if version > MIGRATIONS.len() {
        return Err(StoreError::TooNew);
    }
    for migration in &MIGRATIONS[version..] {
        version += 1;
        let transaction = connection.transaction()?;
        transaction.execute_batch(migration)?;
        transaction.pragma_update(None, "user_version", version as u32)?;
        transaction.commit()?;
    }
    Ok(())
}
