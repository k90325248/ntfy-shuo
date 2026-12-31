//! What the tests share: a ntfy server to publish to, stand-ins for servers that misbehave, and a
//! way to wait for the engine.

#![allow(dead_code)]

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ntfy_shuo_core::client::{http_client, Client, Credentials};
use ntfy_shuo_core::engine::{ConnectionState, CoreEvent, Engine, EngineOptions};
use ntfy_shuo_core::server::ServerUrl;
use ntfy_shuo_core::store::{Store, StoredMessage};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Handle;
use tokio::sync::broadcast;
use tokio::task::JoinHandle;

/// How long a test waits for something that should happen.
pub const PATIENCE: Duration = Duration::from_secs(30);

/// The address of the server `scripts/ntfy-test-server.sh` starts.
pub fn ntfy_url() -> String {
    std::env::var("NTFY_TEST_URL").unwrap_or_else(|_| "http://127.0.0.1:2586".to_owned())
}

/// The account that script creates. It exists only on that server.
pub fn test_account() -> Credentials {
    Credentials::Basic {
        username: std::env::var("NTFY_TEST_USER").unwrap_or_else(|_| "tester".to_owned()),
        password: std::env::var("NTFY_TEST_PASSWORD")
            .unwrap_or_else(|_| "ntfy-shuo-test-password".to_owned()),
    }
}

/// A topic no other test uses, so that tests can share the server and run side by side.
pub fn topic(prefix: &str) -> String {
    format!("{prefix}-{:016x}", fastrand::u64(..))
}

pub fn client(url: &str, credentials: Credentials) -> Client {
    Client::new(
        http_client().unwrap(),
        ServerUrl::parse(url).unwrap(),
        credentials,
    )
}

/// Publishes to the test server, straight to it whatever the engine is connected through.
pub struct Publisher {
    http: reqwest::Client,
    credentials: Credentials,
}

impl Publisher {
    pub fn new() -> Self {
        Self::with(Credentials::Anonymous)
    }

    pub fn with(credentials: Credentials) -> Self {
        Self {
            http: http_client().unwrap(),
            credentials,
        }
    }

    async fn request(
        &self,
        method: reqwest::Method,
        path: &str,
        headers: &[(&str, &str)],
        body: &str,
    ) -> String {
        let mut request = self
            .http
            .request(method, format!("{}/{path}", ntfy_url()))
            .body(body.to_owned());
        if let Credentials::Basic { username, password } = &self.credentials {
            request = request.basic_auth(username, Some(password));
        }
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let response = request.send().await.unwrap();
        assert!(
            response.status().is_success(),
            "the test server refused {path}: {}",
            response.status()
        );
        let answer: serde_json::Value = response.json().await.unwrap();
        answer["id"].as_str().unwrap().to_owned()
    }

    /// Publishes a message and returns its id.
    pub async fn send(&self, topic: &str, body: &str) -> String {
        self.send_with(topic, body, &[]).await
    }

    pub async fn send_with(&self, topic: &str, body: &str, headers: &[(&str, &str)]) -> String {
        self.request(reqwest::Method::POST, topic, headers, body)
            .await
    }

    /// Marks a message as read for everyone.
    pub async fn clear(&self, topic: &str, sequence_id: &str) -> String {
        let path = format!("{topic}/{sequence_id}/clear");
        self.request(reqwest::Method::PUT, &path, &[], "").await
    }

    /// Removes a message for everyone.
    pub async fn delete(&self, topic: &str, sequence_id: &str) -> String {
        let path = format!("{topic}/{sequence_id}");
        self.request(reqwest::Method::DELETE, &path, &[], "").await
    }
}

/// Stands between the engine and the test server, to cut the connection on demand.
pub struct Proxy {
    address: SocketAddr,
    open: Arc<AtomicBool>,
    links: Arc<Mutex<Vec<JoinHandle<()>>>>,
    accepting: JoinHandle<()>,
}

impl Proxy {
    pub async fn start() -> Self {
        let upstream = ntfy_url()
            .trim_start_matches("http://")
            .trim_end_matches('/')
            .to_owned();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let open = Arc::new(AtomicBool::new(true));
        let links = Arc::new(Mutex::new(Vec::new()));
        let accepting = tokio::spawn({
            let open = Arc::clone(&open);
            let links = Arc::clone(&links);
            async move {
                loop {
                    let Ok((mut incoming, _)) = listener.accept().await else {
                        return;
                    };
                    if !open.load(Ordering::SeqCst) {
                        // Dropped at once: the caller sees a connection that goes nowhere.
                        continue;
                    }
                    let upstream = upstream.clone();
                    let link = tokio::spawn(async move {
                        if let Ok(mut outgoing) = TcpStream::connect(&upstream).await {
                            let _ =
                                tokio::io::copy_bidirectional(&mut incoming, &mut outgoing).await;
                        }
                    });
                    links.lock().unwrap().push(link);
                }
            }
        });
        Self {
            address,
            open,
            links,
            accepting,
        }
    }

    pub fn url(&self) -> String {
        format!("http://{}", self.address)
    }

    /// Breaks every connection and lets no new one through.
    pub fn cut(&self) {
        self.open.store(false, Ordering::SeqCst);
        for link in self.links.lock().unwrap().drain(..) {
            link.abort();
        }
    }

    /// Lets connections through again.
    pub fn restore(&self) {
        self.open.store(true, Ordering::SeqCst);
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.accepting.abort();
        self.cut();
    }
}

/// What a stand-in server does once a request has arrived.
#[derive(Clone)]
pub enum Step {
    Write(&'static str),
    Pause(Duration),
    /// Keeps the connection open and says nothing more.
    Hang,
}

/// A server that answers every request the same way, to play the ones that misbehave.
pub struct StandIn {
    address: SocketAddr,
    accepting: JoinHandle<()>,
}

impl StandIn {
    pub async fn start(steps: Vec<Step>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let accepting = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    return;
                };
                let steps = steps.clone();
                tokio::spawn(async move {
                    let mut request = Vec::new();
                    let mut buffer = [0u8; 1024];
                    while !request.windows(4).any(|window| window == b"\r\n\r\n") {
                        match stream.read(&mut buffer).await {
                            Ok(0) | Err(_) => return,
                            Ok(read) => request.extend_from_slice(&buffer[..read]),
                        }
                    }
                    for step in steps {
                        match step {
                            Step::Write(text) => {
                                if stream.write_all(text.as_bytes()).await.is_err() {
                                    return;
                                }
                                let _ = stream.flush().await;
                            }
                            Step::Pause(pause) => tokio::time::sleep(pause).await,
                            Step::Hang => std::future::pending::<()>().await,
                        }
                    }
                    let _ = stream.shutdown().await;
                });
            }
        });
        Self { address, accepting }
    }

    /// A server that answers with a status and a body, then closes.
    pub async fn answering(response: &'static str) -> Self {
        Self::start(vec![Step::Write(response)]).await
    }

    pub fn url(&self) -> String {
        format!("http://{}", self.address)
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        self.accepting.abort();
    }
}

/// A request a [`Responder`] received.
#[derive(Debug, Clone)]
pub struct Request {
    pub method: String,
    pub path: String,
    /// Names in lower case.
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(header, _)| header == name)
            .map(|(_, value)| value.as_str())
    }
}

/// A whole HTTP answer, to hand to a [`Responder`].
pub fn answer(status: &str, content_type: &str, body: &[u8]) -> Vec<u8> {
    let mut answer = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    answer.extend_from_slice(body);
    answer
}

/// A server that reads each request whole, remembers it, and answers what it is told to: to play
/// a server other than ntfy, or one that does only part of what ntfy does.
pub struct Responder {
    address: SocketAddr,
    accepting: JoinHandle<()>,
    requests: Arc<Mutex<Vec<Request>>>,
}

impl Responder {
    pub async fn start(respond: impl Fn(&Request) -> Vec<u8> + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let received = Arc::clone(&requests);
        let respond = Arc::new(respond);
        let accepting = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    return;
                };
                let received = Arc::clone(&received);
                let respond = Arc::clone(&respond);
                tokio::spawn(async move {
                    let Some(request) = read_request(&mut stream).await else {
                        return;
                    };
                    let answer = respond(&request);
                    received.lock().unwrap().push(request);
                    let _ = stream.write_all(&answer).await;
                    let _ = stream.shutdown().await;
                });
            }
        });
        Self {
            address,
            accepting,
            requests,
        }
    }

    pub fn url(&self) -> String {
        format!("http://{}", self.address)
    }

    /// The requests received so far, oldest first.
    pub fn requests(&self) -> Vec<Request> {
        self.requests.lock().unwrap().clone()
    }
}

impl Drop for Responder {
    fn drop(&mut self) {
        self.accepting.abort();
    }
}

async fn read_request(stream: &mut TcpStream) -> Option<Request> {
    let mut received = Vec::new();
    let mut buffer = [0u8; 4096];
    let head_end = loop {
        if let Some(at) = received.windows(4).position(|window| window == b"\r\n\r\n") {
            break at;
        }
        match stream.read(&mut buffer).await {
            Ok(0) | Err(_) => return None,
            Ok(read) => received.extend_from_slice(&buffer[..read]),
        }
    };
    let head = String::from_utf8_lossy(&received[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut request_line = lines.next()?.split(' ');
    let method = request_line.next()?.to_owned();
    let path = request_line.next()?.to_owned();
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_owned()))
        .collect();
    let length: usize = headers
        .iter()
        .find(|(name, _)| name == "content-length")
        .and_then(|(_, value)| value.parse().ok())
        .unwrap_or(0);
    let mut body = received[head_end + 4..].to_vec();
    while body.len() < length {
        match stream.read(&mut buffer).await {
            Ok(0) | Err(_) => return None,
            Ok(read) => body.extend_from_slice(&buffer[..read]),
        }
    }
    Some(Request {
        method,
        path,
        headers,
        body: String::from_utf8_lossy(&body).into_owned(),
    })
}

/// An address nothing listens at.
pub async fn dead_url() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    format!("http://{address}")
}

/// An engine with one server in its store, and everything a test needs to watch it.
pub struct Harness {
    pub store: Store,
    pub engine: Engine,
    pub events: broadcast::Receiver<CoreEvent>,
    pub server_id: i64,
    /// Every event seen so far while waiting.
    pub seen: Vec<CoreEvent>,
}

/// Quick to give up and quick to try again, so that tests of failures do not take minutes.
pub fn quick_options() -> EngineOptions {
    EngineOptions {
        idle_timeout: Duration::from_secs(20),
        retry_min: Duration::from_millis(100),
        retry_max: Duration::from_millis(400),
        sign_in_retry: Duration::from_millis(300),
        ..Default::default()
    }
}

impl Harness {
    /// Sets up an engine for the server at `url` following `topics`. Nothing connects until
    /// [`Engine::sync`] is called.
    pub fn new(
        url: &str,
        credentials: Credentials,
        topics: &[&str],
        options: EngineOptions,
    ) -> Self {
        let store = Store::open_in_memory().unwrap();
        let server_id = store
            .add_server(&ServerUrl::parse(url).unwrap(), now())
            .unwrap()
            .id;
        for topic in topics {
            store.add_subscription(server_id, topic, now()).unwrap();
        }
        let engine = Engine::new(
            Handle::current(),
            store.clone(),
            http_client().unwrap(),
            move |_| credentials.clone(),
            options,
        );
        let events = engine.events();
        Self {
            store,
            engine,
            events,
            server_id,
            seen: Vec::new(),
        }
    }

    /// Waits for an event `pick` accepts and returns what it made of it.
    pub async fn wait_for<T>(
        &mut self,
        what: &str,
        mut pick: impl FnMut(&CoreEvent) -> Option<T>,
    ) -> T {
        let waiting = async {
            loop {
                let event = self.events.recv().await.expect("the engine is gone");
                let picked = pick(&event);
                self.seen.push(event);
                if let Some(picked) = picked {
                    return picked;
                }
            }
        };
        match tokio::time::timeout(PATIENCE, waiting).await {
            Ok(picked) => picked,
            Err(_) => panic!("waited in vain for {what}"),
        }
    }

    pub async fn wait_until_connected(&mut self) {
        self.wait_for("the connection", |event| {
            matches!(
                event,
                CoreEvent::Connection {
                    state: ConnectionState::Connected,
                    ..
                }
            )
            .then_some(())
        })
        .await;
    }

    pub async fn wait_until_disconnected(&mut self) -> ConnectionState {
        self.wait_for("the connection to go down", |event| match event {
            CoreEvent::Connection {
                state: state @ ConnectionState::Disconnected { .. },
                ..
            } => Some(state.clone()),
            _ => None,
        })
        .await
    }

    /// Waits for the message with this text to arrive, new or as an update.
    pub async fn wait_for_message(&mut self, body: &str) -> (StoredMessage, bool, bool) {
        self.wait_for(&format!("the message \"{body}\""), |event| match event {
            CoreEvent::Message {
                message,
                updated,
                notify,
            } if message.body == body => Some(((**message).clone(), *updated, *notify)),
            _ => None,
        })
        .await
    }

    /// Waits until the marker has moved off `previous`: the engine has finished catching up.
    pub async fn wait_for_marker(&self, previous: Option<&str>) -> String {
        let waiting = async {
            loop {
                let marker = self.store.marker(self.server_id).unwrap();
                if let Some(marker) = marker.filter(|marker| Some(marker.as_str()) != previous) {
                    return marker;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        };
        tokio::time::timeout(PATIENCE, waiting)
            .await
            .expect("waited in vain for the marker to move")
    }

    /// How many times a message with this text was announced so far.
    pub fn announcements_of(&self, body: &str) -> usize {
        self.seen
            .iter()
            .filter(
                |event| matches!(event, CoreEvent::Message { message, .. } if message.body == body),
            )
            .count()
    }

    /// Takes in whatever events are waiting, without waiting for more.
    pub fn drain(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            self.seen.push(event);
        }
    }

    pub fn bodies(&self) -> Vec<String> {
        let mut bodies: Vec<String> = self
            .store
            .messages(&Default::default(), None, 1000)
            .unwrap()
            .into_iter()
            .map(|message| message.body)
            .collect();
        bodies.sort();
        bodies
    }
}

pub fn now() -> i64 {
    ntfy_shuo_core::engine::unix_now()
}
