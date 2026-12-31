use super::*;
use crate::message::{Action, ActionKind, Attachment, Message, SequenceEvent, ServerEvent};
use crate::server::ServerUrl;

const NOW: i64 = 1_800_000_000;
const DAY: i64 = 24 * 60 * 60;

struct Fixture {
    store: Store,
    server: i64,
    alerts: i64,
}

fn fixture() -> Fixture {
    let store = Store::open_in_memory().unwrap();
    let server = store
        .add_server(&ServerUrl::parse("https://ntfy.example.com").unwrap(), NOW)
        .unwrap()
        .id;
    let alerts = store.add_subscription(server, "alerts", NOW).unwrap().id;
    store.add_subscription(server, "backups", NOW).unwrap();
    Fixture {
        store,
        server,
        alerts,
    }
}

fn message(id: &str, topic: &str, time: i64, body: &str) -> Message {
    Message {
        id: id.into(),
        sequence_id: id.into(),
        topic: topic.into(),
        time,
        expires: Some(time + DAY / 2),
        title: None,
        body: body.into(),
        markdown: false,
        priority: 3,
        tags: vec![],
        click: None,
        icon: None,
        actions: vec![],
        attachment: None,
    }
}

fn event(message: Message) -> ServerEvent {
    ServerEvent::Message(Box::new(message))
}

fn about(id: &str, sequence_id: &str, topic: &str) -> SequenceEvent {
    SequenceEvent {
        id: id.into(),
        sequence_id: sequence_id.into(),
        topic: topic.into(),
        time: NOW,
        expires: Some(NOW + DAY / 2),
    }
}

impl Fixture {
    fn apply(&self, event: &ServerEvent) -> Applied {
        self.store
            .apply(self.server, event, Origin::Live, NOW)
            .unwrap()
    }

    /// Takes in a plain message and returns it as stored.
    fn receive(&self, id: &str, topic: &str, time: i64, body: &str) -> StoredMessage {
        match self.apply(&event(message(id, topic, time, body))) {
            Applied::Inserted(message) => message,
            other => panic!("not inserted: {other:?}"),
        }
    }

    fn bodies(&self, filter: &MessageFilter) -> Vec<String> {
        self.store
            .messages(filter, None, 100)
            .unwrap()
            .into_iter()
            .map(|message| message.body)
            .collect()
    }

    fn search(&self, text: &str) -> Vec<String> {
        self.bodies(&MessageFilter {
            text: Some(text.into()),
            ..Default::default()
        })
    }
}

#[test]
fn a_database_on_disk_is_reopened_as_it_was() {
    let directory = std::env::temp_dir().join(format!("ntfy-shuo-store-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("history.db");
    let url = ServerUrl::parse("https://ntfy.example.com").unwrap();
    {
        let store = Store::open(&path).unwrap();
        let server = store.add_server(&url, NOW).unwrap();
        store.add_subscription(server.id, "alerts", NOW).unwrap();
        store.set_marker(server.id, "L9xl1SPNp5qh").unwrap();
    }
    let store = Store::open(&path).unwrap();
    let servers = store.servers().unwrap();
    assert_eq!(servers.len(), 1);
    assert_eq!(servers[0].url, url);
    assert_eq!(
        store.marker(servers[0].id).unwrap().as_deref(),
        Some("L9xl1SPNp5qh")
    );
    assert_eq!(store.subscriptions().unwrap()[0].topic, "alerts");
    drop(store);
    std::fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn a_database_from_a_newer_version_is_refused() {
    let directory =
        std::env::temp_dir().join(format!("ntfy-shuo-store-newer-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("history.db");
    drop(Store::open(&path).unwrap());
    rusqlite::Connection::open(&path)
        .unwrap()
        .pragma_update(None, "user_version", 999)
        .unwrap();
    assert!(matches!(Store::open(&path), Err(StoreError::TooNew)));
    std::fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn servers_and_subscriptions() {
    let Fixture {
        store,
        server,
        alerts,
        ..
    } = fixture();
    let url = ServerUrl::parse("https://ntfy.example.com").unwrap();
    assert!(matches!(
        store.add_server(&url, NOW),
        Err(StoreError::Duplicate)
    ));
    assert!(matches!(
        store.add_subscription(server, "alerts", NOW),
        Err(StoreError::Duplicate)
    ));
    assert!(matches!(
        store.add_subscription(server, "not a topic", NOW),
        Err(StoreError::InvalidTopic)
    ));
    assert!(matches!(
        store.add_subscription(server + 1, "alerts", NOW),
        Err(StoreError::NotFound)
    ));

    let kept = store.server(server).unwrap().unwrap();
    assert_eq!(kept.auth, AuthKind::None);
    assert_eq!(kept.username, None);
    store
        .set_server_auth(server, AuthKind::Issued, Some("phil"), Some(NOW + 90 * DAY))
        .unwrap();
    let kept = store.server(server).unwrap().unwrap();
    assert_eq!(kept.auth, AuthKind::Issued);
    assert_eq!(kept.username.as_deref(), Some("phil"));
    assert_eq!(kept.token_expires_at, Some(NOW + 90 * DAY));
    store
        .set_token_expiry(server, Some(NOW + 91 * DAY))
        .unwrap();
    assert_eq!(
        store.server(server).unwrap().unwrap().token_expires_at,
        Some(NOW + 91 * DAY)
    );
    assert!(matches!(
        store.set_server_auth(server + 1, AuthKind::None, None, None),
        Err(StoreError::NotFound)
    ));

    let topics: Vec<String> = store
        .subscriptions_of(server)
        .unwrap()
        .into_iter()
        .map(|subscription| subscription.topic)
        .collect();
    assert_eq!(topics, ["alerts", "backups"]);

    let subscription = &store.subscriptions_of(server).unwrap()[0];
    assert!(!subscription.backfilled);
    assert_eq!(subscription.problem, None);
    store.mark_backfilled(&[alerts]).unwrap();
    store
        .set_subscription_problem(alerts, Some(SubscriptionProblem::Forbidden))
        .unwrap();
    let subscription = &store.subscriptions_of(server).unwrap()[0];
    assert!(subscription.backfilled);
    assert_eq!(subscription.problem, Some(SubscriptionProblem::Forbidden));
    store.clear_subscription_problems(server).unwrap();
    assert_eq!(store.subscriptions_of(server).unwrap()[0].problem, None);

    assert_eq!(store.marker(server).unwrap(), None);
    store.touch_server(server, NOW + 5).unwrap();
    store.set_server_retention(server, DAY / 2).unwrap();
    let kept = store.server(server).unwrap().unwrap();
    assert_eq!(kept.last_seen_at, Some(NOW + 5));
    assert_eq!(kept.retention, Some(DAY / 2));

    let gap = store.add_gap(server, NOW - 2 * DAY, NOW).unwrap();
    assert_eq!((gap.from_time, gap.to_time), (NOW - 2 * DAY, NOW));
    assert_eq!(store.gaps().unwrap(), [gap]);

    // It goes with the messages of its time.
    store.set_retention(Retention::Days(7)).unwrap();
    store.prune(NOW + 6 * DAY).unwrap();
    assert_eq!(store.gaps().unwrap().len(), 1);
    store.prune(NOW + 8 * DAY).unwrap();
    assert!(store.gaps().unwrap().is_empty());
}

#[test]
fn removing_a_server_removes_what_came_from_it() {
    let fixture = fixture();
    fixture.receive("m1", "alerts", NOW, "one");
    fixture.receive("m2", "backups", NOW, "two");
    fixture.store.remove_subscription(fixture.alerts).unwrap();
    assert_eq!(fixture.bodies(&MessageFilter::default()), ["two"]);
    assert_eq!(fixture.search("one"), Vec::<String>::new());
    fixture.store.remove_server(fixture.server).unwrap();
    assert!(fixture.bodies(&MessageFilter::default()).is_empty());
    assert!(fixture.store.subscriptions().unwrap().is_empty());
    assert!(matches!(
        fixture.store.remove_server(fixture.server),
        Err(StoreError::NotFound)
    ));
}

#[test]
fn a_topic_followed_again_gets_its_messages_again() {
    let fixture = fixture();
    fixture.receive("m1", "alerts", NOW, "one");
    fixture.store.remove_subscription(fixture.alerts).unwrap();
    fixture
        .store
        .add_subscription(fixture.server, "alerts", NOW)
        .unwrap();
    fixture.receive("m1", "alerts", NOW, "one");
}

#[test]
fn a_message_is_stored_with_everything_it_carries() {
    let fixture = fixture();
    let mut message = message("m1", "alerts", NOW - 10, "**Disk** is full");
    message.title = Some("Backup failed".into());
    message.markdown = true;
    message.priority = 5;
    message.tags = vec!["warning".into(), "skull".into()];
    message.click = Some("https://example.com/backups".into());
    message.icon = Some("https://example.com/icon.png".into());
    message.actions = vec![Action {
        id: "a1".into(),
        label: "Open".into(),
        clear: true,
        kind: ActionKind::View {
            url: "https://example.com".into(),
        },
    }];
    message.attachment = Some(Attachment {
        name: "log.txt".into(),
        url: "https://example.com/file/abc.txt".into(),
        mime_type: Some("text/plain".into()),
        size: Some(1024),
        expires: Some(NOW + 3 * 60 * 60),
    });

    let Applied::Inserted(stored) = fixture.apply(&event(message.clone())) else {
        panic!("not inserted");
    };
    assert_eq!(stored.server_id, fixture.server);
    assert_eq!(stored.subscription_id, fixture.alerts);
    assert_eq!(stored.topic, "alerts");
    assert_eq!(stored.ntfy_id, "m1");
    assert_eq!(stored.sequence_id, "m1");
    assert_eq!(stored.time, NOW - 10);
    assert_eq!(stored.received_at, NOW);
    assert_eq!(stored.title, message.title);
    assert_eq!(stored.body, message.body);
    assert!(stored.markdown);
    assert_eq!(stored.priority, 5);
    assert_eq!(stored.tags, message.tags);
    assert_eq!(stored.click, message.click);
    assert_eq!(stored.icon, message.icon);
    assert_eq!(stored.actions, message.actions);
    assert_eq!(stored.attachment, message.attachment);
    assert!(!stored.read);
    assert!(!stored.starred);
    assert_eq!(
        fixture.store.message(stored.id).unwrap().as_ref(),
        Some(&stored)
    );
    assert_eq!(fixture.store.message(stored.id + 1).unwrap(), None);
}

#[test]
fn an_event_sent_again_changes_nothing() {
    let fixture = fixture();
    let first = event(message("m1", "alerts", NOW, "one"));
    assert!(matches!(fixture.apply(&first), Applied::Inserted(_)));
    assert_eq!(fixture.apply(&first), Applied::Ignored);
    assert_eq!(fixture.bodies(&MessageFilter::default()), ["one"]);
}

#[test]
fn events_for_topics_not_followed_are_ignored() {
    let fixture = fixture();
    assert_eq!(
        fixture.apply(&event(message("m1", "elsewhere", NOW, "one"))),
        Applied::Ignored
    );
    assert_eq!(fixture.apply(&ServerEvent::Open), Applied::Ignored);
    assert_eq!(fixture.apply(&ServerEvent::Keepalive), Applied::Ignored);
    assert!(fixture.bodies(&MessageFilter::default()).is_empty());
}

#[test]
fn a_message_deleted_here_stays_deleted() {
    let fixture = fixture();
    let stored = fixture.receive("m1", "alerts", NOW, "one");
    fixture.store.delete_messages(&[stored.id]).unwrap();
    assert_eq!(
        fixture.apply(&event(message("m1", "alerts", NOW, "one"))),
        Applied::Ignored
    );
    assert!(fixture.bodies(&MessageFilter::default()).is_empty());
}

#[test]
fn what_was_fetched_for_a_new_topic_arrives_read() {
    let fixture = fixture();
    let applied = fixture
        .store
        .apply(
            fixture.server,
            &event(message("m1", "alerts", NOW - DAY / 4, "old")),
            Origin::Backfill,
            NOW,
        )
        .unwrap();
    let Applied::Inserted(stored) = applied else {
        panic!("not inserted");
    };
    assert!(stored.read);
    assert_eq!(fixture.store.counts().unwrap().unread, 0);
}

#[test]
fn an_update_replaces_the_message_and_keeps_its_place() {
    let fixture = fixture();
    let mut first = message("m1", "backups", NOW, "10 %");
    first.sequence_id = "backup".into();
    let Applied::Inserted(stored) = fixture.apply(&event(first.clone())) else {
        panic!("not inserted");
    };
    fixture.store.set_read(&[stored.id], true).unwrap();
    fixture.store.set_starred(stored.id, true).unwrap();

    let mut second = message("m2", "backups", NOW + 60, "done");
    second.sequence_id = "backup".into();
    second.title = Some("Backup".into());
    let Applied::Updated(updated) = fixture.apply(&event(second.clone())) else {
        panic!("not updated");
    };
    assert_eq!(updated.id, stored.id);
    assert_eq!(updated.ntfy_id, "m2");
    assert_eq!(updated.body, "done");
    assert_eq!(updated.title.as_deref(), Some("Backup"));
    assert_eq!(updated.time, NOW + 60);
    assert!(!updated.read, "a new version is unread again");
    assert!(updated.starred, "the star stays");
    assert_eq!(fixture.bodies(&MessageFilter::default()), ["done"]);
    assert_eq!(fixture.search("done"), ["done"]);
    assert!(fixture.search("10 %").is_empty());

    // The server sends both versions again, as it does after a reconnection.
    assert_eq!(fixture.apply(&event(first)), Applied::Ignored);
    assert_eq!(fixture.apply(&event(second)), Applied::Ignored);
    assert_eq!(fixture.bodies(&MessageFilter::default()), ["done"]);
}

#[test]
fn an_older_version_arriving_late_does_not_replace_a_newer_one() {
    let fixture = fixture();
    let mut newer = message("m2", "backups", NOW + 60, "done");
    newer.sequence_id = "backup".into();
    let mut older = message("m1", "backups", NOW, "10 %");
    older.sequence_id = "backup".into();
    assert!(matches!(fixture.apply(&event(newer)), Applied::Inserted(_)));
    assert_eq!(fixture.apply(&event(older)), Applied::Ignored);
    assert_eq!(fixture.bodies(&MessageFilter::default()), ["done"]);
}

#[test]
fn the_same_sequence_in_two_topics_is_two_messages() {
    let fixture = fixture();
    let mut first = message("m1", "alerts", NOW, "in alerts");
    first.sequence_id = "status".into();
    let mut second = message("m2", "backups", NOW, "in backups");
    second.sequence_id = "status".into();
    assert!(matches!(fixture.apply(&event(first)), Applied::Inserted(_)));
    assert!(matches!(
        fixture.apply(&event(second)),
        Applied::Inserted(_)
    ));
    assert_eq!(fixture.bodies(&MessageFilter::default()).len(), 2);
}

#[test]
fn a_publisher_can_mark_a_message_as_read() {
    let fixture = fixture();
    let mut first = message("m1", "alerts", NOW, "one");
    first.sequence_id = "seq1".into();
    let Applied::Inserted(stored) = fixture.apply(&event(first)) else {
        panic!("not inserted");
    };
    let clear = ServerEvent::Clear(about("c1", "seq1", "alerts"));
    let Applied::Cleared(cleared) = fixture.apply(&clear) else {
        panic!("not cleared");
    };
    assert_eq!(cleared.id, stored.id);
    assert!(cleared.read);
    assert_eq!(fixture.store.counts().unwrap().unread, 0);

    // Marked unread again by the user, it stays so when the server repeats itself.
    fixture.store.set_read(&[stored.id], false).unwrap();
    assert_eq!(fixture.apply(&clear), Applied::Ignored);
    assert_eq!(fixture.store.counts().unwrap().unread, 1);

    assert_eq!(
        fixture.apply(&ServerEvent::Clear(about("c2", "unknown", "alerts"))),
        Applied::Ignored
    );
}

#[test]
fn a_publisher_can_remove_a_message_even_a_starred_one() {
    let fixture = fixture();
    let mut first = message("m1", "alerts", NOW, "one");
    first.sequence_id = "seq1".into();
    let Applied::Inserted(stored) = fixture.apply(&event(first)) else {
        panic!("not inserted");
    };
    fixture.store.set_starred(stored.id, true).unwrap();
    assert_eq!(
        fixture.apply(&ServerEvent::Delete(about("d1", "seq1", "alerts"))),
        Applied::Deleted {
            message_id: stored.id,
            subscription_id: fixture.alerts
        }
    );
    assert!(fixture.bodies(&MessageFilter::default()).is_empty());
    assert!(fixture.search("one").is_empty());

    // Published again under the same name afterwards, it is a new message.
    let mut again = message("m3", "alerts", NOW + 60, "one again");
    again.sequence_id = "seq1".into();
    let Applied::Inserted(new) = fixture.apply(&event(again)) else {
        panic!("not inserted");
    };
    assert_ne!(new.id, stored.id, "a number is not given out twice");
}

#[test]
fn listing_newest_first_page_by_page() {
    let fixture = fixture();
    for index in 0..5 {
        fixture.receive(
            &format!("m{index}"),
            "alerts",
            NOW + index / 2,
            &format!("message {index}"),
        );
    }
    let all = MessageFilter::default();
    let first = fixture.store.messages(&all, None, 2).unwrap();
    assert_eq!(
        first.iter().map(|m| m.body.as_str()).collect::<Vec<_>>(),
        ["message 4", "message 3"]
    );
    let last = first.last().unwrap();
    let cursor = Cursor {
        time: last.time,
        id: last.id,
    };
    let second = fixture.store.messages(&all, Some(cursor), 2).unwrap();
    assert_eq!(
        second.iter().map(|m| m.body.as_str()).collect::<Vec<_>>(),
        ["message 2", "message 1"]
    );
    let last = second.last().unwrap();
    let cursor = Cursor {
        time: last.time,
        id: last.id,
    };
    let third = fixture.store.messages(&all, Some(cursor), 2).unwrap();
    assert_eq!(
        third.iter().map(|m| m.body.as_str()).collect::<Vec<_>>(),
        ["message 0"]
    );
}

#[test]
fn filtering() {
    let fixture = fixture();
    let other = fixture
        .store
        .add_server(&ServerUrl::parse("https://ntfy.sh").unwrap(), NOW)
        .unwrap()
        .id;
    fixture
        .store
        .add_subscription(other, "alerts", NOW)
        .unwrap();

    let low = fixture.receive("m1", "alerts", NOW - 3 * DAY, "low");
    let mut urgent = message("m2", "alerts", NOW - 2 * DAY, "urgent");
    urgent.priority = 5;
    fixture.apply(&event(urgent));
    let backup = fixture.receive("m3", "backups", NOW - DAY, "backup");
    fixture
        .store
        .apply(
            other,
            &event(message("m4", "alerts", NOW, "elsewhere")),
            Origin::Live,
            NOW,
        )
        .unwrap();
    fixture.store.set_read(&[low.id], true).unwrap();
    fixture.store.set_starred(backup.id, true).unwrap();

    let list = |filter: MessageFilter| fixture.bodies(&filter);
    assert_eq!(
        list(MessageFilter::default()),
        ["elsewhere", "backup", "urgent", "low"]
    );
    assert_eq!(
        list(MessageFilter {
            server_id: Some(fixture.server),
            ..Default::default()
        }),
        ["backup", "urgent", "low"]
    );
    assert_eq!(
        list(MessageFilter {
            subscription_id: Some(fixture.alerts),
            ..Default::default()
        }),
        ["urgent", "low"]
    );
    assert_eq!(
        list(MessageFilter {
            unread: true,
            ..Default::default()
        }),
        ["elsewhere", "backup", "urgent"]
    );
    assert_eq!(
        list(MessageFilter {
            starred: true,
            ..Default::default()
        }),
        ["backup"]
    );
    assert_eq!(
        list(MessageFilter {
            min_priority: Some(4),
            ..Default::default()
        }),
        ["urgent"]
    );
    assert_eq!(
        list(MessageFilter {
            from: Some(NOW - 2 * DAY),
            until: Some(NOW),
            ..Default::default()
        }),
        ["backup", "urgent"]
    );
    assert_eq!(
        list(MessageFilter {
            server_id: Some(fixture.server),
            unread: true,
            text: Some("urg".into()),
            ..Default::default()
        }),
        ["urgent"]
    );

    let counts = fixture.store.counts().unwrap();
    assert_eq!(counts.unread, 3);
    assert_eq!(counts.starred, 1);
    assert_eq!(counts.subscriptions.len(), 3);
    assert_eq!(
        counts
            .subscriptions
            .iter()
            .find(|count| count.subscription_id == fixture.alerts)
            .map(|count| count.unread),
        Some(1)
    );
}

#[test]
fn searching_titles_texts_and_tags() {
    let fixture = fixture();
    let mut scan = message("m1", "alerts", NOW, "Found 3 critical issues in nginx");
    scan.title = Some("Daily vulnerability scan".into());
    scan.tags = vec!["warning".into(), "security".into()];
    fixture.apply(&event(scan));
    let mut chinese = message(
        "m2",
        "alerts",
        NOW + 1,
        "每日弱點掃描完成，發現 2 個高風險項目",
    );
    chinese.title = Some("系統告警".into());
    fixture.apply(&event(chinese));
    fixture.receive("m3", "backups", NOW + 2, "Backup of db01 finished (100%)");

    let scan = "Found 3 critical issues in nginx";
    let chinese = "每日弱點掃描完成，發現 2 個高風險項目";
    let backup = "Backup of db01 finished (100%)";

    assert_eq!(fixture.search("critical"), [scan]);
    assert_eq!(fixture.search("CRITICAL"), [scan], "case does not matter");
    assert_eq!(
        fixture.search("vulnerab"),
        [scan],
        "in the title, part of a word"
    );
    assert_eq!(fixture.search("security"), [scan], "in the tags");
    assert_eq!(
        fixture.search("critical nginx"),
        [scan],
        "every word must be there"
    );
    assert!(fixture.search("critical apache").is_empty());
    assert_eq!(fixture.search("弱點掃描"), [chinese]);
    assert_eq!(
        fixture.search("告警"),
        [chinese],
        "two characters, in the title"
    );
    assert_eq!(fixture.search("高風險 掃描"), [chinese]);
    assert_eq!(
        fixture.search("db"),
        [backup],
        "shorter than the index can find"
    );
    assert_eq!(fixture.search("in"), [backup, scan]);
    assert_eq!(fixture.search("100%"), [backup]);
    assert_eq!(fixture.search("%"), [backup], "not a wildcard");
    assert!(fixture.search("_").is_empty(), "not a wildcard either");
    assert!(fixture.search("\"").is_empty());
    assert!(fixture.search("[").is_empty());
    assert_eq!(fixture.search("warning security"), [scan], "two tags");
    assert!(
        fixture.search("nginx\" OR \"db01").is_empty(),
        "not search syntax"
    );
    assert_eq!(
        fixture.search("  ").len(),
        3,
        "nothing to look for lists everything"
    );
}

#[test]
fn marking_as_read() {
    let fixture = fixture();
    let one = fixture.receive("m1", "alerts", NOW, "one");
    let two = fixture.receive("m2", "alerts", NOW + 1, "two");
    let three = fixture.receive("m3", "backups", NOW + 2, "three");

    assert_eq!(
        fixture.store.set_read(&[one.id, 9999], true).unwrap(),
        [one.id]
    );
    assert!(
        fixture.store.set_read(&[one.id], true).unwrap().is_empty(),
        "already read"
    );
    assert_eq!(fixture.store.set_read(&[one.id], false).unwrap(), [one.id]);

    let in_alerts = MessageFilter {
        subscription_id: Some(fixture.alerts),
        ..Default::default()
    };
    let mut changed = fixture.store.mark_all_read(&in_alerts).unwrap();
    changed.sort_unstable();
    assert_eq!(changed, [one.id, two.id]);
    assert_eq!(fixture.store.counts().unwrap().unread, 1);
    assert_eq!(
        fixture
            .store
            .mark_all_read(&MessageFilter::default())
            .unwrap(),
        [three.id]
    );
    assert_eq!(fixture.store.counts().unwrap(), Counts::default());
    assert!(matches!(
        fixture.store.set_starred(9999, true),
        Err(StoreError::NotFound)
    ));
}

#[test]
fn emptying_a_subscription() {
    let fixture = fixture();
    let one = fixture.receive("m1", "alerts", NOW, "one");
    fixture.store.set_starred(one.id, true).unwrap();
    fixture.receive("m2", "backups", NOW, "two");
    assert_eq!(
        fixture.store.clear_subscription(fixture.alerts).unwrap(),
        [one.id]
    );
    assert_eq!(fixture.bodies(&MessageFilter::default()), ["two"]);
    assert_eq!(fixture.store.subscriptions().unwrap().len(), 2);
    // What was removed does not come back when the server sends it again.
    assert_eq!(
        fixture.apply(&event(message("m1", "alerts", NOW, "one"))),
        Applied::Ignored
    );
}

#[test]
fn old_messages_are_removed_except_starred_ones() {
    let fixture = fixture();
    assert_eq!(fixture.store.retention().unwrap(), Retention::Days(30));
    let old = fixture.receive("m1", "alerts", NOW - 31 * DAY, "old");
    let starred = fixture.receive("m2", "alerts", NOW - 40 * DAY, "old but starred");
    fixture.receive("m3", "alerts", NOW - 29 * DAY, "recent");
    fixture.store.set_starred(starred.id, true).unwrap();

    assert_eq!(fixture.store.prune(NOW).unwrap(), [old.id]);
    assert_eq!(
        fixture.bodies(&MessageFilter::default()),
        ["recent", "old but starred"]
    );

    fixture.store.set_retention(Retention::Days(7)).unwrap();
    assert_eq!(fixture.store.retention().unwrap(), Retention::Days(7));
    assert_eq!(fixture.store.prune(NOW).unwrap().len(), 1);
    assert_eq!(
        fixture.bodies(&MessageFilter::default()),
        ["old but starred"]
    );

    fixture.store.set_retention(Retention::Forever).unwrap();
    assert_eq!(fixture.store.retention().unwrap(), Retention::Forever);
    fixture.store.set_starred(starred.id, false).unwrap();
    assert!(fixture.store.prune(NOW).unwrap().is_empty());
    assert_eq!(
        fixture.bodies(&MessageFilter::default()),
        ["old but starred"]
    );
}

#[test]
fn what_a_server_can_no_longer_send_is_forgotten() {
    let fixture = fixture();
    let stored = fixture.receive("m1", "alerts", NOW, "one");
    fixture.store.delete_messages(&[stored.id]).unwrap();
    let again = event(message("m1", "alerts", NOW, "one"));

    // While the server still has it, it is known.
    fixture.store.prune(NOW + DAY).unwrap();
    assert_eq!(fixture.apply(&again), Applied::Ignored);

    // Long after the server dropped it, the memory of it goes too.
    fixture.store.prune(NOW + 3 * DAY).unwrap();
    assert!(matches!(fixture.apply(&again), Applied::Inserted(_)));
}

#[test]
fn settings() {
    let store = Store::open_in_memory().unwrap();
    assert_eq!(store.setting("language").unwrap(), None);
    store.set_setting("language", "zh-TW").unwrap();
    store.set_setting("language", "en").unwrap();
    assert_eq!(store.setting("language").unwrap().as_deref(), Some("en"));
    store.set_setting("retention_days", "nonsense").unwrap();
    assert_eq!(store.retention().unwrap(), Retention::DEFAULT);
}
