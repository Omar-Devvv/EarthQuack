//! Polling loop. Runs on Tauri's async runtime for the life of the app.
//!
//! Every minute it asks USGS for the selected feed (USGS regenerates the
//! summary feeds once a minute, so polling faster gains nothing). When the
//! feed is new, it is validated, diffed against the previous copy so the UI
//! knows which quakes just appeared, and pushed to the webview as an event.
//! Failures back off: 1, 2, 4, 8 minutes, capped at 10.

use crate::feed::{self, Feed, FeedError, Fetched, Quake};
use serde::Serialize;
use std::collections::HashSet;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};
use tokio::sync::Notify;

const POLL_EVERY: Duration = Duration::from_secs(60);
const MAX_BACKOFF: Duration = Duration::from_secs(600);

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub feed: Feed,
    /// When USGS generated this copy of the feed.
    pub generated: i64,
    pub quakes: Vec<Quake>,
    /// Ids that were not in the previous copy of the same feed. Empty on the
    /// first load and after switching feeds, so only real arrivals animate.
    pub new_ids: Vec<String>,
}

#[derive(Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Loading,
    Live,
    Error,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub feed: Feed,
    pub phase: Phase,
    pub message: Option<String>,
    /// Last successful contact with USGS, changed or not.
    pub checked_at: Option<i64>,
    pub next_check_at: Option<i64>,
}

struct Shared {
    feed: Feed,
    snapshot: Option<Snapshot>,
    status: Status,
}

pub struct Poller {
    shared: Mutex<Shared>,
    wake: Notify,
}

impl Poller {
    pub fn new(feed: Feed) -> Self {
        Poller {
            shared: Mutex::new(Shared {
                feed,
                snapshot: None,
                status: Status { feed, phase: Phase::Loading, message: None, checked_at: None, next_check_at: None },
            }),
            wake: Notify::new(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Shared> {
        // A panic while holding the lock can't leave this data half-written in
        // a way that matters, so recover instead of poisoning the app.
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn current(&self) -> (Option<Snapshot>, Status) {
        let shared = self.lock();
        let snapshot = shared.snapshot.clone().map(|mut s| {
            s.new_ids.clear();
            s
        });
        (snapshot, shared.status.clone())
    }

    pub fn set_feed(&self, app: &AppHandle, feed: Feed) {
        let status = {
            let mut shared = self.lock();
            if shared.feed == feed {
                return;
            }
            shared.feed = feed;
            shared.snapshot = None;
            shared.status = Status { feed, phase: Phase::Loading, message: None, checked_at: None, next_check_at: None };
            shared.status.clone()
        };
        let _ = app.emit("feed-status", &status);
        self.wake.notify_one();
    }

    pub fn refresh(&self) {
        self.wake.notify_one();
    }

    /// True if `id` is in the copy of the feed the user is looking at. Used to
    /// refuse opening pages for ids the UI never showed.
    pub fn knows(&self, id: &str) -> bool {
        self.lock().snapshot.as_ref().is_some_and(|s| s.quakes.iter().any(|q| q.id == id))
    }

    pub async fn run(&self, app: AppHandle) {
        let client = feed::http_client();
        let mut source = Source::new();
        let mut last_feed: Option<Feed> = None;
        let mut last_modified: Option<String> = None;
        let mut known: HashSet<String> = HashSet::new();
        let mut failures: u32 = 0;

        loop {
            let feed = self.lock().feed;
            if last_feed != Some(feed) {
                last_feed = Some(feed);
                last_modified = None;
                known.clear();
                failures = 0;
            }

            let result = source.fetch(&client, feed, last_modified.as_deref()).await;
            let now = now_ms();

            // The user may have switched feeds while we were waiting on the
            // network; that reply belongs to a feed nobody is looking at.
            if self.lock().feed != feed {
                continue;
            }

            let outcome = match result {
                Ok(Fetched::NotModified) => Ok(None),
                Ok(Fetched::Body { bytes, last_modified: stamp }) => match feed::parse(&bytes, now) {
                    Ok(parsed) => {
                        last_modified = stamp;
                        Ok(Some(parsed))
                    }
                    Err(e) => Err(e),
                },
                Err(e) => Err(e),
            };

            let mut error_message = None;
            let delay = match outcome {
                Ok(parsed) => {
                    failures = 0;
                    if let Some(parsed) = parsed {
                        let first = known.is_empty();
                        let new_ids: Vec<String> = if first {
                            Vec::new()
                        } else {
                            parsed.quakes.iter().filter(|q| !known.contains(&q.id)).map(|q| q.id.clone()).collect()
                        };
                        known = parsed.quakes.iter().map(|q| q.id.clone()).collect();
                        let snapshot = Snapshot { feed, generated: parsed.generated, quakes: parsed.quakes, new_ids };
                        let _ = app.emit("quakes", &snapshot);
                        self.lock().snapshot = Some(snapshot);
                    }
                    source.interval()
                }
                Err(error) => {
                    failures += 1;
                    error_message = Some(error.to_string());
                    backoff(failures)
                }
            };

            let status = {
                let mut shared = self.lock();
                let next = now + delay.as_millis() as i64;
                shared.status = if failures == 0 {
                    Status { feed, phase: Phase::Live, message: None, checked_at: Some(now), next_check_at: Some(next) }
                } else {
                    Status {
                        feed,
                        phase: Phase::Error,
                        message: error_message,
                        checked_at: shared.status.checked_at,
                        next_check_at: Some(next),
                    }
                };
                shared.status.clone()
            };
            let _ = app.emit("feed-status", &status);

            tokio::select! {
                _ = tokio::time::sleep(delay) => {}
                _ = self.wake.notified() => {}
            }
        }
    }
}

fn backoff(failures: u32) -> Duration {
    let factor = 1u32 << failures.saturating_sub(1).min(4);
    (POLL_EVERY * factor).min(MAX_BACKOFF)
}

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// Where feed bytes come from. Release builds: always the network. Debug
/// builds can read saved feeds from disk instead (`EARTHQUACK_FIXTURES=dir`),
/// which is how the UI is developed and tested offline.
struct Source {
    #[cfg(debug_assertions)]
    fixtures: Option<fixture::Fixtures>,
}

impl Source {
    fn new() -> Self {
        Source {
            #[cfg(debug_assertions)]
            fixtures: fixture::Fixtures::from_env(),
        }
    }

    fn interval(&self) -> Duration {
        #[cfg(debug_assertions)]
        if self.fixtures.is_some() {
            return Duration::from_secs(8);
        }
        POLL_EVERY
    }

    async fn fetch(
        &mut self,
        client: &reqwest::Client,
        feed: Feed,
        last_modified: Option<&str>,
    ) -> Result<Fetched, FeedError> {
        #[cfg(debug_assertions)]
        if let Some(fixtures) = self.fixtures.as_mut() {
            return fixtures.read(feed);
        }
        feed::fetch(client, feed, last_modified).await
    }
}

#[cfg(debug_assertions)]
mod fixture {
    use super::*;
    use std::path::PathBuf;

    /// Serves `<dir>/<feed file>`; falls back to the day feed. To exercise the
    /// "new quake" ripple, the first read holds back the three newest records
    /// and the next read releases them.
    pub struct Fixtures {
        dir: PathBuf,
        reads: u32,
    }

    impl Fixtures {
        pub fn from_env() -> Option<Self> {
            std::env::var_os("EARTHQUACK_FIXTURES").map(|d| Fixtures { dir: PathBuf::from(d), reads: 0 })
        }

        pub fn read(&mut self, feed: Feed) -> Result<Fetched, FeedError> {
            let path = self.dir.join(feed.file_name());
            let path = if path.exists() { path } else { self.dir.join(Feed::Day.file_name()) };
            let bytes = std::fs::read(path).map_err(|_| FeedError::Unreachable)?;
            self.reads += 1;
            if self.reads != 1 {
                return Ok(Fetched::Body { bytes, last_modified: None });
            }
            let mut doc: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| FeedError::Unreadable)?;
            if let Some(features) = doc.get_mut("features").and_then(|f| f.as_array_mut()) {
                features.sort_by_key(|f| std::cmp::Reverse(f["properties"]["time"].as_i64().unwrap_or(0)));
                features.drain(..features.len().min(3));
            }
            Ok(Fetched::Body { bytes: serde_json::to_vec(&doc).unwrap_or(bytes), last_modified: None })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_then_caps() {
        assert_eq!(backoff(1), Duration::from_secs(60));
        assert_eq!(backoff(2), Duration::from_secs(120));
        assert_eq!(backoff(3), Duration::from_secs(240));
        assert_eq!(backoff(4), Duration::from_secs(480));
        assert_eq!(backoff(5), Duration::from_secs(600));
        assert_eq!(backoff(50), Duration::from_secs(600));
    }
}
