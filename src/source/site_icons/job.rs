//! One website's turn in the queue, on the app's runtime: read what the
//! cache holds, and, when the record is missing or due and the window may
//! download, look for the icon, make its picture and save both. Each slow
//! step (the cache's files, a decode) runs on a thread for slow work, so
//! the window's thread never waits on a disk or a decoder.
//!
//! A website keeps its place in the queue until everything its turn
//! started has ended, a decode that ran past its time included: the thread
//! can't be stopped, and giving the place up early would let stuck decodes
//! pile up past the queue's limit.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use alfonso_core::site_icons::body::Format;
use alfonso_core::site_icons::find::{self, Found, Request, Response};
use alfonso_core::site_icons::record::{Outcome, Record};

use super::{cache, client, picture};

/// The longest a decode may take before its icon is given up.
const DECODE_LIMIT: Duration = Duration::from_secs(5);

type Fetch = Arc<
    dyn Fn(Request) -> Pin<Box<dyn Future<Output = Result<Response, String>> + Send>> + Send + Sync,
>;
type ReadCache = Arc<dyn Fn(&Path, &str) -> cache::Saved + Send + Sync>;
type Decode = Arc<dyn Fn(Format, &[u8]) -> Result<Vec<u8>, String> + Send + Sync>;

/// What a turn uses for its requests, its cache reads and its decodes: the
/// app's own, or a test's stand-ins.
#[derive(Clone)]
pub(crate) struct Tools {
    pub(crate) fetch: Fetch,
    pub(crate) read: ReadCache,
    pub(crate) decode: Decode,
    pub(crate) decode_limit: Duration,
    /// Told when a decode runs past its time, so a test can wait for that
    /// rather than for a clock.
    #[cfg(test)]
    pub(crate) timed_out: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl Tools {
    pub(crate) fn app() -> Self {
        Self {
            fetch: Arc::new(|request| {
                Box::pin(async move {
                    // A test reaches no website: its requests go to the
                    // stand-in it sets.
                    if cfg!(test) {
                        return Err("a test never asks a website".into());
                    }
                    client::fetch(request).await
                })
            }),
            read: Arc::new(cache::read),
            decode: Arc::new(picture::picture),
            decode_limit: DECODE_LIMIT,
            #[cfg(test)]
            timed_out: None,
        }
    }
}

/// One website's turn.
pub(super) struct Turn {
    pub(super) host: String,
    /// The app's time when the turn was started, stamped on its record.
    pub(super) now: i64,
    pub(super) folder: Option<PathBuf>,
    /// Whether the window may download, or only reads the cache.
    pub(super) download: bool,
}

/// What a turn hands the window.
pub(crate) enum Arrival {
    /// The cache holds a picture the rows can draw now, before any refresh.
    Saved { host: String, png: Vec<u8> },
    /// The turn ended, and the website's place in the queue is free.
    Ended {
        host: String,
        /// The website's record now, when there is one.
        record: Option<Record>,
        picture: Picture,
    },
}

/// What a turn did to the website's picture.
pub(crate) enum Picture {
    Kept,
    Made(Vec<u8>),
    /// The website has no icon now.
    Dropped,
}

/// Runs `turn`, handing what it learns to `deliver`.
pub(super) async fn run(turn: Turn, tools: Tools, deliver: impl Fn(Arrival) + Send + 'static) {
    let Turn {
        host,
        now,
        folder,
        download,
    } = turn;
    let (record, png) = match &folder {
        Some(folder) => {
            let (read, folder, name) = (tools.read.clone(), folder.clone(), host.clone());
            tokio::task::spawn_blocking(move || read(&folder, &name))
                .await
                .unwrap_or_default()
        }
        None => (None, None),
    };
    if let Some(png) = png {
        deliver(Arrival::Saved {
            host: host.clone(),
            png,
        });
    }
    if !download || record.is_some_and(|record| !record.due(now)) {
        deliver(Arrival::Ended {
            host,
            record,
            picture: Picture::Kept,
        });
        return;
    }
    let fetch = tools.fetch.clone();
    let (outcome, made) = match find::find(&host, |request| fetch(request)).await {
        Found::Icon { format, bytes, .. } => match decode(&tools, format, bytes).await {
            Ok(png) => (Outcome::Found, Some(png)),
            Err(error) => {
                alfonso_core::log_line!("site icon for {host}: its icon couldn't be read: {error}");
                (Outcome::None, None)
            }
        },
        Found::None => (Outcome::None, None),
        Found::Failed(error) => {
            alfonso_core::log_line!("site icon for {host}: {error}");
            (Outcome::Failed, None)
        }
    };
    let record = Record {
        fetched_at_ms: now,
        outcome,
    };
    if let Some(folder) = folder {
        let (name, png) = (host.clone(), made.clone());
        let saved = tokio::task::spawn_blocking(move || {
            cache::write(&folder, &name, record, png.as_deref())
        })
        .await;
        if let Ok(Err(error)) = saved {
            alfonso_core::log_line!("site icon for {host} couldn't be saved: {error}");
        }
    }
    let picture = match (made, outcome) {
        (Some(png), _) => Picture::Made(png),
        (None, Outcome::None) => Picture::Dropped,
        (None, _) => Picture::Kept,
    };
    deliver(Arrival::Ended {
        host,
        record: Some(record),
        picture,
    });
}

/// The saved picture for an icon file, made on a thread for slow work and
/// given up after the tools' limit. A decode given up still holds this
/// turn until its thread is done with it.
async fn decode(tools: &Tools, format: Format, bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    let decode = tools.decode.clone();
    let mut work = tokio::task::spawn_blocking(move || decode(format, &bytes));
    match tokio::time::timeout(tools.decode_limit, &mut work).await {
        Ok(done) => done.map_err(|error| error.to_string())?,
        Err(_) => {
            #[cfg(test)]
            if let Some(timed_out) = &tools.timed_out {
                timed_out();
            }
            let _ = work.await;
            Err("decoding took too long".into())
        }
    }
}
