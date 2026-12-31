//! Temporary previews: a text a consent card carries only in Approvals'
//! memory, such as the whole Mail draft an agent asks to create. Lists, reads
//! and watch items carry only a marker (`transientPreview: {label, bytes}`)
//! while the card is pending; a device reads the text itself with
//! `consent.preview_open`, whose reply also holds a challenge. An Allow of
//! the card must carry that challenge as `previewChallenge`, which proves
//! this device opened the card's current text; a decline carries none.
//! Approvals drops the text when the card settles, and withdraws the card if
//! it restarts while the card waits.
//!
//! The text and the challenge stay in this app's memory: nothing here can be
//! serialized, the Debug of what holds them prints only the label and the
//! size, and no log line names them. They must never reach a file, a draft,
//! a cache or the clipboard either. The contract is the "Temporary previews"
//! section of Approvals' [consent-phone-v2.md](https://github.com/cortexkit/cingulate),
//! pinned by its
//! `transient-preview-v1` samples.

use std::{collections::BTreeSet, fmt, sync::Arc};

use serde_json::Value;
use subc_client_rs::CallError;

use super::{Card, Choice, Conn, FEATURES, OPTION_CHECK_FEATURE, Op, call_options, text};

/// The feature a reader declares to see cards with a temporary preview.
/// Without it Approvals leaves such cards out of lists and watches, and
/// refuses to read, open or answer them.
pub const FEATURE: &str = "transient-preview";

/// A reader that also understands a complete preview and its one-time choice.
pub(super) const ONCE_FEATURE: &str = "transient-preview-once";

/// What a pending card says about its temporary preview: the label, the size
/// in bytes of UTF-8, and whether it is complete and has a one-time grant.
/// Never the text. Changing the marker, including its one-time choice, makes
/// an older open stale.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Marker {
    pub label: String,
    pub bytes: u64,
    complete: bool,
    once: Option<String>,
}

/// The longest text Approvals takes for a temporary preview, in bytes of
/// UTF-8: it refuses to file a longer one.
pub const MAX_BYTES: u64 = 81_920;
/// The longest label Approvals takes, in characters.
pub const MAX_LABEL_CHARS: usize = 120;

/// Whether a label and a text size are within the bounds Approvals files:
/// a label of 1 to 120 characters and a text of 1 to 81,920 bytes. A marker
/// or an open outside them isn't one Approvals served.
fn within_bounds(label: &str, bytes: u64) -> bool {
    (1..=MAX_LABEL_CHARS).contains(&label.chars().count()) && (1..=MAX_BYTES).contains(&bytes)
}

/// `None` when the card has neither a marker nor a one-time choice, as on
/// every settled card. Invalid declarations leave the card visible so it
/// can still be declined, but never approved.
pub(super) fn marker(value: &Value, options: &[Value]) -> Option<Result<Marker, String>> {
    let marker = value.get("transientPreview");
    let mut marked = options.iter().filter(|option| option.get("once").is_some());
    let once = marked.next();
    if marker.is_none() && once.is_none() {
        return None;
    }
    let mut read = || {
        let marker = marker?;
        let label = text(marker, "label")?;
        let bytes = marker.get("bytes")?.as_u64()?;
        if !within_bounds(&label, bytes) || value["state"] != "pending" {
            return None;
        }
        let complete = match marker.get("complete") {
            None => false,
            Some(Value::Bool(true)) => true,
            _ => return None,
        };
        let once = if let Some(option) = once {
            if !complete
                || value["kind"] != "consent"
                || option["once"] != true
                || option["effect"] != "grant"
                || marked.next().is_some()
            {
                return None;
            }
            // Check the raw identities: a duplicate without a label would
            // disappear from the decoded choices but still make the grant ambiguous.
            let mut ids = BTreeSet::new();
            for option in options {
                let id = option.get("id")?.as_str().filter(|id| !id.is_empty())?;
                if !ids.insert(id) {
                    return None;
                }
            }
            text(option, "label")?;
            Some(text(option, "id")?)
        } else {
            None
        };
        Some(Marker {
            label,
            bytes,
            complete,
            once,
        })
    };
    Some(read().ok_or_else(|| "a temporary preview this app can’t read".into()))
}

/// The features an answer to a card with a temporary preview declares: the
/// one Approvals requires, plus the complete-preview feature when applicable
/// as in the recorded answers. Danger choices and choices with a check of
/// their own still require their own feature.
pub(super) fn answer_features(card: &Card, option: &Choice) -> Vec<&'static str> {
    let mut features = Vec::new();
    if option.danger {
        features.push(FEATURES[0]);
    }
    features.push(FEATURE);
    if matches!(&card.transient_preview, Some(Ok(marker)) if marker.complete) {
        features.push(ONCE_FEATURE);
    }
    if option.check {
        features.push(OPTION_CHECK_FEATURE);
    }
    features
}

/// The params of `consent.preview_open` for the card `id`, which are closed:
/// Approvals refuses any other member.
pub fn open_params(id: &str) -> Value {
    serde_json::json!({ "clientFeatures": [FEATURE], "elicitationId": id })
}

/// A card's temporary preview as `consent.preview_open` returned it: its
/// label, the whole text, and the challenge an Allow of the card carries.
/// Nothing outside this module can read the text or the challenge from it:
/// it goes to [`Hold::receive`], which checks it against the open asked for
/// and the card as it is now, and only then shows it, as an [`Opened`]. It
/// can't be cloned or serialized, and its Debug shows only the label and
/// the size.
pub struct Reply {
    card: String,
    label: String,
    text: String,
    challenge: String,
}

impl fmt::Debug for Reply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Reply")
            .field("label", &self.label)
            .field("bytes", &self.text.len())
            .finish()
    }
}

impl Reply {
    /// The card whose text this is.
    pub fn card(&self) -> &str {
        &self.card
    }

    /// The text's size in bytes of UTF-8, as a card's marker counts it.
    pub fn bytes(&self) -> u64 {
        self.text.len() as u64
    }

    /// Whether this is `card`'s text by its id and its marker's label and
    /// size. The card's version is the [`Hold`]'s to check.
    fn matches(&self, card: &Card) -> bool {
        card.id == self.card
            && matches!(
                &card.transient_preview,
                Some(Ok(marker)) if marker.label == self.label && marker.bytes == self.bytes()
            )
    }
}

/// A card's temporary preview as a [`Hold`] keeps it: the reply to the open
/// the hold asked for, bound to the version of the card it was asked for.
/// Only [`Hold::get`] gives one out, by reference, and only while the card
/// is still that version, so an Allow can't be built on a reply that skipped
/// those checks. Its Debug shows only the label and the size.
pub struct Opened {
    reply: Reply,
    version: Version,
}

impl fmt::Debug for Opened {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Opened")
            .field("label", &self.reply.label)
            .field("bytes", &self.reply.text.len())
            .finish()
    }
}

impl Opened {
    /// The card whose text this is.
    pub fn card(&self) -> &str {
        &self.reply.card
    }

    pub fn label(&self) -> &str {
        &self.reply.label
    }

    /// The text, to be drawn as literal text, line breaks and tabs kept.
    pub fn text(&self) -> &str {
        &self.reply.text
    }

    /// The text's size in bytes of UTF-8, as a card's marker counts it.
    pub fn bytes(&self) -> u64 {
        self.reply.bytes()
    }

    pub(super) fn challenge(&self) -> &str {
        &self.reply.challenge
    }

    /// Whether this is the text `card` waits on now: the same card, still
    /// pending, with the marker, round and filing time it was opened at.
    /// Anything else is another card's text or an older one, whose
    /// challenge Approvals refuses.
    pub fn fits(&self, card: &Card) -> bool {
        self.reply.matches(card) && self.version.is(card)
    }

    /// Whether this open permits skipping the ordinary confirmation for this
    /// grant alone. The grant still needs the normal answer and device checks.
    pub fn one_activation(&self, card: &Card, choice: &str) -> bool {
        if !self.fits(card)
            || card.kind != "consent"
            || !card.can_grant()
            || !self.version.marker.complete
            || self.version.marker.once.as_deref() != Some(choice)
        {
            return false;
        }
        let mut choices = card.options.iter().filter(|option| option.id == choice);
        choices
            .next()
            .is_some_and(|option| option.effect == "grant")
            && choices.next().is_none()
    }
}

/// Why `consent.preview_open` or an answer to a card with a temporary
/// preview was refused, for every code Approvals' samples record and the
/// others its contract names. Only `Conflict` means the card had settled
/// before the answer; after the others the card stays as it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// An Allow without `previewChallenge`. The card stays pending.
    PreviewRequired,
    /// The challenge isn't a live one issued to this device for this card
    /// and its current text: another card's, another device's, one a newer
    /// open replaced, or one from before Approvals restarted or the card was
    /// filed again with another text. The card stays pending; opening it
    /// again gives a new challenge.
    CardChanged,
    /// `previewChallenge` on a decline, on a card without a temporary
    /// preview, or not as a string.
    InvalidAnswer,
    /// The card was answered, declined, expired or withdrawn, so its text is
    /// gone.
    NotPending,
    /// The card had been answered with another choice, had expired or was
    /// withdrawn before the answer.
    Conflict,
    /// The call didn't declare [`FEATURE`].
    FeatureRequired,
    /// No such card, or not one this reader may see.
    NotFound,
    /// An open with params other than the card and the feature, or of a card
    /// without a temporary preview.
    InvalidRequest,
    /// The call didn't come from a device Approvals answers.
    OperatorRequired,
}

impl Refusal {
    pub fn of_code(code: &str) -> Option<Self> {
        Some(match code {
            "elicitation_preview_required" => Self::PreviewRequired,
            "elicitation_card_changed" => Self::CardChanged,
            "elicitation_invalid_answer" => Self::InvalidAnswer,
            "elicitation_not_pending" => Self::NotPending,
            "conflict" => Self::Conflict,
            "elicitation_transient_preview_required" => Self::FeatureRequired,
            "elicitation_not_found" => Self::NotFound,
            "elicitation_invalid_request" => Self::InvalidRequest,
            "elicitation_operator_required" => Self::OperatorRequired,
            _ => return None,
        })
    }

    /// The refusal in a call's error, when it is one of these.
    pub fn of_error(error: &CallError) -> Option<Self> {
        match error {
            CallError::Module(refusal) => Self::of_code(&refusal.code),
            _ => None,
        }
    }

    /// The refusal in a `consent.answer` reply that settled nothing
    /// (`{"ok": false, "code", "elicitation"}`, bare or wrapped in
    /// `{"result": …}`), with the card as it is now when the reply carries
    /// it.
    pub fn of_answer(body: &[u8]) -> Option<(Self, Option<Card>)> {
        let value: Value = serde_json::from_slice(body).ok()?;
        let value = value.get("result").unwrap_or(&value);
        if value.get("ok").and_then(Value::as_bool) != Some(false) {
            return None;
        }
        let refusal = Self::of_code(value.get("code")?.as_str()?)?;
        let card = value
            .get("elicitation")
            .and_then(|card| super::card(card).ok());
        Some((refusal, card))
    }
}

/// Why a card's text couldn't be opened.
#[derive(Debug)]
pub enum OpenFailed {
    Refused(Refusal),
    /// A reply that isn't a label, a text and a challenge.
    Unreadable,
    /// Any other failure, in the words the app gives a failed read of the
    /// approval cards.
    Other(String),
}

/// Reads `consent.preview_open`'s reply for the card `id`, bare or wrapped
/// in `{"result": …}`. A reply missing any part, with a label or a text
/// outside the bounds Approvals files, or with a challenge that isn't 64
/// lowercase hex digits, is unreadable. The reason never quotes the
/// reply, which holds the text.
pub fn opened(id: &str, body: &[u8]) -> Result<Reply, OpenFailed> {
    let mut value: Value = serde_json::from_slice(body).map_err(|_| OpenFailed::Unreadable)?;
    if let Some(result) = value.get_mut("result") {
        value = result.take();
    }
    let field = |key| value.get(key).and_then(Value::as_str);
    let (Some(label), Some(text), Some(challenge)) =
        (field("label"), field("text"), field("challenge"))
    else {
        return Err(OpenFailed::Unreadable);
    };
    let hex = challenge.len() == 64
        && challenge
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
    if !within_bounds(label, text.len() as u64) || !hex {
        return Err(OpenFailed::Unreadable);
    }
    Ok(Reply {
        card: id.to_owned(),
        label: label.to_owned(),
        text: text.to_owned(),
        challenge: challenge.to_owned(),
    })
}

/// Opens the text of the card `id` on the computer `conn` reaches, this one
/// or a paired one, which holds the card. The reply goes to the
/// [`Hold::receive`] of the ticket the open was asked with.
pub async fn open(conn: &Conn, id: &str) -> Result<Reply, OpenFailed> {
    match conn
        .call(Op::ConsentPreviewOpen, &open_params(id), call_options())
        .await
    {
        Ok(body) => opened(id, &body),
        Err(error) => Err(match Refusal::of_error(&error) {
            Some(refusal) => OpenFailed::Refused(refusal),
            None => OpenFailed::Other(super::describe(&error, false)),
        }),
    }
}

/// A card as an open was asked for it: its marker, round and filing time,
/// which Approvals' challenge is bound to. A card still pending with all
/// three unchanged waits on the same text; any change means the text, or
/// the card, may be another, so what was opened for it is dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Version {
    marker: Marker,
    round: u64,
    created_at: i64,
}

impl Version {
    /// The version of a pending card with a readable marker; `None` for any
    /// other card, which has no text to open.
    fn of(card: &Card) -> Option<Self> {
        let Some(Ok(marker)) = &card.transient_preview else {
            return None;
        };
        (card.state == "pending").then(|| Self {
            marker: marker.clone(),
            round: card.round,
            created_at: card.created_at,
        })
    }

    fn is(&self, card: &Card) -> bool {
        matches!(&card.transient_preview, Some(Ok(marker)) if *marker == self.marker)
            && card.state == "pending"
            && (card.round, card.created_at) == (self.round, self.created_at)
    }
}

/// One open in flight: the card it reads, as that card was when it was
/// asked. Each ticket is its own open, never equal to another's, even
/// another hold's for the same card, so a reply that comes back after the
/// card was closed, changed or opened again is dropped.
#[derive(Clone, Debug)]
pub struct Ticket {
    card: String,
    version: Version,
    open: Arc<()>,
}

impl PartialEq for Ticket {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.open, &other.open)
    }
}

impl Eq for Ticket {}

impl Ticket {
    pub fn card(&self) -> &str {
        &self.card
    }
}

/// The temporary preview this app holds open: one card's text and
/// challenge, at most, held from the reply until the card is closed, the
/// card changes or settles, or the window stops being active, whichever
/// comes first. Then it is dropped, and the card is opened again when the
/// person comes back to it. Its Debug, like [`Opened`]'s, shows only the
/// label and the size.
#[derive(Debug, Default)]
pub struct Hold {
    held: Option<Opened>,
    asked: Option<Ticket>,
}

impl Hold {
    /// Starts opening `card`'s text. Whatever was held is dropped, another
    /// card's text or this card's earlier one, whose challenge the new open
    /// replaces. `None`, holding nothing, for a card that isn't pending or
    /// has no marker this app can read.
    pub fn ask(&mut self, card: &Card) -> Option<Ticket> {
        self.drop_held();
        let ticket = Ticket {
            card: card.id.clone(),
            version: Version::of(card)?,
            open: Arc::new(()),
        };
        self.asked = Some(ticket.clone());
        Some(ticket)
    }

    /// Keeps the reply to `ticket`'s open if it is the open this hold asked
    /// for last, and `card` (the card as now listed) is the card asked
    /// about, unchanged since, whose marker the text matches. Returns
    /// whether it was kept. The ticket is used up either way: a reply that
    /// isn't kept is dropped, and the card is opened again for another.
    pub fn receive(&mut self, ticket: &Ticket, card: Option<&Card>, reply: Reply) -> bool {
        let Some(asked) = self.asked.take_if(|asked| asked == ticket) else {
            return false;
        };
        let fits = card.is_some_and(|card| {
            card.id == asked.card && asked.version.is(card) && reply.matches(card)
        });
        if !fits {
            log_line!(
                "approval card {}: its preview didn't match the card ({} bytes)",
                asked.card,
                reply.bytes()
            );
            return false;
        }
        self.held = Some(Opened {
            reply,
            version: asked.version,
        });
        true
    }

    /// The held text of `card`, while it is the text the card waits on.
    pub fn get(&self, card: &Card) -> Option<&Opened> {
        self.held.as_ref().filter(|opened| opened.fits(card))
    }

    /// The card is closed: its text is dropped, and an open still on its
    /// way is ignored when it comes back.
    pub fn close(&mut self) {
        self.drop_held();
    }

    /// The window stopped being active, or the connection to the computer
    /// holding the card was lost: as for [`Hold::close`].
    pub fn inactive(&mut self) {
        self.drop_held();
    }

    /// Follows the cards as listed now: the held or asked card's text is
    /// dropped once the card is gone, has settled, or carries another
    /// marker, round or filing time. `card` looks a card up by its id.
    pub fn follow<'a>(&mut self, card: impl Fn(&str) -> Option<&'a Card>) {
        let held = self
            .held
            .as_ref()
            .is_some_and(|opened| !card(opened.card()).is_some_and(|now| opened.fits(now)));
        let asked = self
            .asked
            .as_ref()
            .is_some_and(|ticket| !card(&ticket.card).is_some_and(|now| ticket.version.is(now)));
        if held || asked {
            self.drop_held();
        }
    }

    fn drop_held(&mut self) {
        self.held = None;
        self.asked = None;
    }
}

#[cfg(test)]
mod tests;
