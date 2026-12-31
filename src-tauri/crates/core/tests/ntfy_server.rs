//! The client and the engine against a real ntfy server.
//!
//! These tests are skipped unless asked for, because they need the server that
//! `scripts/ntfy-test-server.sh start` runs:
//!
//! ```sh
//! scripts/ntfy-test-server.sh start
//! cargo test -p ntfy-shuo-core -- --include-ignored
//! ```
//!
//! Every test uses topics of its own, so they run side by side and can be repeated without
//! restarting the server.

mod support;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use ntfy_shuo_core::accounts::{
    AccountError, Accounts, MemorySecrets, Revocation, SecretStore, SignIn,
};
use ntfy_shuo_core::client::{http_client, ClientError, Credentials, Since};
use ntfy_shuo_core::engine::{
    ConnectionProblem, ConnectionState, CoreEvent, CredentialSource, Engine,
};
use ntfy_shuo_core::message::ServerEvent;
use ntfy_shuo_core::server::ServerUrl;
use ntfy_shuo_core::store::{AuthKind, Store, SubscriptionProblem};
use support::{
    client, now, ntfy_url, quick_options, test_account, topic, Harness, Proxy, Publisher, PATIENCE,
};
use tokio::runtime::Handle;

/// Longer than the second ntfy tells times apart by.
const NEXT_SECOND: Duration = Duration::from_millis(1100);

fn ids(events: &[ServerEvent]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| match event {
            ServerEvent::Message(message) => Some(message.id.clone()),
            ServerEvent::Clear(about) | ServerEvent::Delete(about) => Some(about.id.clone()),
            _ => None,
        })
        .collect()
}

fn bodies(events: &[ServerEvent]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| match event {
            ServerEvent::Message(message) => Some(message.body.clone()),
            _ => None,
        })
        .collect()
}

fn anonymous() -> ntfy_shuo_core::client::Client {
    client(&ntfy_url(), Credentials::Anonymous)
}

#[tokio::test]
#[ignore = "needs the ntfy test server: scripts/ntfy-test-server.sh start"]
async fn the_server_says_who_is_asking() {
    anonymous().health().await.unwrap();

    let account = anonymous().account().await.unwrap();
    assert!(account.is_anonymous());
    assert_eq!(account.message_retention(), Some(12 * 60 * 60));

    let account = client(&ntfy_url(), test_account()).account().await.unwrap();
    assert!(!account.is_anonymous());
    assert_eq!(account.username, "tester");
    assert_eq!(account.role, "user");
}

#[tokio::test]
#[ignore = "needs the ntfy test server: scripts/ntfy-test-server.sh start"]
async fn a_subscription_delivers_what_is_published() {
    let topic = topic("live");
    let publisher = Publisher::new();
    publisher.send(&topic, "before the subscription").await;

    let mut stream = anonymous()
        .subscribe(std::slice::from_ref(&topic), &Since::Nothing)
        .await
        .unwrap();
    assert_eq!(stream.next().await, Ok(Some(ServerEvent::Open)));
    let id = publisher
        .send_with(
            &topic,
            "**hello**",
            &[
                ("X-Title", "Greeting"),
                ("X-Priority", "4"),
                ("X-Tags", "wave,tada"),
                ("X-Markdown", "yes"),
                ("X-Click", "https://example.com/hello"),
            ],
        )
        .await;
    match stream.next().await {
        Ok(Some(ServerEvent::Message(message))) => {
            assert_eq!(message.id, id);
            assert_eq!(message.sequence_id, id);
            assert_eq!(message.topic, topic);
            assert_eq!(message.body, "**hello**");
            assert_eq!(message.title.as_deref(), Some("Greeting"));
            assert_eq!(message.priority, 4);
            assert_eq!(message.tags, ["wave", "tada"]);
            assert!(message.markdown);
            assert_eq!(message.click.as_deref(), Some("https://example.com/hello"));
            assert!(message.expires.is_some());
        }
        other => panic!("not the message: {other:?}"),
    }
    // The test server sends a keepalive every 5 seconds. Before it, a server may still hand over
    // what was published just before the subscription opened: since ntfy 2.31 it looks once a
    // second for messages its subscribers have not been sent.
    loop {
        match stream.next().await {
            Ok(Some(ServerEvent::Keepalive)) => break,
            Ok(Some(ServerEvent::Message(message))) => {
                assert_eq!(message.body, "before the subscription");
            }
            other => panic!("neither a keepalive nor the earlier message: {other:?}"),
        }
    }
}

#[tokio::test]
#[ignore = "needs the ntfy test server: scripts/ntfy-test-server.sh start"]
async fn a_poll_returns_what_the_server_keeps() {
    let topic = topic("poll");
    let publisher = Publisher::new();
    for body in ["one", "two", "three"] {
        publisher.send(&topic, body).await;
    }
    let topics = [topic];
    let events = anonymous().poll(&topics, &Since::All).await.unwrap();
    assert_eq!(bodies(&events), ["one", "two", "three"]);
    assert_eq!(anonymous().poll(&topics, &Since::Nothing).await, Ok(vec![]));
}

/// What the engine's catching up rests on (see `engine`): a message id says where to resume for
/// every topic of a subscription, not only for the topic the message was in.
#[tokio::test]
#[ignore = "needs the ntfy test server: scripts/ntfy-test-server.sh start"]
async fn one_message_id_says_where_to_resume_in_every_topic() {
    let (a, b) = (topic("resume-a"), topic("resume-b"));
    let publisher = Publisher::new();
    let a1 = publisher.send(&a, "a1").await;
    tokio::time::sleep(NEXT_SECOND).await;
    let b1 = publisher.send(&b, "b1").await;
    let a2 = publisher.send(&a, "a2").await;
    tokio::time::sleep(NEXT_SECOND).await;
    let b2 = publisher.send(&b, "b2").await;

    let topics = [a, b];
    let since = |id: &str| {
        let topics = topics.clone();
        let id = id.to_owned();
        async move {
            let mut ids = ids(&anonymous().poll(&topics, &Since::Id(id)).await.unwrap());
            ids.sort();
            ids
        }
    };
    let sorted = |ids: &[&String]| {
        let mut ids: Vec<String> = ids.iter().map(|id| (*id).clone()).collect();
        ids.sort();
        ids
    };

    // After a message of topic a: the later ones of both topics.
    assert_eq!(since(&a1).await, sorted(&[&b1, &a2, &b2]));
    // After a message of topic b: likewise. Messages of the marker's own second may come again.
    let after_b1 = since(&b1).await;
    assert!(after_b1.contains(&a2) && after_b1.contains(&b2));
    assert!(!after_b1.contains(&a1));
    // After the last one: nothing.
    assert_eq!(since(&b2).await, Vec::<String>::new());
    // After a message the server does not know: everything it keeps.
    assert_eq!(since("zzzzzzzzzzzz").await, sorted(&[&a1, &b1, &a2, &b2]));
}

#[tokio::test]
#[ignore = "needs the ntfy test server: scripts/ntfy-test-server.sh start"]
async fn updates_clears_and_deletes_are_events_of_their_own() {
    let topic = topic("sequence");
    let publisher = Publisher::new();
    let first = publisher
        .send_with(&topic, "10 %", &[("X-Sequence-ID", "backup")])
        .await;
    let second = publisher
        .send_with(&topic, "done", &[("X-Sequence-ID", "backup")])
        .await;
    let cleared = publisher.clear(&topic, "backup").await;
    let deleted = publisher.delete(&topic, "backup").await;

    let events = anonymous().poll(&[topic], &Since::All).await.unwrap();
    assert_eq!(ids(&events), [first, second, cleared, deleted]);
    match events.as_slice() {
        [ServerEvent::Message(first), ServerEvent::Message(second), ServerEvent::Clear(clear), ServerEvent::Delete(delete)] =>
        {
            assert_eq!(first.sequence_id, "backup");
            assert_eq!(second.sequence_id, "backup");
            assert_eq!(second.body, "done");
            assert_eq!(clear.sequence_id, "backup");
            assert_eq!(delete.sequence_id, "backup");
        }
        other => panic!("not what was published: {other:?}"),
    }
}

#[tokio::test]
#[ignore = "needs the ntfy test server: scripts/ntfy-test-server.sh start"]
async fn topics_the_server_keeps_closed() {
    let private = topic("private");
    let open = topic("open");
    let both = [open.clone(), private.clone()];

    let stranger = anonymous();
    assert_eq!(
        stranger
            .subscribe(std::slice::from_ref(&private), &Since::All)
            .await
            .unwrap_err(),
        ClientError::Forbidden
    );
    // One closed topic closes the whole subscription.
    assert_eq!(
        stranger.subscribe(&both, &Since::All).await.unwrap_err(),
        ClientError::Forbidden
    );
    assert_eq!(
        stranger.poll(&both, &Since::All).await,
        Err(ClientError::Forbidden)
    );
    assert_eq!(stranger.can_read(&private).await, Ok(false));
    assert_eq!(stranger.can_read(&open).await, Ok(true));

    let member = client(&ntfy_url(), test_account());
    assert_eq!(member.can_read(&private).await, Ok(true));
    assert_eq!(member.poll(&both, &Since::All).await, Ok(vec![]));

    let Credentials::Basic { username, .. } = test_account() else {
        unreachable!()
    };
    let impostor = client(
        &ntfy_url(),
        Credentials::Basic {
            username,
            password: "not the password".into(),
        },
    );
    assert_eq!(
        impostor.poll(&[open], &Since::All).await,
        Err(ClientError::Unauthorized)
    );
    assert_eq!(impostor.account().await, Err(ClientError::Unauthorized));
}

#[tokio::test]
#[ignore = "needs the ntfy test server: scripts/ntfy-test-server.sh start"]
async fn access_tokens_are_issued_extended_and_revoked() {
    let with_password = client(&ntfy_url(), test_account());
    let issued = with_password
        .create_token("Ntfy Shuo (test)", now() + 3600)
        .await
        .unwrap();
    assert!(issued.token.starts_with("tk_"));
    assert_eq!(issued.label.as_deref(), Some("Ntfy Shuo (test)"));
    assert!((now() + 3500..=now() + 3700).contains(&issued.expires.unwrap()));

    let with_token = client(&ntfy_url(), Credentials::Token(issued.token.clone()));
    assert_eq!(with_token.account().await.unwrap().username, "tester");
    assert_eq!(with_token.can_read(&topic("private")).await, Ok(true));

    let extended = with_token
        .extend_token(&issued.token, now() + 7200)
        .await
        .unwrap();
    assert_eq!(extended.token, issued.token);
    assert!((now() + 7100..=now() + 7300).contains(&extended.expires.unwrap()));

    with_token.revoke_token(&issued.token).await.unwrap();
    assert_eq!(with_token.account().await, Err(ClientError::Unauthorized));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the ntfy test server: scripts/ntfy-test-server.sh start"]
async fn the_engine_announces_new_messages() {
    let topic = topic("engine-live");
    let mut harness = Harness::new(
        &ntfy_url(),
        Credentials::Anonymous,
        &[&topic],
        quick_options(),
    );
    harness.engine.sync().unwrap();
    harness.wait_until_connected().await;
    assert_eq!(
        harness.engine.states(),
        [(harness.server_id, ConnectionState::Connected)]
    );

    Publisher::new().send(&topic, "live one").await;
    let (message, updated, notify) = harness.wait_for_message("live one").await;
    assert!(!updated);
    assert!(notify);
    assert!(!message.read);
    assert_eq!(message.topic, topic);
    assert_eq!(harness.store.counts().unwrap().unread, 1);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the ntfy test server: scripts/ntfy-test-server.sh start"]
async fn what_a_new_topic_already_holds_goes_in_quietly() {
    let topic = topic("engine-backfill");
    let publisher = Publisher::new();
    publisher.send(&topic, "old one").await;
    publisher.send(&topic, "old two").await;

    let mut harness = Harness::new(
        &ntfy_url(),
        Credentials::Anonymous,
        &[&topic],
        quick_options(),
    );
    harness.engine.sync().unwrap();
    for body in ["old one", "old two"] {
        let (message, updated, notify) = harness.wait_for_message(body).await;
        assert!(!updated);
        assert!(!notify, "what was published before is not news");
        assert!(message.read);
    }
    harness.wait_until_connected().await;
    assert!(harness.store.subscriptions().unwrap()[0].backfilled);

    publisher.send(&topic, "new").await;
    let (message, _, notify) = harness.wait_for_message("new").await;
    assert!(notify);
    assert!(!message.read);

    // The subscription sent the old ones a second time; they were recognised.
    assert_eq!(harness.bodies(), ["new", "old one", "old two"]);
    assert_eq!(harness.announcements_of("old one"), 1);
    assert_eq!(harness.announcements_of("old two"), 1);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the ntfy test server: scripts/ntfy-test-server.sh start"]
async fn what_was_published_while_disconnected_arrives_afterwards() {
    let (a, b) = (topic("engine-gap-a"), topic("engine-gap-b"));
    let proxy = Proxy::start().await;
    let publisher = Publisher::new();
    let mut harness = Harness::new(
        &proxy.url(),
        Credentials::Anonymous,
        &[&a, &b],
        quick_options(),
    );
    harness.engine.sync().unwrap();
    harness.wait_until_connected().await;

    let before = publisher.send(&a, "before").await;
    harness.wait_for_message("before").await;
    // The marker follows a keepalive interval behind.
    assert_eq!(harness.wait_for_marker(None).await, before);

    proxy.cut();
    let ConnectionState::Disconnected { problem, .. } = harness.wait_until_disconnected().await
    else {
        unreachable!()
    };
    assert_eq!(problem, ConnectionProblem::Unreachable);
    tokio::time::sleep(NEXT_SECOND).await;
    publisher.send(&b, "missed in b").await;
    publisher.send(&a, "missed in a").await;
    proxy.restore();

    harness.wait_until_connected().await;
    for body in ["missed in a", "missed in b"] {
        // In whatever order the server sends the topics.
        if harness.announcements_of(body) == 0 {
            let (_, _, notify) = harness.wait_for_message(body).await;
            assert!(notify, "missed messages are news");
        }
    }
    assert_eq!(harness.bodies(), ["before", "missed in a", "missed in b"]);
    assert_eq!(harness.announcements_of("before"), 1);

    // Once caught up, the marker moves on to the newest of what arrived.
    let marker = harness.wait_for_marker(Some(&before)).await;
    assert_ne!(marker, before);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the ntfy test server: scripts/ntfy-test-server.sh start"]
async fn a_connection_that_breaks_while_catching_up_loses_nothing() {
    let topic = topic("engine-early");
    let proxy = Proxy::start().await;
    let publisher = Publisher::new();
    let mut harness = Harness::new(
        &proxy.url(),
        Credentials::Anonymous,
        &[&topic],
        quick_options(),
    );
    harness.engine.sync().unwrap();
    harness.wait_until_connected().await;

    publisher.send(&topic, "one").await;
    harness.wait_for_message("one").await;
    // The message has not been here for a keepalive interval, so the marker has not moved.
    assert_eq!(harness.store.marker(harness.server_id).unwrap(), None);

    proxy.cut();
    harness.wait_until_disconnected().await;
    publisher.send(&topic, "two").await;
    proxy.restore();

    harness.wait_for_message("two").await;
    harness.wait_for_marker(None).await;
    harness.drain();
    assert_eq!(harness.bodies(), ["one", "two"]);
    assert_eq!(harness.announcements_of("one"), 1);
    assert_eq!(harness.announcements_of("two"), 1);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the ntfy test server: scripts/ntfy-test-server.sh start"]
async fn updates_clears_and_deletes_reach_the_history() {
    let topic = topic("engine-sequence");
    let publisher = Publisher::new();
    let mut harness = Harness::new(
        &ntfy_url(),
        Credentials::Anonymous,
        &[&topic],
        quick_options(),
    );
    harness.engine.sync().unwrap();
    harness.wait_until_connected().await;

    publisher
        .send_with(&topic, "10 %", &[("X-Sequence-ID", "backup")])
        .await;
    let (first, updated, _) = harness.wait_for_message("10 %").await;
    assert!(!updated);

    publisher
        .send_with(&topic, "done", &[("X-Sequence-ID", "backup")])
        .await;
    let (second, updated, notify) = harness.wait_for_message("done").await;
    assert!(updated);
    assert!(notify);
    assert_eq!(second.id, first.id, "the same message, in a new version");
    assert_eq!(harness.bodies(), ["done"]);

    publisher.clear(&topic, "backup").await;
    let cleared = harness
        .wait_for("the message to be marked as read", |event| match event {
            CoreEvent::MessageCleared { message } => Some((**message).clone()),
            _ => None,
        })
        .await;
    assert_eq!(cleared.id, first.id);
    assert!(cleared.read);

    publisher.delete(&topic, "backup").await;
    let deleted = harness
        .wait_for("the message to be removed", |event| match event {
            CoreEvent::MessageDeleted { message_id, .. } => Some(*message_id),
            _ => None,
        })
        .await;
    assert_eq!(deleted, first.id);
    assert!(harness.bodies().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the ntfy test server: scripts/ntfy-test-server.sh start"]
async fn a_refused_topic_is_set_aside_until_the_credentials_change() {
    let open = topic("engine-open");
    let private = topic("private");
    let store = Store::open_in_memory().unwrap();
    let server_id = store
        .add_server(&ServerUrl::parse(&ntfy_url()).unwrap(), now())
        .unwrap()
        .id;
    store.add_subscription(server_id, &open, now()).unwrap();
    let private_id = store
        .add_subscription(server_id, &private, now())
        .unwrap()
        .id;

    let credentials = Arc::new(Mutex::new(Credentials::Anonymous));
    let engine = Engine::new(
        Handle::current(),
        store.clone(),
        http_client().unwrap(),
        {
            let credentials = Arc::clone(&credentials);
            move |_| credentials.lock().unwrap().clone()
        },
        quick_options(),
    );
    let mut harness = Harness {
        events: engine.events(),
        store,
        engine,
        server_id,
        seen: Vec::new(),
    };
    harness.engine.sync().unwrap();
    harness.wait_until_connected().await;

    let problem_of_private = |harness: &Harness| {
        harness
            .store
            .subscriptions()
            .unwrap()
            .into_iter()
            .find(|subscription| subscription.id == private_id)
            .unwrap()
            .problem
    };
    assert_eq!(
        problem_of_private(&harness),
        Some(SubscriptionProblem::Forbidden)
    );
    // The open topic works all the same.
    Publisher::new().send(&open, "for everyone").await;
    harness.wait_for_message("for everyone").await;

    // The user signs in; the topic gets another chance.
    *credentials.lock().unwrap() = test_account();
    harness.engine.sync().unwrap();
    let member = Publisher::with(test_account());
    let waiting = async {
        while problem_of_private(&harness).is_some()
            || !harness
                .store
                .subscriptions()
                .unwrap()
                .iter()
                .all(|subscription| subscription.backfilled)
        {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    };
    tokio::time::timeout(PATIENCE, waiting)
        .await
        .expect("the private topic was not taken up again");
    // The new connection may still be opening: publish until it delivers.
    let delivered = async {
        loop {
            member.send(&private, "for members").await;
            let arrived = tokio::time::timeout(Duration::from_secs(1), async {
                harness.wait_for_message("for members").await
            })
            .await;
            if arrived.is_ok() {
                return;
            }
        }
    };
    tokio::time::timeout(PATIENCE, delivered)
        .await
        .expect("nothing arrived from the private topic");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the ntfy test server: scripts/ntfy-test-server.sh start"]
async fn sign_in_details_the_server_refuses_are_reported() {
    let Credentials::Basic { username, .. } = test_account() else {
        unreachable!()
    };
    let wrong = Credentials::Basic {
        username,
        password: "not the password".into(),
    };
    let topic = topic("engine-unauthorized");
    let mut harness = Harness::new(&ntfy_url(), wrong, &[&topic], quick_options());
    harness.engine.sync().unwrap();
    let ConnectionState::Disconnected { problem, .. } = harness.wait_until_disconnected().await
    else {
        unreachable!()
    };
    assert_eq!(problem, ConnectionProblem::Unauthorized);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the ntfy test server: scripts/ntfy-test-server.sh start"]
async fn a_token_is_kept_from_running_out() {
    let with_password = client(&ntfy_url(), test_account());
    let issued = with_password
        .create_token("Ntfy Shuo (renewal test)", now() + 3600)
        .await
        .unwrap();

    let topic = topic("private");
    let mut harness = Harness::new(
        &ntfy_url(),
        Credentials::Token(issued.token.clone()),
        &[&topic],
        quick_options(),
    );
    harness
        .store
        .set_server_auth(
            harness.server_id,
            AuthKind::Issued,
            Some("tester"),
            issued.expires,
        )
        .unwrap();
    harness.engine.sync().unwrap();
    harness.wait_until_connected().await;

    // It had an hour left; the engine moves that to 90 days at the first keepalive.
    let eighty_days = 80 * 24 * 60 * 60;
    let waiting = async {
        loop {
            let server = harness.store.server(harness.server_id).unwrap().unwrap();
            if server
                .token_expires_at
                .is_some_and(|at| at > now() + eighty_days)
            {
                return server;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    };
    let server = tokio::time::timeout(PATIENCE, waiting)
        .await
        .expect("the token was not renewed");
    // The same keepalive asked the server how long it keeps messages.
    assert_eq!(server.retention, Some(12 * 60 * 60));
    assert!(server.last_seen_at.is_some());

    with_password.revoke_token(&issued.token).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the ntfy test server: scripts/ntfy-test-server.sh start"]
async fn an_absence_longer_than_the_server_remembers_is_recorded() {
    let topic = topic("engine-absence");
    let mut harness = Harness::new(
        &ntfy_url(),
        Credentials::Anonymous,
        &[&topic],
        quick_options(),
    );
    let last_seen = now() - 13 * 60 * 60;
    harness
        .store
        .touch_server(harness.server_id, last_seen)
        .unwrap();
    harness.engine.sync().unwrap();
    harness.wait_until_connected().await;

    let waiting = async {
        loop {
            let gaps = harness.store.gaps().unwrap();
            if !gaps.is_empty() {
                return gaps;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    let gaps = tokio::time::timeout(PATIENCE, waiting)
        .await
        .expect("the absence was not recorded");
    assert_eq!(gaps.len(), 1);
    assert_eq!(gaps[0].server_id, harness.server_id);
    assert_eq!(gaps[0].from_time, last_seen);
    assert!(gaps[0].to_time >= now() - 5);

    // Reconnecting right away records nothing more.
    harness.engine.reconnect();
    Publisher::new().send(&topic, "after reconnecting").await;
    harness.wait_for_message("after reconnecting").await;
    assert_eq!(harness.store.gaps().unwrap().len(), 1);
}

fn test_sign_in() -> SignIn {
    let Credentials::Basic { username, password } = test_account() else {
        unreachable!()
    };
    SignIn::Password {
        username,
        password,
        keep_password: false,
    }
}

fn accounts() -> (Accounts, Store, MemorySecrets) {
    let store = Store::open_in_memory().unwrap();
    let secrets = MemorySecrets::default();
    let accounts = Accounts::new(
        store.clone(),
        http_client().unwrap(),
        secrets.clone(),
        "the tests",
    );
    (accounts, store, secrets)
}

#[tokio::test]
#[ignore = "needs the ntfy test server: scripts/ntfy-test-server.sh start"]
async fn signing_in_with_a_password_leaves_a_token_and_no_password() {
    let (accounts, store, secrets) = accounts();
    let Credentials::Basic { password, .. } = test_account() else {
        unreachable!()
    };

    assert!(matches!(
        accounts
            .add_server(
                &ntfy_url(),
                SignIn::Password {
                    username: "tester".into(),
                    password: "not the password".into(),
                    keep_password: true,
                },
            )
            .await,
        Err(AccountError::Client(ClientError::Unauthorized))
    ));
    assert!(store.servers().unwrap().is_empty());

    let server = accounts
        .add_server(&ntfy_url(), test_sign_in())
        .await
        .unwrap();
    assert_eq!(server.auth, AuthKind::Issued);
    assert_eq!(server.username.as_deref(), Some("tester"));
    let ninety_days = 90 * 24 * 60 * 60;
    let expires = server.token_expires_at.unwrap();
    assert!((expires - now() - ninety_days).abs() < 60, "{expires}");

    let token = secrets.get(&server.url).unwrap().unwrap();
    assert!(token.starts_with("tk_"));
    assert_ne!(token, password);
    let with_token = client(&ntfy_url(), accounts.credentials(server.id).unwrap());
    assert_eq!(with_token.account().await.unwrap().username, "tester");

    // Signing in again replaces the token, and the server is told to forget the old one.
    let again = accounts.sign_in(server.id, test_sign_in()).await.unwrap();
    assert_eq!(again.auth, AuthKind::Issued);
    let newer = secrets.get(&server.url).unwrap().unwrap();
    assert_ne!(newer, token);
    assert_eq!(
        with_token.account().await,
        Err(ClientError::Unauthorized),
        "the replaced token still works"
    );

    // Removing the server takes its token along.
    let with_newer = client(&ntfy_url(), Credentials::Token(newer));
    assert!(with_newer.account().await.is_ok());
    assert_eq!(
        accounts.remove_server(server.id).await.unwrap(),
        Revocation::Revoked
    );
    assert_eq!(with_newer.account().await, Err(ClientError::Unauthorized));
    assert_eq!(secrets.get(&server.url), Ok(None));
    assert!(store.servers().unwrap().is_empty());
    assert!(matches!(
        accounts.remove_server(server.id).await,
        Err(AccountError::NotFound)
    ));
}

#[tokio::test]
#[ignore = "needs the ntfy test server: scripts/ntfy-test-server.sh start"]
async fn a_token_the_user_supplied_is_used_and_left_alone() {
    let (accounts, _, secrets) = accounts();
    let with_password = client(&ntfy_url(), test_account());
    let theirs = with_password
        .create_token("made by the user", now() + 3600)
        .await
        .unwrap();

    assert!(matches!(
        accounts
            .add_server(&ntfy_url(), SignIn::Token("tk_nosuchtoken".into()))
            .await,
        Err(AccountError::Client(ClientError::Unauthorized))
    ));

    let server = accounts
        .add_server(&ntfy_url(), SignIn::Token(format!(" {}\n", theirs.token)))
        .await
        .unwrap();
    assert_eq!(server.auth, AuthKind::Token);
    assert_eq!(server.username.as_deref(), Some("tester"));
    assert_eq!(server.token_expires_at, None);
    assert_eq!(secrets.get(&server.url), Ok(Some(theirs.token.clone())));

    // It is theirs: removing the server does not revoke it.
    assert_eq!(
        accounts.remove_server(server.id).await.unwrap(),
        Revocation::NotNeeded
    );
    let with_theirs = client(&ntfy_url(), Credentials::Token(theirs.token.clone()));
    assert!(with_theirs.account().await.is_ok());
    with_password.revoke_token(&theirs.token).await.unwrap();
}

#[tokio::test]
#[ignore = "needs the ntfy test server: scripts/ntfy-test-server.sh start"]
async fn a_server_is_added_without_signing_in() {
    let (accounts, _, secrets) = accounts();
    let server = accounts
        .add_server(&format!("{}/", ntfy_url()), SignIn::Anonymous)
        .await
        .unwrap();
    assert_eq!(server.auth, AuthKind::None);
    assert_eq!(server.url.as_str(), ntfy_url());
    assert_eq!(secrets.get(&server.url), Ok(None));
    assert_eq!(
        accounts.credentials(server.id),
        Some(Credentials::Anonymous)
    );
    assert!(matches!(
        accounts.add_server(&ntfy_url(), SignIn::Anonymous).await,
        Err(AccountError::AlreadyAdded)
    ));
    assert_eq!(
        accounts.remove_server(server.id).await.unwrap(),
        Revocation::NotNeeded
    );
}
