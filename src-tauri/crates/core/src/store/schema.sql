-- Version 1 of the database.

CREATE TABLE servers (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  -- As ServerUrl spells it: scheme, host and port, no trailing slash.
  url TEXT NOT NULL UNIQUE,
  -- How to sign in: as nobody, with a password, with a token the user supplied, or with a token
  -- the app had issued for itself. The password or token itself is not kept here.
  auth TEXT NOT NULL DEFAULT 'none' CHECK (auth IN ('none', 'basic', 'token', 'issued')),
  username TEXT,
  -- When an issued token stops working.
  token_expires_at INTEGER,
  -- The id of the newest message known to have arrived, to ask for what came after it.
  marker TEXT,
  -- When the server was last heard from.
  last_seen_at INTEGER,
  -- How long the server keeps messages, in seconds, once it has said.
  retention INTEGER,
  created_at INTEGER NOT NULL
);

CREATE TABLE subscriptions (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  server_id INTEGER NOT NULL REFERENCES servers (id) ON DELETE CASCADE,
  topic TEXT NOT NULL,
  display_name TEXT,
  -- Whether the messages the server kept when the topic was added have been fetched.
  backfilled INTEGER NOT NULL DEFAULT 0,
  -- Why the topic is left out of the connection, if it is: 'forbidden'.
  problem TEXT,
  created_at INTEGER NOT NULL,
  UNIQUE (server_id, topic)
);

CREATE TABLE messages (
  -- Never given out twice: notifications and links name messages by it.
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  subscription_id INTEGER NOT NULL REFERENCES subscriptions (id) ON DELETE CASCADE,
  -- The server's id of the publication this row holds now.
  ntfy_id TEXT NOT NULL,
  -- What the message is known by across its updates; the ntfy_id of one that has none.
  sequence_id TEXT NOT NULL,
  time INTEGER NOT NULL,
  received_at INTEGER NOT NULL,
  title TEXT,
  body TEXT NOT NULL,
  markdown INTEGER NOT NULL DEFAULT 0,
  priority INTEGER NOT NULL DEFAULT 3,
  -- One tag per line.
  tags TEXT NOT NULL DEFAULT '',
  click TEXT,
  icon TEXT,
  -- JSON: a list of actions.
  actions TEXT NOT NULL DEFAULT '[]',
  -- JSON: the attachment, if there is one.
  attachment TEXT,
  read INTEGER NOT NULL DEFAULT 0,
  starred INTEGER NOT NULL DEFAULT 0,
  UNIQUE (subscription_id, sequence_id)
);

CREATE INDEX messages_by_time ON messages (time DESC, id DESC);
CREATE INDEX messages_by_subscription ON messages (subscription_id, time DESC, id DESC);
CREATE INDEX messages_unread ON messages (subscription_id) WHERE read = 0;
CREATE INDEX messages_starred ON messages (time DESC, id DESC) WHERE starred = 1;

-- Every event a server has sent, so that one it sends again changes nothing: a message deleted
-- here stays deleted, an update is applied once.
CREATE TABLE seen_events (
  subscription_id INTEGER NOT NULL REFERENCES subscriptions (id) ON DELETE CASCADE,
  ntfy_id TEXT NOT NULL,
  -- When the server no longer has the event and so cannot send it again.
  forget_at INTEGER NOT NULL,
  PRIMARY KEY (subscription_id, ntfy_id)
) WITHOUT ROWID;

CREATE INDEX seen_events_by_forget_at ON seen_events (forget_at);

-- Stretches of time in which messages may have been missed: the app was away for longer than the
-- server keeps messages.
CREATE TABLE gaps (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  server_id INTEGER NOT NULL REFERENCES servers (id) ON DELETE CASCADE,
  from_time INTEGER NOT NULL,
  to_time INTEGER NOT NULL
);

CREATE TABLE settings (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
) WITHOUT ROWID;

-- Full-text search over the messages. The trigram tokenizer finds a text anywhere in a word,
-- which is what makes Chinese searchable: it has no spaces to split words at.
CREATE VIRTUAL TABLE messages_fts USING fts5 (
  title,
  body,
  tags,
  content = 'messages',
  content_rowid = 'id',
  tokenize = 'trigram'
);

CREATE TRIGGER messages_fts_insert AFTER INSERT ON messages BEGIN
  INSERT INTO messages_fts (rowid, title, body, tags)
  VALUES (new.id, coalesce(new.title, ''), new.body, new.tags);
END;

CREATE TRIGGER messages_fts_delete AFTER DELETE ON messages BEGIN
  INSERT INTO messages_fts (messages_fts, rowid, title, body, tags)
  VALUES ('delete', old.id, coalesce(old.title, ''), old.body, old.tags);
END;

CREATE TRIGGER messages_fts_update AFTER UPDATE OF title, body, tags ON messages BEGIN
  INSERT INTO messages_fts (messages_fts, rowid, title, body, tags)
  VALUES ('delete', old.id, coalesce(old.title, ''), old.body, old.tags);
  INSERT INTO messages_fts (rowid, title, body, tags)
  VALUES (new.id, coalesce(new.title, ''), new.body, new.tags);
END;
