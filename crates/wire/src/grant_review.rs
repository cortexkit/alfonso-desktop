//! Read-only verification of the permission facts on an operator card.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    sync::Arc,
};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use cingulate_grant::{
    GrantPayload, Holder, Name, Names, RecordFacts, SecretKind, permission_lines, render,
};
use cortexkit_fleet_records::{Computers, Grant, Record as FleetRecord};
use serde_json::{Map, Value};

use crate::signable::SignedRecord;

mod choices;

pub(crate) use choices::offers_hour;
pub use choices::{Choices, RecordChoice};
/// A saved login may also cover submitting the form. `use` alone never does.
pub(crate) const SIGN_IN: &str = "sign_in";

pub use cingulate_grant::{
    CardComputer, CardRow, Decision, Effect, GrantCard, PayloadKind, ResourceKind, SubjectKind,
};

// Decoded byte limits of fleet-grant/v1 and grant-payload/v1 and /v2.
pub(crate) const MAX_RECORD_BYTES: usize = 16 * 1024;
pub(crate) const MAX_PAYLOAD_BYTES: usize = 64 * 1024;

// The limits of grant-card-batch/v1 on one card that carries several records.
// It takes as many as one signature covers. An Alfonso up to 0.4.0 stops at 32
// and only declines a longer card.
const BUNDLE_RECORDS: std::ops::RangeInclusive<usize> = 2..=64;
const MAX_BUNDLE_ROWS: usize = 64;
const MAX_BUNDLE_COMPUTERS: usize = 64;
const MAX_BUNDLE_PAYLOAD_BYTES: usize = 256 * 1024;

/// The Credential Vault, by the name it signs its records with.
pub(crate) const ANSWER_ISSUER: &str = "claustrum";
/// Service Connections, by the name it signs its records with.
const CONNECTIONS_ISSUER: &str = "plexus";

/// The name that the service behind `requester`, a card's `requesterLabel`,
/// signs its records with, or none for one whose permissions this app can't
/// read.
fn issuer_of(requester: &str) -> Option<&'static str> {
    match requester {
        "reserved:claustrum" => Some(ANSWER_ISSUER),
        "reserved:plexus" => Some(CONNECTIONS_ISSUER),
        "reserved:cerebellum" => Some("cerebellum"),
        _ => None,
    }
}

/// Whether the service that filed `outer` is one whose permission cards the
/// person can answer in this app. Which of its rows is up to its table
/// ([`ScopeTuple::answered_here`]).
pub(crate) fn from_answerable_service(outer: &Value) -> bool {
    let issuer = outer["requesterLabel"].as_str().and_then(issuer_of);
    matches!(issuer, Some(ANSWER_ISSUER | CONNECTIONS_ISSUER))
}

/// The checked permissions one card asks for, in filing order: a single
/// record, two or more on a card that carries several, or one record for each
/// way to answer a card that offers a choice of them ([`Choices`]). Every
/// record has its own computers. That a record can be read is not evidence
/// that the permission was approved or signed.
#[derive(PartialEq)]
pub struct GrantReview {
    records: Vec<CheckedRecord>,
    expires_at_ms: i64,
    in_answer_scope: bool,
    /// What the card asks when all it asks for is the use of one saved login.
    sign_in: Option<String>,
    /// Which of the records an answer picks, on a card that offers them as
    /// alternatives. An answer to any other card is for all of them.
    choices: Option<Choices>,
}

impl fmt::Debug for GrantReview {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GrantReview").finish_non_exhaustive()
    }
}

/// One signed record of a card, checked against its payload, with this app's
/// own reading of it.
#[derive(PartialEq, Eq)]
pub struct CheckedRecord {
    card: GrantCard,
    row_facts: Vec<RowFacts>,
    payload_kind: PayloadKind,
    payload_digest: String,
    issued_at_ms: i64,
    deliver_until_ms: i64,
    signed: SignedRecord,
    /// Whether the app may answer for every row.
    in_scope: bool,
}

impl fmt::Debug for CheckedRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CheckedRecord").finish_non_exhaustive()
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct RowFacts {
    pub holder_kind: HolderKind,
    pub subject_kind: SubjectKind,
    pub resource_kind: Option<ResourceKind>,
    group_prefix_counts: [usize; 3],
}

impl RowFacts {
    /// How many labels at the start of this effect's rendered list are groups.
    /// An individual action can have the same title as a group.
    pub fn group_prefix_len(&self, effect: Effect) -> usize {
        self.group_prefix_counts[effect_index(effect)]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HolderKind {
    Flow,
    Agent,
    Project,
    Package,
    Computer,
}

/// Refusals contain no text taken from the served card or encoded records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewError {
    Outer,
    Record,
    Payload,
    RecordIssuerMismatch,
    RequesterMismatch,
    /// Two of a card's records give one computer different names.
    Names,
    /// The records can't stand on one card: too many of them, of their rows,
    /// computers or bytes, a repeated ID, another decision than keeping what
    /// is allowed, or a deadline past what one of them allows.
    Bundle,
    /// The records of a card that offers a choice aren't the same access in
    /// different lengths, or its options or the statement for a choice on
    /// one computer don't belong to them.
    Alternatives,
}

/// How a permission card carries its records.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Form {
    /// One record by itself.
    #[default]
    Single,
    /// A list of records that one answer approves together.
    Listed,
    /// A list of records of which an answer picks one.
    Alternatives,
}

/// Decoded carrier bytes are evidence for equality, not a checked record.
/// They cover every record of the card, so a card whose third record changed
/// is another card.
#[derive(Default, PartialEq, Eq)]
pub(crate) struct CarrierEvidence {
    /// One listed record is still not the same card as one that carries that
    /// record by itself.
    form: Form,
    records: Vec<RecordBytes>,
    /// What a card that offers a choice of records carries beside them: the
    /// choices that hold on one computer alone, and the vault's statement
    /// they sign. Empty on every other card.
    beside: Map<String, Value>,
}

#[derive(Default, PartialEq, Eq)]
struct RecordBytes {
    record: Option<Vec<u8>>,
    payload: Option<Vec<u8>>,
}

impl RecordBytes {
    fn read(record: Option<&str>, payload: Option<&str>) -> Self {
        Self {
            record: decode_bounded(record, MAX_RECORD_BYTES),
            payload: decode_bounded(payload, MAX_PAYLOAD_BYTES),
        }
    }

    fn of(entry: &Value) -> Self {
        Self::read(
            entry["record_b64url"].as_str(),
            entry["payload_b64url"].as_str(),
        )
    }
}

impl CarrierEvidence {
    pub(crate) fn read(record: Option<&str>, payload: Option<&str>) -> Self {
        Self {
            records: vec![RecordBytes::read(record, payload)],
            ..Self::default()
        }
    }

    /// The evidence of a card that lists its records, from each entry's
    /// record and payload strings in filing order.
    pub(crate) fn read_listed(entries: &[(Option<String>, Option<String>)]) -> Self {
        Self {
            form: Form::Listed,
            records: entries
                .iter()
                .map(|(record, payload)| RecordBytes::read(record.as_deref(), payload.as_deref()))
                .collect(),
            ..Self::default()
        }
    }

    /// The same for a card that offers a choice of records, with what it
    /// carries `beside` them.
    pub(crate) fn read_alternatives(
        entries: &[(Option<String>, Option<String>)],
        beside: Map<String, Value>,
    ) -> Self {
        Self {
            form: Form::Alternatives,
            beside,
            ..Self::read_listed(entries)
        }
    }

    /// The evidence of an automation's card, from each of its entries in
    /// filing order: a key's record and payload, or the statement of a
    /// connection, which has no payload.
    pub(crate) fn automation(outer: &Value) -> Self {
        let entries = outer["flowInstall"]["secrets"].as_array();
        let bytes = |entry: &Value| match entry["statement_b64url"].as_str() {
            Some(statement) => RecordBytes {
                record: decode_bounded(Some(statement), MAX_RECORD_BYTES),
                payload: Some(Vec::new()),
            },
            None => RecordBytes::of(&entry["grant"]),
        };
        Self {
            form: Form::Listed,
            records: entries.into_iter().flatten().map(bytes).collect(),
            ..Self::default()
        }
    }

    pub(crate) fn from_outer(outer: &Value) -> Self {
        let carrier = &outer["grant"];
        let listed = |member: &str| {
            let entries = carrier.get(member)?.as_array();
            Some(entries.into_iter().flatten().map(RecordBytes::of).collect())
        };
        if let Some(records) = listed(ALTERNATIVES) {
            let mut beside = carrier.as_object().cloned().unwrap_or_default();
            beside.remove(ALTERNATIVES);
            Self {
                form: Form::Alternatives,
                records,
                beside,
            }
        } else if let Some(records) = listed(RECORDS) {
            Self {
                form: Form::Listed,
                records,
                ..Self::default()
            }
        } else {
            Self {
                records: vec![RecordBytes::of(carrier)],
                ..Self::default()
            }
        }
    }

    /// Only this choice has a timestamped record that did not exist when
    /// the request was filed. An older prepared hour is a different choice.
    pub(crate) fn issues_hour(&self, choice: &str) -> bool {
        self.form == Form::Alternatives
            && self
                .beside
                .get("hour")
                .and_then(|hour| hour["grant_id"].as_str())
                .is_some_and(|id| choice.strip_prefix("grant:") == Some(id))
    }

    #[allow(dead_code)] // Used when matching a grant answer or status read.
    pub(crate) fn proves_equal(&self, other: &Self) -> bool {
        !self.records.is_empty()
            && self
                .records
                .iter()
                .all(|bytes| bytes.record.is_some() && bytes.payload.is_some())
            && self == other
    }
}

/// The one member of a carrier that lists several records.
pub(crate) const RECORDS: &str = "records";
/// The member of a carrier that lists one record for each way to answer.
pub(crate) const ALTERNATIVES: &str = "alternatives";

/// The entries `outer` carries, in filing order: the carrier itself for a
/// single record, or each listed one. None when the carrier isn't exactly one
/// of the shapes a card can have. An entry has its record, its payload and the rendering
/// served with them, and nothing else.
fn carrier_entries(outer: &Value) -> Option<Vec<&Map<String, Value>>> {
    let carrier = outer.get("grant")?.as_object()?;
    fn listed(listed: &Value) -> Option<Vec<&Map<String, Value>>> {
        let entries = listed.as_array()?.iter();
        entries.map(Value::as_object).collect()
    }
    let entries = match (carrier.get(ALTERNATIVES), carrier.get(RECORDS)) {
        (Some(alternatives), None) if choices::has_exact_members(carrier) => listed(alternatives)?,
        (None, Some(records)) if carrier.len() == 1 => listed(records)?,
        (None, None) => vec![carrier],
        // A list beside a single record's members, or two kinds of list, is
        // none of the shapes.
        _ => return None,
    };
    entries
        .iter()
        .all(|entry| entry.len() == 3)
        .then_some(entries)
}

/// Whether `outer` carries at least one entry, each with the members a card
/// must have to be declined when it can't be reviewed.
pub(crate) fn has_exact_carrier(outer: &Value) -> bool {
    carrier_entries(outer).is_some_and(|entries| {
        !entries.is_empty()
            && entries.iter().all(|entry| {
                ["record_b64url", "payload_b64url", "card"]
                    .iter()
                    .all(|key| entry.contains_key(*key))
            })
    })
}

#[derive(Default)]
enum DecodedRecord {
    #[default]
    Missing,
    NotGrant,
    Grant {
        issuer_matches: bool,
        distinct_id: bool,
        deliver_until_ms: u64,
    },
}

/// What was read of one record before anything about the card was refused.
#[derive(Default)]
struct DecodeFacts {
    record: DecodedRecord,
    payload_in_scope: Option<bool>,
}

pub(crate) struct ReviewFailure {
    error: ReviewError,
    form: Form,
    facts: Vec<DecodeFacts>,
}

impl ReviewFailure {
    /// Once the outer envelope has been checked independently, any facts already
    /// decoded from the carrier can still rule out answering an unreadable card.
    /// Records that only can't stand on one card together can be declined, and
    /// so can one whose deadline outlasts a record's delivery: declining signs
    /// nothing, and the vault asks again.
    pub(crate) fn permits_decline(&self, deadline_ms: u64) -> bool {
        use ReviewError::*;

        matches!(self.error, Record | Payload | Names | Bundle | Alternatives)
            && self.facts.iter().all(|facts| {
                facts.payload_in_scope != Some(false)
                    && match facts.record {
                        DecodedRecord::Missing => true,
                        DecodedRecord::NotGrant => false,
                        DecodedRecord::Grant {
                            issuer_matches,
                            distinct_id,
                            deliver_until_ms,
                        } => {
                            issuer_matches
                                && distinct_id
                                && (self.form != Form::Single || deadline_ms <= deliver_until_ms)
                        }
                    }
            })
    }
}

/// The question of a card whose every permission is the use of the same saved
/// login, which one computer or several may hold it for.
fn sign_in(records: &[CheckedRecord]) -> Option<String> {
    let asks_use = records
        .iter()
        .all(|record| record.card.decision == Decision::Use);
    let mut subjects = records
        .iter()
        .flat_map(|record| &record.card.rows)
        .map(|row| &row.subject);
    let first = subjects.next().filter(|_| asks_use)?;
    let destination = first.destination.as_ref()?;
    if destination.kind != SecretKind::SiteLogin
        || !subjects
            .all(|other| other.id == first.id && other.destination.as_ref() == Some(destination))
    {
        return None;
    }
    let origins: Vec<&str> = match destination.r#use["origins"].as_array() {
        Some(origins) => origins.iter().filter_map(Value::as_str).collect(),
        None => vec![destination.r#use["origin"].as_str()?],
    };
    Some(crate::vault_view::sign_in_question(&first.id, &origins))
}

impl GrantReview {
    /// A marker selects grant handling even if the carrier cannot be reviewed.
    pub fn has_marker(outer: &Value) -> bool {
        outer["kind"] == "grant" || outer.get("grant").is_some()
    }

    /// Check the carrier, requester, choices, deadlines and every record with
    /// its payload. One record that can't be checked leaves no review.
    /// The caller must pass the unwrapped operator object after checking for
    /// duplicate keys in the raw JSON and validating its transport identity.
    pub fn decode(outer: &Value) -> Result<Arc<Self>, ReviewError> {
        Self::inspect(outer).1.map_err(|failure| failure.error)
    }

    pub(crate) fn inspect(outer: &Value) -> (CarrierEvidence, Result<Arc<Self>, ReviewFailure>) {
        let evidence = CarrierEvidence::from_outer(outer);
        let mut facts = Vec::new();
        let review =
            Self::decode_with_facts(outer, &evidence, &mut facts).map_err(|error| ReviewFailure {
                error,
                form: evidence.form,
                facts,
            });
        (evidence, review)
    }

    fn decode_with_facts(
        outer: &Value,
        evidence: &CarrierEvidence,
        facts: &mut Vec<DecodeFacts>,
    ) -> Result<Arc<Self>, ReviewError> {
        use ReviewError::*;

        if outer["kind"] != "grant" || outer.get("result").is_some() {
            return Err(Outer);
        }
        let entries = carrier_entries(outer).ok_or(Outer)?;
        let form = evidence.form;
        let mut records = Vec::new();
        let mut refused = None;
        // A record that fails doesn't end the reading: what the others are
        // still decides whether the card may be declined here.
        for (entry, bytes) in entries
            .iter()
            .zip(&evidence.records)
            .take(*BUNDLE_RECORDS.end())
        {
            let mut known = DecodeFacts::default();
            match CheckedRecord::decode(outer, entry, bytes, form, &mut known) {
                Ok(record) => records.push(record),
                Err(error) => {
                    refused.get_or_insert(error);
                }
            }
            facts.push(known);
        }
        if let Some(error) = refused {
            return Err(error);
        }
        let choices = match form {
            Form::Single => None,
            Form::Listed => {
                check_bundle(entries.len(), &records, evidence)?;
                None
            }
            Form::Alternatives => Some(Choices::check(outer, &entries, &records, evidence)?),
        };
        Ok(Arc::new(Self {
            expires_at_ms: outer["expiresAtMs"].as_i64().ok_or(Outer)?,
            in_answer_scope: records.iter().all(|record| record.in_scope),
            sign_in: sign_in(&records),
            records,
            choices,
        }))
    }

    /// The ways to answer a card that offers a choice of records; None for
    /// a card whose every record one answer approves.
    pub fn choices(&self) -> Option<&Choices> {
        self.choices.as_ref()
    }

    /// Whether this app may answer for every row of the card. One row it may
    /// not answer for leaves the whole card to the person's phone.
    pub(crate) fn in_answer_scope(&self) -> bool {
        self.in_answer_scope
    }

    /// The card's records in filing order. There is always at least one.
    pub fn records(&self) -> &[CheckedRecord] {
        &self.records
    }

    /// Whether the card carries several records that one answer approves.
    pub fn is_bundle(&self) -> bool {
        self.records.len() > 1 && self.choices.is_none()
    }

    /// The question the person reads: what the yes does, for a card about one
    /// saved login, or else [`Self::title`].
    pub fn question(&self) -> &str {
        self.sign_in.as_deref().unwrap_or(self.title())
    }

    /// The question every record of the card asks, in the words that other
    /// computers check a confirmation of it by.
    pub fn title(&self) -> &'static str {
        self.records[0].card.title
    }

    /// The decision every record of the card asks for.
    pub fn decision(&self) -> Decision {
        self.records[0].card.decision
    }

    /// The module that issued every record of the card.
    pub fn issuer(&self) -> &str {
        &self.records[0].card.expert.issuer
    }

    /// The rows of every record, one record after the other.
    pub fn rows(&self) -> impl Iterator<Item = &CardRow> {
        self.records.iter().flat_map(|record| &record.card.rows)
    }

    /// The different computers the records are for, each once, in the order
    /// the records first name them.
    pub fn computers(&self) -> Vec<&CardComputer> {
        let mut seen = BTreeSet::new();
        self.records
            .iter()
            .flat_map(|record| &record.card.computers)
            .filter(|computer| seen.insert(computer.machine_id.as_str()))
            .collect()
    }

    /// When the last of the records was issued.
    pub fn issued_at_ms(&self) -> i64 {
        let issued = self.records.iter().map(|record| record.issued_at_ms);
        issued.max().unwrap_or_default()
    }

    /// The earliest time by which a computer must receive one of the records.
    pub fn deliver_until_ms(&self) -> i64 {
        let until = self.records.iter().map(|record| record.deliver_until_ms);
        until.min().unwrap_or_default()
    }

    /// The earliest end of a permission on the card, None while every one of
    /// them lasts until it is revoked.
    pub fn first_permission_end_ms(&self) -> Option<i64> {
        let ends = self.records.iter();
        ends.filter_map(|record| record.card.expires_at_ms).min()
    }

    /// Deadline to answer, distinct from both delivery and permission duration.
    pub fn expires_at_ms(&self) -> i64 {
        self.expires_at_ms
    }

    /// A pending review remains readable after its answer deadline. Testing the
    /// supplied time rather than the wall clock makes replay deterministic.
    pub fn is_expired_at(&self, now_ms: i64) -> bool {
        now_ms >= self.expires_at_ms
    }

    /// Locate the local computer in the checked list ([`Self::computers`])
    /// using its verified machine ID. Names and short IDs are display text,
    /// not identity.
    pub fn this_computer_index(&self, verified_machine_id: &str) -> Option<usize> {
        self.computers()
            .iter()
            .position(|computer| computer.machine_id == verified_machine_id)
    }
}

impl CheckedRecord {
    fn decode(
        outer: &Value,
        entry: &Map<String, Value>,
        bytes: &RecordBytes,
        form: Form,
        facts: &mut DecodeFacts,
    ) -> Result<Self, ReviewError> {
        use ReviewError::*;

        let signed = signed_record(bytes)?;
        let FleetRecord::Grant(record) = signed.record() else {
            facts.record = DecodedRecord::NotGrant;
            return Err(Record);
        };
        facts.record = DecodedRecord::Grant {
            issuer_matches: outer["requesterLabel"].as_str().and_then(issuer_of)
                == Some(record.issuer.as_str()),
            distinct_id: outer["elicitationId"] != record.id,
            deliver_until_ms: record.deliver_until_ms,
        };
        let (payload, issued_at_ms, deliver_until_ms) = grant_payload(record, bytes)?;
        let issuer = payload.issuer();
        let from_vault = issuer == ANSWER_ISSUER;
        let in_scope = scope_tuples(&payload).all(|row| match form {
            Form::Alternatives => from_vault && row == AGENT_SECRET_USE,
            Form::Single | Form::Listed => row.answered_here(issuer),
        });
        facts.payload_in_scope = Some(match form {
            Form::Single => in_scope,
            // Another decision only keeps the records off one card. It
            // doesn't make the rows a kind this app may not decline.
            Form::Listed => scope_tuples(&payload).all(|row| {
                let kept = ScopeTuple {
                    decision: Decision::KeepExisting,
                    ..row
                };
                kept.answered_here(issuer)
            }),
            // A choice is only ever offered about a saved secret, whose
            // cards this app has always declined.
            Form::Alternatives => from_vault,
        });
        if record.issuer != payload.issuer() {
            return Err(RecordIssuerMismatch);
        }
        check_outer(outer, &payload, deliver_until_ms, form)?;

        let card = render(&payload, &names_beside(&payload, &entry["card"]));

        let row_facts = payload.rows().iter().map(row_facts).collect();
        Ok(Self {
            card,
            row_facts,
            payload_kind: payload.kind(),
            payload_digest: record.payload_digest.clone(),
            issued_at_ms,
            deliver_until_ms,
            signed: signed.with_payload(payload.canonical_bytes()),
            in_scope,
        })
    }

    /// What is signed for this record: its own bytes, never the served card.
    pub(crate) fn signed(&self) -> &SignedRecord {
        &self.signed
    }

    /// The ID the record is stored under.
    pub fn grant_id(&self) -> &str {
        &self.card.expert.grant_id
    }

    pub fn card(&self) -> &GrantCard {
        &self.card
    }

    /// Extra typed facts in the same payload order as the rendered rows.
    pub fn row_facts(&self) -> &[RowFacts] {
        &self.row_facts
    }

    pub fn payload_kind(&self) -> PayloadKind {
        self.payload_kind
    }

    pub fn payload_digest(&self) -> &str {
        &self.payload_digest
    }

    pub fn issued_at_ms(&self) -> i64 {
        self.issued_at_ms
    }

    pub fn deliver_until_ms(&self) -> i64 {
        self.deliver_until_ms
    }

    /// Every computer this record names, with the name and where the name
    /// comes from: those it is for, those its flows run on, and those its
    /// destinations are on.
    fn named_computers(&self) -> impl Iterator<Item = (&str, &str, &str)> {
        let recipients = self.card.computers.iter().map(|one| {
            (
                one.machine_id.as_str(),
                one.name.as_str(),
                one.name_source.as_str(),
            )
        });
        let in_rows = self.card.rows.iter().flat_map(|row| {
            let runner = row
                .holder
                .flow
                .as_ref()
                .map(|flow| (flow.machine_id.as_str(), &flow.computer));
            let destination = row
                .subject
                .destination
                .as_ref()
                .and_then(|destination| destination.machine_id.as_deref())
                .zip(row.subject.destination_computer.as_ref());
            [runner, destination]
                .into_iter()
                .flatten()
                .map(|(id, named)| (id, named.name.as_str(), named.name_source.as_str()))
        });
        recipients.chain(in_rows)
    }

    /// The IDs of every computer this record names, repeats included.
    pub(crate) fn machine_ids(&self) -> impl Iterator<Item = &str> {
        self.named_computers().map(|(id, _, _)| id)
    }
}

fn signed_record(bytes: &RecordBytes) -> Result<SignedRecord, ReviewError> {
    let record = bytes.record.as_deref().ok_or(ReviewError::Record)?;
    SignedRecord::decode(record).ok_or(ReviewError::Record)
}

/// The permissions `bytes` carry for `record`, checked against it, and when
/// the record was issued and until when it can be delivered.
fn grant_payload(
    record: &Grant,
    bytes: &RecordBytes,
) -> Result<(GrantPayload, i64, i64), ReviewError> {
    use ReviewError::{Payload, Record};

    let Computers::Listed(computers) = &record.computers else {
        return Err(Record);
    };
    let issued_at_ms = i64::try_from(record.issued_at_ms).map_err(|_| Record)?;
    let deliver_until_ms = i64::try_from(record.deliver_until_ms).map_err(|_| Record)?;
    let payload = GrantPayload::decode(
        bytes.payload.as_deref().ok_or(Payload)?,
        RecordFacts {
            id: &record.id,
            computers,
            payload_digest: &record.payload_digest,
            issued_at_ms,
        },
    )
    .map_err(|_| Payload)?;
    Ok((payload, issued_at_ms, deliver_until_ms))
}

/// A permission's record that no card asks about, such as one the
/// Permissions page has the person confirm.
pub(crate) struct ListedGrant {
    pub(crate) signed: SignedRecord,
    pub(crate) payload: GrantPayload,
    pub(crate) card: GrantCard,
    /// One sentence for each row, made here from the signed bytes.
    pub(crate) lines: Vec<String>,
    /// The names the served card gave for what the payload names by ID.
    pub(crate) names: Names,
    pub(crate) issued_at_ms: i64,
    pub(crate) deliver_until_ms: i64,
}

impl ListedGrant {
    /// Reads `entry` (`record_b64url`, `payload_b64url`, `card`). It takes
    /// only names from what was served: the card and the sentences are made
    /// here from the bytes that get signed.
    pub(crate) fn decode(entry: &Value) -> Result<Self, ReviewError> {
        let bytes = RecordBytes::of(entry);
        let signed = signed_record(&bytes)?;
        let FleetRecord::Grant(record) = signed.record() else {
            return Err(ReviewError::Record);
        };
        let (payload, issued_at_ms, deliver_until_ms) = grant_payload(record, &bytes)?;
        if record.issuer != payload.issuer() {
            return Err(ReviewError::RecordIssuerMismatch);
        }
        let names = names_beside(&payload, &entry["card"]);
        let card = render(&payload, &names);
        let lines = permission_lines(&payload, &names);
        Ok(Self {
            signed: signed.with_payload(payload.canonical_bytes()),
            payload,
            card,
            lines,
            names,
            issued_at_ms,
            deliver_until_ms,
        })
    }
}

/// What must hold between the `listed` records of one card, beyond each
/// record's own checks. `records` are the ones read, in filing order.
fn check_bundle(
    listed: usize,
    records: &[CheckedRecord],
    evidence: &CarrierEvidence,
) -> Result<(), ReviewError> {
    let mut ids = BTreeSet::new();
    let mut computers = BTreeSet::new();
    let mut rows = 0;
    let mut fits = BUNDLE_RECORDS.contains(&listed);
    for record in records {
        fits &= ids.insert(record.grant_id()) && record.card.decision == Decision::KeepExisting;
        rows += record.card.rows.len();
        computers.extend(record.card.computers.iter().map(|one| &one.machine_id));
    }
    let payloads = evidence
        .records
        .iter()
        .filter_map(|one| one.payload.as_ref());
    fits &= rows <= MAX_BUNDLE_ROWS
        && computers.len() <= MAX_BUNDLE_COMPUTERS
        && payloads.map(Vec::len).sum::<usize>() <= MAX_BUNDLE_PAYLOAD_BYTES;
    if !fits {
        return Err(ReviewError::Bundle);
    }
    // The page lists each computer once, so one computer has one name. The
    // name made up for a computer nobody named holds as much of its ID as its
    // own record needs, which can differ between records.
    let mut names = BTreeMap::new();
    for (id, name, source) in records.iter().flat_map(CheckedRecord::named_computers) {
        let named = (source != "unknown").then_some((name, source));
        if *names.entry(id).or_insert(named) != named {
            return Err(ReviewError::Names);
        }
    }
    Ok(())
}

pub(crate) fn decode_bounded(text: Option<&str>, max_bytes: usize) -> Option<Vec<u8>> {
    let text = text?;
    if text.len() > (max_bytes * 4).div_ceil(3) {
        return None;
    }
    let bytes = URL_SAFE_NO_PAD.decode(text).ok()?;
    (bytes.len() <= max_bytes).then_some(bytes)
}

fn check_outer(
    outer: &Value,
    payload: &GrantPayload,
    deliver_until_ms: i64,
    form: Form,
) -> Result<(), ReviewError> {
    use ReviewError::{Alternatives, Bundle, Outer, RequesterMismatch};

    let requester = outer["requesterLabel"].as_str().and_then(issuer_of);
    if requester != Some(payload.issuer()) {
        return Err(RequesterMismatch);
    }
    let id = outer["elicitationId"].as_str().ok_or(Outer)?;
    // A card that offers a choice has one option for each way to answer,
    // which are checked against its records together ([`Choices::check`]).
    let offered = form == Form::Alternatives || has_grant_choices(outer);
    if id.is_empty() || id == payload.grant_id() || !offered {
        return Err(Outer);
    }
    match outer["expiresAtMs"].as_i64() {
        Some(expiry) if (0..=deliver_until_ms).contains(&expiry) => Ok(()),
        Some(expiry) if expiry > deliver_until_ms => Err(match form {
            Form::Single => Outer,
            Form::Listed => Bundle,
            Form::Alternatives => Alternatives,
        }),
        _ => Err(Outer),
    }
}

/// Whether `outer` can be declined as far as its options go, though it can't
/// be reviewed: it offers exactly the two of an ordinary permission or, on a
/// card with a choice of records, one Decline among whatever else.
pub(crate) fn has_decline(outer: &Value) -> bool {
    if outer["grant"].get(ALTERNATIVES).is_some() {
        choices::has_one_decline(outer)
    } else {
        has_grant_choices(outer)
    }
}

pub(crate) fn has_grant_choices(outer: &Value) -> bool {
    let Some(options) = outer["options"].as_array() else {
        return false;
    };
    let has_option = |id, effect| {
        options.iter().any(|option| {
            option["id"].as_str() == Some(id) && option["effect"].as_str() == Some(effect)
        })
    };
    options.len() == 2
        && has_option("approve", "grant")
        && has_option("decline", "decline")
        && outer["default"] == "decline"
        && outer["onExpiry"] == "deny"
}

/// Edit a recorded permission example for core and window tests. Use the
/// grant library's encoding so the real decoder can check the changed card.
/// Returns the encoded payload length before base64, for the size check.
#[cfg(any(test, feature = "test-support"))]
pub fn edit_fixture(
    outer: &mut Value,
    edit: impl FnOnce(&mut Value, &mut Value, &mut Value),
) -> usize {
    let length = edit_entry(&mut outer["grant"], edit);
    outer["title"] = outer["grant"]["card"]["title"].clone();
    length
}

/// [`edit_fixture`] for record `index` of a card that lists several. The
/// card's own title stays, as the records share it.
#[cfg(any(test, feature = "test-support"))]
pub fn edit_listed_fixture(
    outer: &mut Value,
    index: usize,
    edit: impl FnOnce(&mut Value, &mut Value, &mut Value),
) -> usize {
    let listed = match outer["grant"].get(ALTERNATIVES) {
        Some(_) => ALTERNATIVES,
        None => RECORDS,
    };
    edit_entry(&mut outer["grant"][listed][index], edit)
}

#[cfg(any(test, feature = "test-support"))]
fn edit_entry(entry: &mut Value, edit: impl FnOnce(&mut Value, &mut Value, &mut Value)) -> usize {
    let decode = |key| -> Value {
        let bytes = URL_SAFE_NO_PAD
            .decode(entry[key].as_str().unwrap())
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    };
    let mut payload = decode("payload_b64url");
    let mut record = decode("record_b64url");
    edit(&mut payload, &mut entry["card"], &mut record);
    let canonical =
        |value: &Value| cingulate_grant::canonicalize(&serde_json::to_vec(value).unwrap()).unwrap();
    let bytes = canonical(&payload);
    record["payload_digest"] = crate::wire::upload::sha256(&bytes).into();
    entry["payload_b64url"] = URL_SAFE_NO_PAD.encode(&bytes).into();
    entry["record_b64url"] = URL_SAFE_NO_PAD.encode(canonical(&record)).into();
    bytes.len()
}

/// The names that `served`, the service's own reading of `payload`, gives
/// what the payload names by ID. Nothing else of it is taken, and none of it
/// can keep a permission from being reviewed: another version of the library
/// may have written it, with other words or another form. What has no usable
/// name there stands under its ID.
fn names_beside(payload: &GrantPayload, served: &Value) -> Names {
    // Both keep payload order. Use the typed IDs at those positions rather
    // than interpreting a row key or using a displayed name as a key.
    let mut names = Names::default();
    for (at, row) in payload.rows().iter().enumerate() {
        let served = &served["rows"][at];
        let holder = &served["holder"];
        match row.holder() {
            Holder::Agent { agent_id, .. } => {
                add_name(holder, "id", agent_id, ANY_SOURCE, &mut names.agents);
            }
            Holder::Project { project_root } => {
                add_name(holder, "id", project_root, ANY_SOURCE, &mut names.projects);
            }
            Holder::Package { name } => {
                add_name(holder, "id", name, ANY_SOURCE, &mut names.packages);
            }
            Holder::Computer => {}
            Holder::Flow { machine_id, .. } => {
                add_label(
                    &holder["flow"]["computer"],
                    machine_id,
                    OWN_COMPUTERS,
                    &mut names.computers,
                );
            }
        }
        // The destination need not be a computer receiving this permission.
        if let Some(id) = row
            .subject()
            .destination
            .as_ref()
            .and_then(|d| d.machine_id.as_deref())
        {
            add_label(
                &served["subject"]["destination_computer"],
                id,
                OWN_COMPUTERS,
                &mut names.computers,
            );
        } else if row.subject().kind != SubjectKind::Secret {
            add_name(
                &served["subject"],
                "id",
                &row.subject().id,
                ANY_SOURCE,
                &mut names.subjects,
            );
        }
    }
    for (at, id) in payload.computers().iter().enumerate() {
        add_name(
            &served["computers"][at],
            "machine_id",
            id,
            OWN_COMPUTERS,
            &mut names.computers,
        );
    }
    names
}

/// A name from wherever the service has it: its directory, the catalog, or
/// the module that asks. Which one is open text and isn't shown. The name is
/// display text either way: what the person signs is the ID in the payload.
pub(crate) const ANY_SOURCE: &[&str] = &[];

/// Where the name of one of the person's own computers comes from. The card
/// says when a computer isn't one of them, so a name from elsewhere isn't
/// taken.
pub(crate) const OWN_COMPUTERS: &[&str] = &["paired", "fleet"];

/// Takes the name `served` gives `id`, unless it is about another ID
/// ([`add_label`] says what else keeps a name out).
pub(crate) fn add_name(
    served: &Value,
    id_member: &str,
    id: &str,
    sources: &[&str],
    names: &mut BTreeMap<String, Name>,
) {
    if served[id_member] == id {
        add_label(served, id, sources, names);
    }
}

/// Takes the name in `served` for `id`, unless it comes from a source not
/// among `sources`, isn't plain text, or `id` has one already.
pub(crate) fn add_label(
    served: &Value,
    id: &str,
    sources: &[&str],
    names: &mut BTreeMap<String, Name>,
) {
    let (Some(name), Some(source)) = (served["name"].as_str(), served["name_source"].as_str())
    else {
        return;
    };
    // "unknown" marks a name that the service made up from the ID.
    let known = match sources {
        [] => !source.is_empty() && source != "unknown",
        _ => sources.contains(&source),
    };
    if known && plain_name(name) {
        names.entry(id.into()).or_insert_with(|| Name {
            name: name.into(),
            source: source.into(),
        });
    }
}

pub(crate) fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && name.trim() == name
        && name.chars().all(|c| {
            !c.is_control()
                && !matches!(
                    c,
                    '\u{061c}' | '\u{200e}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
                )
        })
}

fn effect_index(effect: Effect) -> usize {
    match effect {
        Effect::Read => 0,
        Effect::Change => 1,
        Effect::Send => 2,
    }
}

pub(crate) fn holder_kind(holder: &Holder) -> HolderKind {
    match holder {
        Holder::Agent { .. } => HolderKind::Agent,
        Holder::Project { .. } => HolderKind::Project,
        Holder::Package { .. } => HolderKind::Package,
        Holder::Computer => HolderKind::Computer,
        Holder::Flow { .. } => HolderKind::Flow,
    }
}

fn row_facts(row: &cingulate_grant::Row) -> RowFacts {
    let mut group_prefix_counts = [0; 3];
    for group in row.groups() {
        group_prefix_counts[effect_index(group.effect)] += 1;
    }
    RowFacts {
        holder_kind: holder_kind(row.holder()),
        subject_kind: row.subject().kind,
        resource_kind: row.resource().map(|resource| resource.kind),
        group_prefix_counts,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ScopeTuple {
    payload_kind: PayloadKind,
    decision: Decision,
    holder: HolderKind,
    subject: SubjectKind,
    resource: Option<ResourceKind>,
    has_actions: bool,
    has_groups: bool,
}

const BOT_REPOSITORY_USE: ScopeTuple = ScopeTuple {
    payload_kind: PayloadKind::V2,
    decision: Decision::Use,
    holder: HolderKind::Agent,
    subject: SubjectKind::Bot,
    resource: Some(ResourceKind::Repository),
    has_actions: false,
    has_groups: true,
};

impl ScopeTuple {
    /// Whether this app may answer for such a row on a card of the service
    /// that signs as `issuer`.
    fn answered_here(&self, issuer: &str) -> bool {
        match issuer {
            ANSWER_ISSUER => *self == NEW_SCOPE || KEEP_SCOPE.contains(self),
            CONNECTIONS_ISSUER => PLUGIN_KEEP_SCOPE.contains(self),
            _ => false,
        }
    }
}

/// The rows this app may answer for when they give something new.
const NEW_SCOPE: ScopeTuple = BOT_REPOSITORY_USE;

const BOT_REPOSITORY_KEEP: ScopeTuple = ScopeTuple {
    decision: Decision::KeepExisting,
    ..BOT_REPOSITORY_USE
};

const AGENT_SECRET_KEEP: ScopeTuple = ScopeTuple {
    payload_kind: PayloadKind::V2,
    decision: Decision::KeepExisting,
    holder: HolderKind::Agent,
    subject: SubjectKind::Secret,
    resource: None,
    has_actions: true,
    has_groups: false,
};

/// A Fonso's request for a saved secret, which this app answers on a card
/// that offers a choice of records and on no other.
const AGENT_SECRET_USE: ScopeTuple = ScopeTuple {
    decision: Decision::Use,
    ..AGENT_SECRET_KEEP
};

const FLOW_SECRET_KEEP: ScopeTuple = ScopeTuple {
    holder: HolderKind::Flow,
    ..AGENT_SECRET_KEEP
};

const FLOW_CREDENTIAL_KEEP: ScopeTuple = ScopeTuple {
    subject: SubjectKind::Credential,
    ..FLOW_SECRET_KEEP
};

/// The rows this app may answer for when they keep what is already allowed,
/// on a card with one record or with several. These are more kinds than
/// [`NEW_SCOPE`] has: this app's review of the others as something new hasn't
/// been settled. The page shows a secret's or a credential's destination in
/// place of a resource, so a row with a resource isn't here.
const KEEP_SCOPE: [ScopeTuple; 6] = [
    BOT_REPOSITORY_KEEP,
    AGENT_SECRET_KEEP,
    FLOW_SECRET_KEEP,
    // A credential's row names its actions, groups of them, or both.
    FLOW_CREDENTIAL_KEEP,
    ScopeTuple {
        has_groups: true,
        ..FLOW_CREDENTIAL_KEEP
    },
    ScopeTuple {
        has_actions: false,
        has_groups: true,
        ..FLOW_CREDENTIAL_KEEP
    },
];

/// What a Fonso may already do with a plugin: use the plugin, or use one of
/// its tools without asking, which its action names.
const PLUGIN_KEEP: ScopeTuple = ScopeTuple {
    payload_kind: PayloadKind::V1,
    decision: Decision::KeepExisting,
    holder: HolderKind::Agent,
    subject: SubjectKind::Package,
    resource: None,
    has_actions: true,
    has_groups: false,
};

/// The rows of Service Connections this app may answer for: the permissions
/// for plugins that the person gave earlier, which a card asks them to keep.
/// New ones are given where the plugin is turned on and on a call's own card,
/// never on a card like this.
const PLUGIN_KEEP_SCOPE: [ScopeTuple; 2] = [
    PLUGIN_KEEP,
    // Emails to one address or domain, sent without asking.
    ScopeTuple {
        subject: SubjectKind::Connection,
        resource: Some(ResourceKind::Email),
        ..PLUGIN_KEEP
    },
];

fn scope_tuples(payload: &GrantPayload) -> impl Iterator<Item = ScopeTuple> + '_ {
    payload.rows().iter().map(|row| ScopeTuple {
        payload_kind: payload.kind(),
        decision: payload.decision(),
        holder: holder_kind(row.holder()),
        subject: row.subject().kind,
        resource: row.resource().map(|resource| resource.kind),
        has_actions: !row.actions().is_empty(),
        has_groups: !row.groups().is_empty(),
    })
}

#[cfg(test)]
pub(crate) mod bundle_tests;
#[cfg(test)]
pub(crate) mod choices_tests;
#[cfg(test)]
mod plugins_tests;

#[cfg(test)]
mod scope_tests {
    use super::*;

    #[test]
    fn grant_carrier_limits_are_independent_and_include_the_exact_bound() {
        let record = URL_SAFE_NO_PAD.encode(vec![1; MAX_RECORD_BYTES]);
        let payload = URL_SAFE_NO_PAD.encode(vec![2; MAX_PAYLOAD_BYTES]);
        let large_record = URL_SAFE_NO_PAD.encode(vec![1; MAX_RECORD_BYTES + 1]);
        let large_payload = URL_SAFE_NO_PAD.encode(vec![2; MAX_PAYLOAD_BYTES + 1]);
        let bytes = CarrierEvidence::read(Some(&record), Some(&large_payload));
        assert_eq!(
            bytes.records[0].record.as_deref().map(<[u8]>::len),
            Some(16_384)
        );
        assert!(bytes.records[0].payload.is_none());
        let bytes = CarrierEvidence::read(Some(&large_record), Some(&payload));
        assert!(bytes.records[0].record.is_none());
        assert_eq!(
            bytes.records[0].payload.as_deref().map(<[u8]>::len),
            Some(65_536)
        );
    }

    #[test]
    fn grant_scope_is_exactly_the_tuples_served_for_the_two_bot_grants() {
        let fixture: Value =
            serde_json::from_str(fixture!("bot-grants-served-v1/cases.json")).unwrap();
        let mut observed = Vec::new();
        for (case, (name, rows)) in fixture["cases"]
            .as_array()
            .unwrap()
            .iter()
            .zip([("proposal", 1), ("migration", 37)])
        {
            assert_eq!(case["case"], name);
            let outer = &case["paired_desktop_get"]["reply"]["result"];
            let (carrier, review) = GrantReview::inspect(outer);
            let review = review.map_err(|failure| failure.error).unwrap();
            let [checked] = review.records() else {
                panic!("a bot grant has one record");
            };
            let FleetRecord::Grant(record) = checked.signed.record() else {
                panic!("a review must retain its checked grant record");
            };
            let Computers::Listed(computers) = &record.computers else {
                panic!("a bot grant must name its computers");
            };
            let payload = GrantPayload::decode(
                carrier.records[0].payload.as_deref().unwrap(),
                RecordFacts {
                    id: &record.id,
                    computers,
                    payload_digest: &record.payload_digest,
                    issued_at_ms: review.issued_at_ms(),
                },
            )
            .unwrap();
            assert_eq!(payload.rows().len(), rows);
            for tuple in scope_tuples(&payload) {
                if !observed.contains(&tuple) {
                    observed.push(tuple);
                }
            }
        }
        assert_eq!(observed, [NEW_SCOPE, BOT_REPOSITORY_KEEP]);
        for tuple in &observed {
            assert!(tuple.answered_here(ANSWER_ISSUER));
            assert!(!tuple.answered_here(CONNECTIONS_ISSUER));
        }
    }
}
