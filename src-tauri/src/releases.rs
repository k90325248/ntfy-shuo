//! The versions that have been published (docs/requirements.md §3.9, §4.2): what the settings list
//! under "about", read from the project's releases on GitHub. The request says nothing about this
//! computer or its user beyond what any request does.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::backend::AppState;
use crate::error::CommandResult;

/// Where GitHub lists the project's releases, newest first.
const RELEASES: &str = "https://api.github.com/repos/k90325248/ntfy-shuo/releases?per_page=50";

/// How long a list is good for. GitHub answers sixty such requests an hour for one address, and
/// releases are rare.
const KEEP_FOR: Duration = Duration::from_secs(6 * 60 * 60);

const TIMEOUT: Duration = Duration::from_secs(20);

/// More than any list of releases comes to: an answer longer than this is not one.
const SIZE_LIMIT: usize = 4 * 1024 * 1024;

/// One published version, as the pages show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    /// Its tag without the `v`.
    pub version: String,
    /// What the release is called.
    pub title: String,
    /// What the release says about itself, in Markdown.
    pub notes: String,
    /// When it was published, as GitHub writes it (ISO 8601).
    pub published_at: Option<String>,
}

/// The published versions, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseHistory {
    pub releases: Vec<Release>,
    /// When GitHub last answered, in Unix seconds.
    pub fetched_at: Option<i64>,
    /// Why GitHub could not be read just now, in the program's own words. The list is then the one
    /// read before, if there is one.
    pub failure: Option<String>,
}

struct Read {
    releases: Vec<Release>,
    at: Instant,
    fetched_at: i64,
}

/// The last list GitHub gave. Whoever holds it is reading: one request at a time, and whoever
/// waited finds the answer there.
#[derive(Default)]
pub struct Releases(tokio::sync::Mutex<Option<Read>>);

/// A release as GitHub lists it.
#[derive(Deserialize)]
struct Published {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    published_at: Option<String>,
}

/// The three numbers of a version tag such as `v0.1.2`. Anything else is not a version of the app.
fn version_of(tag: &str) -> Option<[u64; 3]> {
    let mut numbers = tag.strip_prefix('v')?.split('.').map(str::parse::<u64>);
    let version = [
        numbers.next()?.ok()?,
        numbers.next()?.ok()?,
        numbers.next()?.ok()?,
    ];
    numbers.next().is_none().then_some(version)
}

/// What GitHub's answer lists, newest first. A draft is not published, and a release marked as a
/// pre-release is one that was taken back (docs/release.md): neither is listed.
fn releases_from(answer: &[u8]) -> Result<Vec<Release>, serde_json::Error> {
    let published: Vec<Published> = serde_json::from_slice(answer)?;
    let mut releases: Vec<([u64; 3], Release)> = published
        .into_iter()
        .filter(|release| !release.draft && !release.prerelease)
        .filter_map(|release| {
            let version = version_of(&release.tag_name)?;
            let [major, minor, patch] = version;
            let listed = Release {
                version: format!("{major}.{minor}.{patch}"),
                title: release.name.unwrap_or_default().trim().to_owned(),
                notes: release.body.unwrap_or_default().trim().to_owned(),
                published_at: release.published_at,
            };
            Some((version, listed))
        })
        .collect();
    releases.sort_by(|(left, _), (right, _)| right.cmp(left));
    releases.dedup_by(|(left, _), (right, _)| left == right);
    Ok(releases.into_iter().map(|(_, release)| release).collect())
}

async fn fetch(http: &reqwest::Client) -> Result<Vec<Release>, String> {
    let mut response = http
        .get(RELEASES)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .timeout(TIMEOUT)
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if !response.status().is_success() {
        return Err(format!("GitHub answered {}", response.status()));
    }
    let mut answer = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|error| error.to_string())? {
        if answer.len() + chunk.len() > SIZE_LIMIT {
            return Err("GitHub's answer is too long".to_owned());
        }
        answer.extend_from_slice(&chunk);
    }
    releases_from(&answer)
        .map_err(|error| format!("GitHub's answer is not a list of releases: {error}"))
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
        })
}

pub fn start(app: &AppHandle) {
    app.manage(Releases::default());
}

/// The published versions. A list read within the last six hours is given again, unless `refresh`
/// asks GitHub anew. A read that fails says so in the answer, not by failing.
#[tauri::command]
pub async fn release_history(app: AppHandle, refresh: bool) -> CommandResult<ReleaseHistory> {
    let http = app.state::<AppState>().backend()?.http.clone();
    let releases = app.state::<Releases>();
    let mut read = releases.0.lock().await;
    let known = |read: &Option<Read>, failure: Option<String>| ReleaseHistory {
        releases: read
            .as_ref()
            .map(|read| read.releases.clone())
            .unwrap_or_default(),
        fetched_at: read.as_ref().map(|read| read.fetched_at),
        failure,
    };
    if !refresh
        && read
            .as_ref()
            .is_some_and(|read| read.at.elapsed() < KEEP_FOR)
    {
        return Ok(known(&read, None));
    }
    match fetch(&http).await {
        Ok(list) => {
            log::info!("GitHub lists {} published versions", list.len());
            *read = Some(Read {
                releases: list,
                at: Instant::now(),
                fetched_at: unix_now(),
            });
            Ok(known(&read, None))
        }
        Err(error) => {
            log::warn!("the published versions could not be read: {error}");
            Ok(known(&read, Some(error)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_published_versions_are_listed_newest_first() {
        let answer = serde_json::json!([
            { "tag_name": "v0.0.9", "name": "Nine", "body": "ninth", "published_at": "2026-01-09T00:00:00Z" },
            { "tag_name": "v0.1.0", "name": " Ntfy Shuo 0.1.0 (preview) ", "body": "\nfirst\n",
              "draft": false, "prerelease": false, "published_at": "2026-02-01T00:00:00Z" },
            { "tag_name": "v0.0.10", "name": null, "body": null, "published_at": null },
            { "tag_name": "v0.2.0", "name": "Draft", "draft": true },
            { "tag_name": "v0.1.1", "name": "Taken back", "prerelease": true },
            { "tag_name": "nightly", "name": "Not a version" },
            { "tag_name": "v1.0", "name": "Two numbers" },
            { "tag_name": "v1.0.0-rc.1", "name": "Not a plain version" },
        ]);
        let releases = releases_from(answer.to_string().as_bytes()).unwrap();
        assert_eq!(
            releases,
            [
                Release {
                    version: "0.1.0".to_owned(),
                    title: "Ntfy Shuo 0.1.0 (preview)".to_owned(),
                    notes: "first".to_owned(),
                    published_at: Some("2026-02-01T00:00:00Z".to_owned()),
                },
                Release {
                    version: "0.0.10".to_owned(),
                    title: String::new(),
                    notes: String::new(),
                    published_at: None,
                },
                Release {
                    version: "0.0.9".to_owned(),
                    title: "Nine".to_owned(),
                    notes: "ninth".to_owned(),
                    published_at: Some("2026-01-09T00:00:00Z".to_owned()),
                },
            ]
        );
    }

    #[test]
    fn an_answer_that_is_not_a_list_is_refused() {
        assert!(releases_from(br#"{"message":"API rate limit exceeded"}"#).is_err());
        assert!(releases_from(b"<html>").is_err());
    }

    /// The pages read these names (app/types/backend.ts).
    #[test]
    fn the_history_is_spelled_as_the_pages_read_it() {
        let history = ReleaseHistory {
            releases: vec![Release {
                version: "0.1.0".to_owned(),
                title: "Ntfy Shuo 0.1.0".to_owned(),
                notes: "notes".to_owned(),
                published_at: Some("2026-02-01T00:00:00Z".to_owned()),
            }],
            fetched_at: Some(1_800_000_000),
            failure: None,
        };
        assert_eq!(
            serde_json::json!(history),
            serde_json::json!({
                "releases": [{
                    "version": "0.1.0",
                    "title": "Ntfy Shuo 0.1.0",
                    "notes": "notes",
                    "publishedAt": "2026-02-01T00:00:00Z",
                }],
                "fetchedAt": 1_800_000_000,
                "failure": null,
            })
        );
    }
}
