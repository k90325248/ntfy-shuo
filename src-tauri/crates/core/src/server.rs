//! A ntfy server's address and the names of its topics, as the user types them.

use std::fmt;
use url::Url;

/// Why a server address was not accepted.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ServerUrlError {
    #[error("the address is empty")]
    Empty,
    #[error("the address is not a valid URL")]
    Invalid,
    #[error("only http:// and https:// addresses are supported")]
    UnsupportedScheme,
    /// A user name or password inside the address: sign-in details are kept apart from it.
    #[error("the address must not contain a user name or password")]
    HasCredentials,
    /// More than the server itself, such as `https://ntfy.sh/mytopic`.
    #[error("the address must be the server's, without a path")]
    HasPath,
}

/// The base address of a ntfy server in one spelling: scheme, host and, unless it is the scheme's
/// own, port, without a trailing slash. Two addresses that name the same server compare equal, so
/// this is what a server is known by.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ServerUrl(String);

impl ServerUrl {
    /// Reads an address as typed. One without a scheme is taken as `https://`.
    pub fn parse(input: &str) -> Result<Self, ServerUrlError> {
        let input = input.trim();
        if input.is_empty() {
            return Err(ServerUrlError::Empty);
        }
        let with_scheme = if input.contains("://") {
            input.to_owned()
        } else {
            format!("https://{input}")
        };
        let url = Url::parse(&with_scheme).map_err(|_| ServerUrlError::Invalid)?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err(ServerUrlError::UnsupportedScheme);
        }
        let host = url.host_str().ok_or(ServerUrlError::Invalid)?;
        if !url.username().is_empty() || url.password().is_some() {
            return Err(ServerUrlError::HasCredentials);
        }
        if url.path() != "/" || url.query().is_some() || url.fragment().is_some() {
            return Err(ServerUrlError::HasPath);
        }
        let port = url
            .port()
            .map(|port| format!(":{port}"))
            .unwrap_or_default();
        Ok(Self(format!("{}://{host}{port}", url.scheme())))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The server as it is named to the user: its host, with the port if the address has one.
    pub fn host(&self) -> &str {
        self.0.split_once("://").map_or(&self.0, |(_, host)| host)
    }

    /// Whether the connection is encrypted. An `http://` server works, with a warning
    /// (docs/requirements.md §3.3).
    pub fn is_encrypted(&self) -> bool {
        self.0.starts_with("https://")
    }
}

impl serde::Serialize for ServerUrl {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl fmt::Display for ServerUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The longest topic name a ntfy server accepts.
pub const TOPIC_MAX_LENGTH: usize = 64;

/// Whether `name` can be a topic: 1 to 64 letters, digits, `-` or `_`, which is what ntfy servers
/// accept.
pub fn is_valid_topic(name: &str) -> bool {
    (1..=TOPIC_MAX_LENGTH).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(input: &str) -> String {
        ServerUrl::parse(input).unwrap().to_string()
    }

    #[test]
    fn one_spelling_for_the_same_server() {
        assert_eq!(parsed("https://ntfy.sh"), "https://ntfy.sh");
        assert_eq!(parsed("  https://NTFY.sh/  "), "https://ntfy.sh");
        assert_eq!(parsed("https://ntfy.sh:443"), "https://ntfy.sh");
        assert_eq!(
            parsed("http://ntfy.example.com:80/"),
            "http://ntfy.example.com"
        );
        assert_eq!(
            ServerUrl::parse("HTTPS://Ntfy.Example.com:443/"),
            ServerUrl::parse("ntfy.example.com")
        );
    }

    #[test]
    fn a_server_is_named_by_its_host() {
        let host = |input: &str| ServerUrl::parse(input).unwrap().host().to_owned();
        assert_eq!(host("https://ntfy.sh"), "ntfy.sh");
        assert_eq!(host("http://127.0.0.1:2586/"), "127.0.0.1:2586");
    }

    #[test]
    fn https_unless_the_address_says_otherwise() {
        assert_eq!(parsed("ntfy.example.com"), "https://ntfy.example.com");
        assert_eq!(parsed("localhost:8080"), "https://localhost:8080");
        assert_eq!(parsed("http://localhost:8080"), "http://localhost:8080");
    }

    #[test]
    fn keeps_a_port_that_is_not_the_schemes_own() {
        assert_eq!(
            parsed("https://ntfy.example.com:8443"),
            "https://ntfy.example.com:8443"
        );
        assert_eq!(
            parsed("http://192.168.1.10:2586"),
            "http://192.168.1.10:2586"
        );
        assert_eq!(parsed("http://[::1]:8080"), "http://[::1]:8080");
    }

    #[test]
    fn tells_an_encrypted_connection_from_a_plain_one() {
        assert!(ServerUrl::parse("https://ntfy.sh").unwrap().is_encrypted());
        assert!(!ServerUrl::parse("http://ntfy.example.com")
            .unwrap()
            .is_encrypted());
    }

    #[test]
    fn rejects_what_is_not_a_server_address() {
        let error = |input: &str| ServerUrl::parse(input).unwrap_err();
        assert_eq!(error(""), ServerUrlError::Empty);
        assert_eq!(error("   "), ServerUrlError::Empty);
        assert_eq!(error("https://"), ServerUrlError::Invalid);
        assert_eq!(error("https://exa mple.com"), ServerUrlError::Invalid);
        assert_eq!(
            error("ftp://ntfy.example.com"),
            ServerUrlError::UnsupportedScheme
        );
        assert_eq!(
            error("ntfy://ntfy.example.com"),
            ServerUrlError::UnsupportedScheme
        );
        assert_eq!(
            error("https://user:secret@ntfy.example.com"),
            ServerUrlError::HasCredentials
        );
        assert_eq!(
            error("https://user@ntfy.example.com"),
            ServerUrlError::HasCredentials
        );
        assert_eq!(error("https://ntfy.sh/mytopic"), ServerUrlError::HasPath);
        assert_eq!(error("https://ntfy.sh/?auth=abc"), ServerUrlError::HasPath);
        assert_eq!(error("https://ntfy.sh/#top"), ServerUrlError::HasPath);
    }

    #[test]
    fn topic_names() {
        assert!(is_valid_topic("alerts"));
        assert!(is_valid_topic("Daily_scan-2026"));
        assert!(is_valid_topic(&"a".repeat(64)));
        assert!(!is_valid_topic(""));
        assert!(!is_valid_topic(&"a".repeat(65)));
        assert!(!is_valid_topic("with space"));
        assert!(!is_valid_topic("a,b"));
        assert!(!is_valid_topic("a/b"));
        assert!(!is_valid_topic("主題"));
    }
}
