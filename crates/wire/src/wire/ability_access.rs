//! Browser and Computer Use's switch of which abilities installed on this
//! computer an Alfonso may use (`ability_access.*`, served by Cerebellum on
//! its management surface). An ability lets an Alfonso reach something on
//! this computer, such as its calendars. The list names every installed
//! ability with its version and the Alfonso's access to each, read from the
//! packages alone, so listing asks the person nothing; `choices` says what
//! one may reach, as lists to pick from, with a digest of what it read, and
//! may ask this computer's person to let the ability in; turning one on
//! (`grant`) sends the picks and that digest back unchanged, and Browser and
//! Computer Use lets it through only after this computer's own check, which
//! it asks for itself; turning one off (`revoke`) needs no check. Neither
//! switch takes a request key. Pinned by `fixtures/ability-access-v8`.
//!
//! Turning one off holds at once, but an email or draft already handed to
//! another app may still finish. Then the revoke answers `save_unconfirmed`
//! instead ([`Switched::Unconfirmed`]), and the list's row says
//! `withdrawal` until that is over ([`Ability::withdrawing`]), with a
//! `message` for the person as the answer has. Pinned by
//! `fixtures/apple-mail-withdrawals-1222b-pretag`.
//!
//! A Browser and Computer Use whose list gives `grant_items` also turns on
//! several abilities in one grant (`params.items`, at most `grant_items.max`
//! of them), under one check for them all. It saves all of them or none.
//! Pinned by the pre-tag samples in `fixtures/ability-access-grant-items-v1-pre3` and
//! `fixtures/ability-access-v1`.
//!
//! On a computer that can keep it, a grant may also let the Alfonso make
//! changes, such as creating an event, not only read. Such a list gives each
//! ability it holds for a `changes` ([`Ability::changes`]), a grant says in
//! `changes` whether the Alfonso may ([`GrantItem::changes`]), and the answer
//! says what holds now, which may be less than was asked. Pinned by the
//! pre-tag samples in `fixtures/ability-changes-v1-1223d-pretag`.
//!
//! A successful reply is wrapped in `{"result": …}`; a refusal is a bare
//! body, `{"outcome", "detail"?}`, and an operation Browser and Computer Use
//! doesn't offer is an error frame. All three are read.
//!
//! A section of the choices may take one typed text instead of picks from a
//! list ([`card_picks::Section::input`]), such as the address whose mail an
//! ability reads. The picks then hold the text itself. For a granted one the
//! choices may say why nothing arrives now ([`SourceState`]).

use std::collections::BTreeSet;

use serde::Deserialize;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::agent_details::Request;
use super::card_picks::{self, Section, Selections};
use super::{
    Op, log_write_refusal, log_write_refusal_parts, maybe_sent, not_offered, out_of_reach,
    read_refusal, result_or_bare, transient_refusal,
};

const MODULE_ID: &str = "cerebellum";
/// What the list is, in a failed read's words.
const WHAT: &str = "the installed abilities";

/// The list of every ability installed on this computer, with `agent`'s
/// access to each.
pub fn list(agent: &str) -> Request {
    Request::new(Op::AbilityAccessList, agent, json!({ "agent_id": agent }))
}

/// What the ability `ability` may reach for `agent`: the lists to pick
/// from, and what is picked now when it is on.
pub fn choices(agent: &str, ability: &str) -> Request {
    Request::new(
        Op::AbilityAccessChoices,
        agent,
        json!({ "ability": ability, "agent_id": agent }),
    )
}

/// Reads choices without starting a macOS permission question.
pub fn quiet_choices(agent: &str, ability: &str) -> Request {
    Request::new(
        Op::AbilityAccessChoices,
        agent,
        json!({ "ability": ability, "agent_id": agent, "ask": false }),
    )
}

/// Older services reject just the `ask` member. Other bad requests do not
/// warrant sending the same call again without it.
pub fn rejects_quiet_choices(reply: &Result<Vec<u8>, CallError>) -> bool {
    let rejects_ask = |code: &str, detail: Option<&Value>| {
        code == "invalid_request"
            && detail.is_some_and(|detail| {
                detail["field"] == "/ask" && detail["reason"] == "unknown_field"
            })
    };
    match reply {
        Ok(body) => result_or_bare(body).ok().is_some_and(|value| {
            body_refusal(&value).is_some_and(|(code, detail)| rejects_ask(code, detail))
        }),
        Err(CallError::Module(refusal)) => rejects_ask(&refusal.code, refusal.detail.as_ref()),
        Err(_) => false,
    }
}

/// Lets `agent` use `ability`, reaching only `picks`, once the person has
/// passed this computer's check. `reach_digest` is the one `choices` gave
/// with the lists the picks come from, sent back unchanged.
pub fn grant(agent: &str, item: GrantItem<'_>) -> Request {
    Request::new(Op::AbilityAccessGrant, agent, item.params(Some(agent)))
}

/// What a grant names of one ability: what the person picked, and the digest
/// of the choices the picks came from, sent back unchanged.
#[derive(Clone, Copy, Debug)]
pub struct GrantItem<'a> {
    pub ability: &'a str,
    pub picks: &'a Selections,
    pub reach_digest: &'a str,
    /// Whether the Alfonso may also make changes. `None` leaves it out, for a
    /// list that says nothing of changes: such a grant is for reading only,
    /// and is refused while changes are on.
    pub changes: Option<bool>,
}

impl GrantItem<'_> {
    /// The item as sent, its members in the order the service records them:
    /// for `agent` where it is a grant of its own.
    fn params(&self, agent: Option<&str>) -> Value {
        let mut params = serde_json::Map::new();
        params.insert("ability".into(), json!(self.ability));
        if let Some(agent) = agent {
            params.insert("agent_id".into(), json!(agent));
        }
        if let Some(changes) = self.changes {
            params.insert("changes".into(), json!(changes));
        }
        params.insert("picks".into(), json!(self.picks));
        params.insert("reach_digest".into(), json!(self.reach_digest));
        params.into()
    }
}

/// Lets `agent` use each of `items`, in that order, once the person has
/// passed this computer's check, which Browser and Computer Use asks for
/// once for them all. Only a Browser and Computer Use whose list gave
/// [`GrantItems::Max`] takes this form, and then for at most that many.
pub fn grant_items(agent: &str, items: &[GrantItem<'_>]) -> Request {
    let items: Vec<Value> = items.iter().map(|item| item.params(None)).collect();
    Request::new(
        Op::AbilityAccessGrant,
        agent,
        json!({ "agent_id": agent, "items": items }),
    )
}

/// Stops `agent` using `ability`, at once.
pub fn revoke(agent: &str, ability: &str) -> Request {
    Request::new(
        Op::AbilityAccessRevoke,
        agent,
        json!({ "ability": ability, "agent_id": agent }),
    )
}

/// An Alfonso's access to one installed ability.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// It may not use the ability.
    None,
    Granted,
    /// A state newer than this app, or none given.
    #[default]
    #[serde(other)]
    Other,
}

/// Why an installed ability cannot run. An existing grant can survive
/// this condition, so it remains separate from the grant's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unavailable {
    AbilityChanged,
    AbilityHostUnavailable,
    AbilityVersionRevoked,
    PlatformUnlisted,
    ReachUnenforceable,
    #[serde(other)]
    Other,
}

/// One installed ability and an Alfonso's access to it, as the list gives
/// it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Ability {
    /// The ability's package, `@scope/name`, which names it in every call.
    pub ability: String,
    /// Its name for the person, such as "Calendar".
    pub title: String,
    /// A row that leaves its state out reads as [`State::Other`]: the page
    /// still shows the ability, with a check the person can't change,
    /// rather than claim it is off.
    #[serde(default)]
    pub state: State,
    /// Omitted for built-ins and for installed abilities that can run.
    pub unavailable: Option<Unavailable>,
    /// The ability's package version, and whether any of its operations
    /// can make changes as well as read, as its package says.
    pub version: String,
    pub acts: bool,
    /// Whether the Alfonso may also make changes through it. `None` where its
    /// computer can't make any, or the row says something else than true or
    /// false. The operations the row names don't say so: they are listed even
    /// where the computer can't keep the permission.
    #[serde(default, deserialize_with = "changes")]
    pub changes: Option<bool>,
    /// The Alfonso's access was taken away, but something it had already
    /// handed over, such as an email to Apple Mail, may still finish. The
    /// row says so in `withdrawal`, which it leaves out once that is over.
    /// On a row that is granted it says nothing ([`Self::unconfirmed`]).
    #[serde(default, rename = "withdrawal", deserialize_with = "withdrawing")]
    pub withdrawing: bool,
    /// The service's own words for what may still finish, which the row
    /// gives beside `withdrawal`, when they can be shown ([`shown_line`]).
    #[serde(default, deserialize_with = "row_message")]
    pub message: Option<String>,
}

impl Ability {
    /// Whether its access is off, but not yet confirmed to be over.
    pub fn unconfirmed(&self) -> bool {
        self.state == State::None && self.withdrawing
    }
}

/// What a row says of changes, passing over anything but true or false rather
/// than cost the person the rest of the list.
fn changes<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<bool>, D::Error> {
    Value::deserialize(d).map(|said| said.as_bool())
}

/// Whether a row's `withdrawal` says anything. The one word known is
/// `unconfirmed`, and anything else counts as that too: what this app can't
/// read never says the removal is over, and must not cost the person the
/// rest of the list.
fn withdrawing<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Value::deserialize(d).map(|said| !said.is_null())
}

/// A row's `message`, when it can be shown. One that can't be, or isn't
/// text, is left out and never costs the person the rest of the list.
fn row_message<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Value::deserialize(d).map(|said| said.as_str().and_then(shown_line))
}

/// The list's answer. `abilities` has no default: an answer without the
/// list says nothing about what is installed, and an empty list would read
/// as no ability installed at all.
#[derive(Deserialize)]
struct Listed {
    abilities: Vec<Ability>,
}

/// The most abilities one grant may name that this app accepts from a list,
/// and the most Browser and Computer Use takes.
pub const MAX_GRANT_ITEMS: usize = 16;

/// Whether Browser and Computer Use takes the grants of several abilities
/// in one call ([`grant_items`]), as its list says in `grant_items`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrantItems {
    /// The list says nothing of it: an older Browser and Computer Use,
    /// which takes one ability in each grant.
    Absent,
    /// It takes up to this many abilities in one grant, from 1 to
    /// [`MAX_GRANT_ITEMS`].
    Max(usize),
    /// The list gave something this app can't read: not an object, a
    /// `max` that isn't a whole number, none at all, 0, or more than
    /// [`MAX_GRANT_ITEMS`]. Then no grant may be sent.
    Unreadable,
}

/// The list's answer, with what it says of grants of several abilities.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    pub abilities: Vec<Ability>,
    pub grant_items: GrantItems,
}

/// A list that says nothing of grants of several abilities, as an older
/// Browser and Computer Use's.
impl From<Vec<Ability>> for Listing {
    fn from(abilities: Vec<Ability>) -> Self {
        Self {
            abilities,
            grant_items: GrantItems::Absent,
        }
    }
}

/// What the list's `grant_items` member, `member`, says. A member present
/// as `null` is unreadable, never absent.
fn grant_items_of(member: Option<&Value>) -> GrantItems {
    let Some(member) = member else {
        return GrantItems::Absent;
    };
    let max = member
        .as_object()
        .and_then(|object| object.get("max"))
        .and_then(Value::as_u64)
        .and_then(|max| usize::try_from(max).ok());
    match max {
        Some(max) if (1..=MAX_GRANT_ITEMS).contains(&max) => GrantItems::Max(max),
        _ => {
            crate::log_line!("ability access: a list whose grant_items this app cannot read");
            GrantItems::Unreadable
        }
    }
}

/// What an ability may reach, as `choices` gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choices {
    pub ability: String,
    pub title: String,
    pub version: Option<String>,
    /// Whether it can make changes as well as read.
    pub acts: Option<bool>,
    /// A digest of what was read, which a grant sends back unchanged.
    pub reach_digest: String,
    /// The lists to pick from.
    pub sections: Vec<Section>,
    /// What it reaches now, by section. Absent while it has no grant; an
    /// empty map when everything it was granted is gone.
    pub picks: Option<Selections>,
    /// Why what it was granted brings nothing now, when that is known.
    pub source_state: Option<SourceState>,
}

/// Why an ability that is on gets nothing now from the app it reads on its
/// computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceState {
    /// Mail is closed there.
    NotRunning,
    /// macOS doesn't let Alfonso control Mail there.
    NotPermitted,
}

/// What the choices' `source_state` says. A reason this app doesn't know is
/// passed over, and never costs the person the rest of the choices.
fn source_state<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<SourceState>, D::Error> {
    Value::deserialize(d).map(|state| match state.get("reason").and_then(Value::as_str)? {
        "not_running" => Some(SourceState::NotRunning),
        "not_permitted" => Some(SourceState::NotPermitted),
        _ => None,
    })
}

#[derive(Deserialize)]
struct RawChoices {
    ability: String,
    title: String,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    acts: Option<bool>,
    reach_digest: String,
    sections: Value,
    /// Only omission can indicate a new grant. Null is not a blank slate.
    #[serde(default, deserialize_with = "saved_picks")]
    picks: Option<Selections>,
    #[serde(default, deserialize_with = "source_state")]
    source_state: Option<SourceState>,
}

fn saved_picks<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Selections>, D::Error> {
    Selections::deserialize(d).map(Some)
}

/// Why an ability wasn't switched or its choices weren't read, or may not
/// have been.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The person declined this computer's check.
    Declined,
    /// This computer couldn't finish its check: it couldn't show it, it was
    /// cut off, or it ran out of time.
    CheckUnavailable,
    /// What the ability may reach changed since the choices the grant was
    /// made from: they must be read again.
    Changed,
    /// The ability needs access on this computer that it hasn't been given.
    SetupNeeded,
    /// What the ability reads isn't there on its computer.
    SourceMissing {
        /// The reader that looked for it, when the refusal names one this
        /// app knows.
        reader: Option<Reader>,
        /// Browser and Computer Use's own sentence on what to install, which
        /// depends on the computer's system. Older versions send none.
        remedy: Option<String>,
    },
    /// Browser and Computer Use couldn't verify the helper on the ability's
    /// computer that reads this kind of data for it. `None` when the
    /// refusal named no reader this app knows.
    ReaderUnverified(Option<Reader>),
    /// That helper and Browser and Computer Use on the ability's computer
    /// are different versions.
    ReaderMismatch(Option<Reader>),
    /// The person declined the ability's access on this computer.
    SetupDeclined,
    /// There is nothing on this computer for the ability to reach.
    NothingToPick,
    /// The ability isn't installed on this computer.
    NotInstalled,
    /// Browser and Computer Use couldn't read or write its grants.
    NotSaved,
    /// The ability may make changes now, and the grant said nothing of them.
    /// Nothing changed, and choosing again doesn't help: an app that knows of
    /// changes is needed.
    ChangesRequired,
    /// This computer doesn't let this app switch abilities.
    NotAdmitted,
    /// The picks aren't among those the ability offers now.
    NotOffered,
    /// What was typed isn't one plain email address.
    AddressInvalid,
    /// Another Fonso on the ability's computer already gets the mail for
    /// the typed address: its id, when the refusal gives one.
    AddressTaken(Option<String>),
    /// Browser and Computer Use didn't take the request as this app made
    /// it.
    Invalid,
    /// The text of the check on the person's computer can't name every
    /// ability of this save. At most this many fit into one, and nobody was
    /// asked.
    TooMany(u64),
    /// The call was cancelled before it finished.
    Cancelled,
    /// Browser and Computer Use on this computer doesn't offer the call.
    Unsupported,
    /// Busy for now, and nothing was written.
    Busy,
    /// Another refusal, logged with its code.
    Other,
    /// The call never left this computer, in words for the person.
    Unreached(String),
    /// No answer came, or one this app can't read, so the ability may have
    /// been switched. In words for the person.
    Unknown(String),
}

/// A helper on the ability's computer that reads one kind of the person's
/// data for abilities, as a refusal names it. Browser and Computer Use names
/// it by a capability token; only the tokens below are known, and the
/// token itself is never shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reader {
    Mail,
    Messages,
    Calendar,
    Contacts,
    Reminders,
}

impl Reader {
    /// The reader `token` names, when it is one this app knows.
    fn of_token(token: &str) -> Option<Self> {
        Some(match token {
            "cap/mail.read@1" => Self::Mail,
            "cap/messages.read@1" => Self::Messages,
            "cap/calendar.read@1" => Self::Calendar,
            "cap/contacts.read@1" => Self::Contacts,
            "cap/reminders.read@1" => Self::Reminders,
            _ => return None,
        })
    }

    /// The kind of data it reads, as the person calls it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Mail => "Mail",
            Self::Messages => "Messages",
            Self::Calendar => "Calendar",
            Self::Contacts => "Contacts",
            Self::Reminders => "Reminders",
        }
    }

    /// The package of the one first-party ability that reads through it,
    /// as Browser and Computer Use's owners pair them. Only that ability is
    /// known to be the reader's own: another with the same title, or a
    /// third party's of a similar name, may read through it as well.
    pub fn ability(self) -> &'static str {
        match self {
            Self::Mail => "@cortexkit/ability-mail",
            Self::Messages => "@cortexkit/ability-messages",
            Self::Calendar => "@cortexkit/ability-calendar",
            Self::Contacts => "@cortexkit/ability-contacts",
            Self::Reminders => "@cortexkit/ability-reminders",
        }
    }
}

/// A module's sentence to show in a row of the page: one line of a length
/// that such a row can hold.
fn one_sentence(text: &str) -> Option<String> {
    const LONGEST: usize = 240;
    let text = text.trim();
    let fits =
        !text.is_empty() && text.chars().count() <= LONGEST && !text.chars().any(char::is_control);
    fits.then(|| text.to_owned())
}

/// The refusal Browser and Computer Use answers `code` with.
fn refused_by(code: &str, detail: Option<&Value>) -> Refusal {
    let reason = detail
        .and_then(|detail| detail.get("reason"))
        .and_then(Value::as_str);
    let reader = || {
        detail
            .and_then(|detail| detail.get("token"))
            .and_then(Value::as_str)
            .and_then(Reader::of_token)
    };
    match code {
        "operator_confirmation_declined" => Refusal::Declined,
        "operator_confirmation_unavailable" => Refusal::CheckUnavailable,
        "ability_changed" => Refusal::Changed,
        // Each reason says something different: only `source_missing` says
        // the data isn't there, and only `setup_needed` that access is
        // missing. A reason this app doesn't know claims neither.
        "ability_store_unavailable" => match reason {
            Some("setup_needed") => Refusal::SetupNeeded,
            Some("source_missing") => Refusal::SourceMissing {
                reader: reader(),
                remedy: detail
                    .and_then(|detail| detail.get("remedy"))
                    .and_then(Value::as_str)
                    .and_then(one_sentence),
            },
            Some("helper_unverified") => Refusal::ReaderUnverified(reader()),
            Some("helper_revision_mismatch") => Refusal::ReaderMismatch(reader()),
            _ => Refusal::Other,
        },
        "ability_setup_declined" => Refusal::SetupDeclined,
        "ability_nothing_to_pick" => Refusal::NothingToPick,
        "ability_unknown" | "ability_not_installed" => Refusal::NotInstalled,
        "ability_grants_unavailable" => Refusal::NotSaved,
        "ability_changes_required" => Refusal::ChangesRequired,
        "operator_authority_required" => Refusal::NotAdmitted,
        "invalid_request"
            if matches!(reason, Some("not_offered" | "too_many_picks" | "no_picks")) =>
        {
            Refusal::NotOffered
        }
        "invalid_request" if reason == Some("address_invalid") => Refusal::AddressInvalid,
        "address_taken" => Refusal::AddressTaken(
            detail
                .and_then(|detail| detail.get("agent_id"))
                .and_then(Value::as_str)
                .map(str::to_owned),
        ),
        "invalid_request" => match detail.and_then(items_that_fit) {
            Some(max) => Refusal::TooMany(max),
            None => Refusal::Invalid,
        },
        "cancelled" => Refusal::Cancelled,
        _ if not_offered(code) => Refusal::Unsupported,
        _ if transient_refusal(detail) => Refusal::Busy,
        _ => Refusal::Other,
    }
}

/// How many abilities one save can hold, when `detail` refuses a save for
/// naming more than that.
fn items_that_fit(detail: &Value) -> Option<u64> {
    if detail.get("field")?.as_str()? != "/items" {
        return None;
    }
    detail.get("max")?.as_u64().filter(|max| *max > 0)
}

/// The refusal in a reply's body, if it holds one: its code and detail.
fn body_refusal(value: &Value) -> Option<(&str, Option<&Value>)> {
    let code = value.get("outcome")?.as_str()?;
    Some((code, value.get("detail")))
}

/// A list body, or the refusal it holds, in words for the person.
pub fn listed(body: &[u8]) -> Result<Vec<Ability>, String> {
    listing(body).map(|listing| listing.abilities)
}

/// A list body with what it says of grants of several abilities, or the
/// refusal it holds, in words for the person.
pub fn listing(body: &[u8]) -> Result<Listing, String> {
    let unreadable = || {
        crate::log_line!("ability access: a list this app cannot read");
        concat!(
            crate::module_name!(CEREBELLUM),
            " gave a list this app can\u{2019}t read."
        )
        .into()
    };
    let value = result_or_bare(body).map_err(|_| unreadable())?;
    if let Some((code, _)) = body_refusal(&value) {
        return Err(read_refusal(MODULE_ID, WHAT, code, "", false, None));
    }
    let grant_items = grant_items_of(value.get("grant_items"));
    serde_json::from_value::<Listed>(value)
        .map(|listed| Listing {
            abilities: listed.abilities,
            grant_items,
        })
        .map_err(|_| unreadable())
}

/// What a list's call came to: the installed abilities, or why there is
/// nothing to show, in words for the person.
pub fn list_reply(reply: Result<Vec<u8>, CallError>) -> Result<Vec<Ability>, String> {
    listing_reply(reply).map(|listing| listing.abilities)
}

/// The same, with what the list says of grants of several abilities.
pub fn listing_reply(reply: Result<Vec<u8>, CallError>) -> Result<Listing, String> {
    match reply {
        Ok(body) => listing(&body),
        Err(CallError::Module(refusal)) => Err(read_refusal(
            MODULE_ID,
            WHAT,
            &refusal.code,
            &refusal.message,
            false,
            None,
        )),
        Err(error) => Err(out_of_reach(MODULE_ID, &error)),
    }
}

/// A `choices` body, or the refusal it holds.
pub fn chosen(body: &[u8]) -> Result<Choices, Refusal> {
    let unreadable = |why: &str| {
        crate::log_line!("ability access: choices this app cannot read: {why}");
        Refusal::Unknown("Its choices couldn\u{2019}t be read.".to_owned())
    };
    let value = result_or_bare(body).map_err(|error| unreadable(&error.to_string()))?;
    if let Some((code, detail)) = body_refusal(&value) {
        log_write_refusal_parts(MODULE_ID, Op::AbilityAccessChoices.name(), code, "", detail);
        return Err(refused_by(code, detail));
    }
    let raw: RawChoices =
        serde_json::from_value(value).map_err(|error| unreadable(&error.to_string()))?;
    let sections = card_picks::sections(&raw.sections).map_err(|why| unreadable(&why))?;
    if let Some(picks) = &raw.picks
        && picks
            .iter()
            .any(|(key, ids)| !sections.iter().any(|s| s.key == *key && s.accepts(ids)))
    {
        return Err(unreadable("saved choices do not match the offered lists"));
    }
    Ok(Choices {
        sections,
        ability: raw.ability,
        title: raw.title,
        version: raw.version,
        acts: raw.acts,
        reach_digest: raw.reach_digest,
        picks: raw.picks,
        source_state: raw.source_state,
    })
}

/// What a `choices` call came to.
pub fn choices_reply(reply: Result<Vec<u8>, CallError>) -> Result<Choices, Refusal> {
    match reply {
        Ok(body) => chosen(&body),
        Err(error) => Err(call_refusal(Op::AbilityAccessChoices, &error)),
    }
}

/// What a switch that wasn't refused did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Switched {
    /// The ability's access is this now.
    To(State),
    /// The ability is on, and the answer says whether the Alfonso may also
    /// make changes: `false` even where `true` was asked for, when only the
    /// access could be saved.
    Granted { changes: bool },
    /// The ability was turned off, but something already handed over, such
    /// as an email to Apple Mail, may still finish. Only a revoke says so.
    /// With the service's own words for it, when they can be shown.
    Unconfirmed(Option<String>),
}

impl Switched {
    /// The Alfonso's access to the ability now.
    pub fn state(&self) -> State {
        match self {
            Self::To(state) => *state,
            Self::Granted { .. } => State::Granted,
            Self::Unconfirmed(_) => State::None,
        }
    }
}

/// The outcome of a save whose result isn't known.
const UNCONFIRMED: &str = "save_unconfirmed";

/// Whether `code` is what a revoke gives for [`Switched::Unconfirmed`]: the
/// ability is off all the same. For a grant the same outcome doesn't say what
/// was saved ([`unconfirmed_grant`]).
fn unconfirmed(op: Op, code: &str) -> bool {
    op == Op::AbilityAccessRevoke && code == UNCONFIRMED
}

/// What a grant came to that answered that its result isn't known, which
/// counts as an answer that never came: only the list read again shows it.
fn unconfirmed_grant(op: Op, code: &str) -> Option<Refusal> {
    (op == Op::AbilityAccessGrant && code == UNCONFIRMED).then(|| {
        crate::log_line!("ability access: a grant whose result isn't known");
        Refusal::Unknown(
            concat!(
                crate::module_name!(CEREBELLUM),
                " couldn\u{2019}t confirm what was saved."
            )
            .to_owned(),
        )
    })
}

/// The most characters a service's line may have to be shown.
const SHOWN_LINE: usize = 200;

/// A line a service wrote for the person, to be shown as it is, without the
/// spaces around it: only text of one line, neither empty nor longer than
/// [`SHOWN_LINE`].
pub(crate) fn shown_line(said: &str) -> Option<String> {
    let line = said.trim();
    let breaks = [
        '\n', '\r', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}',
    ];
    ((1..=SHOWN_LINE).contains(&line.chars().count()) && !line.contains(breaks))
        .then(|| line.to_owned())
}

/// The ability's state the answer to `op` names, or the refusal its body
/// holds. `get`'s answer has the same shape.
pub fn switched(op: Op, body: &[u8]) -> Result<State, Refusal> {
    switch_body(op, body).map(|switched| switched.state())
}

/// What the answer to `op` says it did, or the refusal its body holds.
pub fn switch_body(op: Op, body: &[u8]) -> Result<Switched, Refusal> {
    #[derive(Deserialize)]
    struct Now {
        state: State,
        changes: Option<bool>,
    }
    let unreadable = || {
        crate::log_line!(
            "ability access: a {} answer this app cannot read",
            op.name()
        );
        Refusal::Unknown("The answer couldn\u{2019}t be read.".to_owned())
    };
    let value = result_or_bare(body).map_err(|_| unreadable())?;
    if let Some((code, detail)) = body_refusal(&value) {
        if unconfirmed(op, code) {
            let message = value.get("message").and_then(Value::as_str);
            return Ok(Switched::Unconfirmed(message.and_then(shown_line)));
        }
        if let Some(unknown) = unconfirmed_grant(op, code) {
            return Err(unknown);
        }
        log_write_refusal_parts(MODULE_ID, op.name(), code, "", detail);
        return Err(refused_by(code, detail));
    }
    serde_json::from_value::<Now>(value)
        .map(|now| match (now.state, now.changes) {
            (State::Granted, Some(changes)) => Switched::Granted { changes },
            (state, _) => Switched::To(state),
        })
        .map_err(|_| unreadable())
}

/// The ability's state once a switch's call (`op`) answered, or why it
/// wasn't switched.
pub fn switch_reply(op: Op, reply: Result<Vec<u8>, CallError>) -> Result<State, Refusal> {
    switch_answer(op, reply).map(|switched| switched.state())
}

/// What a switch's call (`op`) came to. An outcome counts the same as an
/// error frame, which a call may answer with instead of a body.
pub fn switch_answer(op: Op, reply: Result<Vec<u8>, CallError>) -> Result<Switched, Refusal> {
    match reply {
        Ok(body) => switch_body(op, &body),
        Err(CallError::Module(answer)) if unconfirmed(op, &answer.code) => {
            Ok(Switched::Unconfirmed(shown_line(&answer.message)))
        }
        Err(error) => Err(call_refusal(op, &error)),
    }
}

/// What a grant of several abilities came to as a whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GrantResult {
    /// All were saved. For each, in the grant's order, whether the Alfonso
    /// may make changes through it now, where the answer says: `false` even
    /// where `true` was asked for, when only the access could be saved.
    Granted(Vec<Option<bool>>),
    /// Nothing was saved. The reason is for the first named ability, or
    /// for the whole request if no ability is named.
    Refused {
        reason: Refusal,
        abilities: Vec<String>,
    },
    /// The answer contradicted or did not account for the whole request.
    Unreadable,
    /// The request may have arrived, but no answer came back, or one that
    /// says the result isn't known. The list read again may show it.
    Lost,
}

fn unreadable_items(why: &str) -> GrantResult {
    crate::log_line!("ability access: a grant of several abilities this app cannot read: {why}");
    GrantResult::Unreadable
}

/// The names in a refusal must be a subsequence of the request, starting
/// with `detail.ability`. Otherwise the answer doesn't describe this grant.
fn refused_whole(asked: &[&str], reason: Refusal, detail: Option<&Value>) -> GrantResult {
    let first = detail.and_then(|detail| detail.get("ability"));
    let rest = detail.and_then(|detail| detail.get("abilities"));
    let abilities = match (first, rest) {
        (None, None) => Vec::new(),
        (Some(first), None) => vec![first],
        (Some(first), Some(Value::Array(names))) if names.first() == Some(first) => {
            names.iter().collect()
        }
        _ => return unreadable_items("inconsistent names in the refusal"),
    };
    let mut remaining = asked.iter();
    let mut names = Vec::with_capacity(abilities.len());
    for ability in abilities {
        let Some(name) = ability.as_str() else {
            return unreadable_items("a refusal without a readable ability name");
        };
        if !remaining.any(|asked| *asked == name) {
            return unreadable_items("a refusal naming another ability, or out of order");
        }
        names.push(name.to_owned());
    }
    GrantResult::Refused {
        reason,
        abilities: names,
    }
}

/// A grant saved nothing if refused. Count it as saved only if the entire
/// list matches the request in order, without contradictions.
pub fn granted_items(asked: &[&str], body: &[u8]) -> GrantResult {
    let top: Value = match serde_json::from_slice(body) {
        Ok(value) => value,
        Err(error) => return unreadable_items(&error.to_string()),
    };
    // Unwrapping first would hide a second answer beside the result.
    let value = match top.get("result") {
        Some(_) if top.get("outcome").is_some() || top.get("items").is_some() => {
            return unreadable_items("another answer beside the result");
        }
        Some(result) => result,
        None => &top,
    };
    if value.get("outcome").is_some() && value.get("items").is_some() {
        return unreadable_items("a refusal of the whole grant beside items");
    }
    if let Some((code, detail)) = body_refusal(value) {
        if unconfirmed_grant(Op::AbilityAccessGrant, code).is_some() {
            return GrantResult::Lost;
        }
        log_write_refusal_parts(MODULE_ID, Op::AbilityAccessGrant.name(), code, "", detail);
        return refused_whole(asked, refused_by(code, detail), detail);
    }
    let Some(items) = value.get("items").and_then(Value::as_array) else {
        return unreadable_items("no list of results");
    };
    if items.len() != asked.len() {
        return unreadable_items("another number of items than asked");
    }
    let mut answered = BTreeSet::new();
    let mut changes = Vec::with_capacity(asked.len());
    for (item, &ability) in items.iter().zip(asked) {
        if item.get("ability").and_then(Value::as_str) != Some(ability) {
            return unreadable_items("an item for another ability, or out of order");
        }
        if !answered.insert(ability) {
            return unreadable_items("an ability answered twice");
        }
        if item.get("state").and_then(Value::as_str) != Some("granted")
            || item.get("refusal").is_some()
            || item.get("outcome").is_some()
        {
            return unreadable_items("an item without a grant or with a refusal");
        }
        changes.push(item.get("changes").and_then(Value::as_bool));
    }
    GrantResult::Granted(changes)
}

/// What a grant of `asked`, several abilities in that order, came to.
pub fn grant_items_reply(asked: &[&str], reply: Result<Vec<u8>, CallError>) -> GrantResult {
    match reply {
        Ok(body) => granted_items(asked, &body),
        Err(CallError::Module(refusal))
            if unconfirmed_grant(Op::AbilityAccessGrant, &refusal.code).is_some() =>
        {
            GrantResult::Lost
        }
        Err(CallError::Module(refusal)) => {
            log_write_refusal(MODULE_ID, Op::AbilityAccessGrant.name(), &refusal);
            let detail = refusal.detail.as_ref();
            refused_whole(asked, refused_by(&refusal.code, detail), detail)
        }
        Err(error) if maybe_sent(&error) => GrantResult::Lost,
        Err(error) => GrantResult::Refused {
            reason: call_refusal(Op::AbilityAccessGrant, &error),
            abilities: Vec::new(),
        },
    }
}

/// Why a call that brought no body failed: an error frame's refusal, or
/// the call's own failure.
fn call_refusal(op: Op, error: &CallError) -> Refusal {
    match error {
        CallError::Module(refusal) => {
            if let Some(unknown) = unconfirmed_grant(op, &refusal.code) {
                return unknown;
            }
            log_write_refusal(MODULE_ID, op.name(), refusal);
            refused_by(&refusal.code, refusal.detail.as_ref())
        }
        error if maybe_sent(error) => Refusal::Unknown(out_of_reach(MODULE_ID, error)),
        error => Refusal::Unreached(out_of_reach(MODULE_ID, error)),
    }
}

#[cfg(test)]
mod tests;
