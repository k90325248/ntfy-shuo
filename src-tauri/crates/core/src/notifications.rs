//! What a message looks like as a system notification, and what a press on a notification stands
//! for. Showing one is the shell's part: nothing here knows about a system.

use crate::actions::openable_link;
use crate::message::emoji_of;
use crate::store::StoredMessage;

/// How many of a message's own buttons a notification shows: as many as ntfy lets a message have.
pub const BUTTON_LIMIT: usize = 3;

/// How much text a notification carries, in characters. The systems show a few lines of it at
/// most, and Windows refuses a notification that is larger than 5 KB as a whole.
const TITLE_LIMIT: usize = 120;
const BODY_LIMIT: usize = 400;
const LABEL_LIMIT: usize = 40;

/// The image formats both systems show in a notification, by the ending of the file's name.
const IMAGE_ENDINGS: [&str; 4] = ["png", "jpg", "jpeg", "gif"];

/// A message as a notification shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageNotice {
    /// The message's own title, with the emoji of its tags in front. A message without a title
    /// has none: its topic names it, and the emoji go in front of the text instead.
    pub title: Option<String>,
    pub body: String,
    pub buttons: Vec<NoticeButton>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticeButton {
    pub press: Press,
    pub label: String,
}

/// What can be pressed on a notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    /// The notification itself.
    Open,
    /// The button that opens the address the message links to.
    Link,
    /// One of the message's own buttons, by its place among them.
    Action(usize),
}

impl Press {
    /// The name the press travels under: through the system and back to the app.
    pub fn name(self) -> String {
        match self {
            Self::Open => "open".to_owned(),
            Self::Link => "link".to_owned(),
            Self::Action(index) => format!("a{index}"),
        }
    }

    fn parse(name: &str) -> Option<Self> {
        match name {
            "open" => Some(Self::Open),
            "link" => Some(Self::Link),
            _ => {
                let index = number(name.strip_prefix('a')?)?;
                let index = usize::try_from(index).ok()?;
                (index < BUTTON_LIMIT).then_some(Self::Action(index))
            }
        }
    }
}

/// What a notification is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Subject {
    /// The app itself: its test notification.
    App,
    /// A newer version of the app.
    Update,
    /// A topic: the heading its notifications are grouped under.
    Subscription(i64),
    Message(i64),
    /// A button of a message that did not do its work.
    Failure(i64),
    /// A server that has been out of reach for a while.
    Server(i64),
}

impl Subject {
    /// The name the notification goes by. One with the same name takes the place of the one
    /// that is shown, which is how a new version of a message replaces the old one.
    pub fn tag(self) -> String {
        match self {
            Self::App => "app".to_owned(),
            Self::Update => "update".to_owned(),
            Self::Subscription(id) => format!("s{id}"),
            Self::Message(id) => format!("m{id}"),
            Self::Failure(id) => format!("f{id}"),
            // "c" for connection: "s" is taken.
            Self::Server(id) => format!("c{id}"),
        }
    }

    fn parse(tag: &str) -> Option<Self> {
        match tag {
            "app" => return Some(Self::App),
            "update" => return Some(Self::Update),
            _ => {}
        }
        let mut characters = tag.chars();
        let kind = characters.next()?;
        let id = number(characters.as_str())?;
        match kind {
            's' => Some(Self::Subscription(id)),
            'm' => Some(Self::Message(id)),
            'f' => Some(Self::Failure(id)),
            'c' => Some(Self::Server(id)),
            _ => None,
        }
    }
}

/// A number as the app itself writes it: digits only, without a sign, a space or a leading zero.
fn number(text: &str) -> Option<i64> {
    let plain = !text.is_empty()
        && text.len() <= 18
        && text.bytes().all(|byte| byte.is_ascii_digit())
        && (text == "0" || !text.starts_with('0'));
    plain.then(|| text.parse().ok()).flatten()
}

/// What the user asked for by pressing something on a notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activation {
    ShowApp,
    /// Show the newer version there is, and how to get it.
    ShowUpdate,
    ShowSubscription(i64),
    ShowMessage(i64),
    /// Show how the server's connection is doing.
    ShowServer(i64),
    /// Open the address the message links to.
    OpenLink(i64),
    /// Do what one of the message's own buttons stands for.
    Action {
        message_id: i64,
        index: usize,
    },
}

impl Activation {
    /// Reads a press back from the names it travelled under. Anything the app would not have
    /// written itself is no press at all.
    pub fn parse(tag: &str, press: &str) -> Option<Self> {
        match (Subject::parse(tag)?, Press::parse(press)?) {
            (Subject::App, Press::Open) => Some(Self::ShowApp),
            (Subject::Update, Press::Open) => Some(Self::ShowUpdate),
            (Subject::Subscription(id), Press::Open) => Some(Self::ShowSubscription(id)),
            (Subject::Message(id) | Subject::Failure(id), Press::Open) => {
                Some(Self::ShowMessage(id))
            }
            (Subject::Server(id), Press::Open) => Some(Self::ShowServer(id)),
            (Subject::Message(id), Press::Link) => Some(Self::OpenLink(id)),
            (Subject::Message(message_id), Press::Action(index)) => {
                Some(Self::Action { message_id, index })
            }
            _ => None,
        }
    }
}

/// Cuts a text to `limit` characters, the last of them an ellipsis if something was left out.
fn shorten(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let mut short: String = text.chars().take(limit.saturating_sub(1)).collect();
    short.truncate(short.trim_end().len());
    short.push('…');
    short
}

/// Takes `[text](address)` and `![text](address)` apart and keeps the text.
fn without_links(line: &str) -> String {
    let mut plain = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        let link = after.find("](").and_then(|close| {
            let text = &after[..close];
            let end = after[close + 2..].find(')')?;
            // A text with a bracket of its own is not this link's.
            (!text.contains('[')).then_some((text, close + 2 + end + 1))
        });
        match link {
            Some((text, length)) => {
                plain.push_str(rest[..open].strip_suffix('!').unwrap_or(&rest[..open]));
                plain.push_str(text);
                rest = &after[length..];
            }
            None => {
                plain.push_str(&rest[..=open]);
                rest = after;
            }
        }
    }
    plain.push_str(rest);
    plain
}

/// Drops what starts a heading, a quote or a list entry.
fn without_line_mark(line: &str) -> &str {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return line;
    }
    let text = &line[indent..];
    let hashes = text.len() - text.trim_start_matches('#').len();
    let digits = text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let mark = if (1..=6).contains(&hashes) {
        hashes
    } else if text.starts_with(['>', '-', '*', '+']) {
        1
    } else if digits > 0 && text[digits..].starts_with('.') {
        digits + 1
    } else {
        return line;
    };
    let after = &text[mark..];
    let content = after.trim_start();
    // The mark counts only with a space after it: "#1" and "-5" are text.
    if content.len() < after.len() {
        content
    } else {
        line
    }
}

/// Drops the marks of emphasis, code and strike-through. An underscore inside a word stays: it
/// is part of a name like `backup_job`.
fn without_emphasis(line: &str) -> String {
    let characters: Vec<char> = line.chars().collect();
    let in_word = |at: Option<&char>| at.is_some_and(|c| c.is_alphanumeric());
    let mut plain = String::with_capacity(line.len());
    for (at, character) in characters.iter().enumerate() {
        let dropped = match character {
            '*' | '`' | '~' => true,
            '_' => {
                let before = at.checked_sub(1).and_then(|at| characters.get(at));
                !(in_word(before) && in_word(characters.get(at + 1)))
            }
            _ => false,
        };
        if !dropped {
            plain.push(*character);
        }
    }
    plain
}

/// A message's text as a notification shows it: without empty lines and, for Markdown, without
/// its marks. A notification shows plain text only.
fn plain_text(body: &str, markdown: bool) -> String {
    let lines: Vec<String> = body
        .lines()
        .map(|line| {
            if markdown {
                without_emphasis(&without_links(without_line_mark(line)))
            } else {
                line.to_owned()
            }
        })
        .map(|line| line.trim().to_owned())
        .filter(|line| !line.is_empty())
        .collect();
    lines.join("\n")
}

/// What a notification for a message shows. `open_link` is what the button for the message's
/// link is called, in the user's language.
pub fn describe(message: &StoredMessage, open_link: &str) -> MessageNotice {
    let emoji: String = message
        .tags
        .iter()
        .filter_map(|tag| emoji_of(tag))
        .collect();
    let with_emoji = |text: &str| {
        if emoji.is_empty() {
            text.to_owned()
        } else {
            format!("{emoji} {text}")
        }
    };
    let body = plain_text(&message.body, message.markdown);
    let title = message
        .title
        .as_deref()
        .map(str::trim)
        .filter(|title| !title.is_empty());
    let (title, body) = match title {
        Some(title) => (Some(shorten(&with_emoji(title), TITLE_LIMIT)), body),
        None => (None, with_emoji(&body)),
    };

    let mut buttons: Vec<NoticeButton> = message
        .actions
        .iter()
        .take(BUTTON_LIMIT)
        .enumerate()
        .filter(|(_, action)| !action.label.trim().is_empty())
        .map(|(index, action)| NoticeButton {
            press: Press::Action(index),
            label: shorten(action.label.trim(), LABEL_LIMIT),
        })
        .collect();
    let links_somewhere = message.click.as_deref().and_then(openable_link).is_some();
    if links_somewhere {
        buttons.push(NoticeButton {
            press: Press::Link,
            label: open_link.to_owned(),
        });
    }

    MessageNotice {
        title,
        body: shorten(&body, BODY_LIMIT),
        buttons,
    }
}

/// Whether a message's attachment is a picture a notification can show.
pub fn shows_image(message: &StoredMessage) -> bool {
    message.attachment.as_ref().is_some_and(|attachment| {
        attachment.name.rsplit_once('.').is_some_and(|(_, ending)| {
            IMAGE_ENDINGS.contains(&ending.to_ascii_lowercase().as_str())
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::{Action, ActionKind, Attachment};

    fn message(title: Option<&str>, body: &str) -> StoredMessage {
        StoredMessage {
            id: 7,
            server_id: 1,
            subscription_id: 3,
            topic: "alerts".to_owned(),
            ntfy_id: "abc".to_owned(),
            sequence_id: "abc".to_owned(),
            time: 0,
            received_at: 0,
            title: title.map(str::to_owned),
            body: body.to_owned(),
            markdown: false,
            priority: 3,
            tags: Vec::new(),
            click: None,
            icon: None,
            actions: Vec::new(),
            attachment: None,
            read: false,
            starred: false,
        }
    }

    fn view(label: &str) -> Action {
        Action {
            id: String::new(),
            label: label.to_owned(),
            clear: false,
            kind: ActionKind::View {
                url: "https://example.com/".to_owned(),
            },
        }
    }

    #[test]
    fn the_emoji_of_the_tags_go_in_front_of_the_title() {
        let mut titled = message(Some(" Disk almost full "), "92% used");
        titled.tags = vec![
            "warning".to_owned(),
            "backup-host".to_owned(),
            "floppy_disk".to_owned(),
        ];
        let notice = describe(&titled, "Open link");
        assert_eq!(notice.title.as_deref(), Some("⚠️💾 Disk almost full"));
        assert_eq!(notice.body, "92% used");
    }

    #[test]
    fn a_message_without_a_title_carries_the_emoji_in_its_text() {
        let mut untitled = message(Some("  "), "Backup done");
        untitled.tags = vec!["tada".to_owned()];
        let notice = describe(&untitled, "Open link");
        assert_eq!(notice.title, None);
        assert_eq!(notice.body, "🎉 Backup done");
    }

    #[test]
    fn markdown_is_shown_without_its_marks() {
        let mut marked = message(
            None,
            "# Deploy **failed**\n\n> see [the log](https://example.com/log) and ![chart](https://example.com/c.png)\n\n- `backup_job` on _host-1_\n3. ~~done~~",
        );
        marked.markdown = true;
        assert_eq!(
            describe(&marked, "Open link").body,
            "Deploy failed\nsee the log and chart\nbackup_job on host-1\ndone"
        );
        // The same text as it is when the publisher did not call it Markdown.
        marked.markdown = false;
        assert!(describe(&marked, "Open link")
            .body
            .starts_with("# Deploy **failed**\n> see [the log]"));
    }

    #[test]
    fn what_only_looks_like_a_mark_stays() {
        let mut marked = message(
            None,
            "#1 of 3\n-5 degrees\na [bracket] and [one](unclosed\n2.5 GB",
        );
        marked.markdown = true;
        assert_eq!(
            describe(&marked, "Open link").body,
            "#1 of 3\n-5 degrees\na [bracket] and [one](unclosed\n2.5 GB"
        );
    }

    #[test]
    fn long_texts_are_cut_between_characters() {
        let long = message(Some(&"題".repeat(200)), &"訊息內容".repeat(200));
        let notice = describe(&long, "Open link");
        let title = notice.title.unwrap();
        assert_eq!(title.chars().count(), TITLE_LIMIT);
        assert!(title.ends_with('…'));
        assert_eq!(notice.body.chars().count(), BODY_LIMIT);
        assert!(notice.body.ends_with('…'));
        assert_eq!(shorten("short", 5), "short");
        assert_eq!(shorten("a longer text", 9), "a longer…");
    }

    #[test]
    fn the_messages_buttons_come_first_and_the_link_last() {
        let mut busy = message(Some("Door"), "Someone rang");
        busy.click = Some("https://example.com/door".to_owned());
        busy.actions = vec![view("Open"), view("  "), view("Ignore"), view("Fourth")];
        let buttons = describe(&busy, "開啟連結").buttons;
        assert_eq!(
            buttons,
            vec![
                NoticeButton {
                    press: Press::Action(0),
                    label: "Open".to_owned()
                },
                // The one without a label is left out, and the others keep their places.
                NoticeButton {
                    press: Press::Action(2),
                    label: "Ignore".to_owned()
                },
                NoticeButton {
                    press: Press::Link,
                    label: "開啟連結".to_owned()
                },
            ]
        );
    }

    #[test]
    fn a_link_the_app_would_not_open_gets_no_button() {
        let mut odd = message(None, "text");
        odd.click = Some("file:///etc/passwd".to_owned());
        assert!(describe(&odd, "Open link").buttons.is_empty());
        odd.click = Some("mailto:someone@example.com".to_owned());
        assert_eq!(describe(&odd, "Open link").buttons.len(), 1);
    }

    #[test]
    fn only_pictures_both_systems_show_count_as_images() {
        let mut with = message(None, "text");
        assert!(!shows_image(&with));
        for (name, shown) in [
            ("camera.JPG", true),
            ("chart.png", true),
            ("clip.gif", true),
            ("photo.jpeg", true),
            ("photo.webp", false),
            ("report.pdf", false),
            ("png", false),
        ] {
            with.attachment = Some(Attachment {
                name: name.to_owned(),
                url: "https://example.com/file".to_owned(),
                mime_type: None,
                size: None,
                expires: None,
            });
            assert_eq!(shows_image(&with), shown, "{name}");
        }
    }

    #[test]
    fn a_press_comes_back_as_what_it_stands_for() {
        let read =
            |subject: Subject, press: Press| Activation::parse(&subject.tag(), &press.name());
        assert_eq!(read(Subject::App, Press::Open), Some(Activation::ShowApp));
        assert_eq!(
            read(Subject::Subscription(3), Press::Open),
            Some(Activation::ShowSubscription(3))
        );
        assert_eq!(
            read(Subject::Message(7), Press::Open),
            Some(Activation::ShowMessage(7))
        );
        assert_eq!(
            read(Subject::Failure(7), Press::Open),
            Some(Activation::ShowMessage(7))
        );
        assert_eq!(
            read(Subject::Message(7), Press::Link),
            Some(Activation::OpenLink(7))
        );
        assert_eq!(
            read(Subject::Message(7), Press::Action(2)),
            Some(Activation::Action {
                message_id: 7,
                index: 2
            })
        );
        // Nothing but a message has buttons.
        assert_eq!(
            read(Subject::Server(2), Press::Open),
            Some(Activation::ShowServer(2))
        );
        assert_eq!(read(Subject::Server(2), Press::Link), None);
        assert_eq!(
            read(Subject::Update, Press::Open),
            Some(Activation::ShowUpdate)
        );
        assert_eq!(read(Subject::Update, Press::Action(0)), None);
        assert_eq!(read(Subject::Failure(7), Press::Action(0)), None);
        assert_eq!(read(Subject::Subscription(3), Press::Link), None);
        assert_eq!(read(Subject::App, Press::Link), None);
    }

    #[test]
    fn names_the_app_would_not_write_are_no_press() {
        for (tag, press) in [
            ("m7", "a3"),
            ("m7", "a-1"),
            ("m7", "a01"),
            ("m7", "delete"),
            ("m7", ""),
            ("m", "open"),
            ("m-7", "open"),
            ("m+7", "open"),
            ("m07", "open"),
            ("m7 ", "open"),
            ("m７", "open"),
            ("m9999999999999999999", "open"),
            ("x7", "open"),
            ("", "open"),
            ("apps", "open"),
        ] {
            assert_eq!(Activation::parse(tag, press), None, "{tag} {press}");
        }
        assert_eq!(
            Activation::parse("m0", "a0"),
            Some(Activation::Action {
                message_id: 0,
                index: 0
            })
        );
    }
}
