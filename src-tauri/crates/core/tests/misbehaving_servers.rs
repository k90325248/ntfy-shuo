//! How the client and the engine take servers that do not behave: silent ones, ones that hang up,
//! ones that are something else entirely. These need no ntfy server.

mod support;

use std::time::Duration;

use ntfy_shuo_core::client::{ClientError, Credentials, Since};
use ntfy_shuo_core::engine::{ConnectionProblem, ConnectionState};
use ntfy_shuo_core::message::ServerEvent;
use support::{client, dead_url, quick_options, Harness, StandIn, Step};

const STREAM_HEAD: &str =
    "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson; charset=utf-8\r\nConnection: close\r\n\r\n";
const OPEN: &str = "{\"id\":\"o1\",\"time\":1,\"event\":\"open\",\"topic\":\"alerts\"}\n";

fn topics() -> Vec<String> {
    vec!["alerts".to_owned()]
}

#[tokio::test]
async fn nothing_listens() {
    let client = client(&dead_url().await, Credentials::Anonymous);
    let error = client.subscribe(&topics(), &Since::All).await.unwrap_err();
    assert!(matches!(error, ClientError::Unreachable(_)), "{error:?}");
    assert!(matches!(
        client.health().await,
        Err(ClientError::Unreachable(_))
    ));
}

/// A server whose certificate is signed by nobody the system knows, as a self-hosted server's
/// often is. It must be refused, and told apart from a server that is down.
#[tokio::test(flavor = "multi_thread")]
async fn a_certificate_nobody_vouches_for() {
    use tokio_rustls::rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
    use tokio_rustls::rustls::ServerConfig;

    let certified = rcgen::generate_simple_self_signed(vec!["127.0.0.1".to_owned()]).unwrap();
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
        certified.signing_key.serialize_der(),
    ));
    #[allow(deprecated)]
    let provider = tokio_rustls::rustls::crypto::ring::default_provider();
    let config = ServerConfig::builder_with_provider(std::sync::Arc::new(provider))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![certified.cert.der().clone()], key)
        .unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(std::sync::Arc::new(config));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let serving = tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                return;
            };
            // The handshake fails on the client's side; there is nothing to serve.
            let _ = acceptor.accept(stream).await;
        }
    });

    let url = format!("https://{address}");
    let client = client(&url, Credentials::Anonymous);
    let error = client.health().await.unwrap_err();
    assert!(matches!(error, ClientError::Certificate(_)), "{error:?}");
    let error = client.subscribe(&topics(), &Since::All).await.unwrap_err();
    assert!(matches!(error, ClientError::Certificate(_)), "{error:?}");

    let mut harness = Harness::new(&url, Credentials::Anonymous, &["alerts"], quick_options());
    harness.engine.sync().unwrap();
    let ConnectionState::Disconnected { problem, .. } = harness.wait_until_disconnected().await
    else {
        unreachable!()
    };
    assert_eq!(problem, ConnectionProblem::Certificate);
    serving.abort();
}

#[tokio::test]
async fn a_web_server_that_is_not_ntfy() {
    let server = StandIn::answering(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 13\r\nConnection: close\r\n\r\n<html></html>",
    )
    .await;
    let client = client(&server.url(), Credentials::Anonymous);
    let error = client.subscribe(&topics(), &Since::All).await.unwrap_err();
    assert!(matches!(error, ClientError::Invalid(_)), "{error:?}");
    assert!(matches!(
        client.poll(&topics(), &Since::All).await,
        Err(ClientError::Invalid(_))
    ));
    assert!(matches!(
        client.health().await,
        Err(ClientError::Invalid(_))
    ));
    assert!(matches!(
        client.account().await,
        Err(ClientError::Invalid(_))
    ));
}

#[tokio::test]
async fn refusals() {
    async fn refusal(response: &'static str) -> ClientError {
        let server = StandIn::answering(response).await;
        client(&server.url(), Credentials::Anonymous)
            .subscribe(&topics(), &Since::All)
            .await
            .unwrap_err()
    }
    assert_eq!(
        refusal("HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await,
        ClientError::Unauthorized
    );
    assert_eq!(
        refusal("HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await,
        ClientError::Forbidden
    );
    assert_eq!(
        refusal("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await,
        ClientError::NotFound
    );
    assert_eq!(
        refusal("HTTP/1.1 429 Too Many Requests\r\nRetry-After: 17\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await,
        ClientError::RateLimited {
            retry_after: Some(17)
        }
    );
    assert_eq!(
        refusal("HTTP/1.1 500 Internal Server Error\r\nContent-Type: application/json\r\nContent-Length: 57\r\nConnection: close\r\n\r\n{\"code\":50001,\"http\":500,\"error\":\"internal server error\"}").await,
        ClientError::Server {
            status: 500,
            code: Some(50001),
            message: "internal server error".into()
        }
    );
    assert_eq!(
        refusal("HTTP/1.1 502 Bad Gateway\r\nContent-Type: text/html\r\nContent-Length: 4\r\nConnection: close\r\n\r\noops").await,
        ClientError::Server {
            status: 502,
            code: None,
            message: "Bad Gateway".into()
        }
    );
}

#[tokio::test]
async fn lines_arrive_in_pieces_and_bad_ones_are_skipped() {
    let server = StandIn::start(vec![
        Step::Write(STREAM_HEAD),
        Step::Write("{\"id\":\"o1\",\"time\":1,\"eve"),
        Step::Pause(Duration::from_millis(50)),
        Step::Write("nt\":\"open\",\"topic\":\"alerts\"}\n\nthis is not JSON\n{\"id\":\"m1\",\"time\":2,"),
        Step::Pause(Duration::from_millis(50)),
        Step::Write("\"event\":\"message\",\"topic\":\"alerts\",\"message\":\"one\"}\n{\"id\":\"k1\",\"time\":3,\"event\":\"keepalive\",\"topic\":\"alerts\"}"),
    ])
    .await;
    let mut stream = client(&server.url(), Credentials::Anonymous)
        .subscribe(&topics(), &Since::All)
        .await
        .unwrap();
    assert_eq!(stream.next().await, Ok(Some(ServerEvent::Open)));
    match stream.next().await {
        Ok(Some(ServerEvent::Message(message))) => assert_eq!(message.body, "one"),
        other => panic!("not the message: {other:?}"),
    }
    // The last line has no line break; the server closing the connection ends it.
    assert_eq!(stream.next().await, Ok(Some(ServerEvent::Keepalive)));
    assert_eq!(stream.next().await, Ok(None));
    assert_eq!(stream.next().await, Ok(None));
}

#[tokio::test]
async fn a_subscription_that_goes_silent_is_given_up() {
    let server = StandIn::start(vec![
        Step::Write(STREAM_HEAD),
        Step::Write(OPEN),
        Step::Hang,
    ])
    .await;
    let mut stream = client(&server.url(), Credentials::Anonymous)
        .subscribe(&topics(), &Since::All)
        .await
        .unwrap()
        .with_idle_timeout(Duration::from_millis(300));
    assert_eq!(stream.next().await, Ok(Some(ServerEvent::Open)));
    assert_eq!(stream.next().await, Err(ClientError::Timeout));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_engine_keeps_trying_a_server_that_hangs_up() {
    let server = StandIn::start(vec![Step::Write(STREAM_HEAD), Step::Write(OPEN)]).await;
    let mut harness = Harness::new(
        &server.url(),
        Credentials::Anonymous,
        &["alerts"],
        quick_options(),
    );
    // Nothing to fetch for the topic: this is about the connection.
    let subscription = harness.store.subscriptions().unwrap()[0].id;
    harness.store.mark_backfilled(&[subscription]).unwrap();
    harness.engine.sync().unwrap();

    harness.wait_until_connected().await;
    let ConnectionState::Disconnected { since, problem, .. } =
        harness.wait_until_disconnected().await
    else {
        unreachable!()
    };
    assert_eq!(problem, ConnectionProblem::Unreachable);
    assert!(since > 0);
    // And again: it connects, is hung up on, and says so.
    harness.wait_until_connected().await;
    harness.wait_until_disconnected().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_engine_tells_what_keeps_a_server_down() {
    let not_ntfy = StandIn::answering(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 13\r\nConnection: close\r\n\r\n<html></html>",
    )
    .await;
    let unauthorized = StandIn::answering(
        "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
    )
    .await;
    let cases = [
        (dead_url().await, ConnectionProblem::Unreachable),
        (not_ntfy.url(), ConnectionProblem::NotNtfy),
        (unauthorized.url(), ConnectionProblem::Unauthorized),
    ];
    for (url, expected) in cases {
        let mut harness = Harness::new(&url, Credentials::Anonymous, &["alerts"], quick_options());
        assert_eq!(
            harness.engine.states(),
            [],
            "nothing is connected before the first sync"
        );
        harness.engine.sync().unwrap();
        let ConnectionState::Disconnected { problem, .. } = harness.wait_until_disconnected().await
        else {
            unreachable!()
        };
        assert_eq!(problem, expected);
        assert!(matches!(
            harness.engine.states().as_slice(),
            [(_, ConnectionState::Disconnected { .. })]
        ));
    }
}

/// The server can be reached, so it is not down; but it has topics, so it is not without any.
#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_refuses_every_topic_says_so() {
    let server = StandIn::answering(
        "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
    )
    .await;
    let mut harness = Harness::new(
        &server.url(),
        Credentials::Anonymous,
        &["alerts", "backups"],
        quick_options(),
    );
    harness.engine.sync().unwrap();
    let state = harness
        .wait_for("the refusal", |event| match event {
            ntfy_shuo_core::engine::CoreEvent::Connection { state, .. }
                if *state != ConnectionState::Connecting =>
            {
                Some(state.clone())
            }
            _ => None,
        })
        .await;
    assert_eq!(state, ConnectionState::TopicsRefused);
    assert!(harness
        .store
        .subscriptions()
        .unwrap()
        .iter()
        .all(|subscription| subscription.problem.is_some()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_without_topics_is_left_alone() {
    let mut harness = Harness::new(
        &dead_url().await,
        Credentials::Anonymous,
        &[],
        quick_options(),
    );
    harness.engine.sync().unwrap();
    harness
        .wait_for("the idle state", |event| {
            matches!(
                event,
                ntfy_shuo_core::engine::CoreEvent::Connection {
                    state: ConnectionState::Idle,
                    ..
                }
            )
            .then_some(())
        })
        .await;

    // Removed from the store, its connection goes with the next sync.
    harness.store.remove_server(harness.server_id).unwrap();
    harness.engine.sync().unwrap();
    assert_eq!(harness.engine.states(), []);
}
