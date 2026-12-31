//! Signing in, fetching attachments and pressing buttons, against servers played by the tests:
//! what must hold whatever is at the other end, and what a real ntfy server cannot be made to do
//! on demand.

mod support;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use ntfy_shuo_core::accounts::{AccountError, Accounts, MemorySecrets, SecretStore, SignIn};
use ntfy_shuo_core::actions::{send_http, ActionError};
use ntfy_shuo_core::attachments::{fetch_image, AttachmentError, Attachments, IMAGE_LIMIT};
use ntfy_shuo_core::client::{http_client, ClientError, Credentials};
use ntfy_shuo_core::engine::CredentialSource;
use ntfy_shuo_core::message::Attachment;
use ntfy_shuo_core::server::ServerUrl;
use ntfy_shuo_core::store::{AuthKind, Store, StoredMessage};
use support::*;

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

fn password(keep_password: bool) -> SignIn {
    SignIn::Password {
        username: "phil".into(),
        password: "hunter2".into(),
        keep_password,
    }
}

#[tokio::test]
async fn only_a_ntfy_server_can_be_added() {
    let (accounts, store, _) = accounts();
    assert!(matches!(
        accounts
            .add_server("not an address", SignIn::Anonymous)
            .await,
        Err(AccountError::InvalidAddress(_))
    ));

    let nothing = dead_url().await;
    assert!(matches!(
        accounts.add_server(&nothing, SignIn::Anonymous).await,
        Err(AccountError::Client(ClientError::Unreachable(_)))
    ));

    let website = Responder::start(|_| answer("200 OK", "text/html", b"<h1>It works!</h1>")).await;
    assert!(matches!(
        accounts.add_server(&website.url(), password(true)).await,
        Err(AccountError::Client(ClientError::Invalid(_)))
    ));
    // The password was not shown to a server that is not what the user took it for.
    assert!(website
        .requests()
        .iter()
        .all(|request| request.header("authorization").is_none()));

    assert!(store.servers().unwrap().is_empty());
}

/// A ntfy server as far as signing in goes, that issues tokens or does not.
async fn ntfy_like(issues_tokens: bool) -> Responder {
    Responder::start(move |request| {
        let json = |body: &str| answer("200 OK", "application/json", body.as_bytes());
        let signed_in = request.header("authorization").is_some();
        match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/v1/health") => json(r#"{"healthy":true}"#),
            ("GET", "/v1/account") if signed_in => json(r#"{"username":"phil","role":"user"}"#),
            ("GET", "/v1/account") => json(r#"{"username":"*","role":"anonymous"}"#),
            ("POST", "/v1/account/token") if issues_tokens => {
                json(r#"{"token":"tk_fresh","label":"Ntfy Shuo","expires":1900000000}"#)
            }
            ("DELETE", "/v1/account/token") => json(r#"{"success":true}"#),
            _ => answer("404 Not Found", "application/json", br#"{"code":40401}"#),
        }
    })
    .await
}

#[tokio::test]
async fn a_password_is_exchanged_for_a_token_and_forgotten() {
    let (accounts, store, secrets) = accounts();
    let ntfy = ntfy_like(true).await;
    let server = accounts
        .add_server(&ntfy.url(), password(false))
        .await
        .unwrap();
    assert_eq!(server.auth, AuthKind::Issued);
    assert_eq!(server.username.as_deref(), Some("phil"));
    assert_eq!(server.token_expires_at, Some(1_900_000_000));
    assert_eq!(secrets.get(&server.url), Ok(Some("tk_fresh".to_owned())));
    assert_eq!(
        accounts.credentials(server.id),
        Some(Credentials::Token("tk_fresh".into()))
    );
    // The token is asked for with the app's name and this computer's, to be told apart later.
    let asked = ntfy
        .requests()
        .into_iter()
        .find(|request| request.method == "POST")
        .unwrap();
    assert!(
        asked.body.contains("Ntfy Shuo (the tests)"),
        "{}",
        asked.body
    );

    assert!(matches!(
        accounts.add_server(&ntfy.url(), SignIn::Anonymous).await,
        Err(AccountError::AlreadyAdded)
    ));
    assert_eq!(store.servers().unwrap().len(), 1);
}

#[tokio::test]
async fn a_password_is_kept_only_when_the_user_allows_it() {
    let (accounts, store, secrets) = accounts();
    let ntfy = ntfy_like(false).await;
    let url = ServerUrl::parse(&ntfy.url()).unwrap();

    assert!(matches!(
        accounts.add_server(&ntfy.url(), password(false)).await,
        Err(AccountError::TokensUnsupported)
    ));
    assert!(store.servers().unwrap().is_empty());
    assert_eq!(secrets.get(&url), Ok(None));

    let server = accounts
        .add_server(&ntfy.url(), password(true))
        .await
        .unwrap();
    assert_eq!(server.auth, AuthKind::Basic);
    assert_eq!(secrets.get(&url), Ok(Some("hunter2".to_owned())));
    assert_eq!(
        accounts.credentials(server.id),
        Some(Credentials::Basic {
            username: "phil".into(),
            password: "hunter2".into()
        })
    );

    // Signing out again leaves nothing behind.
    let server = accounts
        .sign_in(server.id, SignIn::Anonymous)
        .await
        .unwrap();
    assert_eq!(server.auth, AuthKind::None);
    assert_eq!(server.username, None);
    assert_eq!(secrets.get(&url), Ok(None));
}

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("ntfy-shuo-{name}-{:016x}", fastrand::u64(..)));
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn message(id: i64, ntfy_id: &str, attachment: Option<Attachment>) -> StoredMessage {
    StoredMessage {
        id,
        server_id: 1,
        subscription_id: 1,
        topic: "photos".into(),
        ntfy_id: ntfy_id.into(),
        sequence_id: ntfy_id.into(),
        time: now(),
        received_at: now(),
        title: None,
        body: "a file".into(),
        markdown: false,
        priority: 3,
        tags: Vec::new(),
        click: None,
        icon: None,
        actions: Vec::new(),
        attachment,
        read: false,
        starred: false,
    }
}

fn attachment(url: String, name: &str, size: Option<u64>) -> Attachment {
    Attachment {
        name: name.into(),
        url,
        mime_type: None,
        size,
        expires: Some(now() + 3600),
    }
}

#[tokio::test]
async fn an_attachment_is_fetched_once_and_kept() {
    let files = Responder::start(|request| match request.path.as_str() {
        "/file/cat.png" => answer("200 OK", "image/png", b"not really a picture"),
        _ => answer("404 Not Found", "text/plain", b"gone"),
    })
    .await;
    let folder = folder("attachments");
    let attachments = Attachments::new(&folder, http_client().unwrap());

    let with_cat = message(
        7,
        "abcDEF123456",
        Some(attachment(
            format!("{}/file/cat.png", files.url()),
            "../cat.png",
            Some(20),
        )),
    );
    assert_eq!(attachments.downloaded(&with_cat), None);
    let path = attachments.download(&with_cat, Some(1024)).await.unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"not really a picture");
    // Inside the folder, whatever the publisher called the file.
    assert!(path.starts_with(&folder), "{}", path.display());
    assert_eq!(attachments.downloaded(&with_cat), Some(path.clone()));
    // Asked for as nobody.
    assert!(files.requests()[0].header("authorization").is_none());

    // Marked as something from the network, for the system to open with care.
    #[cfg(target_os = "macos")]
    {
        let mark = std::process::Command::new("xattr")
            .args(["-p", "com.apple.quarantine"])
            .arg(&path)
            .output()
            .unwrap();
        let mark = String::from_utf8_lossy(&mark.stdout);
        assert!(mark.starts_with("0081;"), "{mark:?}");
        assert!(mark.contains("Ntfy Shuo"), "{mark:?}");
    }
    #[cfg(windows)]
    {
        let mut zone = path.clone().into_os_string();
        zone.push(":Zone.Identifier");
        assert!(std::fs::read_to_string(zone).unwrap().contains("ZoneId=3"));
    }

    // There already: not fetched again.
    assert_eq!(
        attachments.download(&with_cat, None).await,
        Ok(path.clone())
    );
    assert_eq!(files.requests().len(), 1);

    // A new version of the message has an attachment of its own.
    let updated = message(
        7,
        "zyxWVU987654",
        Some(attachment(
            format!("{}/file/gone.png", files.url()),
            "cat.png",
            None,
        )),
    );
    assert_eq!(attachments.downloaded(&updated), None);
    assert_eq!(
        attachments.download(&updated, None).await,
        Err(AttachmentError::Expired)
    );
    attachments.remove_other_versions(&updated);
    assert!(!path.exists());

    assert_eq!(
        attachments.download(&message(8, "abc", None), None).await,
        Err(AttachmentError::Missing)
    );
    let expired = Attachment {
        expires: Some(now() - 1),
        ..attachment(format!("{}/file/cat.png", files.url()), "cat.png", None)
    };
    assert_eq!(
        attachments
            .download(&message(9, "abc", Some(expired)), None)
            .await,
        Err(AttachmentError::Expired)
    );
    let local = attachment("file:///etc/passwd".into(), "passwd", None);
    assert_eq!(
        attachments
            .download(&message(10, "abc", Some(local)), None)
            .await,
        Err(AttachmentError::InvalidAddress)
    );
    std::fs::remove_dir_all(&folder).unwrap();
}

#[tokio::test]
async fn an_attachment_the_server_does_not_hand_out_yet_is_asked_for_again() {
    let asked = AtomicUsize::new(0);
    let files = Responder::start(move |request| match request.path.as_str() {
        "/file/new.png" if asked.fetch_add(1, Ordering::Relaxed) >= 2 => {
            answer("200 OK", "image/png", b"a picture")
        }
        _ => answer("404 Not Found", "text/plain", b"not found"),
    })
    .await;
    let requests = |path: &str| {
        let requests = files.requests();
        requests.iter().filter(|one| one.path == path).count()
    };
    let folder = folder("attachments");
    let attachments = Attachments::new(&folder, http_client().unwrap());
    let at = |path: &str| attachment(format!("{}{path}", files.url()), "a.png", None);

    // The message was here before its file was.
    let arrived = message(1, "aaa", Some(at("/file/new.png")));
    let path = attachments.download_unasked(&arrived).await.unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"a picture");
    assert_eq!(requests("/file/new.png"), 3);

    // One that never turns up is given up on, sooner than a notification stops waiting for it.
    let gone = message(2, "aaa", Some(at("/file/gone.png")));
    let started = Instant::now();
    assert_eq!(
        attachments.download_unasked(&gone).await,
        Err(AttachmentError::Expired)
    );
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(requests("/file/gone.png"), 5);

    // Somewhere else on the web, what is missing is missing.
    let elsewhere = Attachment {
        expires: None,
        ..at("/elsewhere.png")
    };
    assert_eq!(
        attachments
            .download_unasked(&message(3, "aaa", Some(elsewhere)))
            .await,
        Err(AttachmentError::Expired)
    );
    assert_eq!(requests("/elsewhere.png"), 1);

    // Asked for by the user, the answer comes right away.
    assert_eq!(
        attachments.download(&gone, None).await,
        Err(AttachmentError::Expired)
    );
    assert_eq!(requests("/file/gone.png"), 6);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[tokio::test]
async fn an_attachment_over_the_limit_is_not_kept() {
    let files = Responder::start(|request| match request.path.as_str() {
        // Says nothing about its size, and goes on for longer than allowed.
        "/unannounced" => {
            let mut answer = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_vec();
            answer.extend(std::iter::repeat_n(b'x', 5000));
            answer
        }
        _ => answer("200 OK", "application/octet-stream", &[b'x'; 5000]),
    })
    .await;
    let folder = folder("attachments");
    let attachments = Attachments::new(&folder, http_client().unwrap());
    let limit = Some(1000);

    // The message says how large the file is: it is not even asked for.
    let announced = message(
        1,
        "aaa",
        Some(attachment(
            format!("{}/sized", files.url()),
            "a.bin",
            Some(5000),
        )),
    );
    assert_eq!(
        attachments.download(&announced, limit).await,
        Err(AttachmentError::TooLarge(1000))
    );
    assert!(files.requests().is_empty());

    // The message says nothing, or less than the truth: the server's word and then the bytes
    // themselves are counted.
    for (id, path, size) in [
        (2, "sized", None),
        (3, "sized", Some(10)),
        (4, "unannounced", None),
    ] {
        let message = message(
            id,
            "aaa",
            Some(attachment(format!("{}/{path}", files.url()), "a.bin", size)),
        );
        assert_eq!(
            attachments.download(&message, limit).await,
            Err(AttachmentError::TooLarge(1000)),
            "{path} {size:?}"
        );
        assert_eq!(attachments.downloaded(&message), None);
    }
    // Nothing half-fetched is left lying around.
    let left: Vec<_> = walk(&folder)
        .into_iter()
        .filter(|path| path.is_file())
        .collect();
    assert!(left.is_empty(), "{left:?}");

    // Asked for by the user, there is no limit.
    let wanted = message(
        5,
        "aaa",
        Some(attachment(
            format!("{}/sized", files.url()),
            "a.bin",
            Some(5000),
        )),
    );
    let path = attachments.download(&wanted, None).await.unwrap();
    assert_eq!(std::fs::metadata(&path).unwrap().len(), 5000);

    // What belongs to messages that are gone is swept away, and nothing else.
    std::fs::create_dir_all(folder.join("not-a-message")).unwrap();
    attachments.sweep(|message_id| message_id != 5);
    assert!(!path.exists());
    assert!(folder.join("not-a-message").exists());
    attachments.remove(5);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[tokio::test]
async fn a_picture_is_fetched_for_the_window_to_show() {
    let web = Responder::start(|request| match request.path.as_str() {
        "/icon.png" => answer("200 OK", "image/png", b"a picture"),
        "/untyped" => b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\na picture".to_vec(),
        "/page" => answer("200 OK", "text/html; charset=utf-8", b"<h1>Sign in</h1>"),
        "/huge" => {
            let mut answer = b"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\n\r\n".to_vec();
            answer.extend(std::iter::repeat_n(b'x', IMAGE_LIMIT as usize + 1));
            answer
        }
        "/announced" => format!(
            "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\n\r\n",
            IMAGE_LIMIT + 1
        )
        .into_bytes(),
        _ => answer("404 Not Found", "text/plain", b"gone"),
    })
    .await;
    let http = http_client().unwrap();
    let at = |path: &str| format!("{}{path}", web.url());

    assert_eq!(
        fetch_image(&http, &at("/icon.png")).await.unwrap(),
        b"a picture"
    );
    assert_eq!(
        fetch_image(&http, &at("/untyped")).await.unwrap(),
        b"a picture"
    );
    // Asked for as nobody.
    assert!(web
        .requests()
        .iter()
        .all(|request| request.header("authorization").is_none()
            && request.header("cookie").is_none()));

    assert_eq!(
        fetch_image(&http, &at("/page")).await,
        Err(AttachmentError::NotAnImage)
    );
    for too_large in ["/huge", "/announced"] {
        assert_eq!(
            fetch_image(&http, &at(too_large)).await,
            Err(AttachmentError::TooLarge(IMAGE_LIMIT)),
            "{too_large}"
        );
    }
    assert_eq!(
        fetch_image(&http, &at("/missing")).await,
        Err(AttachmentError::Expired)
    );
    for refused in [
        "file:///etc/passwd",
        "data:image/png;base64,AAAA",
        "ntfyshuo://x",
        "",
    ] {
        assert_eq!(
            fetch_image(&http, refused).await,
            Err(AttachmentError::InvalidAddress),
            "{refused:?}"
        );
    }
}

fn walk(folder: &std::path::Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(walk(&path));
        }
        found.push(path);
    }
    found
}

#[tokio::test]
async fn a_button_sends_the_request_the_message_describes() {
    let api = Responder::start(|request| match request.path.as_str() {
        "/open" => answer("204 No Content", "text/plain", b""),
        _ => answer("500 Internal Server Error", "text/plain", b"no"),
    })
    .await;
    let http = http_client().unwrap();
    let headers = BTreeMap::from([
        ("X-Door".to_owned(), "garage".to_owned()),
        ("Not a header".to_owned(), "left out".to_owned()),
    ]);

    let status = send_http(
        &http,
        &format!("{}/open", api.url()),
        "put",
        &headers,
        Some("{\"open\":true}"),
    )
    .await;
    assert_eq!(status, Ok(204));
    let request = &api.requests()[0];
    assert_eq!(request.method, "PUT");
    assert_eq!(request.header("x-door"), Some("garage"));
    assert_eq!(request.body, "{\"open\":true}");
    // Nothing of the app's own goes along.
    assert_eq!(request.header("authorization"), None);

    let none = BTreeMap::new();
    assert_eq!(
        send_http(&http, &format!("{}/broken", api.url()), "POST", &none, None).await,
        Err(ActionError::Refused(500))
    );
    assert!(matches!(
        send_http(&http, &dead_url().await, "POST", &none, None).await,
        Err(ActionError::Unreachable(_))
    ));
}
