//! The links a notification opens on Windows: `<scheme>://notification/<code>/<tag>/<action>`.
//!
//! Any program and any web page can open a link of the app's scheme. The code is a random number
//! only the app knows, so a link without it did not come from one of the app's notifications
//! and is not read.

use crate::Pressed;

/// What comes between the scheme and the code.
const HOST: &str = "notification";

/// Makes and reads the links of one installation.
#[derive(Debug, Clone)]
pub struct Links {
    /// Everything up to the code: `<scheme>://notification/`.
    prefix: String,
    code: String,
}

/// A new code: 128 random bits from the system, as 32 hexadecimal digits.
pub fn new_code() -> Result<String, String> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).map_err(|error| error.to_string())?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Compares without stopping at the first difference, so that the time it takes says nothing
/// about how much of a guess was right.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .fold(0, |differences, (a, b)| differences | (a ^ b))
            == 0
}

/// Whether a part of a link is one the app writes: letters and digits only.
fn plain(part: &str) -> bool {
    !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

impl Links {
    /// `code` is the installation's own: made once with [`new_code`] and kept, so that the
    /// notifications of an earlier run still work.
    pub fn new(scheme: &str, code: &str) -> Self {
        Self {
            prefix: format!("{scheme}://{HOST}/"),
            code: code.to_owned(),
        }
    }

    /// The link that stands for a press on the notification `tag`.
    pub fn to(&self, tag: &str, action: &str) -> String {
        format!("{}{}/{tag}/{action}", self.prefix, self.code)
    }

    /// Reads a link back, if it is one of this installation's own. Anything else is nothing:
    /// another code, another shape, or more than the app would have written.
    pub fn read(&self, link: &str) -> Option<Pressed> {
        let rest = link.strip_prefix(&self.prefix)?;
        let mut parts = rest.split('/');
        let (code, tag, action) = (parts.next()?, parts.next()?, parts.next()?);
        let known = parts.next().is_none()
            && !self.code.is_empty()
            && same(code.as_bytes(), self.code.as_bytes())
            && plain(tag)
            && plain(action);
        known.then(|| Pressed {
            tag: tag.to_owned(),
            action: action.to_owned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: &str = "0123456789abcdef0123456789abcdef";

    fn links() -> Links {
        Links::new("ntfyshuo", CODE)
    }

    #[test]
    fn a_link_reads_back_as_the_press_it_was_made_for() {
        let link = links().to("m42", "a1");
        assert_eq!(link, format!("ntfyshuo://notification/{CODE}/m42/a1"));
        assert_eq!(
            links().read(&link),
            Some(Pressed {
                tag: "m42".to_owned(),
                action: "a1".to_owned()
            })
        );
    }

    #[test]
    fn a_link_the_app_did_not_make_is_not_read() {
        let other = Links::new("ntfyshuo", "ffffffffffffffffffffffffffffffff");
        for forged in [
            // No code, a wrong one, one that only starts right, one that is too long.
            "ntfyshuo://notification/m42/open".to_owned(),
            other.to("m42", "open"),
            format!("ntfyshuo://notification/{}/m42/open", &CODE[..31]),
            format!("ntfyshuo://notification/{CODE}0/m42/open"),
            "ntfyshuo://notification//m42/open".to_owned(),
            // The right code in the wrong place.
            format!("ntfyshuo://other/{CODE}/m42/open"),
            format!("https://notification/{CODE}/m42/open"),
            format!("NTFYSHUO://notification/{CODE}/m42/open"),
            format!("ntfyshuo://notification/m42/open?code={CODE}"),
            // More, or less, than the app writes.
            format!("ntfyshuo://notification/{CODE}/m42"),
            format!("ntfyshuo://notification/{CODE}/m42/"),
            format!("ntfyshuo://notification/{CODE}/m42/open/"),
            format!("ntfyshuo://notification/{CODE}/m42/open/again"),
            format!("ntfyshuo://notification/{CODE}/m42/open?x=1"),
            format!("ntfyshuo://notification/{CODE}/m42/open#x"),
            format!("ntfyshuo://notification/{CODE}/m 42/open"),
            format!("ntfyshuo://notification/{CODE}/../open"),
            format!("ntfyshuo://notification/{CODE}/m42/%6fpen"),
            String::new(),
        ] {
            assert_eq!(links().read(&forged), None, "{forged}");
        }
    }

    #[test]
    fn an_installation_without_a_code_reads_no_link() {
        let none = Links::new("ntfyshuo", "");
        assert_eq!(none.read("ntfyshuo://notification//m42/open"), None);
        assert_eq!(none.read(&none.to("m42", "open")), None);
    }

    #[test]
    fn codes_are_long_and_differ() {
        let (first, second) = (new_code().unwrap(), new_code().unwrap());
        assert_eq!(first.len(), 32);
        assert!(first.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_ne!(first, second);
    }
}
