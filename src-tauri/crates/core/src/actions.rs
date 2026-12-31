//! What a message's buttons and links do, as far as that needs no window.

use std::collections::BTreeMap;
use std::time::Duration;

use reqwest::header::{HeaderName, HeaderValue};

use crate::client::ClientError;

/// How long an `http` button waits for the server it calls.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ActionError {
    #[error("the address cannot be requested")]
    InvalidAddress,
    #[error("\"{0}\" is not an HTTP method")]
    InvalidMethod(String),
    /// The server answered, but not with a success.
    #[error("the server answered {0}")]
    Refused(u16),
    #[error("the server did not answer in time")]
    Timeout,
    #[error("{0}")]
    Unreachable(String),
}

/// Sends the request of an `http` button and returns the status it was answered with. Like
/// ntfy's own apps, it counts any 2xx answer as done and everything else as failed.
///
/// The request goes out as the message describes it and carries nothing of the app's own: no
/// sign-in details, whatever server it is for.
pub async fn send_http(
    http: &reqwest::Client,
    url: &str,
    method: &str,
    headers: &BTreeMap<String, String>,
    body: Option<&str>,
) -> Result<u16, ActionError> {
    let url = reqwest::Url::parse(url)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https"))
        .ok_or(ActionError::InvalidAddress)?;
    let method = reqwest::Method::from_bytes(method.trim().to_ascii_uppercase().as_bytes())
        .map_err(|_| ActionError::InvalidMethod(method.to_owned()))?;
    let mut request = http.request(method, url);
    for (name, value) in headers {
        // A header that cannot be sent is left out, as a browser would.
        if let (Ok(name), Ok(value)) = (
            HeaderName::from_bytes(name.trim().as_bytes()),
            HeaderValue::from_str(value),
        ) {
            request = request.header(name, value);
        }
    }
    if let Some(body) = body {
        request = request.body(body.to_owned());
    }
    let response = tokio::time::timeout(REQUEST_TIMEOUT, request.send())
        .await
        .map_err(|_| ActionError::Timeout)?
        .map_err(|error| {
            if error.is_timeout() {
                ActionError::Timeout
            } else {
                ActionError::Unreachable(ClientError::describe(error))
            }
        })?;
    let status = response.status();
    if status.is_success() {
        Ok(status.as_u16())
    } else {
        Err(ActionError::Refused(status.as_u16()))
    }
}

/// The address a message asks to open, if it is one this app hands to the system: a web page or
/// a mail address. Anything else a message names (a file, another app's own scheme) is not
/// opened on a publisher's word.
pub fn openable_link(link: &str) -> Option<String> {
    let url = url::Url::parse(link.trim()).ok()?;
    match url.scheme() {
        "http" | "https" if url.host_str().is_some() => Some(url.into()),
        "mailto" => Some(url.into()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_pages_and_mail_addresses_are_opened() {
        assert_eq!(
            openable_link(" https://example.com/a?b=c#d ").as_deref(),
            Some("https://example.com/a?b=c#d")
        );
        assert_eq!(
            openable_link("http://192.168.1.10:8080").as_deref(),
            Some("http://192.168.1.10:8080/")
        );
        assert_eq!(
            openable_link("mailto:phil@example.com").as_deref(),
            Some("mailto:phil@example.com")
        );
        for refused in [
            "",
            "example.com",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "ntfyshuo://open/1",
            "geo:0,0",
            "https://",
            "data:text/html,hello",
        ] {
            assert_eq!(openable_link(refused), None, "{refused:?}");
        }
    }

    #[tokio::test]
    async fn a_request_that_cannot_be_made_is_refused_before_it_is_sent() {
        let http = crate::client::http_client().unwrap();
        let none = BTreeMap::new();
        assert_eq!(
            send_http(&http, "ftp://example.com/file", "GET", &none, None).await,
            Err(ActionError::InvalidAddress)
        );
        assert_eq!(
            send_http(&http, "not an address", "POST", &none, None).await,
            Err(ActionError::InvalidAddress)
        );
        assert_eq!(
            send_http(&http, "http://127.0.0.1:9/", "GET IT", &none, None).await,
            Err(ActionError::InvalidMethod("GET IT".into()))
        );
    }
}
