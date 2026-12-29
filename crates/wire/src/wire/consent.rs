//! Approval cards from cingulate: what an agent or a module asks the person
//! to allow, such as using an app or installing a flow, and the person's
//! answer.
//!
//! The cards follow `consent.watch_pending`, a stream whose items say that a
//! card changed (with the whole card), that one was removed, or that the app
//! must read everything again (`reread`). The first item of a fresh watch is
//! a reread. A reread is answered with `consent.list_pending`, page by page.
//! Each change and removal carries a cursor, which the app keeps and sends
//! back unchanged when it watches again, so the stream replays what it
//! missed. Nothing in the stream, and no end of it, means a card was granted:
//! only an answer does that.
//!
//! An answer is `consent.answer {elicitationId, choiceId}`, naming the
//! option by its id. Cards asking for sealed text also bind `expectedRound`
//! and carry the protected input on a grant. Every list, watch and ordinary
//! answer declares the `option-group` feature, so dangerous options
//! (`group: "danger"`, such as using the whole computer) reach the app, which
//! must show them apart and never as the main choice.
//!
//! The list, the watch and a card's read also declare `transient-preview`,
//! so a card whose text Approvals holds in memory only, such as a Mail draft
//! to create, reaches the app with a marker in place of the text. Its answer
//! declares the same feature, and an Allow carries the challenge the app got
//! by opening the text (see [`transient_preview`]).
//!
//! This app's connection, which the daemon marks as coming from the
//! person's own desktop app, also sees secret-use cards and flow installs that
//! carry secrets, because the list and the watch declare their features. Their
//! answers declare only the card's feature (see [`vault_answer_params`]); Allow
//! goes to the vault first (`super::vault_answer`). Config-plan cards stay on
//! the phone. The contract is Approvals'
//! [consent-phone-v1.md](https://github.com/cortexkit/cingulate) and
//! `consent-phone-v2.md`, pinned by its `consent-phone-v1`,
//! `consent-watch-pending-v1`, `cerebellum-agent-permission-v1`,
//! `danger-option-group-v1` and `desktop-vault-cards-v1` vectors.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::Duration,
};

use serde::de::{self, MapAccess, SeqAccess, Visitor};
use serde_json::{Value, value::RawValue};
pub use subc_client_rs::{CallError, SubcConsumer, SubscribeOptions};

use crate::fleet_secret_card::paired;
use crate::grant_review::{CarrierEvidence, GrantReview};
use crate::permission_sign::answer::{self, OnCard, Unreadable};

use super::{
    Op, call_options,
    card_picks::{CardPicks, Selections},
    conn::{Conn, Write},
    request,
    sealed::{InputSpec, SealedInput},
    vault_cards::flow_review::FlowKeyReview,
};

pub(crate) mod grant_frame;
pub mod media;
pub mod observation;
mod replaced;
pub mod sandbox_escape;
pub mod served_time;
mod settings_answer;
pub mod sign_in;
pub mod transient_preview;
#[cfg(test)]
mod watch_tests;

use grant_frame::{GrantFrame, fingerprint};
pub use observation::WatchDelivery;
use observation::WatchEvent;
pub use observation::read_grant_list;
use observation::{ListEvidence, ListPageMode, call_list_page, read_row};
use served_time::Reading;

/// The features every call declares: this app shows danger options apart.
pub const FEATURES: [&str; 1] = ["option-group"];

/// Every card kind Approvals 0.85.0 accepts when a module files a consent
/// request, plus the two permission asks it files through its access requests,
/// all of which Approvals serves to apps over `consent`. A card of any other
/// kind — such as one an older Approvals filed for a kind retired since — is
/// shown with its own words, but only its Decline can be given from here.
pub const CARD_KINDS: [&str; 12] = [
    "consent",
    "flow_install",
    "flow_decision",
    "package",
    "secret_use",
    "sandbox_escape",
    "vault_access",
    "vault_recovery_passkey",
    "config_plan",
    "grant",
    "tool_permission",
    "macos_permission",
];

/// Every option effect Approvals 0.85.0 serves on a card: `grant` allows,
/// `decline` refuses, and `choose` picks one of several answers on cards
/// offering several choices. An option with any other effect leaves its card
/// to Decline alone.
const OPTION_EFFECTS: [&str; 3] = ["grant", "decline", "choose"];

/// The feature Cingulate needs before it offers a choice that asks for the
/// person's check by itself ([`Choice::check`]), or takes one as an answer.
pub(crate) const OPTION_CHECK_FEATURE: &str = "option-presence";

/// The features a fleet card's answer declares, Allow and Decline alike,
/// on either route: the secret-use card's own and the envelope's.
pub const FLEET_FEATURES: [&str; 2] = ["secret-use-approval", "secret-use-envelope"];

/// The vault's card asking for a recovery passkey file for its computer.
/// The person's phone makes that file before it allows the card, so this
/// app only ever declines one (see `approval::phone_only` among the panes).
pub const RECOVERY_PASSKEY_KIND: &str = "vault_recovery_passkey";
/// The feature Cingulate needs before it lists, returns or takes an answer
/// to a recovery passkey card.
pub const RECOVERY_PASSKEY_FEATURE: &str = "vault-recovery-passkey";

/// The features every read of a permission card declares: for a permission,
/// for groups of actions, for the use of secrets, and for a card that carries
/// several signed records. Approvals leaves out a card that needs one of them
/// and isn't told of it. The card's own review answers it
/// ([`crate::grant_approval`]), never an ordinary choice.
pub const GRANT_FEATURES: [&str; 4] = [
    "grant-card",
    "grant-card-groups",
    "grant-card-secrets",
    "grant-card-batch",
];

/// The feature that has Approvals list a permission card with one prepared
/// record for each way to answer it. The vault switches a person's secrets to
/// such cards only once their apps ask for them, so an app declares it only
/// while it can show and answer them.
pub(crate) const CHOICES_FEATURE: &str = "grant-card-alternatives";

/// The features an answer to such a card declares, whatever it picks.
pub(crate) const CHOICE_FEATURES: [&str; 4] = [
    GRANT_FEATURES[0],
    GRANT_FEATURES[1],
    GRANT_FEATURES[2],
    CHOICES_FEATURE,
];

/// A saved-secret card with an hour from the yes needs this feature for
/// every choice other than Decline, even when the person picks Once.
pub(crate) const HOUR_FEATURE: &str = "secret-hour";

/// A separate record issued when the person approves, not a local envelope.
pub(crate) const GRANT_HOUR_FEATURE: &str = "grant-hour";

pub(crate) fn issued_hour_features(sign_in: bool) -> &'static [&'static str] {
    const FEATURES: [&str; 9] = [
        CHOICE_FEATURES[0],
        CHOICE_FEATURES[1],
        CHOICE_FEATURES[2],
        CHOICE_FEATURES[3],
        FLEET_FEATURES[0],
        FLEET_FEATURES[1],
        served_time::FEATURE,
        GRANT_HOUR_FEATURE,
        crate::saved_login_sign_in::FEATURE,
    ];
    if sign_in { &FEATURES } else { &FEATURES[..8] }
}

/// An answer to either form of that card declares the full saved-secret
/// feature set: the permission choices and the signed secret-use envelope.
pub(crate) const HOUR_FEATURES: [&str; 7] = [
    CHOICE_FEATURES[0],
    CHOICE_FEATURES[1],
    CHOICE_FEATURES[2],
    CHOICE_FEATURES[3],
    FLEET_FEATURES[0],
    FLEET_FEATURES[1],
    HOUR_FEATURE,
];

/// The features the answer to the permission card `outer` declares: what the
/// card needs, by the same rules Approvals uses. A card that lists its records
/// takes them all, and one that offers a choice of them its own. One record needs the secrets feature when a row is about a
/// secret or held by an automation, and then needs the groups feature only for
/// a group of actions. The rendering served with the record says which it is,
/// even for a record that can't be read and can only be declined.
fn grant_answer_features(outer: &Value) -> &'static [&'static str] {
    let carrier = &outer["grant"];
    if carrier.get("hour").is_some() && list_features().contains(&GRANT_HOUR_FEATURE) {
        return issued_hour_features(grants_sign_in(carrier));
    }
    let features = permission_features(carrier);
    if grants_sign_in(carrier) {
        with_sign_in(features)
    } else {
        features
    }
}

/// Whether one of the records in `carrier` also covers pressing a website's
/// sign-in button, as the rendering served with it says.
pub(crate) fn grants_sign_in(carrier: &Value) -> bool {
    use crate::grant_review::{ALTERNATIVES, RECORDS, SIGN_IN};
    let listed = |member: &str| carrier.get(member).and_then(Value::as_array);
    let entries = listed(ALTERNATIVES).or(listed(RECORDS));
    let entries = entries.map_or(std::slice::from_ref(carrier), Vec::as_slice);
    let rows = entries
        .iter()
        .filter_map(|entry| entry["card"]["expert"]["rows"].as_array());
    rows.flatten()
        .filter_map(|row| row["actions"].as_array())
        .flatten()
        .any(|action| action["id"] == SIGN_IN)
}

/// `features`, those that an answer to a card declares, with the one for a yes
/// that also covers signing in, once this app shows and signs such a yes.
/// Approvals takes only a Decline without it.
pub(crate) fn with_sign_in(features: &'static [&'static str]) -> &'static [&'static str] {
    use crate::saved_login_sign_in::FEATURE;
    const EXTENDED: [&[&str]; 6] = [
        &[
            HOUR_FEATURES[0],
            HOUR_FEATURES[1],
            HOUR_FEATURES[2],
            HOUR_FEATURES[3],
            HOUR_FEATURES[4],
            HOUR_FEATURES[5],
            HOUR_FEATURES[6],
            FEATURE,
        ],
        &[FLEET_FEATURES[0], FLEET_FEATURES[1], FEATURE],
        &[
            GRANT_FEATURES[0],
            GRANT_FEATURES[1],
            GRANT_FEATURES[2],
            CHOICES_FEATURE,
            FEATURE,
        ],
        &[
            GRANT_FEATURES[0],
            GRANT_FEATURES[1],
            GRANT_FEATURES[2],
            GRANT_FEATURES[3],
            FEATURE,
        ],
        &[
            GRANT_FEATURES[0],
            GRANT_FEATURES[1],
            GRANT_FEATURES[2],
            FEATURE,
        ],
        &[GRANT_FEATURES[0], GRANT_FEATURES[2], FEATURE],
    ];
    EXTENDED
        .into_iter()
        .find(|one| one.strip_suffix(&[FEATURE]) == Some(features))
        .unwrap_or(features)
}

/// What the permission in `carrier` needs declared, whatever it allows.
fn permission_features(carrier: &Value) -> &'static [&'static str] {
    if carrier.get(crate::grant_review::ALTERNATIVES).is_some() {
        return if crate::grant_review::offers_hour(carrier) {
            &HOUR_FEATURES
        } else {
            &CHOICE_FEATURES
        };
    }
    if carrier.get(crate::grant_review::RECORDS).is_some() {
        return &GRANT_FEATURES;
    }
    let rows = || carrier["card"]["rows"].as_array().into_iter().flatten();
    let secrets = rows().any(|row| {
        row["holder"].get("flow").is_some() || row["subject"].get("destination").is_some()
    });
    let groups = || rows().any(|row| row.get("groups").is_some());
    match secrets {
        false => &GRANT_FEATURES[..2],
        true if groups() => &GRANT_FEATURES[..3],
        true => &["grant-card", "grant-card-secrets"],
    }
}

/// The features that a read and an answer of an automation's card declare when
/// it asks for secrets: that this app reads such a card, permission records,
/// statements that name a Sign-ins & keys entry, and those of a vault whose
/// permissions hold on all computers.
pub(crate) const FLOW_INSTALL_FEATURES: [&str; 4] = [
    "secret-use-approval",
    "flow-install-grants",
    "flow-install-entry-statements",
    "flow-install-fleet-statements",
];

/// Those of [`FLOW_INSTALL_FEATURES`] that the automation card `outer` needs,
/// by the same rules Approvals uses. None for a card that asks for no secret.
fn flow_install_features(outer: &Value) -> Option<&'static [&'static str]> {
    use super::vault_cards::{names_entry, names_shared_statement};
    let entries = outer["flowInstall"].get("secrets")?.as_array()?;
    let grants = entries.iter().any(|entry| entry.get("grant").is_some());
    let shared = names_shared_statement(outer);
    Some(match (grants, shared || names_entry(outer), shared) {
        (true, _, true) => &FLOW_INSTALL_FEATURES,
        (true, true, false) => &FLOW_INSTALL_FEATURES[..3],
        (true, false, false) => &FLOW_INSTALL_FEATURES[..2],
        (false, _, true) => &[
            "secret-use-approval",
            "flow-install-entry-statements",
            "flow-install-fleet-statements",
        ],
        (false, true, false) => &["secret-use-approval", "flow-install-entry-statements"],
        (false, false, false) => &FLOW_INSTALL_FEATURES[..1],
    })
}

/// Why a card with no answering choice cannot be answered here.
pub const NO_CHOICE: &str = "This approval takes no answer from here.";

/// The line a card only the person's phone can answer shows in place of
/// the answers that would fail here.
pub const ON_YOUR_PHONE: &str = "Answer this on your phone.";

/// Every feature a read of a list of pending cards can declare: Cingulate
/// only returns these cards to clients that know how to draw them. The
/// features for saved secrets come last, so [`list_features`] can omit them
/// together when the app cannot answer those cards.
pub(crate) const LIST_FEATURES: [&str; 23] = [
    "option-group",
    "secret-use-approval",
    sandbox_escape::FEATURE,
    super::vault_cards::ACCESS_FEATURE,
    sandbox_escape::ALWAYS_FEATURE,
    transient_preview::FEATURE,
    transient_preview::ONCE_FEATURE,
    OPTION_CHECK_FEATURE,
    RECOVERY_PASSKEY_FEATURE,
    GRANT_FEATURES[0],
    GRANT_FEATURES[1],
    GRANT_FEATURES[2],
    GRANT_FEATURES[3],
    FLOW_INSTALL_FEATURES[1],
    FLOW_INSTALL_FEATURES[2],
    FLOW_INSTALL_FEATURES[3],
    served_time::FEATURE,
    super::secret_rule::FEATURE,
    crate::fleet_secret_card::readback::ENVELOPE_FEATURE,
    CHOICES_FEATURE,
    HOUR_FEATURE,
    GRANT_HOUR_FEATURE,
    crate::saved_login_sign_in::FEATURE,
];

/// The features every read of a list of pending cards declares now, on
/// this computer or a paired one: the list, its watch, the read after an
/// answer, and the features a specific card read can narrow. Fleet cards are
/// asked for exactly while the app can answer one
/// ([`crate::fleet_secret_card::allow_enabled`]). A yes that also covers
/// signing in is only ever on such a card.
pub fn list_features() -> &'static [&'static str] {
    let [
        ordinary @ ..,
        _envelope,
        _choices,
        _hour,
        _grant_hour,
        _sign_in,
    ] = &LIST_FEATURES;
    if crate::fleet_secret_card::allow_enabled() {
        &LIST_FEATURES
    } else {
        ordinary
    }
}

/// What a read of cards declares beside [`list_features`] while this app
/// offers to sign the permissions an ordinary card can carry: then such a
/// card comes with them ([`crate::permission_sign::answer`]).
fn signing_features() -> &'static [&'static str] {
    if crate::permission_sign::offered() {
        &[crate::permission_sign::answer::FEATURE]
    } else {
        &[]
    }
}

/// A paired desktop uses the same Settings review as a phone. The local
/// capability tells us only whether we can sign for this computer itself.
pub fn include_settings(paired: bool, local: bool) -> bool {
    paired || local
}

/// Approvals remembers the most recent list or watch declaration for the app.
/// A read to check one answer must therefore declare as much as the watch.
pub(crate) fn features_on(settings: bool) -> Vec<&'static str> {
    let settings = settings.then(crate::settings_card_approval::features);
    list_features()
        .iter()
        .chain(signing_features())
        .chain(settings.into_iter().flatten())
        .copied()
        .collect()
}

/// What a read of this computer's list, without its settings cards, declares.
#[cfg(any(test, feature = "test-support"))]
pub fn asked_features_for_tests() -> Vec<&'static str> {
    features_on(false)
}

/// The features an answer to a vault card must declare, allow and decline
/// alike: Cingulate refuses either without them.
fn vault_features(card: &Card) -> Option<&'static [&'static str]> {
    card.vault.as_ref().map(|_| match card.kind.as_str() {
        crate::vault_access_view::KIND => &[super::vault_cards::ACCESS_FEATURE],
        _ => card.flow_features.unwrap_or(&["secret-use-approval"]),
    })
}

/// The longest wait before watching again after the watch failed.
const BACKOFF_MAX: Duration = Duration::from_secs(60);

/// An approval card, as cingulate projects it for the person.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub id: String,
    /// "consent", "package", "flow_install", "flow_decision" and others.
    pub kind: String,
    pub title: String,
    pub prompt: String,
    /// The module asking, by name when it gives one.
    pub requester: String,
    /// The Alfonso the card is for: the head an agent's worker works for,
    /// or the agent itself.
    pub agent: Option<String>,
    /// On an automation install card, the verified Fonso's id from
    /// `flowInstall.author.agent_id`. Opaque and never shown as text: the
    /// model places the card on that Fonso only when the fleet holds the id,
    /// and nothing that signs or sends an answer reads it.
    pub author_agent: Option<String>,
    /// Who the card says asks, in words, such as an agent's name.
    pub subject: Option<String>,
    /// Whether the asking subject is one of the Alfonso's workers.
    pub via_worker: bool,
    /// The name of the job that worker does, as its Fonso gave it.
    pub worker_title: Option<String>,
    /// What it acts on, such as an app or a website.
    pub target: Option<String>,
    /// The target type supplied with the card, used to choose its glyph.
    pub target_kind: Option<String>,
    /// The Catalog's name of the package the target belongs to, such as
    /// `@example/plugin-mail`: its logo stands beside the target. Only shown
    /// by, never a reason to trust the card.
    pub target_id: Option<String>,
    /// For an Apple Mail send the computer that filed the card also sends
    /// the email. Other app actions need not run on the filing computer.
    pub apple_mail_send: bool,
    pub options: Vec<Choice>,
    /// The card's default option, which need not describe what silence does.
    pub default: Option<String>,
    /// The filer's own description of what silence does, absent on older cards
    /// and on cards where the filer supplies no wording.
    pub no_answer: Option<String>,
    pub expires_at: Option<i64>,
    /// An urgent request need not have an answer deadline. A permission's
    /// duration is not a deadline either.
    pub high_priority: bool,
    pub created_at: i64,
    pub facts: Vec<(String, String)>,
    /// What a flow or package's author says it does. Absent on other cards
    /// and on cards from before Prefrontal sent it.
    pub explanation: Option<AuthorText>,
    /// What the action will send if the person allows it, such as the whole
    /// body of an email. Absent when the module that filed the card gave no
    /// preview, as older cards never do.
    pub preview: Option<Preview>,
    /// What its author says changed since the version the person approved.
    /// Shown only when the card has no [`Card::comparison`], which replaces
    /// it: producers keep sending it for readers that don't know one.
    pub changes: Option<AuthorText>,
    /// What will actually happen that would change the decision, one plain
    /// sentence each, drawn right under the question. Empty when none.
    pub warnings: Vec<String>,
    /// What changed since the version the person approved, row by row.
    pub comparison: Option<Comparison>,
    /// What a new install can do, as label and value rows. Empty when none.
    pub capabilities: Vec<(String, String)>,
    /// The source supplied with the card, absent when it does not expose code.
    pub source: Option<Source>,
    /// The dry run supplied with the card, absent when it has no rehearsal to show.
    pub dry_run: Option<DryRun>,
    /// "pending", "answered", "expired" or "withdrawn".
    pub state: String,
    /// Absent on older cards and cards that request no text.
    pub inputs: Vec<Input>,
    /// The first round is zero when the card has no round member.
    pub round: u64,
    /// Read-backs reveal only whether input was supplied, never sealed bytes.
    pub input_supplied: bool,
    /// Unreadable vault requests stay visible so they can still be declined.
    pub vault: Option<Result<super::vault_cards::VaultCard, String>>,
    pub sandbox_escape: Option<Box<sandbox_escape::SandboxEscape>>,
    /// Whether allowing it needs the person's own check (`requirePresence`).
    /// Optional because Cingulate sends the member only on a card that needs
    /// the check, and older Cingulate builds never send it: absent says
    /// nothing either way. This computer runs the check itself when Allow
    /// is sent, but a paired computer can't take it from this app, so its
    /// card that says so can only be declined here.
    pub require_presence: Option<bool>,
    /// Only the operator reply's `appliesTo: "every_computer"` suppresses
    /// the computer name. `applies_to` belongs to the requester's reply.
    pub every_computer: bool,
    /// The lists the person picks from before allowing (`cardPicks`), with
    /// the digest an Allow sends back; absent on cards without them. Picks
    /// this app can't use keep the card visible, so it can still be
    /// declined, but it can't be allowed here.
    pub picks: Option<Result<CardPicks, String>>,
    /// What the person does to settle a card with nothing to answer, in the
    /// module's words, such as the System Settings pages to open for a
    /// folder permission (`steps`). Absent on other cards.
    pub steps: Option<String>,
    /// Each setting a settings plan (`configPlan.changes`) changes, with its
    /// value before and after; absent on other cards and on a plan whose
    /// changes this app can't read.
    pub settings: Option<Vec<super::settings::ChangedField>>,
    /// What the card says in words of each of [`Card::settings`], in their
    /// order (`fieldTexts` and `fieldDirections`); empty when it says nothing.
    pub setting_words: Vec<crate::settings_card_approval::Said>,
    /// The same plan as served, on every settings card, readable or not:
    /// what an approval signed on this computer is made from.
    pub plan: Option<Arc<crate::settings_card_approval::Plan>>,
    /// Whose spending it is, and the limit or media terms on the request.
    pub spend_scope: Option<SpendScope>,
    /// A fleet secret-use filing as served, on a card the vault reader
    /// marks as one, readable or not; none on every other card, so an
    /// ordinary card compares exactly as before. A marked card takes no
    /// ordinary answer but its one Decline
    /// ([`crate::fleet_secret_card`]).
    pub fleet: Option<Arc<crate::fleet_secret_card::Filing>>,
    /// The label and size of a text Approvals holds for the card in memory
    /// only (`transientPreview`), which must be opened before an Allow; see
    /// [`transient_preview`]. Absent on other cards and once a card has
    /// settled. One this app can't read leaves the card to be declined.
    pub transient_preview: Option<Result<transient_preview::Marker, String>>,
    /// The button that opens a service's sign-in again because the saved one
    /// lacks a permission (`signIn`). None on other cards, and where this app
    /// can't use what the card gives. A settled card can still have it.
    pub sign_in: Option<Box<sign_in::SignIn>>,
    /// The card was withdrawn because the person gave the access it asked for
    /// (`withdrawnReason`).
    pub access_added: bool,
    pub grant: Option<Arc<GrantFrame>>,
    /// The cards this one was filed in place of (`replaces`), newest first.
    /// Each counts only for a card of the same computer
    /// ([`Approvals::replacement`]).
    pub replaces: Vec<String>,
    flow_key_review: Option<Arc<FlowKeyReview>>,
    /// An automation's card that a signature answers, as it was served.
    automation: Option<Arc<GrantFrame>>,
    /// What an answer to an automation that asks for secrets declares.
    flow_features: Option<&'static [&'static str]>,
    /// A permission card that offers a choice of records, as it was served.
    /// The card then reads as a fleet secret-use card in every other member.
    choices: Option<Arc<GrantFrame>>,
    /// The permissions its answers and ticks would have the person sign. None
    /// on a card without any, and while this app doesn't offer to sign them.
    /// A card on which they can't be read can only be declined.
    pub lasting: Option<Result<Arc<OnCard>, Unreadable>>,
}

/// A media request identifies the requesting agent even when it exceeds no spending limit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpendScope {
    pub kind: Spending,
    pub agent_id: Option<String>,
    pub project_id: Option<String>,
    pub credential_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Spending {
    Limit(String),
    Media(Box<media::Request>),
    Unreadable,
}

/// Unknown or malformed input definitions stay visible but cannot be granted.
#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    SealedText(InputSpec),
    Unsupported,
}

/// Why a card that asks for an input this app can't provide can only be
/// declined here.
pub const UNSUPPORTED_INPUT: &str =
    "This approval asks for something this app can\u{2019}t provide. You can still decline.";

impl Card {
    /// Whether this card needs a permission review instead of an ordinary
    /// answer, even when its grant could not be verified.
    pub fn is_grant(&self) -> bool {
        self.kind == "grant" || self.grant.is_some()
    }

    /// The checked permission facts, shared by every clone of this card.
    /// A grant with no review is unreviewable.
    pub fn grant_review(&self) -> Option<&Arc<GrantReview>> {
        self.grant.as_ref()?.review()
    }

    /// What this pending install asks to use. The dialog must independently
    /// bind the review to its current card and the live filing computer.
    pub fn flow_key_review(&self) -> Option<&FlowKeyReview> {
        self.flow_key_review_shared().map(Arc::as_ref)
    }

    /// The same review as [`Card::flow_key_review`], shared by every clone of
    /// this card, so a check made against one delivery can tell it from a
    /// later delivery whose review reads the same.
    pub fn flow_key_review_shared(&self) -> Option<&Arc<FlowKeyReview>> {
        let review = self.flow_key_review.as_ref()?;
        (self.kind == "flow_install"
            && self.state == "pending"
            && self.id == review.card_id
            && self.round == review.round
            && self.expires_at == Some(review.expires_at_ms))
        .then_some(review)
    }

    /// Forgets what was checked of an automation's keys, once this delivery of
    /// the card no longer counts. Returns whether there was anything.
    fn drop_flow_review(&mut self) -> bool {
        self.automation = None;
        self.flow_key_review.take().is_some()
    }

    /// A grant's only summary text comes from the checked rendering and issuer.
    pub fn grant_text(&self) -> Option<(&str, Option<&'static str>)> {
        self.is_grant()
            .then(|| grant_text(self.grant_review().map(Arc::as_ref)))
    }

    /// Whether pressing `option` makes this computer ask for the person's
    /// own check (Touch ID, Windows Hello or the password): an Allow on a
    /// card that says it needs the check, or one that says so itself. A
    /// decline never does. The answer sent for the press says the same
    /// ([`AnswerRequest::presence`]).
    pub fn runs_check(&self, option: &Choice) -> bool {
        !self.is_grant()
            && option.effect == "grant"
            && (self.require_presence == Some(true) || option.check)
    }

    /// Whether `option` allows what the card asks for. A settings card calls
    /// its Approve a plain choice, not a grant.
    pub fn allows(&self, option: &Choice) -> bool {
        option.effect == "grant"
            || (self.kind == crate::settings_card_approval::KIND
                && option.effect == "choose"
                && option.id == crate::settings_card_approval::APPROVE)
    }

    /// Whether `card`'s kind and every option's effect are ones Approvals
    /// files and this app knows. A card outside that (an older card of a kind
    /// retired since, or an option effect added after this app) is shown with
    /// its own words but can only be declined here.
    pub fn known_kind_and_effects(&self) -> bool {
        CARD_KINDS.contains(&self.kind.as_str())
            && self
                .options
                .iter()
                .all(|option| OPTION_EFFECTS.contains(&option.effect.as_str()))
    }

    /// Whether `card` is of a kind and has only option effects this app knows,
    /// and this app understands all the inputs needed by a grant. This does
    /// not mean text has been entered; the answer builder checks that.
    pub fn can_grant(&self) -> bool {
        // A bot permission needs its own review of the record and a signed
        // answer. A generic choice cannot express that approval, and a
        // fleet card's Allow has its own checked route.
        !self.is_grant()
            && self.known_kind_and_effects()
            && self.fleet.is_none()
            && !self.unreadable_spend()
            && !matches!(self.vault, Some(Err(_)))
            && !matches!(self.transient_preview, Some(Err(_)))
            && !matches!(self.picks, Some(Err(_)))
            && !matches!(self.lasting, Some(Err(_)))
            && self
                .sandbox_escape
                .as_ref()
                .is_none_or(|escape| escape.faithful())
            && (self.inputs.is_empty()
                || (self.kind == "consent"
                    && self.inputs.len() == 1
                    && matches!(&self.inputs[0], Input::SealedText(spec) if spec.supported())))
    }

    fn answer_option(&self, choice: &str) -> Option<&Choice> {
        let mut choices = self.options.iter().filter(|option| option.id == choice);
        let option = choices.next()?;
        match &self.transient_preview {
            Some(Err(_)) if option.effect != "decline" => None,
            Some(_) if choices.next().is_some() => None,
            _ => Some(option),
        }
    }

    pub fn unreadable_spend(&self) -> bool {
        self.spend_scope
            .as_ref()
            .is_some_and(|scope| scope.kind == Spending::Unreadable)
    }
}

fn grant_text(review: Option<&GrantReview>) -> (&str, Option<&'static str>) {
    if let Some(review) = review {
        (
            review.question(),
            crate::module_names::plain(review.issuer()),
        )
    } else {
        ("This permission can’t be verified", None)
    }
}

fn inputs(value: &Value) -> Vec<Input> {
    match value.get("inputs") {
        // Cards predating text inputs have no such member.
        None => Vec::new(),
        Some(Value::Array(inputs)) => inputs
            .iter()
            .map(
                |input| match serde_json::from_value::<InputSpec>(input.clone()) {
                    Ok(spec) if spec.supported() => Input::SealedText(spec),
                    _ => Input::Unsupported,
                },
            )
            .collect(),
        // A present but unreadable definition must not become a grant with
        // no input. Keep the card so the person can still decline it.
        Some(_) => vec![Input::Unsupported],
    }
}

/// What changed since the version the person approved, as the requester
/// compared them. All of it is the producer's plain text, drawn as given.
#[derive(Clone, Debug, PartialEq)]
pub struct Comparison {
    /// What it is compared with, such as "version 2, which you approved".
    pub against: String,
    /// The author's note on the change, drawn before the rows.
    pub note: Option<String>,
    pub rows: Vec<Compared>,
}

/// One row of a [`Comparison`].
#[derive(Clone, Debug, PartialEq)]
pub struct Compared {
    pub label: String,
    pub change: Change,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// The old value, struck through, when there is one, then the new.
    Changed {
        before: Option<String>,
        after: String,
    },
    Added(String),
    Removed(String),
    /// A kind of change this app doesn't know, drawn as a plain row with
    /// whichever values it has.
    Other {
        before: Option<String>,
        after: Option<String>,
    },
}

/// The comparison under `comparison`, keeping each row that keeps
/// Cingulate's rules for its kind of change and leaving out the rest.
fn comparison(value: &Value) -> Option<Comparison> {
    let comparison = value.get("comparison")?;
    let rows = comparison
        .get("rows")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let (before, after) = (text(row, "before"), text(row, "after"));
            let change = match (text(row, "change")?.as_str(), before, after) {
                ("changed", before, Some(after)) => Change::Changed { before, after },
                ("added", None, Some(after)) => Change::Added(after),
                ("removed", Some(before), None) => Change::Removed(before),
                ("changed" | "added" | "removed", _, _) | (_, None, None) => return None,
                (_, before, after) => Change::Other { before, after },
            };
            Some(Compared {
                label: text(row, "label")?,
                change,
            })
        })
        .collect();
    Some(Comparison {
        against: text(comparison, "against")?,
        note: text(comparison, "note"),
        rows,
    })
}

/// Text a flow or package's author wrote for its card, under the label
/// Prefrontal gives it. Plain text that may hold line breaks, never Markdown:
/// it is shown as written.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthorText {
    pub label: String,
    pub text: String,
}

/// What an action will send, under the label its producer gives it, such as
/// "Will send". Plain text drawn as given.
#[derive(Clone, Debug, PartialEq)]
pub struct Preview {
    pub label: String,
    pub text: String,
}

/// The card's preview, when it has both a label and some text: the phone
/// leaves out a preview missing either, and so does this app.
fn preview(value: &Value) -> Option<Preview> {
    let preview = value.get("preview")?;
    Some(Preview {
        label: text(preview, "label")?,
        text: text(preview, "text")?,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    /// Some cards expose code without identifying the language.
    pub language: Option<String>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DryRun {
    Text(String),
    Structured {
        summary: String,
        would: Vec<String>,
        problems: Vec<String>,
    },
}

fn source(value: &Value) -> Option<Source> {
    let source = value.get("source")?;
    Some(Source {
        language: match source.get("language") {
            None => None,
            Some(_) => Some(text(source, "language")?),
        },
        text: text(source, "text")?,
    })
}

fn dry_run(value: &Value) -> Option<DryRun> {
    let run = value.get("dryRunText")?;
    if let Some(words) = run.as_str() {
        return (!words.is_empty()).then(|| DryRun::Text(words.to_owned()));
    }
    let lines = |key| {
        run.get(key)?
            .as_array()?
            .iter()
            .map(|line| line.as_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>()
    };
    Some(DryRun::Structured {
        summary: text(run, "summary")?,
        would: lines("would")?,
        problems: lines("problems")?,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub id: String,
    pub label: String,
    /// "grant", "decline" or "choose".
    pub effect: String,
    pub detail: Option<String>,
    /// A dangerous choice, shown apart and never as the main one.
    pub danger: bool,
    /// Pressing it runs this computer's own check, whatever the card's other
    /// choices do: it saves something that lasts.
    pub check: bool,
}

fn text(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Who a card is from when Cingulate gives no name: a module principal
/// ("reserved:‹module›") becomes that module's plain name, and any other
/// label is kept as it is.
fn requester_name(label: &str) -> String {
    match label.strip_prefix("reserved:") {
        Some(module) => crate::module_names::label(module).to_string(),
        None => label.to_string(),
    }
}

/// The author's text under `key`, when it has both a label and some text.
fn author_text(value: &Value, key: &str) -> Option<AuthorText> {
    let said = value.get(key)?;
    Some(AuthorText {
        label: text(said, "label")?,
        text: text(said, "text")?,
    })
}

/// A decoded `consent.get` reply, such as a sample.
/// Only [`card_from_bytes`] can verify a permission card's original JSON.
pub fn card(value: &Value) -> Result<Card, String> {
    card_value(if GrantReview::has_marker(value) {
        value
    } else {
        value.get("result").unwrap_or(value)
    })
}

fn card_value(value: &Value) -> Result<Card, String> {
    if GrantReview::has_marker(value) {
        let id = text(value, "elicitationId").filter(|id| !id.trim().is_empty());
        let state = text(value, "state");
        let round = match value.get("round") {
            None => Some(0),
            Some(round) => round
                .as_u64()
                .filter(|round| *round <= super::sealed::MAX_ROUND),
        };
        let frame = GrantFrame::unverified(None, CarrierEvidence::from_outer(value));
        let mut card = GrantIdentity::new(id, state, round)?.into_card(frame, false);
        card.replaces = replaced::replaces(value, &card.id);
        return Ok(card);
    }
    ordinary_card(value, true)
}

fn ordinary_card(value: &Value, report_warnings: bool) -> Result<Card, String> {
    let id = text(value, "elicitationId").ok_or("a card without its id")?;
    let kind = text(value, "kind").unwrap_or_default();
    let no_answer = value
        .get("noAnswer")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let raw_options = value
        .get("options")
        .and_then(Value::as_array)
        .ok_or(format!("card {id}: no options"))?;
    let transient_preview = transient_preview::marker(value, raw_options);
    let lasting = crate::permission_sign::answer::read(value);
    let special_decline_only =
        kind != "consent" && (matches!(transient_preview, Some(Err(_))) || lasting.is_some());
    // An answer only names the id, not its effect. Find collisions in the raw
    // options so a row without a label cannot leave an ambiguous id usable.
    let ambiguous_ids = if transient_preview.is_some() || lasting.is_some() {
        let mut seen = BTreeSet::new();
        raw_options
            .iter()
            .filter_map(|option| option.get("id").and_then(Value::as_str))
            .filter(|&id| !seen.insert(id))
            .collect()
    } else {
        BTreeSet::new()
    };
    let options = raw_options
        .iter()
        .filter_map(|option| {
            let id = text(option, "id")?;
            if ambiguous_ids.contains(id.as_str()) {
                return None;
            }
            let effect = text(option, "effect").unwrap_or_default();
            // Special cards have grant builders of their own; do not offer
            // them a grant to build when the temporary preview is invalid.
            if special_decline_only && effect != "decline" {
                return None;
            }
            if kind == crate::vault_access_view::KIND {
                let label = match (id.as_str(), effect.as_str()) {
                    ("allow", "grant") => crate::vault_access_view::APPROVE,
                    ("decline", "decline") => crate::vault_access_view::DECLINE,
                    _ => return None,
                };
                return Some(Choice {
                    id,
                    label: label.into(),
                    effect,
                    detail: None,
                    danger: false,
                    check: false,
                });
            }
            Some(Choice {
                id,
                label: text(option, "label")?,
                effect,
                detail: text(option, "detail"),
                danger: option.get("group").and_then(Value::as_str) == Some("danger"),
                check: option.get("require_presence") == Some(&Value::Bool(true)),
            })
        })
        .collect();
    let subject = value.get("subject").cloned().unwrap_or(Value::Null);
    let facts = value
        .get("facts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|fact| {
            Some((
                text(fact, "label")?,
                text(fact, "value").unwrap_or_default(),
            ))
        })
        .collect();
    let settings = settings_plan(value);
    let setting_words = settings.as_deref().map_or_else(Vec::new, |changes| {
        crate::settings_card_approval::read_words(value, changes)
    });
    if report_warnings && kind == crate::vault_access_view::KIND && no_answer.is_some() {
        log_line!("approval card {id} ({kind}): no-answer text is not shown for vault access");
    }
    Ok(Card {
        // A permission card carries no title of its own.
        title: text(value, "title").unwrap_or_else(|| "Allow this?".to_string()),
        prompt: text(value, "prompt").unwrap_or_default(),
        // Connected Devices files settings cards on behalf of the computer.
        // Its principal still identifies the filer for the approval check.
        requester: if kind == crate::settings_card_approval::KIND
            && value["requesterLabel"] == crate::settings_card_approval::FILER
        {
            text(value, "requesterName")
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| "Settings".into())
        } else {
            text(value, "requesterLabel")
                .as_deref()
                .and_then(|label| label.strip_prefix("reserved:"))
                .and_then(crate::module_names::plain)
                .map(str::to_owned)
                .or_else(|| text(value, "requesterName"))
                .or_else(|| text(value, "requesterLabel").map(|label| requester_name(&label)))
                .unwrap_or_default()
        },
        agent: text(&subject, "headAgentId").or_else(|| text(&subject, "agentId")),
        author_agent: flow_author_agent(value),
        subject: text(&subject, "label"),
        // A card from the Alfonso itself need not set viaWorker.
        via_worker: subject.get("viaWorker").and_then(Value::as_bool) == Some(true),
        worker_title: text(&subject, "workerTitle"),
        target: value.get("target").and_then(|target| text(target, "label")),
        // A target can have a label without a recognised kind.
        target_kind: value.get("target").and_then(|target| text(target, "kind")),
        target_id: value.get("target").and_then(|target| text(target, "id")),
        apple_mail_send: kind == "consent"
            && value["requesterLabel"] == "reserved:cerebellum"
            && value["scope"]["operation"] == "mail.send"
            && value["target"]["kind"] == "app",
        options,
        default: text(value, "default"),
        no_answer,
        expires_at: value.get("expiresAtMs").and_then(Value::as_i64),
        high_priority: value["urgency"] == "high",
        created_at: value
            .get("createdAtMs")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        facts,
        explanation: author_text(value, "explanation"),
        preview: preview(value),
        changes: author_text(value, "changes"),
        warnings: value
            .get("warnings")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|warning| warning.as_str().filter(|w| !w.is_empty()))
            .map(str::to_string)
            .collect(),
        comparison: comparison(value),
        capabilities: value
            .get("capabilities")
            .and_then(|capabilities| capabilities.get("rows"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|row| Some((text(row, "label")?, text(row, "value")?)))
            .collect(),
        source: source(value),
        dry_run: dry_run(value),
        state: text(value, "state").ok_or(format!("card {id}: no state"))?,
        inputs: inputs(value),
        vault: super::vault_cards::vault_card(value),
        round: match value.get("round") {
            // Cards without revisions omit the first round.
            None => 0,
            Some(round) => round
                .as_u64()
                .filter(|round| *round <= super::sealed::MAX_ROUND)
                .ok_or(format!("card {id}: invalid round"))?,
        },
        // Pending cards and older cards omit this read-back-only flag.
        input_supplied: value
            .get("input_supplied")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        sandbox_escape: if kind == sandbox_escape::KIND {
            Some(Box::new(sandbox_escape::SandboxEscape::read(value)?))
        } else {
            None
        },
        require_presence: value.get("requirePresence").and_then(Value::as_bool),
        every_computer: value.get("appliesTo").and_then(Value::as_str) == Some("every_computer"),
        picks: super::card_picks::card_picks(value),
        steps: text(value, "steps"),
        settings,
        setting_words,
        plan: crate::settings_card_approval::Plan::read(value),
        spend_scope: spend_scope(value),
        fleet: crate::fleet_secret_card::Filing::read(value),
        transient_preview,
        sign_in: (kind == "consent")
            .then(|| sign_in::read(value, &id, report_warnings))
            .flatten()
            .map(Box::new),
        access_added: value["state"] == "withdrawn" && value["withdrawnReason"] == "access_added",
        grant: None,
        replaces: replaced::replaces(value, &id),
        flow_key_review: None,
        automation: None,
        choices: None,
        lasting,
        flow_features: (kind == "flow_install")
            .then(|| flow_install_features(value))
            .flatten(),
        kind,
        id,
    })
}

fn flow_author_agent(value: &Value) -> Option<String> {
    if value.get("kind").and_then(Value::as_str) != Some("flow_install") {
        return None;
    }
    let author = value.get("flowInstall")?.get("author")?;
    if !author.is_object() {
        return None;
    }
    text(author, "agent_id").filter(|id| !id.trim().is_empty())
}

/// Other modules can use the same fields for unrelated purposes. Identify
/// a spending request by the module's principal and the kind of target,
/// not its display name, before naming the Alfonso on the card.
fn spend_scope(value: &Value) -> Option<SpendScope> {
    if value["requesterLabel"] != "reserved:astrocyte"
        || value["target"]["kind"] != "spend"
        || value["kind"] != "consent"
    {
        return None;
    }
    let scope = value.get("scope")?;
    let agent_id = text(scope, "agent_id");
    let project_id = text(scope, "project_id");
    let credential_id = text(scope, "credential_id");
    let kind = match scope.get("spend_kind") {
        Some(kind) if kind == "media" => media::read(scope)
            .map(|request| Spending::Media(Box::new(request)))
            .unwrap_or(Spending::Unreadable),
        // The first limit recordings predate spend_kind. They still name
        // the limit; the absence of a media request alone isn't a limit.
        tag if tag.is_none_or(|tag| tag == "limit") && scope.get("media").is_none() => {
            Spending::Limit(text(scope, "limit")?)
        }
        _ => Spending::Unreadable,
    };
    Some(SpendScope {
        kind,
        agent_id,
        project_id,
        credential_id,
    })
}

/// The settings a settings plan card changes (`configPlan.changes`), each
/// with its value before and after as plain JSON, where null is a setting
/// that isn't set. None when the card has no plan or a change can't be
/// read: the card then shows its question alone.
fn settings_plan(value: &Value) -> Option<Vec<super::settings::ChangedField>> {
    let changes = value.get("configPlan")?.get("changes")?.as_array()?;
    let set = |change: &Value, key: &str| change.get(key).filter(|value| !value.is_null()).cloned();
    changes
        .iter()
        .map(|change| {
            Some(super::settings::ChangedField {
                module_id: text(change, "module_id")?,
                project_id: text(change, "project_id"),
                path: text(change, "path")?,
                old: set(change, "old"),
                new: set(change, "new"),
                old_source: text(change, "old_source"),
                new_source: text(change, "new_source"),
                apply: text(change, "apply").unwrap_or_default(),
                reasons: Vec::new(),
            })
        })
        .collect()
}

// Borrow each member separately so one bad card cannot spoil its siblings.
// A duplicate cannot choose the card's identity or its grant object.
struct RawFields<'a>(Vec<(String, &'a RawValue)>);

impl<'de> serde::Deserialize<'de> for RawFields<'de> {
    fn deserialize<D: de::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Fields;

        impl<'de> Visitor<'de> for Fields {
            type Value = RawFields<'de>;

            fn expecting(&self, fmt: &mut std::fmt::Formatter) -> std::fmt::Result {
                fmt.write_str("a JSON object")
            }

            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
                let mut fields = Vec::new();
                while let Some(field) = map.next_entry()? {
                    fields.push(field);
                }
                Ok(RawFields(fields))
            }
        }

        deserializer.deserialize_map(Fields)
    }
}

impl<'a> RawFields<'a> {
    // The carrier holds records which must be checked one at a time, so that
    // an unreadable record does not hide the rest of a list.
    fn check_unique_except(&self, carrier: &str) -> Result<(), &'static str> {
        let mut keys = BTreeSet::new();
        for (key, raw) in &self.0 {
            if !keys.insert(key)
                || (key != carrier && serde_json::from_str::<UniqueJson>(raw.get()).is_err())
            {
                return Err("a duplicate or unreadable reply field");
            }
        }
        Ok(())
    }

    fn get(&self, key: &str) -> Result<Option<&'a RawValue>, &'static str> {
        let mut matches = self.0.iter().filter(|(name, _)| name == key);
        let first = matches.next().map(|(_, raw)| *raw);
        if matches.next().is_some() {
            return Err("a duplicate card field");
        }
        Ok(first)
    }

    fn read<T: serde::Deserialize<'a>>(&self, key: &str) -> Result<Option<T>, &'static str> {
        self.get(key)?
            .map(|raw| serde_json::from_str(raw.get()).map_err(|_| "an unreadable card field"))
            .transpose()
    }

    fn has_grant_marker(&self) -> bool {
        self.0.iter().any(|(key, _)| key == "grant") || self.has_kind("grant")
    }

    fn has_kind(&self, expected: &str) -> bool {
        self.0.iter().any(|(key, raw)| {
            key == "kind"
                && serde_json::from_str::<String>(raw.get()).is_ok_and(|kind| kind == expected)
        })
    }
}

// Value's map decoder keeps the last value for a repeated key. Check at every
// depth before handing the card to the checker, including inside the rendering.
pub(crate) struct UniqueJson(pub(crate) Value);

impl<'de> serde::Deserialize<'de> for UniqueJson {
    fn deserialize<D: de::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Json;

        impl<'de> Visitor<'de> for Json {
            type Value = UniqueJson;

            fn expecting(&self, fmt: &mut std::fmt::Formatter) -> std::fmt::Result {
                fmt.write_str("JSON without duplicate keys")
            }

            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
                let mut fields = serde_json::Map::new();
                while let Some(key) = map.next_key::<String>()? {
                    if fields.contains_key(&key) {
                        return Err(de::Error::custom("a duplicate card field"));
                    }
                    fields.insert(key, map.next_value::<UniqueJson>()?.0);
                }
                Ok(UniqueJson(Value::Object(fields)))
            }

            fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Self::Value, S::Error> {
                let mut values = Vec::new();
                while let Some(UniqueJson(value)) = seq.next_element()? {
                    values.push(value);
                }
                Ok(UniqueJson(Value::Array(values)))
            }

            fn visit_bool<E: de::Error>(self, value: bool) -> Result<Self::Value, E> {
                Ok(UniqueJson(value.into()))
            }

            fn visit_i64<E: de::Error>(self, value: i64) -> Result<Self::Value, E> {
                Ok(UniqueJson(value.into()))
            }

            fn visit_u64<E: de::Error>(self, value: u64) -> Result<Self::Value, E> {
                Ok(UniqueJson(value.into()))
            }

            fn visit_f64<E: de::Error>(self, value: f64) -> Result<Self::Value, E> {
                Ok(UniqueJson(value.into()))
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
                Ok(UniqueJson(value.into()))
            }

            fn visit_string<E: de::Error>(self, value: String) -> Result<Self::Value, E> {
                Ok(UniqueJson(value.into()))
            }

            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(UniqueJson(Value::Null))
            }
        }

        deserializer.deserialize_any(Json)
    }
}

#[derive(Clone, PartialEq, Eq)]
struct GrantIdentity {
    id: String,
    state: String,
    round: u64,
}

impl GrantIdentity {
    fn new(id: Option<String>, state: Option<String>, round: Option<u64>) -> Result<Self, String> {
        Ok(Self {
            id: id
                .filter(|id| !id.trim().is_empty())
                .ok_or("a card without its id")?,
            state: state
                .filter(|state| {
                    matches!(
                        state.as_str(),
                        "pending" | "answered" | "expired" | "withdrawn"
                    )
                })
                .ok_or("a card without a usable state")?,
            round: round
                .filter(|round| *round <= super::sealed::MAX_ROUND)
                .ok_or("a card without a usable round")?,
        })
    }

    fn read(fields: &RawFields<'_>) -> Result<Self, String> {
        let round = match fields.get("round")? {
            // The producer omits round only on the initial filing.
            None => Some(0),
            Some(raw) => serde_json::from_str(raw.get()).ok(),
        };
        Self::new(fields.read("elicitationId")?, fields.read("state")?, round)
    }

    fn into_card(self, frame: GrantFrame, high_priority: bool) -> Card {
        let review = frame.review().map(Arc::as_ref);
        let (title, requester) = grant_text(review);
        Card {
            id: self.id,
            kind: "grant".into(),
            state: self.state,
            round: self.round,
            title: title.into(),
            requester: requester.unwrap_or_default().into(),
            expires_at: review.map(GrantReview::expires_at_ms),
            created_at: review.map_or(0, GrantReview::issued_at_ms),
            high_priority: review.is_some() && high_priority,
            prompt: String::new(),
            agent: None,
            author_agent: None,
            subject: None,
            via_worker: false,
            worker_title: None,
            target: None,
            target_kind: None,
            target_id: None,
            apple_mail_send: false,
            options: Vec::new(),
            default: None,
            no_answer: None,
            facts: Vec::new(),
            explanation: None,
            preview: None,
            changes: None,
            warnings: Vec::new(),
            comparison: None,
            capabilities: Vec::new(),
            source: None,
            dry_run: None,
            inputs: Vec::new(),
            input_supplied: false,
            vault: None,
            sandbox_escape: None,
            require_presence: None,
            every_computer: false,
            picks: None,
            steps: None,
            settings: None,
            setting_words: Vec::new(),
            spend_scope: None,
            fleet: None,
            // A permission is answered from its own review, never from an
            // opened temporary preview.
            transient_preview: None,
            sign_in: None,
            access_added: false,
            grant: Some(Arc::new(frame)),
            replaces: Vec::new(),
            flow_key_review: None,
            automation: None,
            flow_features: None,
            choices: None,
            lasting: None,
            plan: None,
        }
    }
}

/// The permission card `outer`, framed as `frame`, as the request for a
/// secret it stands for; none for a card that doesn't offer a choice of
/// records, or not one this app read in full.
///
/// The person must see the very card they get when the vault files the request
/// as a secret-use card, everywhere it shows, so it is read as one: with that
/// card's words, its two actions, and the Fonso the records name. What it
/// offers, and what an answer signs, come only from the checked records and
/// the vault's statement.
fn choice_card(outer: &Value, frame: &GrantFrame) -> Option<Card> {
    use crate::fleet_secret_card::{ALLOW, Action, DECLINE, Filing};
    let asks = frame.choices()?.asks();
    let agent = asks.item.decoded.agent_id.as_deref()?;
    let holder = &outer["grant"][crate::grant_review::ALTERNATIVES][0]["card"]["rows"][0]["holder"];
    let mut served = serde_json::Map::new();
    for member in [
        "elicitationId",
        "state",
        "round",
        "createdAtMs",
        "expiresAtMs",
        "urgency",
        "requesterLabel",
        "requesterName",
        "default",
        "noAnswer",
        "appliesTo",
        "requirePresence",
        "replaces",
    ] {
        if let Some(value) = outer.get(member) {
            served.insert(member.to_owned(), value.clone());
        }
    }
    let mut served = Value::Object(served);
    served["kind"] = grant_frame::CHOICE_KIND.into();
    served["title"] = "Secret use approval".into();
    served["prompt"] = "Review the vault's requested access.".into();
    served["target"] = serde_json::json!({"kind": "secret_use", "label": "Vault access"});
    served["options"] = serde_json::json!([
        {"id": Action::Allow.id(), "label": ALLOW, "effect": "grant"},
        {"id": Action::Decline.id(), "label": DECLINE, "effect": "decline"},
    ]);
    served["subject"] = serde_json::json!({
        "agentId": agent,
        "headAgentId": agent,
        "label": holder["name"],
    });
    let mut card = ordinary_card(&served, false).ok()?;
    card.vault = Some(Ok(super::vault_cards::VaultCard::FleetSecretUse(Box::new(
        asks.clone(),
    ))));
    card.fleet = Filing::read(outer);
    Some(card)
}

fn card_record(
    raw: &RawValue,
    fields: &RawFields<'_>,
    report_warnings: bool,
) -> Result<Card, String> {
    let value = serde_json::from_str::<UniqueJson>(raw.get()).map(|value| value.0);
    if fields.has_grant_marker() {
        if fields.has_kind("flow_install") {
            return Err("an unreadable card".into());
        }
        let identity = GrantIdentity::read(fields)?;
        let outer = value.ok();
        let frame = GrantFrame::from_wire(raw, fields, &identity, outer.as_ref());
        if let Some(mut card) = outer.as_ref().and_then(|outer| choice_card(outer, &frame)) {
            card.choices = Some(Arc::new(frame));
            return Ok(card);
        }
        let replaces = outer
            .as_ref()
            .map(|outer| replaced::replaces(outer, &identity.id))
            .unwrap_or_default();
        let mut card = identity.into_card(frame, outer.is_some_and(|v| v["urgency"] == "high"));
        card.replaces = replaces;
        return Ok(card);
    }
    let decoded = value
        .map_err(|_| "an unreadable card".to_owned())
        .and_then(|value| {
            let mut card = ordinary_card(&value, report_warnings)?;
            card.flow_key_review = FlowKeyReview::read(&value, &card);
            card.automation = GrantFrame::automation(raw, fields, &value, &card).map(Arc::new);
            Ok(card)
        });
    if decoded.is_err()
        && !fields.has_kind("flow_install")
        && !fields.0.iter().any(|(key, _)| key == "flowInstall")
        && let Ok(identity) = GrantIdentity::read(fields)
        && identity.state == "pending"
    {
        // A malformed replacement must not leave the old permission review open.
        let frame =
            GrantFrame::unverified(Some(fingerprint(raw, fields)), CarrierEvidence::default());
        return Ok(identity.into_card(frame, false));
    }
    decoded
}

pub(crate) fn read_record(raw: &RawValue) -> Result<Card, String> {
    read_record_with_fields(raw, true)?.card
}

struct DecodedRecord<'a> {
    fields: RawFields<'a>,
    card: Result<Card, String>,
}

fn read_record_with_fields(
    raw: &RawValue,
    report_warnings: bool,
) -> Result<DecodedRecord<'_>, String> {
    let fields = serde_json::from_str(raw.get()).map_err(|_| "an unreadable card".to_owned())?;
    let card = card_record(raw, &fields, report_warnings);
    Ok(DecodedRecord { fields, card })
}

/// Reads the bare or wrapped `consent.get` reply without losing duplicate keys.
pub fn card_from_bytes(bytes: &[u8]) -> Result<Card, String> {
    let unreadable = || "Couldn't read the card again.".to_owned();
    let raw: &RawValue = serde_json::from_slice(bytes).map_err(|_| unreadable())?;
    let fields: RawFields<'_> = serde_json::from_str(raw.get()).map_err(|_| unreadable())?;
    if !fields.has_grant_marker()
        && let Some(result) = fields.get("result").map_err(|_| unreadable())?
    {
        fields
            .check_unique_except("result")
            .map_err(|_| unreadable())?;
        return read_record(result);
    }
    card_record(raw, &fields, true)
}

/// What one watch item says.
#[derive(Debug, PartialEq)]
pub enum Item {
    Reread,
    Changed {
        card: Box<Card>,
        cursor: Value,
        authoritative: bool,
        /// The computer's clock when it built the item.
        served_at: Option<i64>,
    },
    Removed {
        id: String,
        cursor: Value,
    },
    /// There is nothing to apply, but replaying the unusable item cannot help.
    Skipped {
        cursor: Value,
        id: Option<String>,
    },
    /// An item this app does not know, which it passes over.
    Other,
    UnreadableType,
}

pub fn item(bytes: &[u8]) -> Result<Item, String> {
    let fields: RawFields<'_> =
        serde_json::from_slice(bytes).map_err(|_| "an unreadable watch item".to_owned())?;
    if fields.check_unique_except("card").is_err() {
        return Ok(Item::UnreadableType);
    }
    let cursor = || {
        fields
            .read::<UniqueJson>("cursor")
            .ok()
            .flatten()
            .map_or(Value::Null, |v| v.0)
    };
    let Ok(Some(kind)) = fields.read::<String>("type") else {
        return Ok(Item::UnreadableType);
    };
    Ok(match kind.as_str() {
        "reread" => Item::Reread,
        "changed" => match fields
            .get("card")
            .ok()
            .flatten()
            .map(|raw| read_row(raw, true))
        {
            Some((Ok(card), fact)) => Item::Changed {
                card: Box::new(card),
                cursor: cursor(),
                served_at: fact.as_ref().and_then(|fact| fact.served_at),
                authoritative: fact.is_some_and(|fact| fact.authoritative()),
            },
            skipped => Item::Skipped {
                cursor: cursor(),
                id: skipped.and_then(|(_, fact)| fact.map(|fact| fact.id)),
            },
        },
        "removed" => match fields
            .read::<String>("elicitation_id")
            .ok()
            .flatten()
            .filter(|id| !id.trim().is_empty())
        {
            Some(id) => Item::Removed {
                id,
                cursor: cursor(),
            },
            None => Item::Skipped {
                cursor: cursor(),
                id: None,
            },
        },
        _ => Item::Other,
    })
}

impl Item {
    /// The computer's clock when it built the item, on a change that tells it.
    fn served_at(&self) -> Option<i64> {
        match self {
            Self::Changed { served_at, .. } => *served_at,
            _ => None,
        }
    }

    fn advance(self, cursor: &mut Option<Value>) -> Option<WatchEvent> {
        let (at, update) = match self {
            Self::Changed {
                card,
                cursor,
                authoritative,
                served_at: _,
            } => (
                cursor,
                WatchEvent::Changed {
                    card,
                    authoritative,
                },
            ),
            Self::Removed { id, cursor } => (cursor, WatchEvent::Removed(id)),
            Self::Skipped { cursor, id } => (cursor, WatchEvent::Retire(id)),
            Self::UnreadableType => return Some(WatchEvent::Retire(None)),
            Self::Other | Self::Reread => return None,
        };
        if !at.is_null() {
            *cursor = Some(at);
        }
        Some(update)
    }
}

/// A page of `consent.list_pending`: its cards, the continuation that
/// reads the next page, if any, and a line for each card this app could not
/// read.
pub type Page = (Vec<Card>, Option<Value>, Vec<String>);

/// Decodes a bare or wrapped `consent.list_pending` reply body.
/// Returns the cards it could read in page order, the continuation if present,
/// and one diagnostic line for each card it could not read.
pub fn page(body: &[u8]) -> Result<Page, String> {
    let mut list = ListEvidence::default();
    let mut unreadable = Vec::new();
    let next = list.fold_page(body, ListPageMode::Display, |line| unreadable.push(line))?;
    Ok((list.cards, next, unreadable))
}

fn list_continuation(fields: &RawFields<'_>) -> Result<Option<Value>, String> {
    Ok(fields
        .read::<UniqueJson>("continuation")?
        .map(|v| v.0)
        .filter(|c| !c.is_null()))
}

/* --------------------------------------------------------------- follow */

/// The cards waiting on the person, as last heard: this computer's, and
/// each paired computer's own, held together. Each card belongs to the
/// computer whose list holds it, and its answer goes there.
#[derive(Default)]
pub struct Approvals {
    /// Pending cards by id, from every computer's list.
    pub cards: BTreeMap<String, Card>,
    /// This computer's list has been read in full, so an empty list is
    /// known to be empty.
    pub read: bool,
    /// Why this computer's watch or last read failed; the cards held stay.
    pub failed: Option<String>,
    /// Watch arrival stamps for pending cards; an unrelated change must not
    /// invalidate a reread of the card being answered.
    pub observed: BTreeMap<String, u64>,
    pub observation: u64,
    /// The paired computer, by fingerprint, whose list holds each of its
    /// cards, by card id. A card not named here is this computer's.
    there: BTreeMap<String, String>,
    /// Each paired computer's list, by fingerprint. A computer's cards stay
    /// while its link is down or its watch fails, and go when it is no
    /// longer paired ([`Self::keep_computers`]).
    elsewhere: BTreeMap<String, Listed>,
    grant_observations: observation::GrantObservations,
    /// For each fleet or Settings card, the list that served it as something an answer
    /// may act on (none for this computer's) and that list's generation
    /// then: the epoch of the connection to this computer's daemon, or the
    /// paired computer's link binding. Only a watch delivery over the
    /// list's current generation, holding the card once, serves one. A
    /// card its watch lost since, or listed twice, has none: it stays
    /// shown, and no answer acts on it. Each standing also has its own
    /// number from [`Self::fleet_observations`], new each time a card is
    /// served again after it lost its standing.
    fleet_served: BTreeMap<String, (Option<String>, u64, u64)>,
    /// For each fleet card a paired computer's watch serves, what that
    /// delivery captured for a signed Allow ([`paired::Served`]): the
    /// filing, the exact link it came over and its own observation, with
    /// the number of the standing it was captured under. It counts only
    /// while that standing holds ([`Self::fleet_paired_served`]).
    fleet_paired: BTreeMap<String, (u64, paired::Served)>,
    /// For each card in [`Self::fleet_paired`], the receipt mark of the
    /// latest watch delivery that covered it with that capture
    /// ([`WatchDelivery::received`]).
    fleet_paired_seen: BTreeMap<String, u64>,
    /// The link each paired computer's last watch delivery came over. A
    /// delivery over any other link, at any binding number, ends the
    /// standing of every fleet card that computer's list held before.
    fleet_paired_links: BTreeMap<String, crate::approval_registration::ConnectionIdentity>,
    /// Raised for each new standing and each new capture, so neither is
    /// ever taken for an earlier one, even when its card and link look the
    /// same.
    fleet_observations: u64,
    /// How far this computer's clock is ahead of each paired computer's, by
    /// fingerprint, once that computer told its own over its present link.
    clocks: BTreeMap<String, served_time::Clock>,
    /// The held cards whose latest delivery said that one signature over all
    /// they ask is taken where they were filed. Services can be updated while
    /// a card is open, so this can change while the card stays the same.
    takes_list: BTreeSet<String>,
    /// The cards that left their list because the person gave the access they
    /// asked for, so a dialog still open on one can say so.
    access_added: BTreeSet<String>,
    /// The settings cards without an end that left their list although nobody
    /// answered them, so a dialog still open on one can say what comes next.
    ended_unanswered: BTreeSet<String>,
    /// The cards last held that their requester withdrew.
    withdrawn: replaced::Withdrawn,
}

/// The id of `card` and what its delivery said of a list of signatures.
fn takes_list_of(card: &Card) -> (String, bool) {
    (card.id.clone(), card.served_takes_list())
}

/// What is known of one paired computer's list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Listed {
    /// The list has been read in full.
    pub read: bool,
    /// Why its watch or last read failed, in the words a failed read of
    /// this computer's list uses.
    pub failed: Option<String>,
}

impl Approvals {
    /// Applies an update from the current watch or a full read straight to
    /// the list. A full read is logged so the watch is seen to recover after a
    /// failure. Reports changes to cards and read status
    /// only. The observation count still advances on an equal read: after
    /// an answer whose reply was lost, the open dialog waits for a newer
    /// observation of its card, and a card still listed in one tells it that
    /// the answer was not taken.
    pub fn apply(&mut self, update: Update) -> bool {
        self.apply_on(None, update)
    }

    /// Applies an update from paired computer `computer`'s current watch or
    /// full read straight to its list.
    pub fn apply_there(&mut self, computer: &str, update: Update) -> bool {
        self.apply_on(Some(computer), update)
    }

    /// An ordinary answer's reread can replace the waiting card it checked,
    /// but cannot move it between computers, bring it back after it left the
    /// list, or replace a permission review that now occupies the same id.
    pub fn refresh(&mut self, computer: Option<&str>, card: Box<Card>) -> bool {
        self.held_on(&card.id, computer)
            && !self.cards[&card.id].answers_by_review()
            && self.apply_on(computer, Update::Changed(card))
    }

    /// The paired computer whose list holds card `id`, by fingerprint: none
    /// for this computer's cards and for a card no list holds.
    pub fn computer_of(&self, id: &str) -> Option<&str> {
        self.there.get(id).map(String::as_str)
    }

    /// The generation of its list over which fleet card `id` was last
    /// served as something an answer may act on, while the list that
    /// served it still holds it: none for a card no watch delivery served
    /// so, or one its watch lost since ([`Self::apply_watch_delivery_at`]).
    pub fn fleet_served(&self, id: &str) -> Option<u64> {
        self.cards.get(id)?.fleet.as_ref()?;
        let (feed, generation, _) = self.fleet_served.get(id)?;
        self.held_on(id, feed.as_deref()).then_some(*generation)
    }

    /// A retained card on screen is not proof that the current link served
    /// it. A lost watch, a duplicate id or a replaced link ends that proof.
    pub(crate) fn settings_served(
        &self,
        id: &str,
        route: &crate::approval_registration::LiveRoute,
    ) -> Option<u64> {
        let (feed, _, standing) = self.fleet_served.get(id)?;
        let computer = route.computer();
        self.cards.get(id)?.plan.as_ref()?;
        (feed.as_deref() == Some(computer)
            && self.held_on(id, Some(computer))
            && self.fleet_paired_links.get(computer)? == &route.identity())
            .then_some(*standing)
    }

    /// What the paired computer's watch delivery that serves fleet card
    /// `id` now captured for its signed Allow: none for this computer's
    /// cards, for a card no watch delivery serves now, and for a capture
    /// from before its card last lost its standing
    /// ([`Self::apply_paired_watch_delivery`]).
    pub fn fleet_paired_served(&self, id: &str) -> Option<&paired::Served> {
        let (feed, _, standing) = self.fleet_served.get(id)?;
        let (captured, served) = self.fleet_paired.get(id)?;
        (feed.is_some() && captured == standing && self.held_on(id, feed.as_deref()))
            .then_some(served)
    }

    /// What [`Self::fleet_paired_served`] gives for fleet card `id`, with
    /// the receipt mark of the latest watch delivery that covered the card
    /// with that capture: a capture is kept unchanged while deliveries over
    /// its link show the same filing, and this tells when one last did.
    pub fn fleet_paired_shown(&self, id: &str) -> Option<(&paired::Served, u64)> {
        let served = self.fleet_paired_served(id)?;
        Some((served, *self.fleet_paired_seen.get(id)?))
    }

    /// What is known of paired computer `computer`'s list, once its watch
    /// has said anything.
    pub fn listed_on(&self, computer: &str) -> Option<&Listed> {
        self.elsewhere.get(computer)
    }

    /// Whether any card held is a paired computer's.
    pub fn holds_elsewhere(&self) -> bool {
        !self.there.is_empty()
    }

    /// The paired computers whose lists are held.
    pub fn computers(&self) -> impl Iterator<Item = &str> {
        self.elsewhere
            .keys()
            .chain(self.there.values())
            .map(String::as_str)
    }

    /// Forgets the lists of the computers no longer paired, `paired` saying
    /// which still are: their cards go. Returns whether any went.
    pub fn keep_computers(&mut self, paired: impl Fn(&str) -> bool) -> bool {
        let gone: Vec<String> = self
            .there
            .iter()
            .filter(|(_, computer)| !paired(computer))
            .map(|(id, _)| id.clone())
            .collect();
        let lists = self.elsewhere.len();
        self.elsewhere.retain(|computer, _| paired(computer));
        self.clocks.retain(|computer, _| paired(computer));
        for id in &gone {
            self.forget(id);
        }
        self.grant_observations.keep_computers(paired);
        !gone.is_empty() || self.elsewhere.len() != lists
    }

    /// Drops card `id` from whichever list holds it.
    pub fn forget(&mut self, id: &str) {
        self.invalidate_untyped_forget(id);
        self.forget_display(id);
    }

    fn forget_display(&mut self, id: &str) {
        self.cards.remove(id);
        self.observed.remove(id);
        self.there.remove(id);
        self.fleet_served.remove(id);
        self.fleet_paired.remove(id);
        self.fleet_paired_seen.remove(id);
        self.takes_list.remove(id);
    }

    /// Whether card `id` left its list because the person gave the access it
    /// asked for.
    pub fn access_added(&self, id: &str) -> bool {
        self.access_added.contains(id)
    }

    /// Whether card `id` is a settings card that ended without an answer
    /// while its changes go on waiting.
    pub fn ended_unanswered(&self, id: &str) -> bool {
        self.ended_unanswered.contains(id)
    }

    /// Whether the computer that filed card `id` takes one signature for all
    /// the card asks, as its latest delivery said.
    pub fn takes_list(&self, id: &str) -> bool {
        self.takes_list.contains(id)
    }

    /// Keeps what a delivery from `computer`'s list said of each card in
    /// `told` that is held from it. Returns whether any of it is new.
    fn learn_takes_list(&mut self, computer: Option<&str>, told: Vec<(String, bool)>) -> bool {
        let mut changed = false;
        for (id, takes) in told {
            if self.held_on(&id, computer) {
                changed |= if takes {
                    self.takes_list.insert(id)
                } else {
                    self.takes_list.remove(&id)
                };
            }
        }
        let cards = &self.cards;
        self.takes_list.retain(|id| cards.contains_key(id));
        changed
    }

    /// Whether card `id` is held from the list of `computer` (none for
    /// this computer).
    pub fn held_on(&self, id: &str, computer: Option<&str>) -> bool {
        self.cards.contains_key(id) && self.computer_of(id) == computer
    }

    fn retire_flow_reviews(&mut self, computer: Option<&str>, id: Option<&str>) -> bool {
        let mut changed = false;
        for (key, card) in &mut self.cards {
            if id.is_none_or(|id| id == key)
                && self.there.get(key).map(String::as_str) == computer
                && card.drop_flow_review()
            {
                changed = true;
            }
        }
        changed
    }

    fn apply_on(&mut self, computer: Option<&str>, update: Update) -> bool {
        let stamped = self.stamp_public_list_failure(computer);
        if matches!(update, Update::Failed(_)) && !stamped {
            self.stamp_list_failure(computer);
        }
        self.invalidate_untyped(computer, &update);
        let changed = self.apply_on_display(computer, update);
        self.remember_list_flags(computer);
        changed
    }

    /// Applies the display update without invalidating grant observations.
    fn apply_on_display(&mut self, computer: Option<&str>, update: Update) -> bool {
        let told = match &update {
            Update::All(cards) => cards.iter().map(takes_list_of).collect(),
            Update::Changed(card) => vec![takes_list_of(card)],
            Update::Removed(_) | Update::Failed(_) => Vec::new(),
        };
        let shown = self.show(computer, update);
        self.learn_takes_list(computer, told) || shown
    }

    fn show(&mut self, computer: Option<&str>, update: Update) -> bool {
        let label =
            computer.map_or_else(|| "approvals".to_owned(), |at| format!("approvals on {at}"));
        match &update {
            Update::Failed(reason) => log_line!("{label}: {reason}"),
            Update::All(cards) => {
                let waiting = cards.iter().filter(|card| card.state == "pending").count();
                log_line!("{label}: Live, {waiting} waiting");
            }
            Update::Changed(_) | Update::Removed(_) => {}
        }
        match update {
            Update::All(cards) => {
                self.observation = self.observation.wrapping_add(1);
                // Every other list's cards stay as they are.
                let mut held: BTreeMap<String, Card> = self
                    .cards
                    .iter()
                    .filter(|(id, _)| !self.held_on(id, computer))
                    .map(|(id, card)| (id.clone(), card.clone()))
                    .collect();
                let mut there = self.there.clone();
                there.retain(|_, at| Some(at.as_str()) != computer);
                for mut card in cards.into_iter().filter(|c| c.state == "pending") {
                    match computer {
                        // This computer's list takes an id first.
                        None => {
                            there.remove(&card.id);
                        }
                        Some(_) if held.contains_key(&card.id) => {
                            log_line!("{label}: skipped {}, which another list holds", card.id);
                            continue;
                        }
                        Some(at) => {
                            there.insert(card.id.clone(), at.to_owned());
                        }
                    }
                    // The open dialog binds its checks to the shared review.
                    // Replacing an unrelated card must not break that binding.
                    if (card.is_framed() || card.flow_key_review.is_some())
                        && self.held_on(&card.id, computer)
                        && let Some(previous) = self.cards.get(&card.id)
                        && previous == &card
                    {
                        card.grant.clone_from(&previous.grant);
                        card.flow_key_review.clone_from(&previous.flow_key_review);
                        card.automation.clone_from(&previous.automation);
                    }
                    held.insert(card.id.clone(), card);
                }
                let cards_changed = self.cards != held || self.there != there;
                if cards_changed {
                    self.cards = held;
                    self.there = there;
                }
                let observation = self.observation;
                let (cards, there) = (&self.cards, &self.there);
                self.withdrawn.listed(|id| cards.contains_key(id));
                self.observed.retain(|id, _| cards.contains_key(id));
                for id in cards.keys() {
                    if there.get(id).map(String::as_str) == computer {
                        self.observed.insert(id.clone(), observation);
                    }
                }
                let (read, failed) = self.status_mut(computer);
                let first = !std::mem::replace(read, true);
                let recovered = failed.take().is_some();
                cards_changed || first || recovered
            }
            Update::Changed(card) if card.state == "pending" => {
                if computer.is_some()
                    && self.cards.contains_key(&card.id)
                    && !self.held_on(&card.id, computer)
                {
                    log_line!("{label}: skipped {}, which another list holds", card.id);
                    return false;
                }
                self.observation = self.observation.wrapping_add(1);
                self.observed.insert(card.id.clone(), self.observation);
                self.withdrawn.listed(|id| *id == card.id);
                let moved = match computer {
                    None => self.there.remove(&card.id).is_some(),
                    Some(at) => {
                        self.there.insert(card.id.clone(), at.to_owned()).as_deref() != Some(at)
                    }
                };
                if !moved && self.cards.get(&card.id) == Some(&*card) {
                    return false;
                }
                self.access_added.remove(&card.id);
                self.ended_unanswered.remove(&card.id);
                self.cards.insert(card.id.clone(), *card);
                true
            }
            // Answered, expired or withdrawn: no longer waiting. Only the
            // list that holds a card can say it left.
            Update::Changed(card) => {
                let held = self.held_on(&card.id, computer);
                if held {
                    self.forget_display(&card.id);
                    if card.access_added {
                        self.access_added.insert(card.id);
                    } else if ended_unanswered(&card) {
                        self.ended_unanswered.insert(card.id);
                    } else if card.state == "withdrawn" {
                        self.withdrawn.add(card.id, computer);
                    }
                }
                held
            }
            Update::Removed(id) => {
                let held = self.held_on(&id, computer);
                if held {
                    self.forget_display(&id);
                }
                held
            }
            Update::Failed(reason) => {
                let retired = self.retire_flow_reviews(computer, None);
                let (_, failed) = self.status_mut(computer);
                if failed.as_ref() == Some(&reason) {
                    return retired;
                }
                *failed = Some(reason);
                true
            }
        }
    }

    /// Whether the list of `computer` has been read, and why it failed.
    fn status_mut(&mut self, computer: Option<&str>) -> (&mut bool, &mut Option<String>) {
        match computer {
            None => (&mut self.read, &mut self.failed),
            Some(at) => {
                let listed = self.elsewhere.entry(at.to_owned()).or_default();
                (&mut listed.read, &mut listed.failed)
            }
        }
    }
}

/// Reads the pending list of the computer `conn` reaches only as far as the
/// card being checked. Absence proves the card is no longer pending only if
/// every page was readable. `local_settings` follows [`watch_here`].
///
/// Beside the card it gives what the pages told of that computer's clock.
pub async fn recheck_answer(
    conn: &Conn,
    id: &str,
    local_settings: bool,
) -> Result<(Option<Card>, Option<Reading>), String> {
    let settings = include_settings(conn.paired_fingerprint().is_some(), local_settings);
    let mut list = ListEvidence::default();
    let mut continuation: Option<Value> = None;
    let mut skipped = false;
    loop {
        let mut params = serde_json::json!({ "clientFeatures": features_on(settings) });
        if let Some(next) = continuation.take() {
            params["continuation"] = next;
        }
        let sent = std::time::Instant::now();
        let bytes = conn
            .call(Op::ConsentList, &params, call_options())
            .await
            .map_err(|e| describe(&e, false))?;
        let next = list.fold_page(&bytes, ListPageMode::Display, |_| skipped = true)?;
        list.page_asked_at(sent);
        if let Some(at) = list.cards.iter().position(|card| card.id == id) {
            return Ok((Some(list.cards.swap_remove(at)), list.clock));
        }
        match next {
            Some(next) => continuation = Some(next),
            None if skipped => return Err("Could not read every pending approval.".into()),
            None => return Ok((None, list.clock)),
        }
    }
}

/// A change to the displayed approval list.
pub enum Update {
    All(Vec<Card>),
    Changed(Box<Card>),
    Removed(String),
    Failed(String),
}

fn describe(error: &CallError, retries: bool) -> String {
    describe_for(error, false, retries)
}

pub fn describe_answer(error: &CallError) -> String {
    describe_for(error, true, false)
}

fn describe_for(error: &CallError, answering: bool, retries: bool) -> String {
    match error {
        CallError::Module(refusal) => {
            if answering {
                super::log_write_refusal("cingulate", Op::ConsentAnswer.name(), refusal);
            }
            match refusal.code.as_str() {
                "elicitation_vault_access_approval_required" => {
                    crate::vault_access_view::NOT_ACCEPTED.into()
                }
                "elicitation_operator_required" | "fed_not_authorized" => concat!(
                    crate::module_name!(CINGULATE),
                    " doesn\u{2019}t share approval cards with this app yet."
                )
                .into(),
                "elicitation_expired" => "This approval has expired.".into(),
                "elicitation_invalid_choice" => "That choice is no longer on the card.".into(),
                "elicitation_option_group_required" => {
                    "That choice needs a newer card. Close it and open it again.".into()
                }
                "elicitation_invalid_request" => {
                    "This approval asks for text this app cannot provide.".into()
                }
                "elicitation_invalid_answer" => {
                    "The protected text was not accepted. Open the approval and try again.".into()
                }
                _ if answering => super::refusal_words(
                    refusal.detail.as_ref(),
                    "This computer refused the answer.",
                )
                .into(),
                _ => super::read_refusal(
                    "cingulate",
                    "the approval cards",
                    &refusal.code,
                    &refusal.message,
                    retries,
                    None,
                ),
            }
        }
        other => super::out_of_reach("cingulate", other),
    }
}

/// Reads every pending card on the computer `conn` reaches, page by page.
async fn read_all(conn: &Conn, label: &str, settings: bool) -> Result<ListEvidence, String> {
    let settings = include_settings(conn.paired_fingerprint().is_some(), settings);
    let mut list = ListEvidence::default();
    let mut continuation = None;
    loop {
        let sent = std::time::Instant::now();
        let bytes = call_list_page(conn, continuation, &features_on(settings))
            .await
            .map_err(|e| describe(&e, false))?;
        continuation = list.fold_page(&bytes, ListPageMode::Display, |line| {
            log_line!("{label}: skipped {line}");
        })?;
        list.page_asked_at(sent);
        if continuation.is_none() {
            return Ok(list);
        }
    }
}

/// Card `id` as this computer's own list, which `conn` reaches, shows it when
/// it is read again now, its settings cards included; none when the list no
/// longer holds it.
pub async fn read_card_again(conn: &Conn, id: &str) -> Result<Option<Card>, String> {
    let list = read_all(conn, "this computer's cards", true).await?;
    Ok(list.cards.into_iter().find(|card| card.id == id))
}

fn watch_params(cursor: Option<&Value>, settings: bool) -> Value {
    let mut params = serde_json::json!({ "clientFeatures": features_on(settings) });
    if let Some(cursor) = cursor {
        params["cursor"] = cursor.clone();
    }
    params
}

/// The order in which the app received what a computer's approvals watch
/// sent and what came back for an answer sent there, whichever task
/// received each. One is shared by the watch and the answers of one
/// connection owner, so the app can tell whether a watch delivery reports
/// what that computer's list held after an answer's reply arrived, or
/// before it. A delivery is marked when its item arrived, and a full list
/// before its read was asked for, never when it completes: a list read
/// that was already on its way when the reply arrived is older than the
/// reply, however late it lands.
#[derive(Clone, Debug, Default)]
pub struct Received(Arc<std::sync::atomic::AtomicU64>);

impl Received {
    /// The mark of something received now. It is larger than what
    /// [`Received::reply`] returned for every reply received before it,
    /// and no larger than what it returns for every reply received after.
    pub fn mark(&self) -> u64 {
        self.0.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Marks a reply received now, returning its mark: everything received
    /// before it is marked no higher, and everything received after it
    /// strictly higher.
    pub fn reply(&self) -> u64 {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    }
}

/// Follows the cards waiting on the person on the computer `conn` reaches,
/// this one or a paired one. Each delivery goes straight to `deliver`, which
/// returns false once the receiver is gone, marked in the order `received`
/// keeps when what it reports arrived. Reopens with the last cursor.
pub async fn watch_on(conn: Conn, received: Received, deliver: impl FnMut(WatchDelivery) -> bool) {
    let settings = include_settings(conn.paired_fingerprint().is_some(), false);
    watch_inner(
        conn,
        received,
        deliver,
        settings,
        #[cfg(test)]
        None,
    )
    .await;
}

/// [`watch_on`] for this computer's own list, asking for settings cards while
/// `settings` says so. When that changes the watch starts afresh and reads
/// the list again in full, so the settings cards come, or leave as withdrawn
/// ones do.
pub async fn watch_here(
    conn: Conn,
    received: Received,
    mut settings: tokio::sync::watch::Receiver<bool>,
    mut deliver: impl FnMut(WatchDelivery) -> bool,
) {
    loop {
        let asks = *settings.borrow_and_update();
        tokio::select! {
            () = watch_inner(
                conn.clone(),
                received.clone(),
                &mut deliver,
                asks,
                #[cfg(test)]
                None,
            ) => return,
            changed = settings.changed() => if changed.is_err() {
                // The app that decides it is going away.
                return;
            },
        }
        // What the watch just ended was serving stands until the new one's
        // first full read says otherwise, but as evidence of nothing.
        let epoch = match &conn {
            Conn::Here(consumer) => Some(consumer.current_epoch()),
            Conn::Paired { .. } => None,
        };
        let retired = WatchDelivery {
            event: WatchEvent::Retire(None),
            epoch,
            received: received.mark(),
            clock: None,
        };
        if !deliver(retired) {
            return;
        }
    }
}

async fn watch_inner(
    conn: Conn,
    order: Received,
    mut deliver: impl FnMut(WatchDelivery) -> bool,
    settings: bool,
    #[cfg(test)] mut hold_end: Option<watch_tests::HeldEnd>,
) {
    let label = conn
        .paired_fingerprint()
        .map_or_else(|| "approvals".to_owned(), |at| format!("approvals on {at}"));
    log_line!("{label}: asking for {}", features_on(settings).join(", "));
    let mut cursor: Option<Value> = None;
    // The fleet and permission cards the watch last showed pending. Losing the
    // watch takes what proves them ([`Approvals::apply_watch_delivery_at`]),
    // and without that they can't be answered. A cursor replay would never
    // serve them again unless they changed: only a fresh subscription's first
    // full read can. A failure told of the list itself takes the proof of
    // every permission card still to come, too, so the cursor goes with it
    // whatever is pending.
    let mut marked = BTreeSet::new();
    let mut backoff = Duration::from_secs(1);
    // A watch reopened from a cursor sends nothing until a card changes, so
    // without this the log would show the failure and never the recovery.
    let mut failing = false;
    // The connection the last watch was opened over.
    let mut opened_over = None;
    loop {
        let epoch = match &conn {
            Conn::Here(consumer) => Some(consumer.current_epoch()),
            Conn::Paired { .. } => None,
        };
        // A list read over an earlier connection proves nothing over this one.
        if opened_over
            .replace(epoch)
            .is_some_and(|before| before != epoch)
        {
            cursor = None;
        }
        let mut send = |event, received, clock| {
            deliver(WatchDelivery {
                event,
                epoch,
                received,
                clock,
            })
        };
        let params = watch_params(cursor.as_ref(), settings);
        let options = SubscribeOptions {
            event_buffer: 64,
            ..Default::default()
        };
        match conn.watch(Op::ConsentWatch, &params, options).await {
            Err(error) => {
                failing = true;
                if !marked.is_empty() {
                    cursor = None;
                }
                if !send(WatchEvent::Retire(None), order.mark(), None) {
                    return;
                }
                if !super::watch_route_dead("cingulate", &error) {
                    cursor = None;
                    let failed = WatchEvent::Failed(describe(&error, true));
                    if !send(failed, order.mark(), None) {
                        return;
                    }
                }
                tokio::time::sleep(backoff).await;
                backoff = (backoff * 2).min(BACKOFF_MAX);
                continue;
            }
            Ok(mut stream) => {
                if std::mem::take(&mut failing) {
                    log_line!("{label}: following again");
                }
                let mut unread = false;
                while let Some(bytes) = stream.next().await {
                    // Marked as it arrives, and so before a full list is
                    // asked for: the list tells what the computer held when
                    // it was asked, not when it lands.
                    let received = order.mark();
                    let arrived = std::time::Instant::now();
                    let mut clock = None;
                    let update = match item(&bytes) {
                        Ok(Item::Reread) => match read_all(&conn, &label, settings).await {
                            Ok(list) => {
                                clock = list.clock;
                                WatchEvent::All(list)
                            }
                            Err(reason) => {
                                unread = true;
                                WatchEvent::Failed(reason)
                            }
                        },
                        Ok(item) => {
                            clock = Reading::new(item.served_at(), arrived);
                            let Some(update) = item.advance(&mut cursor) else {
                                continue;
                            };
                            update
                        }
                        Err(reason) => {
                            log_line!("{label}: skipped {reason}");
                            WatchEvent::Retire(None)
                        }
                    };
                    note_marked(&mut marked, &update);
                    if !send(update, received, clock) {
                        return;
                    }
                    if unread {
                        break;
                    }
                    backoff = Duration::from_secs(1);
                }
                // The watch asks for a full read once. When that failed, as
                // while Approvals starts, only a new watch asks again.
                if unread {
                    drop(stream);
                    failing = true;
                    cursor = None;
                    if !send(WatchEvent::Retire(None), order.mark(), None) {
                        return;
                    }
                    tokio::time::sleep(backoff).await;
                    backoff = (backoff * 2).min(BACKOFF_MAX);
                    continue;
                }
                // Retire grant evidence before awaiting the terminal result so
                // an earlier list cannot confirm a grant after the watch ends.
                if !marked.is_empty() {
                    cursor = None;
                }
                if !send(WatchEvent::Retire(None), order.mark(), None) {
                    return;
                }
                // Cingulate refuses a watch it will not serve here, after
                // the subscription opened.
                let ended = stream.ended();
                #[cfg(test)]
                let ended = async {
                    match hold_end.take() {
                        Some(hold) => hold.finish(ended).await,
                        None => ended.await,
                    }
                };
                if let Err(error) = ended.await {
                    failing = true;
                    if !super::watch_route_dead("cingulate", &error) {
                        cursor = None;
                        let failed = WatchEvent::Failed(describe(&error, true));
                        if !send(failed, order.mark(), None) {
                            return;
                        }
                    }
                    tokio::time::sleep(backoff).await;
                    backoff = (backoff * 2).min(BACKOFF_MAX);
                    continue;
                }
            }
        }
        // The stream ended cleanly: watch again from the last cursor applied.
        tokio::time::sleep(super::REOPEN_AFTER).await;
    }
}

/* --------------------------------------------------------------- answer */

/// Keeps `marked`, the fleet and permission cards a watch last showed
/// pending, up to date with what it delivers.
fn note_marked(marked: &mut BTreeSet<String>, event: &WatchEvent) {
    let waits = |card: &Card| {
        card.state == "pending" && (card.fleet.is_some() || card.is_framed() || card.plan.is_some())
    };
    match event {
        WatchEvent::All(list) => {
            *marked = list
                .cards
                .iter()
                .filter(|card| waits(card))
                .map(|card| card.id.clone())
                .collect();
        }
        WatchEvent::Changed { card, .. } if waits(card) => {
            marked.insert(card.id.clone());
        }
        WatchEvent::Changed { card, .. } => {
            marked.remove(&card.id);
        }
        WatchEvent::Removed(id) => {
            marked.remove(id);
        }
        WatchEvent::Retire(_) | WatchEvent::Failed(_) => {}
    }
}

/// How an answer ended, when Prefrontal took it or told why not.
#[derive(Clone, Debug, PartialEq)]
pub enum Answered {
    /// The answer stands, given now or before with the same choice.
    Taken,
    /// The card was answered with another choice, or had ended, first.
    Closed(String),
}

fn answer_params(id: &str, choice: &str) -> Value {
    serde_json::json!({ "choiceId": choice, "clientFeatures": FEATURES, "elicitationId": id })
}

pub(crate) fn access_answer_params(card: &Card, choice: &str) -> Value {
    serde_json::json!({"choiceId": choice, "clientFeatures": [super::vault_cards::ACCESS_FEATURE], "elicitationId": card.id})
}

/// The decline of a recovery passkey card: the card, the choice and the
/// card's feature, nothing else, as Cingulate records it. Cingulate refuses
/// any answer to this card without the feature.
fn recovery_passkey_answer_params(card: &Card, choice: &str) -> Value {
    serde_json::json!({"choiceId": choice, "clientFeatures": [RECOVERY_PASSKEY_FEATURE], "elicitationId": card.id})
}

/// The answer to a settings card, apart from an approval's signature: every
/// one names the round it was made on, the first included.
fn settings_answer_params(card: &Card, choice: &str) -> Value {
    serde_json::json!({
        "choiceId": choice,
        "clientFeatures": crate::settings_card_approval::features(),
        "elicitationId": card.id,
        "expectedRound": card.round,
    })
}

/// The answer to a secret-use or secret-bearing flow-install card, Allow and
/// Decline alike: the card, the choice and the card's own features, nothing
/// else. Cingulate refuses any other member on these
/// answers (no envelope, no round, no other feature), because the grant is
/// the vault's, made before an Allow is sent. `None` for any other card.
pub(super) fn vault_answer_params(card: &Card, choice: &str) -> Option<Value> {
    let features = vault_features(card).filter(|_| card.kind != crate::vault_access_view::KIND)?;
    Some(
        serde_json::json!({"choiceId": choice, "clientFeatures": features, "elicitationId": card.id}),
    )
}

/// A validated answer frozen once per press. Retain this in memory after a
/// lost reply and resend it only when the person retries. No plaintext,
/// Debug or serialization API, and never part of drafts or disk storage.
#[derive(Clone)]
pub struct AnswerRequest {
    id: String,
    round: u64,
    choice: String,
    body: Vec<u8>,
    reviewed_command: Option<Box<sandbox_escape::SandboxEscape>>,
    /// The picks digest and the selections an Allow on a card with picks
    /// carries, so a kept answer is sent again only for the same picks.
    picks: Option<(String, Selections)>,
    /// An Allow that waits for this computer's check before Approvals
    /// answers.
    presence: bool,
    /// Whether "Always allow these programs for this project" covers the
    /// project's other worktrees too, as the box said when pressed; `None`
    /// for every answer that carries no box.
    include_worktrees: Option<bool>,
    /// The challenge an Allow of a card with a temporary preview carries,
    /// from the open it was made on; `None` for every other answer. A kept
    /// answer made on an earlier open is another answer, which replaces it.
    preview_challenge: Option<String>,
    /// What was reviewed on a card with a temporary preview. Absent on a
    /// card without one.
    preview_card: Option<Box<ReviewedPreview>>,
    /// Both answers belong to one settings card. Only approval carries a signature.
    settings: Option<settings_answer::Decision>,
    /// It signs the permissions of its card, or gives ticks that need none.
    /// Such an answer goes once and is never kept to go again.
    lasting: bool,
}

#[derive(Clone, PartialEq)]
struct ReviewedPreview {
    marker: Result<transient_preview::Marker, String>,
    created_at: i64,
    // The same id can be used for a different choice without a new round.
    choice: Choice,
}

impl ReviewedPreview {
    fn for_choice(card: &Card, choice: &Choice) -> Option<Box<Self>> {
        Some(Box::new(Self {
            marker: card.transient_preview.clone()?,
            created_at: card.created_at,
            choice: choice.clone(),
        }))
    }
}

/// Why an Allow on a card with picks can't go before the person has picked.
pub const PICK_FIRST: &str = "Choose what it may use first.";

const GRANT_ANSWER: &str = "Answer this request from its own card.";

impl AnswerRequest {
    pub fn new(card: &Card, choice: &str, inputs: Vec<SealedInput>) -> Result<Self, String> {
        Self::answer(card, choice, inputs, None, None)
    }

    /// The answer to a card with picks: an Allow carries the card's picks
    /// digest unchanged and, for every list, the ids in `picked` it still
    /// offers, in the order picked; a decline carries neither, as Approvals
    /// requires.
    pub fn picked(card: &Card, choice: &str, picked: &Selections) -> Result<Self, String> {
        Self::answer(card, choice, Vec::new(), Some(picked), None)
    }

    /// The answer to a card with a temporary preview: an Allow carries the
    /// challenge of `opened`, the card's text as this app opened it, and
    /// can't be built without it or with another card's or an older text's;
    /// a decline carries no challenge, as Approvals requires. `opened` can
    /// only come from [`transient_preview::Hold::get`], so the text was
    /// opened for this version of the card.
    pub fn previewed(
        card: &Card,
        choice: &str,
        opened: Option<&transient_preview::Opened>,
    ) -> Result<Self, String> {
        Self::answer(card, choice, Vec::new(), None, opened)
    }

    fn answer(
        card: &Card,
        choice: &str,
        inputs: Vec<SealedInput>,
        picked: Option<&Selections>,
        opened: Option<&transient_preview::Opened>,
    ) -> Result<Self, String> {
        let none = Selections::new();
        let signs = |lasting: &Arc<OnCard>| lasting.signs(choice, picked.unwrap_or(&none));
        let allows = card
            .options
            .iter()
            .any(|option| option.id == choice && option.effect == "grant");
        if allows && matches!(&card.lasting, Some(Ok(lasting)) if signs(lasting)) {
            // It counts on several computers, so it never goes unsigned.
            return Err(GRANT_ANSWER.into());
        }
        let (mut request, params) = Self::drafted(card, choice, inputs, picked, opened)?;
        (_, _, request.body) = crate::wire::request(Op::ConsentAnswer, &params);
        Ok(request)
    }

    /// An answer that signs the permissions its choice gives, as it is at the
    /// press, before anything is signed: with what the person typed, sealed
    /// now, what they ticked, and the text of theirs shown in full.
    pub fn draft(
        card: &Card,
        choice: &str,
        inputs: Vec<SealedInput>,
        picked: Option<&Selections>,
        opened: Option<&transient_preview::Opened>,
    ) -> Result<Draft, String> {
        let option = card.answer_option(choice).ok_or(NO_CHOICE)?;
        if option.effect != "grant" || !matches!(card.lasting, Some(Ok(_))) {
            return Err(NO_CHOICE.into());
        }
        let (mut request, mut params) = Self::drafted(card, choice, inputs, picked, opened)?;
        let mut features = answer::ANSWER_FEATURES.to_vec();
        if card.transient_preview.is_some() {
            features.extend(transient_preview::answer_features(card, option));
            features = features.into_iter().fold(Vec::new(), |mut each, one| {
                if !each.contains(&one) {
                    each.push(one);
                }
                each
            });
        }
        params["clientFeatures"] = features.into();
        // The signature stands for the check of the person, which this app
        // asked for itself, so nothing asks again.
        request.presence = false;
        request.lasting = true;
        Ok(Draft { request, params })
    }

    /// An answer without its body, and what goes into it.
    fn drafted(
        card: &Card,
        choice: &str,
        inputs: Vec<SealedInput>,
        picked: Option<&Selections>,
        opened: Option<&transient_preview::Opened>,
    ) -> Result<(Self, Value), String> {
        if !card.known_kind_and_effects() {
            // An unknown kind or option effect is only ever declined here, as
            // an ordinary answer with the ordinary features and nothing else:
            // no grant, no signature and no feature for the unknown part.
            let option = card.answer_option(choice).ok_or(NO_CHOICE)?;
            if option.effect != "decline" {
                return Err(NO_CHOICE.into());
            }
            let params = answer_params(&card.id, choice);
            let request = Self {
                id: card.id.clone(),
                round: card.round,
                choice: choice.to_string(),
                body: Vec::new(),
                reviewed_command: None,
                picks: None,
                presence: false,
                include_worktrees: None,
                preview_challenge: None,
                preview_card: None,
                settings: None,
                lasting: false,
            };
            return Ok((request, params));
        }
        if card.answers_by_review() {
            return Err(GRANT_ANSWER.into());
        }
        if card.kind == sandbox_escape::KIND {
            return Err("Answer this command from its own card.".into());
        }
        // A fleet card's Allow has a checked route of its own; here it
        // takes only its one Decline, built afresh with both fleet
        // features and never kept, and a card without one takes nothing.
        if let Some(filing) = &card.fleet {
            if !crate::fleet_secret_card::declines_with(card, choice) {
                return Err(NO_CHOICE.into());
            }
            let declines = Self::fleet_choice(
                &card.id,
                card.round,
                (filing, super::vault_approval::Duration::Once),
                crate::fleet_secret_card::Action::Decline,
                false,
            );
            let params = serde_json::from_slice::<Value>(&declines.body);
            let params = params.map_err(|_| NO_CHOICE)?["params"].take();
            return Ok((declines, params));
        }
        let option = card.answer_option(choice).ok_or(
            if matches!(card.transient_preview, Some(Err(_))) {
                UNSUPPORTED_INPUT
            } else {
                "That choice is no longer on the card."
            },
        )?;
        let access = card.kind == crate::vault_access_view::KIND;
        if access && (choice != "decline" || option.effect != "decline") {
            return Err("Approve this request from its own card.".into());
        }
        // Allowing a recovery passkey card means making the recovery file,
        // which only the phone does; an Allow from here would record a
        // consent with no file behind it.
        let passkey = card.kind == RECOVERY_PASSKEY_KIND;
        if passkey && option.effect != "decline" {
            return Err(ON_YOUR_PHONE.into());
        }
        // An approval of a settings card carries a signature, which only
        // the settings approval rules make; Approvals refuses one without.
        let settings = card.kind == crate::settings_card_approval::KIND;
        if settings && option.effect != "decline" {
            return Err(ON_YOUR_PHONE.into());
        }
        let vault = vault_answer_params(card, choice);
        let choice_only = access || passkey || settings || vault.is_some();
        let mut params = if access {
            access_answer_params(card, choice)
        } else if passkey {
            recovery_passkey_answer_params(card, choice)
        } else if settings {
            settings_answer_params(card, choice)
        } else {
            vault.unwrap_or_else(|| answer_params(&card.id, choice))
        };
        if !choice_only
            && ((option.effect == "grant" && !card.inputs.is_empty()) || card.round != 0)
        {
            params["expectedRound"] = card.round.into();
        }
        // Approvals refuses every answer to a card with a temporary preview,
        // a decline too, from a reader that doesn't declare the feature.
        let previewed = !choice_only && card.transient_preview.is_some();
        if previewed {
            params["clientFeatures"] = transient_preview::answer_features(card, option).into();
        }
        let mut preview_challenge = None;
        if option.effect == "grant" {
            // Allowing a vault card first makes the vault's grant, which an
            // answer alone can't do (see `vault_answer`).
            if matches!(card.vault, Some(Ok(_))) {
                return Err("Allow this approval from its own card.".into());
            }
            if !card.can_grant() {
                return Err(UNSUPPORTED_INPUT.into());
            }
            // An Allow proves this app opened the card's current text by
            // carrying the challenge that open returned.
            if previewed {
                match opened.filter(|opened| opened.fits(card)) {
                    Some(opened) => {
                        params["previewChallenge"] = opened.challenge().into();
                        preview_challenge = Some(opened.challenge().to_owned());
                    }
                    None => return Err(UNSUPPORTED_INPUT.into()),
                }
            }
            match (card.inputs.first(), inputs.as_slice()) {
                (Some(Input::SealedText(spec)), [input])
                    if input.id == spec.id
                        && input.card == card.id
                        && input.round == card.round
                        && input.public_key == spec.hpke.public_key
                        && valid_sealed(input, spec.max_bytes) =>
                {
                    params["inputs"] = serde_json::to_value(&inputs).expect("sealed inputs encode");
                }
                (None, []) => {}
                _ => return Err("Enter the requested text before approving.".into()),
            }
        }
        let mut sent_picks = None;
        if option.effect == "grant"
            && let Some(Ok(picks)) = &card.picks
        {
            let picked = picked.ok_or(PICK_FIRST)?;
            let selections = super::card_picks::selections(&picks.sections, picked);
            if !super::card_picks::meets(&picks.sections, &selections) {
                return Err(PICK_FIRST.into());
            }
            params["picksDigest"] = picks.digest.clone().into();
            params["selections"] = serde_json::to_value(&selections).expect("selections encode");
            sent_picks = Some((picks.digest.clone(), selections));
        }
        // Non-grants never send even an accidentally retained sealed input.
        let drafted = Self {
            id: card.id.clone(),
            round: card.round,
            choice: choice.to_string(),
            body: Vec::new(),
            reviewed_command: None,
            picks: sent_picks,
            presence: card.runs_check(option),
            include_worktrees: None,
            preview_challenge,
            preview_card: ReviewedPreview::for_choice(card, option),
            settings: settings.then_some(settings_answer::Decision::Decline),
            lasting: false,
        };
        Ok((drafted, params))
    }

    /// The answer to a command card. `worktrees` is whether the box for the
    /// project's other worktrees is ticked; only the third answer on a card
    /// that names other worktrees carries it, as `includeWorktrees`, and
    /// Cingulate refuses that answer without it and every other with it.
    pub fn command(
        card: &Card,
        choice: sandbox_escape::Choice,
        worktrees: bool,
        may_answer: bool,
        now: i64,
        kept: &AnswerRequests,
    ) -> Result<Arc<Self>, String> {
        if card.is_grant() {
            return Err(GRANT_ANSWER.into());
        }
        if !sandbox_escape::offers(card, choice, may_answer, now) {
            return Err("That choice is no longer on the card.".into());
        }
        let preview_card = if card.transient_preview.is_some() {
            let option = card.answer_option(choice.id()).ok_or(UNSUPPORTED_INPUT)?;
            ReviewedPreview::for_choice(card, option)
        } else {
            None
        };
        let include_worktrees = (choice == sandbox_escape::Choice::Always
            && card
                .sandbox_escape
                .as_ref()
                .is_some_and(|details| details.has_worktrees()))
        .then_some(worktrees);
        if let Some(request) = kept
            .get(card, choice.id())
            .filter(|request| request.include_worktrees == include_worktrees)
        {
            return Ok(request);
        }
        let params = if choice == sandbox_escape::Choice::Always {
            // As Cingulate's samples send it: the command card's feature and
            // the one that served the third answer, without `option-group`.
            let mut params = serde_json::json!({
                "choiceId": choice.id(),
                "clientFeatures": [sandbox_escape::FEATURE, sandbox_escape::ALWAYS_FEATURE],
                "elicitationId": card.id,
            });
            if let Some(include) = include_worktrees {
                params["includeWorktrees"] = include.into();
            }
            params
        } else {
            serde_json::json!({
                "choiceId": choice.id(),
                "clientFeatures": [FEATURES[0], sandbox_escape::FEATURE],
                "elicitationId": card.id,
            })
        };
        let (_, _, body) = request(Op::ConsentAnswer, &params);
        Ok(Arc::new(Self {
            id: card.id.clone(),
            round: card.round,
            choice: choice.id().into(),
            body,
            reviewed_command: card.sandbox_escape.clone(),
            picks: None,
            presence: false,
            include_worktrees,
            preview_challenge: None,
            preview_card,
            settings: None,
            lasting: false,
        }))
    }

    /// Whether the answer waits for this computer's check: a command card's
    /// answers that let the command run.
    pub fn checks_command(&self) -> bool {
        self.reviewed_command.is_some()
            && [
                sandbox_escape::Choice::RunOnce,
                sandbox_escape::Choice::Always,
            ]
            .iter()
            .any(|choice| self.choice == choice.id())
    }

    /// The box's state the answer carries, for the input gate's record;
    /// `None` when it carries no box.
    pub fn include_worktrees(&self) -> Option<bool> {
        self.include_worktrees
    }

    /// The deadline of the answer itself, not the read that checks the card.
    pub fn timeout(&self) -> Duration {
        if self.checks_command() || self.presence {
            // Cingulate can give the computer up to 290 seconds to confirm.
            Duration::from_secs(300)
        } else {
            call_options().timeout
        }
    }

    /// The picks digest and the selections the answer carries; `None` for
    /// an answer without picks.
    pub fn picks(&self) -> Option<&(String, Selections)> {
        self.picks.as_ref()
    }

    pub fn is_command(&self) -> bool {
        self.reviewed_command.is_some()
    }

    pub fn matches_command(&self, card: &Card) -> bool {
        !card.is_grant()
            && self.id == card.id
            && self.reviewed_command.is_some()
            && self.reviewed_command == card.sandbox_escape
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn choice(&self) -> &str {
        &self.choice
    }

    pub fn round(&self) -> u64 {
        self.round
    }

    /// The request as it goes to Cingulate, for tests.
    #[cfg(any(test, feature = "test-support"))]
    pub fn body(&self) -> &[u8] {
        &self.body
    }

    /// Where the answer goes, who the app says it is, and its body, for a
    /// caller that opens the one route it may leave on.
    pub fn route_parts(&self) -> super::Request {
        let (target, identity, _) = request(Op::ConsentAnswer, &Value::Null);
        (target, identity, self.body.clone())
    }

    /// Whether this answers a card for the permissions it carries.
    pub fn is_lasting(&self) -> bool {
        self.lasting
    }

    /// The one choice of a fleet card, `action`, on either route: the
    /// card, the choice and what `filing` needs declared, nothing else
    /// ([`crate::fleet_secret_card::Filing::answer_features`]). `duration` is
    /// the one picked, which only a card that offers a choice is answered
    /// with. An Allow on this computer's list goes only once
    /// its vault holds the grant; a Decline goes on its own. `presence` is
    /// the card's own `requirePresence: true`: Approvals then checks the
    /// person inside this answer, so it waits as long as such a check may
    /// take. Only the fleet routes build it
    /// ([`crate::fleet_secret_card::local::Attempts::choose`],
    /// [`crate::fleet_secret_card::decline::Review::hand_off`]).
    pub(crate) fn fleet_choice(
        id: &str,
        round: u64,
        (filing, duration): (
            &crate::fleet_secret_card::Filing,
            super::vault_approval::Duration,
        ),
        action: crate::fleet_secret_card::Action,
        presence: bool,
    ) -> Self {
        let choice = filing.choice_id(action, duration);
        let params = serde_json::json!({
            "choiceId": choice,
            "clientFeatures": filing.answer_features(),
            "elicitationId": id,
        });
        let (_, _, body) = request(Op::ConsentAnswer, &params);
        Self {
            id: id.to_owned(),
            round,
            choice: choice.to_owned(),
            body,
            reviewed_command: None,
            picks: None,
            presence,
            include_worktrees: None,
            preview_challenge: None,
            preview_card: None,
            settings: None,
            lasting: false,
        }
    }
}

/// An answer that waits for the signature over the permissions it gives. It
/// can't be sent, and becomes an answer only through
/// [`crate::permission_sign::answer`].
pub struct Draft {
    request: AnswerRequest,
    params: Value,
}

impl Draft {
    /// Whether it answers `card`, at its round, with `choice` and exactly the
    /// `picks` given by their lists' digest.
    pub(crate) fn answers(
        &self,
        card: &Card,
        choice: &str,
        picks: Option<(&String, &Selections)>,
    ) -> bool {
        let own = self.request.picks.as_ref();
        self.request.id == card.id
            && self.request.round == card.round
            && self.request.choice == choice
            && own.map(|(digest, selections)| (digest, selections)) == picks
    }

    /// The answer, with the member that carries its signature.
    pub(crate) fn sent(self, signed: Option<(&'static str, Value)>) -> AnswerRequest {
        let Self {
            mut request,
            mut params,
        } = self;
        if let Some((member, signature)) = signed {
            params[member] = signature;
        }
        (_, _, request.body) = crate::wire::request(Op::ConsentAnswer, &params);
        request
    }
}

/// Explicit-retry storage shared by the desktop adapter and core tests. A
/// reopened card cannot inherit a request sealed for an earlier round.
#[derive(Default)]
pub struct AnswerRequests {
    requests: BTreeMap<(String, u64, String), Arc<AnswerRequest>>,
}

impl AnswerRequests {
    /// The kept answer for `choice`, to send again as it is. Never an Allow
    /// of a card with a temporary preview, which goes again only with the
    /// text still open ([`AnswerRequests::previewed`]), and never an answer
    /// made on another version of the card's preview ([`preview_current`]).
    pub fn get(&self, card: &Card, choice: &str) -> Option<Arc<AnswerRequest>> {
        self.kept(card, choice)
            .filter(|kept| kept.preview_challenge.is_none() && preview_current(kept, card))
    }

    /// The stored answer both retry paths start from. A permission card
    /// never inherits one: it is answered only from its own review, even
    /// when an ordinary answer, previewed or not, was kept under the same id,
    /// round and choice.
    fn kept(&self, card: &Card, choice: &str) -> Option<Arc<AnswerRequest>> {
        if card.answers_by_review() || !kept_for(card) {
            return None;
        }
        let mut request = self
            .requests
            .get(&(card.id.clone(), card.round, choice.to_string()))
            .filter(|request| request.reviewed_command == card.sandbox_escape)
            .filter(|request| picks_current(request, card))
            .cloned()?;
        // Approvals may add or remove a computer check without replacing
        // the card. Retry the same bytes, but wait for the check this press
        // calls for, not the one the earlier press expected.
        if !request.is_command() {
            let option = card.answer_option(choice)?;
            let presence = card.runs_check(option);
            if request.presence != presence {
                Arc::make_mut(&mut request).presence = presence;
            }
        }
        Some(request)
    }

    /// The kept answer for `choice` on a card with picks, only while it
    /// carries exactly the selections `picked` makes now.
    pub fn picked(
        &self,
        card: &Card,
        choice: &str,
        picked: &Selections,
    ) -> Option<Arc<AnswerRequest>> {
        self.get(card, choice)
            .filter(|request| match (&request.picks, &card.picks) {
                (Some((_, sent)), Some(Ok(picks))) => {
                    *sent == super::card_picks::selections(&picks.sections, picked)
                }
                (None, _) => true,
                _ => false,
            })
    }

    /// The kept answer for `choice` on a card with a temporary preview, only
    /// while it was made on the version of the preview the card waits on now
    /// ([`preview_current`]) and carries no challenge, as a decline doesn't,
    /// or the challenge of `opened`, the text a [`transient_preview::Hold`]
    /// holds open, which must still fit the card.
    pub fn previewed(
        &self,
        card: &Card,
        choice: &str,
        opened: Option<&transient_preview::Opened>,
    ) -> Option<Arc<AnswerRequest>> {
        self.kept(card, choice)
            .filter(|request| preview_current(request, card))
            .filter(|request| match &request.preview_challenge {
                None => true,
                Some(sent) => {
                    opened.is_some_and(|opened| opened.fits(card) && opened.challenge() == sent)
                }
            })
    }

    /// Keeps the first request for a round and choice, even if a later press
    /// supplies freshly sealed bytes. A stale press must not send at all. An
    /// Allow with other picks, or the third answer of a command card with
    /// its box the other way, is another answer, which replaces the kept one.
    pub fn keep(
        &mut self,
        card: &Card,
        request: Arc<AnswerRequest>,
    ) -> Result<Arc<AnswerRequest>, String> {
        if card.answers_by_review() {
            return Err(GRANT_ANSWER.into());
        }
        if !kept_for(card) || request.is_signed_settings() || request.lasting {
            return Err(NO_CHOICE.into());
        }
        if card.id != request.id
            || card.round != request.round
            || request.reviewed_command != card.sandbox_escape
            || !preview_current(&request, card)
        {
            return Err("That choice needs a newer card. Close it and open it again.".into());
        }
        self.requests.retain(|(id, round, _), kept| {
            id != &card.id || (*round == card.round && kept.reviewed_command == card.sandbox_escape)
        });
        let key = (request.id.clone(), request.round, request.choice.clone());
        if self.requests.get(&key).is_some_and(|kept| {
            kept.picks != request.picks
                || kept.include_worktrees != request.include_worktrees
                || kept.preview_challenge != request.preview_challenge
                || kept.preview_card != request.preview_card
        }) {
            self.requests.remove(&key);
        }
        Ok(self.requests.entry(key).or_insert(request).clone())
    }

    /// A watch confirming removal, settlement, a newer round, a replacement
    /// by a grant, or a change to a reviewed preview or choice ends retention
    /// of the old answer. No cached request is resent by a watch update.
    pub fn retain_pending(&mut self, cards: &BTreeMap<String, Card>) {
        self.requests.retain(|(id, round, _), request| {
            cards.get(id).is_some_and(|card| {
                card.state == "pending"
                    && !card.is_grant()
                    && card.round == *round
                    && request.reviewed_command == card.sandbox_escape
                    && (request.preview_card.is_none() || preview_current(request, card))
            })
        });
    }

    pub fn remove(&mut self, id: &str, round: u64) {
        self.requests
            .retain(|(card, cached_round, _), _| card != id || *cached_round != round);
    }
}

fn valid_sealed(input: &SealedInput, max_bytes: u16) -> bool {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    URL_SAFE_NO_PAD
        .decode(&input.enc)
        .is_ok_and(|enc| enc.len() == 32)
        && URL_SAFE_NO_PAD
            .decode(&input.ciphertext)
            .is_ok_and(|bytes| (17..=usize::from(max_bytes) + 16).contains(&bytes.len()))
}

/// A fleet or settings card can replace an older one with the same id and
/// round. Even its Decline must come from a fresh press on this card.
fn kept_for(card: &Card) -> bool {
    card.fleet.is_none() && card.plan.is_none()
}

/// Why an answer to a card that needs the computer's check wasn't taken.
pub const PRESENCE_REQUIRED: &str = concat!(
    "Not approved. ",
    crate::computer_check::verify_its_you!(did_not_complete),
    ". The request is still waiting."
);
/// Why an Allow made on an older version of a card's picks wasn't taken.
pub const PICKS_CHANGED: &str =
    "This request changed while you were choosing. Look over your choices and answer again.";
/// Why an Allow whose picks the card doesn't take wasn't taken.
pub const PICKS_REFUSED: &str =
    "These choices don\u{2019}t fit the request any more. Look them over and answer again.";

/// Whether a kept answer was made on the temporary preview the card waits
/// on now. An answer to a card without a marker is current for a card still
/// without one, as before temporary previews. One made on a marked card is
/// current only while the card is pending with the same marker and filing
/// time, for the exact choice that was reviewed. A card filed again under
/// the same id and round may carry another text, and an option with the same
/// id may now mean something different.
fn preview_current(request: &AnswerRequest, card: &Card) -> bool {
    match (request.preview_card.as_deref(), &card.transient_preview) {
        (None, None) => true,
        (Some(reviewed), Some(now)) => {
            reviewed.marker == *now
                && reviewed.created_at == card.created_at
                && card.state == "pending"
                && card.answer_option(&request.choice) == Some(&reviewed.choice)
        }
        _ => false,
    }
}

/// Whether a kept answer was made on the picks the card has now: one made
/// on an older version of them is never sent again.
fn picks_current(request: &AnswerRequest, card: &Card) -> bool {
    match (&request.picks, &card.picks) {
        (None, _) => true,
        (Some((digest, _)), Some(Ok(picks))) => *digest == picks.digest,
        (Some(_), _) => false,
    }
}

/// Reads `consent.answer`'s reply.
pub fn answered(body: &[u8]) -> Result<(Answered, Option<Card>), String> {
    let value: Value = serde_json::from_slice(body).map_err(|error| {
        crate::log_line!(
            "cingulate {}: unreadable reply: {error}",
            Op::ConsentAnswer.name()
        );
        "The answer could not be read.".to_string()
    })?;
    let value = value.get("result").unwrap_or(&value);
    let card = value
        .get("elicitation")
        .and_then(|card| card_value(card).ok());
    if value.get("ok").and_then(Value::as_bool) == Some(true)
        || value.get("alreadyAnswered").and_then(Value::as_bool) == Some(true)
    {
        return Ok((Answered::Taken, card));
    }
    let code = value.get("code").and_then(Value::as_str);
    let detail = value.get("detail");
    super::log_write_refusal_parts(
        "cingulate",
        Op::ConsentAnswer.name(),
        code.unwrap_or_default(),
        value
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default(),
        detail,
    );
    let reason = match (code, &card) {
        (Some("not_found"), _) => "This approval is gone.".to_string(),
        // A card that asks for the computer's check (`requirePresence`) whose
        // check was cancelled, isn't set up, or ran somewhere not trusted.
        // Cingulate leaves the card pending, so the person can answer again.
        (Some("elicitation_presence_required"), _) => PRESENCE_REQUIRED.to_string(),
        // An Allow made on picks the card has since changed, or with picks
        // it doesn't take. The card stays pending with its newest picks.
        (Some("elicitation_card_changed"), _) => PICKS_CHANGED.to_string(),
        (Some("elicitation_pick_invalid"), _) => PICKS_REFUSED.to_string(),
        (Some("conflict"), Some(card)) => match card.state.as_str() {
            _ if ended_unanswered(card) => crate::settings_card_approval::ENDED_UNANSWERED.into(),
            "expired" => EXPIRED_FIRST.into(),
            "withdrawn" if card.access_added => ACCESS_ADDED.into(),
            "withdrawn" => WITHDRAWN_FIRST.into(),
            _ => answered_first(
                value
                    .pointer("/elicitation/answeredChoiceId")
                    .and_then(Value::as_str)
                    .and_then(|id| card.options.iter().find(|o| o.id == id))
                    .map(|o| o.label.as_str()),
            ),
        },
        _ => super::refusal_words(detail, "The answer was not taken.").into(),
    };
    Ok((Answered::Closed(reason), card))
}

/// Whether `card` asked for changes of settings without an end and is over
/// although nobody answered it. That is no "no": the changes still wait.
fn ended_unanswered(card: &Card) -> bool {
    card.state == "expired" && crate::settings_card_approval::waits_for_an_answer(card)
}

/// Why an answer wasn't taken: its card had expired first.
pub(crate) const EXPIRED_FIRST: &str = "This approval expired before the answer.";
/// Why an answer wasn't taken: the Fonso had withdrawn its card first.
pub const WITHDRAWN_FIRST: &str = "The Fonso withdrew this approval.";

/// What a card says once the person gave the access it asked for.
pub const ACCESS_ADDED: &str = "Access added";

/// What a card says that left its list after the person allowed it here, when
/// the answer's own reply never came.
pub const ALLOWED_HERE: &str = "You allowed this.";

/// Why an answer wasn't taken: its card had been answered first, with the
/// choice whose words are `chosen`, or another one when they can't be told.
pub(crate) fn answered_first(chosen: Option<&str>) -> String {
    let chosen = chosen.map_or_else(
        || "another choice".to_string(),
        |words| format!("\u{201c}{words}\u{201d}"),
    );
    format!("This approval was already answered with {chosen}.")
}

/// Sends exactly the frozen answer, including on an explicit retry.
pub async fn send_answer(
    consumer: &SubcConsumer,
    answer: &AnswerRequest,
) -> Result<(Answered, Option<Card>), String> {
    if answer.reviewed_command.is_some() {
        return Err("Answer this command from its own card.".into());
    }
    send_answer_with(answer, |body| async move {
        let (target, identity, _) = request(Op::ConsentAnswer, &Value::Null);
        super::call(consumer, target, identity, body, call_options())
            .await
            .map_err(|e| describe_answer(&e))
    })
    .await
}

/// Delivery evidence for the standalone approval dialog. Only `Settled`
/// lets the app remove the card; neither error permits an automatic resend.
#[derive(Debug)]
pub enum AnswerDelivery {
    Settled(Answered),
    NotTaken(String),
    Uncertain(String),
    CommandChanged(Box<Card>),
    CommandNotHere,
    /// The computer did not confirm the command; the card can be answered again.
    CommandCheckRefused,
}

/// What came back for an answer the caller sent itself.
pub fn answer_delivery(reply: Result<Vec<u8>, CallError>) -> AnswerDelivery {
    match reply {
        Ok(bytes) => classified_answer(&bytes),
        Err(error) => classified_answer_error(&error),
    }
}

pub fn classified_answer(bytes: &[u8]) -> AnswerDelivery {
    classify_answer(bytes, None)
}

pub fn classify_answer(bytes: &[u8], command: Option<&AnswerRequest>) -> AnswerDelivery {
    let value = match serde_json::from_slice::<Value>(bytes) {
        Ok(value) => value,
        Err(error) => {
            crate::log_line!(
                "cingulate {}: unreadable reply: {error}",
                Op::ConsentAnswer.name()
            );
            return AnswerDelivery::Uncertain("The answer could not be read.".into());
        }
    };
    let reply = value.get("result").unwrap_or(&value);
    let code = reply
        .get("code")
        .or_else(|| reply.pointer("/error/code"))
        .and_then(Value::as_str);
    if let Some(refusal) = code.and_then(command_refusal) {
        return refusal;
    }
    let state = reply.pointer("/elicitation/state").and_then(Value::as_str);
    let taken = reply.get("ok").and_then(Value::as_bool) == Some(true)
        || reply.get("alreadyAnswered").and_then(Value::as_bool) == Some(true);
    if taken && let Some(request) = command {
        let record = reply.get("elicitation");
        let confirmed = record
            .and_then(|item| card_value(item).ok())
            .is_some_and(|card| {
                card.sandbox_escape.is_some()
                    && card.id == request.id
                    && card.round == request.round
                    && card.state == "answered"
            })
            && record
                .and_then(|item| item.get("answeredChoiceId"))
                .and_then(Value::as_str)
                == Some(request.choice());
        if !confirmed {
            return AnswerDelivery::Uncertain("The answer didn't match the command card.".into());
        }
    }
    let closed = matches!(state, Some("answered" | "expired" | "withdrawn"))
        || matches!(code, Some("not_found" | "elicitation_expired"));
    if taken || closed {
        // The vault and approval dialogs use the same settled-card explanations.
        return match answered(bytes) {
            Ok((answer, _)) => AnswerDelivery::Settled(answer),
            Err(reason) => AnswerDelivery::Uncertain(reason),
        };
    }
    if reply.get("ok").and_then(Value::as_bool) == Some(false) || code.is_some() {
        return match answered(bytes) {
            Ok((Answered::Closed(reason), _)) => AnswerDelivery::NotTaken(reason),
            _ => unreachable!("a decoded refusal is not a taken answer"),
        };
    }
    AnswerDelivery::Uncertain("Approval reply did not give an outcome.".into())
}

/// Sends the same frozen answer as `send_answer`, retaining the call's
/// delivery evidence for the approval dialog. `write` goes to the computer
/// whose list holds the card: this one, or a paired one over its link.
pub async fn send_answer_classified(write: &Write, answer: &AnswerRequest) -> AnswerDelivery {
    if answer.checks_command() {
        // A paired computer judges the answer by its own clock, which the
        // read before the answer has just told.
        let told = std::sync::OnceLock::new();
        return sandbox_escape::after_check(
            answer,
            || async {
                let (card, clock) = sandbox_escape::read_again(write, &answer.id).await?;
                if let Some(clock) = clock {
                    let _ = told.set(clock);
                }
                Ok(card)
            },
            || match told.get() {
                Some(clock) => clock.their_time(std::time::Instant::now()),
                None => super::asks::now_ms(),
            },
            || send_classified(write, answer),
        )
        .await;
    }
    send_classified(write, answer).await
}

/// Sends a fleet card's one choice exactly as frozen, once, and gives back
/// the transport's own result, so a choice proven never to have left can
/// be told from every other outcome
/// ([`crate::fleet_secret_card::local::replies::chosen`]).
pub async fn send_fleet_choice(
    write: &Write,
    answer: &AnswerRequest,
) -> Result<Vec<u8>, CallError> {
    write
        .send(
            Op::ConsentAnswer,
            answer.body.clone(),
            subc_client_rs::CallOptions {
                timeout: answer.timeout(),
                ..call_options()
            },
        )
        .await
}

/// The words for Approvals' refusal `code` of an answer, as the dialog
/// shows them for any card: never the service's own message.
pub(crate) fn answer_refusal_words(code: &str, detail: Option<&Value>) -> String {
    match code {
        "not_found" => "This approval is gone.".to_string(),
        "elicitation_presence_required" => PRESENCE_REQUIRED.to_string(),
        "elicitation_card_changed" => PICKS_CHANGED.to_string(),
        "elicitation_pick_invalid" => PICKS_REFUSED.to_string(),
        _ => super::refusal_words(detail, "The answer was not taken.").into(),
    }
}

async fn send_classified(write: &Write, answer: &AnswerRequest) -> AnswerDelivery {
    match write
        .send(
            Op::ConsentAnswer,
            answer.body.clone(),
            subc_client_rs::CallOptions {
                timeout: answer.timeout(),
                ..call_options()
            },
        )
        .await
    {
        Ok(bytes) if answer.is_command() => classify_answer(&bytes, Some(answer)),
        Ok(bytes) => classified_answer(&bytes),
        Err(error) => classified_answer_error(&error),
    }
}

pub fn classified_answer_error(error: &CallError) -> AnswerDelivery {
    if let CallError::Module(refusal) = error
        && let Some(delivery) = command_refusal(&refusal.code)
    {
        if matches!(delivery, AnswerDelivery::CommandNotHere) {
            describe_answer(error);
        }
        return delivery;
    }
    let reason = describe_answer(error);
    if super::maybe_sent(error) {
        AnswerDelivery::Uncertain(reason)
    } else if matches!(error, CallError::Module(refusal) if refusal.code == "elicitation_expired") {
        AnswerDelivery::Settled(Answered::Closed(reason))
    } else {
        AnswerDelivery::NotTaken(reason)
    }
}

fn command_refusal(code: &str) -> Option<AnswerDelivery> {
    match code {
        sandbox_escape::CHECK_REFUSED => {
            crate::log_line!("cingulate {}: {code}", Op::ConsentAnswer.name());
            Some(AnswerDelivery::CommandCheckRefused)
        }
        "peer_build_not_production" => Some(AnswerDelivery::CommandNotHere),
        _ => None,
    }
}

async fn send_answer_with<F, Fut>(
    answer: &AnswerRequest,
    call: F,
) -> Result<(Answered, Option<Card>), String>
where
    F: FnOnce(Vec<u8>) -> Fut,
    Fut: std::future::Future<Output = Result<Vec<u8>, String>>,
{
    let bytes = call(answer.body.clone()).await?;
    answered(&bytes)
}

#[cfg(test)]
mod desktop_vault_tests;
#[cfg(test)]
mod flow_install_tests;
#[cfg(test)]
mod picks_tests;
#[cfg(test)]
mod recovery_passkey_tests;
#[cfg(test)]
mod session_tests;
#[cfg(test)]
mod spend_tests;
#[cfg(test)]
mod unknown_kind_tests;

#[cfg(test)]
mod elsewhere_tests;

#[cfg(test)]
mod grant_tests;

#[cfg(any(test, feature = "test-support"))]
pub mod tests {
    #[cfg(test)]
    fn preview_fixture(dir: &str, name: &str) -> serde_json::Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures")
            .join(dir)
            .join(format!("{name}.json"));
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    }

    /// A command card read again before its answer goes out declares what
    /// the list declares now, whole: the fleet cards' feature last, and only
    /// while the app answers those cards. Nothing else about the read
    /// changes.
    #[tokio::test]
    async fn a_command_card_read_again_declares_what_the_list_declares() {
        use crate::wire::conn::{PairedError, PairedFuture, PairedLink, PairedStream};
        use std::sync::Mutex;
        struct Reading(Mutex<Vec<Value>>, Vec<u8>);
        impl PairedLink for Reading {
            fn call(
                &self,
                module: &'static str,
                body: Vec<u8>,
                _: Duration,
            ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
                assert_eq!(module, "cingulate");
                self.0
                    .lock()
                    .unwrap()
                    .push(serde_json::from_slice(&body).unwrap());
                let reply = self.1.clone();
                Box::pin(async move { Ok(reply) })
            }
            fn watch(
                &self,
                _: &'static str,
                _: &'static str,
                _: Vec<u8>,
                _: Duration,
            ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
                panic!("reading a card opens no watch")
            }
        }
        let served = vector(fixture!("sandbox-escape-v1/cases.json"));
        let record = &served["desktop-get"]["reply"]["result"];
        let id = record["elicitationId"].as_str().unwrap();
        for (on, declared) in [
            (
                false,
                serde_json::json!([
                    "option-group",
                    "secret-use-approval",
                    "sandbox-escape-approval",
                    "vault-access-approval",
                    "sandbox-escape-always",
                    "transient-preview",
                    "transient-preview-once",
                    "option-presence",
                    "vault-recovery-passkey",
                    "grant-card",
                    "grant-card-groups",
                    "grant-card-secrets",
                    "grant-card-batch",
                    "flow-install-grants",
                    "flow-install-entry-statements",
                    "flow-install-fleet-statements",
                    "served-time",
                    "secret-rule-port"
                ]),
            ),
            (
                true,
                serde_json::json!([
                    "option-group",
                    "secret-use-approval",
                    "sandbox-escape-approval",
                    "vault-access-approval",
                    "sandbox-escape-always",
                    "transient-preview",
                    "transient-preview-once",
                    "option-presence",
                    "vault-recovery-passkey",
                    "grant-card",
                    "grant-card-groups",
                    "grant-card-secrets",
                    "grant-card-batch",
                    "flow-install-grants",
                    "flow-install-entry-statements",
                    "flow-install-fleet-statements",
                    "served-time",
                    "secret-rule-port",
                    "secret-use-envelope",
                    "grant-card-alternatives"
                ]),
            ),
        ] {
            let _set = crate::fleet_secret_card::switched_for_tests(on);
            let link = Arc::new(Reading(
                Mutex::default(),
                serde_json::to_vec(&served["desktop-get"]["reply"]).unwrap(),
            ));
            let write = Write::new(
                Conn::Paired {
                    fingerprint: "workshop".into(),
                    name: None,
                    link: link.clone(),
                },
                Arc::default(),
            );
            let (read, _) = sandbox_escape::read_again(&write, id).await.unwrap();
            assert_eq!(read, card(record).unwrap(), "on {on}");
            assert_eq!(
                *link.0.lock().unwrap(),
                [serde_json::json!({
                    "method": "consent.get",
                    "params": {"elicitationId": id, "clientFeatures": declared},
                })],
                "on {on}"
            );
        }
    }

    /// Approvals' v1.9 fleet cards, the ones this app reads: a v4 API key, a
    /// local v2 sudo password and a local v2 ssh key, each naming the
    /// computer whose vault filed it. They read as fleet cards, never as
    /// this computer's own secret-use or vault-access cards, so no ordinary
    /// Allow takes them. The app's list declares `secret-use-envelope` only
    /// while the app answers these cards; a reader without it is shown none
    /// of them. Every statement Approvals refuses at filing reads as
    /// nothing.
    #[test]
    fn shared_key_statements_are_hidden_and_not_read_as_local_access() {
        use crate::fleet_secret_card::samples;
        use crate::wire::vault_cards::VaultCard;
        let read = |file: &str| preview_fixture("secret-use-fleet-statements-v1.9", file);
        for (on, declared) in [
            (
                false,
                serde_json::json!([
                    "option-group",
                    "secret-use-approval",
                    "sandbox-escape-approval",
                    "vault-access-approval",
                    "sandbox-escape-always",
                    "transient-preview",
                    "transient-preview-once",
                    "option-presence",
                    "vault-recovery-passkey",
                    "grant-card",
                    "grant-card-groups",
                    "grant-card-secrets",
                    "grant-card-batch",
                    "flow-install-grants",
                    "flow-install-entry-statements",
                    "flow-install-fleet-statements",
                    "served-time",
                    "secret-rule-port"
                ]),
            ),
            (
                true,
                serde_json::json!([
                    "option-group",
                    "secret-use-approval",
                    "sandbox-escape-approval",
                    "vault-access-approval",
                    "sandbox-escape-always",
                    "transient-preview",
                    "transient-preview-once",
                    "option-presence",
                    "vault-recovery-passkey",
                    "grant-card",
                    "grant-card-groups",
                    "grant-card-secrets",
                    "grant-card-batch",
                    "flow-install-grants",
                    "flow-install-entry-statements",
                    "flow-install-fleet-statements",
                    "served-time",
                    "secret-rule-port",
                    "secret-use-envelope",
                    "grant-card-alternatives",
                    "secret-hour",
                    "grant-hour",
                    "secret-sign-in"
                ]),
            ),
        ] {
            let _set = crate::fleet_secret_card::switched_for_tests(on);
            assert_eq!(serde_json::json!(list_features()), declared, "on {on}");
        }
        let (cards, next, bad) =
            page(&serde_json::to_vec(&read("older-reader-list")["reply"]).unwrap()).unwrap();
        assert!(cards.is_empty() && next.is_none() && bad.is_empty());
        assert_eq!(
            read("older-reader-get")["reply"]["error"]["code"],
            "elicitation_not_found"
        );
        assert_eq!(
            read("older-reader-answer")["reply"]["error"]["code"],
            "elicitation_secret_use_envelope_required"
        );
        for (case, name, version) in [
            (
                "local-v2-ssh",
                "Study computer",
                "ck-secret-local-use-statement/v2",
            ),
            ("v4", "Study computer", "ck-secret-use-statement/v4"),
            (
                "local-v2",
                "Study computer",
                "ck-secret-local-use-statement/v2",
            ),
        ] {
            let body = read(&format!("{case}-get"));
            let raw = &body["reply"]["result"];
            assert_eq!(
                raw["elicitationId"],
                read(&format!("{case}-filing"))["reply"]["result"]["elicitation_id"]
            );
            let secret = &raw["secretUse"];
            let computer = &secret["computer"];
            assert_eq!(computer["name"], name);
            let statement = samples::statement(raw);
            assert_eq!(statement["v"], version);
            assert_eq!(statement["mode"], "fleet");
            assert_eq!(statement["member_id"], computer["member_id"]);
            assert_ne!(
                statement["member_id"],
                format!("fed-computer:{}", computer["machine_id"].as_str().unwrap())
            );
            assert!(statement.get("asking_member_id").is_none());
            let read_card = card(raw).unwrap();
            match &read_card.vault {
                Some(Ok(VaultCard::FleetSecretUse(fleet))) => {
                    assert_eq!(fleet.computer.name, name);
                    assert_eq!(fleet.item.decoded.asking_member_id, None);
                }
                other => panic!("{case}: {other:?}"),
            }
            assert!(read_card.fleet.is_some());
            assert!(crate::vault_access_view::access(read_card.vault.as_ref()).is_none());
            assert!(
                crate::wire::vault_answer::VaultAnswer::new(
                    &read_card,
                    "allow",
                    &[statement["request_id"].as_str().unwrap().to_owned()],
                    Some(crate::wire::vault_approval::Duration::Once),
                    read_card.created_at,
                    &crate::wire::vault_approval::Authority::Confirm(
                        crate::wire::vault_approval::CONFIRMING.into()
                    ),
                )
                .is_err(),
                "{case}: not this computer's own grant"
            );
            let refused = read(&format!("{case}-filing-refusals"));
            let cases = refused["cases"].as_array().unwrap();
            assert_eq!(cases.len(), if case == "local-v2" { 3 } else { 4 });
            match case {
                "local-v2-ssh" => {
                    assert_eq!(statement["use"], "ssh_sign");
                    assert_eq!(statement["durations"], serde_json::json!(["once"]));
                    assert_eq!(cases[3]["case"], "hour-duration");
                }
                "v4" => {
                    assert_eq!(
                        statement["durations"],
                        serde_json::json!(["once", "session"])
                    );
                    assert_eq!(cases[3]["case"], "permanent-duration");
                }
                _ => assert_eq!(statement["use"], "sudo_password"),
            }
            for entry in cases {
                assert_eq!(
                    entry["request"]["reply"]["error"]["code"],
                    "elicitation_invalid_request"
                );
                let filed = samples::decode(
                    entry["request"]["params"]["secret_use"]["items"][0]["statement_b64url"]
                        .as_str()
                        .unwrap(),
                );
                let refused = card(&samples::with_statement(raw, &filed)).unwrap();
                assert!(
                    matches!(refused.vault, Some(Err(_))),
                    "{case}: {}",
                    entry["case"]
                );
                assert!(refused.fleet.is_some());
            }
        }
    }

    /// Approvals' v1.7 fleet cards whose v4 statement takes one of the flat
    /// destination forms, and a card the issuing vault files for an
    /// Alfonso's worker. Each reads as the fleet card it is, its use in its
    /// own form; the worker's card names the worker's Alfonso from the
    /// served subject. The earlier recordings of the same forms, filed by
    /// the coding tools, decode the same way and stay controls only.
    #[test]
    fn shared_key_flat_and_vault_filed_cards_read_as_the_extended_card() {
        use crate::wire::secret_rule::Rule;
        use crate::wire::vault_cards::{SecretUse, VaultCard};
        let read = |file: &str| preview_fixture("secret-use-fleet-statements-v1.9", file);
        let fleet_use = |card: &Card| match &card.vault {
            Some(Ok(VaultCard::FleetSecretUse(fleet))) => fleet.item.decoded.clone(),
            other => panic!("{}: {other:?}", card.id),
        };
        let signed = |raw: &serde_json::Value| -> serde_json::Value {
            let statement = crate::fleet_secret_card::samples::statement(raw);
            assert_eq!(statement["v"], "ck-secret-use-statement/v4");
            assert_eq!(statement["mode"], "fleet");
            assert!(statement.get("asking_member_id").is_none());
            statement
        };
        let extended_body = read("v4-get");
        let extended_raw = &extended_body["reply"]["result"];
        assert!(signed(extended_raw)["use"]["rules"].is_array());
        let extended = card(extended_raw).unwrap();
        assert_eq!(
            fleet_use(&extended).use_,
            SecretUse::ApiKey {
                rules: vec![Rule::of("*.example.test", "/repos/a")],
                location: "header:X-Api-Key".into(),
                methods: Vec::new(),
            }
        );
        for (case, use_, decoded) in [
            (
                "v4-flat-host",
                serde_json::json!({"host": "api.example.test", "location": "authorization_bearer", "path_prefix": ""}),
                SecretUse::ApiKey {
                    rules: vec![Rule::of("api.example.test", "")],
                    location: "authorization_bearer".into(),
                    methods: Vec::new(),
                },
            ),
            (
                "v4-flat-prefix",
                serde_json::json!({"host": "api.example.test", "location": "header:X-Api-Key", "path_prefix": "/repos/a"}),
                SecretUse::ApiKey {
                    rules: vec![Rule::of("api.example.test", "/repos/a")],
                    location: "header:X-Api-Key".into(),
                    methods: Vec::new(),
                },
            ),
            (
                "v4-flat-login",
                serde_json::json!({"origin": "https://login.example.test"}),
                SecretUse::Login {
                    origins: vec!["https://login.example.test".into()],
                },
            ),
        ] {
            let body = read(&format!("{case}-get"));
            let raw = &body["reply"]["result"];
            assert_eq!(
                raw["elicitationId"],
                read(&format!("{case}-filing"))["reply"]["result"]["elicitation_id"]
            );
            assert_eq!(signed(raw)["use"], use_, "{case}");
            let flat = card(raw).unwrap();
            assert_eq!(fleet_use(&flat).use_, decoded, "{case}");
            // Everything else about the two filings is the same.
            assert_eq!(fleet_use(&flat).durations, fleet_use(&extended).durations);
            assert_eq!(flat.agent, extended.agent, "{case}");
            assert_eq!(flat.requester, extended.requester, "{case}");
            // The coding tools' earlier recording of the same form decodes
            // to the same use: a control, never a card Allow may follow.
            let earlier =
                card(
                    &crate::fleet_secret_card::samples::historical(
                        preview_fixture("secret-use-fleet-statements-v1.4", &format!("{case}-get"))
                            ["reply"]["result"]
                            .clone(),
                    ),
                )
                .unwrap();
            assert_eq!(fleet_use(&earlier).use_, decoded, "{case}");
            assert_eq!(
                earlier.fleet.as_deref().unwrap().requester_label(),
                Some(&serde_json::json!("reserved:aft"))
            );
        }

        let body = read("vault-worker-get");
        let raw = &body["reply"]["result"];
        assert_eq!(raw["requesterLabel"], "reserved:claustrum");
        for filed in ["vault-worker-filing", "vault-worker-resend"] {
            assert_eq!(
                read(filed)["reply"]["result"]["elicitation_id"],
                raw["elicitationId"],
                "{filed}"
            );
        }
        assert_eq!(signed(raw)["scope"]["kind"], "worker");
        let vault_filed = card(raw).unwrap();
        assert_eq!(vault_filed.agent.as_deref(), Some("agent-A"));
        assert_eq!(vault_filed.subject.as_deref(), Some("Cedar"));
        assert!(vault_filed.via_worker);
        assert_eq!(vault_filed.requester, crate::module_names::CLAUSTRUM);
        let worker = fleet_use(&vault_filed);
        assert_eq!(worker.agent_id.as_deref(), Some("agent-A"));
        assert_eq!(worker.scope.as_ref().unwrap().kind, "worker");
        assert_eq!(
            worker.use_,
            fleet_use(&card(&read("v4-flat-host-get")["reply"]["result"]).unwrap()).use_
        );
    }

    #[test]
    fn shared_key_receipts_and_refusals() {
        use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
        let read = |file: &str| preview_fixture("secret-use-fleet-statements-v1.3", file);
        for (case, duration, lifetime) in [
            ("local-v2-ssh", "once", 600000_i64),
            ("local-v2", "once", 600000_i64),
            ("v4", "session", 86400000_i64),
            ("v4-flat-host", "session", 86400000_i64),
            ("v4-flat-prefix", "once", 600000_i64),
            ("v4-flat-login", "once", 600000_i64),
        ] {
            let body = read(&format!("{case}-answer"));
            let params = &body["params"];
            let envelope: serde_json::Value = serde_json::from_slice(
                &URL_SAFE_NO_PAD
                    .decode(params["envelope_b64url"].as_str().unwrap())
                    .unwrap(),
            )
            .unwrap();
            let fp = envelope["device_fingerprint"].as_str().unwrap();
            assert_eq!(fp.len(), 64);
            assert!(
                fp.bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            );
            assert_eq!(envelope["duration"], duration);
            // The signed answer covers the statement the card served.
            let served = read(&format!("{case}-get"));
            assert_eq!(
                envelope["items"][0]["statement_sha256"].as_str().unwrap(),
                crate::wire::vault_approval::statement_sha256(
                    served["reply"]["result"]["secretUse"]["items"][0]["statement_b64url"]
                        .as_str()
                        .unwrap()
                )
                .unwrap(),
                "{case}"
            );
            assert_eq!(
                envelope["grant_expires_at_ms"].as_i64().unwrap()
                    - envelope["issued_at_ms"].as_i64().unwrap(),
                lifetime
            );
            let receipt = read(&format!("{case}-requester-get"));
            for name in ["envelope_b64url", "signature_b64url"] {
                assert!(params[name].is_string());
                assert_eq!(
                    receipt["reply"]["result"][format!("secret_use_{name}")],
                    params[name]
                );
            }
            assert!(matches!(
                classified_answer(&serde_json::to_vec(&body["reply"]).unwrap()),
                AnswerDelivery::Settled(Answered::Taken)
            ));
        }
        let replies = preview_fixture("secret-use-envelope-v1.1", "fleet-answer-refusals");
        let rows = replies["cases"].as_array().unwrap();
        assert_eq!(rows.len(), 6);
        for row in rows {
            let reply = &row["answer"]["reply"];
            assert_eq!(reply["error"]["code"], "elicitation_invalid_answer");
            assert!(matches!(
                classified_answer(&serde_json::to_vec(reply).unwrap()),
                AnswerDelivery::NotTaken(_)
            ));
        }
    }

    #[test]
    fn applying_approvals_reports_card_and_status_changes_but_still_records_observations() {
        let mut approvals = Approvals::default();
        let card = app_control_card();
        let all = || Update::All(vec![card.clone()]);
        let failed = || Update::Failed("The approval read timed out.".into());
        assert!(approvals.apply(all()), "first read");
        let observed = approvals.observed[&card.id];
        assert!(!approvals.apply(all()), "same snapshot");
        assert_ne!(approvals.observed[&card.id], observed);
        let observed = approvals.observed[&card.id];
        assert!(!approvals.apply(Update::Changed(Box::new(card.clone()))));
        assert_ne!(approvals.observed[&card.id], observed);

        let mut changed = card.clone();
        changed.prompt.push('?');
        assert!(approvals.apply(Update::Changed(Box::new(changed))));
        assert!(approvals.apply(all()), "replace changed card in a snapshot");
        assert!(approvals.apply(failed()), "failure keeps the cards");
        assert_eq!(approvals.cards[&card.id], card);
        assert!(!approvals.apply(failed()), "same failure");
        assert!(approvals.apply(all()), "success clears failure");
        assert!(approvals.apply(Update::All(vec![])), "emptied list");
        assert!(!approvals.apply(Update::All(vec![])), "same empty list");
        assert!(!approvals.apply(Update::Removed(card.id.clone())));
        assert!(approvals.apply(all()));
        assert!(approvals.apply(Update::Removed(card.id.clone())));
        let mut ended = card.clone();
        ended.state = "answered".into();
        assert!(!approvals.apply(Update::Changed(Box::new(ended.clone()))));
        assert!(approvals.apply(all()));
        assert!(approvals.apply(Update::Changed(Box::new(ended))));

        let mut empty = Approvals::default();
        assert!(empty.apply(Update::All(vec![])), "first read is empty");
    }

    macro_rules! served_code {
        ($name:ident, $path:literal, $script:literal, $run:expr) => {
            #[test]
            fn $name() {
                let reply = vector(fixture!($path));
                let decoded = card(&reply).unwrap();
                assert_eq!(reply["result"]["requesterName"], "Automations");
                assert_eq!(decoded.requester, "Automations");
                assert_eq!(
                    decoded.source,
                    Some(Source {
                        language: Some("javascript".into()),
                        text: $script.into()
                    })
                );
                assert_eq!(
                    decoded.dry_run,
                    $run.map(|summary: &str| DryRun::Structured {
                        summary: summary.into(),
                        would: Vec::new(),
                        problems: Vec::new()
                    })
                );
            }
        };
    }

    #[cfg(test)]
    const HOURLY: Option<&str> = Some(
        "In the last 24 hours it would have run 24 times, every hour; the dry run tried the newest 0.",
    );
    served_code!(
        new_install_serves_code_and_dry_run,
        "basal-flow-install-cards-served-v1.2/agent-new-desktop-get.json",
        "return 1;",
        HOURLY
    );
    served_code!(
        update_serves_its_new_source_and_dry_run,
        "basal-flow-install-cards-served-v1.2/agent-update-v2-desktop-get.json",
        "return 2;",
        Some(
            "In the last 24 hours it would have run 48 times, every 30 minutes; the dry run tried the newest 0."
        )
    );
    served_code!(
        install_with_secrets_serves_code_and_dry_run,
        "basal-flow-install-cards-served-v1.2/flow-secrets-phone-get.json",
        "return 1;",
        HOURLY
    );
    served_code!(
        long_explanation_keeps_code_and_dry_run_separate,
        "basal-flow-install-cards-served-v1.2/max-explanation-desktop-get.json",
        "return 1;",
        HOURLY
    );
    served_code!(
        operator_install_serves_code_and_dry_run,
        "basal-flow-install-cards-served-v1.2/operator-install-desktop-get.json",
        "return 1;",
        HOURLY
    );
    served_code!(
        package_serves_code_without_a_dry_run,
        "basal-flow-install-cards-served-v1.2/package-register-desktop-get.json",
        "return 1;",
        None::<&str>
    );
    served_code!(
        refiled_flow_serves_code_and_dry_run,
        "basal-flow-install-cards-served-v1.2/switch-refile-agent-desktop-get.json",
        "return 1;",
        HOURLY
    );

    /// Cingulate's sample of a desktop answer whose computer check was
    /// cancelled: the card stays pending and the answer can be given again.
    #[test]
    fn a_cancelled_computer_check_leaves_the_card_waiting_with_its_reason() {
        let cases: Value =
            serde_json::from_slice(fixture_bytes!("consent-card-picks-v1.1/cases.json")).unwrap();
        let body = serde_json::to_vec(&cases["desktop_cancelled"]["reply"]["body"]).unwrap();
        assert!(matches!(
            classified_answer(&body),
            AnswerDelivery::NotTaken(reason) if reason == PRESENCE_REQUIRED
        ));
    }

    #[test]
    fn older_description_cards_do_not_supply_source_or_dry_run() {
        for bytes in [
            fixture_bytes!("consent-card-explanations-v1/flow-install-app-get.json").as_slice(),
            fixture_bytes!("consent-card-explanations-v1/package-app-get.json").as_slice(),
        ] {
            let decoded = card(&serde_json::from_slice(bytes).unwrap()).unwrap();
            assert_eq!((decoded.source, decoded.dry_run), (None, None));
        }
    }

    #[test]
    fn malformed_display_members_do_not_produce_partial_code_or_a_partial_dry_run() {
        let mut json = vector(fixture!(
            "basal-flow-install-cards-served-v1.2/agent-new-desktop-get.json"
        ));
        json["result"]["source"]["language"] = 7.into();
        json["result"]["dryRunText"]["would"] = serde_json::json!(["read a file", 7]);
        let card = card(&json).unwrap();
        assert!(card.source.is_none());
        assert!(card.dry_run.is_none());
        assert!(card.can_grant());
    }

    #[test]
    fn a_refusal_without_a_closed_card_was_not_taken() {
        assert!(
            matches!(classified_answer(br#"{"ok":false,"code":"invalid_choice"}"#), AnswerDelivery::NotTaken(reason) if reason == "The answer was not taken.")
        );
    }

    #[test]
    fn an_unreadable_answer_may_have_arrived() {
        assert!(matches!(
            classified_answer(br#"{"result":{}}"#),
            AnswerDelivery::Uncertain(_)
        ));
        assert!(matches!(
            classified_answer(b"not json"),
            AnswerDelivery::Uncertain(_)
        ));
    }

    #[test]
    fn the_served_closed_answer_cases_still_settle_the_card() {
        for bytes in [
            fixture_bytes!("consent-phone-v1/answer-different-choice.json").as_slice(),
            fixture_bytes!("consent-phone-v1/answer-expired.json").as_slice(),
            fixture_bytes!("consent-phone-v1/answer-not-found.json").as_slice(),
        ] {
            assert!(matches!(
                classified_answer(bytes),
                AnswerDelivery::Settled(Answered::Closed(_))
            ));
        }
        assert!(matches!(
            classified_answer(fixture_bytes!(
                "consent-phone-v1/answer-already-answered.json"
            )),
            AnswerDelivery::Settled(Answered::Taken)
        ));
    }
    use super::*;

    fn vector(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    /// An update card names what will happen, then compares the new version
    /// with the approved one row by row; a new install says what it can do.
    /// Each reads the same from a get and from the pending list.
    #[test]
    fn flow_cards_carry_warnings_a_comparison_and_capabilities() {
        let read = |name: &str| {
            let got = card(&vector(
                &std::fs::read_to_string(format!(
                    "{}/../../fixtures/flow-card-structure-v1/{name}-desktop-get.json",
                    env!("CARGO_MANIFEST_DIR")
                ))
                .unwrap(),
            ))
            .unwrap();
            let (listed, _, unreadable) = page(
                &std::fs::read(format!(
                    "{}/../../fixtures/flow-card-structure-v1/{name}-desktop-list.json",
                    env!("CARGO_MANIFEST_DIR")
                ))
                .unwrap(),
            )
            .unwrap();
            assert!(unreadable.is_empty(), "{name}");
            assert_eq!(
                listed,
                std::slice::from_ref(&got),
                "{name}: the list reads as the get"
            );
            got
        };
        let update = read("update");
        assert_eq!(update.prompt, "Update module self-diagnosis to version 3?");
        assert_eq!(update.warnings.len(), 1);
        assert!(update.warnings[0].starts_with("synapse doesn't announce"));
        let comparison = update.comparison.expect("the update compares versions");
        assert_eq!(comparison.against, "version 2, which you approved");
        assert!(comparison.note.is_some());
        assert_eq!(
            comparison.rows,
            vec![
                Compared {
                    label: "Runs".into(),
                    change: Change::Changed {
                        before: Some("Every 15 minutes".into()),
                        after: "When the chosen module reports new findings, and every 6 hours"
                            .into(),
                    },
                },
                Compared {
                    label: "Can read".into(),
                    change: Change::Removed(
                        "Health findings of prefrontal, striatum, basal, synapse, broca and aft"
                            .into()
                    ),
                },
                Compared {
                    label: "Can read".into(),
                    change: Change::Added("Health findings and events of the chosen module".into()),
                },
                Compared {
                    label: "Can be set up for".into(),
                    change: Change::Changed {
                        before: Some("prefrontal, striatum, basal, synapse, broca, aft".into()),
                        after: "synapse".into(),
                    },
                },
                Compared {
                    label: "Script".into(),
                    change: Change::Changed {
                        before: None,
                        after: "New version. Source shows it.".into(),
                    },
                },
            ]
        );
        assert!(update.capabilities.is_empty());

        let install = read("install");
        assert_eq!(install.prompt, "Install module self-diagnosis?");
        assert!(install.warnings.is_empty() && install.comparison.is_none());
        let labels: Vec<&str> = install
            .capabilities
            .iter()
            .map(|(l, _)| l.as_str())
            .collect();
        assert_eq!(
            labels,
            [
                "Runs",
                "Can read",
                "Can change",
                "Wakes",
                "Can be set up for"
            ]
        );

        // A row that breaks its kind's rule is left out; an unknown kind of
        // change is kept as a plain row.
        let mut odd = vector(
            &std::fs::read_to_string(format!(
                "{}/../../fixtures/flow-card-structure-v1/update-desktop-get.json",
                env!("CARGO_MANIFEST_DIR")
            ))
            .unwrap(),
        );
        odd["result"]["comparison"]["rows"] = serde_json::json!([
            {"label": "A", "change": "added", "before": "x", "after": "y"},
            {"label": "B", "change": "renamed", "after": "b"},
            {"label": "C", "change": "renamed"},
        ]);
        let rows = card(&odd).unwrap().comparison.unwrap().rows;
        assert_eq!(
            rows,
            vec![Compared {
                label: "B".into(),
                change: Change::Other {
                    before: None,
                    after: Some("b".into()),
                },
            }]
        );
    }

    /// Cingulate's recorded flow and package cards carry their author's
    /// texts under Prefrontal's labels, line breaks kept, in a single card and
    /// in the pending list; a card without them, or with an empty one,
    /// has none.
    #[test]
    fn flow_and_package_cards_carry_their_authors_texts() {
        let get = vector(fixture!(
            "consent-card-explanations-v1/flow-install-app-get.json"
        ));
        let flow = card(&get["result"]).unwrap();
        assert_eq!(flow.kind, "flow_install");
        assert_eq!(flow.requester, "Agent Coordination");
        assert_eq!(
            flow.explanation,
            Some(AuthorText {
                label: "What the author says this flow does".into(),
                text: "Meadow Digest reads the agent's board each morning.\nIt sends a short \
                       summary to the inbox, including caf\u{e9} notes."
                    .into(),
            })
        );
        assert_eq!(
            flow.changes,
            Some(AuthorText {
                label: "What the author says changed".into(),
                text: "Version 2 groups open items by project.\nIt no longer sends a second \
                       evening summary."
                    .into(),
            })
        );
        let listed = vector(fixture!(
            "consent-card-explanations-v1/package-app-list-pending.json"
        ));
        let package = card(&listed["result"]["records"][0]).unwrap();
        assert_eq!(package.kind, "package");
        assert_eq!(package.requester, "Agent Coordination");
        assert_eq!(package.explanation, flow.explanation);
        assert_eq!(package.changes, flow.changes);

        let mut bare = get["result"].clone();
        bare.as_object_mut().unwrap().remove("changes");
        bare["explanation"]["text"] = "".into();
        let bare = card(&bare).unwrap();
        assert_eq!((bare.explanation, bare.changes), (None, None));
    }

    /// The sudo password card of Cingulate's `sealed-text-v1.1` samples, as
    /// the desktop reads it, for other modules' tests.
    pub fn sudo_password_card() -> Card {
        card(&vector(fixture!("sealed-text-v1.1/desktop-card-reply.json"))["result"]).unwrap()
    }

    /// One of the cards AFT, the module that runs an agent's commands, files
    /// to use a secret on this computer, from
    /// Cingulate's `local-secret-cards-served-v1.3` samples, as the desktop
    /// reads it, for other modules' tests: `sudo-typed` asks for a typed sudo
    /// password, `ssh-agent` to use a saved key and `git-fetch` saved
    /// credentials once, for an hour or for the session.
    pub fn aft_secret_card(case: &str) -> Card {
        let text = match case {
            "sudo-typed" => {
                fixture!("local-secret-cards-served-v1.3/sudo-typed-desktop-get-pending.json")
            }
            "ssh-agent" => {
                fixture!("local-secret-cards-served-v1.3/ssh-agent-desktop-get-pending.json")
            }
            "git-fetch" => {
                fixture!("local-secret-cards-served-v1.3/git-fetch-desktop-get-pending.json")
            }
            _ => panic!("no sample for {case}"),
        };
        card(&vector(text)).unwrap()
    }

    /// The app-control card of cingulate's `cerebellum-agent-permission-v1`
    /// vectors, for other modules' tests.
    pub fn app_control_card() -> Card {
        let get = vector(fixture!(
            "cerebellum-agent-permission-v1/worker-app-control-phone-get.json"
        ));
        card(&get["result"]).unwrap()
    }

    #[test]
    fn silence_line_survives_list_and_watch_envelopes() {
        let reply = vector(fixture!(
            "consent-card-no-answer-v1/operator-get-reply.json"
        ));
        let record = &reply["result"];
        let expected =
            Some("The flow stays disabled and keeps checking the grant in the background.");
        let list = serde_json::json!({"result": {"records": [record]}});
        let (cards, _, unreadable) = page(&serde_json::to_vec(&list).unwrap()).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        assert_eq!(cards[0].requester, "Automations");
        assert_eq!(
            cards[0].no_answer.as_deref(),
            expected,
            "list card lost noAnswer"
        );
        let update = serde_json::json!({"type": "changed", "card": record});
        let Item::Changed { card, .. } = item(&serde_json::to_vec(&update).unwrap()).unwrap()
        else {
            panic!("expected a changed card from the watch");
        };
        assert_eq!(card.requester, "Automations");
        assert_eq!(
            card.no_answer.as_deref(),
            expected,
            "watch card lost noAnswer"
        );
    }

    #[test]
    fn a_known_module_keeps_its_plain_name_on_a_card_without_one() {
        let mut get = vector(fixture!(
            "cerebellum-agent-permission-v1/worker-app-control-phone-get.json"
        ));
        let record = &mut get["result"];
        assert!(
            record
                .as_object_mut()
                .unwrap()
                .remove("requesterName")
                .is_some()
        );
        assert_eq!(record["requesterLabel"], "reserved:cerebellum");
        assert_eq!(card(record).unwrap().requester, "Browser and Computer Use");
        record["requesterName"] = "Cerebellum".into();
        assert_eq!(card(record).unwrap().requester, "Browser and Computer Use");
    }

    #[test]
    fn served_flow_decisions_name_automations_without_a_silence_field() {
        let body = fixture_bytes!("flow-decision-phone-v1/list-pending.json");
        let (cards, _, unreadable) = page(body).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        assert_eq!(cards.len(), 3);
        for card in cards {
            assert_eq!(card.kind, "flow_decision");
            assert_eq!(card.requester, "Automations");
            assert_eq!(card.no_answer, None);
        }
    }

    #[test]
    fn flow_decision_request_words_survive_card_decoding() {
        for (request, prompt, silence) in [
            (
                fixture!("flow-decision-phone-v1.4/decision-reconcile-request.json"),
                concat!(
                    "host-flow sent a call to Mock Service (post) at 2026-05-01 00:00 UTC, ",
                    "and then the connection closed before a reply came. Automations can't tell whether it took effect."
                ),
                Some(concat!(
                    "If you don't answer within a day, this run ends and the automation goes on with its next one. ",
                    "The interrupted step isn't repeated."
                )),
            ),
            (
                fixture!("flow-decision-phone-v1.4/decision-reenable-request.json"),
                concat!(
                    "Automations stopped host-flow at 2026-05-01 00:00 UTC ",
                    "because it reached its limit of 1 call per minute."
                ),
                None,
            ),
            (
                fixture!("flow-decision-phone-v1.4/decision-grant-lost-request.json"),
                concat!(
                    "host-flow stopped because Service Connections refused one of its permissions at ",
                    "2026-05-01 00:00 UTC. Check now tries the permission again. Keep disabled stops checking."
                ),
                Some(
                    "If you don't answer, Automations keeps checking in the background and changes nothing.",
                ),
            ),
            (
                fixture!("flow-decision-phone-v1.5/decision-reconcile-request.json"),
                "host-flow sent a call to Mock Service (post) at 2026-05-01 02:00 CEST, and then the connection closed before a reply came. Automations can't tell whether it took effect.",
                Some(
                    "If nobody decides within a day, this run ends and the automation goes on. Its next run may do the same step again.",
                ),
            ),
            (
                fixture!("flow-decision-phone-v1.5/decision-reconcile-once-request.json"),
                "host-flow sent a call to Mock Service (post) at 2026-05-01 02:00 CEST, and then the connection closed before a reply came. Automations can't tell whether it took effect.",
                Some("If nobody decides within a day, this run ends."),
            ),
            (
                fixture!("flow-decision-phone-v1.5/decision-reenable-request.json"),
                "Automations stopped host-flow at 2026-05-01 02:00 CEST because it reached its limit of 1 call per minute.",
                None,
            ),
            (
                fixture!("flow-decision-phone-v1.5/decision-grant-lost-request.json"),
                "host-flow stopped because Service Connections refused one of its permissions at 2026-05-01 02:00 CEST. Check now tries the permission again. Keep disabled stops checking.",
                Some(
                    "If you don't answer, Automations keeps checking in the background and changes nothing.",
                ),
            ),
        ] {
            let mut record = vector(request);
            // The desktop reads Cingulate's served records, not Basal's
            // filings. Supply the fields Cingulate adds or renames so the
            // test can check the words without pretending to record a reply.
            record["elicitationId"] = "test-card".into();
            record["state"] = "pending".into();
            if let Some(words) = record.as_object_mut().unwrap().remove("no_answer") {
                record["noAnswer"] = words;
            }
            let decoded = card(&record).unwrap();
            assert_eq!(decoded.kind, "flow_decision");
            assert_eq!(decoded.prompt, prompt);
            assert_eq!(decoded.no_answer.as_deref(), silence, "{prompt}");
        }
    }

    #[test]
    fn plexus_request_members_read_as_card_words_and_choices() {
        let mut request: Value = serde_json::from_slice(fixture_bytes!(
            "person-action-rules-v1.10/local-consent-request.json"
        ))
        .unwrap();
        assert_eq!(
            card(&request).err().as_deref(),
            Some("a card without its id")
        );
        // Only the approval service assigns a card id and state. Supply those
        // two members to exercise the reader on the fields the request shares.
        request["elicitationId"] = "test-card".into();
        request["state"] = "pending".into();
        let decoded = card(&request).unwrap();
        assert_eq!(decoded.kind, "consent");
        assert_eq!(decoded.title, "Post a message on Mock Chat");
        assert_eq!(
            decoded.prompt,
            "Allow Post a message to run once on Mock Chat with the arguments shown? It changes data in Mock Chat."
        );
        assert_eq!(decoded.target.as_deref(), Some("Mock Chat"));
        assert_eq!(decoded.target_kind.as_deref(), Some("service"));
        assert_eq!(decoded.default.as_deref(), Some("deny"));
        let preview = decoded.preview.unwrap();
        assert_eq!(preview.label, "Will send");
        assert_eq!(preview.text, "to: abc@example.com\ntext: hello");
        assert_eq!(
            decoded.facts,
            [
                ("Action".into(), "Post a message".into()),
                ("Effect".into(), "Changes data".into()),
            ]
        );
        let choices: Vec<_> = decoded
            .options
            .iter()
            .map(|choice| {
                (
                    choice.id.as_str(),
                    choice.effect.as_str(),
                    choice.label.as_str(),
                )
            })
            .collect();
        assert_eq!(
            choices,
            [
                ("approve", "grant", "Allow once"),
                (
                    "always_exact",
                    "grant",
                    "Always allow this Fonso to send mail to abc@example.com",
                ),
                (
                    "always_scope",
                    "grant",
                    "Always allow this Fonso to send mail to anyone at example.com",
                ),
                ("deny", "decline", "Don't allow"),
            ]
        );
    }

    #[test]
    fn a_list_reads_each_card_with_who_asks_and_its_options() {
        let list = fixture_bytes!("consent-phone-v1/other-list-pending.json");
        let (cards, next, unreadable) = page(list).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        assert_eq!(next, None);
        assert_eq!(cards.len(), 3);
        assert_eq!(
            [&cards[0], &cards[1], &cards[2]].map(|card| card.requester.as_str()),
            [
                "Agent Coordination",
                "Automations",
                "Browser and Computer Use",
            ]
        );
        let browser = &cards[2];
        assert_eq!(browser.title, "Allow browser access");
        assert_eq!(
            (browser.agent.as_deref(), browser.target.as_deref()),
            (Some("agent-alf"), Some("docs.example.org"))
        );
        assert_eq!(
            browser.facts[0],
            ("Origin".to_string(), "https://docs.example.org".to_string())
        );
        let ids: Vec<(&str, &str)> = browser
            .options
            .iter()
            .map(|o| (o.id.as_str(), o.effect.as_str()))
            .collect();
        assert_eq!(ids, [("allow_once", "grant"), ("deny", "decline")]);
        assert_eq!(
            (browser.default.as_deref(), browser.expires_at),
            (Some("deny"), Some(70000))
        );
        // A card from a module with no agent behind it is for no Alfonso.
        assert_eq!(cards[0].agent, None);
        // An unchanged list carries no records.
        assert!(
            page(fixture_bytes!("consent-phone-v1/list-unchanged.json"))
                .unwrap()
                .0
                .is_empty()
        );
    }

    /// A card's preview is what its action will send, read the way the phone
    /// reads it: present with both a label and some text, absent otherwise.
    #[test]
    fn a_card_reads_its_preview_when_it_carries_one() {
        let list = fixture_bytes!("consent-phone-v1/other-list-pending.json");
        let (cards, _, _) = page(list).unwrap();
        assert_eq!(
            cards[2].preview,
            Some(Preview {
                label: "Page preview".into(),
                text: "Documentation index".into(),
            })
        );
        // The flow install and the flow decision on the same page carry none.
        assert_eq!((&cards[0].preview, &cards[1].preview), (&None, &None));
        let mut record =
            serde_json::from_slice::<Value>(list).unwrap()["result"]["records"][2].clone();
        record["preview"]["text"] = Value::from("");
        assert_eq!(
            card(&record).unwrap().preview,
            None,
            "a preview with no text"
        );
        record.as_object_mut().unwrap().remove("preview");
        assert_eq!(
            card(&record).unwrap().preview,
            None,
            "a card with no preview"
        );
    }

    #[test]
    fn a_danger_option_reads_apart_with_its_detail() {
        let get = vector(fixture!(
            "cerebellum-agent-permission-v1/worker-app-control-phone-get.json"
        ));
        let card = card(&get["result"]).unwrap();
        assert_eq!(get["result"]["requesterName"], "Browser and Computer Use");
        assert_eq!(card.requester, "Browser and Computer Use");
        let danger: Vec<&str> = card
            .options
            .iter()
            .filter(|o| o.danger)
            .map(|o| o.id.as_str())
            .collect();
        assert_eq!(danger, ["computer_30m"]);
        assert_eq!(
            card.options[1].detail.as_deref(),
            Some("Covers every app, including taking over your mouse and keyboard.")
        );
        let declared = vector(fixture!(
            "danger-option-group-v1/list-pending-declared.json"
        ));
        // Reading declares the vault cards' features after the danger
        // options this sample records.
        let recorded = declared["request"]["clientFeatures"].as_array().unwrap();
        assert_eq!(
            serde_json::json!(LIST_FEATURES[..recorded.len()]),
            serde_json::json!(recorded)
        );
    }

    #[test]
    fn an_answer_names_the_option_and_reads_every_outcome() {
        let declared = vector(fixture!(
            "danger-option-group-v1/answer-danger-declared.json"
        ));
        let sent = &declared["request"];
        let params = answer_params(
            sent["elicitationId"].as_str().unwrap(),
            sent["choiceId"].as_str().unwrap(),
        );
        assert_eq!(&params, sent, "the app sends what cingulate recorded");
        let outcome = |file: &[u8]| answered(file).unwrap().0;
        assert_eq!(
            outcome(fixture_bytes!("consent-phone-v1/answer-success.json")),
            Answered::Taken
        );
        assert_eq!(
            outcome(fixture_bytes!(
                "consent-phone-v1/answer-already-answered.json"
            )),
            Answered::Taken
        );
        assert_eq!(
            outcome(fixture_bytes!(
                "consent-phone-v1/answer-different-choice.json"
            )),
            Answered::Closed(
                "This approval was already answered with \u{201c}Approve\u{201d}.".into()
            )
        );
        assert_eq!(
            outcome(fixture_bytes!("consent-phone-v1/answer-expired.json")),
            Answered::Closed("This approval expired before the answer.".into())
        );
        assert_eq!(
            outcome(fixture_bytes!("consent-phone-v1/answer-not-found.json")),
            Answered::Closed("This approval is gone.".into())
        );
    }

    #[test]
    fn the_watch_rereads_then_follows_changes_and_removals_by_cursor() {
        let watched = vector(fixture!("consent-watch-pending-v1/live-request.json"));
        assert_eq!(watched["method"], "consent.watch_pending");
        let item = |file: &[u8]| item(file).unwrap();
        assert_eq!(
            item(fixture_bytes!(
                "consent-watch-pending-v1/live-01-reread.json"
            )),
            Item::Reread
        );
        assert_eq!(
            item(fixture_bytes!(
                "consent-watch-pending-v1/stale-cursor-reread.json"
            )),
            Item::Reread
        );
        let mut approvals = Approvals::default();
        approvals.apply(Update::All(Vec::new()));
        let Item::Changed { card, cursor, .. } = item(fixture_bytes!(
            "consent-watch-pending-v1/live-02-created.json"
        )) else {
            panic!("a change")
        };
        approvals.apply(Update::Changed(card));
        assert_eq!(approvals.cards.keys().collect::<Vec<_>>(), ["el_1"]);
        // The cursor is sent back exactly as it came, to replay what was missed.
        let replay = vector(fixture!("consent-watch-pending-v1/replay-request.json"));
        assert_eq!(cursor["instance"], replay["params"]["cursor"]["instance"]);
        let Item::Changed { card, .. } = item(fixture_bytes!(
            "consent-watch-pending-v1/live-03-answered.json"
        )) else {
            panic!("a change")
        };
        approvals.apply(Update::Changed(card));
        assert!(
            approvals.cards.is_empty(),
            "an answered card is no longer waiting"
        );
        let Item::Removed { id, .. } = item(fixture_bytes!(
            "consent-watch-pending-v1/live-06-pruned.json"
        )) else {
            panic!("a removal")
        };
        assert_eq!(id, "el_1");
    }
}

#[cfg(test)]
mod sealed_tests {
    use super::super::sealed::{SecretText, seal};
    use super::*;
    use hpke::rand_core::SeedableRng;
    use rand_chacha::ChaCha20Rng;

    fn sample() -> Value {
        serde_json::from_str(fixture!("sealed-text-v1/desktop-card-reply.json")).unwrap()
    }

    fn sealed(card: &Card) -> SealedInput {
        let Input::SealedText(spec) = &card.inputs[0] else {
            panic!("supported input")
        };
        seal(
            spec,
            &card.id,
            card.round,
            SecretText::new("invented-sudo-password".into()),
            &mut ChaCha20Rng::from_seed([42; 32]),
        )
        .unwrap()
    }

    #[test]
    fn desktop_and_phone_sealed_cards_and_readbacks_decode() {
        for (bytes, supplied) in [
            (
                fixture_bytes!("sealed-text-v1/desktop-card-reply.json").as_slice(),
                false,
            ),
            (
                fixture_bytes!("sealed-text-v1/phone-card-reply.json").as_slice(),
                false,
            ),
            (
                fixture_bytes!("sealed-text-v1/desktop-read-back-reply.json").as_slice(),
                true,
            ),
            (
                fixture_bytes!("sealed-text-v1/phone-read-back-reply.json").as_slice(),
                true,
            ),
        ] {
            let wrapped: Value = serde_json::from_slice(bytes).unwrap();
            for value in [&wrapped, &wrapped["result"]] {
                let card = card(value).unwrap();
                assert_eq!(
                    (card.id.as_str(), card.round, card.input_supplied),
                    ("el_1", 0, supplied)
                );
                assert!(card.can_grant());
                let [Input::SealedText(input)] = card.inputs.as_slice() else {
                    panic!("one sealed field")
                };
                assert_eq!(
                    (input.id.as_str(), input.label.as_str(), input.max_bytes),
                    ("password", "Sudo password", 64)
                );
                assert!(value.get("answer_inputs").is_none());
                assert!(value.get("input_released").is_none());
            }
        }
    }

    /// The cards AFT, the module that runs an agent's commands, files to use
    /// a secret on this computer, as Cingulate serves
    /// them, read the same from a full read, a single read and the watch.
    /// A typed card's Send seals the typed text and can't go without it; a
    /// card for a saved key or credentials grants with the chosen duration
    /// and no input; Decline never carries an input.
    #[test]
    fn aft_local_secret_cards_read_and_answer() {
        let set = |name: &str| -> Vec<u8> {
            std::fs::read(format!(
                "{}/../../fixtures/local-secret-cards-served-v1.3/{name}",
                env!("CARGO_MANIFEST_DIR")
            ))
            .unwrap()
        };
        let durations = ["once", "hour", "session", "decline"];
        for (case, choices, field) in [
            ("sudo-typed", &["send", "decline"][..], Some("password")),
            (
                "ssh-passphrase",
                &["send", "decline"][..],
                Some("passphrase"),
            ),
            ("ssh-agent", &durations[..], None),
            ("git-push", &durations[..], None),
            ("git-fetch", &durations[..], None),
        ] {
            let got: Value =
                serde_json::from_slice(&set(&format!("{case}-desktop-get-pending.json"))).unwrap();
            let card = card(&got).unwrap();
            let (listed, next, unreadable) =
                page(&set(&format!("{case}-desktop-list-pending.json"))).unwrap();
            assert!(unreadable.is_empty() && next.is_none(), "{case}");
            assert_eq!(
                listed,
                std::slice::from_ref(&card),
                "{case}: the list reads as the card"
            );
            let Item::Changed { card: watched, .. } =
                item(&set(&format!("{case}-watch-created.json"))).unwrap()
            else {
                panic!("{case}: a created card")
            };
            assert_eq!(*watched, card, "{case}: the watch reads as the card");

            assert_eq!(
                (card.state.as_str(), card.requester.as_str()),
                ("pending", crate::module_names::AFT)
            );
            assert_eq!(card.subject.as_deref(), Some("ALF"), "{case}");
            assert!(!card.prompt.is_empty() && !card.facts.is_empty(), "{case}");
            // The vault's ssh statements carry no purpose from the agent, so
            // an ssh card has no line quoting one; sudo and git cards still do.
            let quotes_agent = card
                .facts
                .iter()
                .any(|(label, _)| label == "The Fonso says");
            assert_eq!(quotes_agent, !case.starts_with("ssh-"), "{case}");
            let ids: Vec<&str> = card.options.iter().map(|o| o.id.as_str()).collect();
            assert_eq!(ids, choices, "{case}");
            assert!(card.can_grant(), "{case}");
            let params = |request: &AnswerRequest| -> Value {
                serde_json::from_slice::<Value>(&request.body).unwrap()["params"].clone()
            };
            let declined = AnswerRequest::new(&card, "decline", Vec::new()).unwrap();
            assert_eq!(params(&declined)["choiceId"], "decline");
            assert!(params(&declined).get("inputs").is_none(), "{case}");
            match field {
                Some(field) => {
                    let [Input::SealedText(spec)] = card.inputs.as_slice() else {
                        panic!("{case}: one sealed field")
                    };
                    assert_eq!(spec.id, field);
                    assert!(
                        AnswerRequest::new(&card, "send", Vec::new()).is_err(),
                        "{case}: Send needs the typed text"
                    );
                    let sent = AnswerRequest::new(&card, "send", vec![sealed(&card)]).unwrap();
                    let sent = params(&sent);
                    assert_eq!(sent["choiceId"], "send");
                    assert_eq!(sent["inputs"][0]["id"], field);
                    assert!(sent["inputs"][0]["ciphertext"].is_string());
                }
                None => {
                    assert!(card.inputs.is_empty(), "{case}");
                    for choice in ["once", "hour", "session"] {
                        let granted = AnswerRequest::new(&card, choice, Vec::new()).unwrap();
                        assert_eq!(params(&granted)["choiceId"], choice);
                        assert!(params(&granted).get("inputs").is_none(), "{case}");
                    }
                }
            }
        }
    }

    #[test]
    fn unknown_suite_blocks_grants() {
        let mut value = sample();
        value["result"]["inputs"][0]["hpke"]["suite"] = "future-suite".into();
        let card = card(&value).unwrap();
        assert!(!card.can_grant(), "an unknown suite must block grants");
        assert!(AnswerRequest::new(&card, "allow_once", Vec::new()).is_err());
        assert!(AnswerRequest::new(&card, "deny", Vec::new()).is_ok());
    }

    #[test]
    fn unknown_kind_wrong_card_and_malformed_inputs_still_allow_decline() {
        let mut mutations = Vec::new();
        let mut value = sample();
        value["result"]["inputs"][0]["kind"] = "future-kind".into();
        mutations.push(value);
        let mut value = sample();
        value["result"]["kind"] = "package".into();
        mutations.push(value);
        for input in [Value::Null, serde_json::json!([{}]), serde_json::json!({})] {
            let mut value = sample();
            value["result"]["inputs"] = input;
            mutations.push(value);
        }
        let mut value = sample();
        let second = value["result"]["inputs"][0].clone();
        value["result"]["inputs"]
            .as_array_mut()
            .unwrap()
            .push(second);
        mutations.push(value);
        for mut value in mutations {
            let card = card(&value).unwrap();
            assert!(!card.can_grant());
            assert!(AnswerRequest::new(&card, "allow_once", Vec::new()).is_err());
            let request = AnswerRequest::new(&card, "deny", Vec::new()).unwrap();
            let request: Value = serde_json::from_slice(&request.body).unwrap();
            assert!(request["params"].get("inputs").is_none());
            // The card is not discarded because it asks for a future input.
            value["result"]["state"] = "pending".into();
            let mut approvals = Approvals::default();
            approvals.apply(Update::Changed(Box::new(super::card(&value).unwrap())));
            assert!(approvals.cards.contains_key("el_1"));
        }
    }

    #[test]
    fn frozen_answer_matches_v1_request_shape_except_sealed_bytes() {
        let card = card(&sample()).unwrap();
        let request = AnswerRequest::new(&card, "allow_once", vec![sealed(&card)]).unwrap();
        let mut actual: Value = serde_json::from_slice(&request.body).unwrap();
        let mut expected: Value =
            serde_json::from_str(fixture!("sealed-text-v1/approve-request.json")).unwrap();
        assert_eq!(
            actual["params"]["clientFeatures"],
            serde_json::json!(FEATURES)
        );
        actual["params"]
            .as_object_mut()
            .unwrap()
            .remove("clientFeatures");
        for member in ["enc", "ciphertext"] {
            assert!(actual["params"]["inputs"][0][member].is_string());
            actual["params"]["inputs"][0]
                .as_object_mut()
                .unwrap()
                .remove(member);
            expected["params"]["inputs"][0]
                .as_object_mut()
                .unwrap()
                .remove(member);
        }
        // v1 passed no card/field/round context to encryption, so its sealed
        // bytes differ from bound seals. Only its request structure matches.
        assert_eq!(actual, expected);
        assert!(AnswerRequest::new(&card, "allow_once", Vec::new()).is_err());
        let declined = AnswerRequest::new(&card, "deny", vec![sealed(&card)]).unwrap();
        let mut actual: Value = serde_json::from_slice(&declined.body).unwrap();
        actual["params"]
            .as_object_mut()
            .unwrap()
            .remove("clientFeatures");
        let expected: Value =
            serde_json::from_str(fixture!("sealed-text-v1/decline-request.json")).unwrap();
        assert_eq!(actual, expected);
    }

    #[test]
    fn frozen_answer_matches_v1_1_exact_sealed_bytes_and_request() {
        use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
        let sample: Value =
            serde_json::from_str(fixture!("sealed-text-v1.1/desktop-card-reply.json")).unwrap();
        let card = card(&sample).unwrap();
        let Input::SealedText(spec) = &card.inputs[0] else {
            panic!("one supported input")
        };
        assert_eq!(
            URL_SAFE_NO_PAD.decode(&spec.hpke.public_key).unwrap(),
            hex::decode("d3fbeddb8b14ac9b47cc931184a92e03b08077adbcb9719101e0105af4c64a5c")
                .unwrap()
        );
        let request = AnswerRequest::new(&card, "allow_once", vec![sealed(&card)]).unwrap();
        let mut actual: Value = serde_json::from_slice(&request.body).unwrap();
        let expected: Value =
            serde_json::from_str(fixture!("sealed-text-v1.1/approve-request.json")).unwrap();
        for member in ["enc", "ciphertext"] {
            let actual = actual["params"]["inputs"][0][member].as_str().unwrap();
            let expected = expected["params"]["inputs"][0][member].as_str().unwrap();
            assert_eq!(
                actual.as_bytes(),
                expected.as_bytes(),
                "exact {member} bytes"
            );
            assert_eq!(
                URL_SAFE_NO_PAD.decode(actual).unwrap(),
                URL_SAFE_NO_PAD.decode(expected).unwrap()
            );
        }
        // The app declares danger-option support on every call. The sample
        // omits that member; all other fields, including sealed bytes, match.
        assert_eq!(
            actual["params"]["clientFeatures"],
            serde_json::json!(FEATURES)
        );
        actual["params"]
            .as_object_mut()
            .unwrap()
            .remove("clientFeatures");
        assert_eq!(actual, expected);
    }

    #[test]
    fn sealed_answer_cannot_move_to_another_card_round_or_key() {
        let card = card(&sample()).unwrap();
        for changed in ["card", "round", "key", "limit"] {
            let input = sealed(&card);
            let mut other = card.clone();
            match changed {
                "card" => other.id = "el_2".into(),
                "round" => other.round = 1,
                "key" => {
                    if let Input::SealedText(spec) = &mut other.inputs[0] {
                        spec.hpke.public_key = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".into();
                    }
                }
                "limit" => {
                    if let Input::SealedText(spec) = &mut other.inputs[0] {
                        spec.max_bytes = 1;
                    }
                }
                _ => unreachable!(),
            }
            assert!(
                AnswerRequest::new(&other, "allow_once", vec![input]).is_err(),
                "{changed}"
            );
        }
    }

    #[tokio::test]
    async fn lost_reply_retry_resends_identical_sealed_bytes() {
        let card = card(&sample()).unwrap();
        let request = AnswerRequest::new(&card, "allow_once", vec![sealed(&card)]).unwrap();
        let mut attempts = Vec::new();
        let lost = send_answer_with(&request, |body| {
            attempts.push(body);
            std::future::ready(Err("reply lost".into()))
        })
        .await;
        assert!(lost.is_err());
        let retried = send_answer_with(&request, |body| {
            attempts.push(body);
            std::future::ready(Ok(fixture_bytes!(
                "sealed-text-v1/approve-repeat-reply.json"
            )
            .to_vec()))
        })
        .await
        .unwrap();
        assert_eq!(retried.0, Answered::Taken);
        assert_eq!(attempts.len(), 2);
        assert_eq!(
            attempts[0], attempts[1],
            "a retry must reuse the entire frozen request"
        );
        assert!(retried.1.unwrap().input_supplied);
        for body in [
            fixture_bytes!("sealed-text-v1/approve-reply.json").as_slice(),
            fixture_bytes!("sealed-text-v1/decline-reply.json").as_slice(),
        ] {
            assert_eq!(answered(body).unwrap().0, Answered::Taken);
            let bare: Value = serde_json::from_slice(body).unwrap();
            assert_eq!(
                answered(&serde_json::to_vec(&bare["result"]).unwrap())
                    .unwrap()
                    .0,
                Answered::Taken
            );
        }
    }

    #[test]
    fn reopened_card_builds_a_new_round_bound_request() {
        use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
        use hpke::{
            Deserializable, Kem, OpModeR, aead::ChaCha20Poly1305, kdf::HkdfSha256,
            kem::X25519HkdfSha256,
        };
        let mut card = card(&sample()).unwrap();
        let first = Arc::new(AnswerRequest::new(&card, "allow_once", vec![sealed(&card)]).unwrap());
        let mut requests = AnswerRequests::default();
        requests.keep(&card, first.clone()).unwrap();
        let redundant =
            Arc::new(AnswerRequest::new(&card, "allow_once", vec![sealed(&card)]).unwrap());
        assert!(
            Arc::ptr_eq(&requests.keep(&card, redundant).unwrap(), &first),
            "same-round retries retain the first request"
        );

        let previous = card.clone();
        card.round = 1;
        requests.retain_pending(&BTreeMap::from([(card.id.clone(), card.clone())]));
        assert!(
            requests.get(&previous, "allow_once").is_none(),
            "a newer round drops the old cached request"
        );
        assert!(
            requests.get(&card, "allow_once").is_none(),
            "the new round has no frozen answer yet"
        );
        assert!(
            requests.keep(&card, first.clone()).is_err(),
            "a stale press cannot send for the reopened card"
        );
        let next = Arc::new(AnswerRequest::new(&card, "allow_once", vec![sealed(&card)]).unwrap());
        let next = requests.keep(&card, next).unwrap();
        assert_eq!(next.round(), 1);
        assert!(!Arc::ptr_eq(&next, &first));
        let payload: Value = serde_json::from_slice(&next.body).unwrap();
        assert_eq!(payload["params"]["expectedRound"], 1);
        let enc = <X25519HkdfSha256 as Kem>::EncappedKey::from_bytes(
            &URL_SAFE_NO_PAD
                .decode(payload["params"]["inputs"][0]["enc"].as_str().unwrap())
                .unwrap(),
        )
        .unwrap();
        let ciphertext = URL_SAFE_NO_PAD
            .decode(
                payload["params"]["inputs"][0]["ciphertext"]
                    .as_str()
                    .unwrap(),
            )
            .unwrap();
        let (private, _) = X25519HkdfSha256::derive_keypair(&[41; 32]);
        let open = |info: &[u8]| {
            hpke::single_shot_open::<ChaCha20Poly1305, HkdfSha256, X25519HkdfSha256>(
                &OpModeR::Base,
                &private,
                &enc,
                info,
                &ciphertext,
                b"",
            )
        };
        assert_eq!(
            open(br#"{"card":"el_1","field":"password","round":1,"v":"ck-sealed-text/v1"}"#)
                .unwrap(),
            b"invented-sudo-password"
        );
        assert!(
            open(br#"{"card":"el_1","field":"password","round":0,"v":"ck-sealed-text/v1"}"#)
                .is_err()
        );

        requests.remove(&card.id, 0);
        assert!(
            requests.get(&card, "allow_once").is_some(),
            "a late old-round reply must not clear the new answer"
        );
        requests.remove(&card.id, 1);
        assert!(requests.get(&card, "allow_once").is_none());
    }

    #[test]
    fn every_sealed_refusal_has_a_plain_sentence() {
        let request_sentence = "This approval asks for text this app cannot provide.";
        let answer_sentence =
            "The protected text was not accepted. Open the approval and try again.";
        for (bytes, sentence) in [
            (
                fixture_bytes!("sealed-text-v1/bad-suite-reply.json").as_slice(),
                request_sentence,
            ),
            (
                fixture_bytes!("sealed-text-v1/two-inputs-reply.json").as_slice(),
                request_sentence,
            ),
            (
                fixture_bytes!("sealed-text-v1/input-on-secret-use-reply.json").as_slice(),
                request_sentence,
            ),
            (
                fixture_bytes!("sealed-text-v1/max-bytes-out-of-range-reply.json").as_slice(),
                request_sentence,
            ),
            (
                fixture_bytes!("sealed-text-v1/missing-input-on-approve-reply.json").as_slice(),
                answer_sentence,
            ),
            (
                fixture_bytes!("sealed-text-v1/wrong-enc-length-reply.json").as_slice(),
                answer_sentence,
            ),
            (
                fixture_bytes!("sealed-text-v1/ciphertext-too-long-reply.json").as_slice(),
                answer_sentence,
            ),
        ] {
            let refusal = CallError::Module(serde_json::from_slice(bytes).unwrap());
            assert_eq!(describe(&refusal, false), sentence);
        }
    }
}
