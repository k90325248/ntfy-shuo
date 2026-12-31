//! What a ntfy server sends to a subscriber: one JSON object per line.
//!
//! Reading is forgiving. A subscription carries whatever anyone publishes, so a field with an
//! unexpected value is dropped instead of costing the message, and a line that cannot be used at
//! all is skipped by the caller instead of ending the connection.

use std::collections::BTreeMap;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The priority of a message that names none.
pub const DEFAULT_PRIORITY: u8 = 3;

/// The most buttons a message can carry.
pub const MAX_ACTIONS: usize = 3;

/// A file that comes with a message. The file itself stays on the server until it is fetched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    pub name: String,
    pub url: String,
    /// The MIME type, when the server could tell.
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    /// In bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// When the server deletes the file, in Unix seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires: Option<i64>,
}

/// A button on a message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    #[serde(default)]
    pub id: String,
    pub label: String,
    /// Whether using the button also dismisses the notification.
    #[serde(default)]
    pub clear: bool,
    #[serde(flatten)]
    pub kind: ActionKind,
}

/// What a button does. ntfy's `broadcast` is for Android only and is not kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "lowercase")]
pub enum ActionKind {
    /// Opens an address.
    View { url: String },
    /// Sends an HTTP request.
    Http {
        url: String,
        #[serde(default = "default_http_method")]
        method: String,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        headers: BTreeMap<String, String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        body: Option<String>,
    },
    /// Copies a text to the clipboard.
    Copy { value: String },
}

fn default_http_method() -> String {
    "POST".to_owned()
}

/// The emoji a tag stands for, if it names one. ntfy's own apps show such a tag as the emoji in
/// front of the title, and the rest as labels; the names are GitHub's short codes.
pub fn emoji_of(tag: &str) -> Option<&'static str> {
    emojis::get_by_shortcode(tag).map(emojis::Emoji::as_str)
}

/// Writes tags out with the emoji each stands for, for those who show them.
pub(crate) fn serialize_tags<S: serde::Serializer>(
    tags: &[String],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    #[derive(Serialize)]
    struct Tag<'a> {
        name: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        emoji: Option<&'static str>,
    }
    serializer.collect_seq(tags.iter().map(|tag| Tag {
        name: tag,
        emoji: emoji_of(tag),
    }))
}

/// A published message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    /// The server's name for this publication.
    pub id: String,
    /// What the message is known by across its updates. A message that was never given one goes
    /// by its `id`.
    pub sequence_id: String,
    pub topic: String,
    /// When it was published, in Unix seconds.
    pub time: i64,
    /// When the server forgets it, in Unix seconds.
    pub expires: Option<i64>,
    pub title: Option<String>,
    pub body: String,
    /// Whether `body` is Markdown.
    pub markdown: bool,
    /// 1 (lowest) to 5 (highest).
    pub priority: u8,
    pub tags: Vec<String>,
    /// The address to open when the notification is clicked.
    pub click: Option<String>,
    /// The address of an image shown as the notification's icon.
    pub icon: Option<String>,
    pub actions: Vec<Action>,
    pub attachment: Option<Attachment>,
}

/// A publisher's word about a message already sent: that it has been read, or that it is to be
/// removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SequenceEvent {
    pub id: String,
    pub sequence_id: String,
    pub topic: String,
    pub time: i64,
    pub expires: Option<i64>,
}

/// One line of a subscription.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerEvent {
    /// The subscription is established.
    Open,
    /// Nothing happened; the connection is alive.
    Keepalive,
    Message(Box<Message>),
    /// The publisher marked a message as read.
    Clear(SequenceEvent),
    /// The publisher removed a message.
    Delete(SequenceEvent),
    /// An event this client has no use for.
    Other,
}

/// Why a line could not be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ParseError {
    #[error("not a JSON object")]
    NotAnObject,
    #[error("the field `{0}` is missing")]
    Missing(&'static str),
}

/// Reads one line of a subscription.
pub fn parse_event(line: &str) -> Result<ServerEvent, ParseError> {
    let value: Value = serde_json::from_str(line).map_err(|_| ParseError::NotAnObject)?;
    let object = value.as_object().ok_or(ParseError::NotAnObject)?;
    let text = |key: &str| {
        object
            .get(key)
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let number = |key: &str| object.get(key).and_then(Value::as_i64);

    let event = text("event").ok_or(ParseError::Missing("event"))?;
    match event.as_str() {
        "open" => return Ok(ServerEvent::Open),
        "keepalive" => return Ok(ServerEvent::Keepalive),
        "message" | "message_clear" | "message_delete" => {}
        _ => return Ok(ServerEvent::Other),
    }

    let id = text("id").ok_or(ParseError::Missing("id"))?;
    let topic = text("topic").ok_or(ParseError::Missing("topic"))?;
    let time = number("time").ok_or(ParseError::Missing("time"))?;
    let expires = number("expires");
    let sequence_id = text("sequence_id").unwrap_or_else(|| id.clone());

    if event != "message" {
        let about = SequenceEvent {
            id,
            sequence_id,
            topic,
            time,
            expires,
        };
        return Ok(if event == "message_clear" {
            ServerEvent::Clear(about)
        } else {
            ServerEvent::Delete(about)
        });
    }

    let mut body = text("message").unwrap_or_default();
    if text("encoding").as_deref() == Some("base64") {
        // What was published is not valid UTF-8, so the server sends it encoded.
        if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(body.as_bytes()) {
            body = String::from_utf8_lossy(&bytes).into_owned();
        }
    }
    let priority = number("priority")
        .and_then(|priority| u8::try_from(priority).ok())
        .filter(|priority| (1..=5).contains(priority))
        .unwrap_or(DEFAULT_PRIORITY);
    let tags = object
        .get("tags")
        .and_then(Value::as_array)
        .map(|tags| {
            tags.iter()
                .filter_map(Value::as_str)
                .map(|tag| {
                    // A tag is one line of text.
                    let tag: String = tag.chars().filter(|char| !char.is_control()).collect();
                    tag.trim().to_owned()
                })
                .filter(|tag| !tag.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let actions = object
        .get("actions")
        .and_then(Value::as_array)
        .map(|actions| {
            actions
                .iter()
                .filter_map(|action| serde_json::from_value::<Action>(action.clone()).ok())
                .filter(|action| !action.label.is_empty())
                .take(MAX_ACTIONS)
                .collect()
        })
        .unwrap_or_default();
    let attachment = object
        .get("attachment")
        .and_then(|attachment| serde_json::from_value::<Attachment>(attachment.clone()).ok())
        .filter(|attachment| !attachment.url.is_empty());

    Ok(ServerEvent::Message(Box::new(Message {
        id,
        sequence_id,
        topic,
        time,
        expires,
        title: text("title"),
        body,
        markdown: text("content_type").as_deref() == Some("text/markdown"),
        priority,
        tags,
        click: text("click"),
        icon: text("icon"),
        actions,
        attachment,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(line: &str) -> Message {
        match parse_event(line).unwrap() {
            ServerEvent::Message(message) => *message,
            other => panic!("not a message: {other:?}"),
        }
    }

    #[test]
    fn tags_that_name_an_emoji() {
        assert_eq!(emoji_of("warning"), Some("\u{26a0}\u{fe0f}"));
        assert_eq!(emoji_of("tada"), Some("\u{1f389}"));
        assert_eq!(emoji_of("+1"), Some("\u{1f44d}"));
        assert_eq!(emoji_of("rotating_light"), Some("\u{1f6a8}"));
        assert_eq!(emoji_of("backup"), None);
        assert_eq!(emoji_of("Warning"), None);
        assert_eq!(emoji_of(""), None);

        #[derive(Serialize)]
        struct Tagged {
            #[serde(serialize_with = "serialize_tags")]
            tags: Vec<String>,
        }
        let tagged = Tagged {
            tags: vec!["tada".into(), "backup".into()],
        };
        assert_eq!(
            serde_json::to_value(&tagged).unwrap(),
            serde_json::json!({ "tags": [{ "name": "tada", "emoji": "\u{1f389}" }, { "name": "backup" }] })
        );
    }

    #[test]
    fn open_and_keepalive() {
        let open =
            r#"{"id":"7Yq7tZ2ehFvS","time":1798618299,"event":"open","topic":"alerts,backups"}"#;
        assert_eq!(parse_event(open), Ok(ServerEvent::Open));
        let keepalive =
            r#"{"id":"u0ZBeI5Tf4hA","time":1798618344,"event":"keepalive","topic":"alerts"}"#;
        assert_eq!(parse_event(keepalive), Ok(ServerEvent::Keepalive));
    }

    #[test]
    fn a_plain_message() {
        let line = r#"{"id":"O4LmgLT8GOHV","time":1798618299,"expires":1798661499,"event":"message","topic":"alerts","message":"second"}"#;
        assert_eq!(
            message(line),
            Message {
                id: "O4LmgLT8GOHV".into(),
                sequence_id: "O4LmgLT8GOHV".into(),
                topic: "alerts".into(),
                time: 1798618299,
                expires: Some(1798661499),
                title: None,
                body: "second".into(),
                markdown: false,
                priority: DEFAULT_PRIORITY,
                tags: vec![],
                click: None,
                icon: None,
                actions: vec![],
                attachment: None
            }
        );
    }

    #[test]
    fn a_message_with_everything() {
        let line = r#"{"id":"L9xl1SPNp5qh","sequence_id":"backup-1","time":1798618299,"expires":1798661499,
            "event":"message","topic":"backups","title":"Backup failed","message":"**Disk** is full",
            "priority":5,"tags":["warning","skull"],"click":"https://example.com/backups",
            "icon":"https://example.com/icon.png","content_type":"text/markdown",
            "actions":[
              {"id":"a1","action":"view","label":"Open","url":"https://example.com","clear":true},
              {"id":"a2","action":"http","label":"Retry","url":"https://example.com/retry",
               "method":"PUT","headers":{"Authorization":"Bearer x"},"body":"{}"},
              {"id":"a3","action":"copy","label":"Copy code","value":"123456"}
            ],
            "attachment":{"name":"log.txt","type":"text/plain","size":1024,"expires":1798629099,
                          "url":"https://example.com/file/abc.txt"}}"#;
        let message = message(&line.replace('\n', " "));
        assert_eq!(message.sequence_id, "backup-1");
        assert_eq!(message.title.as_deref(), Some("Backup failed"));
        assert!(message.markdown);
        assert_eq!(message.priority, 5);
        assert_eq!(message.tags, ["warning", "skull"]);
        assert_eq!(
            message.click.as_deref(),
            Some("https://example.com/backups")
        );
        assert_eq!(
            message.icon.as_deref(),
            Some("https://example.com/icon.png")
        );
        assert_eq!(
            message.actions,
            [
                Action {
                    id: "a1".into(),
                    label: "Open".into(),
                    clear: true,
                    kind: ActionKind::View {
                        url: "https://example.com".into()
                    }
                },
                Action {
                    id: "a2".into(),
                    label: "Retry".into(),
                    clear: false,
                    kind: ActionKind::Http {
                        url: "https://example.com/retry".into(),
                        method: "PUT".into(),
                        headers: BTreeMap::from([("Authorization".into(), "Bearer x".into())]),
                        body: Some("{}".into())
                    }
                },
                Action {
                    id: "a3".into(),
                    label: "Copy code".into(),
                    clear: false,
                    kind: ActionKind::Copy {
                        value: "123456".into()
                    }
                }
            ]
        );
        assert_eq!(
            message.attachment,
            Some(Attachment {
                name: "log.txt".into(),
                url: "https://example.com/file/abc.txt".into(),
                mime_type: Some("text/plain".into()),
                size: Some(1024),
                expires: Some(1798629099)
            })
        );
    }

    #[test]
    fn an_http_action_posts_unless_it_says_otherwise() {
        let line = r#"{"id":"a","time":1,"event":"message","topic":"t","message":"m",
            "actions":[{"action":"http","label":"Go","url":"https://example.com"}]}"#;
        let message = message(&line.replace('\n', " "));
        assert_eq!(
            message.actions[0].kind,
            ActionKind::Http {
                url: "https://example.com".into(),
                method: "POST".into(),
                headers: BTreeMap::new(),
                body: None
            }
        );
    }

    #[test]
    fn actions_that_cannot_be_used_are_left_out() {
        let line = r#"{"id":"a","time":1,"event":"message","topic":"t","message":"m","actions":[
            {"action":"broadcast","label":"Take picture","intent":"io.heckel.ntfy.USER_ACTION","extras":{"cmd":"pic"}},
            {"action":"teleport","label":"From the future"},
            {"action":"view","label":"No address"},
            {"action":"view","label":"","url":"https://example.com/unnamed"},
            "nonsense",
            {"action":"view","label":"Kept","url":"https://example.com"}]}"#;
        let message = message(&line.replace('\n', " "));
        assert_eq!(message.actions.len(), 1);
        assert_eq!(message.actions[0].label, "Kept");
    }

    #[test]
    fn no_more_than_three_actions() {
        let action = r#"{"action":"copy","label":"Copy","value":"x"}"#;
        let line = format!(
            r#"{{"id":"a","time":1,"event":"message","topic":"t","actions":[{action},{action},{action},{action}]}}"#
        );
        assert_eq!(message(&line).actions.len(), MAX_ACTIONS);
    }

    #[test]
    fn odd_values_do_not_cost_the_message() {
        let line = r#"{"id":"a","time":1,"event":"message","topic":"t","message":"kept","title":"",
            "priority":9,"tags":"not a list","actions":{"not":"a list"},"attachment":"nope",
            "click":42,"expires":"soon","unknown_field":[1,2,3]}"#;
        let message = message(&line.replace('\n', " "));
        assert_eq!(message.body, "kept");
        assert_eq!(message.title, None);
        assert_eq!(message.priority, DEFAULT_PRIORITY);
        assert!(message.tags.is_empty());
        assert!(message.actions.is_empty());
        assert_eq!(message.attachment, None);
        assert_eq!(message.click, None);
        assert_eq!(message.expires, None);
    }

    #[test]
    fn tags_are_tidied() {
        let line = r#"{"id":"a","time":1,"event":"message","topic":"t","tags":[" warning ","","two\nlines",7,"skull"]}"#;
        assert_eq!(message(line).tags, ["warning", "twolines", "skull"]);
    }

    #[test]
    fn a_body_that_is_not_text_arrives_encoded() {
        let line = r#"{"id":"a","time":1,"event":"message","topic":"t","message":"aGVsbG8gd29ybGQ=","encoding":"base64"}"#;
        assert_eq!(message(line).body, "hello world");
    }

    #[test]
    fn a_message_without_text() {
        let line = r#"{"id":"a","time":1,"event":"message","topic":"t"}"#;
        assert_eq!(message(line).body, "");
    }

    #[test]
    fn clear_and_delete() {
        let clear = r#"{"id":"u0ZBeI5Tf4hA","sequence_id":"seq1","time":1798618299,"expires":1798661499,"event":"message_clear","topic":"alerts"}"#;
        let about = SequenceEvent {
            id: "u0ZBeI5Tf4hA".into(),
            sequence_id: "seq1".into(),
            topic: "alerts".into(),
            time: 1798618299,
            expires: Some(1798661499),
        };
        assert_eq!(parse_event(clear), Ok(ServerEvent::Clear(about.clone())));
        let delete = clear.replace("message_clear", "message_delete");
        assert_eq!(parse_event(&delete), Ok(ServerEvent::Delete(about)));
    }

    #[test]
    fn events_without_a_use() {
        let poll = r#"{"id":"a","time":1,"event":"poll_request","topic":"t"}"#;
        assert_eq!(parse_event(poll), Ok(ServerEvent::Other));
        let new = r#"{"id":"a","time":1,"event":"something_new","topic":"t"}"#;
        assert_eq!(parse_event(new), Ok(ServerEvent::Other));
    }

    #[test]
    fn lines_that_cannot_be_used() {
        assert_eq!(parse_event("<html>"), Err(ParseError::NotAnObject));
        assert_eq!(parse_event("[1,2]"), Err(ParseError::NotAnObject));
        assert_eq!(
            parse_event(r#"{"id":"a"}"#),
            Err(ParseError::Missing("event"))
        );
        assert_eq!(
            parse_event(r#"{"event":"message","topic":"t","time":1}"#),
            Err(ParseError::Missing("id"))
        );
        assert_eq!(
            parse_event(r#"{"id":"a","event":"message","time":1}"#),
            Err(ParseError::Missing("topic"))
        );
        assert_eq!(
            parse_event(r#"{"id":"a","event":"message","topic":"t"}"#),
            Err(ParseError::Missing("time"))
        );
    }

    #[test]
    fn actions_and_attachments_survive_being_stored() {
        let action = Action {
            id: "a1".into(),
            label: "Open".into(),
            clear: true,
            kind: ActionKind::View {
                url: "https://example.com".into(),
            },
        };
        let json = serde_json::to_string(&action).unwrap();
        assert_eq!(
            json,
            r#"{"id":"a1","label":"Open","clear":true,"action":"view","url":"https://example.com"}"#
        );
        assert_eq!(serde_json::from_str::<Action>(&json).unwrap(), action);

        let attachment = Attachment {
            name: "a.png".into(),
            url: "https://example.com/a.png".into(),
            mime_type: Some("image/png".into()),
            size: None,
            expires: None,
        };
        let json = serde_json::to_string(&attachment).unwrap();
        assert_eq!(
            json,
            r#"{"name":"a.png","url":"https://example.com/a.png","type":"image/png"}"#
        );
        assert_eq!(
            serde_json::from_str::<Attachment>(&json).unwrap(),
            attachment
        );
    }
}
