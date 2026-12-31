//! The files that come with messages, fetched and kept in a folder of the app's own.
//!
//! A message's attachment stays on the server until it is fetched, and the server deletes it
//! after a few hours. Small ones are therefore fetched as the message arrives; the history then
//! has them for as long as it has the message.
//!
//! A file is requested as nobody. Its address is all a server asks for, and it may just as well
//! point to some other server, which is no place to send the sign-in details to.
//!
//! The pictures that messages point to (an icon, an image in Markdown) are fetched here too, for
//! the window to show: it is then never the window itself that goes out to an address a
//! publisher chose.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::client::ClientError;
use crate::engine::unix_now;
use crate::store::StoredMessage;

/// Attachments up to this size are fetched without being asked for, in bytes.
pub const AUTO_DOWNLOAD_LIMIT: u64 = 5 * 1024 * 1024;

/// The largest picture fetched for the window to show, in bytes.
pub const IMAGE_LIMIT: u64 = 10 * 1024 * 1024;

/// How long to wait before each further attempt at an attachment that its server does not seem to
/// have yet. Together less than a notification waits for its picture.
const NOT_THERE_YET: [Duration; 4] = [
    Duration::from_millis(100),
    Duration::from_millis(300),
    Duration::from_secs(1),
    Duration::from_secs(2),
];

/// How long a download may go without a single byte arriving.
const IDLE_TIMEOUT: Duration = Duration::from_secs(30);

/// The longest file name kept, in characters. Long enough for any real name, short enough for
/// every file system.
const MAX_NAME_CHARS: usize = 120;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AttachmentError {
    #[error("the message has no attachment")]
    Missing,
    #[error("the attachment's address cannot be fetched")]
    InvalidAddress,
    #[error("the server no longer has the attachment")]
    Expired,
    #[error("the file is larger than {0} bytes")]
    TooLarge(u64),
    #[error("the address does not lead to a picture")]
    NotAnImage,
    #[error("the server answered {0}")]
    Refused(u16),
    #[error("{0}")]
    Unreachable(String),
    #[error("the file could not be written: {0}")]
    Storage(String),
}

/// The folder of downloaded attachments.
#[derive(Debug, Clone)]
pub struct Attachments {
    folder: PathBuf,
    http: reqwest::Client,
}

impl Attachments {
    pub fn new(folder: impl Into<PathBuf>, http: reqwest::Client) -> Self {
        Self {
            folder: folder.into(),
            http,
        }
    }

    /// Where a message's attachment is kept once fetched. The publication's own id is part of
    /// the path, so that the file of a version since replaced is never taken for the current one.
    fn path(&self, message: &StoredMessage) -> Option<PathBuf> {
        let attachment = message.attachment.as_ref()?;
        Some(
            self.folder
                .join(message.id.to_string())
                .join(safe_file_name(&message.ntfy_id))
                .join(safe_file_name(&attachment.name)),
        )
    }

    /// The file of a message's attachment, if it has been fetched.
    pub fn downloaded(&self, message: &StoredMessage) -> Option<PathBuf> {
        self.path(message).filter(|path| path.is_file())
    }

    /// Whether an attachment is small enough, as far as the server says, to fetch unasked.
    pub fn fetches_unasked(message: &StoredMessage) -> bool {
        message.attachment.as_ref().is_some_and(|attachment| {
            attachment
                .size
                .is_none_or(|size| size <= AUTO_DOWNLOAD_LIMIT)
                && attachment
                    .expires
                    .is_none_or(|expires| expires <= 0 || expires > unix_now())
        })
    }

    /// Fetches a message's attachment, unless it is there already, and gives up on one larger
    /// than `limit` bytes.
    pub async fn download(
        &self,
        message: &StoredMessage,
        limit: Option<u64>,
    ) -> Result<PathBuf, AttachmentError> {
        let attachment = message
            .attachment
            .as_ref()
            .ok_or(AttachmentError::Missing)?;
        let path = self.path(message).ok_or(AttachmentError::Missing)?;
        if path.is_file() {
            return Ok(path);
        }
        if attachment
            .expires
            .is_some_and(|expires| expires > 0 && expires <= unix_now())
        {
            return Err(AttachmentError::Expired);
        }
        let too_large = |size: u64| limit.filter(|limit| size > *limit);
        if let Some(limit) = attachment.size.and_then(too_large) {
            return Err(AttachmentError::TooLarge(limit));
        }
        let mut response = request(&self.http, &attachment.url, limit).await?;

        let storage = |error: std::io::Error| AttachmentError::Storage(error.to_string());
        let folder = path.parent().ok_or(AttachmentError::Missing)?;
        fs::create_dir_all(folder).map_err(storage)?;
        // Written under a name of its own first, so that a download cut short never passes for
        // the file, and two downloads of one file do not write into each other.
        let partial = folder.join(format!(".download-{:016x}", fastrand::u64(..)));
        let written = async {
            let mut file = fs::File::create(&partial).map_err(storage)?;
            let mut size = 0u64;
            loop {
                let Some(chunk) = next_chunk(&mut response).await? else {
                    break;
                };
                size += chunk.as_ref().len() as u64;
                // A server may send more than it announced, or announce nothing.
                if let Some(limit) = too_large(size) {
                    return Err(AttachmentError::TooLarge(limit));
                }
                file.write_all(chunk.as_ref()).map_err(storage)?;
            }
            file.flush().map_err(storage)
        }
        .await;
        let moved = written.and_then(|()| {
            // Marked before it gets its name, so that the file is never there unmarked.
            mark_as_downloaded(&partial);
            fs::rename(&partial, &path).map_err(storage)
        });
        match moved {
            Ok(()) => Ok(path),
            Err(error) => {
                let _ = fs::remove_file(&partial);
                Err(error)
            }
        }
    }

    /// Fetches the attachment of a message that just arrived, without having been asked to, and
    /// gives up on one larger than [`AUTO_DOWNLOAD_LIMIT`].
    ///
    /// A ntfy server passes a message on before it hands out the file that came with it. Whoever
    /// asks right away is told that there is no such file, the same as for one that is long gone,
    /// and so this asks again for a moment before it believes that.
    pub async fn download_unasked(
        &self,
        message: &StoredMessage,
    ) -> Result<PathBuf, AttachmentError> {
        let limit = Some(AUTO_DOWNLOAD_LIMIT);
        let mut fetched = self.download(message, limit).await;
        for wait in NOT_THERE_YET {
            if fetched != Err(AttachmentError::Expired) || !kept_by_the_server(message) {
                break;
            }
            tokio::time::sleep(wait).await;
            fetched = self.download(message, limit).await;
        }
        fetched
    }

    /// Removes what was fetched for a message.
    pub fn remove(&self, message_id: i64) {
        remove_folder(&self.folder.join(message_id.to_string()));
    }

    /// Removes what was fetched for a version of a message that has since been replaced.
    pub fn remove_other_versions(&self, message: &StoredMessage) {
        let current = safe_file_name(&message.ntfy_id);
        for version in folders_in(&self.folder.join(message.id.to_string())) {
            if version.file_name().is_some_and(|name| *name != *current) {
                remove_folder(&version);
            }
        }
    }

    /// Removes what was fetched for messages the history no longer has. `kept` says whether it
    /// still has the message with a given number.
    pub fn sweep(&self, kept: impl Fn(i64) -> bool) {
        for folder in folders_in(&self.folder) {
            let message_id = folder
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| name.parse::<i64>().ok());
            // What is not a message's folder was not put here by this code: it stays.
            if message_id.is_some_and(|message_id| !kept(message_id)) {
                remove_folder(&folder);
            }
        }
    }
}

/// Whether a message's attachment should still be on the ntfy server it was sent through. Only
/// such a file comes with a time it is kept until; one that is merely pointed to does not.
fn kept_by_the_server(message: &StoredMessage) -> bool {
    message
        .attachment
        .as_ref()
        .and_then(|attachment| attachment.expires)
        .is_some_and(|expires| expires > unix_now())
}

fn unreachable(error: reqwest::Error) -> AttachmentError {
    AttachmentError::Unreachable(ClientError::describe(error))
}

/// Asks for what is at an address, as nobody, and returns the answer once it is known to be a
/// success that announces no more than `limit` bytes.
async fn request(
    http: &reqwest::Client,
    url: &str,
    limit: Option<u64>,
) -> Result<reqwest::Response, AttachmentError> {
    let url = reqwest::Url::parse(url)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https") && url.host_str().is_some())
        .ok_or(AttachmentError::InvalidAddress)?;
    let response = tokio::time::timeout(IDLE_TIMEOUT, http.get(url).send())
        .await
        .map_err(|_| AttachmentError::Unreachable("no answer in time".into()))?
        .map_err(unreachable)?;
    match response.status().as_u16() {
        200..=299 => {}
        // How a server says that it has deleted a file.
        404 | 410 => return Err(AttachmentError::Expired),
        status => return Err(AttachmentError::Refused(status)),
    }
    match (response.content_length(), limit) {
        (Some(size), Some(limit)) if size > limit => Err(AttachmentError::TooLarge(limit)),
        _ => Ok(response),
    }
}

async fn next_chunk(
    response: &mut reqwest::Response,
) -> Result<Option<impl AsRef<[u8]>>, AttachmentError> {
    tokio::time::timeout(IDLE_TIMEOUT, response.chunk())
        .await
        .map_err(|_| AttachmentError::Unreachable("the download stalled".into()))?
        .map_err(unreachable)
}

/// Fetches a picture a message points to, for the window to show. Nothing is kept: the window
/// asks again when it needs the picture again.
pub async fn fetch_image(http: &reqwest::Client, url: &str) -> Result<Vec<u8>, AttachmentError> {
    let mut response = request(http, url, Some(IMAGE_LIMIT)).await?;
    // A server that says what it sends must say that it is a picture. One that says nothing is
    // taken at its word: the window shows the bytes as a picture or not at all.
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_ascii_lowercase);
    if content_type.is_some_and(|content_type| !content_type.trim().starts_with("image/")) {
        return Err(AttachmentError::NotAnImage);
    }
    let mut image = Vec::new();
    while let Some(chunk) = next_chunk(&mut response).await? {
        if (image.len() + chunk.as_ref().len()) as u64 > IMAGE_LIMIT {
            return Err(AttachmentError::TooLarge(IMAGE_LIMIT));
        }
        image.extend_from_slice(chunk.as_ref());
    }
    Ok(image)
}

/// Tells the system that a file came from the network, as a browser does for what it downloads.
/// The system then treats it with the same care when it is opened: macOS checks an app or a
/// script before running it, Windows warns before running a program and Office opens a document
/// in its protected view. Failing to is not worth failing the download for.
#[cfg(target_os = "macos")]
fn mark_as_downloaded(path: &Path) {
    use std::ffi::{c_char, c_int, c_void, CString};
    use std::os::unix::ffi::OsStrExt;

    extern "C" {
        fn setxattr(
            path: *const c_char,
            name: *const c_char,
            value: *const c_void,
            size: usize,
            position: u32,
            options: c_int,
        ) -> c_int;
    }

    // Flags, the time in hex, and who downloaded it. 0081 is what a browser's downloads carry:
    // quarantined, and not yet looked at by the user.
    let value = format!("0081;{:08x};Ntfy Shuo;", unix_now());
    let Ok(path) = CString::new(path.as_os_str().as_bytes()) else {
        return;
    };
    // SAFETY: `path` and the name are zero-ended strings and `value` is `value.len()` bytes
    // long; all of them outlive the call.
    let result = unsafe {
        setxattr(
            path.as_ptr(),
            c"com.apple.quarantine".as_ptr(),
            value.as_ptr().cast(),
            value.len(),
            0,
            0,
        )
    };
    if result != 0 {
        log::warn!(
            "an attachment could not be marked as downloaded: {}",
            std::io::Error::last_os_error()
        );
    }
}

/// On Windows the mark is a second stream of the file, which says what zone it came from: 3 is
/// the internet.
#[cfg(windows)]
fn mark_as_downloaded(path: &Path) {
    let mut zone = path.as_os_str().to_owned();
    zone.push(":Zone.Identifier");
    if let Err(error) = fs::write(&zone, "[ZoneTransfer]\r\nZoneId=3\r\n") {
        log::warn!("an attachment could not be marked as downloaded: {error}");
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn mark_as_downloaded(_path: &Path) {}

fn folders_in(folder: &Path) -> Vec<PathBuf> {
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect()
}

fn remove_folder(folder: &Path) {
    match fs::remove_dir_all(folder) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => log::warn!("{} could not be removed: {error}", folder.display()),
    }
}

/// A name a publisher gave, made safe to use as a file's name on any system: no path, nothing a
/// file system refuses, nothing hidden.
pub fn safe_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|character| match character {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            character if character.is_control() => '_',
            character => character,
        })
        .collect();
    // Windows drops trailing dots and spaces; a leading dot hides the file elsewhere.
    let trimmed = cleaned
        .trim()
        .trim_start_matches('.')
        .trim_end_matches(['.', ' ']);
    let mut safe: String = trimmed.chars().take(MAX_NAME_CHARS).collect();
    if trimmed.chars().count() > MAX_NAME_CHARS {
        // Keeps the extension, which says what opens the file.
        if let Some((_, extension)) = trimmed.rsplit_once('.') {
            if extension.chars().count() <= 10 {
                let stem: String = safe
                    .chars()
                    .take(MAX_NAME_CHARS - extension.chars().count() - 1)
                    .collect();
                safe = format!("{stem}.{extension}");
            }
        }
    }
    let stem = safe
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.ends_with(|last: char| last.is_ascii_digit()));
    if safe.is_empty() {
        "attachment".to_owned()
    } else if reserved {
        format!("_{safe}")
    } else {
        safe
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_become_safe_file_names() {
        for (given, safe) in [
            ("photo.jpg", "photo.jpg"),
            ("年度報告 2026.pdf", "年度報告 2026.pdf"),
            ("../../etc/passwd", "_.._etc_passwd"),
            (
                "C:\\Windows\\system32\\evil.exe",
                "C__Windows_system32_evil.exe",
            ),
            (".bashrc", "bashrc"),
            ("report.pdf. ", "report.pdf"),
            ("a\nb\tc.txt", "a_b_c.txt"),
            ("what?*.txt", "what__.txt"),
            ("con.txt", "_con.txt"),
            ("LPT1", "_LPT1"),
            ("console.log", "console.log"),
            ("", "attachment"),
            ("...", "attachment"),
        ] {
            assert_eq!(safe_file_name(given), safe, "{given:?}");
        }
        let long = format!("{}.tar.gz", "x".repeat(300));
        let safe = safe_file_name(&long);
        assert_eq!(safe.chars().count(), MAX_NAME_CHARS);
        assert!(safe.ends_with(".gz"));
    }
}
