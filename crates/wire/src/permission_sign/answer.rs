//! The permissions that an ordinary approval card (`kind: "consent"`) carries
//! to be signed: behind an answer, such as "Always allow emails to
//! zoe@example.com", and behind the ticks of a list, such as "Which Fonsos
//! may use Gmail?".
//!
//! A card comes from another service, perhaps on another computer, so nothing
//! about it is taken on trust: each permission is read from the bytes that
//! get signed ([`Permission`]), and a card on which one of them isn't what
//! such a card may carry can only be declined.
//!
//! One press signs everything its answer gives under one check of the person,
//! and answers the card once ([`Answer`]). An answer that gives none of these
//! goes as any answer does.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Weak};
use std::time::Instant;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::TimeZone;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::permission::{Known, Permission, distinct};
use super::signing::Second as SecondSigned;
use super::{Key, Prepared, Refusal, Review, SigningJob, SigningResult, TICKED_AT_ONCE, framed};
use crate::gate::{Gate, Operation};
use crate::second_key::{Offer, Registration, StatementJob, TapKey};
use crate::signable::Unsigned;
use crate::wire::card_picks::Selections;
use crate::wire::consent::{AnswerRequest, Card, Draft, FEATURES, OPTION_CHECK_FEATURE};
use crate::wire::result_or_bare;

/// What every read of a card, and an answer that signs, declare. Without it
/// Approvals serves the card without its permissions, and the answer then
/// counts on that one computer only.
pub const FEATURE: &str = "option-grant";

/// The features the question about ticks, and an answer that signs, declare:
/// what the card may need beside [`FEATURE`].
pub(crate) const ANSWER_FEATURES: [&str; 3] = [FEATURES[0], OPTION_CHECK_FEATURE, FEATURE];

/// The most answers of one card that may carry a permission.
const MOST_ANSWERS: usize = 3;
/// The most rows of a permission behind an answer.
const MOST_ROWS: usize = 16;
/// The service whose cards can carry another service's permissions in a list.
const AGENTS_AND_PROJECTS: &str = "entorhinal";

/// A card's permissions can't be read, or aren't what such a card may carry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unreadable;

/// One list whose ticks sign.
#[derive(Clone, Debug, PartialEq)]
struct List {
    key: String,
    /// The service whose permissions its ticks give, when the card is filed
    /// by another.
    provider: Option<String>,
}

/// What a card carries to be signed.
#[derive(Clone, Debug, PartialEq)]
pub struct OnCard {
    card: String,
    /// The module that filed the card.
    filer: String,
    expires_at_ms: i64,
    /// By the id of the answer that gives it.
    answers: BTreeMap<String, Permission>,
    /// In the card's order.
    lists: Vec<List>,
    /// Every service these permissions pass through takes one signature over
    /// several records.
    takes_list: bool,
    /// The answers that ask for the check themselves, whatever a permission
    /// they give would need.
    asks_check: BTreeSet<String>,
}

/// The permissions of the served card `value`. None for a card without any.
pub(crate) fn read(value: &Value) -> Option<Result<Arc<OnCard>, Unreadable>> {
    let options = value["options"].as_array().map_or(&[][..], Vec::as_slice);
    let sections = value["cardPicks"]["sections"].as_array();
    let signs: Vec<&Value> = sections
        .into_iter()
        .flatten()
        .filter(|section| {
            section
                .get("signsGrants")
                .is_some_and(|signs| *signs != Value::Bool(false))
        })
        .collect();
    if signs.is_empty() && !options.iter().any(|option| option.get("grant").is_some()) {
        return None;
    }
    let read = checked(value, options, &signs).map(Arc::new);
    if read.is_none() {
        log_line!(
            "approval card {}: its permissions aren't ones it may carry",
            value["elicitationId"]
        );
    }
    Some(read.ok_or(Unreadable))
}

fn checked(value: &Value, options: &[Value], signs: &[&Value]) -> Option<OnCard> {
    let card = value["elicitationId"].as_str()?;
    let filer = value["requesterLabel"]
        .as_str()?
        .strip_prefix("reserved:")?;
    let expires_at_ms = value["expiresAtMs"].as_i64()?;
    // Such a card asks for nothing but its answers and ticks.
    if value["kind"] != "consent" || value.get("signIn").is_some() {
        return None;
    }
    // Anything but a plain no asks for it.
    let asks = |member: Option<&Value>| member.is_some_and(|asks| *asks != Value::Bool(false));
    let card_asks = asks(value.get("requirePresence"));
    let mut asks_check = BTreeSet::new();
    let mut ids: Vec<&str> = Vec::new();
    let mut answers = BTreeMap::new();
    for option in options {
        // An answer names its option by the id alone.
        let id = option["id"].as_str().filter(|id| !id.is_empty())?;
        if ids.contains(&id) {
            return None;
        }
        ids.push(id);
        if card_asks || asks(option.get("require_presence")) {
            asks_check.insert(id.to_owned());
        }
        let Some(entry) = option.get("grant") else {
            continue;
        };
        let permission = Permission::decode(entry)?;
        let payload = permission.payload();
        if option["effect"] != "grant"
            || option["label"].as_str().is_none_or(str::is_empty)
            || payload.issuer() != filer
            || payload.rows().len() > MOST_ROWS
            || permission.holders().len() != 1
            || expires_at_ms > permission.deliver_until_ms()
        {
            return None;
        }
        answers.insert(id.to_owned(), permission);
    }
    let lists: Vec<List> = signs
        .iter()
        .map(|section| {
            let key = section["key"].as_str().filter(|key| !key.is_empty())?;
            Some(List {
                key: key.to_owned(),
                provider: section["providerModule"].as_str().map(str::to_owned),
            })
        })
        .collect::<Option<_>>()?;
    let every = signs.iter().all(|section| section["signsGrants"] == true);
    let fits = answers.len() <= MOST_ANSWERS && distinct(answers.values(), Some(card));
    (every && fits).then(|| OnCard {
        card: card.to_owned(),
        filer: filer.to_owned(),
        expires_at_ms,
        answers,
        lists,
        takes_list: crate::signable::takes_list(value),
        asks_check,
    })
}

/// What is asked about a card's ticks: the lists' digest and what is ticked
/// on each list, as an answer would send them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ticks {
    pub digest: String,
    pub selections: Selections,
}

impl Ticks {
    /// The ticks `picked` on the lists of `card`.
    pub fn of(card: &Card, picked: &Selections) -> Option<Self> {
        let picks = card.picks.as_ref()?.as_ref().ok()?;
        Some(Self {
            digest: picks.digest.clone(),
            selections: crate::wire::card_picks::selections(&picks.sections, picked),
        })
    }
}

/// Why the permissions behind some ticks aren't there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotPicked {
    /// More than one signature covers.
    TooMany,
    /// No answer, a refusal, or permissions that aren't those of the ticks.
    Failed,
}

/// Asks Approvals which permissions an answer to card `id` with `ticks` would
/// have signed. It keeps nothing of the question.
pub fn picked_params(id: &str, ticks: &Ticks) -> Value {
    json!({
        "elicitationId": id,
        "picksDigest": ticks.digest,
        "selections": ticks.selections,
        "clientFeatures": ANSWER_FEATURES,
    })
}

impl OnCard {
    /// The permission behind the answer `id`.
    pub fn answer(&self, id: &str) -> Option<&Permission> {
        self.answers.get(id)
    }

    /// The keys of the lists whose ticks sign.
    pub fn lists(&self) -> impl Iterator<Item = &str> {
        self.lists.iter().map(|list| list.key.as_str())
    }

    /// Whether an answer `id` that allows, with `picked` ticked, may have a
    /// permission to sign.
    pub fn signs(&self, id: &str, picked: &Selections) -> bool {
        self.answers.contains_key(id) || self.ticked(picked)
    }

    fn ticked(&self, picked: &Selections) -> bool {
        self.lists()
            .any(|key| picked.get(key).is_some_and(|ids| !ids.is_empty()))
    }

    /// The answer to [`picked_params`] with `ticks`.
    pub fn picked(
        &self,
        ticks: &Ticks,
        reply: Result<&[u8], &CallError>,
    ) -> Result<Vec<Permission>, NotPicked> {
        let body = reply.map_err(|error| {
            log_line!("permissions: preparing a card's ticks failed: {error}");
            NotPicked::Failed
        })?;
        let reply = result_or_bare(body).map_err(|_| NotPicked::Failed)?;
        let grants = reply["grants"].as_array().ok_or(NotPicked::Failed)?;
        if grants.len() > TICKED_AT_ONCE {
            return Err(NotPicked::TooMany);
        }
        self.picked_grants(ticks, &reply, grants).ok_or_else(|| {
            log_line!("permissions: what was prepared for a card isn't what is ticked on it");
            NotPicked::Failed
        })
    }

    fn picked_grants(
        &self,
        ticks: &Ticks,
        reply: &Value,
        grants: &[Value],
    ) -> Option<Vec<Permission>> {
        if reply["picksDigest"] != ticks.digest {
            return None;
        }
        let mut permissions = Vec::new();
        let mut last = 0;
        let mut holders: BTreeMap<&str, usize> = BTreeMap::new();
        for grant in grants {
            let key = grant["section"].as_str()?;
            let at = self.lists.iter().position(|list| list.key == key)?;
            let mut permission = Permission::decode(grant)?;
            let payload = permission.payload();
            let issuer = match (&self.lists[at].provider, self.filer.as_str()) {
                (Some(provider), AGENTS_AND_PROJECTS) => provider,
                _ => &self.filer,
            };
            let own = grant["grant_id"] == payload.grant_id()
                && payload.issuer() == issuer
                && self.expires_at_ms <= permission.deliver_until_ms();
            // They come in the order of the lists.
            if !own || at < last {
                return None;
            }
            last = at;
            // Each ticked option stands for one holder at most, and which one
            // it is the person reads.
            let held = holders.entry(&self.lists[at].key).or_default();
            *held += permission.holders().len();
            let ticked = ticks.selections.get(key).map_or(0, Vec::len);
            if *held > ticked {
                return None;
            }
            permission.section = Some(key.to_owned());
            permissions.push(permission);
        }
        let all = self.answers.values().chain(&permissions);
        distinct(all, Some(&self.card)).then_some(permissions)
    }
}

/// Everything an answer that signs rests on, as the app holds it at one
/// moment.
#[derive(Clone, Copy)]
pub struct Current<'a, Z> {
    /// The card, while a list still holds it.
    pub card: Option<&'a Card>,
    /// The paired computer whose list holds it; none for this computer's own.
    pub computer: Option<&'a str>,
    /// This desktop's key, as the card's computer has it registered now.
    pub key: Option<&'a Key>,
    pub second: Second<'a>,
    pub local_check: LocalCheck<'a>,
    pub known: Known<'a>,
    pub zone: &'a Z,
    /// The time on the card's computer.
    pub now_ms: i64,
}

/// The effective approval setting on this desktop, not the card's computer.
#[derive(Clone, Copy, Default)]
pub struct LocalCheck<'a> {
    pub machine: Option<&'a str>,
    /// False also covers a setting that has not been read or understood.
    pub permits_tap: bool,
}

impl LocalCheck<'_> {
    fn requires_check(self, permission: &Permission) -> bool {
        let computers = permission.payload().computers();
        !self.permits_tap
            && (computers.is_empty()
                || self
                    .machine
                    .is_none_or(|here| computers.iter().any(|id| id == here)))
    }
}

/// Where this desktop's second key stands for the card's computer.
#[derive(Clone, Copy, Default)]
pub struct Second<'a> {
    /// It counts there, so it may sign one everyday permission by the press
    /// alone.
    pub ready: Option<&'a TapKey>,
    /// It isn't set up yet, and the check of such a permission may do that.
    pub offer: Option<&'a Offer>,
}

/// What an answer would sign, as it stands on the card. Two are equal only
/// while the card, the ticks, every record's bytes with the words they stand
/// in, the key, and whether its check sets up the second one are the same.
#[derive(Clone, PartialEq)]
pub struct Answer {
    card: Box<Card>,
    computer: Option<String>,
    choice: String,
    ticks: Option<Ticks>,
    /// None when nothing ticked needs a permission.
    pub(super) review: Option<Review>,
    offer: Option<Offer>,
}

impl Answer {
    /// What a press on the answer `choice` would sign now, with `picked`
    /// ticked and `permissions` prepared for exactly those ticks.
    pub fn of(
        current: &Current<'_, impl TimeZone>,
        choice: &str,
        picked: &Selections,
        permissions: Option<&[Permission]>,
    ) -> Result<Self, Refusal> {
        let card = current.card.filter(|card| card.state == "pending");
        let card = card.ok_or(Refusal::Changed)?;
        let Some(Ok(lasting)) = &card.lasting else {
            return Err(Refusal::Changed);
        };
        let picked_ones = match (lasting.ticked(picked), permissions) {
            (true, None) => return Err(Refusal::Changed),
            (true, Some(permissions)) => permissions,
            (false, _) => &[],
        };
        let all = || lasting.answer(choice).into_iter().chain(picked_ones);
        let count = all().count();
        if count > TICKED_AT_ONCE {
            return Err(Refusal::TooMany);
        }
        if count > 1 && !lasting.takes_list {
            return Err(Refusal::NoList);
        }
        let mut offer = None;
        let review = if count == 0 {
            None
        } else {
            let first = current.key.ok_or(Refusal::NoKey)?;
            let prepared = Prepared::of_permissions(all(), &current.known, current.zone)
                .ok_or(Refusal::Unaskable)?;
            // A permission for this computer must also honor its own setting,
            // even if the answering service would accept the second key.
            let press = prepared.press_is_enough()
                && !lasting.asks_check.contains(choice)
                && !all().any(|permission| current.local_check.requires_check(permission));
            let key = match (current.second.ready, current.second.offer) {
                (Some(second), _) if press => Key::Second(second.clone()),
                (None, Some(may)) if press && may.is_for(first.approval_key()) => {
                    offer = Some(may.clone());
                    first.clone()
                }
                _ => first.clone(),
            };
            Some(Review::over(prepared, key, current.now_ms)?)
        };
        Ok(Self {
            card: Box::new(card.clone()),
            computer: current.computer.map(str::to_owned),
            choice: choice.to_owned(),
            ticks: Ticks::of(card, picked),
            review,
            offer,
        })
    }

    pub fn card(&self) -> &Card {
        &self.card
    }

    /// The id of the answer it gives.
    pub fn choice(&self) -> &str {
        &self.choice
    }

    /// Whether a press signs something, which asks the person first.
    pub fn signs(&self) -> bool {
        self.review.is_some()
    }

    /// Whether the press alone is enough for what it signs.
    pub fn by_press(&self) -> bool {
        self.review.as_ref().is_some_and(Review::by_press)
    }

    /// Whether the check of this press also sets up the second key.
    pub fn sets_up(&self) -> bool {
        self.offer.is_some()
    }

    /// Whether `now` still gives and signs the same. Whether the second key
    /// can still be set up beside it is no part of that: it never costs the
    /// permission.
    fn stands(&self, now: Self) -> bool {
        let offer = self.offer.clone();
        Self { offer, ..now } == *self
    }

    /// The operation a press names to the input gate: the card and the
    /// computer it is on, the answer, the ticks, every record, the key, and
    /// that its check sets up the second one.
    pub fn operation(&self) -> Operation {
        let round = self.card.round.to_string();
        let target = [
            self.computer.as_deref().unwrap_or_default(),
            &self.card.id,
            &round,
        ];
        let mut choice = vec![self.choice.as_str()];
        if let Some(ticks) = &self.ticks {
            choice.push(&ticks.digest);
            for (list, ids) in &ticks.selections {
                choice.push(list);
                choice.extend(ids.iter().map(String::as_str));
            }
        }
        let key = self.review.as_ref().map(|review| &review.key);
        let fingerprint = key.map(|key| hex::encode(key.approval_key().fingerprint()));
        if let Some(review) = &self.review {
            choice.extend(review.digests());
        }
        choice.extend(fingerprint.as_deref());
        if self.sets_up() {
            choice.push("and the second key");
        }
        Operation {
            // The gate lets a press that isn't the person's own through for
            // the first kind alone, whose signer asks them itself. With the
            // second key, or without a signature, nothing asks them again.
            kind: match (self.signs(), self.by_press()) {
                (true, false) => "lasting_card.allow",
                (true, true) => "lasting_card.press",
                (false, _) => "ask.answer",
            },
            target: framed(&mut target.into_iter()),
            choice: framed(&mut choice.into_iter()),
        }
    }
}

/// What a press came to.
pub enum Started {
    /// The key signs once, after one check of the person unless the press
    /// alone is enough ([`Answer::by_press`]).
    Sign(Box<SigningJob>),
    /// Nothing ticked needs a permission, so the answer can go at once.
    Send(Box<AnswerRequest>),
}

/// The one answer of a press, sealed with what the person typed when they
/// pressed, until its signature is there.
pub struct Attempt {
    answer: Answer,
    draft: Draft,
    opening: Arc<()>,
}

/// Spends the press for exactly `drawn`, what stood on the card, even when it
/// comes to nothing. `now` is what the same press would sign now, and `draft`
/// the answer made at this press. The job stops once the attempt is dropped.
pub fn start(
    now: Result<Answer, Refusal>,
    drawn: Answer,
    draft: Result<Draft, String>,
    gate: &mut Gate,
    at: Instant,
) -> Result<(Started, Option<Attempt>), Refusal> {
    gate.consume(&drawn.operation(), at)
        .map_err(Refusal::Gate)?;
    if now? != drawn {
        return Err(Refusal::Changed);
    }
    let draft = draft.map_err(|why| {
        log_line!("approval card {}: no answer to sign: {why}", drawn.card.id);
        Refusal::Unaskable
    })?;
    let picks = drawn.ticks.as_ref();
    let picks = picks.map(|ticks| (&ticks.digest, &ticks.selections));
    if !draft.answers(&drawn.card, &drawn.choice, picks) {
        return Err(Refusal::Changed);
    }
    let Some(review) = drawn.review.clone() else {
        return Ok((Started::Send(Box::new(draft.sent(None))), None));
    };
    let opening = Arc::new(());
    let job = SigningJob::new(review, &opening)?.with_second(drawn.offer.clone());
    let attempt = Attempt {
        answer: drawn,
        draft,
        opening,
    };
    Ok((Started::Sign(Box::new(job)), Some(attempt)))
}

impl Attempt {
    pub fn answer(&self) -> &Answer {
        &self.answer
    }

    /// The one answer to send, once it is signed: only while what the person
    /// pressed for still stands, `now`, and the signature is by that very key
    /// over that very text. For a press that asked for the check, `now` is
    /// what its check would sign, also where the second key became ready
    /// meanwhile: the check is always enough.
    ///
    /// With it comes what is left to do for the second key, where the press
    /// offered that and the person said yes.
    pub fn signed(
        self,
        now: Result<Answer, Refusal>,
        result: SigningResult,
    ) -> Result<(AnswerRequest, Option<After>), Refusal> {
        let SigningResult {
            review,
            unsigned,
            opening,
            signature,
            second,
        } = result;
        if !Weak::ptr_eq(&opening, &Arc::downgrade(&self.opening))
            || self.answer.review.as_ref() != Some(&review)
        {
            return Err(Refusal::Changed);
        }
        let signature = signature.map_err(Refusal::Unsigned)?;
        if !self.answer.stands(now?) {
            return Err(Refusal::Changed);
        }
        if !review.key.approval_key().verify(&unsigned.text, &signature) {
            return Err(Refusal::SignatureDoesNotVerify);
        }
        let member = signature_member(&review, &unsigned, &signature);
        let after = second.and_then(|(offer, second)| match second {
            SecondSigned::Signed(statement, signature) => offer
                .registration(statement, signature)
                .map(|registration| After::Register(Box::new(registration))),
            SecondSigned::Ask(statement) => {
                Some(After::Ask(Box::new(StatementJob::new(offer, statement))))
            }
        });
        Ok((self.draft.sent(Some(member)), after))
    }
}

/// What a press that offered the second key leaves to do once its permission
/// was handed over.
pub enum After {
    /// Registering it: the same check signed its statement.
    Register(Box<Registration>),
    /// Asking the person about it, on a system that asks at every signature.
    Ask(Box<StatementJob>),
}

/// The member of the answer that carries the signature: one record's own, or
/// the one over the list of them.
fn signature_member(
    review: &Review,
    unsigned: &Unsigned,
    signature: &[u8],
) -> (&'static str, Value) {
    let mut signed = json!({
        "signer": unsigned.fingerprint,
        "signature_b64url": URL_SAFE_NO_PAD.encode(signature),
    });
    match &unsigned.digests {
        Some(digests) => {
            signed["digests"] = json!(digests);
            ("grantListSignature", signed)
        }
        None => {
            signed["grant_id"] = review.prepared.records[0].id.clone().into();
            ("grantSignatures", json!([signed]))
        }
    }
}
