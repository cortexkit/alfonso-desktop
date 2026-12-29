//! The skills of an existing Alfonso (agent): what each one stands at, what
//! the person may make of it, and the choices waiting for Save.
//!
//! Agent Coordination gives one row for each skill ([`InventorySkill`]):
//! the choice in effect, the default, the saved choice over that default
//! (its override; none while the skill follows the default) and the
//! choices it takes now. That read stays as it came, in [`Draft::read`].
//! What the person picks waits beside it, by the skill's id, and is never
//! written into it, so a row always says both what is saved and what Save
//! would send. A page holds one [`Draft`] for one Alfonso on one computer,
//! so an id here never means a skill of another.
//!
//! Every way to change a skill goes by the one rule in [`editable`] and
//! [`offer`]: a pick, a Reset, a confirmed choice and the batch Save sends.
//!
//! Each change also keeps what it was made against ([`Base`]). A newer read
//! leaves a change waiting only while that still holds. Otherwise the
//! change is forgotten for good, and the page asks the person to look
//! again, unless the newer read shows the skill saved just as they wanted.
//!
//! The rows are one list in the read's order, whatever a skill's source and
//! whatever its persona asks. They are facts, with words only for what the
//! persona asks and where the skill's shortcut in the prompt stands.

use std::collections::{BTreeMap, BTreeSet};

use super::Draft;
use crate::wire::agent_configuration::{
    Configuration, InventorySkill, SkillChange, SkillChoice, SkillDelivery, SkillInventory,
    SkillMode, SkillPersonaNeed, SkillPinState, SkillReasonCode,
};

/// The three choices of a skill, in the order its row shows them.
pub const SKILL_MODES: [SkillMode; 3] = [SkillMode::Off, SkillMode::Search, SkillMode::Pinned];

/// What the page says once choices waiting for Save were forgotten, or
/// refused, because the skills changed under them
/// ([`Draft::skills_changed`]).
pub const SKILLS_CHANGED: &str = "Skills changed. Review your choices again.";
/// What a row says while its skill's shortcut is saved but not yet in the
/// running prompt, and while it is taken away but still there.
pub const SHORTCUT_WAITS: &str = "Waiting to add the shortcut to the prompt.";
pub const SHORTCUT_LEAVES: &str = "Waiting to remove the shortcut from the prompt.";
/// What a row says when nothing tells whether the prompt has a shortcut.
pub const SHORTCUT_UNKNOWN: &str = "Couldn\u{2019}t check whether the prompt has its shortcut.";

/// Facts shared by all the skills shown. Only recommendations can stand at
/// the top: a requirement stays beside the choice that can't be changed.
#[derive(Default)]
pub struct SharedProvenance {
    pub source: Option<String>,
    pub recommendation: Option<String>,
}

impl SharedProvenance {
    pub fn from_items(items: &[InventorySkill], persona: Option<&str>) -> Self {
        let Some((first, rest)) = items.split_first() else {
            return Self::default();
        };
        let source = rest.iter().all(|skill| {
            skill.source.kind == first.source.kind && skill.source.label == first.source.label
        });
        let recommended = items
            .iter()
            .all(|skill| skill.persona_need == Some(SkillPersonaNeed::Recommended));
        Self {
            source: source.then(|| first.source.label.clone()),
            recommendation: recommended.then(|| persona_note(first, persona)).flatten(),
        }
    }
}

/// The choices the person may pick for `skill`: those Agent Coordination
/// allows. A skill over the limit of pinned skills never takes Pinned, even
/// if the row lists it.
pub fn offer(skill: &InventorySkill) -> BTreeSet<SkillMode> {
    let mut offer = skill.allowed.clone();
    if skill.reason_code == Some(SkillReasonCode::PinLimit) {
        offer.remove(&SkillMode::Pinned);
    }
    offer
}

/// Whether the person may change `skill` at all. A skill the persona
/// requires, one that needs a permission or an install, one whose source
/// can't be read, and one held for a reason this app doesn't know are
/// fixed; so are one with a choice this app can't show and one that offers
/// nothing to pick. Saved choices that disagree and a pin over the limit
/// are the person's to settle. A skill with no saved choice follows its
/// default, which holds nothing back.
pub fn editable(skill: &InventorySkill) -> bool {
    let open = match skill.reason_code {
        None | Some(SkillReasonCode::ConflictingChoices | SkillReasonCode::PinLimit) => true,
        Some(
            SkillReasonCode::PersonaRequired
            | SkillReasonCode::PermissionRequired
            | SkillReasonCode::NotInstalled
            | SkillReasonCode::SourceUnavailable
            | SkillReasonCode::Unknown,
        ) => false,
    };
    open && !unavailable(skill) && !offer(skill).is_empty()
}

/// Whether what `skill` stands at can't be shown: Agent Coordination
/// couldn't settle the choice in effect, or one of its choices is a word
/// this app doesn't know, which is never read as Off or Search.
fn unavailable(skill: &InventorySkill) -> bool {
    let known = |choice: &SkillChoice| choice.known().is_some();
    !(skill.effective.as_ref().is_some_and(known)
        && known(&skill.default)
        && skill.saved_override.as_ref().is_none_or(known))
}

/// Whether `skill` may be changed to `delivery` now. A Reset takes away a
/// saved choice, so it needs one.
fn allows(skill: &InventorySkill, delivery: SkillDelivery) -> bool {
    editable(skill)
        && match delivery {
            SkillDelivery::Mode(mode) => offer(skill).contains(&mode),
            SkillDelivery::Default => skill.saved_override.is_some(),
        }
}

fn effective(skill: &InventorySkill) -> Option<SkillMode> {
    skill.effective.as_ref()?.known()
}

fn saved(skill: &InventorySkill) -> Option<SkillMode> {
    skill.saved_override.as_ref()?.known()
}

/// Whether `skill`'s saved pin is over the limit of pinned skills, so
/// Search is in effect in its place without being what the person saved.
fn pin_over_limit(skill: &InventorySkill) -> bool {
    skill.reason_code == Some(SkillReasonCode::PinLimit)
        && saved(skill) == Some(SkillMode::Pinned)
        && effective(skill) == Some(SkillMode::Search)
}

/// A control of its own that saves the choice already in effect, where the
/// person never settled on it. The row's three choices show that one as
/// picked, and pressing the one already picked may do nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkillAction {
    /// Save Search in place of a pin over the limit.
    UseSearch,
    /// Save the choice in effect, for a skill whose older saved choices
    /// disagree.
    Keep(SkillMode),
}

impl SkillAction {
    /// The choice it saves.
    pub fn mode(self) -> SkillMode {
        match self {
            Self::UseSearch => SkillMode::Search,
            Self::Keep(mode) => mode,
        }
    }
}

/// The choice in effect that `skill` asks the person to confirm, if any.
fn to_confirm(skill: &InventorySkill) -> Option<SkillAction> {
    let action = if pin_over_limit(skill) {
        SkillAction::UseSearch
    } else if skill.reason_code == Some(SkillReasonCode::ConflictingChoices) {
        SkillAction::Keep(effective(skill)?)
    } else {
        return None;
    };
    allows(skill, SkillDelivery::Mode(action.mode())).then_some(action)
}

/// What waits for Save on `skill` once the person picks `mode`, which it
/// allows, while `pending` waits.
fn picked(
    skill: &InventorySkill,
    pending: Option<SkillDelivery>,
    mode: SkillMode,
) -> Option<SkillDelivery> {
    let pick = Some(SkillDelivery::Mode(mode));
    // While older saved choices disagree, none of them settles the matter:
    // any pick is worth saving, the one in effect and the one the row
    // calls saved included.
    if skill.reason_code == Some(SkillReasonCode::ConflictingChoices) {
        return pick;
    }
    let in_effect = effective(skill) == Some(mode);
    match saved(skill) {
        // It follows its default to this choice already, and goes on doing
        // so: picking it saves nothing.
        None if in_effect => None,
        Some(saved) if saved == mode => None,
        // The choice shown as picked, pressed with nothing waiting. A pin
        // over the limit is the exception: there Search is not what the
        // person saved, so picking it is a change.
        Some(_) if in_effect && pending.is_none() && !pin_over_limit(skill) => None,
        _ => pick,
    }
}

/// What a skill lets the person do, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Restriction {
    reason: Option<SkillReasonCode>,
    offer: BTreeSet<SkillMode>,
    fixed: bool,
}

/// What a change to a skill was made against: everything about the skill
/// that the person's choice went by. The rest of its row, such as its title
/// or whether the running prompt has its shortcut yet, may change without
/// making the choice another one.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Base {
    /// The revision of the inventory the skill was read in.
    inventory: String,
    saved: Option<SkillChoice>,
    allowed: BTreeSet<SkillMode>,
    restriction: Restriction,
    /// The default, for a Reset alone: no other change goes by it.
    default: Option<SkillChoice>,
}

impl Base {
    fn of(inventory: &SkillInventory, skill: &InventorySkill, delivery: SkillDelivery) -> Self {
        Self {
            inventory: inventory.revision.clone(),
            saved: skill.saved_override.clone(),
            allowed: skill.allowed.clone(),
            restriction: Restriction {
                reason: skill.reason_code,
                offer: offer(skill),
                fixed: !editable(skill),
            },
            default: (delivery == SkillDelivery::Default).then(|| skill.default.clone()),
        }
    }
}

/// What becomes of a waiting change when a newer read arrives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rebased {
    /// What it was made against still holds: it goes on waiting.
    Kept,
    /// The skill is saved as the change would have saved it, so nothing is
    /// left to save.
    Settled,
    /// The skill changed in another way, or can't be found.
    Lost,
}

/// One skill's change waiting for Save.
#[derive(Clone, Debug, PartialEq, Eq)]
struct SkillDraft {
    delivery: SkillDelivery,
    base: Base,
}

impl SkillDraft {
    /// What becomes of this change to the skill `id` over the inventory
    /// `now`, or without one.
    fn rebased(&self, id: &str, now: Option<&SkillInventory>) -> Rebased {
        let Some(now) = now.filter(|now| now.revision == self.base.inventory) else {
            return Rebased::Lost;
        };
        let Some(skill) = now.items.iter().find(|skill| skill.id == id) else {
            return Rebased::Lost;
        };
        if Base::of(now, skill, self.delivery) == self.base {
            Rebased::Kept
        } else if self.settled_by(skill) {
            Rebased::Settled
        } else {
            Rebased::Lost
        }
    }

    /// Whether `skill` is saved the way this change would leave it. For a
    /// Reset that is no saved choice at all: a saved choice equal to the
    /// default is not the default.
    fn settled_by(&self, skill: &InventorySkill) -> bool {
        let outcome = match self.delivery {
            SkillDelivery::Default => None,
            SkillDelivery::Mode(mode) => Some(SkillChoice::Known(mode)),
        };
        // Where older saved choices disagree, the person may have confirmed
        // the very one the row already called saved. Finding it still saved
        // then settles nothing while they go on disagreeing.
        let was_saved = self.base.saved == outcome;
        let disagree = skill.reason_code == Some(SkillReasonCode::ConflictingChoices);
        skill.saved_override == outcome && !(was_saved && disagree)
    }
}

/// The changes to skills waiting for Save, by the skill's id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct SkillDrafts {
    by_id: BTreeMap<String, SkillDraft>,
    /// A newer read, or a refusal, made this forget a change the person had
    /// not saved, and they haven't changed a skill since.
    lost: bool,
}

impl SkillDrafts {
    fn get(&self, id: &str) -> Option<SkillDelivery> {
        self.by_id.get(id).map(|draft| draft.delivery)
    }

    /// Makes `delivery` what waits for `skill`, one of `inventory`'s, or
    /// nothing. Says whether that changed anything. A change is the person
    /// looking at the skills again, so it ends the notice of a lost one.
    fn set(
        &mut self,
        inventory: &SkillInventory,
        skill: &InventorySkill,
        delivery: Option<SkillDelivery>,
    ) -> bool {
        if self.get(&skill.id) == delivery {
            return false;
        }
        match delivery {
            Some(delivery) => {
                let base = Base::of(inventory, skill, delivery);
                self.by_id
                    .insert(skill.id.clone(), SkillDraft { delivery, base });
            }
            None => {
                self.by_id.remove(&skill.id);
            }
        }
        self.lost = false;
        true
    }

    /// Forgets every change and the notice of a lost one. Says whether there
    /// was anything to forget.
    pub(super) fn clear(&mut self) -> bool {
        std::mem::take(self) != Self::default()
    }

    /// Forgets the changes `refused` names, which Agent Coordination refused
    /// because the skills are no longer as they were read, for the person to
    /// make again. One changed since it was sent, or made against another
    /// inventory, was never refused and goes on waiting. The page says the
    /// skills changed even where none of them still waits: it is the answer
    /// to the person's press.
    fn refused(&mut self, refused: Option<&SkillBatch>) {
        self.by_id
            .retain(|id, draft| !refused.is_some_and(|sent| sent.holds(id, draft)));
        self.lost = true;
    }

    /// Takes a newer read's inventory, or that it has none: each change is
    /// kept or forgotten by itself ([`SkillDraft::rebased`]). A choice the
    /// person made against one inventory is never sent against another, and
    /// a read with no inventory names no skill to send one for, so either
    /// forgets them all.
    pub(super) fn reread(&mut self, now: Option<&SkillInventory>) {
        let mut lost = false;
        self.by_id.retain(|id, draft| {
            let rebased = draft.rebased(id, now);
            lost |= rebased == Rebased::Lost;
            rebased == Rebased::Kept
        });
        self.lost |= lost;
    }
}

/// The choices for skills one press on Save sends, at least one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SkillBatch {
    pub(super) changes: Vec<SkillChange>,
    /// The revision of the inventory they were made against.
    pub(super) inventory: String,
}

impl SkillBatch {
    /// Whether it sent `draft`, waiting for the skill `id`, as it stands.
    fn holds(&self, id: &str, draft: &SkillDraft) -> bool {
        self.inventory == draft.base.inventory
            && self.changes.contains(&SkillChange::new(id, draft.delivery))
    }
}

/// One skill's row on the page: the skill as read, and what stands over it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillRow<'a> {
    /// The skill as Agent Coordination last gave it, with its title, its
    /// source, what its persona asks and any reason it gave.
    pub skill: &'a InventorySkill,
    /// The person can't change it: it takes no pick and offers no Reset.
    pub locked: bool,
    /// What it stands at can't be shown, so nothing is selected.
    pub unavailable: bool,
    /// The choice shown as picked: the one waiting for Save, else the one in
    /// effect. None while it is unavailable, or while a Reset waits whose
    /// default isn't among the choices offered.
    pub selected: Option<SkillMode>,
    /// Which of [`SKILL_MODES`] the person may pick.
    pub enabled: [bool; 3],
    /// The default a Reset would go back to; none while the row offers no
    /// Reset, because it is locked, follows its default already, or has a
    /// Reset waiting.
    pub reset_to: Option<SkillMode>,
    /// The choice in effect to confirm, until that very choice waits.
    pub action: Option<SkillAction>,
    /// The change waiting for Save.
    pub pending: Option<SkillDelivery>,
    /// The saved choice to name beside the selected one: a pin over the
    /// limit, which stays saved until another choice is.
    pub saved: Option<SkillMode>,
    /// The default to name while a Reset to it waits and no choice can show
    /// it.
    pub default: Option<SkillMode>,
}

impl SkillRow<'_> {
    /// What the persona asks of the skill, naming it by its title `persona`
    /// where that is known: "Recommended by Software engineering". None for
    /// a skill it leaves open or says nothing about.
    pub fn persona_note(&self, persona: Option<&str>) -> Option<String> {
        persona_note(self.skill, persona)
    }

    /// Where the skill's shortcut in the running prompt stands, while that
    /// isn't settled. It says nothing of whether the skill may be used: a
    /// shortcut still to be removed is only text left in the prompt. A row
    /// that is unavailable as a whole doesn't add that this is unknown too.
    pub fn prompt_status(&self) -> Option<&'static str> {
        match self.skill.pin_state {
            SkillPinState::Absent | SkillPinState::Present => None,
            SkillPinState::PendingAdd => Some(SHORTCUT_WAITS),
            SkillPinState::PendingRemove => Some(SHORTCUT_LEAVES),
            SkillPinState::Unknown => (!self.unavailable).then_some(SHORTCUT_UNKNOWN),
        }
    }
}

fn persona_note(skill: &InventorySkill, persona: Option<&str>) -> Option<String> {
    let asks = match skill.persona_need? {
        SkillPersonaNeed::Mandatory => "Required",
        SkillPersonaNeed::Recommended => "Recommended",
        SkillPersonaNeed::Optional => return None,
    };
    let persona = persona
        .filter(|title| !title.trim().is_empty())
        .unwrap_or("the persona");
    Some(format!("{asks} by {persona}"))
}

/// The skill `id` of `read`, with the inventory that lists it.
fn skill_in<'a>(
    read: &'a Configuration,
    id: &str,
) -> Option<(&'a SkillInventory, &'a InventorySkill)> {
    let inventory = read.skill_inventory.as_deref()?;
    let skill = inventory.items.iter().find(|skill| skill.id == id)?;
    Some((inventory, skill))
}

impl Draft {
    /// Picks `mode` for the skill `id`. A choice the skill doesn't offer
    /// changes nothing, a change already waiting included.
    pub fn pick_skill(&mut self, id: &str, mode: SkillMode) -> bool {
        let Some((inventory, skill)) = skill_in(&self.read, id) else {
            return false;
        };
        if !allows(skill, SkillDelivery::Mode(mode)) {
            return false;
        }
        let next = picked(skill, self.skills.get(id), mode);
        self.skills.set(inventory, skill, next)
    }

    /// Takes the saved choice off the skill `id`, so it follows its default
    /// again. That is a change even where the two are the same: the skill
    /// then follows a default that changes later.
    pub fn reset_skill(&mut self, id: &str) -> bool {
        let Some((inventory, skill)) = skill_in(&self.read, id) else {
            return false;
        };
        allows(skill, SkillDelivery::Default)
            && self
                .skills
                .set(inventory, skill, Some(SkillDelivery::Default))
    }

    /// Confirms the choice in effect for the skill `id`, from the control
    /// drawn for `action`. A control drawn for a choice the skill no longer
    /// asks to confirm does nothing.
    pub fn confirm_skill(&mut self, id: &str, action: SkillAction) -> bool {
        let Some((inventory, skill)) = skill_in(&self.read, id) else {
            return false;
        };
        let pick = SkillDelivery::Mode(action.mode());
        to_confirm(skill) == Some(action) && self.skills.set(inventory, skill, Some(pick))
    }

    /// Whether a newer read made the page forget choices for skills that
    /// were waiting for Save, or a refusal said they went by skills that
    /// have changed, for the page to say so ([`SKILLS_CHANGED`]): once,
    /// however many went, until the person changes a skill again or undoes
    /// every change.
    pub fn skills_changed(&self) -> bool {
        self.skills.lost
    }

    /// The change waiting for `skill`, while the read still allows it.
    fn skill_pending(&self, skill: &InventorySkill) -> Option<SkillDelivery> {
        self.skills
            .get(&skill.id)
            .filter(|delivery| allows(skill, *delivery))
    }

    /// The skill changes Save sends, in the read's order: only those the
    /// person made, and only what the read allows.
    pub fn skill_changes(&self) -> Vec<SkillChange> {
        self.read
            .skill_inventory
            .iter()
            .flat_map(|inventory| &inventory.items)
            .filter_map(|skill| {
                let delivery = self.skill_pending(skill)?;
                Some(SkillChange::new(&skill.id, delivery))
            })
            .collect()
    }

    /// The choices for skills as Save sends them, with the inventory they go
    /// by; none while no skill changes. A choice made against an earlier
    /// inventory is forgotten as a newer one is read, so the read's own is
    /// what each was made against.
    pub(super) fn skill_batch(&self) -> Option<SkillBatch> {
        let inventory = self.read.skill_inventory.as_ref()?;
        let changes = self.skill_changes();
        (!changes.is_empty()).then(|| SkillBatch {
            changes,
            inventory: inventory.revision.clone(),
        })
    }

    /// Takes a refusal over the skills of a batch that sent `sent` for
    /// them, for the page to ask the person to look at them again.
    pub(super) fn skills_refused(&mut self, sent: Option<&SkillBatch>) {
        self.skills.refused(sent);
    }

    /// The rows of the read's skills, in the order it lists them, each made
    /// as it is asked for. None without an inventory.
    pub fn skill_rows(&self) -> impl Iterator<Item = SkillRow<'_>> {
        self.read
            .skill_inventory
            .iter()
            .flat_map(|inventory| &inventory.items)
            .map(|skill| self.skill_row(skill))
    }

    /// The row of `skill`, one of the read's, so a long list can make only
    /// the rows in sight.
    pub fn skill_row<'a>(&self, skill: &'a InventorySkill) -> SkillRow<'a> {
        let locked = !editable(skill);
        let unavailable = unavailable(skill);
        let offer = if locked {
            BTreeSet::new()
        } else {
            offer(skill)
        };
        let pending = self.skill_pending(skill);
        let resetting = pending == Some(SkillDelivery::Default);
        let default = skill.default.known();
        let selected = match pending {
            Some(SkillDelivery::Mode(mode)) => Some(mode),
            Some(SkillDelivery::Default) => default.filter(|mode| offer.contains(mode)),
            None if unavailable => None,
            None => effective(skill),
        };
        SkillRow {
            skill,
            locked,
            unavailable,
            selected,
            enabled: SKILL_MODES.map(|mode| offer.contains(&mode)),
            reset_to: default.filter(|_| !resetting && allows(skill, SkillDelivery::Default)),
            action: to_confirm(skill)
                .filter(|action| pending != Some(SkillDelivery::Mode(action.mode()))),
            pending,
            saved: saved(skill).filter(|_| pin_over_limit(skill)),
            default: default.filter(|_| resetting && selected.is_none()),
        }
    }
}

#[cfg(test)]
mod tests;
