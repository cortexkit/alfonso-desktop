//! The Spending Tracker's (Astrocyte's) spend limits on this computer:
//! `spend.limits.status` for what was spent against each limit today and
//! this month, and against each media rule, `spend.limits.events` for the
//! times a limit turned work away, `spend.limits.subscribe`, whose notices
//! say when either changed, and `spend.limits.media_check` for what media an
//! Alfonso asks for would meet. The contract and its samples are pinned in
//! `fixtures/budget-owner-v1.2`; the members a fleet of computers adds to the
//! status, in `fixtures/budget-fleet-v1`; the status's media rules and the
//! media check, in `fixtures/budget-media-v1.2`; its API keys that no limit
//! counts, in `fixtures/budget-unknown-payer-v1`.
//!
//! Money on the wire is whole US nanodollars (billionths of a dollar). The
//! replies are wrapped in `{"result": …}`; the watch's notices are bare.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use subc_client_rs::{CallError, SubcConsumer, SubscribeOptions};
use tokio::sync::mpsc;

use super::{Op, WatchFailure, call_options, decode, request};
use crate::clock::Zone;
use crate::model::SpendLimit;

mod check;
mod fleet;
mod media;
mod unknown_payer;

pub use check::{
    CheckMode, CheckParams, Doubt, KindCheck, MediaCheck, OrdinaryLimit, OrdinaryScope, Selected,
    media_check, media_check_reply,
};
pub use fleet::{ByComputer, Computer, Difference, Fleet, Report, Sent, Stamp, WhenUnreachable};
pub use media::{
    Allowance, Balance, Counted, Covers, Listed, MediaKind, MediaRule, RuleMode, RuleTarget, Span,
};
pub use unknown_payer::UnknownPayer;

/* ---------------------------------------------------------------- status */

/// One period of one limit: what was counted against it and the limit if
/// one is set.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Period {
    /// Part of the priced amount, separate from the fallback for unpriced jobs.
    pub paid_extras: Option<crate::wire::paid_extras::PaidExtras>,
    /// Charges the Spending Tracker has priced.
    pub priced_nanos: u64,
    /// Money reserved for jobs that are still running.
    pub held_nanos: u64,
    /// Finished jobs whose calls are not priced yet.
    pub estimated_nanos: u64,
    /// Absent when no limit is set for the period, which is not a limit of
    /// zero.
    pub limit_nanos: Option<u64>,
    /// The Spending Tracker's own word, taken as sent: it is also true with
    /// room left once a job that would have crossed the limit was turned
    /// away.
    pub reached: bool,
    /// When the period ends, in milliseconds since the epoch. Absent when
    /// the reply left it out or sent one no calendar here can place (not a
    /// whole number, not after the epoch, or past the calendar's range):
    /// the amounts still stand, only the reset can't be said or waited for.
    /// A reset already past is kept, since the period has then run out.
    pub resets_at_ms: Option<i64>,
    /// Only an Alfonso's periods say where their limit comes from:
    /// `override` (its own), `default` (the limit for every Alfonso) or
    /// `none`.
    pub source: Option<String>,
}

impl Period {
    /// The amount counted against the limit: priced, held and estimated.
    pub fn counted_nanos(&self) -> u64 {
        self.priced_nanos
            .saturating_add(self.held_nanos)
            .saturating_add(self.estimated_nanos)
    }
}

/// One limited thing (an Alfonso, a project or a sign-in): its day and its
/// month. A row with either period unreadable is left out whole.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub day: Period,
    pub month: Period,
}

/// All paid usage together: its day and its month, each read on its own.
/// A period this app can't read is absent, never zero, and the other still
/// stands with its own `reached`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Overall {
    pub day: Option<Period>,
    pub month: Option<Period>,
}

/// The limits for an Alfonso with none of its own. Each is absent when not
/// set.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Defaults {
    #[serde(default)]
    pub day_nanos: Option<u64>,
    #[serde(default)]
    pub month_nanos: Option<u64>,
}

/// What happens to paid work at a limit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AtLimit {
    /// It is refused.
    Refuse,
    /// The person gets an approval card first.
    Card,
    /// A mode this build doesn't know, kept as sent.
    Other(String),
}

impl AtLimit {
    fn of(word: &str) -> Self {
        match word {
            "refuse" => Self::Refuse,
            "card" => Self::Card,
            other => Self::Other(other.to_owned()),
        }
    }
}

/// The reply to `spend.limits.status`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub revision: u64,
    /// The zone the Spending Tracker counts its days and months in, as
    /// sent. Absent when the reply left it out or sent it blank or not as
    /// text: the resets then can't be said in its calendar, but every
    /// amount stands.
    pub time_zone: Option<String>,
    pub at_limit: AtLimit,
    pub overall: Overall,
    pub alfonso_default: Defaults,
    /// By Alfonso id, project id and the vault's credential id. Each covers
    /// the limits that are set and what spent this month; a row a readable
    /// map doesn't list spent nothing, which the page lists at $0.00. A map
    /// that isn't an object is absent: what it held is unknown, which is not
    /// a map in which nothing was spent.
    pub alfonso: Option<BTreeMap<String, Row>>,
    pub project: Option<BTreeMap<String, Row>>,
    pub sign_in: Option<BTreeMap<String, Row>>,
    /// A named row missing from the reply spent nothing. One that failed
    /// to decode is different: its amount and limit are unknown.
    pub skipped: Skipped,
    /// Paid calls without a complete price. Most never get one, such as those
    /// of a model with no published price, so the amounts leave them out for
    /// good.
    pub unpriced_calls: u64,
    /// The computers whose spend the totals count, what each reported, and
    /// how this computer keeps in step with them. An older Spending Tracker
    /// sends none of it.
    pub fleet: Fleet,
    /// The media rules in force, in the order sent. Absent from an older
    /// Spending Tracker, which is not a list with no rules, and unreadable
    /// when sent as anything but a list, null included.
    pub media: Sent<Listed<MediaRule>>,
    /// The API keys used this month whose calls count toward no limit,
    /// because nobody has said who pays for them. Absent when there is none
    /// and from an older Spending Tracker alike.
    pub unknown_payer: Sent<Listed<UnknownPayer>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Skipped {
    pub alfonso: BTreeSet<String>,
    pub project: BTreeSet<String>,
    pub sign_in: BTreeSet<String>,
}

impl Skipped {
    pub fn is_empty(&self) -> bool {
        self.alfonso.is_empty() && self.project.is_empty() && self.sign_in.is_empty()
    }
}

/// The members no part of the reply can be trusted without: a reply that
/// leaves one out, or sends one of the wrong kind, is refused whole.
#[derive(Deserialize)]
struct Required {
    status_revision: u64,
    at_limit: String,
    alfonso_default: Defaults,
    unresolved_unmatched_metered_calls: u64,
}

/// A reset this app can place on a calendar: a whole number of
/// milliseconds after the epoch that both the UTC and the local calendar
/// can show. One already past is kept.
fn reset(value: Option<&Value>) -> Result<i64, String> {
    let value = value.ok_or("no resets_at_ms")?;
    value
        .as_i64()
        .filter(|&ms| placeable(ms))
        .ok_or_else(|| "invalid resets_at_ms".to_owned())
}

/// Whether a time after the epoch, in milliseconds, is one both the UTC
/// and the local calendar can show.
fn placeable(ms: i64) -> bool {
    ms > 0 && Zone::Utc.at(ms).is_some() && Zone::Local.at(ms).is_some()
}

/// Reads one period, with why its reset can't be used when it can't.
/// Every amount and `reached` must be sent and readable, or the whole
/// period is unreadable: an amount left out is never taken as zero.
fn period(value: &Value) -> Result<(Period, Option<String>), String> {
    let members = value.as_object().ok_or("not an object")?;
    let amount = |name: &str| -> Result<u64, String> {
        let value = members.get(name).ok_or_else(|| format!("no {name}"))?;
        value
            .as_u64()
            .ok_or_else(|| format!("{name} is not a whole amount"))
    };
    // A limit left out, or sent as null, is no limit, as `source` left out
    // is none named. Sent as anything else, neither can be guessed.
    let limit_nanos = match members.get("limit_nanos") {
        None | Some(Value::Null) => None,
        Some(value) => Some(value.as_u64().ok_or("limit_nanos is not a whole amount")?),
    };
    let source = match members.get("source") {
        None | Some(Value::Null) => None,
        Some(Value::String(word)) => Some(word.clone()),
        Some(_) => return Err("source is not a word".to_owned()),
    };
    let reached = members
        .get("reached")
        .and_then(Value::as_bool)
        .ok_or("no reached of true or false")?;
    let (resets_at_ms, note) = match reset(members.get("resets_at_ms")) {
        Ok(ms) => (Some(ms), None),
        Err(why) => (None, Some(why)),
    };
    let period = Period {
        priced_nanos: amount("priced_nanos")?,
        paid_extras: crate::wire::paid_extras::from_period(value),
        held_nanos: amount("held_nanos")?,
        estimated_nanos: amount("estimated_nanos")?,
        limit_nanos,
        reached,
        resets_at_ms,
        source,
    };
    Ok((period, note))
}

/// Reads the overall day and month each on its own, so one this app can't
/// read leaves the other standing.
fn overall(value: Option<&Value>, unreadable: &mut Vec<String>) -> Overall {
    let mut half = |name: &str| {
        let read = value
            .and_then(|overall| overall.get(name))
            .ok_or_else(|| "absent".to_owned())
            .and_then(period);
        match read {
            Ok((period, note)) => {
                if let Some(note) = note {
                    unreadable.push(format!("the overall {name}: {note}"));
                }
                Some(period)
            }
            Err(error) => {
                unreadable.push(format!("an overall {name} this app cannot read ({error})"));
                None
            }
        }
    };
    Overall {
        day: half("day"),
        month: half("month"),
    }
}

/// Reads one named row, with why a period's reset can't be used.
fn row(value: &Value) -> Result<(Row, Vec<String>), String> {
    let members = value.as_object().ok_or("not an object")?;
    let half = |name: &str| -> Result<(Period, Option<String>), String> {
        let value = members.get(name).ok_or_else(|| format!("no {name}"))?;
        period(value).map_err(|error| format!("its {name}: {error}"))
    };
    let (day, day_note) = half("day")?;
    let (month, month_note) = half("month")?;
    let notes = [("day", day_note), ("month", month_note)]
        .into_iter()
        .filter_map(|(name, note)| Some(format!("its {name}: {}", note?)))
        .collect();
    Ok((Row { day, month }, notes))
}

/// Reads one map of rows row by row, so a row this app can't read is left
/// out and said, and the rest still show. A map that isn't an object is
/// absent, apart from the other maps.
fn rows(
    what: &str,
    value: Option<&Value>,
    skipped: &mut BTreeSet<String>,
    unreadable: &mut Vec<String>,
) -> Option<BTreeMap<String, Row>> {
    let Some(Value::Object(raw)) = value else {
        let sent = if value.is_none() {
            "absent"
        } else {
            "not an object"
        };
        unreadable.push(format!("{what} rows this app cannot read ({sent})"));
        return None;
    };
    let mut read = BTreeMap::new();
    for (at, (id, value)) in raw.iter().enumerate() {
        match row(value) {
            Ok((row, notes)) => {
                for note in notes {
                    unreadable.push(format!("{what} row {at}: {note}"));
                }
                read.insert(id.clone(), row);
            }
            Err(error) => {
                unreadable.push(format!("cannot read {what} row {at}: {error}"));
                skipped.insert(id.clone());
            }
        }
    }
    Some(read)
}

/// The status, with a line for each part this app can't read.
/// These lines go to the log. Name fields and row positions, not account
/// identifiers, report values or decoder errors that can quote either.
pub fn status_reply(body: &[u8]) -> Result<(Status, Vec<String>), String> {
    let refused = |why: &str| format!("spending limits this app cannot read: {why}");
    let reply: Value = decode(body).map_err(|_| refused("invalid status reply"))?;
    let Some(members) = reply.as_object() else {
        return Err(refused("not an object"));
    };
    // A struct also reads from a list, member by member in order, which no
    // Spending Tracker sends.
    if !members.get("alfonso_default").is_some_and(Value::is_object) {
        return Err(refused("alfonso_default is not an object"));
    }
    let required =
        Required::deserialize(&reply).map_err(|_| refused("missing or invalid required field"))?;
    let mut unreadable = Vec::new();
    let mut skipped = Skipped::default();
    let time_zone = match members.get("time_zone") {
        None => None,
        Some(Value::String(zone)) => Some(zone.clone()).filter(|zone| !zone.trim().is_empty()),
        Some(_) => {
            unreadable.push("cannot read time_zone".to_owned());
            None
        }
    };
    let status = Status {
        revision: required.status_revision,
        time_zone,
        at_limit: AtLimit::of(&required.at_limit),
        overall: overall(members.get("overall"), &mut unreadable),
        alfonso_default: required.alfonso_default,
        alfonso: rows(
            "Fonso",
            members.get("alfonso"),
            &mut skipped.alfonso,
            &mut unreadable,
        ),
        project: rows(
            "project",
            members.get("project"),
            &mut skipped.project,
            &mut unreadable,
        ),
        sign_in: rows(
            "sign-in",
            members.get("sign_in"),
            &mut skipped.sign_in,
            &mut unreadable,
        ),
        skipped,
        unpriced_calls: required.unresolved_unmatched_metered_calls,
        fleet: fleet::read(members, &mut unreadable),
        media: media::status_rules(members.get("media"), &mut unreadable),
        unknown_payer: unknown_payer::read(members.get("unknown_payer"), &mut unreadable),
    };
    Ok((status, unreadable))
}

/* ---------------------------------------------------------------- events */

/// One time a limit turned work away.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Event {
    pub cursor: String,
    pub at_ms: i64,
    /// The limit that was crossed: its scope, the id it covers, its period,
    /// the limit and what was spent, and when it resets.
    pub limit: SpendLimit,
    /// `refuse` or `pending` (an approval card was filed). Open, so a new
    /// word passes as it is.
    pub decision: String,
    /// The card filed for it, when the person chose to be asked.
    #[serde(default)]
    pub card_id: Option<String>,
    /// The Alfonso whose spend it was, when one was named.
    #[serde(default)]
    pub agent_id: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
}

/// The rows of one page and the newest committed cursor.
#[derive(Deserialize)]
struct RawEvents {
    rows: Vec<Value>,
    through: String,
}

/// One page of events, its newest committed cursor, and a line for each row
/// this app can't read.
pub fn events_reply(body: &[u8]) -> Result<(Vec<Event>, String, Vec<String>), String> {
    let raw: RawEvents =
        decode(body).map_err(|_| "invalid spending limit events reply".to_owned())?;
    let mut events = Vec::new();
    let mut unreadable = Vec::new();
    for (at, value) in raw.rows.into_iter().enumerate() {
        match serde_json::from_value::<Event>(value) {
            Ok(event) => events.push(event),
            Err(_) => unreadable.push(format!("cannot read spending limit event {at}")),
        }
    }
    Ok((events, raw.through, unreadable))
}

/// The rows asked for in one page of events: the most the read allows.
const EVENTS_PAGE: u32 = 1000;

/// The most pages one read goes through before it stops and shows what it
/// has; the next notice reads on from there.
const EVENTS_PAGES: usize = 10;

#[derive(Serialize)]
pub struct EventsParams<'a> {
    /// The last row read, exclusive. Absent on the first read, which starts
    /// from the oldest event the Spending Tracker keeps.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<&'a str>,
    pub limit: u32,
}

/* ------------------------------------------------------------------ reads */

/// Why the limits couldn't be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unread {
    Damaged(super::DamagedRead),
    /// The Spending Tracker isn't running or can't be reached.
    NotRunning,
    /// This computer's Spending Tracker has no spend limits: an older
    /// CortexKit.
    TooOld,
    /// Any other refusal, in words for the person.
    Refused(String),
}

const WHAT: &str = "the spending limits";

fn unread(error: &CallError) -> Unread {
    if let Some(damage) = super::DamagedRead::from_call("astrocyte", error) {
        return Unread::Damaged(damage);
    }
    match error {
        CallError::Module(refusal) if super::not_offered(&refusal.code) => {
            crate::log_line!("spend limits: not offered ({})", refusal.code);
            Unread::TooOld
        }
        CallError::Module(refusal)
            if matches!(refusal.code.as_str(), "module_reloading" | "module_warming") =>
        {
            Unread::NotRunning
        }
        CallError::Module(refusal) => Unread::Refused(super::read_refusal(
            "astrocyte",
            WHAT,
            &refusal.code,
            &refusal.message,
            true,
            None,
        )),
        other => {
            // Logs the detail once; the page says it plainly.
            let _ = super::out_of_reach("astrocyte", other);
            Unread::NotRunning
        }
    }
}

/// A status snapshot and up to `EVENTS_PAGES` pages of crossings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Read {
    pub status: Status,
    pub events: Vec<Event>,
    /// The last row read, to read on from next time.
    pub cursor: Option<String>,
    pub unreadable: Vec<String>,
}

/// A malformed row still took a place on this page. Count it when
/// deciding whether to read on, but never advance past the last readable
/// cursor: the reply's `through` can include events not on this page.
fn advance(cursor: &mut Option<String>, rows: &[Event], skipped: usize) -> bool {
    let Some(last) = rows.last() else {
        return false;
    };
    if cursor.as_ref() == Some(&last.cursor) {
        return false;
    }
    *cursor = Some(last.cursor.clone());
    rows.len() + skipped >= EVENTS_PAGE as usize
}

/// Reads forward from `after`, stopping at the first short page or the cap.
pub async fn read(consumer: &SubcConsumer, after: Option<String>) -> Result<Read, Unread> {
    let (target, identity, body) = request(Op::SpendLimitsStatus, &serde_json::json!({}));
    let bytes = super::call(consumer, target, identity, body, call_options())
        .await
        .map_err(|error| unread(&error))?;
    let (status, mut unreadable) = status_reply(&bytes).map_err(|why| {
        crate::log_line!("spend limits: {why}");
        Unread::Refused(
            concat!(
                crate::module_name!(ASTROCYTE),
                " sent limits this app can\u{2019}t read."
            )
            .into(),
        )
    })?;
    let mut events = Vec::new();
    let mut cursor = after;
    for _ in 0..EVENTS_PAGES {
        let params = EventsParams {
            after: cursor.as_deref(),
            limit: EVENTS_PAGE,
        };
        let (target, identity, body) = request(Op::SpendLimitsEvents, &params);
        let bytes = super::call(consumer, target, identity, body, call_options())
            .await
            .map_err(|error| unread(&error))?;
        let (rows, _, lines) = events_reply(&bytes).map_err(|why| {
            crate::log_line!("spend limits: {why}");
            Unread::Refused(
                concat!(
                    crate::module_name!(ASTROCYTE),
                    " sent limits this app can\u{2019}t read."
                )
                .into(),
            )
        })?;
        let more = advance(&mut cursor, &rows, lines.len());
        unreadable.extend(lines);
        events.extend(rows);
        if !more {
            break;
        }
    }
    Ok(Read {
        status,
        events,
        cursor,
        unreadable,
    })
}

/* ------------------------------------------------------------------ watch */

/// A notice from `spend.limits.subscribe`: the newest status revision and
/// event cursor. Either can move alone.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Notice {
    pub status_revision: u64,
    pub events_cursor: String,
}

/// The watch sends bare notices, unlike the reads.
pub fn notice(body: &[u8]) -> Result<Notice, serde_json::Error> {
    serde_json::from_slice(body)
}

/// A change on the watch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WatchEvent {
    /// The stream opened.
    Attached,
    Notice(Notice),
    /// The stream ended, with a reason when it failed or was refused.
    Down(Option<String>),
    /// No page in sight needs it any more.
    Stopped,
}

/// Whether the page is in sight, shared with the watch's task.
#[derive(Clone, Default)]
pub struct Wanted(Arc<AtomicBool>);

impl Wanted {
    pub fn set(&self, wanted: bool) {
        self.0.store(wanted, Ordering::Relaxed);
    }

    pub fn get(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// How often the watch looks whether it is still wanted while the stream is
/// quiet.
const LOOK: Duration = Duration::from_secs(5);

fn describe_watch(error: &CallError) -> String {
    match unread(error) {
        Unread::Damaged(_) => "The spending data is damaged.".into(),
        Unread::NotRunning => super::not_running(crate::module_name!(ASTROCYTE)),
        Unread::TooOld => concat!(
            crate::module_name!(ASTROCYTE),
            " can\u{2019}t limit spending yet."
        )
        .into(),
        Unread::Refused(why) => why,
    }
}

/// Follows the limits while the page is in sight. Subscribing succeeds
/// before the Spending Tracker looks at the request, so a refusal arrives
/// only as how the stream ended, which is checked every time.
pub async fn watch(
    consumer: Arc<SubcConsumer>,
    wanted: Wanted,
    tx: mpsc::UnboundedSender<WatchEvent>,
) {
    let mut retry = super::SnapshotRetry::default();
    while wanted.get() && !tx.is_closed() {
        let (target, identity, body) = request(Op::SpendLimitsSubscribe, &serde_json::json!({}));
        let options = SubscribeOptions {
            event_buffer: 8,
            ..Default::default()
        };
        let result = match consumer.subscribe(target, identity, body, options).await {
            Err(error) => Err(WatchFailure::of("astrocyte", &error, describe_watch)),
            Ok(mut stream) => {
                if tx.send(WatchEvent::Attached).is_err() {
                    return;
                }
                loop {
                    if !wanted.get() || tx.is_closed() {
                        break Ok(());
                    }
                    match tokio::time::timeout(LOOK, stream.events().recv()).await {
                        Err(_) => continue,
                        Ok(None) => {
                            break super::snapshot_end(
                                super::ended(&mut stream),
                                "astrocyte",
                                describe_watch,
                            )
                            .await;
                        }
                        Ok(Some(bytes)) => match notice(&bytes) {
                            Ok(notice) => {
                                if tx.send(WatchEvent::Notice(notice)).is_err() {
                                    return;
                                }
                            }
                            Err(error) => {
                                break Err(WatchFailure::Failed(format!(
                                    "a spending limits notice this app cannot read: {error}"
                                )));
                            }
                        },
                    }
                }
            }
        };
        let wait = retry.after(&result);
        let down = match result {
            Ok(()) => WatchEvent::Down(None),
            Err(WatchFailure::RouteDead) => WatchEvent::Down(None),
            Err(WatchFailure::Failed(why)) => WatchEvent::Down(Some(why)),
        };
        if tx.send(down).is_err() {
            return;
        }
        let until = tokio::time::Instant::now() + wait;
        while wanted.get() && !tx.is_closed() {
            let left = until.saturating_duration_since(tokio::time::Instant::now());
            if left.is_zero() {
                break;
            }
            tokio::time::sleep(left.min(LOOK)).await;
        }
    }
    let _ = tx.send(WatchEvent::Stopped);
}

/* ------------------------------------------------------------------ held */

/// New notices prompt a read unless a failed read is backing off. With
/// no working watch, even a successful read is refreshed after [`BACKSTOP`].
#[derive(Default)]
pub struct Held {
    /// The last answer, none before the first read answered.
    pub read: Option<Result<Read, Unread>>,
    /// Kept separately only when a good report stands despite the refusal.
    damage_after_read: Option<super::DamagedRead>,
    /// Only a report from the current connection can name the computers in
    /// another service's delivery report. Old amounts can still be displayed.
    read_epoch: Option<u64>,
    /// Every event read, oldest first.
    pub events: Vec<Event>,
    /// The last event read, to read on from.
    cursor: Option<String>,
    reading: bool,
    /// What the last read was asked for after: the newest notice then.
    read_for: Option<Notice>,
    /// The newest notice.
    latest: Option<Notice>,
    /// When the last read was asked for.
    asked: Option<std::time::Instant>,
    failures: u32,
    wanted: Wanted,
    watch_running: bool,
    watch_healthy: bool,
    /// The latest period reset a read was asked for once it had passed, so
    /// a reply that still holds the ended period is read again only after
    /// [`BACKSTOP`], never in a loop.
    rolled: Option<i64>,
    /// Something changed what the Spending Tracker counts, and no read has
    /// started since.
    again: bool,
}

/// How long the page waits between reads while the watch is down, so
/// spending still moves on the page.
pub const BACKSTOP: Duration = Duration::from_secs(30);

/// The most events the page keeps; older ones fall off.
const KEPT_EVENTS: usize = 500;

impl Held {
    /// Records whether the page is in sight; the watch's task stops when
    /// it isn't.
    pub fn set_wanted(&self, wanted: bool) {
        self.wanted.set(wanted);
    }

    /// Claims the watch, when the page is in sight and none runs.
    pub fn begin_watch(&mut self) -> Option<Wanted> {
        if self.watch_running || !self.wanted.get() {
            return None;
        }
        self.watch_running = true;
        Some(self.wanted.clone())
    }

    pub fn apply_watch(&mut self, event: WatchEvent) {
        match event {
            WatchEvent::Attached => self.watch_healthy = true,
            WatchEvent::Notice(notice) => self.latest = Some(notice),
            WatchEvent::Down(why) => {
                self.watch_healthy = false;
                if let Some(why) = why {
                    crate::log_line!("spend limits: the watch ended: {why}");
                }
            }
            WatchEvent::Stopped => {
                self.watch_healthy = false;
                self.watch_running = false;
            }
        }
    }

    /// How long until the next read is due, or none while one is on its
    /// way or nothing calls for one.
    pub fn due(&self, now: std::time::Instant) -> Option<Duration> {
        if self.reading {
            return None;
        }
        let since = self.asked.map(|asked| now.saturating_duration_since(asked));
        let wait = |after: Duration| Some(after.saturating_sub(since.unwrap_or(after)));
        // A temporary refusal leaves a successful answer on screen. The
        // notice that prompted the failed read may be the last one we get.
        if self.failures > 0 {
            return wait(super::retry_wait(self.failures));
        }
        match &self.read {
            None | Some(Err(_)) => Some(Duration::ZERO),
            Some(Ok(_)) if self.again || self.latest != self.read_for => Some(Duration::ZERO),
            Some(Ok(_)) if !self.watch_healthy => wait(BACKSTOP),
            Some(Ok(_)) => None,
        }
    }

    /// Makes a read due now, for a change made in this app that alters what
    /// the Spending Tracker counts. A read already on its way may have been
    /// answered before the change, so another follows it.
    pub fn read_again(&mut self) {
        self.again = true;
    }

    /// Starts a read when one is due: the cursor to read events after.
    pub fn begin(&mut self, now: std::time::Instant) -> Option<Option<String>> {
        self.begin_after(now, None)
    }

    /// [`Self::due`] once the status's day or month may have ended:
    /// `ended` is the latest period reset the status held that is now past,
    /// in milliseconds. The first time a reset passes, a read is due at
    /// once, even with a working watch: the tracker sends no notice when a
    /// day ends. A reply that still holds that ended period is read again
    /// after [`BACKSTOP`] until a fresh one comes. A failed read keeps its
    /// own retry wait.
    pub fn due_after(&self, now: std::time::Instant, ended: Option<i64>) -> Option<Duration> {
        let due = self.due(now);
        let Some(reset) = ended else {
            return due;
        };
        if self.reading || self.failures > 0 || !matches!(self.read, Some(Ok(_))) {
            return due;
        }
        if self.rolled.is_none_or(|rolled| rolled < reset) {
            return Some(Duration::ZERO);
        }
        let since = self.asked.map(|asked| now.saturating_duration_since(asked));
        let backstop = BACKSTOP.saturating_sub(since.unwrap_or(BACKSTOP));
        Some(due.map_or(backstop, |due| due.min(backstop)))
    }

    /// [`Self::begin`] with the reset that has passed, as for
    /// [`Self::due_after`].
    pub fn begin_after(
        &mut self,
        now: std::time::Instant,
        ended: Option<i64>,
    ) -> Option<Option<String>> {
        if self.due_after(now, ended) != Some(Duration::ZERO) {
            return None;
        }
        if ended > self.rolled {
            self.rolled = ended;
        }
        self.reading = true;
        self.again = false;
        self.asked = Some(now);
        self.read_for = self.latest.clone();
        Some(self.cursor.clone())
    }

    /// The last successful report if it came from this connection.
    pub fn read_on(&self, epoch: u64) -> Option<&Read> {
        if self.read_epoch != Some(epoch) {
            return None;
        }
        self.read.as_ref()?.as_ref().ok()
    }

    /// An unchanged report on a new connection still gives the delivery
    /// dialog fresh names. A failed refresh never associates the retained
    /// report with a new connection.
    pub fn take_on(&mut self, epoch: u64, answer: Result<Read, Unread>) -> bool {
        self.take_report((epoch != 0).then_some(epoch), answer)
    }

    /// Takes an answer with no connection identity, as in an offline scene.
    pub fn take(&mut self, answer: Result<Read, Unread>) -> bool {
        self.take_report(None, answer)
    }

    pub fn damage(&self) -> Option<&super::DamagedRead> {
        match &self.read {
            Some(Err(Unread::Damaged(damage))) => Some(damage),
            _ => self.damage_after_read.as_ref(),
        }
    }

    fn take_report(&mut self, epoch: Option<u64>, answer: Result<Read, Unread>) -> bool {
        self.reading = false;
        match answer {
            Ok(mut read) => {
                self.failures = 0;
                for line in read.unreadable.drain(..) {
                    crate::log_line!("spend limits: {line}");
                }
                if read.cursor.is_some() {
                    self.cursor.clone_from(&read.cursor);
                }
                let events = std::mem::take(&mut read.events);
                let mut added = false;
                for event in events {
                    if !self.events.iter().any(|kept| kept.cursor == event.cursor) {
                        self.events.push(event);
                        added = true;
                    }
                }
                if self.events.len() > KEPT_EVENTS {
                    let extra = self.events.len() - KEPT_EVENTS;
                    self.events.drain(..extra);
                }
                let answer = Some(Ok(read));
                // The page draws the status and the events; where the read
                // stopped is bookkeeping.
                let same = match (&self.read, &answer) {
                    (Some(Ok(was)), Some(Ok(now))) => was.status == now.status,
                    _ => false,
                };
                let healed = self.damage_after_read.take().is_some();
                let changed = added || !same || self.read_epoch != epoch || healed;
                self.read_epoch = epoch;
                self.read = answer;
                changed
            }
            Err(why) => {
                self.failures = self.failures.saturating_add(1);
                // A refusal that can pass keeps the last good amounts; a
                // Spending Tracker that isn't running, or has no limits,
                // can't stand behind them.
                if matches!(self.read, Some(Ok(_)))
                    && let Unread::Damaged(damage) = why
                {
                    let changed = self.damage_after_read.as_ref() != Some(&damage);
                    self.damage_after_read = Some(damage);
                    return changed;
                }
                let cleared = self.damage_after_read.take().is_some();
                let keep = matches!(self.read, Some(Ok(_))) && matches!(why, Unread::Refused(_));
                if keep || self.read.as_ref() == Some(&Err(why.clone())) {
                    return cleared;
                }
                self.read_epoch = None;
                self.read = Some(Err(why));
                true
            }
        }
    }
}

#[cfg(test)]
mod samples;
#[cfg(test)]
mod tests;
