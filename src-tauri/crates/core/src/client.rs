//! Talking to one ntfy server over HTTP: subscribing, fetching what was missed, and the account's
//! access tokens.

use std::error::Error as StdError;
use std::fmt;
use std::time::Duration;

use reqwest::{header, Method, RequestBuilder, Response, StatusCode};
use serde::Deserialize;

use crate::message::{parse_event, ServerEvent};
use crate::server::{is_valid_topic, ServerUrl};

/// The most topics a ntfy server accepts in one subscription.
pub const MAX_TOPICS: usize = 150;

/// How long a server gets to answer a request. A subscription, once answered, stays open for as
/// long as lines keep coming.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// How long a subscription may stay silent before it counts as dead. Servers send a keepalive
/// every 45 seconds unless told otherwise, and ntfy's own Android app gives up after 77.
pub const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(90);

const MAX_LINE_BYTES: usize = 8 * 1024 * 1024;
const MAX_JSON_BYTES: usize = 4 * 1024 * 1024;
const MAX_ERROR_BYTES: usize = 64 * 1024;

/// How to sign in to a server.
#[derive(Clone, PartialEq, Eq, Default)]
pub enum Credentials {
    #[default]
    Anonymous,
    Basic {
        username: String,
        password: String,
    },
    /// An access token (`tk_…`).
    Token(String),
}

// Never the secret itself: this ends up in logs and panic messages.
impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Anonymous => f.write_str("Anonymous"),
            Self::Basic { username, .. } => write!(f, "Basic({username})"),
            Self::Token(_) => f.write_str("Token"),
        }
    }
}

/// Which of the messages a server still keeps to send before the new ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Since {
    /// None of them.
    Nothing,
    /// All of them.
    All,
    /// Those after the message with this id. A server that no longer knows the id sends all it
    /// keeps.
    Id(String),
}

/// Why a request did not get what it asked for.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ClientError {
    /// No connection: the name does not resolve, nothing listens, the network is down.
    #[error("the server cannot be reached: {0}")]
    Unreachable(String),
    /// The server's certificate is not one this computer trusts.
    #[error("the server's certificate is not trusted: {0}")]
    Certificate(String),
    /// No answer in time, or a subscription that went silent.
    #[error("the server did not answer in time")]
    Timeout,
    /// The server ended the subscription.
    #[error("the server closed the connection")]
    Closed,
    /// Not signed in, or with details the server does not accept.
    #[error("the server did not accept the sign-in details")]
    Unauthorized,
    /// Signed in or not, this is not allowed.
    #[error("the server does not allow this")]
    Forbidden,
    #[error("too many requests")]
    RateLimited {
        /// How long the server asks to wait, in seconds.
        retry_after: Option<u64>,
    },
    /// The server has no such address: it is too old for the request, or not a ntfy server.
    #[error("the server does not know this request")]
    NotFound,
    #[error("the server answered with an error ({status}): {message}")]
    Server {
        status: u16,
        /// ntfy's own error number, such as 40101.
        code: Option<u32>,
        message: String,
    },
    /// An answer that is not what a ntfy server sends, or a request that cannot be made.
    #[error("{0}")]
    Invalid(String),
}

impl ClientError {
    /// Why a request to some other server than a ntfy one failed, in words.
    pub(crate) fn describe(error: reqwest::Error) -> String {
        match Self::from_reqwest(error) {
            Self::Unreachable(detail) | Self::Certificate(detail) | Self::Invalid(detail) => detail,
            other => other.to_string(),
        }
    }

    fn from_reqwest(error: reqwest::Error) -> Self {
        let error = error.without_url();
        if let Some(tls) = tls_error(&error) {
            return match tls {
                rustls::Error::InvalidCertificate(_) => Self::Certificate(tls.to_string()),
                other => Self::Unreachable(other.to_string()),
            };
        }
        if error.is_timeout() {
            return Self::Timeout;
        }
        // The innermost cause says the most: "connection refused", "failed to lookup address".
        let mut cause: &dyn StdError = &error;
        while let Some(source) = cause.source() {
            cause = source;
        }
        Self::Unreachable(cause.to_string())
    }
}

/// The TLS error behind a failed request, if that is what failed it.
fn tls_error<'a>(error: &'a (dyn StdError + 'static)) -> Option<&'a rustls::Error> {
    if let Some(tls) = error.downcast_ref::<rustls::Error>() {
        return Some(tls);
    }
    // An I/O error's own source skips what it wraps, and what it wraps may be another I/O error.
    if let Some(wrapped) = error
        .downcast_ref::<std::io::Error>()
        .and_then(std::io::Error::get_ref)
    {
        if let Some(tls) = tls_error(wrapped) {
            return Some(tls);
        }
    }
    error.source().and_then(tls_error)
}

/// The HTTP client every connection to a server goes through. It checks certificates against the
/// system's own trust settings and follows the system's proxy.
pub fn http_client() -> Result<reqwest::Client, ClientError> {
    // rustls is built without a default provider, so name one. A second call changes nothing.
    // ring is marked deprecated for lacking post-quantum key exchange; the alternative, aws-lc-rs,
    // needs CMake and NASM to build on Windows.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .user_agent(concat!("NtfyShuo/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(CONNECT_TIMEOUT)
        .tcp_keepalive(Duration::from_secs(30))
        // Subscriptions over HTTP/2 share one connection: notice when it dies.
        .http2_keep_alive_interval(Duration::from_secs(30))
        .http2_keep_alive_timeout(Duration::from_secs(20))
        .http2_keep_alive_while_idle(true)
        .build()
        .map_err(|error| ClientError::Invalid(error.to_string()))
}

/// The account a server knows the credentials by.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Account {
    /// `*` when not signed in.
    pub username: String,
    /// `anonymous`, `user` or `admin`.
    #[serde(default)]
    pub role: String,
    /// The subscriptions kept in the account, as ntfy's web app syncs them.
    #[serde(default)]
    pub subscriptions: Vec<AccountSubscription>,
    #[serde(default)]
    limits: Option<AccountLimits>,
}

impl Account {
    pub fn is_anonymous(&self) -> bool {
        self.role == "anonymous" || self.username == "*"
    }

    /// How long the server keeps messages for this account, in seconds.
    pub fn message_retention(&self) -> Option<i64> {
        self.limits.as_ref()?.messages_expiry_duration
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct AccountSubscription {
    pub base_url: String,
    pub topic: String,
    #[serde(default)]
    pub display_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct AccountLimits {
    #[serde(default)]
    messages_expiry_duration: Option<i64>,
}

/// An access token as the server issued or changed it.
#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct IssuedToken {
    pub token: String,
    #[serde(default)]
    pub label: Option<String>,
    /// When it stops working, in Unix seconds. Absent for one that never does.
    #[serde(default)]
    pub expires: Option<i64>,
}

impl fmt::Debug for IssuedToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IssuedToken")
            .field("label", &self.label)
            .field("expires", &self.expires)
            .finish_non_exhaustive()
    }
}

#[derive(Deserialize)]
struct ErrorBody {
    #[serde(default)]
    code: Option<u32>,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Deserialize)]
struct Health {
    #[serde(default)]
    healthy: bool,
}

/// One ntfy server, with the credentials to use on it.
#[derive(Debug, Clone)]
pub struct Client {
    http: reqwest::Client,
    server: ServerUrl,
    credentials: Credentials,
}

impl Client {
    pub fn new(http: reqwest::Client, server: ServerUrl, credentials: Credentials) -> Self {
        Self {
            http,
            server,
            credentials,
        }
    }

    pub fn server(&self) -> &ServerUrl {
        &self.server
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        let request = self.http.request(method, format!("{}{path}", self.server));
        match &self.credentials {
            Credentials::Anonymous => request,
            Credentials::Basic { username, password } => {
                request.basic_auth(username, Some(password))
            }
            Credentials::Token(token) => request.bearer_auth(token),
        }
    }

    /// Sends a request and hands back the answer once the server has accepted it.
    async fn send(&self, request: RequestBuilder) -> Result<Response, ClientError> {
        let response = tokio::time::timeout(REQUEST_TIMEOUT, request.send())
            .await
            .map_err(|_| ClientError::Timeout)?
            .map_err(ClientError::from_reqwest)?;
        if response.status().is_success() {
            Ok(response)
        } else {
            Err(error_of(response).await)
        }
    }

    async fn json<T: serde::de::DeserializeOwned>(
        &self,
        request: RequestBuilder,
    ) -> Result<T, ClientError> {
        let response = self.send(request).await?;
        let body = tokio::time::timeout(REQUEST_TIMEOUT, read_limited(response, MAX_JSON_BYTES))
            .await
            .map_err(|_| ClientError::Timeout)??;
        serde_json::from_slice(&body)
            .map_err(|_| ClientError::Invalid("the answer is not what a ntfy server sends".into()))
    }

    /// Whether the address is a ntfy server that is up.
    pub async fn health(&self) -> Result<(), ClientError> {
        let health: Health = self.json(self.request(Method::GET, "/v1/health")).await?;
        if health.healthy {
            Ok(())
        } else {
            Err(ClientError::Server {
                status: StatusCode::OK.as_u16(),
                code: None,
                message: "the server reports that it is not healthy".into(),
            })
        }
    }

    /// The account the credentials belong to. A server answers this without credentials too, with
    /// the anonymous account.
    pub async fn account(&self) -> Result<Account, ClientError> {
        self.json(self.request(Method::GET, "/v1/account")).await
    }

    /// Whether the credentials may read `topic`.
    pub async fn can_read(&self, topic: &str) -> Result<bool, ClientError> {
        if !is_valid_topic(topic) {
            return Err(ClientError::Invalid(format!("not a topic name: {topic}")));
        }
        match self
            .send(self.request(Method::GET, &format!("/{topic}/auth")))
            .await
        {
            Ok(_) => Ok(true),
            Err(ClientError::Forbidden) => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// Opens a subscription to `topics`. The server first sends what `since` asks for of the
    /// messages it keeps, then every new one as it is published.
    pub async fn subscribe(
        &self,
        topics: &[String],
        since: &Since,
    ) -> Result<EventStream, ClientError> {
        let path = subscription_path(topics, since, false)?;
        let response = self.send(self.request(Method::GET, &path)).await?;
        EventStream::new(response, DEFAULT_IDLE_TIMEOUT)
    }

    /// Fetches what `since` asks for of the messages the server keeps for `topics`, oldest first
    /// within each topic, and nothing after that.
    pub async fn poll(
        &self,
        topics: &[String],
        since: &Since,
    ) -> Result<Vec<ServerEvent>, ClientError> {
        let path = subscription_path(topics, since, true)?;
        let response = self.send(self.request(Method::GET, &path)).await?;
        let mut stream = EventStream::new(response, REQUEST_TIMEOUT)?;
        let mut events = Vec::new();
        while let Some(event) = stream.next().await? {
            events.push(event);
        }
        Ok(events)
    }

    /// Has the server issue an access token for the account. Needs the account's password
    /// (`Credentials::Basic`) or another of its tokens. `expires` is in Unix seconds.
    pub async fn create_token(
        &self,
        label: &str,
        expires: i64,
    ) -> Result<IssuedToken, ClientError> {
        let body = serde_json::json!({ "label": label, "expires": expires });
        self.json(self.request(Method::POST, "/v1/account/token").json(&body))
            .await
    }

    /// Moves the day `token` stops working to `expires`, in Unix seconds.
    pub async fn extend_token(
        &self,
        token: &str,
        expires: i64,
    ) -> Result<IssuedToken, ClientError> {
        let body = serde_json::json!({ "token": token, "expires": expires });
        self.json(self.request(Method::PATCH, "/v1/account/token").json(&body))
            .await
    }

    /// Makes `token` stop working now.
    pub async fn revoke_token(&self, token: &str) -> Result<(), ClientError> {
        let mut value = header::HeaderValue::from_str(token)
            .map_err(|_| ClientError::Invalid("not an access token".into()))?;
        value.set_sensitive(true);
        self.send(
            self.request(Method::DELETE, "/v1/account/token")
                .header("X-Token", value),
        )
        .await
        .map(|_| ())
    }
}

/// Whether `id` looks like a message id, and so can go into an address as it is.
pub(crate) fn is_message_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

fn subscription_path(topics: &[String], since: &Since, poll: bool) -> Result<String, ClientError> {
    if topics.is_empty() {
        return Err(ClientError::Invalid("no topics to subscribe to".into()));
    }
    if topics.len() > MAX_TOPICS {
        return Err(ClientError::Invalid(format!(
            "a server takes at most {MAX_TOPICS} topics in one subscription"
        )));
    }
    if let Some(topic) = topics.iter().find(|topic| !is_valid_topic(topic)) {
        return Err(ClientError::Invalid(format!("not a topic name: {topic}")));
    }
    let mut query = Vec::new();
    if poll {
        query.push("poll=1".to_owned());
    }
    match since {
        // A subscription sends nothing old unless asked; a poll sends everything.
        Since::Nothing if poll => query.push("since=none".to_owned()),
        Since::Nothing => {}
        Since::All => query.push("since=all".to_owned()),
        Since::Id(id) if is_message_id(id) => query.push(format!("since={id}")),
        Since::Id(_) => return Err(ClientError::Invalid("not a message id".into())),
    }
    let mut path = format!("/{}/json", topics.join(","));
    if !query.is_empty() {
        path.push('?');
        path.push_str(&query.join("&"));
    }
    Ok(path)
}

async fn read_limited(mut response: Response, limit: usize) -> Result<Vec<u8>, ClientError> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(ClientError::from_reqwest)? {
        if body.len() + chunk.len() > limit {
            return Err(ClientError::Invalid("the answer is too long".into()));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// What a refusal means.
async fn error_of(response: Response) -> ClientError {
    let status = response.status();
    let retry_after = response
        .headers()
        .get(header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok());
    match status {
        StatusCode::UNAUTHORIZED => return ClientError::Unauthorized,
        StatusCode::FORBIDDEN => return ClientError::Forbidden,
        StatusCode::NOT_FOUND => return ClientError::NotFound,
        StatusCode::TOO_MANY_REQUESTS => return ClientError::RateLimited { retry_after },
        _ => {}
    }
    let body = tokio::time::timeout(REQUEST_TIMEOUT, read_limited(response, MAX_ERROR_BYTES))
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default();
    let body: Option<ErrorBody> = serde_json::from_slice(&body).ok();
    ClientError::Server {
        status: status.as_u16(),
        code: body.as_ref().and_then(|body| body.code),
        message: body
            .and_then(|body| body.error)
            .or_else(|| status.canonical_reason().map(str::to_owned))
            .unwrap_or_default(),
    }
}

/// Splits what arrives into lines, however the network cuts it up.
#[derive(Debug, Default)]
struct LineBuffer {
    bytes: Vec<u8>,
    /// How much of `bytes` is known to hold no line break.
    scanned: usize,
}

impl LineBuffer {
    fn push(&mut self, chunk: &[u8]) {
        self.bytes.extend_from_slice(chunk);
    }

    /// The next complete line, without its line break.
    fn next_line(&mut self) -> Option<Vec<u8>> {
        match self.bytes[self.scanned..]
            .iter()
            .position(|byte| *byte == b'\n')
        {
            Some(position) => {
                let end = self.scanned + position;
                let mut line: Vec<u8> = self.bytes.drain(..=end).collect();
                line.pop();
                self.scanned = 0;
                Some(line)
            }
            None => {
                self.scanned = self.bytes.len();
                None
            }
        }
    }

    /// How much of a line that is not complete yet is being held.
    fn pending(&self) -> usize {
        self.bytes.len()
    }
}

/// An open subscription, or the answer to a poll: the server's events, one at a time.
#[derive(Debug)]
pub struct EventStream {
    response: Response,
    lines: LineBuffer,
    idle_timeout: Duration,
    ended: bool,
}

impl EventStream {
    fn new(response: Response, idle_timeout: Duration) -> Result<Self, ClientError> {
        let is_event_stream = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.starts_with("application/x-ndjson"));
        if !is_event_stream {
            // A sign-in page of a Wi-Fi network, a web server at the wrong address…
            return Err(ClientError::Invalid(
                "the answer is not what a ntfy server sends".into(),
            ));
        }
        Ok(Self {
            response,
            lines: LineBuffer::default(),
            idle_timeout,
            ended: false,
        })
    }

    /// Sets how long the server may stay silent before [`EventStream::next`] gives up.
    pub fn with_idle_timeout(mut self, idle_timeout: Duration) -> Self {
        self.idle_timeout = idle_timeout;
        self
    }

    /// The next event, or `None` once the server has ended the stream. Dropping the future this
    /// returns loses nothing: what has arrived is kept for the next call.
    pub async fn next(&mut self) -> Result<Option<ServerEvent>, ClientError> {
        loop {
            while let Some(line) = self.lines.next_line() {
                let line = String::from_utf8_lossy(&line);
                let line = line.trim();
                if line.is_empty() {
                    continue;
                }
                match parse_event(line) {
                    Ok(event) => return Ok(Some(event)),
                    Err(error) => log::warn!("skipped a line of a subscription: {error}"),
                }
            }
            if self.ended {
                return Ok(None);
            }
            if self.lines.pending() > MAX_LINE_BYTES {
                return Err(ClientError::Invalid("a line is too long".into()));
            }
            let chunk = tokio::time::timeout(self.idle_timeout, self.response.chunk())
                .await
                .map_err(|_| ClientError::Timeout)?
                .map_err(ClientError::from_reqwest)?;
            match chunk {
                Some(chunk) => self.lines.push(&chunk),
                None => {
                    // A last line without a line break still counts.
                    self.ended = true;
                    self.lines.push(b"\n");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn topics(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn subscription_addresses() {
        let path = |names: &[&str], since: Since, poll: bool| {
            subscription_path(&topics(names), &since, poll).unwrap()
        };
        assert_eq!(path(&["alerts"], Since::Nothing, false), "/alerts/json");
        assert_eq!(
            path(&["alerts", "backups"], Since::All, false),
            "/alerts,backups/json?since=all"
        );
        assert_eq!(
            path(&["alerts"], Since::Id("L9xl1SPNp5qh".into()), false),
            "/alerts/json?since=L9xl1SPNp5qh"
        );
        assert_eq!(
            path(&["alerts"], Since::All, true),
            "/alerts/json?poll=1&since=all"
        );
        assert_eq!(
            path(&["alerts"], Since::Nothing, true),
            "/alerts/json?poll=1&since=none"
        );
    }

    #[test]
    fn subscriptions_that_cannot_be_asked_for() {
        let error = |names: &[&str], since: Since| {
            subscription_path(&topics(names), &since, false).unwrap_err()
        };
        assert!(matches!(error(&[], Since::All), ClientError::Invalid(_)));
        assert!(matches!(
            error(&["ok", "not ok"], Since::All),
            ClientError::Invalid(_)
        ));
        assert!(matches!(
            error(&["alerts"], Since::Id("a&poll=1".into())),
            ClientError::Invalid(_)
        ));
        let many: Vec<String> = (0..=MAX_TOPICS).map(|index| format!("t{index}")).collect();
        assert!(matches!(
            subscription_path(&many, &Since::All, false),
            Err(ClientError::Invalid(_))
        ));
    }

    #[test]
    fn lines_however_they_are_cut() {
        let mut lines = LineBuffer::default();
        lines.push(b"{\"a\":");
        assert_eq!(lines.next_line(), None);
        lines.push(b"1}\n{\"b\":2}\n{\"c\"");
        assert_eq!(lines.next_line().as_deref(), Some(&b"{\"a\":1}"[..]));
        assert_eq!(lines.next_line().as_deref(), Some(&b"{\"b\":2}"[..]));
        assert_eq!(lines.next_line(), None);
        assert_eq!(lines.pending(), 4);
        lines.push(b":3}\n\n");
        assert_eq!(lines.next_line().as_deref(), Some(&b"{\"c\":3}"[..]));
        assert_eq!(lines.next_line().as_deref(), Some(&b""[..]));
        assert_eq!(lines.next_line(), None);
        assert_eq!(lines.pending(), 0);
    }

    #[test]
    fn secrets_stay_out_of_debug_output() {
        let basic = Credentials::Basic {
            username: "phil".into(),
            password: "hunter2".into(),
        };
        assert_eq!(format!("{basic:?}"), "Basic(phil)");
        assert_eq!(
            format!("{:?}", Credentials::Token("tk_secret".into())),
            "Token"
        );
        let token = IssuedToken {
            token: "tk_secret".into(),
            label: Some("Ntfy Shuo".into()),
            expires: Some(1),
        };
        assert!(!format!("{token:?}").contains("tk_secret"));
    }
}
