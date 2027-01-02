//! Keeps the history up to date: one connection per server, held open for as long as the app
//! runs, reopened when it breaks, and caught up on what was published in between.
//!
//! # Catching up
//!
//! A server is asked for what came after the newest message known to have arrived: the server's
//! *marker*. The server looks that message up among everything it keeps, whatever its topic, so
//! one marker serves a connection that follows several topics. A server that no longer knows the
//! marker sends everything it keeps; what the history already holds is recognised and ignored.
//!
//! The newest message to arrive is not a safe marker, though. The server answers topic by topic,
//! so in the middle of that answer the newest message says nothing about the topics still to
//! come, and nothing marks the answer's end but the first keepalive after it. Even then, a server
//! (ntfy 2.31 and later) may hand over a second or so late, and out of order, what was published
//! around the moment the connection opened. So the marker only ever moves to a message that has
//! been here for a whole keepalive interval, with nothing older turning up after it. A connection
//! that breaks before then starts over from the old marker: it gets some messages twice, and
//! loses none.
//!
//! A topic that was just added is fetched on its own first: what the server kept from before goes
//! into the history as read and raises no notification.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tokio::runtime::Handle;
use tokio::sync::{broadcast, mpsc};
use tokio::task::JoinHandle;

use crate::client::{is_message_id, Client, ClientError, Credentials, Since, DEFAULT_IDLE_TIMEOUT};
use crate::message::ServerEvent;
use crate::store::{
    Applied, AuthKind, Gap, Origin, Server, Store, StoreError, StoredMessage, Subscription,
    SubscriptionProblem,
};

/// How long a server keeps messages unless it says otherwise, in seconds.
const DEFAULT_SERVER_RETENTION: i64 = 12 * 60 * 60;

/// How often the clock is looked at to notice that the computer has slept.
const CLOCK_CHECK: Duration = Duration::from_secs(5);
/// How far the clock may run ahead of a timer before that counts as having slept.
const CLOCK_JUMP: Duration = Duration::from_secs(30);

/// How long to leave a failed attempt to renew a token alone.
const TOKEN_RETRY: Duration = Duration::from_secs(60 * 60);

/// The current time in Unix seconds.
pub fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}

/// Where the engine gets the secret to sign in to a server with. Secrets are not in the store.
pub trait CredentialSource: Send + Sync + 'static {
    /// `None` when the server is to be signed in to and the secret for that is gone: the
    /// connection then counts as refused until the user signs in again.
    fn credentials(&self, server_id: i64) -> Option<Credentials>;
}

impl<F> CredentialSource for F
where
    F: Fn(i64) -> Credentials + Send + Sync + 'static,
{
    fn credentials(&self, server_id: i64) -> Option<Credentials> {
        Some(self(server_id))
    }
}

#[derive(Debug, Clone)]
pub struct EngineOptions {
    /// How long a connection may stay silent before it counts as dead.
    pub idle_timeout: Duration,
    /// The wait before the first new attempt after a failure. It doubles with every further one.
    pub retry_min: Duration,
    /// The longest wait between attempts.
    pub retry_max: Duration,
    /// The wait before a new attempt after the server refused the sign-in details: only the user
    /// can change those.
    pub sign_in_retry: Duration,
    /// How far ahead a token's last day is moved when it is renewed.
    pub token_lifetime: Duration,
    /// How often a token is renewed while the app runs.
    pub token_renewal: Duration,
}

impl Default for EngineOptions {
    fn default() -> Self {
        Self {
            idle_timeout: DEFAULT_IDLE_TIMEOUT,
            retry_min: Duration::from_secs(1),
            retry_max: Duration::from_secs(60),
            sign_in_retry: Duration::from_secs(5 * 60),
            token_lifetime: Duration::from_secs(90 * 24 * 60 * 60),
            token_renewal: Duration::from_secs(24 * 60 * 60),
        }
    }
}

/// What keeps a server's connection down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ConnectionProblem {
    /// No connection, or one that broke.
    Unreachable,
    /// The server's certificate is not trusted.
    Certificate,
    /// The server refuses the sign-in details.
    Unauthorized,
    /// The server refuses the topics.
    Forbidden,
    RateLimited,
    /// The server answers, with an error.
    ServerError,
    /// Whatever answers at the address is not a ntfy server.
    NotNtfy,
    /// The history could not be written.
    Storage,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum ConnectionState {
    /// The server has no topics to follow.
    Idle,
    /// It has topics, and refuses to let the account read any of them.
    TopicsRefused,
    /// The first attempt is under way.
    Connecting,
    Connected,
    /// Down, with new attempts being made.
    #[serde(rename_all = "camelCase")]
    Disconnected {
        /// Since when, in Unix seconds.
        since: i64,
        problem: ConnectionProblem,
        /// The failure in words, for the curious.
        detail: String,
    },
}

/// What the engine tells whoever listens: the window, the notifications, the tray icon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum CoreEvent {
    #[serde(rename_all = "camelCase")]
    Connection {
        server_id: i64,
        #[serde(flatten)]
        state: ConnectionState,
    },
    /// A message arrived, or a new version of one.
    #[serde(rename_all = "camelCase")]
    Message {
        message: Box<StoredMessage>,
        /// Whether it replaces a version that arrived before.
        updated: bool,
        /// Whether it is news to tell the user about, as opposed to history filled in.
        notify: bool,
    },
    /// The publisher marked a message as read.
    #[serde(rename_all = "camelCase")]
    MessageCleared { message: Box<StoredMessage> },
    /// The publisher removed a message.
    #[serde(rename_all = "camelCase")]
    MessageDeleted {
        message_id: i64,
        subscription_id: i64,
    },
    /// Something about a server's subscriptions changed: one was fetched, or found to be refused.
    #[serde(rename_all = "camelCase")]
    SubscriptionsChanged { server_id: i64 },
    /// The app was away from a server for longer than the server keeps messages: some may have
    /// been missed for good.
    #[serde(rename_all = "camelCase")]
    MessagesMissed { gap: Gap },
}

enum Control {
    /// The server's topics or credentials changed.
    Refresh,
    /// The connection may be dead without knowing it.
    Reconnect,
}

struct Connection {
    control: mpsc::UnboundedSender<Control>,
    state: Arc<Mutex<ConnectionState>>,
    task: JoinHandle<()>,
}

struct Shared {
    store: Store,
    http: reqwest::Client,
    credentials: Arc<dyn CredentialSource>,
    options: EngineOptions,
    events: broadcast::Sender<CoreEvent>,
    connections: Mutex<HashMap<i64, Connection>>,
}

/// The connections to all servers. Dropping it closes them.
pub struct Engine {
    shared: Arc<Shared>,
    runtime: Handle,
    clock: JoinHandle<()>,
}

impl Engine {
    /// Sets the engine up without connecting to anything yet: [`Engine::sync`] does that.
    pub fn new(
        runtime: Handle,
        store: Store,
        http: reqwest::Client,
        credentials: impl CredentialSource,
        options: EngineOptions,
    ) -> Self {
        let (events, _) = broadcast::channel(1024);
        let shared = Arc::new(Shared {
            store,
            http,
            credentials: Arc::new(credentials),
            options,
            events,
            connections: Mutex::new(HashMap::new()),
        });
        let clock = runtime.spawn(watch_clock(Arc::downgrade(&shared)));
        Self {
            shared,
            runtime,
            clock,
        }
    }

    /// The engine's events from now on. A listener that falls too far behind is told how many it
    /// missed and should then read the store afresh.
    pub fn events(&self) -> broadcast::Receiver<CoreEvent> {
        self.shared.events.subscribe()
    }

    /// Brings the connections in line with the store: one for every server, none for a server
    /// that is gone, and a fresh look at the topics and credentials of each. Call it at startup
    /// and after every change to servers, subscriptions or credentials.
    pub fn sync(&self) -> Result<(), StoreError> {
        let servers = self.shared.store.servers()?;
        let mut connections = self.shared.connections();
        connections.retain(|id, connection| {
            let stays = servers.iter().any(|server| server.id == *id);
            if !stays {
                connection.task.abort();
            }
            stays
        });
        for server in servers {
            match connections.get(&server.id) {
                Some(connection) => {
                    let _ = connection.control.send(Control::Refresh);
                }
                None => {
                    let (control, receiver) = mpsc::unbounded_channel();
                    let state = Arc::new(Mutex::new(ConnectionState::Connecting));
                    let link = Link {
                        shared: Arc::clone(&self.shared),
                        server_id: server.id,
                        state: Arc::clone(&state),
                        retry: Retry::new(&self.shared.options),
                        down_since: None,
                    };
                    let task = self.runtime.spawn(link.run(receiver));
                    connections.insert(
                        server.id,
                        Connection {
                            control,
                            state,
                            task,
                        },
                    );
                }
            }
        }
        Ok(())
    }

    /// Reopens every connection now, without waiting for it to notice that it is dead. For when
    /// the computer wakes up or the network changes.
    pub fn reconnect(&self) {
        self.shared.reconnect();
    }

    /// How each server's connection is doing.
    pub fn states(&self) -> Vec<(i64, ConnectionState)> {
        let mut states: Vec<_> = self
            .shared
            .connections()
            .iter()
            .map(|(id, connection)| (*id, lock(&connection.state).clone()))
            .collect();
        states.sort_by_key(|(id, _)| *id);
        states
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.clock.abort();
        for (_, connection) in self.shared.connections().drain() {
            connection.task.abort();
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    fn connections(&self) -> MutexGuard<'_, HashMap<i64, Connection>> {
        lock(&self.connections)
    }

    fn reconnect(&self) {
        for connection in self.connections().values() {
            let _ = connection.control.send(Control::Reconnect);
        }
    }

    fn emit(&self, event: CoreEvent) {
        // Nobody listening is fine.
        let _ = self.events.send(event);
    }

    /// Puts an event into the history and tells the listeners what it changed.
    fn take_in(
        &self,
        server_id: i64,
        event: &ServerEvent,
        origin: Origin,
    ) -> Result<(), StoreError> {
        let notify = origin == Origin::Live;
        match self.store.apply(server_id, event, origin, unix_now())? {
            Applied::Ignored => {}
            Applied::Inserted(message) => self.emit(CoreEvent::Message {
                message: Box::new(message),
                updated: false,
                notify,
            }),
            Applied::Updated(message) => self.emit(CoreEvent::Message {
                message: Box::new(message),
                updated: true,
                notify,
            }),
            Applied::Cleared(message) => self.emit(CoreEvent::MessageCleared {
                message: Box::new(message),
            }),
            Applied::Deleted {
                message_id,
                subscription_id,
            } => self.emit(CoreEvent::MessageDeleted {
                message_id,
                subscription_id,
            }),
        }
        Ok(())
    }
}

/// Reopens the connections when the clock shows that the computer has slept: a sleeping computer
/// does not notice its connections dying, and a timer may not count the time asleep.
async fn watch_clock(shared: std::sync::Weak<Shared>) {
    loop {
        let before = SystemTime::now();
        tokio::time::sleep(CLOCK_CHECK).await;
        let Some(shared) = shared.upgrade() else {
            return;
        };
        let passed = SystemTime::now()
            .duration_since(before)
            .unwrap_or(Duration::ZERO);
        if passed > CLOCK_CHECK + CLOCK_JUMP {
            log::info!("the clock jumped by {passed:?}: reopening the connections");
            shared.reconnect();
        }
    }
}

/// The waits between attempts to connect: each twice the one before, up to a limit, and none
/// exactly like another server's.
struct Retry {
    min: Duration,
    max: Duration,
    next: Duration,
}

impl Retry {
    fn new(options: &EngineOptions) -> Self {
        Self {
            min: options.retry_min,
            max: options.retry_max.max(options.retry_min),
            next: options.retry_min,
        }
    }

    fn reset(&mut self) {
        self.next = self.min;
    }

    fn wait(&mut self) -> Duration {
        let wait = self.next.mul_f64(0.8 + 0.4 * fastrand::f64());
        self.next = (self.next * 2).min(self.max);
        wait
    }
}

/// How an attempt to stay connected ended. It always ends: a connection that works is one that
/// has not failed yet.
enum Ended {
    /// The server is no longer in the store.
    Gone,
    /// The server has no topics that can be followed: none at all, or none it lets be read.
    NoTopics {
        refused: bool,
    },
    /// Topics the server refuses were set aside; the rest can be tried at once.
    TopicsRefused,
    Failed(ClientError),
    Storage(StoreError),
}

impl From<StoreError> for Ended {
    fn from(error: StoreError) -> Self {
        Self::Storage(error)
    }
}

impl From<ClientError> for Ended {
    fn from(error: ClientError) -> Self {
        Self::Failed(error)
    }
}

impl ConnectionProblem {
    /// The kind of trouble a failed request stands for.
    pub fn of(error: &ClientError) -> Self {
        problem_of(error)
    }

    /// What the problem is called outside the core: to the pages, and where its text is filed.
    pub fn name(self) -> &'static str {
        match self {
            Self::Unreachable => "unreachable",
            Self::Certificate => "certificate",
            Self::Unauthorized => "unauthorized",
            Self::Forbidden => "forbidden",
            Self::RateLimited => "rateLimited",
            Self::ServerError => "serverError",
            Self::NotNtfy => "notNtfy",
            Self::Storage => "storage",
        }
    }
}

fn problem_of(error: &ClientError) -> ConnectionProblem {
    match error {
        ClientError::Unreachable(_) | ClientError::Timeout | ClientError::Closed => {
            ConnectionProblem::Unreachable
        }
        ClientError::Certificate(_) => ConnectionProblem::Certificate,
        ClientError::Unauthorized => ConnectionProblem::Unauthorized,
        ClientError::Forbidden => ConnectionProblem::Forbidden,
        ClientError::RateLimited { .. } => ConnectionProblem::RateLimited,
        ClientError::Server { .. } => ConnectionProblem::ServerError,
        ClientError::NotFound | ClientError::Invalid(_) => ConnectionProblem::NotNtfy,
    }
}

/// One server's connection, over its whole life.
struct Link {
    shared: Arc<Shared>,
    server_id: i64,
    state: Arc<Mutex<ConnectionState>>,
    retry: Retry,
    /// Since when the connection has been down, in Unix seconds.
    down_since: Option<i64>,
}

impl Link {
    fn set_state(&self, state: ConnectionState) {
        {
            let mut current = lock(&self.state);
            if *current == state {
                return;
            }
            *current = state.clone();
        }
        self.shared.emit(CoreEvent::Connection {
            server_id: self.server_id,
            state,
        });
    }

    fn set_down(&mut self, problem: ConnectionProblem, detail: String) {
        let since = *self.down_since.get_or_insert_with(unix_now);
        self.set_state(ConnectionState::Disconnected {
            since,
            problem,
            detail,
        });
    }

    async fn run(mut self, mut control: mpsc::UnboundedReceiver<Control>) {
        loop {
            let ended = tokio::select! {
                ended = self.connect() => ended,
                message = control.recv() => match message {
                    Some(message) => {
                        self.heed(message);
                        continue;
                    }
                    None => return,
                },
            };
            let wait = match ended {
                Ended::Gone => return,
                Ended::TopicsRefused => continue,
                Ended::NoTopics { refused } => {
                    self.down_since = None;
                    self.set_state(if refused {
                        ConnectionState::TopicsRefused
                    } else {
                        ConnectionState::Idle
                    });
                    None
                }
                Ended::Failed(error) => {
                    log::warn!("connection to server {} failed: {error}", self.server_id);
                    self.set_down(problem_of(&error), error.to_string());
                    let wait = self.retry.wait();
                    Some(match error {
                        ClientError::Unauthorized => self.shared.options.sign_in_retry,
                        ClientError::RateLimited {
                            retry_after: Some(seconds),
                        } => wait.max(Duration::from_secs(seconds.min(60 * 60))),
                        _ => wait,
                    })
                }
                Ended::Storage(error) => {
                    log::error!("the history could not be written: {error}");
                    self.set_down(ConnectionProblem::Storage, error.to_string());
                    Some(self.retry.wait())
                }
            };
            let message = match wait {
                Some(wait) => tokio::select! {
                    () = tokio::time::sleep(wait) => continue,
                    message = control.recv() => message,
                },
                None => control.recv().await,
            };
            match message {
                Some(message) => self.heed(message),
                None => return,
            }
        }
    }

    /// Acts on a request to start over.
    fn heed(&mut self, message: Control) {
        self.retry.reset();
        if matches!(message, Control::Refresh) {
            // New topics or new credentials: what was refused may be allowed now.
            if let Err(error) = self
                .shared
                .store
                .clear_subscription_problems(self.server_id)
            {
                log::error!("the history could not be written: {error}");
            }
        }
    }

    /// Connects and stays connected until something ends it.
    async fn connect(&mut self) -> Ended {
        let shared = Arc::clone(&self.shared);
        let store = &shared.store;
        let server = match store.server(self.server_id) {
            Ok(Some(server)) => server,
            Ok(None) => return Ended::Gone,
            Err(error) => return error.into(),
        };
        let (subscriptions, refused): (Vec<Subscription>, Vec<Subscription>) =
            match store.subscriptions_of(self.server_id) {
                Ok(subscriptions) => subscriptions
                    .into_iter()
                    .partition(|subscription| subscription.problem.is_none()),
                Err(error) => return error.into(),
            };
        if subscriptions.is_empty() {
            return Ended::NoTopics {
                refused: !refused.is_empty(),
            };
        }
        let Some(credentials) = shared.credentials.credentials(self.server_id) else {
            return ClientError::Unauthorized.into();
        };
        let client = Client::new(shared.http.clone(), server.url.clone(), credentials.clone());

        // What the server kept for topics that were just added goes in quietly, before the
        // connection could deliver it as news.
        let added: Vec<&Subscription> = subscriptions
            .iter()
            .filter(|subscription| !subscription.backfilled)
            .collect();
        if !added.is_empty() {
            let topics: Vec<String> = added.iter().map(|added| added.topic.clone()).collect();
            let events = match client.poll(&topics, &Since::All).await {
                Ok(events) => events,
                Err(error) => return self.refused(&client, &subscriptions, error).await,
            };
            for event in &events {
                if let Err(error) = shared.take_in(self.server_id, event, Origin::Backfill) {
                    return error.into();
                }
            }
            let ids: Vec<i64> = added.iter().map(|added| added.id).collect();
            if let Err(error) = store.mark_backfilled(&ids) {
                return error.into();
            }
            shared.emit(CoreEvent::SubscriptionsChanged {
                server_id: self.server_id,
            });
        }

        let since = match store.marker(self.server_id) {
            Ok(Some(marker)) if is_message_id(&marker) => Since::Id(marker),
            Ok(_) => Since::All,
            Err(error) => return error.into(),
        };
        let topics: Vec<String> = subscriptions
            .iter()
            .map(|subscription| subscription.topic.clone())
            .collect();
        let mut stream = match client.subscribe(&topics, &since).await {
            Ok(stream) => stream.with_idle_timeout(shared.options.idle_timeout),
            Err(error) => return self.refused(&client, &subscriptions, error).await,
        };

        let mut marker = MarkerTracker::default();
        // Whether a keepalive has arrived: the server has sent what was missed.
        let mut caught_up = false;
        let mut token = TokenRenewal::new(&shared.options, &server, &credentials);
        loop {
            let event = match stream.next().await {
                Ok(Some(event)) => event,
                Ok(None) => return ClientError::Closed.into(),
                Err(error) => return error.into(),
            };
            let now = unix_now();
            let result = match &event {
                ServerEvent::Open => {
                    self.down_since = None;
                    self.set_state(ConnectionState::Connected);
                    self.note_gap(server.last_seen_at, server.retention, now)
                        .and_then(|()| store.touch_server(self.server_id, now))
                }
                ServerEvent::Keepalive => {
                    let mut result = store.touch_server(self.server_id, now);
                    if let Some(id) = marker.keepalive() {
                        result = result.and_then(|()| store.set_marker(self.server_id, &id));
                    }
                    if !caught_up {
                        caught_up = true;
                        // A connection that lives this long is worth retrying quickly.
                        self.retry.reset();
                        self.learn_retention(&client).await;
                    }
                    token
                        .renew_if_due(&client, store, self.server_id, now)
                        .await;
                    result
                }
                ServerEvent::Message(_) | ServerEvent::Clear(_) | ServerEvent::Delete(_) => {
                    let (id, time) = match &event {
                        ServerEvent::Message(message) => (&message.id, message.time),
                        ServerEvent::Clear(about) | ServerEvent::Delete(about) => {
                            (&about.id, about.time)
                        }
                        _ => unreachable!(),
                    };
                    marker.arrived(time, id);
                    shared.take_in(self.server_id, &event, Origin::Live)
                }
                ServerEvent::Other => Ok(()),
            };
            if let Err(error) = result {
                return error.into();
            }
        }
    }

    /// Finds out which topics a server refuses, sets them aside, and says whether the rest is
    /// worth another try at once.
    async fn refused(
        &self,
        client: &Client,
        subscriptions: &[Subscription],
        error: ClientError,
    ) -> Ended {
        if error != ClientError::Forbidden {
            return error.into();
        }
        let mut set_aside = false;
        for subscription in subscriptions {
            match client.can_read(&subscription.topic).await {
                Ok(true) => {}
                Ok(false) => {
                    if let Err(error) = self.shared.store.set_subscription_problem(
                        subscription.id,
                        Some(SubscriptionProblem::Forbidden),
                    ) {
                        return error.into();
                    }
                    set_aside = true;
                }
                Err(error) => return error.into(),
            }
        }
        if !set_aside {
            return error.into();
        }
        self.shared.emit(CoreEvent::SubscriptionsChanged {
            server_id: self.server_id,
        });
        Ended::TopicsRefused
    }

    /// Records that messages may have been missed, if the server was last heard from longer ago
    /// than it keeps them.
    fn note_gap(
        &self,
        last_seen_at: Option<i64>,
        retention: Option<i64>,
        now: i64,
    ) -> Result<(), StoreError> {
        let Some(last_seen_at) = last_seen_at else {
            return Ok(());
        };
        let retention = retention
            .filter(|seconds| *seconds > 0)
            .unwrap_or(DEFAULT_SERVER_RETENTION);
        if now - last_seen_at > retention {
            let gap = self
                .shared
                .store
                .add_gap(self.server_id, last_seen_at, now)?;
            self.shared.emit(CoreEvent::MessagesMissed { gap });
        }
        Ok(())
    }

    /// Asks the server how long it keeps messages, to know later whether any were missed.
    async fn learn_retention(&self, client: &Client) {
        match client.account().await {
            Ok(account) => {
                if let Some(seconds) = account.message_retention() {
                    if let Err(error) = self
                        .shared
                        .store
                        .set_server_retention(self.server_id, seconds)
                    {
                        log::error!("the history could not be written: {error}");
                    }
                }
            }
            // An old server, or one that keeps its accounts closed: the default will do.
            Err(error) => log::debug!("server {} did not tell its limits: {error}", self.server_id),
        }
    }
}

/// Picks the message to resume after: the newest one that has been here for a whole keepalive
/// interval (see the module's notes on catching up).
#[derive(Debug, Default)]
struct MarkerTracker {
    /// When the marker's message was published, once this connection has moved the marker.
    marker_time: Option<i64>,
    /// The newest message that arrived between the last two keepalives.
    waiting: Option<(i64, String)>,
    /// The newest message that arrived since the last keepalive.
    recent: Option<(i64, String)>,
}

impl MarkerTracker {
    fn arrived(&mut self, time: i64, id: &str) {
        if self
            .recent
            .as_ref()
            .is_none_or(|(newest, _)| time >= *newest)
        {
            self.recent = Some((time, id.to_owned()));
        }
    }

    /// Notes a keepalive and returns the id the marker moves to, if it moves.
    fn keepalive(&mut self) -> Option<String> {
        let (time, id) = std::mem::replace(&mut self.waiting, self.recent.take())?;
        // Something older that arrived late does not pull the marker back.
        if self
            .marker_time
            .is_some_and(|marker_time| time < marker_time)
        {
            return None;
        }
        self.marker_time = Some(time);
        Some(id)
    }
}

/// Keeps an access token from running out while the app runs.
struct TokenRenewal {
    token: Option<String>,
    lifetime: i64,
    /// The token is renewed once it has less than this left, in seconds.
    renew_below: i64,
    expires_at: Option<i64>,
    /// When to try next after a failure, in Unix seconds.
    not_before: i64,
}

impl TokenRenewal {
    fn new(options: &EngineOptions, server: &Server, credentials: &Credentials) -> Self {
        let lifetime = options.token_lifetime.as_secs() as i64;
        Self {
            // Only a token the app had issued is the app's to extend. One the user supplied may
            // be meant to last for ever, and "90 days from now" would cut that short.
            token: match credentials {
                Credentials::Token(token) if server.auth == AuthKind::Issued => Some(token.clone()),
                _ => None,
            },
            lifetime,
            renew_below: lifetime - options.token_renewal.as_secs() as i64,
            expires_at: server.token_expires_at,
            not_before: 0,
        }
    }

    async fn renew_if_due(&mut self, client: &Client, store: &Store, server_id: i64, now: i64) {
        let Some(token) = &self.token else {
            return;
        };
        let due = self
            .expires_at
            .is_none_or(|expires_at| expires_at - now < self.renew_below);
        if !due || now < self.not_before {
            return;
        }
        match client.extend_token(token, now + self.lifetime).await {
            Ok(issued) => {
                self.expires_at = issued.expires.or(Some(now + self.lifetime));
                if let Err(error) = store.set_token_expiry(server_id, self.expires_at) {
                    log::error!("the history could not be written: {error}");
                }
            }
            Err(error) => {
                log::warn!("the token for server {server_id} could not be renewed: {error}");
                self.not_before = now + TOKEN_RETRY.as_secs() as i64;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_problem_has_one_name_everywhere() {
        for problem in [
            ConnectionProblem::Unreachable,
            ConnectionProblem::Certificate,
            ConnectionProblem::Unauthorized,
            ConnectionProblem::Forbidden,
            ConnectionProblem::RateLimited,
            ConnectionProblem::ServerError,
            ConnectionProblem::NotNtfy,
            ConnectionProblem::Storage,
        ] {
            assert_eq!(serde_json::json!(problem), problem.name());
        }
    }

    #[test]
    fn waits_grow_to_a_limit_and_start_over() {
        let options = EngineOptions {
            retry_min: Duration::from_secs(1),
            retry_max: Duration::from_secs(10),
            ..Default::default()
        };
        let mut retry = Retry::new(&options);
        let waits: Vec<Duration> = (0..6).map(|_| retry.wait()).collect();
        for (wait, base) in waits.iter().zip([1.0, 2.0, 4.0, 8.0, 10.0, 10.0]) {
            let seconds = wait.as_secs_f64();
            assert!(
                (base * 0.8..=base * 1.2).contains(&seconds),
                "{seconds} is not around {base}"
            );
        }
        retry.reset();
        assert!(retry.wait() <= Duration::from_millis(1200));
    }

    #[test]
    fn the_marker_moves_a_keepalive_interval_behind() {
        let mut marker = MarkerTracker::default();
        assert_eq!(marker.keepalive(), None);

        // The server's answer, topic by topic: the newest message is not the last to arrive.
        marker.arrived(100, "a1");
        marker.arrived(300, "a2");
        marker.arrived(200, "b1");
        assert_eq!(marker.keepalive(), None, "it may not be all yet");
        marker.arrived(400, "c1");
        assert_eq!(marker.keepalive().as_deref(), Some("a2"));
        assert_eq!(marker.keepalive().as_deref(), Some("c1"));
        assert_eq!(marker.keepalive(), None, "nothing new");

        // Of two messages published in the same second, the later to arrive counts.
        marker.arrived(500, "d1");
        marker.arrived(500, "d2");
        marker.keepalive();
        assert_eq!(marker.keepalive().as_deref(), Some("d2"));

        // A message that turns up late does not pull the marker back.
        marker.arrived(450, "late");
        marker.keepalive();
        assert_eq!(marker.keepalive(), None);
    }

    #[test]
    fn events_as_the_window_gets_them() {
        let event = CoreEvent::Connection {
            server_id: 7,
            state: ConnectionState::Disconnected {
                since: 1_800_000_000,
                problem: ConnectionProblem::Unreachable,
                detail: "connection refused".into(),
            },
        };
        assert_eq!(
            serde_json::to_value(&event).unwrap(),
            serde_json::json!({
                "type": "connection",
                "serverId": 7,
                "state": "disconnected",
                "since": 1_800_000_000,
                "problem": "unreachable",
                "detail": "connection refused"
            })
        );
        let event = CoreEvent::MessageDeleted {
            message_id: 3,
            subscription_id: 2,
        };
        assert_eq!(
            serde_json::to_value(&event).unwrap(),
            serde_json::json!({ "type": "messageDeleted", "messageId": 3, "subscriptionId": 2 })
        );
    }

    #[test]
    fn a_token_is_renewed_once_a_day() {
        let options = EngineOptions::default();
        let server = |auth, token_expires_at| Server {
            id: 1,
            url: crate::server::ServerUrl::parse("https://ntfy.example.com").unwrap(),
            auth,
            username: Some("phil".into()),
            token_expires_at,
            last_seen_at: None,
            retention: None,
            created_at: 0,
        };
        let token = Credentials::Token("tk_test".into());
        let renewal =
            |expires_at| TokenRenewal::new(&options, &server(AuthKind::Issued, expires_at), &token);
        let now = 1_800_000_000;
        let day = 24 * 60 * 60;
        let due = |renewal: &TokenRenewal| {
            renewal
                .expires_at
                .is_none_or(|expires_at| expires_at - now < renewal.renew_below)
        };
        assert!(due(&renewal(None)));
        assert!(due(&renewal(Some(now + 88 * day))));
        assert!(!due(&renewal(Some(now + 90 * day))));
        // A token the user supplied is theirs to look after, and nothing else has one.
        for (auth, credentials) in [
            (AuthKind::Token, token.clone()),
            (AuthKind::None, Credentials::Anonymous),
            (
                AuthKind::Basic,
                Credentials::Basic {
                    username: "phil".into(),
                    password: "secret".into(),
                },
            ),
        ] {
            let renewal = TokenRenewal::new(&options, &server(auth, None), &credentials);
            assert!(renewal.token.is_none(), "{auth:?}");
        }
    }
}
