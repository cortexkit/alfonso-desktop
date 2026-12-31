//! The open MCP directory under `/v1/connectors/`: services CortexKit hasn't
//! reviewed. The first read takes the whole snapshot; later reads follow
//! the change feed from the snapshot's cursor, and a feed whose cursor has
//! expired (410) sends the app back to the snapshot.

use std::collections::BTreeMap;
use std::future::Future;

use serde::Deserialize;
use serde_json::Value;

use super::{Failure, Get, NOT_MODIFIED, PAGE_LIMIT, Reply, query_value};

/// Status 410: the change feed no longer reaches back to the cursor.
const GONE: u16 = 410;

/// The most change pages one read follows before it gives up on the feed.
const MOST_PAGES: usize = 200;

pub fn snapshot() -> Get {
    Get::new("/v1/connectors/snapshot".into(), PAGE_LIMIT)
}

pub fn changes(cursor: &str) -> Get {
    Get::new(
        format!("/v1/connectors/changes?cursor={}", query_value(cursor)),
        PAGE_LIMIT,
    )
}

/// One service in the directory.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Entry {
    pub id: String,
    /// Which change of the entry this is; a later change has a higher one.
    pub seq: u64,
    /// `active`, or `deleted` for a change that removes the entry.
    pub status: String,
    /// `listed` for an entry the directory shows.
    pub state: String,
    pub name: String,
    /// One line, plain text.
    pub summary: String,
    /// The icon's digest; an entry with no icon leaves it out. The `url`
    /// beside it is never fetched: icons come from the catalog's host only.
    #[serde(default)]
    pub icon: Option<IconRef>,
    pub connect: Connect,
    /// The reviewed CortexKit plugin for the same service, when there is
    /// one; most entries leave it out.
    #[serde(default)]
    pub plugin: Option<String>,
    /// Where the listing comes from, such as the MCP registry; an entry may
    /// leave it out.
    #[serde(default)]
    pub source: Option<Source>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct IconRef {
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Connect {
    pub url: String,
    pub auth: Auth,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Auth {
    /// `oauth`, `none`, or a method newer than this app.
    pub method: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Source {
    #[serde(rename = "ref")]
    pub reference: String,
}

impl Entry {
    /// The host the service's calls go to, from its address.
    pub fn host(&self) -> Option<String> {
        url::Url::parse(&self.connect.url)
            .ok()?
            .host_str()
            .map(str::to_owned)
    }

    pub fn signs_in(&self) -> bool {
        self.connect.auth.method == "oauth"
    }
}

#[derive(Deserialize)]
struct Body {
    entries: Vec<Value>,
    next_cursor: String,
}

fn decode(bytes: &[u8]) -> Result<(Vec<Entry>, String), Failure> {
    let body: Body = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
    let entries = body
        .entries
        .into_iter()
        .filter_map(|row| {
            serde_json::from_value(row)
                .inspect_err(|error| log_line!("catalog directory row: {error}"))
                .ok()
        })
        .collect();
    Ok((entries, body.next_cursor))
}

/// The directory as last read: its entries by id, the feed's cursor, and
/// the snapshot's ETag.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Directory {
    entries: BTreeMap<String, Entry>,
    cursor: Option<String>,
    etag: Option<String>,
}

impl Directory {
    /// The entries the directory lists, by name.
    pub fn listed(&self) -> Vec<&Entry> {
        let mut listed: Vec<_> = self
            .entries
            .values()
            .filter(|entry| entry.status == "active" && entry.state == "listed")
            .collect();
        listed.sort_by_cached_key(|entry| (entry.name.to_lowercase(), entry.id.clone()));
        listed
    }

    /// A directory that has read nothing yet but holds the feed's `cursor`.
    #[cfg(test)]
    pub(super) fn from_cursor(cursor: &str) -> Self {
        Self {
            cursor: Some(cursor.into()),
            ..Self::default()
        }
    }

    fn apply(&mut self, entry: Entry) {
        if self
            .entries
            .get(&entry.id)
            .is_some_and(|held| held.seq > entry.seq)
        {
            return;
        }
        if entry.status == "deleted" {
            self.entries.remove(&entry.id);
        } else {
            self.entries.insert(entry.id.clone(), entry);
        }
    }

    /// Brings the directory up to date. A failed read leaves it as it was.
    pub async fn read<F, Fut>(&mut self, mut fetch: F) -> Result<(), Failure>
    where
        F: FnMut(Get) -> Fut,
        Fut: Future<Output = Result<Reply, Failure>>,
    {
        let mut next = self.clone();
        if next.cursor.is_some() && !next.follow(&mut fetch).await? {
            // The feed no longer reaches back to the cursor: start again
            // from the whole snapshot.
            next = Self::default();
        }
        if next.cursor.is_none() {
            next.snapshot(&mut fetch).await?;
        }
        *self = next;
        Ok(())
    }

    async fn snapshot<F, Fut>(&mut self, fetch: &mut F) -> Result<(), Failure>
    where
        F: FnMut(Get) -> Fut,
        Fut: Future<Output = Result<Reply, Failure>>,
    {
        let reply = fetch(snapshot().with_etag(self.etag.as_deref())).await?;
        match reply.status {
            NOT_MODIFIED if self.etag.is_some() => Ok(()),
            200 => {
                let (entries, cursor) = decode(&reply.body)?;
                self.entries.clear();
                for entry in entries {
                    self.apply(entry);
                }
                self.cursor = Some(cursor);
                self.etag = reply.etag;
                Ok(())
            }
            status => Err(format!("the directory’s snapshot answered {status}")),
        }
    }

    /// Follows the change feed to its end. False when the feed answered
    /// that the cursor has expired.
    async fn follow<F, Fut>(&mut self, fetch: &mut F) -> Result<bool, Failure>
    where
        F: FnMut(Get) -> Fut,
        Fut: Future<Output = Result<Reply, Failure>>,
    {
        for _ in 0..MOST_PAGES {
            let cursor = self
                .cursor
                .clone()
                .expect("following the feed from a cursor");
            let reply = fetch(changes(&cursor)).await?;
            match reply.status {
                200 => {
                    let (entries, after) = decode(&reply.body)?;
                    let done = entries.is_empty() || after == cursor;
                    for entry in entries {
                        self.apply(entry);
                    }
                    self.cursor = Some(after);
                    if done {
                        return Ok(true);
                    }
                }
                GONE => return Ok(false),
                status => return Err(format!("the directory’s changes answered {status}")),
            }
        }
        Err("the directory’s change feed doesn’t come to an end".into())
    }
}
