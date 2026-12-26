//! Magic Context's listing of what its 0.49 plugin left on this computer
//! (`import.scan`, on the module's `mc-import/v1` service): the old store,
//! whether each harness's listing of chats answered, how many OpenCode 1
//! chats wait to be converted, and every chat a harness lists, with what the
//! old store holds for it and whether it can come into the stack. The import
//! sheet (`alfonso_core::panes::import049`) draws it.
//!
//! The app calls only `import.scan` there, and `import.projects`, which counts
//! what each project has left to bring ([`projects`]): the service's other
//! operations are Prefrontal's to call while an import runs. Replies come wrapped in
//! `{"result": …}`, as the pinned samples (`fixtures/mc-import-v1`) and
//! Magic Context's own decoder have them; a refusal arrives as an error
//! frame. A scan pages through the listings with a cursor the app hands back
//! exactly as it came. Magic Context's lists of words are closed today, but a
//! word this app doesn't know is kept as it came, and a chat row it can't
//! read is logged and left out rather than costing the page.

use std::collections::BTreeMap;
use std::future::Future;
use std::time::Duration;

use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use subc_client_rs::{CallError, CallOptions, SubcConsumer};

use super::{Op, decode, full_read_options, out_of_reach, request};

pub mod projects;

/// Magic Context's names for the harnesses a chat was listed from.
pub const OPENCODE2: &str = "opencode2";
pub const PI: &str = "pi";
pub const OH_MY_PI: &str = "oh-my-pi";

/// How many chats one page asks for: Magic Context's own default, so a
/// scan of a usual setup is a page or two.
pub const PAGE: u16 = 200;

/// The most pages one scan reads, so a cursor that never ends can't keep the
/// read going.
const MOST_PAGES: usize = 50;

/// How many times one page is asked again after Magic Context said it was
/// busy, and the longest wait between: a read, unlike a write, is safe to
/// send again.
const BUSY_TRIES: usize = 3;
const LONGEST_BUSY_WAIT: Duration = Duration::from_secs(5);

/// The params of one page's request: the cursor the page before ended on,
/// none for the first.
pub fn scan_params(cursor: Option<&str>) -> Value {
    // In the order the sample request names them.
    let mut params = serde_json::Map::new();
    if let Some(cursor) = cursor {
        params.insert("cursor".into(), json!(cursor));
    }
    params.insert("limit".into(), json!(PAGE));
    Value::Object(params)
}

/// How the old store stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreState {
    /// No 0.49 store on this computer.
    None,
    /// The store the plugin left, which the scan read.
    Plugin,
    /// A store is there but couldn't be read.
    Unreadable,
    Other(String),
}

/// Whether a harness's listing of chats answered this scan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Listing {
    Ok,
    /// It didn't answer, so its chats are missing from the scan, never
    /// guessed.
    Unavailable,
    Other(String),
}

impl Listing {
    pub fn answered(&self) -> bool {
        *self == Self::Ok
    }
}

/// Whether the harness's listing says a chat may be a subagent's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Subagent {
    No,
    Maybe,
    Other(String),
}

/// Why a chat can't come.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Its harness's listing can't read it whole yet; `code` says why.
    Unsupported,
    /// An Alfonso already continues it.
    Imported,
    /// It was imported once, and that import was later retired.
    Retired,
    Other(String),
}

/// Reads a closed list of Magic Context's words as one of `known`, or
/// keeps a word this app doesn't know as it came.
macro_rules! words {
    ($kind:ident { $($word:literal => $variant:ident),* $(,)? }) => {
        impl<'de> Deserialize<'de> for $kind {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                Ok(match String::deserialize(d)?.as_str() {
                    $($word => Self::$variant,)*
                    other => Self::Other(other.into()),
                })
            }
        }
    };
}

words!(StoreState { "none" => None, "plugin" => Plugin, "unreadable" => Unreadable });
words!(Listing { "ok" => Ok, "unavailable" => Unavailable });
words!(Subagent { "no" => No, "maybe" => Maybe });
words!(Reason { "unsupported" => Unsupported, "imported" => Imported, "retired" => Retired });

/// The old store, as the scan found it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Store {
    pub state: StoreState,
    /// The store's schema number; null where there is no store to read.
    pub schema: Option<i64>,
}

/// Which listings answered: Thalamus's of OpenCode 2 and Pi chats, and
/// Model Runner's of Oh My Pi chats.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Listings {
    pub thalamus: Listing,
    pub model_runner: Listing,
    /// The same for each harness by itself. Empty from a Magic Context that
    /// only says whether all of a module's listings answered.
    #[serde(default)]
    pub harnesses: BTreeMap<String, Listing>,
}

impl Listings {
    /// Whether `harness`'s chats were listed: by its own word where there is
    /// one, or else by that of its module. None for a harness this app
    /// doesn't know and nothing is said of.
    pub fn of(&self, harness: &str) -> Option<&Listing> {
        self.harnesses.get(harness).or(match harness {
            "opencode2" | "pi" => Some(&self.thalamus),
            "oh-my-pi" => Some(&self.model_runner),
            _ => None,
        })
    }

    /// Whether every listing answered.
    pub fn answered(&self) -> bool {
        self.thalamus.answered()
            && self.model_runner.answered()
            && self.harnesses.values().all(Listing::answered)
    }
}

/// What the old store holds for a chat.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct History {
    pub summaries: u64,
    pub highest_tag: u64,
}

/// The Alfonso a chat already continues as.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Imported {
    pub agent_id: String,
    pub session_ref: String,
    pub at_ms: i64,
}

/// One chat a harness lists.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Chat {
    /// `opencode2`, `pi` or `oh-my-pi`.
    pub harness: String,
    /// The harness's own id of the chat, which an import names it by.
    pub session: String,
    pub title: String,
    /// The folder the chat ran in, as an absolute path.
    pub folder: String,
    pub created_ms: i64,
    pub updated_ms: i64,
    pub messages: u64,
    pub subagent: Subagent,
    /// Null when the old store holds nothing for the chat.
    pub history: Option<History>,
    pub importable: bool,
    pub reason: Option<Reason>,
    /// The listing's own code for an `unsupported` chat, such as
    /// `unproven_version`.
    pub code: Option<String>,
    pub imported: Option<Imported>,
    /// The release of its program that wrote it, where that is known. An
    /// older Magic Context doesn't send it.
    #[serde(default)]
    pub writer_version: Option<String>,
    /// The projects the old store has the chat in, by the ids an import hands
    /// back unread ([`super::import_run::ProjectStart::old_projects`]). They
    /// find its memories also where the folder has become another project
    /// since. Empty where the store knows none, and from an older Magic
    /// Context.
    #[serde(default)]
    pub old_projects: Vec<String>,
}

impl Chat {
    /// Whether only OpenCode 1 has had this chat so far. It is listed as
    /// OpenCode 2's, which goes on with it once it's imported.
    pub fn from_opencode1(&self) -> bool {
        // Its first releases were 0.x.
        let major = |version: &str| version.split('.').next()?.parse::<u32>().ok();
        self.harness == OPENCODE2
            && (self.writer_version.as_deref().and_then(major)).is_some_and(|major| major < 2)
    }
}

/// Everything one scan found, its pages put together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scan {
    pub store: Store,
    pub listings: Listings,
    /// Unknown when Magic Context couldn't check which chats OpenCode 2
    /// already converted. Zero means it checked and none remain.
    pub opencode1_chats: Option<u64>,
    pub chats: Vec<Chat>,
}

/// One page of the scan, as the reply carries it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub scan: Scan,
    /// The cursor to ask for the next page with; none on the last page.
    pub next: Option<String>,
}

impl Scan {
    /// Adds a later page: its chats, and which listings answered.
    ///
    /// Where a page says it for each harness, its own word is the last one:
    /// the cursor stays at a listing that failed, so a later page that lists
    /// it brings what was missing. An older Magic Context doesn't promise
    /// that, so there a listing that failed on any page stays failed.
    fn extend(&mut self, page: Scan) {
        self.chats.extend(page.chats);
        if !page.listings.harnesses.is_empty() {
            self.listings = page.listings;
        } else {
            if !page.listings.thalamus.answered() {
                self.listings.thalamus = page.listings.thalamus;
            }
            if !page.listings.model_runner.answered() {
                self.listings.model_runner = page.listings.model_runner;
            }
        }
        // Every page reports the same population. Never turn a failed
        // conversion check into a count taken from a different page.
        self.opencode1_chats = self
            .opencode1_chats
            .zip(page.opencode1_chats)
            .map(|(a, b)| a.max(b));
    }
}

/// Why a scan has no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Magic Context refused it, by code: `caller_forbidden` for an app it
    /// doesn't admit, `invalid_params`, or `busy` after every wait.
    Refused(String),
    /// Magic Context couldn't be asked, in words for the person.
    Unreachable(String),
    /// It answered with what this app can't read.
    Unreadable,
}

/// One page's reply body.
pub fn page(body: &[u8]) -> Result<Page, String> {
    #[derive(Deserialize)]
    struct Raw {
        store: Store,
        listings: Listings,
        // Explicit null is meaningful. A missing field is a broken reply.
        #[serde(deserialize_with = "Option::deserialize")]
        opencode1_chats: Option<u64>,
        chats: Vec<Value>,
        next: Option<String>,
    }
    let raw: Raw = decode(body).map_err(|error| format!("a scan this app cannot read: {error}"))?;
    let chats = raw
        .chats
        .into_iter()
        .filter_map(|chat| {
            serde_json::from_value::<Chat>(chat)
                .inspect_err(|error| log_line!("import scan: skipped a chat: {error}"))
                .ok()
        })
        .collect();
    Ok(Page {
        scan: Scan {
            store: raw.store,
            listings: raw.listings,
            opencode1_chats: raw.opencode1_chats,
            chats,
        },
        next: raw.next,
    })
}

/// The wait a `busy` refusal names.
fn busy_wait(error: &CallError) -> Option<Duration> {
    let CallError::Module(refusal) = error else {
        return None;
    };
    if refusal.code != "busy" {
        return None;
    }
    let wait = refusal
        .detail
        .as_ref()
        .and_then(|detail| detail.get("retry_after_ms"))
        .and_then(Value::as_u64)
        .unwrap_or(1_000);
    Some(Duration::from_millis(wait).min(LONGEST_BUSY_WAIT))
}

/// The reply to one request through `call`, asked again after each `busy`
/// refusal's wait, up to [`BUSY_TRIES`] times.
async fn unless_busy<C, CF, W, WF>(op: Op, mut call: C, wait: &mut W) -> Result<Vec<u8>, Failure>
where
    C: FnMut() -> CF,
    CF: Future<Output = Result<Vec<u8>, CallError>>,
    W: FnMut(Duration) -> WF,
    WF: Future<Output = ()>,
{
    let mut tries = 0;
    loop {
        match call().await {
            Ok(body) => return Ok(body),
            Err(error) => match busy_wait(&error) {
                Some(pause) if tries < BUSY_TRIES => {
                    tries += 1;
                    wait(pause).await;
                }
                _ => return Err(failure(op, &error)),
            },
        }
    }
}

/// Reads every page of a scan through `call`, which sends one page's params
/// and gives its reply, and `wait`, which sleeps through a busy refusal's
/// wait. A refusal or a page this app can't read ends the scan with no
/// answer: half a list would show chats as missing that only weren't read.
pub async fn scan_using<C, CF, W, WF>(mut call: C, mut wait: W) -> Result<Scan, Failure>
where
    C: FnMut(Value) -> CF,
    CF: Future<Output = Result<Vec<u8>, CallError>>,
    W: FnMut(Duration) -> WF,
    WF: Future<Output = ()>,
{
    let mut scan: Option<Scan> = None;
    let mut cursor: Option<String> = None;
    for _ in 0..MOST_PAGES {
        let body = unless_busy(
            Op::McImportScan,
            || call(scan_params(cursor.as_deref())),
            &mut wait,
        )
        .await?;
        let page = page(&body).map_err(|error| {
            log_line!("{error}");
            Failure::Unreadable
        })?;
        match &mut scan {
            Some(held) => held.extend(page.scan),
            None => scan = Some(page.scan),
        }
        match page.next {
            // A cursor that comes back unchanged would read the same page
            // again for ever.
            Some(next) if cursor.as_deref() != Some(next.as_str()) => cursor = Some(next),
            _ => break,
        }
    }
    scan.ok_or(Failure::Unreadable)
}

fn failure(op: Op, error: &CallError) -> Failure {
    match error {
        CallError::Module(refusal) => {
            log_line!("{}: {}: {}", op.name(), refusal.code, refusal.message);
            Failure::Refused(refusal.code.clone())
        }
        other => {
            log_line!("{}: {other}", op.name());
            Failure::Unreachable(out_of_reach("magic-context", other))
        }
    }
}

/// How long one page of a scan may take. Magic Context reads the old store
/// and asks each harness's listing in turn: on a computer with a 36 GB
/// OpenCode database a page took between one and two and a half minutes,
/// and the general one-minute deadline for full reads gave up on every scan,
/// so the import entry never appeared.
const SCAN_DEADLINE: Duration = Duration::from_secs(300);

async fn call(consumer: &SubcConsumer, op: Op, params: Value) -> Result<Vec<u8>, CallError> {
    let (target, identity, body) = request(op, &params);
    let options = CallOptions {
        timeout: SCAN_DEADLINE,
        ..full_read_options()
    };
    super::call(consumer, target, identity, body, options).await
}

/// Reads a whole scan from Magic Context on this computer.
pub async fn scan(consumer: &SubcConsumer) -> Result<Scan, Failure> {
    scan_using(
        |params| call(consumer, Op::McImportScan, params),
        tokio::time::sleep,
    )
    .await
}

#[cfg(test)]
mod tests;
