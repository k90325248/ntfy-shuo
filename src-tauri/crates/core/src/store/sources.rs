//! Where messages come from: the servers, and the topics followed on each.

use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use super::{Store, StoreError};
use crate::server::{is_valid_topic, ServerUrl};

/// How the app signs in to a server. The password or token itself is kept elsewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuthKind {
    /// As nobody.
    None,
    /// With an account's name and password, both sent with every request.
    Basic,
    /// With an access token the user supplied. It is theirs: the app neither extends nor revokes
    /// it.
    Token,
    /// With an access token the app had the server issue for itself, in exchange for a password
    /// it then forgot. The app keeps it from running out, and revokes it when the server goes.
    Issued,
}

impl AuthKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Basic => "basic",
            Self::Token => "token",
            Self::Issued => "issued",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "none" => Some(Self::None),
            "basic" => Some(Self::Basic),
            "token" => Some(Self::Token),
            "issued" => Some(Self::Issued),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Server {
    pub id: i64,
    pub url: ServerUrl,
    pub auth: AuthKind,
    pub username: Option<String>,
    /// When an issued token stops working, in Unix seconds.
    pub token_expires_at: Option<i64>,
    /// When the server was last heard from, in Unix seconds.
    pub last_seen_at: Option<i64>,
    /// How long the server keeps messages, in seconds, once it has said.
    pub retention: Option<i64>,
    pub created_at: i64,
}

/// Why a topic is left out of the connection to its server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SubscriptionProblem {
    /// The server does not let these credentials read the topic.
    Forbidden,
}

impl SubscriptionProblem {
    fn as_str(self) -> &'static str {
        match self {
            Self::Forbidden => "forbidden",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "forbidden" => Some(Self::Forbidden),
            _ => None,
        }
    }
}

/// A topic followed on a server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Subscription {
    pub id: i64,
    pub server_id: i64,
    pub topic: String,
    pub display_name: Option<String>,
    /// Whether the messages the server kept when the topic was added have been fetched.
    pub backfilled: bool,
    pub problem: Option<SubscriptionProblem>,
    pub created_at: i64,
}

/// A stretch of time in which messages from a server may have been missed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Gap {
    pub id: i64,
    pub server_id: i64,
    pub from_time: i64,
    pub to_time: i64,
}

const SERVER_COLUMNS: &str =
    "id, url, auth, username, token_expires_at, last_seen_at, retention, created_at";
const SUBSCRIPTION_COLUMNS: &str =
    "id, server_id, topic, display_name, backfilled, problem, created_at";

fn damaged(column: usize, what: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, what.into())
}

fn server_of(row: &Row<'_>) -> rusqlite::Result<Server> {
    let url: String = row.get(1)?;
    let auth: String = row.get(2)?;
    Ok(Server {
        id: row.get(0)?,
        url: ServerUrl::parse(&url).map_err(|_| damaged(1, "not a server address"))?,
        auth: AuthKind::parse(&auth).ok_or_else(|| damaged(2, "not a way to sign in"))?,
        username: row.get(3)?,
        token_expires_at: row.get(4)?,
        last_seen_at: row.get(5)?,
        retention: row.get(6)?,
        created_at: row.get(7)?,
    })
}

fn subscription_of(row: &Row<'_>) -> rusqlite::Result<Subscription> {
    let problem: Option<String> = row.get(5)?;
    Ok(Subscription {
        id: row.get(0)?,
        server_id: row.get(1)?,
        topic: row.get(2)?,
        display_name: row.get(3)?,
        backfilled: row.get(4)?,
        // A problem this version does not know is none it can act on.
        problem: problem.as_deref().and_then(SubscriptionProblem::parse),
        created_at: row.get(6)?,
    })
}

/// Tells a row that is already there from any other failure.
fn or_duplicate(error: rusqlite::Error) -> StoreError {
    match &error {
        rusqlite::Error::SqliteFailure(failure, _)
            if failure.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            StoreError::Duplicate
        }
        _ => StoreError::Sqlite(error),
    }
}

fn found(changed: usize) -> Result<(), StoreError> {
    if changed == 0 {
        Err(StoreError::NotFound)
    } else {
        Ok(())
    }
}

impl Store {
    /// Adds a server, signed in to as nobody.
    pub fn add_server(&self, url: &ServerUrl, now: i64) -> Result<Server, StoreError> {
        let connection = self.lock();
        connection
            .query_row(
                &format!(
                    "INSERT INTO servers (url, created_at) VALUES (?1, ?2) RETURNING {SERVER_COLUMNS}"
                ),
                params![url.as_str(), now],
                server_of,
            )
            .map_err(or_duplicate)
    }

    pub fn servers(&self) -> Result<Vec<Server>, StoreError> {
        let connection = self.lock();
        let mut statement =
            connection.prepare(&format!("SELECT {SERVER_COLUMNS} FROM servers ORDER BY id"))?;
        let servers = statement
            .query_map([], server_of)?
            .collect::<Result<_, _>>()?;
        Ok(servers)
    }

    pub fn server(&self, id: i64) -> Result<Option<Server>, StoreError> {
        Ok(self
            .lock()
            .query_row(
                &format!("SELECT {SERVER_COLUMNS} FROM servers WHERE id = ?1"),
                [id],
                server_of,
            )
            .optional()?)
    }

    /// Records how the app signs in to a server.
    pub fn set_server_auth(
        &self,
        id: i64,
        auth: AuthKind,
        username: Option<&str>,
        token_expires_at: Option<i64>,
    ) -> Result<(), StoreError> {
        found(self.lock().execute(
            "UPDATE servers SET auth = ?2, username = ?3, token_expires_at = ?4 WHERE id = ?1",
            params![id, auth.as_str(), username, token_expires_at],
        )?)
    }

    pub fn set_token_expiry(&self, id: i64, expires_at: Option<i64>) -> Result<(), StoreError> {
        found(self.lock().execute(
            "UPDATE servers SET token_expires_at = ?2 WHERE id = ?1",
            params![id, expires_at],
        )?)
    }

    /// Removes a server with its subscriptions and their messages.
    pub fn remove_server(&self, id: i64) -> Result<(), StoreError> {
        found(
            self.lock()
                .execute("DELETE FROM servers WHERE id = ?1", [id])?,
        )
    }

    /// The id of the newest message known to have arrived from a server.
    pub fn marker(&self, server_id: i64) -> Result<Option<String>, StoreError> {
        Ok(self
            .lock()
            .query_row(
                "SELECT marker FROM servers WHERE id = ?1",
                [server_id],
                |row| row.get(0),
            )
            .optional()?
            .flatten())
    }

    pub fn set_marker(&self, server_id: i64, marker: &str) -> Result<(), StoreError> {
        self.lock().execute(
            "UPDATE servers SET marker = ?2 WHERE id = ?1",
            params![server_id, marker],
        )?;
        Ok(())
    }

    /// Notes that a server was heard from at `now`.
    pub fn touch_server(&self, server_id: i64, now: i64) -> Result<(), StoreError> {
        self.lock().execute(
            "UPDATE servers SET last_seen_at = ?2 WHERE id = ?1",
            params![server_id, now],
        )?;
        Ok(())
    }

    /// Records how long a server keeps messages, in seconds.
    pub fn set_server_retention(&self, server_id: i64, seconds: i64) -> Result<(), StoreError> {
        self.lock().execute(
            "UPDATE servers SET retention = ?2 WHERE id = ?1",
            params![server_id, seconds],
        )?;
        Ok(())
    }

    /// Follows a topic on a server.
    pub fn add_subscription(
        &self,
        server_id: i64,
        topic: &str,
        now: i64,
    ) -> Result<Subscription, StoreError> {
        if !is_valid_topic(topic) {
            return Err(StoreError::InvalidTopic);
        }
        let connection = self.lock();
        let known: bool = connection.query_row(
            "SELECT EXISTS (SELECT 1 FROM servers WHERE id = ?1)",
            [server_id],
            |row| row.get(0),
        )?;
        if !known {
            return Err(StoreError::NotFound);
        }
        connection
            .query_row(
                &format!(
                    "INSERT INTO subscriptions (server_id, topic, created_at) VALUES (?1, ?2, ?3)
                     RETURNING {SUBSCRIPTION_COLUMNS}"
                ),
                params![server_id, topic, now],
                subscription_of,
            )
            .map_err(or_duplicate)
    }

    pub fn subscriptions(&self) -> Result<Vec<Subscription>, StoreError> {
        let connection = self.lock();
        let mut statement = connection.prepare(&format!(
            "SELECT {SUBSCRIPTION_COLUMNS} FROM subscriptions ORDER BY server_id, topic"
        ))?;
        let subscriptions = statement
            .query_map([], subscription_of)?
            .collect::<Result<_, _>>()?;
        Ok(subscriptions)
    }

    pub fn subscriptions_of(&self, server_id: i64) -> Result<Vec<Subscription>, StoreError> {
        let connection = self.lock();
        let mut statement = connection.prepare(&format!(
            "SELECT {SUBSCRIPTION_COLUMNS} FROM subscriptions WHERE server_id = ?1 ORDER BY topic"
        ))?;
        let subscriptions = statement
            .query_map([server_id], subscription_of)?
            .collect::<Result<_, _>>()?;
        Ok(subscriptions)
    }

    /// Stops following a topic and removes its messages.
    pub fn remove_subscription(&self, id: i64) -> Result<(), StoreError> {
        found(
            self.lock()
                .execute("DELETE FROM subscriptions WHERE id = ?1", [id])?,
        )
    }

    /// Notes that the messages the server kept for these subscriptions have been fetched.
    pub fn mark_backfilled(&self, subscription_ids: &[i64]) -> Result<(), StoreError> {
        let connection = self.lock();
        let mut statement =
            connection.prepare("UPDATE subscriptions SET backfilled = 1 WHERE id = ?1")?;
        for id in subscription_ids {
            statement.execute([id])?;
        }
        Ok(())
    }

    pub fn set_subscription_problem(
        &self,
        id: i64,
        problem: Option<SubscriptionProblem>,
    ) -> Result<(), StoreError> {
        self.lock().execute(
            "UPDATE subscriptions SET problem = ?2 WHERE id = ?1",
            params![id, problem.map(SubscriptionProblem::as_str)],
        )?;
        Ok(())
    }

    /// Gives every topic of a server another chance, for when its credentials have changed.
    pub fn clear_subscription_problems(&self, server_id: i64) -> Result<(), StoreError> {
        self.lock().execute(
            "UPDATE subscriptions SET problem = NULL WHERE server_id = ?1",
            [server_id],
        )?;
        Ok(())
    }

    /// Records that messages from a server may have been missed between two moments.
    pub fn add_gap(&self, server_id: i64, from_time: i64, to_time: i64) -> Result<Gap, StoreError> {
        let connection = self.lock();
        connection.execute(
            "INSERT INTO gaps (server_id, from_time, to_time) VALUES (?1, ?2, ?3)",
            params![server_id, from_time, to_time],
        )?;
        Ok(Gap {
            id: connection.last_insert_rowid(),
            server_id,
            from_time,
            to_time,
        })
    }

    pub fn gaps(&self) -> Result<Vec<Gap>, StoreError> {
        let connection = self.lock();
        let mut statement = connection
            .prepare("SELECT id, server_id, from_time, to_time FROM gaps ORDER BY to_time DESC")?;
        let gaps = statement
            .query_map([], |row| {
                Ok(Gap {
                    id: row.get(0)?,
                    server_id: row.get(1)?,
                    from_time: row.get(2)?,
                    to_time: row.get(3)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(gaps)
    }
}
