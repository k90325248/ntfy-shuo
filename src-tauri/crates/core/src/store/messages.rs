//! The history: taking in what servers send, and finding, marking and removing it afterwards.

use rusqlite::types::Value;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use super::{Retention, Store, StoreError};
use crate::message::{Action, Attachment, Message, SequenceEvent, ServerEvent};

/// How long an event without an expiry of its own is remembered as seen, in seconds.
const SEEN_WITHOUT_EXPIRY: i64 = 30 * 24 * 60 * 60;
/// How much longer than the server says an event is remembered as seen, in seconds: the two
/// clocks need not agree.
const SEEN_MARGIN: i64 = 24 * 60 * 60;

/// The most words a search looks for.
const MAX_SEARCH_TERMS: usize = 8;
/// The shortest text the full-text index can find. Shorter ones are looked for the slow way.
const INDEXED_TERM_CHARS: usize = 3;

const MESSAGE_COLUMNS: &str = "m.id, s.server_id, m.subscription_id, s.topic, m.ntfy_id, \
     m.sequence_id, m.time, m.received_at, m.title, m.body, m.markdown, m.priority, m.tags, \
     m.click, m.icon, m.actions, m.attachment, m.read, m.starred";
const MESSAGE_TABLES: &str = "messages m JOIN subscriptions s ON s.id = m.subscription_id";

/// A message in the history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredMessage {
    /// The app's own number for the message. It stays the same when the publisher updates the
    /// message.
    pub id: i64,
    pub server_id: i64,
    pub subscription_id: i64,
    pub topic: String,
    pub ntfy_id: String,
    pub sequence_id: String,
    /// When it was published, in Unix seconds.
    pub time: i64,
    pub received_at: i64,
    pub title: Option<String>,
    pub body: String,
    pub markdown: bool,
    pub priority: u8,
    /// Written out as `{ name, emoji }`, the emoji being the one the tag stands for, if any.
    #[serde(serialize_with = "crate::message::serialize_tags")]
    pub tags: Vec<String>,
    pub click: Option<String>,
    pub icon: Option<String>,
    pub actions: Vec<Action>,
    pub attachment: Option<Attachment>,
    pub read: bool,
    pub starred: bool,
}

/// How an event reached the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// Over the subscription: it is news.
    Live,
    /// Fetched when its topic was added: it was published before the user followed the topic, so
    /// it goes into the history as read.
    Backfill,
}

/// What an event changed in the history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Applied {
    /// Nothing: it has been applied before, or it is about nothing the history holds.
    Ignored,
    /// A new message.
    Inserted(StoredMessage),
    /// A new version of a message already there.
    Updated(StoredMessage),
    /// The publisher marked a message as read.
    Cleared(StoredMessage),
    /// The publisher removed a message.
    Deleted {
        message_id: i64,
        subscription_id: i64,
    },
}

/// Which messages to list. Every condition that is set must hold.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MessageFilter {
    pub server_id: Option<i64>,
    pub subscription_id: Option<i64>,
    pub unread: bool,
    pub starred: bool,
    /// Words to find in the title, the text or the tags. A message must have all of them.
    pub text: Option<String>,
    pub min_priority: Option<u8>,
    /// Published at or after this moment, in Unix seconds.
    pub from: Option<i64>,
    /// Published before this moment, in Unix seconds.
    pub until: Option<i64>,
}

/// Where a page of the list ended, to ask for the one after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cursor {
    pub time: i64,
    pub id: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionCount {
    pub subscription_id: i64,
    pub unread: i64,
}

/// How many messages wait in each place.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    pub unread: i64,
    pub starred: i64,
    /// Only the subscriptions that have unread messages.
    pub subscriptions: Vec<SubscriptionCount>,
}

fn message_of(row: &Row<'_>) -> rusqlite::Result<StoredMessage> {
    let tags: String = row.get(12)?;
    let actions: String = row.get(15)?;
    let attachment: Option<String> = row.get(16)?;
    Ok(StoredMessage {
        id: row.get(0)?,
        server_id: row.get(1)?,
        subscription_id: row.get(2)?,
        topic: row.get(3)?,
        ntfy_id: row.get(4)?,
        sequence_id: row.get(5)?,
        time: row.get(6)?,
        received_at: row.get(7)?,
        title: row.get(8)?,
        body: row.get(9)?,
        markdown: row.get(10)?,
        priority: row.get(11)?,
        tags: tags
            .split('\n')
            .filter(|tag| !tag.is_empty())
            .map(str::to_owned)
            .collect(),
        click: row.get(13)?,
        icon: row.get(14)?,
        // Written by this app, so readable; if not, the message is still worth showing.
        actions: serde_json::from_str(&actions).unwrap_or_default(),
        attachment: attachment.and_then(|attachment| serde_json::from_str(&attachment).ok()),
        read: row.get(17)?,
        starred: row.get(18)?,
    })
}

fn load(connection: &Connection, id: i64) -> rusqlite::Result<StoredMessage> {
    connection.query_row(
        &format!("SELECT {MESSAGE_COLUMNS} FROM {MESSAGE_TABLES} WHERE m.id = ?1"),
        [id],
        message_of,
    )
}

fn json<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".to_owned())
}

/// The conditions of a filter as SQL, with the values they name.
fn conditions(filter: &MessageFilter) -> (String, Vec<Value>) {
    let mut sql = String::from("1 = 1");
    let mut values = Vec::new();
    let mut add = |condition: &str, value: Value| {
        values.push(value);
        sql.push_str(" AND ");
        sql.push_str(&condition.replace('?', &format!("?{}", values.len())));
    };
    if let Some(server_id) = filter.server_id {
        add("s.server_id = ?", server_id.into());
    }
    if let Some(subscription_id) = filter.subscription_id {
        add("m.subscription_id = ?", subscription_id.into());
    }
    if let Some(priority) = filter.min_priority {
        add("m.priority >= ?", i64::from(priority).into());
    }
    if let Some(from) = filter.from {
        add("m.time >= ?", from.into());
    }
    if let Some(until) = filter.until {
        add("m.time < ?", until.into());
    }
    for term in search_terms(filter.text.as_deref().unwrap_or_default()) {
        if term.chars().count() >= INDEXED_TERM_CHARS {
            // In quotes, a term is text to find and never search syntax.
            add(
                "m.id IN (SELECT rowid FROM messages_fts WHERE messages_fts MATCH ?)",
                format!("\"{}\"", term.replace('"', "\"\"")).into(),
            );
        } else {
            let pattern = format!(
                "%{}%",
                term.replace('\\', "\\\\")
                    .replace('%', "\\%")
                    .replace('_', "\\_")
            );
            add(
                "(m.title LIKE ? ESCAPE '\\' OR m.body LIKE ? ESCAPE '\\' OR m.tags LIKE ? ESCAPE '\\')",
                pattern.into(),
            );
        }
    }
    if filter.unread {
        sql.push_str(" AND m.read = 0");
    }
    if filter.starred {
        sql.push_str(" AND m.starred = 1");
    }
    (sql, values)
}

fn search_terms(text: &str) -> Vec<&str> {
    text.split_whitespace().take(MAX_SEARCH_TERMS).collect()
}

impl Store {
    /// Takes in an event a server sent for one of its topics and says what it changed. An event
    /// that has been taken in before changes nothing, so a server may send it any number of times.
    pub fn apply(
        &self,
        server_id: i64,
        event: &ServerEvent,
        origin: Origin,
        now: i64,
    ) -> Result<Applied, StoreError> {
        let (id, topic, time, expires) = match event {
            ServerEvent::Message(message) => {
                (&message.id, &message.topic, message.time, message.expires)
            }
            ServerEvent::Clear(about) | ServerEvent::Delete(about) => {
                (&about.id, &about.topic, about.time, about.expires)
            }
            ServerEvent::Open | ServerEvent::Keepalive | ServerEvent::Other => {
                return Ok(Applied::Ignored)
            }
        };

        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let subscription_id: Option<i64> = transaction
            .query_row(
                "SELECT id FROM subscriptions WHERE server_id = ?1 AND topic = ?2",
                params![server_id, topic],
                |row| row.get(0),
            )
            .optional()?;
        let Some(subscription_id) = subscription_id else {
            return Ok(Applied::Ignored);
        };

        let forget_at = expires.unwrap_or(time.max(now) + SEEN_WITHOUT_EXPIRY) + SEEN_MARGIN;
        let first_time = transaction.execute(
            "INSERT OR IGNORE INTO seen_events (subscription_id, ntfy_id, forget_at)
             VALUES (?1, ?2, ?3)",
            params![subscription_id, id, forget_at],
        )? == 1;
        if !first_time {
            return Ok(Applied::Ignored);
        }

        let applied = match event {
            ServerEvent::Message(message) => {
                insert_or_update(&transaction, subscription_id, message, origin, now)?
            }
            ServerEvent::Clear(about) => match kept(&transaction, subscription_id, about)? {
                Some(message_id) => {
                    transaction
                        .execute("UPDATE messages SET read = 1 WHERE id = ?1", [message_id])?;
                    Applied::Cleared(load(&transaction, message_id)?)
                }
                None => Applied::Ignored,
            },
            ServerEvent::Delete(about) => match kept(&transaction, subscription_id, about)? {
                Some(message_id) => {
                    transaction.execute("DELETE FROM messages WHERE id = ?1", [message_id])?;
                    Applied::Deleted {
                        message_id,
                        subscription_id,
                    }
                }
                None => Applied::Ignored,
            },
            ServerEvent::Open | ServerEvent::Keepalive | ServerEvent::Other => Applied::Ignored,
        };
        transaction.commit()?;
        Ok(applied)
    }

    /// Lists messages, newest first, starting after `before`.
    pub fn messages(
        &self,
        filter: &MessageFilter,
        before: Option<Cursor>,
        limit: usize,
    ) -> Result<Vec<StoredMessage>, StoreError> {
        let (mut sql, mut values) = conditions(filter);
        if let Some(cursor) = before {
            values.push(cursor.time.into());
            values.push(cursor.id.into());
            let (time, id) = (values.len() - 1, values.len());
            sql.push_str(&format!(
                " AND (m.time < ?{time} OR (m.time = ?{time} AND m.id < ?{id}))"
            ));
        }
        values.push(i64::try_from(limit).unwrap_or(i64::MAX).into());
        let connection = self.lock();
        let mut statement = connection.prepare(&format!(
            "SELECT {MESSAGE_COLUMNS} FROM {MESSAGE_TABLES} WHERE {sql}
             ORDER BY m.time DESC, m.id DESC LIMIT ?{}",
            values.len()
        ))?;
        let messages = statement
            .query_map(params_from_iter(values), message_of)?
            .collect::<Result<_, _>>()?;
        Ok(messages)
    }

    pub fn message(&self, id: i64) -> Result<Option<StoredMessage>, StoreError> {
        Ok(load(&self.lock(), id).optional()?)
    }

    /// Marks messages as read or unread. Returns the ones this changed.
    pub fn set_read(&self, ids: &[i64], read: bool) -> Result<Vec<i64>, StoreError> {
        let connection = self.lock();
        let mut statement = connection
            .prepare("UPDATE messages SET read = ?2 WHERE id = ?1 AND read <> ?2 RETURNING id")?;
        let mut changed = Vec::new();
        for id in ids {
            if let Some(id) = statement
                .query_row(params![id, read], |row| row.get(0))
                .optional()?
            {
                changed.push(id);
            }
        }
        Ok(changed)
    }

    /// Marks every message the filter lists as read. Returns the ones this changed.
    pub fn mark_all_read(&self, filter: &MessageFilter) -> Result<Vec<i64>, StoreError> {
        let (sql, values) = conditions(filter);
        let connection = self.lock();
        let mut statement = connection.prepare(&format!(
            "UPDATE messages SET read = 1
             WHERE read = 0 AND id IN (SELECT m.id FROM {MESSAGE_TABLES} WHERE {sql})
             RETURNING id"
        ))?;
        let changed = statement
            .query_map(params_from_iter(values), |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        Ok(changed)
    }

    pub fn set_starred(&self, id: i64, starred: bool) -> Result<(), StoreError> {
        let changed = self.lock().execute(
            "UPDATE messages SET starred = ?2 WHERE id = ?1",
            params![id, starred],
        )?;
        if changed == 0 {
            Err(StoreError::NotFound)
        } else {
            Ok(())
        }
    }

    /// Removes messages from the history. They stay removed even if the server sends them again.
    pub fn delete_messages(&self, ids: &[i64]) -> Result<(), StoreError> {
        let connection = self.lock();
        let mut statement = connection.prepare("DELETE FROM messages WHERE id = ?1")?;
        for id in ids {
            statement.execute([id])?;
        }
        Ok(())
    }

    /// Removes every message of a subscription, starred ones included. Returns what was removed.
    pub fn clear_subscription(&self, subscription_id: i64) -> Result<Vec<i64>, StoreError> {
        let connection = self.lock();
        let mut statement =
            connection.prepare("DELETE FROM messages WHERE subscription_id = ?1 RETURNING id")?;
        let removed = statement
            .query_map([subscription_id], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        Ok(removed)
    }

    pub fn counts(&self) -> Result<Counts, StoreError> {
        let connection = self.lock();
        let starred = connection.query_row(
            "SELECT count(*) FROM messages WHERE starred = 1",
            [],
            |row| row.get(0),
        )?;
        let mut statement = connection.prepare(
            "SELECT subscription_id, count(*) FROM messages WHERE read = 0
             GROUP BY subscription_id ORDER BY subscription_id",
        )?;
        let subscriptions: Vec<SubscriptionCount> = statement
            .query_map([], |row| {
                Ok(SubscriptionCount {
                    subscription_id: row.get(0)?,
                    unread: row.get(1)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(Counts {
            unread: subscriptions.iter().map(|count| count.unread).sum(),
            starred,
            subscriptions,
        })
    }

    /// Removes what has been kept long enough: messages older than the retention setting allows,
    /// except starred ones, and the memory of events no server can send again. Returns the
    /// messages removed.
    pub fn prune(&self, now: i64) -> Result<Vec<i64>, StoreError> {
        let retention = self.retention()?;
        let connection = self.lock();
        connection.execute("DELETE FROM seen_events WHERE forget_at < ?1", [now])?;
        let Retention::Days(days) = retention else {
            return Ok(Vec::new());
        };
        let oldest = now - i64::from(days) * 24 * 60 * 60;
        // A gap is only worth pointing out among the messages around it.
        connection.execute("DELETE FROM gaps WHERE to_time < ?1", [oldest])?;
        let mut statement = connection
            .prepare("DELETE FROM messages WHERE starred = 0 AND time < ?1 RETURNING id")?;
        let removed = statement
            .query_map([oldest], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        Ok(removed)
    }
}

/// The message of a subscription that an event is about, if the history holds it.
fn kept(
    connection: &Connection,
    subscription_id: i64,
    about: &SequenceEvent,
) -> rusqlite::Result<Option<i64>> {
    connection
        .query_row(
            "SELECT id FROM messages WHERE subscription_id = ?1 AND sequence_id = ?2",
            params![subscription_id, about.sequence_id],
            |row| row.get(0),
        )
        .optional()
}

fn insert_or_update(
    connection: &Connection,
    subscription_id: i64,
    message: &Message,
    origin: Origin,
    now: i64,
) -> rusqlite::Result<Applied> {
    let read = origin == Origin::Backfill;
    let existing: Option<(i64, i64)> = connection
        .query_row(
            "SELECT id, time FROM messages WHERE subscription_id = ?1 AND sequence_id = ?2",
            params![subscription_id, message.sequence_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let attachment = message.attachment.as_ref().map(json);
    match existing {
        // An older version than the one kept, arriving late.
        Some((_, kept_time)) if message.time < kept_time => Ok(Applied::Ignored),
        Some((id, _)) => {
            // A new version is news again; the star stays.
            connection.execute(
                "UPDATE messages SET ntfy_id = ?2, time = ?3, received_at = ?4, title = ?5,
                   body = ?6, markdown = ?7, priority = ?8, tags = ?9, click = ?10, icon = ?11,
                   actions = ?12, attachment = ?13, read = ?14
                 WHERE id = ?1",
                params![
                    id,
                    message.id,
                    message.time,
                    now,
                    message.title,
                    message.body,
                    message.markdown,
                    message.priority,
                    message.tags.join("\n"),
                    message.click,
                    message.icon,
                    json(&message.actions),
                    attachment,
                    read,
                ],
            )?;
            Ok(Applied::Updated(load(connection, id)?))
        }
        None => {
            connection.execute(
                "INSERT INTO messages (subscription_id, ntfy_id, sequence_id, time, received_at,
                   title, body, markdown, priority, tags, click, icon, actions, attachment, read)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
                params![
                    subscription_id,
                    message.id,
                    message.sequence_id,
                    message.time,
                    now,
                    message.title,
                    message.body,
                    message.markdown,
                    message.priority,
                    message.tags.join("\n"),
                    message.click,
                    message.icon,
                    json(&message.actions),
                    attachment,
                    read,
                ],
            )?;
            Ok(Applied::Inserted(load(
                connection,
                connection.last_insert_rowid(),
            )?))
        }
    }
}
