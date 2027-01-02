//! What the app says outside its window: in the notifications, and in the menu of its icon. The
//! words are the pages' own, from the same files (i18n/locales), in the language the pages pick
//! (app/utils/locale.ts).

use serde_json::Value;

const ZH_TW: &str = include_str!("../../i18n/locales/zh-TW.json");
const EN: &str = include_str!("../../i18n/locales/en.json");

/// The texts the app uses here. A test checks that both languages have them.
pub const OPEN_LINK: &str = "messages.openLink";
pub const ACTION_FAILED: &str = "messages.actions.failed";
pub const LINK_FAILED: &str = "errors.linkTitle";
pub const UNKNOWN_ERROR: &str = "errors.unknown";
pub const TEST_TITLE: &str = "notifications.test.title";
pub const TEST_BODY: &str = "notifications.test.body";
pub const DISCONNECTED_TITLE: &str = "notifications.disconnected.title";
pub const DISCONNECTED_BODY: &str = "notifications.disconnected.body";
pub const UPDATE_TITLE: &str = "updates.notification.title";
pub const UPDATE_BODY: &str = "updates.notification.body";
pub const APP_NAME: &str = "app.name";
pub const TRAY_OPEN: &str = "tray.open";
pub const TRAY_SETTINGS: &str = "tray.settings";
pub const TRAY_QUIT: &str = "tray.quit";
pub const TRAY_UNREAD: &str = "tray.unread";
pub const TRAY_DOWN: &str = "tray.down";
pub const TRAY_DOWN_SOME: &str = "tray.downSome";
pub const CONNECTION_IDLE: &str = "connection.idle";
pub const CONNECTION_TOPICS_REFUSED: &str = "connection.topicsRefused";
pub const CONNECTION_CONNECTING: &str = "connection.connecting";
pub const CONNECTION_CONNECTED: &str = "connection.connected";

/// What keeps a connection down (the core's `ConnectionProblem`), each with its text.
#[cfg(test)]
const CONNECTION_PROBLEMS: [&str; 8] = [
    "unreachable",
    "certificate",
    "unauthorized",
    "forbidden",
    "rateLimited",
    "serverError",
    "notNtfy",
    "storage",
];

/// The kinds of failure a press on a notification can end in (error.rs), each with its text.
#[cfg(test)]
const ERROR_KINDS: [&str; 10] = [
    "invalidAddress",
    "invalidRequest",
    "notCopied",
    "notFound",
    "notOpenable",
    "notOpened",
    "refused",
    "storage",
    "timeout",
    "unreachable",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Language {
    ZhTw,
    En,
}

/// The app's language for a system that prefers `languages`, most preferred first: the first one
/// the app has. Every Chinese gets Traditional Chinese, the only Chinese there is, and a system
/// with neither Chinese nor English gets English.
fn language_for(languages: impl IntoIterator<Item = String>) -> Language {
    for language in languages {
        let primary = language
            .split(['-', '_'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        match primary.as_str() {
            "zh" => return Language::ZhTw,
            "en" => return Language::En,
            _ => {}
        }
    }
    Language::En
}

pub struct Texts {
    texts: Value,
    /// English, for a text the language lacks.
    fallback: Value,
}

fn find<'a>(texts: &'a Value, key: &str) -> Option<&'a str> {
    key.split('.')
        .try_fold(texts, |at, part| at.get(part))?
        .as_str()
}

impl Texts {
    fn of(language: Language) -> Self {
        let parse = |file: &str| serde_json::from_str(file).unwrap_or(Value::Null);
        Self {
            texts: parse(match language {
                Language::ZhTw => ZH_TW,
                Language::En => EN,
            }),
            fallback: parse(EN),
        }
    }

    /// In the system's language.
    pub fn for_system() -> Self {
        Self::of(language_for(sys_locale::get_locales()))
    }

    #[cfg(test)]
    pub fn english() -> Self {
        Self::of(Language::En)
    }

    /// The text filed under `key`, such as `messages.openLink`.
    pub fn get(&self, key: &str) -> String {
        find(&self.texts, key)
            .or_else(|| find(&self.fallback, key))
            .unwrap_or(key)
            .to_owned()
    }

    /// A text with its `{name}` places filled in.
    pub fn fill(&self, key: &str, values: &[(&str, &str)]) -> String {
        // Filled in one pass, so that a value that looks like a place is not filled in again.
        let text = self.get(key);
        let mut filled = String::with_capacity(text.len());
        let mut rest = text.as_str();
        while let Some(open) = rest.find('{') {
            let Some(close) = rest[open..].find('}') else {
                break;
            };
            let name = &rest[open + 1..open + close];
            filled.push_str(&rest[..open]);
            match values.iter().find(|(known, _)| *known == name) {
                Some((_, value)) => filled.push_str(value),
                None => filled.push_str(&rest[open..=open + close]),
            }
            rest = &rest[open + close + 1..];
        }
        filled.push_str(rest);
        filled
    }

    /// What keeps a connection down, for a problem as the core names it to the pages.
    pub fn connection_problem(&self, problem: &str) -> String {
        self.get(&format!("connection.problem.{problem}"))
    }

    /// What went wrong, for a failure of the kind error.rs names.
    pub fn error(&self, kind: &str) -> String {
        let key = format!("errors.{kind}");
        if find(&self.texts, &key).is_some() || find(&self.fallback, &key).is_some() {
            self.get(&key)
        } else {
            self.get(UNKNOWN_ERROR)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_language_is_picked_as_the_pages_pick_it() {
        let pick = |languages: &[&str]| language_for(languages.iter().map(|&l| l.to_owned()));
        assert_eq!(pick(&["zh-Hant-TW", "en-US"]), Language::ZhTw);
        assert_eq!(pick(&["zh_CN"]), Language::ZhTw);
        assert_eq!(pick(&["en-GB", "zh-TW"]), Language::En);
        assert_eq!(pick(&["ja-JP", "zh-TW", "en"]), Language::ZhTw);
        assert_eq!(pick(&["de-DE", "fr"]), Language::En);
        assert_eq!(pick(&[]), Language::En);
    }

    #[test]
    fn both_languages_have_every_text_used_here() {
        let keys = [
            OPEN_LINK,
            ACTION_FAILED,
            LINK_FAILED,
            UNKNOWN_ERROR,
            TEST_TITLE,
            TEST_BODY,
            DISCONNECTED_TITLE,
            DISCONNECTED_BODY,
            UPDATE_TITLE,
            UPDATE_BODY,
            APP_NAME,
            TRAY_OPEN,
            TRAY_SETTINGS,
            TRAY_QUIT,
            TRAY_UNREAD,
            TRAY_DOWN,
            TRAY_DOWN_SOME,
            CONNECTION_IDLE,
            CONNECTION_TOPICS_REFUSED,
            CONNECTION_CONNECTING,
            CONNECTION_CONNECTED,
        ];
        let errors: Vec<String> = ERROR_KINDS
            .iter()
            .map(|kind| format!("errors.{kind}"))
            .chain(
                CONNECTION_PROBLEMS
                    .iter()
                    .map(|problem| format!("connection.problem.{problem}")),
            )
            .collect();
        for file in [ZH_TW, EN] {
            let texts: Value = serde_json::from_str(file).unwrap();
            for key in keys
                .iter()
                .copied()
                .chain(errors.iter().map(String::as_str))
            {
                let text = find(&texts, key).unwrap_or_else(|| panic!("{key} is missing"));
                // The pages' texts can hold more than places to fill in: a choice of plurals, a
                // reference to another text. Nothing here reads those.
                assert!(!text.contains('|') && !text.contains('@'), "{key}: {text}");
            }
        }
    }

    #[test]
    fn places_are_filled_in_once() {
        let texts = Texts::of(Language::En);
        assert_eq!(texts.get(OPEN_LINK), "Open link");
        assert_eq!(Texts::of(Language::ZhTw).get(OPEN_LINK), "開啟連結");
        let failed = texts.fill(ACTION_FAILED, &[("label", "Open {label} door")]);
        assert!(failed.contains("Open {label} door"), "{failed}");
        assert!(!texts.fill(ACTION_FAILED, &[("label", "x")]).contains('{'));
        // A place nothing is given for stays as it is, and so does a key nobody filed.
        assert!(texts.fill(ACTION_FAILED, &[]).contains("{label}"));
        assert_eq!(texts.get("no.such.text"), "no.such.text");
        assert_eq!(texts.error("timeout"), texts.get("errors.timeout"));
        assert_eq!(texts.error("neverHeardOf"), texts.get(UNKNOWN_ERROR));
    }
}
