//! The catalog's package list, `GET /v1/browse`, read page by page.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::Value;

use super::{Failure, Get, NOT_MODIFIED, PAGE_LIMIT, Reply, query_value};

/// The schema every page of the list names. A page that names another is
/// not read: its members may mean something else.
pub const SCHEMA: &str = "ck-catalog-browse/v1";

/// The most pages one read follows. The catalog's pages hold up to 50
/// packages, so this is far past the catalog's size; it stops a reply that
/// keeps handing out new cursors.
const MOST_PAGES: usize = 200;

/// Each update check waits ten minutes from that list's own completion,
/// even if the attempt failed.
pub fn next_check(completed: Instant) -> Instant {
    completed + Duration::from_secs(600)
}

/// Whether an update check has never been scheduled or its deadline has
/// arrived. Separate from the shorter freshness rule for browsing visits.
pub fn check_due(deadline: Option<Instant>, now: Instant) -> bool {
    deadline.is_none_or(|deadline| now >= deadline)
}

/// The request for the page after `cursor`, or the first page.
pub fn page(cursor: Option<&str>) -> Get {
    let path = match cursor {
        Some(cursor) => format!("/v1/browse?cursor={}", query_value(cursor)),
        None => "/v1/browse".into(),
    };
    Get::new(path, PAGE_LIMIT)
}

/// What kind of package a row is. The catalog names a memory pack
/// `memory-profile`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Plugin,
    Skill,
    Flow,
    Persona,
    MemoryProfile,
    /// Lets an Alfonso read, and sometimes press, fill and type in, an app
    /// on the person's computer; it runs only on the systems it names.
    Ability,
    /// A kind newer than this app: the row shows under All only.
    #[serde(other)]
    Other,
}

/// One package as the list gives it. The summary is the publisher's own
/// plain text: it is drawn as written, never as Markdown or HTML.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Package {
    /// The full name, `@scope/name`.
    pub name: String,
    /// The online listing's display title. Missing, null or invalid titles
    /// default to `None` without losing the package.
    #[serde(default, deserialize_with = "crate::wire::catalog_title::optional")]
    pub title: Option<String>,
    /// The package logo's digest, if it names an icon the app can request.
    /// The listing's URL is ignored: the app addresses its own catalog host.
    #[serde(default, deserialize_with = "optional_icon")]
    pub icon: Option<String>,
    pub kind: Kind,
    #[serde(rename = "latest_version")]
    pub version: String,
    pub summary: String,
    /// Whether CortexKit published it.
    pub first_party: bool,
    pub published_at: String,
    /// Only a memory pack has this.
    #[serde(default)]
    pub memory: Option<Memory>,
    /// Only a plugin with a connector has this. No connector is different
    /// from a connector that gets its tool list when it connects.
    #[serde(default)]
    pub plugin: Option<Plugin>,
    /// Only an ability has this: the other kinds leave the member out, so
    /// its absence reads as none rather than failing the row.
    #[serde(default)]
    pub ability: Option<AbilityFacts>,
}

fn optional_icon<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<String>, D::Error> {
    let value = Value::deserialize(input)?;
    Ok(value
        .get("sha256")
        .and_then(Value::as_str)
        .filter(|digest| super::valid_icon_digest(digest))
        .map(str::to_owned))
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Memory {
    /// `project`, `agent` or `base`. Only a project pack serves kinds of
    /// project.
    pub role: String,
    /// The kinds of project (domain packages) a project pack serves; the
    /// other roles leave it out.
    #[serde(default)]
    pub serves: Vec<String>,
    /// The kinds it is the default pack for; left out like `serves`.
    #[serde(default)]
    pub default_for: Vec<String>,
}

/// A connector declares counts or gets its tools when it connects, never
/// both. Reject a mixed row rather than showing counts for unknown tools.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Plugin {
    Counts { reads: u64, writes: u64 },
    Discovery { tools: ToolSource },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolSource {
    FromServer,
}

/// What an ability says of itself in the list. The catalog sends all three
/// members on every ability row, so none has a default: a row missing one
/// is left out as unreadable, rather than read as an ability with no tools
/// or one that runs nowhere.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct AbilityFacts {
    /// How many of its tools only read.
    pub reads: u64,
    /// How many of its tools act: press, fill in or type.
    pub acts: u64,
    /// The systems it runs on, as the catalog names them: `macos`,
    /// `windows`, `linux`. A name the app doesn't know is passed over.
    pub platforms: Vec<String>,
}

impl Package {
    /// The name without its scope: `memory-swe` of `@cortexkit/memory-swe`.
    pub fn short_name(&self) -> &str {
        short_name(&self.name)
    }

    /// The publisher's scope without its `@`: `cortexkit`.
    pub fn scope(&self) -> &str {
        self.name
            .split_once('/')
            .map_or("", |(scope, _)| scope.trim_start_matches('@'))
    }

    /// Whether this is a project memory pack that serves `domain`.
    pub fn serves(&self, domain: &str) -> bool {
        self.memory.as_ref().is_some_and(|memory| {
            memory.role == "project" && memory.serves.iter().any(|d| d == domain)
        })
    }

    /// Whether this is the catalog's default pack for `domain`.
    pub fn default_for(&self, domain: &str) -> bool {
        self.memory
            .as_ref()
            .is_some_and(|memory| memory.default_for.iter().any(|d| d == domain))
    }
}

/// A package's name without its scope, as the Catalog names a package:
/// `memory-swe` of `@cortexkit/memory-swe`. A name with no scope stays
/// whole.
pub fn short_name(name: &str) -> &str {
    name.split_once('/').map_or(name, |(_, short)| short)
}

/// One page: its packages, and the cursor of the next page when there is
/// one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub packages: Vec<Package>,
    pub cursor: Option<String>,
    // A replay of this page must still account for rows the decoder skipped.
    skipped_rows: bool,
}

#[derive(Deserialize)]
struct Body {
    schema: String,
    packages: Vec<Value>,
    /// The last page leaves it out.
    #[serde(default)]
    cursor: Option<String>,
}

/// Reads a page, row by row: a row the app can't read is left out and
/// logged, and the others stay.
pub fn decode(bytes: &[u8]) -> Result<Page, Failure> {
    let body: Body = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
    if body.schema != SCHEMA {
        return Err(format!("the list names the schema {:?}", body.schema));
    }
    let rows = body.packages.len();
    let packages: Vec<_> = body
        .packages
        .into_iter()
        .filter_map(|row| {
            serde_json::from_value(row)
                .inspect_err(|error| log_line!("catalog browse row: {error}"))
                .ok()
        })
        .collect();
    Ok(Page {
        skipped_rows: packages.len() != rows,
        packages,
        cursor: body.cursor,
    })
}

/// The list's pages as last read, each under the cursor that asked for it
/// with the ETag it came with, so the next read sends each ETag back and
/// takes a 304 as "this page is unchanged".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct List {
    pages: HashMap<Option<String>, (String, Page)>,
    complete: bool,
}

impl List {
    /// Whether a finished walk has been held and it had no unreadable or
    /// conflicting rows. A failed walk leaves the previous answer here, so
    /// check the result of `read` before using this for the new attempt.
    pub fn is_complete(&self) -> bool {
        self.complete
    }

    /// The request for the page after `cursor`, with the ETag held for it.
    pub fn request(&self, cursor: Option<&str>) -> Get {
        let etag = self
            .pages
            .get(&cursor.map(str::to_owned))
            .map(|(etag, _)| etag.as_str());
        page(cursor).with_etag(etag)
    }

    /// Reads every page, following each page's cursor, and returns every
    /// package once, in the catalog's order, keeping the first row for each
    /// name even when rows disagree. `fetch` runs one request. A failed page
    /// fails the whole read and leaves the held pages and completeness as
    /// they were.
    pub async fn read<F, Fut>(&mut self, mut fetch: F) -> Result<Vec<Package>, Failure>
    where
        F: FnMut(Get) -> Fut,
        Fut: Future<Output = Result<Reply, Failure>>,
    {
        let mut next = HashMap::new();
        let mut packages = Vec::new();
        let mut asked = HashSet::new();
        let mut first_by_name = HashMap::new();
        let mut complete = true;
        let mut cursor: Option<String> = None;
        loop {
            if asked.len() == MOST_PAGES || !asked.insert(cursor.clone()) {
                return Err("the list’s cursors don’t come to an end".into());
            }
            let reply = fetch(self.request(cursor.as_deref())).await?;
            let page = match reply.status {
                200 => {
                    let page = decode(&reply.body)?;
                    if let Some(etag) = reply.etag {
                        next.insert(cursor.clone(), (etag, page.clone()));
                    }
                    page
                }
                NOT_MODIFIED => {
                    let held = self
                        .pages
                        .get(&cursor)
                        .ok_or("the catalog answered 304 for a page the app doesn’t hold")?;
                    next.insert(cursor.clone(), held.clone());
                    held.1.clone()
                }
                status => return Err(format!("the list answered {status}")),
            };
            complete &= !page.skipped_rows;
            // Compare only rows this walk saw: a page from cache can stop
            // conflicting when another page changes or is no longer visited.
            for package in page.packages {
                match first_by_name.entry(package.name.clone()) {
                    Entry::Vacant(first) => {
                        first.insert(packages.len());
                        packages.push(package);
                    }
                    Entry::Occupied(first) => complete &= packages[*first.get()] == package,
                }
            }
            match page.cursor {
                Some(after) => cursor = Some(after),
                None => break,
            }
        }
        self.pages = next;
        self.complete = complete;
        Ok(packages)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn catalog_title_keeps_browse_rows_with_missing_or_bad_titles() {
        let cases = [
            (
                "@cedar/valid",
                Some(json!("Cedar Sketches")),
                Some("Cedar Sketches"),
            ),
            ("@cedar/absent", None, None),
            ("@cedar/null", Some(Value::Null), None),
            (
                "@cedar/object",
                Some(json!({ "text": "Not a title" })),
                None,
            ),
            ("@cedar/control", Some(json!("Two\nLines")), None),
        ];
        let packages: Vec<_> = cases
            .iter()
            .map(|(name, title, _)| {
                let mut row = json!({
                    "name": name, "kind": "skill", "latest_version": "2.4.0",
                    "summary": "Works with sketches.", "first_party": false,
                    "published_at": "2026-10-25T00:00:00Z"
                });
                if let Some(title) = title {
                    row["title"] = title.clone();
                }
                row
            })
            .collect();
        let bytes = serde_json::to_vec(&json!({"schema": SCHEMA, "packages": packages})).unwrap();
        let decoded = decode(&bytes).unwrap();
        assert_eq!(decoded.packages.len(), cases.len());
        for (row, (name, _, title)) in decoded.packages.iter().zip(cases) {
            assert_eq!(row.name, name);
            assert_eq!(row.version, "2.4.0");
            assert_eq!(row.title.as_deref(), title, "{name}");
        }
    }
}
