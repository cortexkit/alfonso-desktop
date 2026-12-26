//! Rows shared across computers. When the person approves one grant for
//! several of their computers, the list marks its row with a `fleet` member:
//! the approved grant (`grant_id`, the digest of its signed record and the
//! provider row's `row_key`) and how each computer answered it. Once a
//! removal is asked for, a scoped `revoke` member reads it back: on every
//! computer or on this one, with each computer's answer to the removal.
//!
//! Such a row is never removed by the single-target `permissions.revoke
//! {module, id}`, which knows nothing of the other computers. A shared row
//! the app can't read completely is kept and flagged, never dropped, so it
//! still counts when two rows of one module share an id: then no removal
//! can name either row alone. The served list and removal examples are in
//! `fixtures/permissions-fleet-v1.7`.
//!
//! A "no" shared across computers (`effect: "deny"`) is such a row too, with
//! a `deny_id` in the place of the `grant_id`. Only a signature lifts it, so
//! no removal ever names one ([`crate::permission_sign`]). So is a permission
//! that waits for this computer's check (`waiting`), which doesn't count here
//! until the person confirms it. Those lists are in
//! `fixtures/permissions-sign-v1.5`.

use std::collections::{BTreeSet, HashMap};

use serde_json::Value;

use super::{Effect, Grant, text};

/// What the list says about a shared row, beside the fields every row has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shared {
    /// The approved grant's id, or a "no"'s own, as `fleet` names it. Empty
    /// where the row doesn't say: a flagged row keeps whatever it could read,
    /// so it still has a key of its own.
    pub grant_id: String,
    /// The SHA-256 digest of the signed record, in hex.
    pub record_digest: String,
    /// The provider row's key within the approved grant.
    pub row_key: String,
    /// The serving list says this row accepts a removal on all computers.
    pub revoke_all: bool,
    /// The computers the grant was sent to and how each answered it, in the
    /// order listed; empty when `fleet` couldn't be read. For a "no" on
    /// every computer, those whose answers the list gives, which can be none.
    pub computers: Vec<Computer>,
    /// The record names every computer of the person's rather than a list
    /// of them, as only a "no" can.
    pub every_computer: bool,
    /// The removal asked for, as the scoped `revoke` member reads it back;
    /// none when there is none, when it couldn't be read, or when the
    /// legacy marker beside it contradicts it.
    pub removal: Option<Removal>,
    /// `fleet_status_unavailable`: the computers' answers couldn't be read
    /// this time, so only an explicit answer from this computer is known.
    pub status_unavailable: bool,
    /// Why nothing may act on the row; none when it was read completely.
    pub flaw: Option<Flaw>,
    /// How many earlier rows of the same list have the same identity, so
    /// identical flagged rows still have keys of their own.
    pub occurrence: usize,
}

/// One computer a shared grant was sent to, and its answer: to the grant
/// under `fleet`, or to the removal under `revoke`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Computer {
    pub machine_id: String,
    /// The name the service gives the computer; none when missing or empty.
    pub name: Option<String>,
    /// Where that name comes from: `paired` for a paired computer's own
    /// name, `unknown` or another value when the service couldn't name it.
    pub name_source: Option<String>,
    pub state: State,
    /// Why the computer answered as it did, such as `policy_denied`.
    pub reason: Option<String>,
    /// When this computer answered, in Unix milliseconds, as it reports it.
    pub result_at_ms: Option<i64>,
    /// Orders this computer's answers to one removal: a greater number is
    /// newer. None before the computer answered.
    pub revision: Option<u64>,
    /// The computer is the one this app runs on.
    pub this_computer: bool,
}

/// A computer's answer to a grant or to its removal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Applied,
    Refused,
    Waiting,
    Queued,
    Pending,
    Unconfirmed,
    Unverifiable,
    Superseded,
    Removed,
    /// An answer this app doesn't know, kept as sent. It never counts as
    /// applied.
    Other(String),
}

impl State {
    fn read(word: &str) -> Self {
        match word {
            "applied" => Self::Applied,
            "refused" => Self::Refused,
            "waiting" => Self::Waiting,
            "queued" => Self::Queued,
            "pending" => Self::Pending,
            "unconfirmed" => Self::Unconfirmed,
            "unverifiable" => Self::Unverifiable,
            "superseded" => Self::Superseded,
            "removed" => Self::Removed,
            other => Self::Other(other.into()),
        }
    }
}

/// Which computers a removal is for. Not the grant's own descriptive scope
/// (`scope` on the row), which only describes it and never blocks removal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RemovalScope {
    AllComputers,
    ThisComputer,
}

impl RemovalScope {
    /// The scope's name on the wire, as sent and read back.
    pub fn wire(self) -> &'static str {
        match self {
            Self::AllComputers => "all_computers",
            Self::ThisComputer => "this_computer",
        }
    }
}

/// The signed record of a removal, once the service has written one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub id: String,
    pub digest: String,
}

/// A removal as a shared row's `revoke` member reads it back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Removal {
    pub scope: RemovalScope,
    /// None until the service has written the removal's record. Without
    /// it, no computer's removal is confirmed.
    pub record: Option<Record>,
    /// Each computer's answer to the removal; none listed for a removal
    /// kept on this computer alone.
    pub computers: Vec<Computer>,
    /// `complete: true`: the service reports every computer answered.
    pub complete: bool,
    /// `failed`: the service ended the removal everywhere without writing
    /// its record. That confirms only that the computer whose service
    /// answered the list removed the grant, or found it already gone; no
    /// other computer's removal can be confirmed. Only a removal everywhere
    /// carries it, never beside a record or `complete`. Its code is checked
    /// and never kept, so nothing shows, speaks or logs it.
    pub failed: bool,
}

/// Why nothing may act on a shared row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flaw {
    /// A member is missing, blank or of the wrong kind: the row's id or
    /// inner module, `fleet`, `revoke`, a computer, or the legacy marker.
    /// A removal kept on this computer that carries anything beside its
    /// scope is malformed too, as is a failed removal (`revoke.failed`)
    /// that is not a removal everywhere, whose code isn't 1 to 64 lower-case
    /// letters, digits or underscores, or that carries a record or
    /// `complete` beside it.
    Damaged,
    /// The legacy `revoke_pending` marker beside a scoped `revoke`, which
    /// the service never sends together, so neither is believed.
    Contradictory,
    /// The row names a module other than the one that listed it.
    OtherModule,
    /// A denial without an id of its own (`fleet.deny_id`), or an answer this
    /// app doesn't know: removing a refusal is not removing access, and
    /// nothing names what would lift it.
    NotAllow,
    /// A scoped `revoke` without a `fleet` to name its target.
    RemovalWithoutFleet,
    /// A `revoke.scope` other than every computer or this computer.
    UnknownRemovalScope,
    /// `fleet` lists no computers.
    NoComputers,
    /// One computer is listed twice.
    DuplicateComputer,
    /// More than one computer is marked as this one.
    ManyLocal,
    /// The removal names a computer the grant wasn't sent to.
    OutsideFleet,
}

/// What names one shared row across reads: the module that listed it, the
/// provider's id, the approved grant, its record's digest and the row's key.
/// Any other value in any of these is another permission. Identical flagged
/// rows are told apart by `occurrence`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Identity {
    pub module: String,
    pub id: String,
    pub grant_id: String,
    pub record_digest: String,
    pub row_key: String,
    pub occurrence: usize,
}

/// What one read of a shared row says about its removal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Removing<'a> {
    /// No removal was asked for.
    None,
    /// The legacy `revoke_pending` marker: the service reports a removal it
    /// hasn't finished, for no stated scope. A row that also carries a
    /// scoped `revoke` reads this way too, and is flagged.
    Unscoped,
    /// A removal on every computer, which reads computer by computer
    /// through [`super::Progress`].
    AllComputers(&'a Removal),
    /// A removal on every computer that the service ended as failed
    /// ([`Removal::failed`]): the computer whose service answered the list
    /// removed the grant, or found it gone, and no other computer's removal
    /// can be confirmed. It is no success, and nothing waits on it.
    Failed,
    /// A removal kept on this computer. The kept row proves the removal on
    /// the one computer marked as this one, named here; none when no single
    /// computer is, so the removal stays unresolved.
    ThisComputer(Option<&'a str>),
}

impl Grant {
    /// Whether the single-target `permissions.revoke {module, id}` may name
    /// this row: it is not shared, and no other row of its module shares
    /// its id.
    pub fn ordinary(&self) -> bool {
        self.shared.is_none() && !self.aliased
    }

    /// Whether nothing may act on the row: a shared row that couldn't be
    /// read completely, or one of several rows of its module with its id.
    pub fn flagged(&self) -> bool {
        self.aliased
            || self
                .shared
                .as_ref()
                .is_some_and(|shared| shared.flaw.is_some())
    }

    /// Whether the row is a "no" on several computers, which only the
    /// person's signature lifts; none that couldn't be read completely is.
    pub fn is_shared_no(&self) -> bool {
        self.effect == Effect::Deny && self.shared.is_some() && !self.flagged()
    }

    /// Whether the list says a removal of this row isn't finished: by the
    /// `revoke_pending` marker, or, for a shared row, by a removal on every
    /// computer that isn't complete. A shared row that couldn't be read
    /// completely says nothing reliable of its removal, so one may still
    /// wait.
    pub(super) fn removal_waits(&self) -> bool {
        self.revoke_pending
            || self
                .shared
                .as_ref()
                .is_some_and(|shared| shared.flaw.is_some())
            || matches!(
                self.removing(),
                Some(Removing::AllComputers(removal)) if !removal.complete
            )
    }

    /// The shared row's identity; none for an ordinary row.
    pub fn identity(&self) -> Option<Identity> {
        let shared = self.shared.as_ref()?;
        Some(Identity {
            module: self.module.clone(),
            id: self.id.clone(),
            grant_id: shared.grant_id.clone(),
            record_digest: shared.record_digest.clone(),
            row_key: shared.row_key.clone(),
            occurrence: shared.occurrence,
        })
    }

    /// What the shared row says about its removal; none for an ordinary
    /// row. The legacy marker and a scoped `revoke` never come together;
    /// a row with both keeps no removal and reads as unscoped.
    pub fn removing(&self) -> Option<Removing<'_>> {
        let shared = self.shared.as_ref()?;
        Some(match &shared.removal {
            Some(removal) if removal.scope == RemovalScope::AllComputers && removal.failed => {
                Removing::Failed
            }
            Some(removal) if removal.scope == RemovalScope::AllComputers => {
                Removing::AllComputers(removal)
            }
            Some(_) => {
                Removing::ThisComputer(shared.local().map(|computer| computer.machine_id.as_str()))
            }
            None if self.revoke_pending => Removing::Unscoped,
            None => Removing::None,
        })
    }
}

impl Shared {
    /// The one computer marked as this one; none when no computer is, or
    /// more than one is.
    pub fn local(&self) -> Option<&Computer> {
        let mut marked = self.computers.iter().filter(|c| c.this_computer);
        let first = marked.next()?;
        marked.next().is_none().then_some(first)
    }
}

/* ------------------------------------------------------------- decoding */

/// A member that is present but can't be read.
struct Damaged;

type Read<T> = Result<T, Damaged>;

/// A member, treating `null` as absent, as the recordings send `null` for
/// an answer not given yet.
fn member<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.get(key).filter(|member| !member.is_null())
}

fn string(value: &Value, key: &str) -> Read<Option<String>> {
    match member(value, key) {
        None => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(Damaged),
    }
}

/// Whether a name is empty or only spaces, which names nothing.
fn blank(text: &str) -> bool {
    text.trim().is_empty()
}

/// A string that must be present and not blank. A valid one is kept
/// exactly as sent, spaces and all.
fn required(value: &Value, key: &str) -> Read<String> {
    string(value, key)?
        .filter(|text| !blank(text))
        .ok_or(Damaged)
}

fn signed(value: &Value, key: &str) -> Read<Option<i64>> {
    member(value, key)
        .map(|member| member.as_i64().ok_or(Damaged))
        .transpose()
}

fn unsigned(value: &Value, key: &str) -> Read<Option<u64>> {
    member(value, key)
        .map(|member| member.as_u64().ok_or(Damaged))
        .transpose()
}

fn flag(value: &Value, key: &str) -> Read<bool> {
    member(value, key).map_or(Ok(false), |member| member.as_bool().ok_or(Damaged))
}

fn computer(value: &Value) -> Read<Computer> {
    if !value.is_object() {
        return Err(Damaged);
    }
    Ok(Computer {
        machine_id: required(value, "machine_id")?,
        name: string(value, "name")?.filter(|name| !name.is_empty()),
        name_source: string(value, "name_source")?,
        state: State::read(&string(value, "state")?.ok_or(Damaged)?),
        reason: string(value, "reason")?,
        result_at_ms: signed(value, "result_at_ms")?,
        revision: unsigned(value, "revision")?,
        this_computer: flag(value, "this_computer")?,
    })
}

/// The computers under `key`, none when it is absent.
fn read_computers(value: &Value, key: &str) -> Read<Vec<Computer>> {
    match member(value, key) {
        None => Ok(Vec::new()),
        Some(Value::Array(list)) => list.iter().map(computer).collect(),
        Some(_) => Err(Damaged),
    }
}

/// `fleet`'s computers, once its names for the record are all there, and
/// whether the record names every computer. The record of a permission has a
/// `grant_id` and that of a "no" (`no`) a `deny_id`: either beside the other
/// says two things at once.
fn read_fleet(value: &Value, no: bool) -> Read<(Vec<Computer>, bool)> {
    if !value.is_object() {
        return Err(Damaged);
    }
    let (own, other) = if no {
        ("deny_id", "grant_id")
    } else {
        ("grant_id", "deny_id")
    };
    for key in [own, "record_digest", "row_key"] {
        required(value, key)?;
    }
    if value.get(other).is_some() {
        return Err(Damaged);
    }
    if !no {
        return Ok((read_computers(value, "computers")?, false));
    }
    if !crate::wire::setting_status::lower_hex(&required(value, "record_digest")?, 64) {
        return Err(Damaged);
    }
    match value.get("computers").and_then(Value::as_str) {
        Some("fleet") => Ok((read_computers(value, "states")?, true)),
        Some(_) => Err(Damaged),
        None => Ok((read_computers(value, "computers")?, false)),
    }
}

/// Whether the row waits for this computer's check. A wait for anything else
/// is damaged: the row doesn't count, and nothing here ends the wait.
fn read_waiting(value: &Value) -> Read<bool> {
    let Some(waiting) = value.get("waiting") else {
        return Ok(false);
    };
    let digest = value
        .pointer("/fleet/record_digest")
        .and_then(Value::as_str)
        .is_some_and(|digest| crate::wire::setting_status::lower_hex(digest, 64));
    if digest && waiting.get("reason").and_then(Value::as_str) == Some("needs_check") {
        Ok(true)
    } else {
        Err(Damaged)
    }
}

/// `revoke`, or none for a removal scope this app doesn't know.
fn read_removal(value: &Value) -> Read<Option<Removal>> {
    let Some(members) = value.as_object() else {
        return Err(Damaged);
    };
    let scope = match string(value, "scope")?.ok_or(Damaged)?.as_str() {
        "all_computers" => RemovalScope::AllComputers,
        "this_computer" => RemovalScope::ThisComputer,
        // A failure is read on a removal everywhere alone: beside a scope
        // this app doesn't know it could be read as nothing else.
        _ if member(value, "failed").is_some() => return Err(Damaged),
        _ => return Ok(None),
    };
    if scope == RemovalScope::ThisComputer {
        // A removal kept on this computer alone is its scope and nothing
        // else: a record, computers or `complete` beside it, even empty or
        // null, contradict it.
        return if members.len() == 1 {
            Ok(Some(Removal {
                scope,
                record: None,
                computers: Vec::new(),
                complete: false,
                failed: false,
            }))
        } else {
            Err(Damaged)
        };
    }
    let record = match member(value, "record") {
        None => None,
        Some(record) if record.is_object() => Some(Record {
            id: required(record, "id")?,
            digest: required(record, "digest")?,
        }),
        Some(_) => return Err(Damaged),
    };
    let failed = read_failed(value)?;
    Ok(Some(Removal {
        scope,
        record,
        computers: read_computers(value, "computers")?,
        complete: flag(value, "complete")?,
        failed,
    }))
}

/// The longest failure code the app accepts.
const CODE_MOST: usize = 64;

/// Whether a removal everywhere was ended as failed: its `failed` member
/// is an object whose `code` is 1 to 64 lower-case letters, digits or
/// underscores. The service never sends a failure beside the removal's
/// record or `complete`, so a failure with either is damaged, never read
/// as a success. The code is checked and dropped.
fn read_failed(value: &Value) -> Read<bool> {
    let Some(failed) = member(value, "failed") else {
        return Ok(false);
    };
    let code = failed.get("code").and_then(Value::as_str).ok_or(Damaged)?;
    let lawful = (1..=CODE_MOST).contains(&code.len())
        && code
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_');
    if !lawful || member(value, "record").is_some() || member(value, "complete").is_some() {
        return Err(Damaged);
    }
    Ok(true)
}

/// Whether a row is shared: its `fleet`, scoped `revoke` or `waiting` member
/// is present, whatever its value, even `null`. Only a shared permission can
/// wait, so a row that waits without the rest is a damaged one, never an
/// ordinary permission in force.
pub(in crate::wire) fn is_shared(value: &Value) -> bool {
    ["fleet", "revoke", "waiting"]
        .iter()
        .any(|member| value.get(member).is_some())
}

/// Whether two of the computers share a machine id.
fn repeats(computers: &[Computer]) -> bool {
    let mut seen = BTreeSet::new();
    !computers.iter().all(|c| seen.insert(c.machine_id.as_str()))
}

fn many_local(computers: &[Computer]) -> bool {
    computers.iter().filter(|c| c.this_computer).count() > 1
}

/// A shared row, listed by `enclosing`. It is always kept, under the module
/// that listed it; what couldn't be read flags it.
pub(super) fn shared_row(value: &Value, enclosing: &str) -> Grant {
    let id = text(value, "id");
    let mut grant = super::row(value, id.clone().unwrap_or_default(), enclosing.into());
    // A "no" is known by its own id: one that only names a grant is from a
    // service that lists no way to lift it.
    let no = grant.effect == Effect::Deny
        && value
            .get("fleet")
            .is_some_and(|fleet| fleet.get("deny_id").is_some());
    let named = |key| {
        value
            .get("fleet")
            .and_then(|fleet| text(fleet, key))
            .unwrap_or_default()
    };
    // The legacy marker is an object when present, as on an ordinary row.
    // The row's id and the module that listed it name the row, so neither
    // may be blank.
    let mut damaged = id.as_deref().is_none_or(blank)
        || blank(enclosing)
        || member(value, "revoke_pending").is_some_and(|marker| !marker.is_object())
        || member(value, "fleet_status_unavailable").is_some_and(|flag| !flag.is_boolean());
    let fleet = value.get("fleet");
    let (computers, every_computer) = fleet
        .map_or(Ok(Default::default()), |fleet| read_fleet(fleet, no))
        .unwrap_or_else(|Damaged| {
            damaged = true;
            Default::default()
        });
    grant.waiting = read_waiting(value).unwrap_or_else(|Damaged| {
        damaged = true;
        true
    });
    let (removal, unknown_scope) = match value.get("revoke").map(read_removal) {
        None => (None, false),
        Some(Ok(Some(removal))) => (Some(removal), false),
        Some(Ok(None)) => (None, true),
        Some(Err(Damaged)) => {
            damaged = true;
            (None, false)
        }
    };
    // The service never sends the legacy marker beside a scoped `revoke`.
    // A row with both keeps neither removal: it reads as unscoped, so
    // nothing can count it as a confirmed removal.
    let contradictory = grant.revoke_pending && value.get("revoke").is_some();
    let removal = removal.filter(|_| !contradictory);
    let inner = text(value, "module");
    let sent: BTreeSet<&str> = computers.iter().map(|c| c.machine_id.as_str()).collect();
    let flaw = if damaged || inner.is_none() {
        Some(Flaw::Damaged)
    } else if contradictory {
        Some(Flaw::Contradictory)
    } else if inner.as_deref() != Some(enclosing) {
        Some(Flaw::OtherModule)
    } else if grant.effect != Effect::Allow && !no {
        Some(Flaw::NotAllow)
    } else if no && (grant.waiting || value.get("revoke").is_some()) {
        // Neither waits for a check nor is removed.
        Some(Flaw::Damaged)
    } else if fleet.is_none() {
        Some(Flaw::RemovalWithoutFleet)
    } else if unknown_scope {
        Some(Flaw::UnknownRemovalScope)
    } else if computers.is_empty() && !every_computer {
        Some(Flaw::NoComputers)
    } else if repeats(&computers) || removal.as_ref().is_some_and(|r| repeats(&r.computers)) {
        Some(Flaw::DuplicateComputer)
    } else if many_local(&computers) || removal.as_ref().is_some_and(|r| many_local(&r.computers)) {
        Some(Flaw::ManyLocal)
    } else if removal
        .iter()
        .flat_map(|r| &r.computers)
        .any(|c| !sent.contains(c.machine_id.as_str()))
    {
        Some(Flaw::OutsideFleet)
    } else {
        None
    };
    grant.shared = Some(Shared {
        grant_id: named(if no { "deny_id" } else { "grant_id" }),
        record_digest: named("record_digest"),
        row_key: named("row_key"),
        revoke_all: fleet
            .and_then(|fleet| fleet.get("revoke_all"))
            .and_then(Value::as_bool)
            == Some(true),
        status_unavailable: value
            .get("fleet_status_unavailable")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        computers,
        every_computer,
        removal,
        flaw,
        occurrence: 0,
    });
    grant
}

/// Marks what only the whole list shows, adding a line for each row no
/// removal may name: every row of a module whose id another row of that
/// module shares, when one of them is shared, and each shared row's count
/// of identical rows before it. Equal ids in different modules stay
/// independent.
pub(super) fn mark(grants: &mut [Grant], lines: &mut Vec<String>) {
    let mut rows: HashMap<(String, String), (usize, bool)> = HashMap::new();
    for grant in grants.iter() {
        let entry = rows
            .entry((grant.module.clone(), grant.id.clone()))
            .or_default();
        entry.0 += 1;
        entry.1 |= grant.shared.is_some();
    }
    let mut named: HashMap<Identity, usize> = HashMap::new();
    for grant in grants.iter_mut() {
        let key = (grant.module.clone(), grant.id.clone());
        if let Some(&(count, shared)) = rows.get(&key) {
            grant.aliased = count > 1 && shared;
        }
        if let Some(identity) = grant.identity() {
            let seen = named.entry(identity).or_default();
            if let Some(shared) = grant.shared.as_mut() {
                shared.occurrence = *seen;
            }
            *seen += 1;
        }
    }
    for ((module, id), (count, shared)) in rows {
        if count > 1 && shared {
            lines.push(format!(
                "{module}: {count} rows share the id {}; none can be removed alone",
                clip(&id)
            ));
        }
    }
}

/// Keeps a diagnostic line short whatever the service sent.
pub(super) fn clip(text: &str) -> String {
    const MOST: usize = 80;
    match text.char_indices().nth(MOST) {
        Some((at, _)) => format!("{}\u{2026}", &text[..at]),
        None => text.into(),
    }
}

#[cfg(test)]
mod failed_tests;
#[cfg(test)]
pub(super) mod tests;
