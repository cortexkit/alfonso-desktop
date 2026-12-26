//! `permissions.prepare`: what has to be signed for the rows the person
//! pressed. It is a query, and Approvals keeps nothing of it.
//!
//! Nothing in the answer is taken on trust. Each record is decoded from the
//! bytes that would be signed, belongs to a pressed row by the ids and the
//! digest the page listed, and gives its own sentences and computers. Only
//! names come from the answer.

use std::collections::{BTreeMap, BTreeSet};

use cingulate_grant::{
    CardComputer, DenyComputers, DenyHolder, DenyPayload, DenyRecordFacts, GrantPayload, Name,
    Names, everyday, render_computers, render_deny,
};
use cortexkit_fleet_records::{Computers as RecordComputers, Record as FleetRecord};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use subc_client_rs::CallError;

use super::{Action, FEATURE, ISSUE_SKEW_MS, LIFT_SKEW_MS, Target};
use crate::grant_approval::ConfirmationFacts;
use crate::grant_review::{
    HolderKind, ListedGrant, MAX_PAYLOAD_BYTES, MAX_RECORD_BYTES, decode_bounded, holder_kind,
    plain_name,
};
use crate::signable::SignedRecord;
use crate::wire::result_or_bare;

/// The longest computer name shown: what every module takes for one.
const LONGEST_NAME: usize = 200;

/// Whom one sentence is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Who {
    /// The Fonso with this id.
    Fonso(String),
    /// Every Fonso, now and later.
    Everyone,
    /// Something else, such as everybody in one project folder.
    Other,
}

/// One row of a record in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub words: String,
    pub who: Who,
}

/// One computer a record is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Computer {
    pub machine_id: String,
    /// Its name, with the start of its id where another one has the same
    /// name; for one nobody named, words that say so.
    pub label: String,
    pub named: bool,
}

/// One checked record, with what the dialog says of it.
#[derive(Clone, PartialEq)]
pub struct Record {
    pub(super) signed: SignedRecord,
    /// The record's own id.
    pub(super) id: String,
    /// What it is for: the digest of the listed record it confirms or lifts,
    /// the package of the plugin it lets a Fonso use, or that plugin's tool
    /// that a new rule is about.
    pub(super) of: String,
    pub lines: Vec<Line>,
    /// The computers it is for; none for every one the person has.
    pub computers: Option<Vec<Computer>>,
    /// The "no" it lifts, with its contents; none for a confirmation.
    pub(super) denied: Option<Denied>,
    /// The second key is enough for it, as far as the permission goes
    /// ([`Self::as_prepared`]).
    press: bool,
    issued_at_ms: i64,
    /// From this moment it can't be sent, or gives nothing, any more.
    ends_at_ms: Option<i64>,
}

/// The exact bytes of a listed "no": its record and that record's payload.
#[derive(Clone, PartialEq)]
pub(super) struct Denied {
    pub(super) record: Vec<u8>,
    pub(super) payload: Vec<u8>,
}

impl std::fmt::Debug for Record {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Record").finish_non_exhaustive()
    }
}

impl Record {
    /// The new permission `grant`, checked by the caller, for `of`. The check
    /// of the person is needed for it.
    pub(super) fn granting(grant: ListedGrant, of: &str) -> Self {
        let lines = grant
            .lines
            .iter()
            .zip(grant.payload.rows())
            .zip(&grant.card.rows)
            .map(|((words, row), shown)| Line {
                words: words.clone(),
                who: match holder_kind(row.holder()) {
                    HolderKind::Agent => Who::Fonso(shown.holder.id.clone()),
                    _ => Who::Other,
                },
            })
            .collect();
        let ends_at_ms = grant
            .payload
            .expires_at_ms()
            .map_or(grant.deliver_until_ms, |end| {
                end.min(grant.deliver_until_ms)
            });
        Self {
            id: grant.payload.grant_id().to_owned(),
            of: of.to_owned(),
            lines,
            computers: Some(computers(&grant.card.computers)),
            denied: None,
            press: false,
            issued_at_ms: grant.issued_at_ms,
            ends_at_ms: Some(ends_at_ms),
            signed: grant.signed,
        }
    }

    /// The same for the permission that was served as `entry`. A press alone
    /// may give it when the computer that takes it says so (`signing: "tap"`)
    /// and it is an everyday one by the rule that every service shares. Any
    /// other word, or none, asks for the check.
    pub(super) fn as_prepared(grant: ListedGrant, of: &str, entry: &Value) -> Self {
        let press = entry["signing"] == "tap" && everyday(&grant.payload);
        Self {
            press,
            ..Self::granting(grant, of)
        }
    }

    /// The package of the plugin it lets a Fonso use, the tool that a new
    /// rule is about, or the digest of the listed record it confirms or lifts.
    pub fn of(&self) -> &str {
        &self.of
    }

    /// How many of `targets` belong to it.
    pub fn pressed(&self, targets: &[Target]) -> usize {
        let own = targets.iter();
        own.filter(|one| one.record_digest == self.of).count()
    }

    pub(super) fn sendable_at(&self, now_ms: i64) -> bool {
        let ahead = if self.denied.is_some() {
            LIFT_SKEW_MS
        } else {
            ISSUE_SKEW_MS
        };
        self.issued_at_ms <= now_ms.saturating_add(ahead)
            && self.ends_at_ms.is_none_or(|end| now_ms < end)
    }
}

/// What a permission is for that no list shows yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum New {
    /// The plugins that are turned on for the Fonso with this id.
    Plugins(String),
    /// A rule, by the parameters of the request that adds it.
    Rule(String),
}

/// The checked answer for exactly the rows `targets`, read over the
/// connection at `epoch`.
#[derive(Debug, PartialEq)]
pub struct Prepared {
    pub action: Action,
    pub epoch: u64,
    /// The pressed rows; empty for what is new.
    pub targets: Vec<Target>,
    pub new: Option<New>,
    pub records: Vec<Record>,
    /// The one Fonso every "no" in it is for, by name.
    pub lets: Option<String>,
    /// The names of the services these records name, as the answer gave them.
    /// Only where the answer says that Approvals takes them back with the call
    /// that publishes.
    pub(super) subject_names: Option<Value>,
}

impl Prepared {
    /// The Fonso whose plugins it turns on, by id.
    pub fn switches(&self) -> Option<&str> {
        match &self.new {
            Some(New::Plugins(fonso)) => Some(fonso),
            _ => None,
        }
    }

    /// Whether the second key is enough for what is in it. That key signs one
    /// permission after a press, never several.
    pub(super) fn press_is_enough(&self) -> bool {
        matches!(self.records.as_slice(), [one] if one.press)
    }

    /// How many permissions or "no"s it holds.
    pub fn count(&self) -> usize {
        self.records.iter().map(|record| record.lines.len()).sum()
    }

    /// The dialog's question, which this computer's check repeats.
    pub fn question(&self) -> String {
        self.action.question(self.count(), self.lets.as_deref())
    }

    /// What the one check of the person says; none when it can't say all.
    pub(super) fn facts(&self) -> Option<ConfirmationFacts> {
        let mut seen = BTreeSet::new();
        let mut computers = Vec::new();
        let mut every = false;
        for record in &self.records {
            match &record.computers {
                None => every = true,
                Some(listed) => computers.extend(
                    listed
                        .iter()
                        .filter(|one| seen.insert(one.machine_id.as_str()))
                        .map(|one| one.label.clone()),
                ),
            }
        }
        ConfirmationFacts::page(
            &self.question(),
            self.count(),
            (!every).then_some(computers),
            self.records.len(),
        )
    }
}

/// Why Approvals prepared nothing for some rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeftOut {
    /// The row isn't the one the person saw any more.
    Changed,
    /// The module that holds the row doesn't answer.
    Unreachable,
    /// The module that holds the row lists nothing that can be signed.
    NotProvided,
    /// The row is right, but its signed record isn't back yet: a new "Don't
    /// allow" counts at once, and can be taken back seconds later.
    NotReady,
    /// The device that said "no" has a clock that is ahead, so nothing can
    /// come after that "no" before this moment, in milliseconds.
    DatedAhead(i64),
}

/// Why there is nothing to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Some of the rows, by their places among those asked for, stand in the
    /// way. The others can be asked for again.
    Rows(LeftOut, Vec<usize>),
    /// The answer for so many at once would be too large.
    TooLarge,
    /// No answer, or one this app can't read or check.
    Failed,
}

/// Asks to prepare `targets` for `action`.
pub fn params(action: Action, targets: &[Target]) -> Value {
    json!({
        "action": action.wire(),
        "clientFeatures": [FEATURE],
        "targets": targets
            .iter()
            .map(|target| json!({
                "module": target.module,
                "id": target.id,
                "record_digest": target.record_digest,
            }))
            .collect::<Vec<_>>(),
    })
}

/// The answer to [`params`] with `action` and `targets`, read over the
/// connection at `epoch`.
pub fn read(
    action: Action,
    targets: Vec<Target>,
    epoch: u64,
    reply: Result<&[u8], &CallError>,
) -> Result<Prepared, Refusal> {
    let body = reply.map_err(|error| match error {
        CallError::Module(refusal) if refusal.code == "elicitation_request_too_large" => {
            Refusal::TooLarge
        }
        error => {
            log_line!("permissions: preparing failed: {error}");
            Refusal::Failed
        }
    })?;
    let reply = result_or_bare(body).map_err(|_| Refusal::Failed)?;
    if let Some(outcome) = reply.get("outcome") {
        return Err(refused(&targets, outcome, &reply));
    }
    checked(action, targets, epoch, &reply).ok_or_else(|| {
        log_line!("permissions: what Approvals prepared doesn't match what was asked for");
        Refusal::Failed
    })
}

/// A refusal that names some of `targets`, each at most once.
fn refused(targets: &[Target], outcome: &Value, reply: &Value) -> Refusal {
    let why = match reply["code"].as_str() {
        Some("row_changed") => LeftOut::Changed,
        Some("module_unreachable") => LeftOut::Unreachable,
        Some("not_a_provider") => LeftOut::NotProvided,
        Some("record_not_ready") => LeftOut::NotReady,
        Some("dated_ahead") => match reply["from_ms"].as_i64() {
            Some(from) => LeftOut::DatedAhead(from),
            None => return Refusal::Failed,
        },
        _ => return Refusal::Failed,
    };
    let named: Option<BTreeSet<usize>> = reply["targets"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|one| {
            targets
                .iter()
                .position(|target| one["module"] == target.module && one["id"] == target.id)
        })
        .collect();
    match named {
        Some(named) if outcome == "refused" && !named.is_empty() => {
            Refusal::Rows(why, named.into_iter().collect())
        }
        _ => Refusal::Failed,
    }
}

fn checked(action: Action, targets: Vec<Target>, epoch: u64, reply: &Value) -> Option<Prepared> {
    let entries = reply["records"].as_array()?;
    let mut asked: Vec<&str> = Vec::new();
    for target in &targets {
        if !asked.contains(&target.record_digest.as_str()) {
            asked.push(&target.record_digest);
        }
    }
    if targets.is_empty() || targets.len() > action.most() || entries.len() != asked.len() {
        return None;
    }
    let mut records = Vec::new();
    let mut lets = None;
    for entry in entries {
        let record = match action {
            Action::Confirm => confirmation(entry, &targets)?,
            // Service Connections prepares these ([`super::plugins`],
            // [`super::rules`]).
            Action::SwitchOn | Action::AddRule => return None,
            Action::Lift => {
                let (record, fonso) = lift(entry, &targets, &names(reply)?)?;
                lets = fonso;
                record
            }
        };
        // One record for each that was asked for, and no other.
        let at = asked.iter().position(|digest| *digest == record.of)?;
        asked.swap_remove(at);
        records.push(record);
    }
    Some(Prepared {
        action,
        epoch,
        targets,
        new: None,
        records,
        lets,
        subject_names: publishable_names(reply),
    })
}

/// The answer's `subject_names`, when its `publish_accepts` lists them. An
/// Approvals before 0.79.0 has no such list and refuses the member; anything
/// else the list names is for a newer app.
pub(super) fn publishable_names(reply: &Value) -> Option<Value> {
    let accepts = reply.get("publish_accepts")?.as_array()?;
    let names = reply.get("subject_names")?;
    let readable = names
        .as_object()
        .is_some_and(|names| !names.is_empty() && names.values().all(Value::is_string));
    (readable && accepts.iter().any(|one| one == "subject_names")).then(|| names.clone())
}

/// The id a confirmation has: made from the record it confirms, so that two
/// devices that confirm it at once make one permission and not two.
fn confirming_id(listed: &str) -> String {
    let digest = Sha256::digest(format!("ck-confirm/v1:{listed}"));
    hex::encode(&digest[..16])
}

/// The record that confirms one of `targets`' records: a new permission with
/// the same rows on the same computers that replaces the listed one. It can
/// replace more, because where the listed one waited, its own replacing never
/// took effect. Approvals since 0.81.0 brings the listed one along, and then
/// what differs from it is seen here, and not only that it is another.
fn confirmation(entry: &Value, targets: &[Target]) -> Option<Record> {
    let grant = ListedGrant::decode(entry)
        .inspect_err(|error| log_line!("permissions: a prepared record can't be read: {error:?}"))
        .ok()?;
    let id = grant.payload.grant_id();
    let listed = targets
        .iter()
        .find(|target| confirming_id(&target.record_digest) == id)?
        .record_digest
        .clone();
    let keys: BTreeSet<&str> = grant.payload.rows().iter().map(|r| r.row_key()).collect();
    let mut own = targets.iter().filter(|one| one.record_digest == listed);
    if !own.all(|target| {
        target.module == grant.payload.issuer()
            && keys.contains(target.row_key.as_str())
            && grant.payload.replaces().contains(&target.record_id)
            && target.computers.as_deref() == Some(grant.payload.computers())
    }) {
        return None;
    }
    if let Some(old) = entry.get("confirms")
        && !is_the_same(old, &listed, &grant.payload)
    {
        log_line!("permissions: a prepared record isn't the permission it confirms");
        return None;
    }
    Some(Record::granting(grant, &listed))
}

/// Whether `new` allows exactly what `old`, the listed record with the digest
/// `listed` and its payload, allows, and ends that record and what it had
/// replaced itself, and nothing else.
fn is_the_same(old: &Value, listed: &str, new: &GrantPayload) -> bool {
    let Ok(old) = ListedGrant::decode(old) else {
        return false;
    };
    let digest = old.signed.digest() == listed;
    let old = &old.payload;
    let own = old.replaces().iter().map(String::as_str);
    let ends: BTreeSet<&str> = own.chain([old.grant_id()]).collect();
    digest
        && old.decision() == new.decision()
        && old.rows() == new.rows()
        && old.computers() == new.computers()
        && old.expires_at_ms() == new.expires_at_ms()
        && new
            .replaces()
            .iter()
            .map(String::as_str)
            .collect::<BTreeSet<_>>()
            == ends
}

/// The record that lifts the one "no" of `targets`, and the Fonso it is for
/// when it is for one. A lift names its "no" by id and digest alone, so the
/// "no" itself comes beside it, and its own bytes give the sentences.
fn lift(entry: &Value, targets: &[Target], names: &Names) -> Option<(Record, Option<String>)> {
    let [target] = targets else { return None };
    let record =
        |value: &Value| SignedRecord::decode(&decode_bounded(value.as_str(), MAX_RECORD_BYTES)?);
    let signed = record(&entry["record_b64url"])?;
    let [deny] = entry["denies"].as_array()?.as_slice() else {
        return None;
    };
    let denied = record(&deny["record_b64url"])?;
    let (FleetRecord::DenyLift(lift), FleetRecord::Deny(no)) = (signed.record(), denied.record())
    else {
        return None;
    };
    let [lifted] = lift.lifts.as_slice() else {
        return None;
    };
    let listed = match &no.computers {
        RecordComputers::Listed(ids) => DenyComputers::Listed(ids.clone()),
        RecordComputers::Fleet => DenyComputers::Fleet,
    };
    let ids = match &listed {
        DenyComputers::Listed(ids) => Some(ids.as_slice()),
        DenyComputers::Fleet => None,
    };
    if denied.digest() != target.record_digest
        || lifted.deny_digest != target.record_digest
        || lifted.deny_id != target.record_id
        || no.id != target.record_id
        || no.issuer != target.module
        || lift.issuer != no.issuer
        || lift.fleet_id != no.fleet_id
        || lift.computers != no.computers
        || lift.issued_at_ms < no.issued_at_ms
        || target.computers.as_deref() != ids
    {
        return None;
    }
    let payload_bytes = decode_bounded(deny["payload_b64url"].as_str(), MAX_PAYLOAD_BYTES)?;
    let payload = DenyPayload::decode(
        &payload_bytes,
        DenyRecordFacts {
            id: &no.id,
            issuer: &no.issuer,
            computers: &listed,
            payload_digest: &no.payload_digest,
        },
    )
    .ok()?;
    if !payload.rows().iter().any(|r| r.row_key() == target.row_key) {
        return None;
    }
    let card = render_deny(&payload, names);
    let lines: Vec<Line> = card
        .rows
        .iter()
        .zip(payload.rows())
        .map(|(shown, row)| Line {
            words: shown.line.clone(),
            who: match row.holder() {
                DenyHolder::Agent { agent_id } => Who::Fonso(agent_id.clone()),
                DenyHolder::EveryAgent => Who::Everyone,
                DenyHolder::Project { .. } => Who::Other,
            },
        })
        .collect();
    let fonso = match lines.first().map(|line| &line.who) {
        Some(Who::Fonso(id)) if lines.iter().all(|one| one.who == lines[0].who) => {
            names.agents.get(id).map(|name| name.name.clone())
        }
        _ => None,
    };
    let record = Record {
        id: lift.id.clone(),
        of: target.record_digest.clone(),
        lines,
        computers: ids.map(|ids| computers(&render_computers(ids, names))),
        denied: Some(Denied {
            record: denied.bytes().to_vec(),
            payload: payload_bytes,
        }),
        press: false,
        issued_at_ms: i64::try_from(lift.issued_at_ms).ok()?,
        ends_at_ms: None,
        signed,
    };
    Some((record, fonso))
}

fn computers(shown: &[CardComputer]) -> Vec<Computer> {
    shown
        .iter()
        .map(|one| Computer {
            machine_id: one.machine_id.clone(),
            label: if one.clash {
                format!("{} \u{b7} {}", one.name, one.short_id)
            } else {
                one.name.clone()
            },
            named: one.name_source != "unknown",
        })
        .collect()
}

/// The names beside the records. One that isn't plain text spoils the
/// answer: it would stand in the dialog.
fn names(reply: &Value) -> Option<Names> {
    let plain = |name: &str| plain_name(name) && name.chars().count() <= LONGEST_NAME;
    let read = |key: &str, source: &str| -> Option<BTreeMap<String, Name>> {
        let Some(given) = reply.get(key) else {
            return Some(BTreeMap::new());
        };
        given
            .as_object()?
            .iter()
            .map(|(id, name)| {
                let name = name.as_str().filter(|name| plain(name))?;
                let name = Name {
                    name: name.to_owned(),
                    source: source.to_owned(),
                };
                Some((id.clone(), name))
            })
            .collect()
    };
    let mut computers = BTreeMap::new();
    for (id, given) in reply.get("computers").and_then(Value::as_object)? {
        let source = given["name_source"].as_str()?;
        if source == "unknown" {
            continue;
        }
        let name = given["name"].as_str().filter(|name| plain(name))?;
        let name = Name {
            name: name.to_owned(),
            source: source.to_owned(),
        };
        computers.insert(id.clone(), name);
    }
    Some(Names {
        agents: read("names", "directory")?,
        subjects: read("subject_names", "guard")?,
        computers,
        ..Names::default()
    })
}
