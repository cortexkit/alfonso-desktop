use std::collections::{BTreeMap, BTreeSet};

use super::{ChangeToken, Revision};
use crate::wire::quick_sessions::{
    Candidate, PersonaChoices, Selector, Slot, SlotState, classify_selector,
};

/// Why a slot or candidate stays visible but cannot authorize a new session or a save.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemProblem {
    /// A `local:` selector that does not match the private selector grammar.
    MalformedSelector,
    /// A not-installed slot naming a private persona without its `@<digest>`
    /// suffix. The person can replace it; nothing supplies the digest for it.
    StaleSelector,
    /// The same selector appears more than once among the slots, or more than
    /// once among the candidates. Every occurrence is unusable.
    Duplicate,
    /// A slot reported as not installed, with no version.
    MissingVersion,
    /// The version is empty, or a private version differs from its digest.
    VersionMismatch,
}

/// A candidate from the latest applied read, with the local identity check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChoiceCandidate {
    /// The candidate exactly as the computer reported it.
    pub candidate: Candidate,
    /// Why the candidate cannot be picked, if its identity is unusable. The
    /// service's own eligibility decision is kept separately in the candidate.
    pub problem: Option<ItemProblem>,
}

impl ChoiceCandidate {
    /// Whether the person can pick this candidate: its identity is usable and
    /// the service reported it eligible.
    pub fn is_pickable(&self) -> bool {
        self.problem.is_none() && self.candidate.eligible
    }
}

/// One of the three configured choices, with its local identity check and
/// the same-selector candidate it pairs with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChoiceSlot {
    /// The slot exactly as the computer reported it.
    pub slot: Slot,
    /// Why the slot cannot authorize use, if its identity or version is unusable.
    pub problem: Option<ItemProblem>,
    /// The candidate with the exact same selector in the latest applied read.
    /// A save never pairs a slot with an older reviewed copy of a candidate.
    pub paired: Option<ChoiceCandidate>,
}

impl ChoiceSlot {
    /// Whether a first message may use this slot: the slot is usable and ready,
    /// and its paired candidate is usable, eligible and on the same version.
    pub fn is_sendable(&self) -> bool {
        self.sendable_candidate().is_some()
    }

    pub(super) fn sendable_candidate(&self) -> Option<&ChoiceCandidate> {
        let paired = self.paired.as_ref()?;
        (self.problem.is_none()
            && self.slot.state == SlotState::Ready
            && paired.is_pickable()
            && self.slot.version.as_deref() == Some(paired.candidate.version.as_str()))
        .then_some(paired)
    }
}

/// The owner's persona choices as last applied by a read or a save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppliedChoices {
    revision: Revision,
    verified: bool,
    slots: [ChoiceSlot; 3],
    candidates: Vec<ChoiceCandidate>,
    without_project: bool,
    set_model: bool,
}

impl AppliedChoices {
    /// Advances on every applied read or save of this owner's choices.
    pub fn revision(&self) -> Revision {
        self.revision
    }

    /// False when the choices are Unverified: after link loss, an unclear
    /// save, a save whose receipt differed from what was reviewed, or a save
    /// during which a read changed a reviewed candidate. Unverified choices
    /// authorize no new session and no save until a fresh read applies.
    pub fn is_verified(&self) -> bool {
        self.verified
    }

    /// The three configured choices in picker order, including unusable ones.
    pub fn slots(&self) -> &[ChoiceSlot; 3] {
        &self.slots
    }

    /// The candidates of the latest applied read, in provider order.
    pub fn candidates(&self) -> &[ChoiceCandidate] {
        &self.candidates
    }

    /// Whether the computer opens a session without a project, as the latest
    /// applied read said. Like the personas it stands only while the choices
    /// are verified. This one answer decides for every computer, this one
    /// and a paired one alike.
    pub fn opens_without_project(&self) -> bool {
        self.verified && self.without_project
    }

    /// Whether the computer changes the model of a session that runs there,
    /// as the latest applied read said, and under the same conditions as
    /// [`Self::opens_without_project`].
    pub fn changes_models(&self) -> bool {
        self.verified && self.set_model
    }

    pub(super) fn read(revision: Revision, read: PersonaChoices) -> Self {
        let (without_project, set_model) = (read.without_project, read.set_model);
        let candidates = check_candidates(read.candidates);
        let slots = pair_slots(read.slots, &candidates);
        Self {
            revision,
            verified: true,
            slots,
            candidates,
            without_project,
            set_model,
        }
    }

    /// Commit the slots a save returned for the triple it submitted, paired
    /// with the candidates of the latest applied read.
    pub(super) fn saved(&self, revision: Revision, slots: [Slot; 3], verified: bool) -> Self {
        Self {
            revision,
            verified,
            slots: pair_slots(slots, &self.candidates),
            candidates: self.candidates.clone(),
            without_project: self.without_project,
            set_model: self.set_model,
        }
    }

    /// Whether the latest applied read still offers a reviewed candidate as
    /// it was reviewed: present, usable, eligible and on the same version.
    pub(super) fn offers(&self, reviewed: &Candidate) -> bool {
        self.candidates
            .iter()
            .find(|candidate| candidate.candidate.persona == reviewed.persona)
            .is_some_and(|candidate| {
                candidate.is_pickable() && candidate.candidate.version == reviewed.version
            })
    }

    pub(super) fn unverify(&mut self) {
        self.verified = false;
    }

    /// What the change token of each slotted selector depends on. A selector
    /// absent from the slots has no mark.
    fn marks(&self) -> BTreeMap<&str, Mark> {
        let mut marks: BTreeMap<&str, Mark> = BTreeMap::new();
        for slot in &self.slots {
            marks
                .entry(slot.slot.persona.as_str())
                .or_default()
                .push(SlotMark {
                    state: state_rank(slot.slot.state),
                    version: slot.slot.version.clone(),
                    usable: slot.problem.is_none(),
                    paired: slot.paired.as_ref().map(|paired| PairedMark {
                        eligible: paired.candidate.eligible,
                        version: paired.candidate.version.clone(),
                        usable: paired.problem.is_none(),
                    }),
                });
        }
        // Slot order is not part of a selector's identity, so a reorder
        // leaves every mark unchanged.
        for mark in marks.values_mut() {
            mark.sort();
        }
        marks
    }
}

/// Check each slot and pair it with the first candidate carrying its exact
/// selector. When that selector is repeated among the candidates, every copy
/// is already marked unusable, so the first one stands for all of them.
fn pair_slots(slots: [Slot; 3], candidates: &[ChoiceCandidate]) -> [ChoiceSlot; 3] {
    let problems = slot_problems(&slots);
    let [a, b, c] = slots;
    let [pa, pb, pc] = problems;
    [(a, pa), (b, pb), (c, pc)].map(|(slot, problem)| ChoiceSlot {
        paired: candidates
            .iter()
            .find(|candidate| candidate.candidate.persona == slot.persona)
            .cloned(),
        slot,
        problem,
    })
}

fn slot_problems(slots: &[Slot; 3]) -> [Option<ItemProblem>; 3] {
    let repeated = repeated(slots.iter().map(|slot| slot.persona.as_str()));
    slots.each_ref().map(|slot| {
        selector_problem(&slot.persona, slot.state)
            .or_else(|| {
                repeated
                    .contains(slot.persona.as_str())
                    .then_some(ItemProblem::Duplicate)
            })
            .or_else(|| match &slot.version {
                None => Some(ItemProblem::MissingVersion),
                Some(_) if !slot.has_matching_version() => Some(ItemProblem::VersionMismatch),
                Some(_) => None,
            })
    })
}

fn check_candidates(candidates: Vec<Candidate>) -> Vec<ChoiceCandidate> {
    let problems: Vec<Option<ItemProblem>> = {
        let repeated = repeated(candidates.iter().map(|c| c.persona.as_str()));
        candidates
            .iter()
            .map(|candidate| {
                selector_problem(&candidate.persona, SlotState::Ready)
                    .or_else(|| {
                        repeated
                            .contains(candidate.persona.as_str())
                            .then_some(ItemProblem::Duplicate)
                    })
                    .or_else(|| {
                        (!candidate.has_matching_version()).then_some(ItemProblem::VersionMismatch)
                    })
            })
            .collect()
    };
    candidates
        .into_iter()
        .zip(problems)
        .map(|(candidate, problem)| ChoiceCandidate { candidate, problem })
        .collect()
}

/// The selectors that occur more than once, counted in a single pass.
fn repeated<'a>(selectors: impl Iterator<Item = &'a str>) -> BTreeSet<&'a str> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for selector in selectors {
        *counts.entry(selector).or_default() += 1;
    }
    counts
        .into_iter()
        .filter(|(_, count)| *count > 1)
        .map(|(selector, _)| selector)
        .collect()
}

fn selector_problem(selector: &str, state: SlotState) -> Option<ItemProblem> {
    if classify_selector(selector) != Selector::MalformedPrivate {
        return None;
    }
    // A configured slot may predate digests. It is stale only when adding a
    // digest would make it well-formed; the digest here is never used.
    let digestless = !selector.contains('@')
        && matches!(
            classify_selector(&format!("{selector}@{}", "0".repeat(64))),
            Selector::Private { .. }
        );
    Some(if digestless && state == SlotState::NotInstalled {
        ItemProblem::StaleSelector
    } else {
        ItemProblem::MalformedSelector
    })
}

fn state_rank(state: SlotState) -> u8 {
    match state {
        SlotState::Ready => 0,
        SlotState::NotInstalled => 1,
        SlotState::Unsupported => 2,
    }
}

type Mark = Vec<SlotMark>;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct SlotMark {
    state: u8,
    version: Option<String>,
    usable: bool,
    paired: Option<PairedMark>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct PairedMark {
    eligible: bool,
    version: String,
    usable: bool,
}

/// Per-selector change tokens of one owner. A token never returns to an
/// earlier value, so a press bound to it stays stale even if the selector's
/// state later matches the pressed state again.
#[derive(Debug, Default)]
pub(super) struct Tokens(BTreeMap<String, (Option<Mark>, ChangeToken)>);

impl Tokens {
    pub(super) fn get(&self, selector: &str) -> Option<ChangeToken> {
        self.0.get(selector).map(|(_, token)| *token)
    }

    /// Advance the token of every selector whose mark changed between the
    /// previously applied choices and `applied`.
    pub(super) fn update(&mut self, applied: &AppliedChoices, mut next: impl FnMut() -> u64) {
        let marks = applied.marks();
        for (selector, (mark, token)) in &mut self.0 {
            let current = marks.get(selector.as_str());
            if mark.as_ref() != current {
                *mark = current.cloned();
                *token = ChangeToken(next());
            }
        }
        for (selector, mark) in marks {
            if !self.0.contains_key(selector) {
                self.0
                    .insert(selector.to_owned(), (Some(mark), ChangeToken(next())));
            }
        }
    }
}
