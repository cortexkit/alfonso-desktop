//! A single interval of chart changes. Only its last page can advance the
//! cursor. A replacement can be off screen, so even an empty page can
//! invalidate a chart and the open details of its chat.

use super::{BTreeSet, Cursor, Deserialize, Mini, Snapshot, Version, decode, read_reply};
use serde_json::{Value, json};

#[derive(Debug, Deserialize)]
pub struct Hosts {
    pub through: Cursor,
    pub live: Vec<String>,
    pub history: Vec<String>,
}

impl Hosts {
    pub fn read(bytes: &[u8]) -> Result<Self, String> {
        let result: Self = decode(bytes).map_err(|e| e.to_string())?;
        for list in [&result.live, &result.history] {
            if list.iter().any(String::is_empty) || list.windows(2).any(|p| p[0] >= p[1]) {
                return Err("invalid list of step hosts".into());
            }
        }
        Ok(result)
    }
}

/// A bounded walk uses the clock and through position of the summary it
/// catches up with. A new walk gets both facts from its first page.
pub struct Interval {
    after: Cursor,
    seen: Vec<Cursor>,
    changes: Option<Changes>,
    version: Version,
}

#[derive(Debug)]
pub struct Changes {
    pub through: Cursor,
    pub as_of_ms: u64,
    pub newest_ms: Option<u64>,
    pub newest_valid_until_ms: Option<u64>,
    pub refresh: BTreeSet<String>,
    pub details: BTreeSet<String>,
    pub rows: Vec<Changed>,
}

#[derive(Debug, Deserialize)]
pub struct Changed {
    pub session: String,
    pub committed_at_ms: u64,
    pub model: Option<String>,
    pub provider: Option<String>,
    #[serde(flatten)]
    pub step: Mini,
}

#[derive(Deserialize)]
struct Page {
    through: Cursor,
    // A missing continuation is not the final page. Only null ends it.
    #[serde(deserialize_with = "Option::deserialize")]
    next: Option<Cursor>,
    as_of_ms: u64,
    newest_ms: Option<u64>,
    newest_valid_until_ms: Option<u64>,
    refresh: Vec<String>,
    rows: Vec<Changed>,
}

impl Interval {
    pub fn new(after: Cursor, until: Option<&Snapshot>) -> Self {
        Self {
            after,
            seen: Vec::new(),
            version: Version::V1,
            changes: until.map(|snapshot| Changes {
                through: snapshot.through.clone(),
                as_of_ms: snapshot.as_of_ms,
                newest_ms: snapshot.newest_ms,
                newest_valid_until_ms: snapshot.newest_valid_until_ms,
                refresh: BTreeSet::new(),
                details: BTreeSet::new(),
                rows: Vec::new(),
            }),
        }
    }

    pub fn with_version(mut self, version: Version) -> Self {
        self.version = version;
        self
    }

    pub fn params(&self, limit: Option<u32>) -> Value {
        let mut params = json!({"view":"changes", "after":self.after});
        if let Some(changes) = &self.changes {
            params["until"] = json!(changes.through);
        }
        if let Some(limit) = limit {
            params["limit"] = limit.into();
        }
        if let Some(version) = self.version.parameter() {
            params["version"] = version.into();
        }
        params
    }

    pub fn read(&mut self, bytes: &[u8]) -> Result<Option<Changes>, String> {
        let page: Page = read_reply(bytes)?;
        if self
            .changes
            .as_ref()
            .is_some_and(|held| held.through != page.through)
            || page
                .next
                .as_ref()
                .is_some_and(|at| *at == self.after || self.seen.contains(at))
            || page.newest_ms.is_some() != page.newest_valid_until_ms.is_some()
        {
            return Err("inconsistent step interval".into());
        }
        if page.refresh.iter().any(String::is_empty)
            || page.rows.iter().any(|row| {
                row.session.is_empty()
                    || row.step.harness.is_empty()
                    || row.step.step_ref.is_empty()
            })
        {
            return Err("missing identity in step changes".into());
        }
        let changes = self.changes.get_or_insert_with(|| Changes {
            through: page.through,
            as_of_ms: page.as_of_ms,
            newest_ms: page.newest_ms,
            newest_valid_until_ms: page.newest_valid_until_ms,
            refresh: BTreeSet::new(),
            details: BTreeSet::new(),
            rows: Vec::new(),
        });
        changes.details.extend(page.refresh.iter().cloned());
        changes.refresh.extend(page.refresh);
        for row in page.rows {
            changes.details.insert(row.session.clone());
            if row.step.prompt > 0 {
                changes.rows.push(row);
            }
        }
        if let Some(next) = page.next {
            self.seen.push(std::mem::replace(&mut self.after, next));
            return Ok(None);
        }
        self.after = changes.through.clone();
        self.seen.clear();
        Ok(self.changes.take())
    }
}
