//! The permissions that the ticks in a package's review give, such as "Which
//! Fonsos may use Gmail?" before Gmail is installed.
//!
//! The review itself carries what each list offers, so what Agents and
//! Projects then prepares for the ticks is compared with it byte by byte: the
//! shared library makes the same records from the same offer and ticks
//! ([`PickedGrant`]). One press on Install signs all of them under one check
//! of the person, and they go with the apply, or nothing goes.

use std::sync::{Arc, Weak};
use std::time::Instant;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::TimeZone;
use cingulate_grant::PickedGrant;
use serde_json::Value;
use subc_client_rs::CallError;

use super::answer::NotPicked;
use super::permission::{Known, Permission, distinct};
use super::{
    Key, Prepared, Refusal, Review as Signs, SigningJob, SigningResult, TICKED_AT_ONCE, framed,
};
use crate::gate::{Gate, Operation};
use crate::grant_review::decode_bounded;
use crate::wire::card_picks::Selections;
use crate::wire::projects::review::{Pick, Review};
use crate::wire::result_or_bare;

/// The most bytes of signed permissions that one apply takes.
const MOST_BYTES: usize = 1024 * 1024;
/// The most a signed permission has beside its record, its contents and the
/// list of digests: its signer, the signature and the names of its members.
const BESIDE: usize = 1024;

/// What the list `pick` offers to sign. None for one that signs nothing, and
/// an error for one whose offer can't be read or isn't about its options.
fn offer(pick: &Pick) -> Option<Result<PickedGrant, ()>> {
    let served = pick.grant.as_ref()?;
    let read = || {
        let offer = PickedGrant::decode(served).ok()?;
        let records = served["records"].as_array()?;
        // Each option of such a list is a Fonso, named by its own id, so what
        // the person ticks can't stand for another one.
        let own = records.iter().all(|record| {
            record["holders"].as_object().is_some_and(|holders| {
                holders.iter().all(|(id, holder)| {
                    let holder = &holder["holder"];
                    holder["kind"] == "agent"
                        && holder["agent_id"] == *id
                        && pick.options.iter().any(|option| option.id == *id)
                })
            })
        });
        own.then_some(offer)
    };
    Some(read().ok_or(()))
}

/// Whether what `pick` offers to sign, if anything, can be read and is about
/// its own options.
pub fn readable(pick: &Pick) -> bool {
    offer(pick).is_none_or(|offer| offer.is_ok())
}

/// The keys of the review's lists whose ticks sign.
pub fn lists(review: &Review) -> impl Iterator<Item = &str> {
    let picks = review.picks.iter().flat_map(|picks| &picks.sections);
    picks
        .filter(|pick| pick.grant.is_some())
        .map(|pick| pick.key.as_str())
}

/// The permissions prepared for some ticks of a review.
#[derive(Debug, PartialEq)]
pub struct Picked {
    permissions: Vec<Permission>,
    /// Every service they pass through takes one signature over several.
    takes_list: bool,
}

impl Picked {
    pub fn permissions(&self) -> &[Permission] {
        &self.permissions
    }
}

/// The answer to `catalog.review_picked_grants` for the ticks `selections` in
/// `review`: exactly the permissions the review offers for them.
pub fn picked(
    review: &Review,
    selections: &Selections,
    reply: Result<&[u8], &CallError>,
) -> Result<Picked, NotPicked> {
    let body = reply.map_err(|error| {
        log_line!("permissions: preparing a review's ticks failed: {error}");
        match error {
            // Its answer has the same limit of size as the apply.
            CallError::Module(refusal) if refusal.code == "reply_too_large" => NotPicked::TooMany,
            _ => NotPicked::Failed,
        }
    })?;
    let reply = result_or_bare(body).map_err(|_| NotPicked::Failed)?;
    let grants = reply["grants"].as_array().ok_or(NotPicked::Failed)?;
    if grants.len() > TICKED_AT_ONCE {
        return Err(NotPicked::TooMany);
    }
    exactly(review, selections, &reply, grants).ok_or_else(|| {
        log_line!("permissions: what was prepared for a review isn't what it offers");
        NotPicked::Failed
    })
}

fn exactly(
    review: &Review,
    selections: &Selections,
    reply: &Value,
    grants: &[Value],
) -> Option<Picked> {
    let same = reply["review_id"] == review.review_id.as_str()
        && reply["review_digest"] == review.review_digest.as_str()
        && serde_json::from_value::<Selections>(reply["selections"].clone())
            .is_ok_and(|asked| asked == *selections);
    if !same {
        return None;
    }
    let mut permissions = Vec::new();
    let mut served = grants.iter();
    for pick in review.picks.iter().flat_map(|picks| &picks.sections) {
        let Some(offer) = offer(pick) else { continue };
        let ticked = selections.get(&pick.key).map_or(&[][..], Vec::as_slice);
        for record in offer.ok()?.records(ticked).ok()? {
            let grant = served.next()?;
            let bytes = |member: &str| decode_bounded(grant[member].as_str(), MOST_BYTES);
            if grant["section"] != pick.key.as_str()
                || grant["grant_id"] != record.grant_id.as_str()
                || bytes("record_b64url")? != record.record
                || bytes("payload_b64url")? != record.payload
            {
                return None;
            }
            let mut permission = Permission::decode(grant)?;
            permission.section = Some(pick.key.clone());
            permissions.push(permission);
        }
    }
    let whole = served.next().is_none() && distinct(permissions.iter(), None);
    whole.then(|| Picked {
        permissions,
        takes_list: reply["signatureList"] == true,
    })
}

/// Everything an install that signs rests on beside its review, as the app
/// holds it at one moment.
#[derive(Clone, Copy)]
pub struct Current<'a, Z> {
    /// This desktop's key, as this computer has it registered now.
    pub key: Option<&'a Key>,
    pub known: Known<'a>,
    pub zone: &'a Z,
    pub now_ms: i64,
}

/// What Install would sign. Two are equal only while every record's bytes,
/// the words they stand in and the key are the same.
#[derive(Clone, PartialEq)]
pub struct Install {
    pub(super) signs: Signs,
    /// The list each record belongs to, in the records' order.
    pub(super) sections: Vec<String>,
}

impl Install {
    /// What a press on Install would sign now for the ticks `picked`; none
    /// when nothing ticked needs a permission.
    pub fn of(
        picked: &Picked,
        current: &Current<'_, impl TimeZone>,
    ) -> Result<Option<Self>, Refusal> {
        let count = picked.permissions.len();
        if count == 0 {
            return Ok(None);
        }
        if count > TICKED_AT_ONCE {
            return Err(Refusal::TooMany);
        }
        if count > 1 && !picked.takes_list {
            return Err(Refusal::NoList);
        }
        let key = current.key.ok_or(Refusal::NoKey)?.clone();
        let permissions = picked.permissions.iter();
        let prepared = Prepared::of_permissions(permissions, &current.known, current.zone)
            .ok_or(Refusal::Unaskable)?;
        if sent_at_most(&prepared) > MOST_BYTES {
            return Err(Refusal::TooMany);
        }
        let sections = picked.permissions.iter();
        Ok(Some(Self {
            signs: Signs::over(prepared, key, current.now_ms)?,
            sections: sections.filter_map(|one| one.section.clone()).collect(),
        }))
    }

    /// The operation a press names to the input gate: the approval `apply` of
    /// the review as it would go out, with its ticks, and beside it every
    /// record and the key.
    pub fn operation(&self, apply: Operation) -> Operation {
        let fingerprint = hex::encode(self.signs.key.approval_key().fingerprint());
        let digests = self.signs.digests().chain([fingerprint.as_str()]);
        Operation {
            kind: "lasting_review.apply",
            target: apply.target,
            choice: format!("{}{}", apply.choice, framed(&mut { digests })),
        }
    }
}

/// The most bytes that the signed records of `prepared` take in the call,
/// known before anything is signed.
fn sent_at_most(prepared: &Prepared) -> usize {
    let base64 = |bytes: usize| bytes.div_ceil(3) * 4;
    let count = prepared.records.len();
    // A digest in hex, with its quotes and comma.
    let digests = if count > 1 { count * 67 } else { 0 };
    let records = prepared.records.iter().map(|record| {
        let contents = base64(record.signed.payload().len());
        base64(record.signed.bytes().len() + contents + digests + BESIDE)
    });
    records.sum()
}

/// One signed permission, as the apply takes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedGrant {
    pub section: String,
    pub grant_id: String,
    pub container_b64url: String,
}

/// A press whose check of the person is open. Dropping it ends the check.
pub struct Attempt {
    install: Install,
    opening: Arc<()>,
}

/// Spends the press for exactly `drawn`, what stood in the review, even when
/// it comes to nothing. `now` is what the same press would sign now, and
/// `apply` the approval that goes out once it's signed.
pub fn start(
    now: Result<Install, Refusal>,
    drawn: Install,
    apply: Operation,
    gate: &mut Gate,
    at: Instant,
) -> Result<(SigningJob, Attempt), Refusal> {
    gate.consume(&drawn.operation(apply), at)
        .map_err(Refusal::Gate)?;
    if now? != drawn {
        return Err(Refusal::Changed);
    }
    let opening = Arc::new(());
    let job = SigningJob::new(drawn.signs.clone(), &opening)?;
    Ok((
        job,
        Attempt {
            install: drawn,
            opening,
        },
    ))
}

impl Attempt {
    /// The signed permissions to send with the apply, once the person
    /// confirmed: only while what they pressed for still stands, `now`, and
    /// the signature is by that very key over that very text.
    pub fn signed(
        self,
        now: Result<Install, Refusal>,
        result: SigningResult,
    ) -> Result<Vec<SignedGrant>, Refusal> {
        let SigningResult {
            review,
            unsigned,
            opening,
            signature,
            ..
        } = result;
        if !Weak::ptr_eq(&opening, &Arc::downgrade(&self.opening)) || review != self.install.signs {
            return Err(Refusal::Changed);
        }
        let signature = signature.map_err(Refusal::Unsigned)?;
        if now? != self.install {
            return Err(Refusal::Changed);
        }
        if !review.key.approval_key().verify(&unsigned.text, &signature) {
            return Err(Refusal::SignatureDoesNotVerify);
        }
        let records = review.prepared.records.iter();
        records
            .zip(self.install.sections)
            .map(|(record, section)| {
                let container = record.signed.container(&unsigned, &signature)?;
                Some(SignedGrant {
                    section,
                    grant_id: record.id.clone(),
                    container_b64url: URL_SAFE_NO_PAD.encode(container),
                })
            })
            .collect::<Option<_>>()
            .ok_or(Refusal::SignatureDoesNotVerify)
    }
}
