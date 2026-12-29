//! A permission card that offers a choice: one prepared record for each
//! lasting way to use a saved secret, and beside them the choices that hold
//! only on the computer that asks, which name the vault's own statement.
//!
//! The vault files such a card when a Fonso asks for a secret whose
//! permissions count on all of the person's computers. The person sees one
//! request and picks how long it lasts, so every record has to be the very
//! same access, and each option has to belong to exactly one of them. Nothing
//! here goes by an option's label or place: only by its ID and typed members.

use std::sync::Arc;

use serde_json::{Map, Value};

use super::{
    ALTERNATIVES, CarrierEvidence, CheckedRecord, FleetRecord, Form, GrantReview, HolderKind,
    RecordBytes, ReviewError, grant_payload,
};
use crate::signable::{Signable, SignedRecord};
use crate::wire::vault_approval::Duration;
use crate::wire::vault_cards::{FleetUse, ListedComputer, Offered, RecordOffer, offered_use};

const LOCAL_CHOICES: &str = "local_choices";
const LOCAL_STATEMENT: &str = "local_statement_b64url";
const GRANT_HOUR: &str = "hour";

/// Whether the card declares a choice that starts an hour at the yes, even
/// if the rest of the filing can only be declined.
pub(crate) fn offers_hour(carrier: &Value) -> bool {
    carrier[LOCAL_CHOICES]
        .as_array()
        .is_some_and(|choices| choices.iter().any(|choice| choice == "hour"))
}

/// One request has an hour and lasting access, the latter with or without
/// the Fonso's workers.
const MOST_RECORDS: usize = 3;

/// How long a record that isn't lasting holds, from when it was issued.
const HOUR_MS: i64 = 3_600_000;

/// The checked ways to answer a card that offers a choice of records.
#[derive(Debug, PartialEq)]
pub struct Choices {
    records: Vec<RecordChoice>,
    asks: FleetUse,
}

/// One record of such a card, which an answer can pick.
#[derive(Debug, PartialEq)]
pub struct RecordChoice {
    grant_id: String,
    signable: Arc<Signable>,
}

impl RecordChoice {
    pub fn grant_id(&self) -> &str {
        &self.grant_id
    }

    /// What is signed when this record is picked: it alone.
    pub(crate) fn signable(&self) -> &Arc<Signable> {
        &self.signable
    }
}

impl Choices {
    /// In filing order.
    pub fn records(&self) -> &[RecordChoice] {
        &self.records
    }

    /// The record with this ID.
    pub fn record(&self, grant_id: &str) -> Option<&RecordChoice> {
        self.records.iter().find(|one| one.grant_id == grant_id)
    }

    /// What the card asks for, as the one request for a secret it stands for.
    pub(crate) fn asks(&self) -> &FleetUse {
        &self.asks
    }

    /// `records` are `entries` as they were read, each checked by itself.
    pub(super) fn check(
        outer: &Value,
        entries: &[&Map<String, Value>],
        records: &[CheckedRecord],
        evidence: &CarrierEvidence,
    ) -> Result<Self, ReviewError> {
        let refused = ReviewError::Alternatives;
        if !(1..=MOST_RECORDS).contains(&entries.len()) || records.len() != entries.len() {
            return Err(refused);
        }
        let same = |bytes: &RecordBytes, entry| signed_alike(bytes, entry).ok_or(refused);
        let first = same(&evidence.records[0], entries[0])?;
        for (bytes, entry) in evidence.records.iter().zip(entries).skip(1) {
            if same(bytes, entry)? != first {
                return Err(refused);
            }
        }
        let mut offers = records
            .iter()
            .map(offer)
            .collect::<Option<Vec<_>>>()
            .ok_or(refused)?;
        for (at, one) in offers.iter().enumerate() {
            let twice = |other: &RecordOffer| {
                other.grant_id == one.grant_id
                    || (other.duration, other.workers) == (one.duration, one.workers)
            };
            if offers[..at].iter().any(twice) {
                return Err(refused);
            }
        }
        let local = local_choices(&evidence.beside).ok_or(refused)?;
        // A new hour names a lasting alternative, not a record that can be
        // signed as filed. Check that the library can derive the permission
        // before offering *any* of this card's choices. The check's result is
        // discarded: only the press gives the time of the actual record.
        let hour = if let Some(value) = evidence.beside.get(GRANT_HOUR) {
            let id = value["grant_id"].as_str().ok_or(refused)?;
            let from = value["from"].as_str().ok_or(refused)?;
            if value.as_object().is_none_or(|o| o.len() != 2)
                || outer["elicitationId"] == id
                || offers
                    .iter()
                    .any(|o| o.duration == Duration::Hour || o.grant_id == id)
            {
                return Err(refused);
            }
            let at = records
                .iter()
                .position(|r| r.grant_id() == from)
                .ok_or(refused)?;
            let base = &records[at];
            base.issue_hour(id, base.issued_at_ms()).ok_or(refused)?;
            let mut offer = offers[at].clone();
            offer.grant_id = id.to_owned();
            offer.duration = Duration::Hour;
            offers.insert(0, offer);
            Some((at, id))
        } else {
            None
        };
        // The two kinds of hour would give the same button different scope
        // and a different end time. A filing can offer only one of them.
        if local.contains(&Duration::Hour)
            && offers.iter().any(|one| one.duration == Duration::Hour)
        {
            return Err(refused);
        }
        if !options_match(outer, &local, &offers) {
            return Err(refused);
        }
        let row = &records[0].card.rows[0];
        let destination = first.destination().ok_or(refused)?;
        let asks = offered_use(Offered {
            card: outer["elicitationId"].as_str().ok_or(refused)?,
            agent: &row.holder.id,
            secret: &row.subject.id,
            destination,
            sign_in: first.signs_in(),
            statement: evidence.beside.get(LOCAL_STATEMENT).and_then(Value::as_str),
            local,
            expires_at_ms: outer["expiresAtMs"].as_i64().ok_or(refused)?,
            records: offers,
        })
        .map_err(|_| refused)?;
        let mut records: Vec<RecordChoice> = entries
            .iter()
            .zip(&evidence.records)
            .map(|(entry, bytes)| {
                let record = CheckedRecord::decode(
                    outer,
                    entry,
                    bytes,
                    Form::Alternatives,
                    &mut Default::default(),
                )?;
                Ok(RecordChoice {
                    grant_id: record.grant_id().to_owned(),
                    signable: Arc::new(Signable::choice(Arc::new(GrantReview {
                        expires_at_ms: outer["expiresAtMs"].as_i64().ok_or(refused)?,
                        in_answer_scope: record.in_scope,
                        sign_in: super::sign_in(std::slice::from_ref(&record)),
                        records: vec![record],
                        choices: None,
                    }))),
                })
            })
            .collect::<Result<_, ReviewError>>()?;
        if let Some((at, id)) = hour {
            let base = records[at].signable.grant_review().ok_or(refused)?.clone();
            records.insert(
                0,
                RecordChoice {
                    grant_id: id.to_owned(),
                    signable: Arc::new(Signable::hour(base, id)),
                },
            );
        }
        Ok(Self { records, asks })
    }
}

impl CheckedRecord {
    /// Only the checked alternative provides the access. The card supplies
    /// the new ID and the approving press supplies its time on that computer.
    pub(crate) fn issue_hour(&self, id: &str, at: i64) -> Option<SignedRecord> {
        if at < self.issued_at_ms() {
            return None;
        }
        let FleetRecord::Grant(base) = self.signed().record() else {
            return None;
        };
        let bytes = RecordBytes {
            record: None,
            payload: Some(self.signed().payload().to_vec()),
        };
        let (payload, _, _) = grant_payload(base, &bytes).ok()?;
        let (record, payload) = cingulate_grant::hour_grant(base, &payload, id, at).ok()?;
        let bytes = FleetRecord::Grant(record).canonical_bytes().ok()?;
        Some(SignedRecord::decode(&bytes)?.with_payload(payload.canonical_bytes()))
    }
}

/// Recognizing the carrier lets the person decline. It does not make any
/// alternative signable. Choices for one computer still need their statement.
pub(super) fn has_exact_members(carrier: &Map<String, Value>) -> bool {
    carrier.contains_key(LOCAL_CHOICES) == carrier.contains_key(LOCAL_STATEMENT)
        && carrier.keys().all(|key| {
            [ALTERNATIVES, LOCAL_CHOICES, LOCAL_STATEMENT, GRANT_HOUR].contains(&key.as_str())
        })
}

/// Whether `outer` offers exactly one Decline and declines by itself, whatever
/// else it offers.
pub(super) fn has_one_decline(outer: &Value) -> bool {
    let options = outer["options"].as_array();
    let mut declines = options
        .into_iter()
        .flatten()
        .filter(|option| option["id"] == "decline");
    matches!((declines.next(), declines.next()), (Some(one), None) if one["effect"] == "decline")
        && outer["default"] == "decline"
        && outer["onExpiry"] == "deny"
}

/// What the records of one card share, with the parts taken out in which they
/// may differ: the ID, the record's times, how long it lasts and whether the
/// workers are covered, wherever those come back.
#[derive(PartialEq)]
struct Alike {
    record: Value,
    payload: Value,
    card: Value,
}

impl Alike {
    fn destination(&self) -> Option<&Value> {
        self.payload["rows"][0]["subject"].get("destination")
    }

    /// Whether they also let the Fonso press the website's sign-in button.
    /// A row has one action.
    fn signs_in(&self) -> bool {
        self.payload["rows"][0]["actions"][0]["id"] == super::SIGN_IN
    }
}

fn signed_alike(bytes: &RecordBytes, entry: &Map<String, Value>) -> Option<Alike> {
    fn without(value: &mut Value, names: &[&str]) {
        if let Some(fields) = value.as_object_mut() {
            for name in names {
                fields.remove(*name);
            }
        }
    }
    fn rows(value: &mut Value) -> impl Iterator<Item = &mut Value> {
        value["rows"].as_array_mut().into_iter().flatten()
    }
    let read = |bytes: &Option<Vec<u8>>| serde_json::from_slice(bytes.as_deref()?).ok();
    let mut record: Value = read(&bytes.record)?;
    let mut payload: Value = read(&bytes.payload)?;
    let mut card = entry.get("card")?.clone();
    without(
        &mut record,
        &["id", "issued_at_ms", "deliver_until_ms", "payload_digest"],
    );
    without(&mut payload, &["grant_id", "expires_at_ms"]);
    rows(&mut payload).for_each(|row| without(&mut row["holder"], &["workers"]));
    without(&mut card, &["expires_at_ms"]);
    for row in rows(&mut card) {
        without(row, &["row_key"]);
        without(&mut row["holder"], &["workers"]);
    }
    without(&mut card["expert"], &["grant_id"]);
    rows(&mut card["expert"]).for_each(|row| without(row, &["row_key"]));
    Some(Alike {
        record,
        payload,
        card,
    })
}

/// The choice `record` stands for. None unless it is one Fonso's use of one
/// secret, for an hour or until it is revoked, and for the workers only as
/// long as that.
fn offer(record: &CheckedRecord) -> Option<RecordOffer> {
    let ([row], [facts]) = (record.card.rows.as_slice(), record.row_facts()) else {
        return None;
    };
    let workers = row.holder.workers?;
    let duration = match record.card.expires_at_ms {
        None => Duration::Permanent,
        Some(end) if record.issued_at_ms.checked_add(HOUR_MS) == Some(end) && !workers => {
            Duration::Hour
        }
        Some(_) => return None,
    };
    let computers = crate::permission_words::computer_labels(record)
        .map(|(machine_id, label)| ListedComputer { machine_id, label })
        .collect();
    (record.in_scope && facts.holder_kind == HolderKind::Agent).then(|| RecordOffer {
        grant_id: record.grant_id().to_owned(),
        digest: record.signed().digest().to_owned(),
        duration,
        workers,
        computers,
    })
}

/// The choices for one computer alone. None when they can't be read, name one
/// twice, or name one that isn't such a choice.
fn local_choices(beside: &Map<String, Value>) -> Option<Vec<Duration>> {
    let Some(listed) = beside.get(LOCAL_CHOICES) else {
        return Some(Vec::new());
    };
    let mut choices = Vec::new();
    for one in listed.as_array()? {
        let duration = Duration::parse(one.as_str()?)
            .filter(|one| matches!(one, Duration::Once | Duration::Hour | Duration::Session))
            .filter(|one| !choices.contains(one))?;
        choices.push(duration);
    }
    (!choices.is_empty()).then_some(choices)
}

/// Whether the card's options are exactly Decline, each choice for one
/// computer, and each record.
fn options_match(outer: &Value, local: &[Duration], records: &[RecordOffer]) -> bool {
    let Some(options) = outer["options"].as_array() else {
        return false;
    };
    let matches = |option: &Value| {
        let typed = ["grant_id", "duration", "workers"];
        let Some(id) = option["id"].as_str() else {
            return false;
        };
        if id == "decline" {
            return true;
        }
        if option["effect"] != "grant" {
            return false;
        }
        if let Some(grant_id) = id.strip_prefix("grant:") {
            return records.iter().any(|record| {
                record.grant_id == grant_id
                    && option["grant_id"] == grant_id
                    && option["duration"] == record.option_duration()
                    && option["workers"] == record.workers
            });
        }
        local.iter().any(|duration| duration.as_str() == id)
            && typed.iter().all(|name| option.get(*name).is_none())
    };
    let distinct = options.iter().enumerate().all(|(at, option)| {
        let earlier = &options[..at];
        earlier.iter().all(|other| other["id"] != option["id"])
    });
    has_one_decline(outer)
        && distinct
        && options.len() == local.len() + records.len() + 1
        && options.iter().all(matches)
}
