//! The notices agents and the system send the person, as Prefrontal keeps them.
//!
//! An agent tells the person something that needs no answer, such as "the
//! build finished" or "I'm blocked on the server", with a notice. Prefrontal
//! keeps each one with its sender, a title, an optional body, a severity, and
//! whether the person has read or dismissed it. A notice may carry a `key`,
//! such as `host:restart`; the part before the colon names its kind, so the
//! person can mute every notice of that kind from one sender.
//!
//! `notice.list` reads them, the most recently changed first, 50 to a page,
//! with the mutes in force. Unread, read and resolved notices are listed;
//! dismissed and expired ones are not. `notice.watch` sends the whole first
//! page again each time it changes, so the app replaces its first page from
//! the watch and reads further pages with `notice.list`. The person's actions
//! each answer with what Prefrontal now holds, and repeating one answers the
//! same, so an action whose answer was lost is safe to send again:
//!
//! - `notice.read` and `notice.dismiss` mark one notice;
//! - `notice.mute` mutes the notice's sender, or its kind from that sender,
//!   for a day, a week or for good; a muted notice is still listed, and is
//!   no longer pushed;
//! - `notice.unmute` lifts a mute.
//!
//! Whether a notice raised a banner on this desktop or a push on the phone is
//! Prefrontal's decision, looked up in [`super::delivery`].
//!
//! Rows are decoded one by one: a notice this app can't read is left out and
//! logged, and the rest still show.

use std::collections::HashSet;

use serde_json::Value;

use super::Op;
use super::snapshot::{Keyed, Snapshot, Source, Update};

/// How much a notice needs the person. `Info` is only listed; `Attention`
/// is pushed at once and then gathered into a summary; `Urgent` is pushed
/// at once. Prefrontal lowers what the sender asked for, kept in
/// [`Notice::requested_severity`], when the sender sent too many (see
/// [`Notice::rate_limited`]). A value this app doesn't know is kept as it
/// came.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Severity {
    Info,
    Attention,
    Urgent,
    Other(String),
}

impl Severity {
    fn from(text: &str) -> Self {
        match text {
            "info" => Self::Info,
            "attention" => Self::Attention,
            "urgent" => Self::Urgent,
            other => Self::Other(other.to_string()),
        }
    }
}

/// Where a notice stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Unread,
    Read,
    Dismissed,
    /// The sender said it's over. It stays listed for a week after.
    Resolved,
    Other(String),
}

impl State {
    fn from(text: &str) -> Self {
        match text {
            "unread" => Self::Unread,
            "read" => Self::Read,
            "dismissed" => Self::Dismissed,
            "resolved" => Self::Resolved,
            other => Self::Other(other.to_string()),
        }
    }
}

/// Who sent a notice: an agent, a flow an agent wrote, or the system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sender {
    /// "agent", "flow" or "system".
    pub kind: String,
    /// The id of the agent, the flow, or the system module that sent it.
    pub id: String,
    /// How the person knows it, such as an Alfonso's name, or for a flow its
    /// author's name with the flow's title.
    pub name: String,
    /// The Alfonso a flow's notice comes from: the flow's author. Absent for
    /// other senders.
    pub subject: Option<String>,
}

impl Sender {
    /// The id of the Alfonso whose creature the app shows for the sender:
    /// the agent itself, or a flow's author.
    pub fn agent(&self) -> &str {
        self.subject.as_deref().unwrap_or(&self.id)
    }
}

/// One notice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub id: u64,
    pub sender: Sender,
    pub title: String,
    /// Plain text up to 2,000 characters. Of a `say` message it's the Markdown
    /// the agent wrote, with its display tags where this app can draw them.
    pub body: Option<String>,
    /// Its kind and what it's about, such as `host:restart`; none when the
    /// sender gave none, and then its kind can't be muted alone.
    pub key: Option<String>,
    pub severity: Severity,
    pub requested_severity: Severity,
    pub state: State,
    /// A mute in force covers it.
    pub muted: bool,
    /// Why Prefrontal lowered its severity: `daily` when the sender sent more
    /// than 20 that day, `urgent_hourly` for more than 3 urgent ones in an
    /// hour, `none` when it didn't.
    pub rate_limited: String,
    pub created_ms: i64,
    pub updated_ms: i64,
    pub read_ms: Option<i64>,
    pub resolved_ms: Option<i64>,
    /// The sender's one-line reason, when it resolved the notice with one.
    pub resolution: Option<String>,
    /// What a system notice's kind is about, in words Prefrontal gives for the
    /// kinds it knows, such as "stuck work" for `exec:…`; none for an
    /// agent's notice or a kind Prefrontal has no words for.
    pub label: Option<String>,
    /// What it points at, in the order sent.
    pub attachments: Vec<Attachment>,
    /// The chat message it came from, when its current update is a message
    /// the agent sent with `say`; none for any other notice.
    pub message: Option<SaidIn>,
}

/// Where a notice's `say` message is, and which device prefrontal chose to
/// alert for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaidIn {
    pub runner: String,
    pub harness: String,
    pub session: String,
    /// The `say` call's key, by which the message is found in the chat.
    pub call_key: String,
    /// `desktop`, `phone` or `none`: the one device that alerts, or none.
    /// Open: a choice this app doesn't know alerts nowhere.
    pub deliver: String,
}

impl SaidIn {
    /// Whether this desktop is the device prefrontal chose to alert.
    pub fn alerts_here(&self) -> bool {
        self.deliver == "desktop"
    }
}

/// Something a notice points at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Attachment {
    /// A file on this computer.
    Path {
        path: String,
        title: Option<String>,
        mime: Option<String>,
    },
    Url {
        url: String,
        title: Option<String>,
        mime: Option<String>,
    },
    Artifact {
        id: String,
        title: Option<String>,
        mime: Option<String>,
    },
}

/// One attachment, which Prefrontal serves as an object naming exactly one of a
/// path, a web address or an artifact, whatever its sender stored. One this
/// app can't read is left out, never the whole notice.
fn attachment(entry: &Value) -> Option<Attachment> {
    let title = text(entry, "title");
    let mime = text(entry, "mime");
    if let Some(path) = text(entry, "path") {
        Some(Attachment::Path { path, title, mime })
    } else if let Some(url) = text(entry, "url") {
        Some(Attachment::Url { url, title, mime })
    } else {
        text(entry, "artifact_id").map(|id| Attachment::Artifact { id, title, mime })
    }
}

impl Notice {
    /// The kind its key names: the part before the first colon.
    pub fn kind(&self) -> Option<&str> {
        self.key.as_deref().and_then(|key| key.split(':').next())
    }

    /// Its kind as the person reads it: Prefrontal's words for it when it gave
    /// some, otherwise the kind as written.
    pub fn kind_words(&self) -> Option<&str> {
        self.label.as_deref().or_else(|| self.kind())
    }
}

/// A mute in force.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mute {
    pub id: u64,
    pub sender: Sender,
    /// The kind it mutes; none when it mutes the whole sender.
    pub prefix: Option<String>,
    /// Prefrontal's words for that kind, for a system kind it knows; none for
    /// an agent's kind or one it has no words for.
    pub label: Option<String>,
    /// When it ends, in epoch milliseconds; none when it is for good.
    pub until_ms: Option<i64>,
}

/// A `notice.list` reply.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    /// Newest first.
    pub notices: Vec<Notice>,
    pub mutes: Vec<Mute>,
    /// Where the next page starts; none at the end.
    pub next_cursor: Option<String>,
}

fn text(row: &Value, field: &str) -> Option<String> {
    row.get(field)?.as_str().map(str::to_string)
}

fn sender(row: &Value) -> Option<Sender> {
    Some(Sender {
        kind: text(row, "senderKind")?,
        id: text(row, "senderId")?,
        name: text(row, "senderName").unwrap_or_default(),
        subject: text(row, "subjectAgentId"),
    })
}

/// The message as the agent wrote it, with its display tags. Prefrontal sends
/// it beside a `body` where each tag's words stand in its place, and says for
/// which tags it was written. For tags this app doesn't know, that `body` is
/// what can be shown.
fn tagged_body(row: &Value) -> Option<String> {
    let tagged = row.get("taggedBody")?;
    let known = match tagged.get("richUi") {
        Some(stamp) => text(stamp, "dialect").as_deref() == Some("1.0"),
        None => text(tagged, "dialect").as_deref() == Some("rich-ui/1"),
    };
    known.then(|| text(tagged, "text"))?
}

fn notice(row: &Value) -> Option<Notice> {
    let severity = text(row, "severity")?;
    Some(Notice {
        id: row.get("id")?.as_u64()?,
        sender: sender(row)?,
        title: text(row, "title")?,
        body: tagged_body(row).or_else(|| text(row, "body")),
        key: text(row, "key"),
        requested_severity: Severity::from(
            text(row, "requestedSeverity")
                .as_deref()
                .unwrap_or(&severity),
        ),
        severity: Severity::from(&severity),
        state: State::from(&text(row, "state")?),
        muted: row.get("muted").and_then(Value::as_bool) == Some(true),
        rate_limited: text(row, "rateLimited").unwrap_or_else(|| "none".into()),
        created_ms: row.get("createdAt")?.as_i64()?,
        updated_ms: row.get("updatedAt").and_then(Value::as_i64).unwrap_or(0),
        read_ms: row.get("readAt").and_then(Value::as_i64),
        resolved_ms: row.get("resolvedAt").and_then(Value::as_i64),
        resolution: text(row, "resolution"),
        label: text(row, "prefixLabel"),
        attachments: row
            .get("attachments")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(attachment)
            .collect(),
        message: row.get("message").and_then(said_in),
    })
}

/// A notice's `message`. One this app can't read leaves the notice as a
/// plain notice, which alerts as one would.
fn said_in(value: &Value) -> Option<SaidIn> {
    if value.is_null() {
        return None;
    }
    let read = || {
        Some(SaidIn {
            runner: text(value, "runner")?,
            harness: text(value, "harness")?,
            session: text(value, "sessionId")?,
            call_key: text(value, "callKey")?,
            deliver: text(value, "deliver")?,
        })
    };
    let said = read();
    if said.is_none() {
        log_line!("notices: left out a message locator this app can't read: {value}");
    }
    said
}

fn mute(row: &Value) -> Option<Mute> {
    Some(Mute {
        id: row.get("muteId")?.as_u64()?,
        sender: sender(row)?,
        prefix: text(row, "prefix"),
        label: text(row, "prefixLabel"),
        until_ms: row.get("until").and_then(Value::as_i64),
    })
}

/// Rows of `field` in `value` that `read` can make sense of; each one it
/// can't is logged and left out.
fn rows<T>(value: &Value, field: &str, read: fn(&Value) -> Option<T>) -> Vec<T> {
    value
        .get(field)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let read = read(row);
            if read.is_none() {
                crate::log_line!("notices: left out a {field} row this app cannot read: {row}");
            }
            read
        })
        .collect()
}

fn page_of(value: &Value) -> Page {
    Page {
        notices: rows(value, "notices", notice),
        mutes: rows(value, "mutes", mute),
        next_cursor: text(value, "nextCursor"),
    }
}

/// A `notice.list` reply as its page.
pub fn page(body: &[u8]) -> Result<Page, String> {
    let value: Value =
        super::decode(body).map_err(|error| format!("notices this app cannot read: {error}"))?;
    Ok(page_of(&value))
}

/// The first page a `notice.watch` notice carries, when it carries one. The
/// watch has one entity, `notices`, whose row is the whole first page.
pub fn watched_page(notice: &Value) -> Option<Page> {
    notice
        .get("changed")?
        .as_array()?
        .first()
        .and_then(|changed| changed.get("row"))
        .map(page_of)
}

/// The `notice.list` params for the page after `cursor`, or the first.
pub fn list_params(cursor: Option<&str>) -> Value {
    match cursor {
        Some(cursor) => serde_json::json!({ "cursor": cursor }),
        None => serde_json::json!({}),
    }
}

/// A bounded bulk mark uses the same operation as a single notice mark.
pub fn read_through_params(through_ms: i64) -> Value {
    serde_json::json!({"throughMs": through_ms})
}

/// A receipt confirms the mark only if it answers the cutoff we requested.
pub fn read_through_confirmed(body: &[u8], through_ms: i64) -> bool {
    super::decode::<Value>(body).is_ok_and(|reply| {
        reply.get("throughMs").and_then(Value::as_i64) == Some(through_ms)
            && reply.get("readCount").and_then(Value::as_u64).is_some()
    })
}

/// Asks for a larger page than the panel needs so older marks take fewer reads.
pub fn read_walk_params(cursor: Option<&str>) -> Value {
    let mut params = list_params(cursor);
    params["limit"] = 200.into();
    params
}

/// The unread ids on a page of the walk, and its next cursor. Unlike the
/// panel's display decoder, the walk cannot skip a row it cannot read.
pub fn read_walk_page(body: &[u8], through_ms: i64) -> Result<(Vec<u64>, Option<String>), String> {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct WalkPage {
        notices: Vec<WalkRow>,
        next_cursor: Option<String>,
    }
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct WalkRow {
        id: u64,
        state: String,
        updated_at: i64,
    }
    let page: WalkPage =
        super::decode(body).map_err(|error| format!("notices this app cannot read: {error}"))?;
    let ids = page
        .notices
        .into_iter()
        .filter(|row| row.state == "unread" && row.updated_at <= through_ms)
        .map(|row| row.id)
        .collect();
    Ok((ids, page.next_cursor))
}

/// How long a mute lasts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum For {
    Day,
    Week,
    Good,
}

impl For {
    fn name(self) -> &'static str {
        match self {
            For::Day => "1d",
            For::Week => "7d",
            For::Good => "forever",
        }
    }
}

/// Something the person does with a notice, as Prefrontal takes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Read(u64),
    Dismiss(u64),
    /// Mutes the notice's whole sender, or with `kind` only the notice's
    /// kind from it.
    Mute {
        notice: u64,
        kind: bool,
        length: For,
    },
    Unmute(u64),
}

impl Action {
    pub fn op(&self) -> super::Op {
        match self {
            Action::Read(_) => super::Op::CoreNoticeRead,
            Action::Dismiss(_) => super::Op::CoreNoticeDismiss,
            Action::Mute { .. } => super::Op::CoreNoticeMute,
            Action::Unmute(_) => super::Op::CoreNoticeUnmute,
        }
    }

    pub fn params(&self) -> Value {
        match self {
            Action::Read(id) | Action::Dismiss(id) => serde_json::json!({ "noticeId": id }),
            Action::Mute {
                notice,
                kind,
                length,
            } => serde_json::json!({
                "duration": length.name(),
                "noticeId": notice,
                "scope": if *kind { "prefix" } else { "sender" },
            }),
            Action::Unmute(id) => serde_json::json!({ "muteId": id }),
        }
    }
}

/// Why Prefrontal refused an action or a read, in words for the person:
/// Prefrontal's own message, which is written for them, or the code when it
/// sent none.
pub fn refusal(code: &str, message: &str) -> String {
    if message.trim().is_empty() {
        format!(
            "{module} refused this ({code}).",
            module = crate::module_names::PREFRONTAL
        )
    } else {
        message.to_string()
    }
}

/// Why a notice action was refused, in words chosen by the app.
pub fn action_refusal(op: Op, refusal: &subc_protocol::ErrorBody) -> String {
    super::log_write_refusal("prefrontal", op.name(), refusal);
    super::refusal_words(refusal.detail.as_ref(), "This computer refused it.").into()
}

/// The first page of the person's notices: the one row of Prefrontal's notice
/// watch, whose id is `notices`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FirstPage(pub Page);

impl Keyed for FirstPage {
    fn key(&self) -> &str {
        "notices"
    }
}

fn full(body: &[u8]) -> Result<Update<FirstPage>, String> {
    Ok(Update::All {
        rows: vec![FirstPage(page(body)?)],
        at: None,
    })
}

fn row(value: Value) -> Result<FirstPage, String> {
    Ok(FirstPage(page_of(&value)))
}

/// Prefrontal's watch of the person's notices, for [`super::snapshot::follow`].
pub fn source() -> Source<FirstPage> {
    Source {
        label: "notices",
        what: "the notices",
        watch: Op::CoreNoticeWatch,
        read: Op::CoreNoticeList,
        full,
        row,
        key: "id",
    }
}

/// The person's notices as the app holds them: the first page as the watch
/// last sent it, and the older pages the person read on to.
#[derive(Default)]
pub struct Notices {
    pub first: Snapshot<FirstPage>,
    /// The notices listed after the first page's, in order: those newer ones
    /// pushed off it while the older pages are held, then those pages. None
    /// that the first page holds.
    older: Vec<Notice>,
    /// Where the next older page starts, once one was asked for; before
    /// that, the first page's.
    older_cursor: Option<String>,
    /// The read of an older page that is on its way, by its number.
    reading: Option<u64>,
    /// A failed read can be tried again by the person, but not on every poll.
    older_failed: bool,
    /// Cursors already answered in the current set of older pages.
    older_seen: HashSet<String>,
    /// A page already on its way can still list notices before a bulk mark.
    reading_marked_through: Option<i64>,
    /// How many older pages were asked for, which numbers the next.
    reads: u64,
    /// Notices the person dismissed here, kept out until the watch's first
    /// page leaves them out too, and until no older page is on its way that
    /// could still list them.
    dismissed: HashSet<u64>,
    /// Notices the person read here, shown read until the watch agrees, and
    /// until no older page is on its way that could still say unread.
    read_here: HashSet<u64>,
}

/// The notices of the first page `before` that newer ones pushed off it when
/// the page became `now`. The page lists the most recently changed first, so
/// they stood below the one that ends it now. Any other that is missing was
/// dismissed elsewhere or expired; where that made room, the page ends with a
/// notice from below it, and none was pushed off. None when no notice kept
/// its place: what stands between the two pages isn't known.
fn pushed_off<'a>(before: &'a [Notice], now: &[Notice]) -> Option<Vec<&'a Notice>> {
    if before.is_empty() {
        return Some(Vec::new());
    }
    let kept_at = |notice: &Notice| {
        before
            .iter()
            .position(|held| held.id == notice.id && held.updated_ms == notice.updated_ms)
    };
    let Some(end) = now.last().and_then(kept_at) else {
        return now
            .iter()
            .any(|notice| kept_at(notice).is_some())
            .then(Vec::new);
    };
    let gone = |notice: &&Notice| now.iter().all(|held| held.id != notice.id);
    Some(before[end + 1..].iter().filter(gone).collect())
}

impl Notices {
    fn first_page(&self) -> Option<&Page> {
        self.first.rows.get("notices").map(|first| &first.0)
    }

    fn held_rows(&self) -> impl Iterator<Item = &Notice> {
        self.first_page()
            .into_iter()
            .flat_map(|page| &page.notices)
            .chain(&self.older)
    }

    /// The newest timestamp the list has shown, even if its row is already read.
    pub fn newest_update(&self) -> Option<i64> {
        self.held_rows().map(|notice| notice.updated_ms).max()
    }

    /// Whether a loaded notice is unread, optionally including muted ones.
    pub fn has_unread(&self, include_muted: bool) -> bool {
        self.held_rows().any(|notice| {
            notice.state == State::Unread
                && (include_muted || !notice.muted)
                && !self.read_here.contains(&notice.id)
                && !self.dismissed.contains(&notice.id)
        })
    }

    /// Updates the held rows after the service confirms a bulk mark. The
    /// service's unread count still comes from its own feed.
    pub fn took_read_through(&mut self, through_ms: i64) {
        if self.reading.is_some() {
            self.reading_marked_through = self.reading_marked_through.max(Some(through_ms));
        }
        let is_marked =
            |notice: &Notice| notice.state == State::Unread && notice.updated_ms <= through_ms;
        if let Some(first) = self.first.rows.get("notices") {
            self.read_here.extend(
                first
                    .0
                    .notices
                    .iter()
                    .filter(|n| is_marked(n))
                    .map(|n| n.id),
            );
        }
        for notice in self.older.iter_mut().filter(|n| is_marked(n)) {
            notice.state = State::Read;
        }
    }

    /// Whether the first page was read.
    pub fn read(&self) -> bool {
        self.first.read
    }

    /// Every notice held, the most recently changed first: the first page,
    /// then the older pages read, each once.
    pub fn list(&self) -> Vec<Notice> {
        let mut seen = HashSet::new();
        self.first_page()
            .map(|page| page.notices.as_slice())
            .unwrap_or_default()
            .iter()
            .chain(&self.older)
            .filter(|notice| !self.dismissed.contains(&notice.id) && seen.insert(notice.id))
            .map(|notice| {
                let mut notice = notice.clone();
                if notice.state == State::Unread && self.read_here.contains(&notice.id) {
                    notice.state = State::Read;
                }
                notice
            })
            .collect()
    }

    /// The mutes in force.
    pub fn mutes(&self) -> Vec<Mute> {
        self.first_page()
            .map(|page| page.mutes.clone())
            .unwrap_or_default()
    }

    /// The notices the person hasn't read or dismissed, that no mute covers.
    pub fn unread(&self) -> Vec<Notice> {
        self.list()
            .into_iter()
            .filter(|notice| notice.state == State::Unread && !notice.muted)
            .collect()
    }

    /// Applies what the watch sent. What the person did here stays shown
    /// until the watch's first page agrees. While older pages are held, the
    /// notices the new first page has no room for stay listed ahead of them:
    /// the older pages start after where the first page used to end. Returns
    /// whether the held page, an older notice or the cursor changed.
    pub fn apply(&mut self, update: Update<FirstPage>) -> bool {
        let cursor = self.more_cursor();
        let before = self
            .holds_older()
            .then(|| self.first_page().map(|page| page.notices.clone()))
            .flatten();
        let changed = self.first.apply(update);
        if changed && let Some(before) = before {
            self.follow_first(&before);
        }
        let reading = self.reading.is_some();
        let first: Vec<(u64, bool)> = self
            .first_page()
            .map(|page| {
                page.notices
                    .iter()
                    .map(|n| (n.id, n.state == State::Unread))
                    .collect()
            })
            .unwrap_or_default();
        self.dismissed
            .retain(|id| reading || first.iter().any(|(held, _)| held == id));
        self.read_here
            .retain(|id| reading || first.contains(&(*id, true)));
        changed || cursor != self.more_cursor()
    }

    /// Fits the older notices to a first page that was `before` until now.
    fn follow_first(&mut self, before: &[Notice]) {
        let Some(now) = self.first_page() else { return };
        // A page with nothing after it is the whole list.
        let pushed = now
            .next_cursor
            .is_some()
            .then(|| pushed_off(before, &now.notices))
            .flatten();
        let Some(pushed) = pushed else {
            self.let_go_older();
            return;
        };
        let on_first: HashSet<u64> = now.notices.iter().map(|notice| notice.id).collect();
        let pushed: Vec<Notice> = pushed
            .into_iter()
            .filter_map(|notice| self.as_done_here(notice.clone()))
            .collect();
        // An older copy of a notice on either page is out of date.
        self.older.retain(|held| {
            !on_first.contains(&held.id) && pushed.iter().all(|notice| notice.id != held.id)
        });
        self.older.splice(0..0, pushed);
    }

    /// `notice` as the person left it here, or none once they dismissed it.
    fn as_done_here(&self, mut notice: Notice) -> Option<Notice> {
        if self.dismissed.contains(&notice.id) {
            return None;
        }
        if notice.state == State::Unread && self.read_here.contains(&notice.id) {
            notice.state = State::Read;
        }
        Some(notice)
    }

    /// What Prefrontal's answer to `action` changes in what the app shows,
    /// before the watch brings it: a read or dismissed notice shows so
    /// at once. The watch never speaks of an older notice, so its copy here
    /// is changed for good.
    pub fn took(&mut self, action: &Action) {
        match action {
            Action::Read(id) => {
                self.read_here.insert(*id);
                for notice in self.older.iter_mut().filter(|notice| notice.id == *id) {
                    if notice.state == State::Unread {
                        notice.state = State::Read;
                    }
                }
            }
            Action::Dismiss(id) => {
                self.dismissed.insert(*id);
                self.older.retain(|notice| notice.id != *id);
            }
            // A mute's flags on the notices come with the watch's next page.
            Action::Mute { .. } | Action::Unmute(_) => {}
        }
    }

    /// The cursor of the next older page to read, when there is one and none
    /// is being read. Checks only, so a view may ask on every draw.
    pub fn more_cursor(&self) -> Option<String> {
        if self.reading.is_some() {
            return None;
        }
        self.next_older()
    }

    /// Where the next older page starts, also while one is being read.
    fn next_older(&self) -> Option<String> {
        match &self.older_cursor {
            Some(cursor) => Some(cursor.clone()),
            None => self.first_page()?.next_cursor.clone(),
        }
    }

    /// Records that the older page after the cursor is being read, and
    /// returns the number its answer comes back under ([`Self::more`]).
    pub fn reading_more(&mut self) -> u64 {
        // Kept from now on: the first page's own moves with each new notice.
        self.older_cursor = self.next_older();
        self.older_failed = false;
        self.reads += 1;
        self.reading = Some(self.reads);
        self.reads
    }

    /// Takes the older page that read `read` brought, or its failure. A read
    /// whose pages were let go since brings nothing.
    pub fn more(&mut self, read: u64, page: Result<Page, String>) {
        if self.reading != Some(read) {
            return;
        }
        self.reading = None;
        let marked_through = self.reading_marked_through.take();
        match page {
            Ok(page) => {
                if let Some(cursor) = self.older_cursor.take() {
                    self.older_seen.insert(cursor);
                }
                let held: HashSet<u64> = self
                    .first_page()
                    .into_iter()
                    .flat_map(|page| &page.notices)
                    .chain(&self.older)
                    .map(|notice| notice.id)
                    .collect();
                let new: Vec<Notice> = page
                    .notices
                    .into_iter()
                    .filter(|notice| !held.contains(&notice.id))
                    .filter_map(|notice| self.as_done_here(notice))
                    .map(|mut notice| {
                        if notice.state == State::Unread
                            && marked_through.is_some_and(|through| notice.updated_ms <= through)
                        {
                            notice.state = State::Read;
                        }
                        notice
                    })
                    .collect();
                self.older.extend(new);
                // None at the end; an empty string never comes from Prefrontal.
                self.older_cursor = Some(
                    page.next_cursor
                        .filter(|cursor| !self.older_seen.contains(cursor))
                        .unwrap_or_default(),
                );
            }
            Err(reason) => {
                self.older_failed = true;
                crate::log_line!("notices: an older page: {reason}");
                // With nothing held after the first page, its own cursor is
                // where to go on.
                if self.older.is_empty() && self.older_seen.is_empty() {
                    self.older_cursor = None;
                }
            }
        }
    }

    /// Whether anything of the pages after the first is held or on its way.
    pub fn holds_older(&self) -> bool {
        self.reading.is_some()
            || self.older_cursor.is_some()
            || !self.older.is_empty()
            || self.older_failed
    }

    /// Lets go of every page but the first, which would otherwise grow for as
    /// long as the app runs. Reading on starts after the first page again.
    pub fn let_go_older(&mut self) {
        self.older.clear();
        self.older_cursor = None;
        self.reading = None;
        self.reading_marked_through = None;
        self.older_failed = false;
        self.older_seen.clear();
    }

    /// Whether there are older notices to read.
    pub fn has_more(&self) -> bool {
        self.more_cursor().is_some_and(|cursor| !cursor.is_empty())
    }

    /// Whether the Unread filter may still find a row in older pages.
    pub fn searching_older(&self) -> bool {
        !self.older_failed && (self.reading.is_some() || self.has_more())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn samples() -> Vec<Value> {
        let file: Value = serde_json::from_str(fixture!("notice-app-v1/notice-app.json")).unwrap();
        file["samples"].as_array().unwrap().clone()
    }

    fn reply(sample: &Value) -> Vec<u8> {
        serde_json::to_vec(&sample["reply"]).unwrap()
    }

    #[test]
    fn read_walk_uses_recorded_updated_at_and_rejects_an_unknown_cutoff() {
        let samples = samples();
        assert_eq!(
            read_walk_page(&reply(&samples[0]), 10).unwrap(),
            (vec![1], None)
        );
        assert_eq!(
            read_walk_page(&reply(&samples[0]), 9).unwrap(),
            (vec![], None)
        );
        let mut malformed = samples[0].clone();
        malformed["reply"]["result"]["notices"][0]["updatedAt"] = Value::Null;
        assert!(read_walk_page(&reply(&malformed), 10).is_err());
    }

    #[test]
    fn applying_notice_pages_reports_changes_to_rows_mutes_status_and_cursor() {
        let mut held = Notices::default();
        let samples = samples();
        let first = page(&reply(&samples[0])).unwrap();
        let full = |page| Update::All {
            rows: vec![FirstPage(page)],
            at: None,
        };
        let refused = || Update::Failed("The notice read timed out.".into());
        assert!(held.apply(full(first.clone())));
        assert!(!held.apply(full(first.clone())));
        assert!(held.apply(refused()));
        assert!(!held.apply(refused()));
        assert!(held.apply(full(first.clone())), "success clears failure");
        let muted = page(&reply(&samples[5])).unwrap();
        assert!(held.apply(full(muted.clone())), "noticed read and mute");
        assert!(!held.apply(full(muted.clone())));
        let paged = Page {
            next_cursor: Some("older".into()),
            ..muted
        };
        assert!(held.apply(full(paged.clone())), "cursor only");
        assert!(!held.apply(full(paged)));
        assert!(held.apply(full(Page::default())), "emptied list");
        assert!(!held.apply(full(Page::default())));
        assert!(
            Notices::default().apply(full(Page::default())),
            "first empty list"
        );
    }

    #[test]
    fn a_tagged_message_is_taken_only_when_its_tags_are_known() {
        let mut row = samples()[0]["reply"]["result"]["notices"][0].clone();
        let tagged = r#"<LinkCard href="https://example.test/" title="The guide" />"#;
        let plain = "The guide (example.test)";
        row["body"] = plain.into();
        let mut body = |member: Value| {
            row["taggedBody"] = member;
            notice(&row).unwrap().body.unwrap()
        };
        for (member, shown) in [
            (Value::Null, plain),
            (json!({"text": tagged, "dialect": "rich-ui/1"}), tagged),
            (json!({"text": tagged, "dialect": "rich-ui/2"}), plain),
            (
                json!({"text": tagged, "richUi": {"dialect": "1.0"}}),
                tagged,
            ),
            (json!({"text": tagged, "richUi": {"dialect": "2.0"}}), plain),
            (json!({"text": tagged}), plain),
            (json!({"dialect": "rich-ui/1"}), plain),
        ] {
            assert_eq!(body(member.clone()), shown, "{member}");
        }
    }

    #[test]
    fn a_recorded_link_card_is_kept_beside_its_plain_title() {
        let file: Value =
            serde_json::from_str(fixture!("say-notice-app-v1.1/say-notice-app.json")).unwrap();
        let page = page(&serde_json::to_vec(&json!({"result": file["list"]["reply"]})).unwrap());
        let notices = page.unwrap().notices;
        let body = |id| {
            let notice = notices.iter().find(|notice| notice.id == id).unwrap();
            (notice.title.as_str(), notice.body.as_deref().unwrap())
        };
        assert_eq!(
            body(3),
            (
                "Report is saved: Read the report (example.test)",
                "Report is saved: <LinkCard href=\"https://example.test/reports/7\" title=\"Read the report\" />"
            )
        );
        assert_eq!(body(2), ("Build needs input", "Build needs input"));
    }

    #[test]
    fn a_page_reads_its_notices_and_mutes() {
        let samples = samples();
        let first = page(&reply(&samples[0])).unwrap();
        let notice = &first.notices[0];
        assert_eq!(notice.id, 1);
        assert_eq!(notice.title, "fixture");
        assert_eq!(notice.sender.kind, "agent");
        assert_eq!(notice.severity, Severity::Attention);
        assert_eq!(notice.state, State::Unread);
        assert_eq!(notice.kind(), Some("host"));
        assert_eq!(notice.body, None, "a null body is none, not empty text");
        assert!(first.mutes.is_empty());
        assert_eq!(first.next_cursor, None);
        // After the mute and the read, the same notice reads as read and
        // muted, with the mute listed.
        let later = page(&reply(&samples[5])).unwrap();
        assert_eq!(later.notices[0].state, State::Read);
        assert_eq!(later.notices[0].read_ms, Some(20));
        assert!(later.notices[0].muted);
        let mute = &later.mutes[0];
        assert_eq!((mute.id, mute.prefix.as_deref()), (1, Some("host")));
        assert_eq!(mute.until_ms, Some(86_400_020));
        let mut held = Notices::default();
        held.apply(Update::All {
            rows: vec![FirstPage(later)],
            at: None,
        });
        assert!(
            held.unread().is_empty(),
            "a read, muted notice isn't unread"
        );
    }

    /// A mute of a system kind Prefrontal has words for carries them, in the
    /// reply to the mute and in the page that lists it.
    #[test]
    fn a_system_kind_mute_carries_core_s_words_for_the_kind() {
        let samples = samples();
        let listed = page(&reply(&samples[18])).unwrap();
        let mute = &listed.mutes[0];
        assert_eq!(mute.prefix.as_deref(), Some("exec"));
        assert_eq!(mute.label.as_deref(), Some("stuck work"));
        // An agent's kind has no words from Prefrontal.
        let agents = page(&reply(&samples[5])).unwrap();
        assert_eq!(agents.mutes[0].label, None);
    }

    /// A system notice of a kind Prefrontal knows carries its words for the
    /// kind, which the panel shows in place of the key's prefix; an agent's
    /// notice carries none.
    #[test]
    fn a_system_notice_names_its_kind_in_words() {
        let samples = samples();
        let stuck = page(&reply(&samples[15])).unwrap().notices[0].clone();
        assert_eq!(stuck.sender.kind, "system");
        assert_eq!(stuck.label.as_deref(), Some("stuck work"));
        assert_eq!(stuck.kind(), Some("exec"));
        assert_eq!(stuck.kind_words(), Some("stuck work"));
        let agent = page(&reply(&samples[0])).unwrap().notices[0].clone();
        assert_eq!(agent.label, None);
        assert_eq!(agent.kind_words(), Some("host"));
    }

    fn first_page_of(ids: &[u64], next: Option<&str>) -> Page {
        let template = page(&reply(&samples()[0])).unwrap().notices[0].clone();
        Page {
            notices: ids
                .iter()
                .map(|id| Notice {
                    id: *id,
                    ..template.clone()
                })
                .collect(),
            mutes: Vec::new(),
            next_cursor: next.map(str::to_string),
        }
    }

    fn held_ids(notices: &Notices) -> Vec<u64> {
        notices.list().iter().map(|n| n.id).collect()
    }

    #[test]
    fn older_pages_follow_the_first_and_each_notice_shows_once() {
        let mut notices = Notices::default();
        notices.apply(Update::All {
            rows: vec![FirstPage(first_page_of(&[9, 8], Some("c1")))],
            at: None,
        });
        assert_eq!(notices.more_cursor().as_deref(), Some("c1"));
        let read = notices.reading_more();
        assert_eq!(
            notices.more_cursor(),
            None,
            "one older page is read at a time"
        );
        notices.more(read, Ok(first_page_of(&[7, 6], None)));
        assert_eq!(held_ids(&notices), [9, 8, 7, 6]);
        assert!(!notices.has_more(), "the last page ends the list");
        // A notice that changed moves to the first page, and shows only
        // there. The one it pushed off the page follows it.
        show(&mut notices, first_page_of(&[6, 9], Some("c1")));
        assert_eq!(held_ids(&notices), [6, 9, 8, 7]);
    }

    fn show(notices: &mut Notices, page: Page) {
        notices.apply(Update::All {
            rows: vec![FirstPage(page)],
            at: None,
        });
    }

    /// Notices `9` and `8` on the first page and `7` and `6` after it, with
    /// more to read from `c2`.
    fn two_pages() -> Notices {
        let mut notices = Notices::default();
        show(&mut notices, first_page_of(&[9, 8], Some("c1")));
        let read = notices.reading_more();
        notices.more(read, Ok(first_page_of(&[7, 6], Some("c2"))));
        notices
    }

    #[test]
    fn notices_pushed_off_the_first_page_stay_ahead_of_the_older_ones() {
        let mut notices = two_pages();
        show(&mut notices, first_page_of(&[10, 9], Some("c3")));
        show(&mut notices, first_page_of(&[11, 10], Some("c4")));
        assert_eq!(held_ids(&notices), [11, 10, 9, 8, 7, 6]);
        assert_eq!(notices.more_cursor().as_deref(), Some("c2"));
        // One dismissed on the phone made room for the next from below.
        show(&mut notices, first_page_of(&[11, 9], Some("c5")));
        assert_eq!(held_ids(&notices), [11, 9, 8, 7, 6]);
        assert_eq!(notices.more_cursor().as_deref(), Some("c2"));
        // Of a page that shares nothing with the last, what stands between
        // them isn't known: reading on starts after the first page again.
        show(&mut notices, first_page_of(&[40, 39], Some("c6")));
        assert_eq!(held_ids(&notices), [40, 39]);
        assert_eq!(notices.more_cursor().as_deref(), Some("c6"));
    }

    #[test]
    fn a_notice_pushed_off_while_the_first_older_page_is_read_stays_listed() {
        let mut notices = Notices::default();
        show(&mut notices, first_page_of(&[9, 8], Some("c1")));
        let read = notices.reading_more();
        show(&mut notices, first_page_of(&[10, 9], Some("c2")));
        notices.more(read, Err("The read timed out.".into()));
        assert_eq!(held_ids(&notices), [10, 9, 8]);
        // The next try goes on after 8, not after 9.
        assert_eq!(notices.more_cursor().as_deref(), Some("c1"));
        let read = notices.reading_more();
        notices.more(read, Ok(first_page_of(&[7], None)));
        assert_eq!(held_ids(&notices), [10, 9, 8, 7]);
    }

    #[test]
    fn an_older_page_already_on_its_way_does_not_undo_a_confirmed_bulk_mark() {
        let mut notices = Notices::default();
        show(&mut notices, first_page_of(&[9, 8], Some("older")));
        let read = notices.reading_more();
        let mut late = first_page_of(&[7, 6], None);
        late.notices[0].updated_ms = 9;
        late.notices[1].updated_ms = 11;
        notices.took_read_through(10);
        notices.more(read, Ok(late));
        let listed = notices.list();
        assert_eq!(listed[2].state, State::Read);
        assert_eq!(listed[3].state, State::Unread);
    }

    #[test]
    fn an_older_notice_dismissed_or_read_here_stays_so_as_new_ones_arrive() {
        let mut notices = two_pages();
        notices.took(&Action::Dismiss(7));
        notices.took(&Action::Read(6));
        for page in [&[10, 9], &[11, 10]] {
            show(&mut notices, first_page_of(page, Some("c3")));
        }
        assert_eq!(held_ids(&notices), [11, 10, 9, 8, 6]);
        let unread: Vec<u64> = notices.unread().iter().map(|n| n.id).collect();
        assert_eq!(unread, [11, 10, 9, 8]);
        // A page asked for before the dismissal can still list the notice.
        let read = notices.reading_more();
        notices.took(&Action::Dismiss(8));
        show(&mut notices, first_page_of(&[12, 11], Some("c4")));
        notices.more(read, Ok(first_page_of(&[8, 5], None)));
        assert_eq!(held_ids(&notices), [12, 11, 10, 9, 6, 5]);
    }

    #[test]
    fn older_pages_let_go_are_read_again_and_a_late_one_brings_nothing() {
        let mut notices = two_pages();
        let late = notices.reading_more();
        notices.let_go_older();
        assert!(!notices.holds_older());
        notices.more(late, Ok(first_page_of(&[5, 4], None)));
        assert_eq!(held_ids(&notices), [9, 8]);
        assert_eq!(notices.more_cursor().as_deref(), Some("c1"));
    }

    #[test]
    fn what_the_person_did_here_shows_until_the_watch_agrees() {
        let mut notices = Notices::default();
        notices.apply(Update::All {
            rows: vec![FirstPage(first_page_of(&[2, 1], None))],
            at: None,
        });
        notices.took(&Action::Read(2));
        notices.took(&Action::Dismiss(1));
        let shown = notices.list();
        assert_eq!(shown.len(), 1, "the dismissed notice leaves at once");
        assert_eq!(
            shown[0].state,
            State::Read,
            "the read one shows read at once"
        );
        // A watch page sent before Prefrontal took the actions still says
        // unread and still lists the dismissed one: what was done here holds.
        notices.apply(Update::All {
            rows: vec![FirstPage(first_page_of(&[2, 1], None))],
            at: None,
        });
        assert_eq!(held_ids(&notices), [2]);
        assert_eq!(notices.list()[0].state, State::Read);
        // Once the watch leaves the dismissed notice out, it is forgotten, so
        // a notice later sent again with the same id would show.
        notices.apply(Update::All {
            rows: vec![FirstPage(first_page_of(&[2], None))],
            at: None,
        });
        notices.apply(Update::All {
            rows: vec![FirstPage(first_page_of(&[2, 1], None))],
            at: None,
        });
        assert_eq!(held_ids(&notices), [2, 1]);
    }

    #[test]
    fn actions_send_what_core_recorded() {
        let samples = samples();
        let sent = |index: usize, action: Action| {
            assert_eq!(samples[index]["request"]["method"], action.op().name());
            assert_eq!(samples[index]["request"]["params"], action.params());
        };
        sent(1, Action::Read(1));
        sent(
            3,
            Action::Mute {
                notice: 1,
                kind: true,
                length: For::Day,
            },
        );
        sent(6, Action::Unmute(1));
        sent(8, Action::Dismiss(1));
        // Repeating an action answers the same.
        assert_eq!(samples[1]["reply"], samples[2]["reply"]);
        assert_eq!(samples[8]["reply"], samples[9]["reply"]);
    }

    #[test]
    fn a_refusal_reads_in_cores_words_and_a_bad_row_is_left_out() {
        let samples = samples();
        let error = &samples[10]["reply"]["error"];
        assert_eq!(
            refusal(
                error["code"].as_str().unwrap(),
                error["message"].as_str().unwrap()
            ),
            "This notice no longer exists: it was deleted or has expired."
        );
        assert_eq!(
            refusal("notice.x", ""),
            "Agent Coordination refused this (notice.x)."
        );
        let mut body: Value = samples[0]["reply"].clone();
        let good = body["result"]["notices"][0].clone();
        let mut bad = good.clone();
        bad.as_object_mut().unwrap().remove("title");
        body["result"]["notices"] = serde_json::json!([bad, good]);
        let read = page(&serde_json::to_vec(&body).unwrap()).unwrap();
        assert_eq!(
            read.notices.len(),
            1,
            "the unreadable row is left out, the other kept"
        );
    }

    /// A `changes` notice built around the sample's real page, in the shape
    /// Prefrontal's watch sends: one entity, `notices`, whose row is the whole
    /// first page. The samples have no recorded `changes` notice yet.
    #[test]
    fn the_watch_carries_the_whole_first_page() {
        let samples = samples();
        let row = samples[5]["reply"]["result"].clone();
        let notice = serde_json::json!({
            "kind": "changes",
            "cursor": { "incarnation": "i", "seq": 2, "scope": null },
            "changed": [{ "row": row, "version": 2 }],
            "ids": ["notices"],
            "asOf": { "incarnation": "i", "seq": 2 },
        });
        let page = watched_page(&notice).unwrap();
        assert_eq!(page.notices[0].state, State::Read);
        assert_eq!(
            page.mutes.len(),
            1,
            "a mute and the muted flags arrive together"
        );
        let watch: Value =
            serde_json::from_str(fixture!("notice-app-v1/notice-watch.json")).unwrap();
        assert_eq!(
            watched_page(&watch["reply"]),
            None,
            "the opening resync carries no page"
        );
    }

    /// A module's notice, Callosum's being the first, reads with the module
    /// as its sender and no Alfonso as its subject, in a list read, a mute
    /// and a page the watch carries, as `module-notice-vectors-v1` records.
    #[test]
    fn a_modules_notice_names_the_module_as_its_sender() {
        let file: Value =
            serde_json::from_str(fixture!("module-notice-vectors-v1/module-notice.json")).unwrap();
        let sample = |name: &str| {
            let found = file["samples"]
                .as_array()
                .unwrap()
                .iter()
                .find(|sample| sample["name"] == name)
                .unwrap();
            // Prefrontal wraps every reply in `result`, which the sample
            // records already taken off.
            serde_json::to_vec(&serde_json::json!({ "result": found["result"] })).unwrap()
        };
        let listed = page(&sample("app-list")).unwrap();
        let sender = &listed.notices[0].sender;
        assert_eq!(sender.kind, "module");
        assert_eq!(sender.id, "reserved:callosum");
        assert_eq!(sender.name, "Callosum");
        assert_eq!(sender.subject, None);
        let muted = page(&sample("app-list-muted")).unwrap();
        assert_eq!(muted.mutes[0].sender.kind, "module");
        assert!(muted.notices[0].muted);
        let watch: Value =
            serde_json::from_str(fixture!("module-notice-vectors-v1/notice-watch.json")).unwrap();
        let carried = serde_json::to_vec(
            &serde_json::json!({ "result": watch["changes"][1]["changed"][0]["row"] }),
        )
        .unwrap();
        let carried = page(&carried).unwrap();
        assert_eq!(carried.notices[0].sender.name, "Callosum");
    }

    /// A flow's notice names the flow as its sender and its author as the
    /// Alfonso it comes from, in a list read and on the watch alike.
    #[test]
    fn a_flows_notice_comes_from_its_author() {
        use super::super::snapshot::{Notice as Told, notice as told};
        let samples: Value =
            serde_json::from_str(fixture!("flow-notice-v1/flow-notice.json")).unwrap();
        let read = samples["samples"]
            .as_array()
            .unwrap()
            .iter()
            .find(|sample| sample["name"] == "app-read")
            .unwrap();
        let listed = notice(&read["result"]["notices"][0]).expect("the flow's notice reads");
        let watch: Value =
            serde_json::from_str(fixture!("flow-notice-v1/notice-watch.json")).unwrap();
        let change = serde_json::to_vec(&numbered(watch["changes"][0].clone(), 2)).unwrap();
        let (Told::Changes(update), unreadable) = told(&change, "id", row).unwrap() else {
            panic!("a change notice read as something else");
        };
        assert!(unreadable.is_empty());
        let mut notices = Notices::default();
        notices.apply(Update::All {
            rows: vec![FirstPage(Page::default())],
            at: None,
        });
        notices.apply(update);
        let watched = notices.list()[0].clone();
        for (notice, flow, author) in [
            (&listed, "flow-x", "ag_test"),
            (&watched, "flow-watch", "ag_flow_author"),
        ] {
            assert_eq!(notice.sender.kind, "flow");
            assert_eq!(notice.sender.id, flow);
            assert_eq!(notice.sender.name, "TEST (flow: Nightly build check)");
            assert_eq!(notice.sender.subject.as_deref(), Some(author));
            assert_eq!(notice.sender.agent(), author);
        }
    }

    /// A recorded watch notice with numbers where the recording wrote null.
    /// Prefrontal's sample recorder writes every sequence number and version as
    /// null, so its files don't change with how many commits a test made; a
    /// live watch sends integers, which the decoder requires.
    fn numbered(mut notice: Value, seq: u64) -> Value {
        for point in ["asOf", "cursor"] {
            if notice[point].is_object() {
                notice[point]["seq"] = seq.into();
            }
        }
        if let Some(changed) = notice["changed"].as_array_mut() {
            for row in changed {
                row["version"] = seq.into();
            }
        }
        notice
    }

    /// The recorded watch, through the decoder that follows it: the opening
    /// resync starts over, and each change replaces the first page whole.
    #[test]
    fn the_recorded_watch_sends_the_first_page_each_time() {
        use super::super::snapshot::{Notice as Told, notice as told};
        let file: Value =
            serde_json::from_str(fixture!("notice-app-v1/notice-watch.json")).unwrap();
        let opening = serde_json::to_vec(&numbered(file["reply"].clone(), 1)).unwrap();
        assert!(matches!(
            told(&opening, "id", row).unwrap().0,
            Told::StartOver
        ));
        let mut notices = Notices::default();
        notices.apply(Update::All {
            rows: vec![FirstPage(Page::default())],
            at: None,
        });
        let mut steps = Vec::new();
        let mut system_label = None;
        for (at, change) in file["changes"].as_array().unwrap().iter().enumerate() {
            let bytes = serde_json::to_vec(&numbered(change.clone(), 2 + at as u64)).unwrap();
            let (Told::Changes(update), unreadable) = told(&bytes, "id", row).unwrap() else {
                panic!("a change notice read as something else");
            };
            assert!(unreadable.is_empty());
            notices.apply(update);
            let list = notices.list();
            if let Some(label) = list.iter().find_map(|n| n.label.clone()) {
                system_label = Some(label);
            }
            steps.push((
                list.iter().map(|n| (n.id, n.muted)).collect::<Vec<_>>(),
                notices.mutes().len(),
            ));
        }
        assert_eq!(
            steps,
            [
                (vec![(1, false)], 0),
                (vec![(1, true)], 1),
                (vec![], 1),
                (vec![(2, false)], 1),
                (vec![(2, true)], 2),
                (vec![], 2),
            ],
            "sent, muted by kind, dismissed, then a system notice sent, its kind \
             muted and it dismissed"
        );
        assert_eq!(
            system_label.as_deref(),
            Some("stuck work"),
            "the watch dropped the system notice's words for its kind"
        );
        let mutes = notices.mutes();
        let labels: Vec<Option<&str>> = mutes.iter().map(|m| m.label.as_deref()).collect();
        assert!(
            labels.contains(&Some("stuck work")) && labels.contains(&None),
            "the watch's mutes lost Prefrontal's words for the system kind: {labels:?}"
        );
        let sent = &file["changes"][0]["changed"][0]["row"]["notices"][0];
        let read = notice(sent).unwrap();
        assert_eq!(read.body.as_deref(), Some("fixture body"));
        assert_eq!(
            read.attachments,
            [Attachment::Url {
                url: "https://example.com/notice".into(),
                title: None,
                mime: None
            }]
        );
    }

    /// The recorded resolved and rate-limited notices, and a page that
    /// continues.
    #[test]
    fn a_resolved_and_a_limited_notice_and_a_cursor_read_as_recorded() {
        let samples = samples();
        let resolved = page(&reply(&samples[13])).unwrap();
        assert!(
            resolved.notices.iter().any(|n| n.state == State::Resolved),
            "the resolved notice reads as resolved"
        );
        let limited = page(&reply(&samples[14])).unwrap();
        let first = &limited.notices[0];
        assert_ne!(first.rate_limited, "none");
        assert_ne!(first.severity, first.requested_severity);
        assert!(
            limited.next_cursor.is_some(),
            "a page with more after it names where"
        );
        let error = &samples[12]["reply"]["error"];
        assert_eq!(error["code"], "notice.cursor_invalid");
    }

    #[test]
    fn a_resolved_notice_reads_its_resolution() {
        let mut row = samples()[0]["reply"]["result"]["notices"][0].clone();
        row["state"] = "resolved".into();
        row["resolvedAt"] = 30.into();
        row["resolution"] = "The build passed.".into();
        let read = notice(&row).unwrap();
        assert_eq!(read.state, State::Resolved);
        assert_eq!(read.resolution.as_deref(), Some("The build passed."));
    }

    /// Prefrontal's recorded reply for a notice whose sender stored every form
    /// of attachment: bare strings come as objects, in the order stored, and
    /// entries with nothing to point at are left out.
    #[test]
    fn attachments_read_as_core_serves_them() {
        let file: Value =
            serde_json::from_str(fixture!("notice-app-v1/notice-attachments.json")).unwrap();
        let row = &file["reply"]["result"]["notices"][0];
        let read = notice(row).unwrap();
        assert_eq!(
            read.attachments,
            [
                Attachment::Url {
                    url: "https://github.com/example/repo/actions/runs/1".into(),
                    title: None,
                    mime: None
                },
                Attachment::Artifact {
                    id: "art_0123456789abcdef".into(),
                    title: None,
                    mime: None
                },
                Attachment::Path {
                    path: "/Users/user/Work/report.md".into(),
                    title: None,
                    mime: None
                },
                Attachment::Url {
                    url: "https://example.com/page".into(),
                    title: Some("Page".into()),
                    mime: Some("text/html".into())
                },
                Attachment::Path {
                    path: "/Users/user/Work/notes.md".into(),
                    title: Some("Notes".into()),
                    mime: None
                },
                Attachment::Artifact {
                    id: "art_fedcba9876543210".into(),
                    title: None,
                    mime: None
                },
            ]
        );
    }

    #[test]
    fn an_artifact_attachment_keeps_its_title_and_mime() {
        let mut file: Value =
            serde_json::from_str(fixture!("notice-app-v1/notice-attachments.json")).unwrap();
        file["reply"]["result"]["notices"][0]["attachments"] = serde_json::json!([{
            "artifact_id": "art_0123456789abcdef",
            "title": "Stack census",
            "mime": "text/markdown"
        }]);
        let read = page(&serde_json::to_vec(&file["reply"]).unwrap()).unwrap();
        assert_eq!(
            read.notices[0].attachments,
            [Attachment::Artifact {
                id: "art_0123456789abcdef".into(),
                title: Some("Stack census".into()),
                mime: Some("text/markdown".into())
            }]
        );
    }

    #[test]
    fn the_fleet_carries_the_persons_unread_count() {
        let file: Value =
            serde_json::from_str(fixture!("notice-app-v1/notice-fleet-watch.json")).unwrap();
        use super::super::residence::{Residences, Update, notice_for_tests};
        let mut fleet = Residences::default();
        let mut counts = Vec::new();
        for reply in file["replies"].as_array().unwrap() {
            // Prefrontal's sample recorder writes the fleet cursor as null,
            // which a live fleet notice never is, so the test adds one.
            let mut reply = reply.clone();
            reply["cursor"] = "e:1".into();
            let bytes = serde_json::to_vec(&reply).unwrap();
            fleet.apply(Update::Notice(notice_for_tests(&bytes)));
            counts.push(fleet.unread_notices);
        }
        assert_eq!(counts, [Some(0), Some(1), Some(0), Some(1)]);
        // Each Alfonso's row carries its own count.
        let row: super::super::residence::Residence =
            serde_json::from_value(file["replies"][0]["agents"][0].clone()).unwrap();
        assert_eq!(row.unread_notice_count, Some(0));
    }
}
