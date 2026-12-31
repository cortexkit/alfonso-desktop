//! The card that shows the daemon's plan before the person approves it.

use std::collections::{BTreeMap, BTreeSet};

use subc_client_rs::ConfigEdit;

use crate::gate::Operation;
use crate::panes::settings::state::SettingsState;
use crate::wire::settings::{
    DraftKey, DraftPart, Edit, Field, FieldKind, PlanView, Schema, refusal_sentence,
};

use super::editing::{self, Draft, DraftForms};
use super::{apply_label, dependencies, label_of, listed, module_name};
use super::{levels, words};
use crate::panes::spending::media::record::Record as MediaRecord;

/// The one check a plan passes before it can be approved.
pub(super) mod admission;
#[cfg(test)]
mod admission_tests;
/// Apply for a review that starts a new one-off media amount: the press
/// asks for one fresh plan with the press's time as the start, and only
/// that plan, checked again, is applied.
mod chain;
#[cfg(test)]
mod chain_tests;
/// The saved settings changing under a review, and the person comparing
/// them with the draft before revising it.
mod conflict;
#[cfg(test)]
mod conflict_tests;
/// The rows a draft's edits predict.
mod effects;
mod interlock;
/// The models a change is about, named for the person.
pub mod models;
pub use interlock::{PageDisplay, PagePress};
#[cfg(test)]
mod media_admission_tests;
#[cfg(test)]
mod named_admission_tests;
#[cfg(test)]
mod personal_card_tests;
/// Each change as the review dialog shows it: both sides written out whole,
/// where each comes from, and the setting's parents.
pub(super) mod shown;
#[cfg(test)]
mod shown_tests;
#[cfg(test)]
pub(super) mod test_plans;
mod visibility;

/// AI Model Routing's own page saves without this module's dialog, and its
/// plan passes the same check.
pub(super) use admission::{Evidence, Request, Verdict, admit};
pub use conflict::{CompareId, CompareState, Comparison, Revision};
use conflict::{Comparing, Rebase};
pub use shown::{Side, compared};

/// A Discard button names the draft drawn under it, not just its scope.
#[derive(Clone, Debug)]
pub struct Discard {
    key: DraftKey,
    owner: Owner,
    draft: Draft,
    round: u64,
}

impl Discard {
    pub fn key(&self) -> &DraftKey {
        &self.key
    }
}

/// One changed setting, in the plan's order.
pub struct Change {
    /// The field’s label.
    pub label: String,
    /// The path of the field in the module's settings.
    pub path: String,
    /// The names over the setting, from the module down, not counting the
    /// module itself.
    pub trail: Vec<String>,
    /// What the settings hold now, and where that comes from.
    pub saved: Side,
    /// What they would hold with the draft, and where that would come from.
    pub draft: Side,
    /// The project whose settings this row is about, by id; none for the
    /// scope being changed itself.
    pub reader: Option<String>,
    /// Projects for which this exact Everywhere change also takes effect.
    pub inherited_by: Vec<String>,
    /// When the change takes effect; nothing for an apply class this app
    /// does not know, so the card makes no claim it can't back.
    pub takes_effect: Option<String>,
    /// The reasons the module gave for the change.
    pub reasons: Vec<String>,
    /// The settings the change shows or hides, one line each.
    pub also: Vec<String>,
    /// The models the change names, for [`Change::name_models`].
    models: models::Mentions,
}

/// The button that approves an applicable plan.
pub struct Approve {
    /// The label, including when the approval is out.
    pub label: String,
    /// What a press must authorize at the input gate.
    pub operation: Operation,
    /// The review whose plan the button approves. Subconscious names
    /// identical plans by the same digest, so a press made on an earlier
    /// review's button carries the same operation; this tells them apart.
    pub plan: PlanId,
}

/// The review card for a plan Subconscious made.
pub struct Card {
    /// The heading with the count of the draft's edits, or that none can
    /// be approved.
    pub title: String,
    /// Every setting the plan changes.
    pub changes: Vec<Change>,
    /// Every project the plan names, by id, each once: those its rows are
    /// about, then those it says the change affects without a row.
    pub readers: Vec<String>,
    /// Each refusal's line, also read aloud.
    pub refusals: Vec<String>,
    /// What approving will do, or what the sent approval is waiting for.
    pub sentence: &'static str,
    /// Why the approval failed, also read aloud.
    pub failure: Option<String>,
    /// The review the card shows, which a press of its Back to editing
    /// names: a press made on an earlier review's card never closes a later
    /// one, even one with the same digest.
    pub id: PlanId,
    /// Whether the approval is out, so the buttons take no further action.
    pub sent: bool,
    /// The approval button, absent when the plan has a refusal.
    pub approve: Option<Approve>,
}

/// What a card says, in place of Approve, when one of its changes takes
/// effect at a time this app has no words for.
pub const UNTOLD: &str =
    "This app can\u{2019}t say when this change applies. Approve it on a newer app.";

struct CardContext<'a> {
    plan: &'a PlanId,
    module: &'a str,
    /// How many edits the reviewed draft holds.
    edits: usize,
    sent: bool,
    failure: Option<&'a str>,
}

fn name_of(state: &SettingsState, module_id: &str) -> String {
    listed(Some(state))
        .iter()
        .find(|row| row.module_id == module_id)
        .map_or_else(|| module_id.to_string(), module_name)
}

fn plan_card(state: &SettingsState, plan: &PlanView, context: CardContext<'_>) -> Card {
    let CardContext {
        plan: id,
        module,
        edits,
        sent,
        failure,
    } = context;
    let name_of = |module_id: &str| name_of(state, module_id);
    let schema = state
        .schemas
        .get(module)
        .and_then(|schema| schema.as_ref().ok());
    let level = &id.key.level;
    let count = plan.fields.len();
    let title = if count == 0 && !plan.refusals.is_empty() {
        if plan.refusals.len() == 1 {
            "This change can’t be approved".to_string()
        } else {
            "These changes can’t be approved".to_string()
        }
    } else {
        words::review_title(edits)
    };
    let changes = shown::effects(plan, level)
        .map(|(field, inherited_by)| {
            let name = name_of(&field.module_id);
            let setting = schema.and_then(|schema| editing::known_field(schema, &field.path));
            Change {
                label: shown::label(schema, &field.path),
                path: field.path.clone(),
                trail: shown::trail(schema, module, &field.path),
                saved: shown::side(
                    state,
                    setting,
                    field.old.as_ref(),
                    field.old_source.as_deref(),
                    level,
                ),
                draft: shown::side(
                    state,
                    setting,
                    field.new.as_ref(),
                    field.new_source.as_deref(),
                    level,
                ),
                reader: field.project_id.clone(),
                inherited_by,
                takes_effect: apply_label(&field.apply, &name),
                reasons: field.reasons.clone(),
                also: state
                    .schemas
                    .get(&field.module_id)
                    .and_then(|schema| schema.as_ref().ok())
                    .map(|schema| dependencies::review_lines(schema, field))
                    .unwrap_or_default(),
                models: models::Mentions::of(schema, &field.path),
            }
        })
        .collect();
    let refusals = plan
        .refusals
        .iter()
        .map(|refusal| {
            let label = shown::label(schema, &refusal.path);
            let why = refusal_sentence(&refusal.code).unwrap_or(&refusal.message);
            format!("{label}: {why}")
        })
        .collect();
    let refused = !plan.can_apply();
    // A change whose timing this app can't put into words is never approved
    // here: the person would approve without knowing when it takes effect.
    let untold = !refused
        && plan
            .fields
            .iter()
            .any(|field| apply_label(&field.apply, &name_of(&field.module_id)).is_none());
    Card {
        title,
        changes,
        readers: shown::readers(plan),
        refusals,
        sentence: if refused {
            "A change the module refuses can\u{2019}t be approved. Undo it, or change \
             it to a value the module takes."
        } else if untold {
            UNTOLD
        } else if sent && !plan.unstamped && module == "daemon" {
            // Only edits to the daemon's own settings can go to the phone
            // from this dialog. A module edit never leaves this computer.
            "Waiting for you to verify it\u{2019}s you on this computer, or to approve it on your phone."
        } else if sent {
            words::APPLYING
        } else if plan.unstamped {
            "Your settings aren\u{2019}t protected yet, so approving applies this at \
             once."
        } else if module == "daemon" {
            "Approving opens the system prompt on this computer for a small change, \
             or a card on your phone."
        } else if !plan.asks() {
            "This computer may ask you to verify it\u{2019}s you."
        } else {
            "This computer asks you to verify it\u{2019}s you."
        },
        failure: failure.map(str::to_owned),
        id: id.clone(),
        sent,
        approve: (!refused && !untold).then(|| Approve {
            label: if sent {
                words::APPLYING.into()
            } else {
                words::apply_changes(edits)
            },
            operation: Operation {
                kind: "config.apply",
                target: plan.digest.clone(),
                choice: "Approve".into(),
            },
            plan: id.clone(),
        }),
    }
}

fn find_field<'a>(fields: &'a [Field], pointer: &str) -> Option<&'a Field> {
    fields.iter().find_map(|field| {
        if field.pointer == pointer {
            Some(field)
        } else {
            find_field(&field.children, pointer)
        }
    })
}

/// A changed setting named for the person: its title where the schema
/// declares it; else, for a map's key or a list's item, the title of the
/// setting it belongs to and the key or item number after it ("Execute
/// threshold · openai/gpt-5.5"), never the escaped path. A change inside a
/// map keyed by project ids is named as [`personal_label`] names it, never
/// by the map's key, which is a project id.
pub fn change_label(schema: &Schema, path: &str) -> Option<String> {
    if let Some(map) = editing::personal::marked_at(schema, path) {
        return Some(personal_label(schema, map, path));
    }
    if let Some(field) = find_field(&schema.fields, path) {
        return Some(label_of(field));
    }
    let mut at = path.len();
    while let Some(cut) = path[..at].rfind('/').filter(|cut| *cut > 0) {
        at = cut;
        let Some(owner) = find_field(&schema.fields, &path[..at]) else {
            continue;
        };
        return Some(owned_label(owner, &path[at..]));
    }
    None
}

/// A change at `path`, inside or at the marked map at `map`: the member of
/// the project's entry it changes, by its title, then any key or item
/// under that member, as [`owned_label`] adds them. The map itself, or a
/// whole entry, is named by the map's title alone. The project's id, the
/// key between the map and the member, is never part of the name: the
/// review names the project where it says whose settings change.
fn personal_label(schema: &Schema, map: &str, path: &str) -> String {
    let map_title = || {
        editing::known_field(schema, map)
            .map(label_of)
            .unwrap_or_default()
    };
    // Past the map: the project's id, then the member and what lies in it.
    let Some((_, member_tail)) = path[map.len()..]
        .strip_prefix('/')
        .and_then(|tail| tail.split_once('/'))
    else {
        return map_title();
    };
    let member = member_tail.split('/').next().unwrap_or_default();
    let below = &member_tail[member.len()..];
    let member_path = &path[..path.len() - below.len()];
    match editing::known_field(schema, member_path) {
        Some(field) => owned_label(field, below),
        None => owned_label_named(decoded(member), false, below),
    }
}

/// `owner`'s label, then each key or item of `below` (a pointer under the
/// owner, empty for the owner itself): a list's item by its number, any
/// other key as written.
fn owned_label(owner: &Field, below: &str) -> String {
    owned_label_named(label_of(owner), owner.kind == FieldKind::Array, below)
}

fn owned_label_named(name: String, mut list: bool, below: &str) -> String {
    let mut parts = vec![name];
    for token in below.split('/').skip(1) {
        let name = decoded(token);
        parts.push(match name.parse::<usize>() {
            Ok(index) if list => format!("item {}", index + 1),
            _ => name,
        });
        list = false;
    }
    parts.join(" · ")
}

/// A pointer's key as the person wrote it.
fn decoded(token: &str) -> String {
    token.replace("~1", "/").replace("~0", "~")
}

/// The window a review belongs to, by the number the app registered it
/// under. Window numbers only grow, so the number of a window that closed
/// never names a later one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Owner(pub u64);

/// A reply belongs to one attempt, even if the person leaves and returns to
/// the same module and level while the daemon is making the plan. The
/// attempt names the window that began it, which alone may see, approve
/// or cancel its plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanId {
    pub key: DraftKey,
    pub owner: Owner,
    serial: u64,
}

pub struct PlanRequest {
    pub id: PlanId,
    pub bases: BTreeMap<String, u64>,
    pub edits: Vec<ConfigEdit>,
}

pub enum PlanAnswer {
    Plan(PlanView),
    Refused(String),
    BaseChanged,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplyId {
    plan: PlanId,
    serial: u64,
}

impl ApplyId {
    pub fn key(&self) -> &DraftKey {
        &self.plan.key
    }
}

pub enum ApplyAnswer {
    Applied,
    Refused(String),
    /// The person didn't confirm this computer's check, so nothing changed:
    /// the daemon's words, kept for the pages that show them.
    Declined(String),
    BaseChanged,
    /// A shared setting the plan depends on has a different record, even
    /// if the module's effective settings have not changed.
    SharedRecordChanged,
    Lost,
}

/// Tells the settings read driver to refresh this level even when it is hidden.
/// A stale base needs a new read rather than waiting for the watch to catch up.
#[derive(Debug, PartialEq, Eq)]
pub struct Refresh {
    pub key: DraftKey,
    pub close_watch: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Waiting {
    Planning,
    Open,
    Applying(DraftKey),
    /// Another window is reviewing this same draft, which stays as it is
    /// until that review ends.
    Elsewhere,
    /// A window is reviewing another draft; only one review is under way
    /// at a time.
    Busy,
    Above,
    /// Subconscious refused Budgets' plan or approval because the saved
    /// limits changed under it: its draft moves onto a newer read by
    /// itself.
    BaseChanged,
    /// Subconscious refused a module draft's plan or approval because the
    /// saved settings changed under it, and the read begun since to show
    /// them is still under way.
    Rereading,
    /// The same, but that read failed: the page offers to read again.
    RereadFailed,
    /// The same, once that read is in: Review… opens the comparison of the
    /// settings saved now with the draft, and plans nothing.
    Compare,
    /// This window's comparison of the saved settings with the draft is
    /// open, as a review is.
    Comparing,
    Invalid(usize),
    NoEdits,
}

impl Waiting {
    pub fn notice(&self, state: &SettingsState, names: &super::ModuleNames) -> Option<String> {
        match self {
            Self::Applying(key) => Some(words::apply_in_progress(
                &super::file_change::module_name(state, names, &key.module_id),
            )),
            Self::Elsewhere => Some(words::REVIEWED_ELSEWHERE.into()),
            Self::Busy => Some(words::REVIEW_ELSEWHERE_FIRST.into()),
            Self::Above => Some(words::LEVELS_ABOVE_LOADING.into()),
            Self::BaseChanged => Some(words::PLAN_BASE_CHANGED.into()),
            Self::Rereading => Some(words::SAVED_CHANGED_READING.into()),
            Self::RereadFailed => Some(words::SAVED_CHANGED.into()),
            Self::Compare => Some(words::SAVED_CHANGED_COMPARE.into()),
            Self::Invalid(n) => Some(words::fix_count(*n)),
            _ => None,
        }
    }
}

struct Snapshot {
    id: PlanId,
    generation: u64,
    /// The draft keeps its original generation on refresh. If a new review
    /// contains only replayed lists, its plan uses the generation shared by
    /// the current user read and the read of what this computer inherits.
    draft_generation: u64,
    /// The base generation of each module the plan was asked against.
    bases: BTreeMap<String, u64>,
    edits: Vec<Edit>,
    /// The media rule changes the draft recorded beside its edits.
    media: Option<MediaRecord>,
    schema_digest: String,
    /// What the edits are checked against when the plan comes.
    evidence: Evidence,
    /// Why the settings no longer support this review, once anything has
    /// shown they don't: it stays so even if a later read brings them back.
    void: Option<Verdict>,
}

impl Snapshot {
    fn matches(&self, state: &SettingsState) -> bool {
        let key = &self.id.key;
        state.drafts.get(key).is_some_and(|draft| {
            draft.base_generation() == self.draft_generation
                && draft.held() == self.edits
                && draft.media_record() == self.media.as_ref()
                && self.evidence.matches_named(draft)
                && draft.issues().is_empty()
        }) && state.schemas.get(&key.module_id).is_some_and(|schema| {
            schema
                .as_ref()
                .is_ok_and(|schema| schema.schema_digest == self.schema_digest)
        })
    }

    fn request(&self) -> admission::Request<'_> {
        admission::Request {
            key: &self.id.key,
            generation: self.generation,
            edits: &self.edits,
            media: self.media.as_ref(),
            evidence: &self.evidence,
        }
    }

    /// Whether `plan` is the plan for these edits, checked against the
    /// settings as read now.
    fn admits(&self, plan: &PlanView, state: &SettingsState, reads: &levels::Reads) -> Verdict {
        if let Some(void) = self.void {
            return void;
        }
        admission::admit(&self.request(), plan, state, reads)
    }

    /// Why the settings as read now no longer support this review, if they
    /// don't; nothing while the level is being read again.
    fn unsupported(&self, state: &SettingsState, reads: &levels::Reads) -> Option<Verdict> {
        admission::fresh(&self.request(), state, reads)
            .err()
            .filter(|verdict| *verdict != Verdict::Pending)
    }

    fn named(&self) -> bool {
        self.evidence.named().is_some()
    }
}

struct Open {
    draft: Snapshot,
    plan: PlanView,
}

struct NamedComparison {
    id: PlanId,
    round: u64,
    schema_digest: String,
    intents: crate::panes::spending::named_maps::Intents,
    pair: crate::wire::settings::ShowPair,
}

struct Sent {
    id: ApplyId,
    digest: String,
    after_loss: Option<u64>,
    /// Losing the Remote Builds account that made an edit visible ends
    /// the review, not the outstanding operation. Keep its plan only to
    /// settle the reply, never to offer a second Apply.
    retired: Option<Box<Open>>,
    /// For an Apply that started new one-off amounts at its press: the
    /// fresh plan sent, made after the press, and the digest of the plan
    /// the person reviewed, which is never applied.
    chained: Option<Box<Chained>>,
}

struct Chained {
    plan: PlanView,
    reviewed: String,
}

/// Whether an apply's refusal was the person declining the check.
enum AnswerKind {
    Declined,
    Other,
}

/// One review and one sent approval for the entire pane, whichever window
/// shows it. The window that began the review owns it: only that window
/// sees its plan, approves it or cancels it, and while it stands no other
/// window begins another. The window's input gate authorizes exactly the
/// operation the person pressed; this only tracks which reviewed plan was
/// sent and which draft it locks.
#[derive(Default)]
pub struct LevelReview {
    serial: u64,
    planning: Option<Snapshot>,
    open: Option<Open>,
    applying: Option<Sent>,
    rebase: BTreeMap<DraftKey, Rebase>,
    notices: BTreeMap<DraftKey, String>,
    /// The drafts whose last approval the person didn't confirm, until they
    /// change it or approve again.
    declined: BTreeSet<DraftKey>,
    /// The plans to give back, each with the review it was made for. One
    /// made for the draft whose plan is being made now waits for that
    /// answer: Subconscious names identical plans by the same digest, so the
    /// plan being made may be this very one.
    discards: BTreeMap<String, PlanId>,
    /// The plans the review of a change made in the settings files names:
    /// the change it shows and the approval it sent. They are that review's
    /// own, so this one neither approves nor gives them back.
    elsewhere: BTreeSet<String>,
    /// Why the last plan for a draft was set aside without being shown,
    /// until the draft changes or is reviewed again.
    set_aside: BTreeMap<DraftKey, &'static str>,
    /// How many times each draft has ended, by being discarded or applied.
    /// A control drawn over a draft that has since ended acts on nothing,
    /// even once a new draft of the same key is begun.
    rounds: BTreeMap<DraftKey, u64>,
    /// Project controls also distinguish edits within an unfinished draft.
    revisions: BTreeMap<DraftKey, u64>,
    /// The comparisons open, each of a module draft whose last review met
    /// saved settings that had changed, with the window that shows it.
    comparing: BTreeMap<DraftKey, Comparing>,
    /// Only the read behind the obsolete named-budget review survives, not
    /// its plan. One pair serves every named list that review covered.
    named_comparison: Option<Box<NamedComparison>>,
    /// The Apply press under way for the open review when it starts new
    /// one-off amounts: its fresh plan is being made or checked. Boxed, as
    /// the review lives inside the app's data, which tests keep on the
    /// stack.
    chain: Option<Box<chain::Chain>>,
}

impl LevelReview {
    /// How many of `key`'s drafts have ended so far: a control records it
    /// when drawn and does nothing once it has moved on.
    pub fn round(&self, key: &DraftKey) -> u64 {
        self.rounds.get(key).copied().unwrap_or_default()
    }

    fn ended(&mut self, key: &DraftKey) {
        *self.rounds.entry(key.clone()).or_default() += 1;
    }

    /// Closes the review unless its plan is being applied, and says whether
    /// a review or a plan being made was there to close. Only what isn't a
    /// window's own act calls this: a dropped connection. A window closes
    /// the review it owns through [`Self::cancel`].
    pub fn close(&mut self) -> bool {
        if self.applying.is_some() {
            return false;
        }
        // An Apply press still checking its fresh plan ends with the review:
        // that plan is given back unless it is the reviewed one itself.
        let fresh = self.chain.take().and_then(|chain| chain.into_answer());
        let planning = self.planning.take().is_some();
        if let Some(open) = self.open.take() {
            self.give_back_open(open, fresh);
            return true;
        }
        planning
    }

    fn give_back_open(&mut self, Open { draft, plan }: Open, fresh: Option<PlanView>) {
        if let Some(fresh) = fresh.filter(|fresh| fresh.digest != plan.digest) {
            self.give_back(&draft.id, fresh);
        }
        self.give_back(&draft.id, plan);
    }

    /// Closes the review `plan` names, while it is being made or shown and
    /// its approval isn't out, and says whether it closed. A press of
    /// Cancel names the review its card was drawn for, and the owner's
    /// leaving names the review it owns, so neither closes a later review
    /// or another window's.
    pub fn cancel(&mut self, plan: &PlanId) -> bool {
        if self.unsent() != Some(plan) {
            return false;
        }
        self.close()
    }

    /// The review being made or shown whose approval isn't out, which its
    /// owner may still cancel.
    pub fn unsent(&self) -> Option<&PlanId> {
        if self.applying.is_some() {
            return None;
        }
        self.active().map(|draft| &draft.id)
    }

    /// Called by form handlers after a draft changes, including invalid text
    /// that doesn't appear in the list of edits sent to the daemon.
    pub fn draft_changed(&mut self, key: &DraftKey) {
        self.draft_refreshed(key);
        self.declined.remove(key);
        self.set_aside.remove(key);
        // A comparison shows the draft as it was; the conflict stays, and
        // Review… compares again.
        self.comparing.remove(key);
        self.clear_named_comparison(key);
        if self.applying.is_none() && self.active_key() == Some(key) {
            self.close();
            self.notices
                .insert(key.clone(), words::REVIEW_DRAFT_CHANGED.into());
        }
    }

    pub fn schema_replaced(&mut self, state: &SettingsState, before: &Schema, after: &Schema) {
        let module = after.module_id.as_str();
        self.retire_module_reviews(module);
        // Check the held edits before the schema recheck removes them, so a
        // change of partition is recorded as a mismatch, not a clean draft.
        for (key, draft) in &state.drafts {
            if key.module_id == module
                && draft.held().iter().any(|edit| {
                    editing::personal::owns_path(key, before, &edit.path)
                        && !editing::personal::owns_path(key, after, &edit.path)
                })
            {
                self.set_aside.insert(key.clone(), words::PLAN_MISMATCH);
            }
        }
    }

    fn retire_module_reviews(&mut self, module: &str) {
        self.comparing.retain(|key, _| key.module_id != module);
        if self
            .named_comparison
            .as_ref()
            .is_some_and(|old| old.id.key.module_id == module)
        {
            self.named_comparison = None;
        }
        if self.active_key().is_some_and(|key| key.module_id == module) {
            self.close();
        }
    }

    /// The review being made, else the one shown.
    fn active(&self) -> Option<&Snapshot> {
        self.planning
            .as_ref()
            .or_else(|| self.open.as_ref().map(|open| &open.draft))
    }

    fn active_key(&self) -> Option<&DraftKey> {
        self.active().map(|draft| &draft.id.key)
    }

    fn keep_named_comparison(&mut self, draft: &Snapshot) {
        if self.named_comparison.is_none()
            && let Some(intents) = draft.evidence.named()
        {
            self.named_comparison = Some(Box::new(NamedComparison {
                id: draft.id.clone(),
                round: self.round(&draft.id.key),
                schema_digest: draft.schema_digest.clone(),
                intents: intents.clone(),
                pair: draft.evidence.pair().clone(),
            }));
        }
    }

    fn clear_named_comparison(&mut self, key: &DraftKey) {
        if self
            .named_comparison
            .as_ref()
            .is_some_and(|old| old.id.key == *key)
        {
            self.named_comparison = None;
        }
    }

    /// What changed in a shared list since this window reviewed its edits.
    /// The comparison cannot authorize a plan. It waits until the current
    /// user and inherited settings reads agree on the module and generation.
    pub fn stale_named_comparison(
        &self,
        state: &SettingsState,
        reads: &levels::Reads,
        category: crate::panes::spending::named_maps::Category,
        owner: Owner,
    ) -> Option<crate::panes::spending::review::named::Stale> {
        let old = self.named_comparison.as_ref()?;
        let key = &old.id.key;
        let draft = state.drafts.get(key)?;
        let schema = state.schemas.get(&key.module_id)?.as_ref().ok()?;
        if owner != old.id.owner
            || self.round(key) != old.round
            || schema.schema_digest != old.schema_digest
            || !old.intents.same_draft(draft.named_map_intents())
        {
            return None;
        }
        old.intents.get(category)?;
        reads.pair(state, key)?;
        crate::panes::spending::review::named::stale(state, reads, category, &old.pair)
    }

    /// Close only the comparison the owning window could see.
    pub fn close_named_comparison(&mut self, owner: Owner) -> bool {
        if self
            .named_comparison
            .as_ref()
            .is_some_and(|old| old.id.owner == owner)
        {
            self.named_comparison = None;
            return true;
        }
        false
    }

    fn set_aside_open(&mut self, notice: &'static str) -> bool {
        let Some(open) = self.open.take() else {
            return false;
        };
        let fresh = self.chain.take().and_then(|chain| chain.into_answer());
        self.keep_named_comparison(&open.draft);
        let key = open.draft.id.key.clone();
        self.give_back_open(open, fresh);
        self.set_aside.insert(key, notice);
        true
    }

    /// Takes the queued `config.plan_discard` requests, each with the
    /// review it was made for, whose owner decides whether it may be sent.
    /// A plan made for the draft whose plan is being made now stays queued
    /// until that answer is in, and so does one made for the draft whose
    /// Apply press waits for its fresh plan.
    pub fn take_discards(&mut self) -> BTreeMap<String, Owner> {
        let planning = self
            .planning
            .as_ref()
            .map(|draft| &draft.id.key)
            .or_else(|| self.chain.as_ref().and_then(|chain| chain.waiting_for()));
        let mut taken = BTreeMap::new();
        self.discards.retain(|digest, made_for| {
            let waits = planning == Some(&made_for.key);
            if !waits {
                taken.insert(digest.clone(), made_for.owner);
            }
            waits
        });
        taken
    }

    /// Takes the digests the review of a change made in the settings files
    /// names now: the change it shows and the approval it sent. Returns
    /// whether they changed.
    pub fn files_review(&mut self, digests: BTreeSet<String>) -> bool {
        if self.elsewhere == digests {
            return false;
        }
        self.elsewhere = digests;
        true
    }

    /// Whether something other than this review names the plan `digest`
    /// as waiting: the review of a change made in the files, a module's row
    /// in the settings list, or a level's read. Subconscious names only a
    /// capture of the files as a module's or a read's waiting plan, never a
    /// plan an editor asked for, so such a plan is never approved or given
    /// back from here.
    pub fn named_elsewhere(&self, state: &SettingsState, digest: &str) -> bool {
        let pending = |named: &Option<String>| named.as_deref() == Some(digest);
        self.elsewhere.contains(digest)
            || state
                .modules
                .as_ref()
                .and_then(|modules| modules.as_ref().ok())
                .is_some_and(|modules| {
                    modules
                        .modules
                        .iter()
                        .chain(&modules.projects)
                        .any(|row| pending(&row.pending_plan))
                })
            || state
                .show_pairs
                .values()
                .any(|pair| pending(&pair.shown.pending_plan) || pending(&pair.above.pending_plan))
    }

    /// The check `draft`'s plan passes before it can show or be approved:
    /// the edits' own, and never a plan something else names as waiting.
    fn admits(
        &self,
        draft: &Snapshot,
        plan: &PlanView,
        state: &SettingsState,
        reads: &levels::Reads,
    ) -> Verdict {
        if self.named_elsewhere(state, &plan.digest) {
            return Verdict::Unverified;
        }
        draft.admits(plan, state, reads)
    }

    /// Whether an approval of `key`'s draft is out, which locks the draft in
    /// every window until its answer is in or, if the answer was lost, until
    /// a fresh read shows what happened.
    pub fn locked(&self, key: &DraftKey) -> bool {
        self.applying
            .as_ref()
            .is_some_and(|sent| sent.id.key() == key)
    }

    /// The Remote Builds answer changed while Apply was out. The draft
    /// stays locked, but the window must no longer show the old review.
    pub fn retired(&self, plan: &PlanId) -> bool {
        self.applying
            .as_ref()
            .is_some_and(|sent| sent.id.plan == *plan && sent.retired.is_some())
    }

    /// Whether `window` may not change `key`'s draft: its approval is out,
    /// or another window is reviewing it or comparing it with the settings
    /// saved since its last review. The window that reviews or compares a
    /// draft may still change it, which withdraws its review or closes its
    /// comparison.
    pub fn locked_for(&self, key: &DraftKey, window: Owner) -> bool {
        self.locked(key)
            || self
                .active()
                .is_some_and(|draft| draft.id.key == *key && draft.id.owner != window)
            || self.compared_elsewhere(key, window)
    }

    pub fn draft_forms<'a>(
        &self,
        state: &'a mut SettingsState,
        key: &'a DraftKey,
        window: Owner,
    ) -> Option<DraftForms<'a>> {
        if !self.can_stage(state, key, window) {
            return None;
        }
        state.draft_forms(key)
    }

    pub fn discard_press(
        &self,
        state: &SettingsState,
        key: &DraftKey,
        owner: Owner,
    ) -> Option<Discard> {
        Some(Discard {
            key: key.clone(),
            owner,
            draft: state.drafts.get(key)?.clone(),
            round: self.round(key),
        })
    }

    pub fn discard_pressed(
        &mut self,
        state: &mut SettingsState,
        press: &Discard,
        window: Owner,
    ) -> bool {
        let key = press.key();
        window == press.owner
            && self.round(key) == press.round
            && state
                .drafts
                .get(key)
                .is_some_and(|draft| draft.same_discard_revision(&press.draft))
            && self.discard_draft(state, key, window)
    }

    pub fn can_discard(&self, key: &DraftKey, window: Owner) -> bool {
        !(self.locked_for(key, window)
            || matches!(key.part, DraftPart::PersonalProject(_))
                && self.rebase.get(key).is_some_and(|wait| !wait.read_returned))
    }

    pub fn discard_draft(
        &mut self,
        state: &mut SettingsState,
        key: &DraftKey,
        window: Owner,
    ) -> bool {
        if !self.can_discard(key, window) {
            return false;
        }
        self.draft_changed(key);
        self.rebase.remove(key);
        let removed = state.drafts.remove(key).is_some();
        if removed {
            self.ended(key);
        }
        removed
    }

    pub fn notice(&self, key: &DraftKey) -> Option<&str> {
        self.notices.get(key).map(String::as_str)
    }

    /// Why the last plan for `key`'s draft was set aside unseen: it
    /// doesn't match the edits, can't be checked, changes nothing, or the
    /// settings changed under it. The draft is kept either way.
    pub fn set_aside(&self, key: &DraftKey) -> Option<&'static str> {
        self.set_aside.get(key).copied()
    }

    /// Whether the person didn't confirm the last approval of `key`'s
    /// draft, which is kept as it was.
    pub fn declined(&self, key: &DraftKey) -> bool {
        self.declined.contains(key)
    }

    /// Whether a plan for `key`'s draft is being made.
    pub fn planning(&self, key: &DraftKey) -> bool {
        self.planning
            .as_ref()
            .is_some_and(|draft| draft.id.key == *key)
    }

    /// The plan open for `key`'s draft in `window`, while it still matches
    /// the draft and passes the check against the settings as read now.
    pub fn open_plan(
        &self,
        state: &SettingsState,
        reads: &levels::Reads,
        key: &DraftKey,
        window: Owner,
    ) -> Option<&PlanView> {
        let open = self.shown_open(state, reads, key, window)?;
        Some(&open.plan)
    }

    /// The open review of `key`'s draft, to the window that owns it alone,
    /// unless the draft has changed or, before its approval is sent, its
    /// plan no longer passes the check.
    fn shown_open(
        &self,
        state: &SettingsState,
        reads: &levels::Reads,
        key: &DraftKey,
        window: Owner,
    ) -> Option<&Open> {
        let open = self
            .open
            .as_ref()
            .filter(|open| open.draft.id.key == *key && open.draft.id.owner == window)?;
        // A sent approval keeps its card until the answer comes.
        if self.locked(key) {
            return Some(open);
        }
        let admitted = self.admits(&open.draft, &open.plan, state, reads).shows();
        (open.draft.matches(state) && admitted).then_some(open)
    }

    /// Whether `window` may review `key`'s draft now, or why not. A sent
    /// approval waits for its answer; a review under way belongs to the
    /// window that began it, so another window can't begin one beside it.
    pub fn available(
        &self,
        state: &SettingsState,
        reads: &levels::Reads,
        key: &DraftKey,
        window: Owner,
    ) -> Result<(), Waiting> {
        if self.sibling_claims(state, key) {
            return Err(Waiting::Busy);
        }
        if let Some(sent) = &self.applying {
            return Err(Waiting::Applying(sent.id.key().clone()));
        }
        if let Some(active) = self.active() {
            return Err(if active.id.key != *key {
                Waiting::Busy
            } else if active.id.owner != window {
                Waiting::Elsewhere
            } else if self.planning.is_some() {
                Waiting::Planning
            } else {
                Waiting::Open
            });
        }
        let draft = state.drafts.get(key).ok_or(Waiting::NoEdits)?;
        if self.rebase.contains_key(key) {
            let waiting = self.conflicted(state, reads, key, window);
            // A value to fix keeps the comparison closed as it keeps a
            // review from beginning; the refusal stays for once it's fixed.
            if waiting == Waiting::Compare && !draft.issues().is_empty() {
                return Err(Waiting::Invalid(draft.issues().len()));
            }
            return Err(waiting);
        }
        if !draft.issues().is_empty() {
            return Err(Waiting::Invalid(draft.issues().len()));
        }
        if reads.pair(state, key).is_none() {
            return Err(Waiting::Above);
        }
        if draft.held().is_empty() {
            return Err(Waiting::NoEdits);
        }
        if matches!(key.part, DraftPart::PersonalProject(_))
            && (reads.personal_draft_proof(state, key).is_none()
                || reads.personal_read(key).is_none())
            && state
                .schemas
                .get(&key.module_id)
                .and_then(|schema| schema.as_ref().ok())
                .is_some_and(|schema| {
                    draft
                        .held()
                        .iter()
                        .all(|edit| admission::belongs(key, schema, edit))
                })
        {
            return Err(Waiting::Above);
        }
        Ok(())
    }

    /// Begins `window`'s review of `key`'s draft: the review is that
    /// window's from now on, recorded with the draft and the request's
    /// serial before the request goes out.
    pub fn begin(
        &mut self,
        state: &SettingsState,
        reads: &levels::Reads,
        key: &DraftKey,
        window: Owner,
    ) -> Result<PlanRequest, Waiting> {
        if let Err(waiting) = self.available(state, reads, key, window) {
            if waiting == Waiting::Above
                && state
                    .drafts
                    .get(key)
                    .is_some_and(|draft| !draft.named_map_intents().is_empty())
                && reads.status(key) == levels::Status::GenerationMismatch
            {
                self.set_aside.insert(key.clone(), words::PLAN_BASE_CHANGED);
            }
            return Err(waiting);
        }
        // Every edit sent must be one of this draft's: its module, written
        // at its level, and one its page may make. Any other is never sent,
        // and the draft says why.
        let draft = &state.drafts[key];
        let schema = state
            .schemas
            .get(&key.module_id)
            .and_then(|schema| schema.as_ref().ok())
            .ok_or(Waiting::NoEdits)?;
        if !draft
            .held()
            .iter()
            .all(|edit| admission::belongs(key, schema, edit))
        {
            self.set_aside.insert(key.clone(), words::PLAN_MISMATCH);
            return Err(Waiting::NoEdits);
        }
        // Budgets' edits must also be the ones its page makes against the
        // settings as accepted now: only the periods of a limit change, a
        // rule only to a choice the declared schema takes, and the media
        // rules only as the person confirmed them.
        if key.part == DraftPart::SpendLimits {
            let pair = reads.pair(state, key).ok_or(Waiting::Above)?;
            if let Err(verdict) = admission::budget_edits_fit(
                pair,
                schema,
                draft.held(),
                draft.media_record(),
                Some(draft.named_map_intents()),
            ) {
                if let Some(notice) = verdict.notice() {
                    self.set_aside.insert(key.clone(), notice);
                }
                return Err(Waiting::NoEdits);
            }
        }
        let (mut bases, edits) = state.draft_plan_inputs(key).ok_or(Waiting::NoEdits)?;
        let evidence = Evidence::of(state, reads, key, draft.held()).ok_or(Waiting::Above)?;
        let draft_generation = draft.base_generation();
        let mut generation = draft_generation;
        if evidence.named().is_some()
            && draft
                .held()
                .iter()
                .all(|edit| admission::is_named_map(schema, &edit.path))
            && evidence.pair().shown.base_generation > draft_generation
        {
            generation = evidence.pair().shown.base_generation;
            bases.insert(key.module_id.clone(), generation);
        }
        if (evidence.named().is_some() || matches!(key.part, DraftPart::PersonalProject(_)))
            && let Err(verdict) = admission::fresh(
                &admission::Request {
                    key,
                    generation,
                    edits: draft.held(),
                    media: draft.media_record(),
                    evidence: &evidence,
                },
                state,
                reads,
            )
        {
            if let Some(notice) = verdict.notice() {
                self.set_aside.insert(key.clone(), notice);
            }
            return Err(Waiting::Above);
        }
        self.serial += 1;
        let id = PlanId {
            key: key.clone(),
            owner: window,
            serial: self.serial,
        };
        self.notices.remove(key);
        self.set_aside.remove(key);
        self.clear_named_comparison(key);
        self.planning = Some(Snapshot {
            id: id.clone(),
            generation,
            draft_generation,
            bases: bases.clone(),
            edits: draft.held().to_vec(),
            media: draft.media_record().cloned(),
            schema_digest: schema.schema_digest.clone(),
            evidence,
            void: None,
        });
        Ok(PlanRequest { id, bases, edits })
    }

    pub fn receive_plan(
        &mut self,
        state: &SettingsState,
        reads: &levels::Reads,
        id: &PlanId,
        answer: PlanAnswer,
    ) -> Option<Refresh> {
        if self
            .chain
            .as_ref()
            .is_some_and(|chain| chain.asked_with(id))
        {
            return self.chain_answer(state, reads, answer);
        }
        if self.planning.as_ref().is_none_or(|draft| draft.id != *id) {
            // A late plan for the draft whose plan is being made again
            // waits in the discards for that answer: it may be the same.
            if let PlanAnswer::Plan(plan) = answer {
                self.give_back(id, plan);
            }
            return None;
        }
        let draft = self.planning.take()?;
        let key = draft.id.key.clone();
        if draft.named()
            && let Some(verdict) = draft
                .void
                .or_else(|| admission::fresh(&draft.request(), state, reads).err())
        {
            self.keep_named_comparison(&draft);
            if let Some(notice) = verdict.notice() {
                self.set_aside.insert(key, notice);
            }
            if let PlanAnswer::Plan(plan) = answer {
                self.give_back(&draft.id, plan);
            }
            return None;
        }
        if !draft.matches(state) {
            self.notices
                .insert(key.clone(), words::REVIEW_DRAFT_CHANGED.into());
            if let PlanAnswer::Plan(plan) = answer {
                self.give_back(&draft.id, plan);
            }
            return None;
        }
        let plan = match answer {
            PlanAnswer::Plan(plan)
                if plan
                    .refusals
                    .iter()
                    .any(|r| r.code == "config_changed_since_review") =>
            {
                self.give_back(&draft.id, plan);
                return Some(self.base_changed(reads, &draft));
            }
            PlanAnswer::Plan(plan) => {
                // Only a plan the check admits can be shown and approved;
                // any other is set aside, and the draft stays as it is.
                if let Some(notice) = self.admits(&draft, &plan, state, reads).notice() {
                    self.give_back(&draft.id, plan);
                    self.set_aside.insert(key, notice);
                    return None;
                }
                // An earlier request's plan under the same digest is this
                // one: it isn't given back.
                self.discards.remove(&plan.digest);
                plan
            }
            PlanAnswer::Refused(why) => {
                // There is no plan to approve or cancel. Keep the reason by
                // the draft, but release the slot so Review can try again.
                self.notices.insert(key, why);
                return None;
            }
            PlanAnswer::BaseChanged => return Some(self.base_changed(reads, &draft)),
        };
        self.open = Some(Open { draft, plan });
        None
    }

    /// Give back a plan made for the review `made_for` that this review
    /// won't use. A plan that isn't an edit (a capture of files as they
    /// stand) belongs to another review and stays; so does one something
    /// else names as waiting, which the caller that sends the discards
    /// leaves out.
    fn give_back(&mut self, made_for: &PlanId, plan: PlanView) {
        if !admission::not_an_edit(&plan) {
            self.discard_unshown(made_for, plan.digest);
        }
    }

    fn discard_unshown(&mut self, made_for: &PlanId, digest: String) {
        // The plan an Apply press holds for its check, or has sent, is never
        // given back under a digest another request shares.
        if self
            .open
            .as_ref()
            .is_none_or(|open| open.plan.digest != digest)
            && self
                .applying
                .as_ref()
                .is_none_or(|sent| sent.digest != digest)
            && self
                .chain
                .as_ref()
                .and_then(|chain| chain.answered())
                .is_none_or(|fresh| fresh.digest != digest)
        {
            self.discards.insert(digest, made_for.clone());
        }
    }

    /// The card of `key`'s open review, drawn only in the window that owns
    /// it.
    pub fn card(
        &self,
        state: &SettingsState,
        reads: &levels::Reads,
        key: &DraftKey,
        window: Owner,
    ) -> Option<Card> {
        let open = self.shown_open(state, reads, key, window)?;
        Some(plan_card(
            state,
            &open.plan,
            CardContext {
                plan: &open.draft.id,
                module: &key.module_id,
                edits: open.draft.edits.len(),
                sent: self.locked(key),
                failure: self.notice(key),
            },
        ))
    }

    /// Set aside an open plan, not yet sent, that the settings as read now
    /// no longer admit: it closes as Cancel closes it, its digest goes to
    /// the discards, and the page says why. The drawn card already hides it;
    /// this frees the draft to be reviewed again. A plan still being made
    /// whose settings no longer stand is marked, so it is set aside when it
    /// comes even if they come back first. Returns whether a review closed.
    pub fn revalidate(&mut self, state: &SettingsState, reads: &levels::Reads) -> bool {
        // A plan still in flight cannot keep this draft locked after its
        // membership was lost. Its late reply is returned as an unused plan.
        if self
            .planning
            .as_ref()
            .is_some_and(|draft| draft.evidence.personal_changed(state, reads, &draft.id.key))
        {
            self.planning = None;
            return true;
        }
        if let Some(planning) = self.planning.as_mut()
            && planning.void.is_none()
        {
            planning.void = planning.unsupported(state, reads);
        }
        let Some(Open { draft, plan }) = &self.open else {
            return false;
        };
        if self.applying.is_some() || (!draft.named() && !draft.matches(state)) {
            return false;
        }
        let Some(notice) = self.admits(draft, plan, state, reads).notice() else {
            return false;
        };
        self.set_aside_open(notice)
    }

    /// Called when `read` has answered. A review of its level whose
    /// settings the answer no longer supports is set aside for good, even if
    /// a later read brings them back; so is one whose answer brought nothing
    /// usable (a reply older than the settings already held), so it never
    /// waits on a read that is over. Returns whether an open review closed.
    pub fn read_answered(
        &mut self,
        state: &SettingsState,
        reads: &levels::Reads,
        read: &levels::Read,
    ) -> bool {
        let key = read.key();
        if self.applying.is_some() || !reads.latest(read) {
            return false;
        }
        let unsupported = |snapshot: &Snapshot| {
            if reads.status(key) == levels::Status::Reading {
                Some(Verdict::Changed)
            } else {
                snapshot.unsupported(state, reads)
            }
        };
        if let Some(planning) = self.planning.as_mut().filter(|draft| draft.id.key == *key) {
            if planning.void.is_none() {
                planning.void = unsupported(planning);
            }
            return false;
        }
        let Some(Open { draft, .. }) = &self.open else {
            return false;
        };
        if draft.id.key != *key || (!draft.named() && !draft.matches(state)) {
            return false;
        }
        let Some(notice) = unsupported(draft).and_then(Verdict::notice) else {
            return false;
        };
        self.set_aside_open(notice)
    }

    /// Record a send only after the actual press authorizes this operation.
    /// The caller still owns the gate and performs the send, at most once.
    /// The press counts only for the review `plan` its button was drawn
    /// for, in the window that owns that review.
    pub fn apply_sent(
        &mut self,
        state: &SettingsState,
        reads: &levels::Reads,
        plan: &PlanId,
        operation: &Operation,
    ) -> Option<ApplyId> {
        if self.applying.is_some() || self.chain.is_some() {
            return None;
        }
        let key = &plan.key;
        if self.sibling_claims(state, key) {
            return None;
        }
        let button = self.card(state, reads, key, plan.owner)?.approve?;
        if button.operation != *operation || button.plan != *plan {
            return None;
        }
        self.serial += 1;
        let id = ApplyId {
            plan: self.open.as_ref()?.draft.id.clone(),
            serial: self.serial,
        };
        self.notices.remove(key);
        self.declined.remove(key);
        self.applying = Some(Sent {
            id: id.clone(),
            digest: button.operation.target,
            after_loss: None,
            retired: None,
            chained: None,
        });
        Some(id)
    }

    pub fn receive_apply(
        &mut self,
        state: &mut SettingsState,
        reads: &levels::Reads,
        id: &ApplyId,
        answer: ApplyAnswer,
    ) -> Option<Refresh> {
        let sent = self
            .applying
            .as_mut()
            .filter(|sent| sent.id == *id && sent.after_loss.is_none())?;
        let key = id.key();
        let refresh = || Refresh {
            key: key.clone(),
            close_watch: false,
        };
        // An Apply that started new one-off amounts sent a fresh plan, not
        // the reviewed one. Once its answer is in, the one of the two that
        // is of no further use is given back: the reviewed plan once the
        // apply went or may have gone, the fresh one once it was refused.
        // Two equal digests are one plan, which stays.
        let chained = sent
            .chained
            .as_ref()
            .map(|chained| (chained.reviewed.clone(), sent.digest.clone()))
            .filter(|(reviewed, fresh)| reviewed != fresh);
        if matches!(answer, ApplyAnswer::Lost) {
            sent.after_loss = Some(reads.started_id(key));
            self.open = None;
            self.notices
                .insert(key.clone(), words::APPLY_NO_REPLY.into());
            if let Some((reviewed, _)) = chained {
                self.discard_unshown(&id.plan, reviewed);
            }
            return Some(refresh());
        }
        let retired = sent.retired.take();
        self.applying = None;
        let answer_kind = if matches!(answer, ApplyAnswer::Declined(_)) {
            AnswerKind::Declined
        } else {
            AnswerKind::Other
        };
        match answer {
            ApplyAnswer::Applied => {
                self.open = None;
                state.drafts.remove(key);
                self.ended(key);
                self.clear_named_comparison(key);
                self.rebase.remove(key);
                if let Some((reviewed, _)) = chained {
                    self.discard_unshown(&id.plan, reviewed);
                }
                Some(refresh())
            }
            ApplyAnswer::Refused(why) | ApplyAnswer::Declined(why) => {
                if let Some(open) = retired {
                    self.give_back_open(*open, None);
                    return None;
                }
                if matches!(answer_kind, AnswerKind::Declined) {
                    self.declined.insert(key.clone());
                }
                self.notices.insert(key.clone(), why);
                // The card stays to say why, in the window that owns it;
                // the app cancels it once that window leaves the draft.
                if self
                    .open
                    .as_ref()
                    .is_some_and(|open| !open.draft.matches(state))
                {
                    self.close();
                } else if matches!(key.part, DraftPart::PersonalProject(_)) {
                    // Proof may have been lost while the approval held the
                    // card open. A refusal must not restore that authority.
                    self.revalidate(state, reads);
                }
                // Apply again makes a fresh plan of its own.
                if let Some((_, fresh)) = chained {
                    self.discard_unshown(&id.plan, fresh);
                }
                None
            }
            ApplyAnswer::BaseChanged | ApplyAnswer::SharedRecordChanged => {
                if let Some((_, fresh)) = chained {
                    self.discard_unshown(&id.plan, fresh);
                }
                let reopen = retired.is_none();
                let Open { draft, plan } =
                    retired.map(|open| *open).or_else(|| self.open.take())?;
                self.give_back(&draft.id, plan);
                let after = matches!(answer, ApplyAnswer::BaseChanged).then_some(draft.generation);
                Some(self.require_refresh(reads, &draft, after, reopen))
            }
            ApplyAnswer::Lost => unreachable!("lost answers leave the Apply locked until re-read"),
        }
    }

    fn base_changed(&mut self, reads: &levels::Reads, draft: &Snapshot) -> Refresh {
        self.require_refresh(reads, draft, Some(draft.generation), true)
    }

    fn require_refresh(
        &mut self,
        reads: &levels::Reads,
        draft: &Snapshot,
        after_generation: Option<u64>,
        reopen: bool,
    ) -> Refresh {
        let key = &draft.id.key;
        self.keep_named_comparison(draft);
        self.rebase.insert(
            key.clone(),
            Rebase {
                after_generation,
                after_read: reads.started_id(key),
                read_returned: false,
            },
        );
        if key.part == DraftPart::Module {
            // The review that met the change goes on as the comparison of
            // the settings saved now with the draft, in the window that
            // began it; the waiting says why on the foot.
            if reopen {
                self.open_comparison(key, draft.id.owner);
            }
        } else {
            self.notices
                .insert(key.clone(), words::PLAN_BASE_CHANGED.into());
        }
        Refresh {
            key: key.clone(),
            close_watch: true,
        }
    }

    /// Release barriers only on a complete read started after the refusal or
    /// lost reply. A cached pair or one half of a new pair proves nothing.
    /// Budgets' draft then moves onto a fresh pair by itself. A module's
    /// draft doesn't: the read only lets the person compare it with the
    /// draft and revise the draft ([`Self::revise`]), even at the same
    /// generation. A draft of the person's own settings for one project
    /// stays as it is too, until its next review
    /// ([`Self::adopt_read`]). Once it has lost its proof of the project for
    /// good it has no next review, so the read that settles a lost reply
    /// also takes out each edit the person's file holds by then: that much
    /// was saved, and only the rest is left to discard.
    pub fn after_read(
        &mut self,
        state: &mut SettingsState,
        reads: &levels::Reads,
        key: &DraftKey,
    ) -> bool {
        let Some(id) = reads.ready_id(key) else {
            return false;
        };
        let unlocked = self.applying.as_ref().is_some_and(|sent| {
            sent.id.key() == key && sent.after_loss.is_some_and(|after| id > after)
        });
        if unlocked {
            self.applying = None;
            if state
                .drafts
                .get(key)
                .is_some_and(editing::Draft::personal_stranded)
            {
                state.drop_saved(key);
                self.draft_refreshed(key);
                if !state.drafts.contains_key(key) {
                    self.notices.remove(key);
                    self.ended(key);
                }
            }
        }
        let rebased = key.part == DraftPart::SpendLimits
            && self.rebase.get(key).is_some_and(|wait| {
                if id <= wait.after_read {
                    return false;
                }
                let Some(pair) = reads.pair(state, key) else {
                    return false;
                };
                let generation = pair.shown.base_generation;
                match wait.after_generation {
                    Some(before) => generation > before && state.rebase_draft(key),
                    None => state.revise_draft(key, generation),
                }
            });
        if rebased {
            self.rebase.remove(key);
        }
        let reread = matches!(key.part, DraftPart::Module | DraftPart::PersonalProject(_))
            && reads.pair(state, key).is_some()
            && self.rebase.get_mut(key).is_some_and(|wait| {
                id > wait.after_read && !std::mem::replace(&mut wait.read_returned, true)
            });
        if reread && matches!(key.part, DraftPart::PersonalProject(_)) {
            // There is no comparison to wait for: the draft can be reviewed
            // again, by a press made over this read. One drawn before it
            // acts no more, even if the generation is the same.
            self.rebase.remove(key);
            self.set_aside.insert(key.clone(), words::PLAN_BASE_CHANGED);
            self.draft_refreshed(key);
        }
        let comparable = key.part == DraftPart::Module
            && self
                .rebase
                .get(key)
                .is_some_and(|wait| id > wait.after_read);
        unlocked || rebased || comparable || reread
    }
}

#[cfg(test)]
mod level_tests {
    use serde_json::{Value, json};

    use super::test_plans::{Synthetic, row};
    use super::*;
    use crate::panes::settings::levels::{Half, Read, Reads, test_data};
    use crate::wire::settings::{EditAction, Level, decode_plan, decode_schema};

    pub(super) fn setup() -> (SettingsState, Reads, LevelReview, DraftKey, DraftKey) {
        let schema = decode_schema(br#"{"module_id":"a","schema_digest":"example","schema":{"properties":{"limit":{"type":"integer","default":1},"text":{"type":"integer"}}}}"#).unwrap();
        let mut state = SettingsState::default();
        state.schemas.insert("a".into(), Ok(schema));
        let workspace = DraftKey::new("a", Level::Workspace("W".into()));
        let project = DraftKey::new("a", Level::Project("B".into()));
        let mut reads = Reads::default();
        for (key, generation, value) in [(&workspace, 3, 4), (&project, 6, 9)] {
            let read = start(&mut reads, key);
            answer(&mut state, &mut reads, &read, generation, generation);
            assert!(
                state
                    .draft_forms(key)
                    .unwrap()
                    .stage("/limit", EditAction::Set(json!(value)))
            );
        }
        (state, reads, LevelReview::default(), workspace, project)
    }

    pub(super) fn start(reads: &mut Reads, key: &DraftKey) -> Read {
        reads
            .begin(key.clone(), None, &test_data::registry(), 1)
            .unwrap()
    }

    pub(super) fn answer(
        state: &mut SettingsState,
        reads: &mut Reads,
        read: &Read,
        shown: u64,
        above: u64,
    ) {
        for (half, generation) in [(Half::Shown, shown), (Half::Above, above)] {
            let show = test_data::show(
                read,
                half,
                generation,
                json!({"limit":1}),
                json!({"/limit":"default"}),
            );
            assert!(reads.receive(state, read, half, Some(show)));
        }
    }

    /// A plan for the draft `setup` holds at `key`: the workspace draft
    /// sets `/limit` to 4, shown through project A, and the project draft
    /// sets it to 9 in project B, each over the default of 1.
    pub(super) fn plan(key: &DraftKey, digest: &str) -> PlanAnswer {
        let value = match &key.level {
            Level::Workspace(_) => 4,
            _ => 9,
        };
        plan_setting(key, value, digest)
    }

    /// A plan setting `/limit` to `value` at `key`'s level.
    fn plan_setting(key: &DraftKey, value: i64, digest: &str) -> PlanAnswer {
        let project = match &key.level {
            Level::Workspace(_) => "A",
            Level::Project(id) => id.as_str(),
            Level::User => unreachable!("setup holds no Everywhere draft"),
        };
        let rows = json!([row(
            "a",
            Some(project),
            "/limit",
            (Some(json!(1)), "default"),
            (Some(json!(value)), key.level.layer()),
        )]);
        PlanAnswer::Plan(Synthetic::scoped("a", &key.level).fields(rows).plan(digest))
    }

    fn titled_value_card(body: &[u8]) -> Card {
        let envelope: Value = serde_json::from_slice(body).unwrap();
        let plan = decode_plan(&serde_json::to_vec(&envelope["reply"]).unwrap()).unwrap();
        let schema = decode_schema(include_bytes!(
            "../../../../../fixtures/config-settings-v1/schema-titled-values.reply.json"
        ))
        .unwrap();
        let mut state = SettingsState::default();
        state.schemas.insert("demo".into(), Ok(schema));
        plan_card(
            &state,
            &plan,
            CardContext {
                plan: &PlanId {
                    key: DraftKey::new("demo", Level::User),
                    owner: HERE,
                    serial: 1,
                },
                module: "demo",
                edits: 1,
                sent: false,
                failure: None,
            },
        )
    }

    #[test]
    fn the_applying_notice_uses_the_settings_page_name() {
        let applying = Waiting::Applying(DraftKey::new("basal", Level::User));
        assert_eq!(
            applying.notice(&SettingsState::default(), &Default::default()),
            Some(words::apply_in_progress("Automations"))
        );
    }

    #[test]
    fn module_edit_names_the_computer_not_a_phone_before_and_during_apply() {
        let body = include_bytes!(
            "../../../../../fixtures/config-settings-v1/plan-edit-titled-values.json"
        );
        let envelope: Value = serde_json::from_slice(body).unwrap();
        let mut plan = decode_plan(&serde_json::to_vec(&envelope["reply"]).unwrap()).unwrap();
        let state = SettingsState::default();
        let card = |module: &str, plan: &PlanView, sent| {
            plan_card(
                &state,
                plan,
                CardContext {
                    plan: &PlanId {
                        key: DraftKey::new(module, Level::User),
                        owner: HERE,
                        serial: 1,
                    },
                    module,
                    edits: 1,
                    sent,
                    failure: None,
                },
            )
        };
        assert!(plan.unstamped);
        assert!(card("demo", &plan, false).sentence.contains("at once"));
        plan.unstamped = false;
        for tighter in [false, true] {
            plan.tightening_only = tighter;
            let before = card("demo", &plan, false);
            assert_eq!(
                before.sentence,
                if tighter {
                    "This computer may ask you to verify it\u{2019}s you."
                } else {
                    "This computer asks you to verify it\u{2019}s you."
                }
            );
            assert_eq!(before.approve.unwrap().label, "Apply change");
            let during = card("demo", &plan, true);
            assert_eq!(during.sentence, words::APPLYING);
            assert!(during.sent);
        }
        plan.tightening_only = false;
        // An ordinary setting, in its module's own word.
        let fields = plan.raw["plan"]["changeset"]["fields"].as_array();
        let ordinary = serde_json::json!({"direction": "ordinary"});
        let all = vec![ordinary; fields.unwrap().len()];
        plan.raw["field_directions"] = all.into();
        assert_eq!(
            card("demo", &plan, false).sentence,
            "This computer may ask you to verify it\u{2019}s you."
        );
        plan.raw["field_directions"][0]["direction"] = "unknown".into();
        assert_eq!(
            card("demo", &plan, false).sentence,
            "This computer asks you to verify it\u{2019}s you."
        );
        plan.fields[0].module_id = "daemon".into();
        assert!(card("daemon", &plan, false).sentence.contains("phone"));
        assert!(card("daemon", &plan, true).sentence.contains("phone"));
    }

    #[test]
    fn pinned_titled_value_edit_shows_the_reviewed_change() {
        let card = titled_value_card(include_bytes!(
            "../../../../../fixtures/config-settings-v1/plan-edit-titled-values.json"
        ));
        assert_eq!(card.title, "Review 1 change");
        assert_eq!(card.changes.len(), 1);
        let change = &card.changes[0];
        assert_eq!(change.path, "/flow_install/self");
        assert_eq!(change.label, "self");
        assert_eq!(change.saved.source.as_deref(), Some("Set here"));
        assert_eq!(change.draft.source.as_deref(), Some("Set here"));
        assert_eq!(change.saved.lines, ["Ask me first"]);
        assert_eq!(change.draft.lines, ["Don't ask"]);
        assert_eq!(change.takes_effect.as_deref(), Some("Applies at once"));
        assert!(card.refusals.is_empty());
        assert_eq!(card.approve.unwrap().label, "Apply change");
    }

    #[test]
    fn pinned_titled_value_refusal_says_which_values_are_allowed() {
        let card = titled_value_card(include_bytes!(
            "../../../../../fixtures/config-settings-v1/plan-refused-titled-values.json"
        ));
        assert_eq!(card.title, "This change can’t be approved");
        assert_eq!(card.refusals, [r#"self: must be one of "allow", "ask""#]);
        assert!(card.changes.is_empty());
        assert!(card.approve.is_none());
    }

    fn approve(
        state: &SettingsState,
        reads: &Reads,
        review: &mut LevelReview,
        key: &DraftKey,
    ) -> ApplyId {
        let request = review.begin(state, reads, key, HERE).unwrap();
        review.receive_plan(state, reads, &request.id, plan(key, "apply-this-plan"));
        let approve = review
            .card(state, reads, key, HERE)
            .unwrap()
            .approve
            .unwrap();
        let (plan, operation) = (approve.plan, approve.operation);
        let mut wrong = operation.clone();
        wrong.target = "other-plan".into();
        assert!(review.apply_sent(state, reads, &plan, &wrong).is_none());
        let id = review.apply_sent(state, reads, &plan, &operation).unwrap();
        assert!(review.apply_sent(state, reads, &plan, &operation).is_none());
        id
    }

    /// The window that begins the reviews in these tests, and another.
    pub(super) const HERE: Owner = Owner(1);
    pub(super) const THERE: Owner = Owner(2);

    #[test]
    fn switching_levels_discards_open_and_late_plans_and_never_uses_the_other_draft() {
        let (state, reads, mut review, workspace, project) = setup();
        let a = review.begin(&state, &reads, &workspace, HERE).unwrap();
        assert_eq!(a.id.owner, HERE);
        assert_eq!(a.bases, BTreeMap::from([("a".into(), 3)]));
        assert_eq!(
            serde_json::to_value(&a.edits).unwrap(),
            json!([
                {"layer":"workspace", "module_id":"a", "path":"/limit", "workspace_id":"W", "set":4}
            ])
        );
        assert_eq!(
            review.available(&state, &reads, &workspace, HERE),
            Err(Waiting::Planning)
        );
        // The owner leaving the workspace level cancels the review it owns.
        assert!(review.cancel(&a.id));
        let b = review.begin(&state, &reads, &project, HERE).unwrap();
        assert_eq!(b.bases, BTreeMap::from([("a".into(), 6)]));
        assert_eq!(
            serde_json::to_value(&b.edits).unwrap(),
            json!([
                {"layer":"project", "module_id":"a", "path":"/limit", "project_id":"B", "set":9}
            ])
        );
        review.receive_plan(&state, &reads, &a.id, plan(&workspace, "stale-a"));
        assert!(review.card(&state, &reads, &project, HERE).is_none());
        assert!(review.card(&state, &reads, &workspace, HERE).is_none());
        assert_eq!(
            review.take_discards(),
            BTreeMap::from([("stale-a".into(), HERE)])
        );
        review.receive_plan(&state, &reads, &b.id, plan(&project, "open-b"));
        let card = review.card(&state, &reads, &project, HERE).unwrap();
        assert_eq!(card.id, b.id);
        assert_eq!(card.changes[0].draft.lines, ["9"]);
        assert_eq!(
            review.available(&state, &reads, &project, HERE),
            Err(Waiting::Open)
        );
        assert!(review.cancel(&b.id));
        assert!(review.card(&state, &reads, &project, HERE).is_none());
        assert_eq!(
            review.take_discards(),
            BTreeMap::from([("open-b".into(), HERE)])
        );
        assert_eq!(
            review
                .begin(&state, &reads, &workspace, HERE)
                .unwrap()
                .bases["a"],
            3
        );
    }

    #[test]
    fn neither_an_upper_failure_nor_a_generation_mismatch_can_start_review() {
        let (mut state, mut reads, mut review, workspace, _) = setup();
        let next = start(&mut reads, &workspace);
        assert_eq!(
            review.available(&state, &reads, &workspace, HERE),
            Err(Waiting::Above)
        );
        answer(&mut state, &mut reads, &next, 4, 3);
        assert_eq!(
            review.available(&state, &reads, &workspace, HERE),
            Err(Waiting::Above)
        );
        let failed = start(&mut reads, &workspace);
        assert!(reads.receive(&mut state, &failed, Half::Above, None));
        assert!(matches!(
            review.begin(&state, &reads, &workspace, HERE),
            Err(Waiting::Above)
        ));
    }

    #[test]
    fn apply_refusal_keeps_the_draft_and_a_stale_base_requests_a_read_with_the_watch_closed() {
        let (mut state, reads, mut review, workspace, _) = setup();
        let apply = approve(&state, &reads, &mut review, &workspace);
        assert!(
            review
                .receive_apply(
                    &mut state,
                    &reads,
                    &apply,
                    ApplyAnswer::Refused("Not approved".into())
                )
                .is_none()
        );
        assert!(!review.locked(&workspace));
        let card = review.card(&state, &reads, &workspace, HERE).unwrap();
        assert_eq!(card.failure.as_deref(), Some("Not approved"));
        let approve = card.approve.unwrap();
        let retry = review
            .apply_sent(&state, &reads, &approve.plan, &approve.operation)
            .unwrap();
        assert_ne!(retry, apply);
        assert_eq!(
            review.receive_apply(&mut state, &reads, &retry, ApplyAnswer::BaseChanged),
            Some(Refresh {
                key: workspace.clone(),
                close_watch: true
            })
        );
        // The review that met the change goes on as the window's comparison
        // of the saved settings with the draft, which can't be reviewed.
        assert_eq!(
            review.available(&state, &reads, &workspace, HERE),
            Err(Waiting::Comparing)
        );
        assert!(review.card(&state, &reads, &workspace, HERE).is_none());
        assert_eq!(
            state.drafts[&workspace].held()[0].action,
            EditAction::Set(json!(4))
        );
    }

    #[test]
    fn a_lost_approval_stays_locked_until_its_own_fresh_pair_and_does_not_resend() {
        let (mut state, mut reads, mut review, workspace, project) = setup();
        let abandoned = review.begin(&state, &reads, &workspace, HERE).unwrap().id;
        review.close();
        let apply = approve(&state, &reads, &mut review, &workspace);
        let before_loss = start(&mut reads, &workspace);
        assert_eq!(
            review.available(&state, &reads, &project, HERE),
            Err(Waiting::Applying(workspace.clone()))
        );
        assert!(review.locked(&workspace));
        assert!(review.draft_forms(&mut state, &workspace, HERE).is_none());
        assert!(!review.discard_draft(&mut state, &workspace, HERE));
        review
            .draft_forms(&mut state, &project, HERE)
            .unwrap()
            .type_value("/text", "not an integer");
        assert_eq!(
            review.receive_apply(&mut state, &reads, &apply, ApplyAnswer::Lost),
            Some(Refresh {
                key: workspace.clone(),
                close_watch: false
            })
        );
        review.receive_plan(
            &state,
            &reads,
            &abandoned,
            plan(&workspace, "apply-this-plan"),
        );
        assert!(review.take_discards().is_empty());
        answer(&mut state, &mut reads, &before_loss, 4, 4);
        assert!(!review.after_read(&mut state, &reads, &workspace));
        assert!(review.locked(&workspace));
        let fresh = start(&mut reads, &workspace);
        assert!(reads.receive(
            &mut state,
            &fresh,
            Half::Shown,
            Some(test_data::show(
                &fresh,
                Half::Shown,
                4,
                json!({"limit":1}),
                json!({})
            ))
        ));
        assert!(!review.after_read(&mut state, &reads, &workspace));
        assert!(reads.receive(
            &mut state,
            &fresh,
            Half::Above,
            Some(test_data::show(
                &fresh,
                Half::Above,
                4,
                json!({"limit":1}),
                json!({})
            ))
        ));
        assert!(review.after_read(&mut state, &reads, &workspace));
        assert!(!review.locked(&workspace));
        assert_eq!(review.notice(&workspace), Some(words::APPLY_NO_REPLY));
        assert!(review.take_discards().is_empty());

        assert!(
            review
                .receive_apply(&mut state, &reads, &apply, ApplyAnswer::Applied)
                .is_none()
        );
        assert!(state.drafts.contains_key(&workspace));
        assert_eq!(
            state.drafts[&project].typed_text("/text"),
            Some("not an integer")
        );
        assert_eq!(
            review.available(&state, &reads, &project, HERE),
            Err(Waiting::Invalid(1))
        );
        assert!(review.card(&state, &reads, &workspace, HERE).is_none());
        assert_eq!(review.available(&state, &reads, &workspace, HERE), Ok(()));
    }

    #[test]
    fn apply_success_clears_only_the_sent_draft_and_invalid_text_survives_elsewhere() {
        let (mut state, reads, mut review, workspace, project) = setup();
        let apply = approve(&state, &reads, &mut review, &workspace);
        review
            .draft_forms(&mut state, &project, HERE)
            .unwrap()
            .type_value("/text", "bad");
        assert_eq!(
            review.receive_apply(&mut state, &reads, &apply, ApplyAnswer::Applied),
            Some(Refresh {
                key: workspace.clone(),
                close_watch: false
            })
        );
        assert!(!state.drafts.contains_key(&workspace));
        assert_eq!(state.drafts[&project].typed_text("/text"), Some("bad"));
        assert_eq!(
            state.drafts[&project].held()[0].action,
            EditAction::Set(json!(9))
        );
        assert_eq!(
            review.available(&state, &reads, &project, HERE),
            Err(Waiting::Invalid(1))
        );
    }

    #[test]
    fn a_changed_draft_drops_a_late_plan_and_a_changed_schema_closes_an_open_plan() {
        let (mut state, reads, mut review, workspace, _) = setup();
        let first = review.begin(&state, &reads, &workspace, HERE).unwrap();
        review
            .draft_forms(&mut state, &workspace, HERE)
            .unwrap()
            .stage("/limit", EditAction::Set(json!(6)));
        review.draft_changed(&workspace);
        review.receive_plan(&state, &reads, &first.id, plan(&workspace, "before-edit"));
        assert_eq!(review.notice(&workspace), Some(words::REVIEW_DRAFT_CHANGED));
        assert!(review.card(&state, &reads, &workspace, HERE).is_none());
        assert_eq!(
            review.take_discards(),
            BTreeMap::from([("before-edit".into(), HERE)])
        );
        let second = review.begin(&state, &reads, &workspace, HERE).unwrap();
        review.receive_plan(
            &state,
            &reads,
            &second.id,
            plan_setting(&workspace, 6, "before-schema"),
        );
        assert!(review.card(&state, &reads, &workspace, HERE).is_some());
        review.retire_module_reviews("a");
        assert!(review.card(&state, &reads, &workspace, HERE).is_none());
        assert_eq!(
            review.take_discards(),
            BTreeMap::from([("before-schema".into(), HERE)])
        );
    }

    #[test]
    fn a_review_belongs_to_the_window_that_began_it_and_no_other_window_begins_one_beside_it() {
        let (mut state, reads, mut review, workspace, project) = setup();
        let request = review.begin(&state, &reads, &workspace, HERE).unwrap();
        // Another window on the same draft sees it locked; on another draft
        // it may edit and discard, but not review.
        for (key, why) in [(&workspace, Waiting::Elsewhere), (&project, Waiting::Busy)] {
            assert_eq!(review.available(&state, &reads, key, THERE), Err(why));
            assert!(review.begin(&state, &reads, key, THERE).is_err());
        }
        assert!(review.locked_for(&workspace, THERE));
        assert!(!review.locked_for(&workspace, HERE));
        assert!(!review.locked_for(&project, THERE));
        assert!(review.draft_forms(&mut state, &workspace, THERE).is_none());
        assert!(!review.discard_draft(&mut state, &workspace, THERE));
        assert!(review.draft_forms(&mut state, &project, THERE).is_some());
        // Another window's id never cancels the review, nor reaches its plan.
        let theirs = PlanId {
            owner: THERE,
            ..request.id.clone()
        };
        assert!(!review.cancel(&theirs));
        assert_eq!(review.unsent(), Some(&request.id));
        review.receive_plan(&state, &reads, &request.id, plan(&workspace, "mine"));
        assert!(review.card(&state, &reads, &workspace, THERE).is_none());
        assert!(
            review
                .open_plan(&state, &reads, &workspace, THERE)
                .is_none()
        );
        let card = review.card(&state, &reads, &workspace, HERE).unwrap();
        let approve = card.approve.unwrap();
        assert_eq!(approve.plan, request.id);
        assert!(
            review
                .apply_sent(&state, &reads, &theirs, &approve.operation)
                .is_none()
        );
        assert!(!review.cancel(&theirs));
        assert!(review.take_discards().is_empty());
        assert!(
            review
                .apply_sent(&state, &reads, &approve.plan, &approve.operation)
                .is_some()
        );
        // A sent approval locks the draft in every window, the owner's too,
        // and nothing can cancel it.
        assert!(review.locked_for(&workspace, HERE));
        assert_eq!(review.unsent(), None);
        assert!(!review.cancel(&request.id));
        assert_eq!(
            review.available(&state, &reads, &project, THERE),
            Err(Waiting::Applying(workspace.clone()))
        );
    }

    #[test]
    fn a_cancel_from_an_earlier_card_leaves_a_later_review_of_the_same_plan_alone() {
        let (state, reads, mut review, workspace, _) = setup();
        let first = review.begin(&state, &reads, &workspace, HERE).unwrap();
        review.receive_plan(&state, &reads, &first.id, plan(&workspace, "same"));
        let earlier = review.card(&state, &reads, &workspace, HERE).unwrap();
        assert_eq!(earlier.id, first.id);
        assert!(review.cancel(&earlier.id));
        assert_eq!(
            review.take_discards(),
            BTreeMap::from([("same".into(), HERE)])
        );
        let second = review.begin(&state, &reads, &workspace, HERE).unwrap();
        review.receive_plan(&state, &reads, &second.id, plan(&workspace, "same"));
        assert!(!review.cancel(&earlier.id));
        let later = review.card(&state, &reads, &workspace, HERE).unwrap();
        assert_eq!(later.id, second.id);
        assert!(review.take_discards().is_empty());
        let approve = later.approve.unwrap();
        let stale = earlier.approve.unwrap();
        assert_eq!(stale.operation, approve.operation);
        assert!(
            review
                .apply_sent(&state, &reads, &stale.plan, &stale.operation)
                .is_none()
        );
        assert!(
            review
                .apply_sent(&state, &reads, &approve.plan, &approve.operation)
                .is_some()
        );
    }
}
