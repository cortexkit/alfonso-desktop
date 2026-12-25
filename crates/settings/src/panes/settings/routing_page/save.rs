//! One press of Save changes, step by step: the plan, the check that the
//! effect is still the one shown, and the apply, with every way it can end.
//! Answers in codes; the sentences are in [`super::words`].
//!
//! [`Save`] sends nothing itself. After each event of the page, also one
//! that is told only to [`PageDraft`], the app calls [`Save::poll`] and then
//! [`PageDraft::poll`], sends at once what they give, and hands each answer
//! to the method named after its step. A step is given out only when it is
//! to be sent, so nothing waits outside of here while the connection it was
//! meant for ends. No plan and no apply is ever given out twice.
//!
//! An apply that was given out may have taken effect whatever comes after.
//! If its answer is lost, one read of the module's settings
//! (`config.show`) says what happened.

use std::collections::BTreeMap;

use serde_json::json;

use super::super::editing::known_field;
use super::super::label_of;
use super::super::levels::Reads;
use super::super::review::{LevelReview, change_label};
use super::check::{CheckRead, Held, Press, Unsavable, savable};
use super::draft::{LinkId, Off, PageDraft, SaveEnd};
use crate::gate::Operation;
use crate::panes::settings::state::SettingsState;
use crate::wire::Op;
use crate::wire::health::ModuleNames;
use crate::wire::routing_page::{Base, Failure, Page, PageQuery};
use crate::wire::settings::{Edit, PlanView, Schema, Show, refusal_sentence};

mod answers;
#[cfg(test)]
mod tests;

pub use answers::{ApplyAnswer, PlanAnswer, show_answer};

/// The gate kind of Save changes: one press authorizes planning exactly the
/// draft's edits, the check read, and applying that plan.
pub const KIND: &str = "config.plan";

/// How Subconscious refuses a plan or an apply made on settings that were
/// saved again since.
pub(super) const CHANGED: &str = "config_changed_since_review";

/// One request a save waits for. Its number is never used again, so an
/// answer names the request it belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StepId(u64);

/// A call to make now, over the connection there is now. All go to this
/// computer's own daemon.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// `config.plan` of these edits on these base generations.
    Plan {
        id: StepId,
        bases: BTreeMap<String, u64>,
        edits: Vec<Edit>,
    },
    /// `route.settings_page` with the draft as it was at the press.
    Check { id: StepId, query: PageQuery },
    /// `config.apply` of the plan with this digest.
    Apply { id: StepId, digest: String },
    /// `config.show` of the module's settings, without a project.
    Show { id: StepId, module_id: String },
    /// `config.plan_discard` of a plan that won't be applied. Nothing waits
    /// for its answer.
    Discard { digest: String },
}

/// What [`Save::poll`] did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Turn {
    pub requests: Vec<Request>,
    /// Whether anything a window shows may have changed.
    pub changed: bool,
}

/// What Settings holds at this moment, which a draft and its plan are
/// checked against. `reads` and `review` are the ones Settings itself uses.
#[derive(Clone, Copy)]
pub struct Settings<'a> {
    pub state: &'a SettingsState,
    pub reads: &'a Reads,
    pub review: &'a LevelReview,
    pub names: &'a ModuleNames,
}

/// Why Save changes is off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotYet {
    /// There is no change, or something is still on its way. The draft may
    /// say more ([`PageDraft::off`]).
    Unsettled,
    /// Routing doesn't know the draft's whole effect. The page's
    /// `changes.unknown` says why.
    EffectUnknown,
    Unsavable(Unsavable),
}

/// When saved settings take effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TakesEffect {
    AtOnce,
    /// Once Subconscious has restarted.
    AfterRestart,
    /// When the module next starts.
    AtNextStart,
}

/// Why nothing was saved. The draft is kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotSaved {
    /// The person declined this computer's check.
    Declined,
    /// Routing gives another effect than the one shown at the press. The
    /// page shows the new one, and saving it needs a new press.
    OtherEffect,
    /// Routing gave no usable answer to the check read.
    Unchecked,
    /// Subconscious refused, for these reasons in Settings' words.
    Refused(Vec<String>),
    /// The plan isn't exactly the draft's edits.
    Mismatch,
    /// No answer came, and nothing was saved as far as is known.
    NoAnswer,
    LinkChanged,
}

/// What a save says while it runs and after it ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Says {
    Saving,
    /// This computer's check may be open and wait for the person.
    WaitingForCheck,
    Saved(TakesEffect),
    NotSaved(NotSaved),
    /// It can't be told whether the settings were saved. Only
    /// [`Save::discard`] goes on from here, or the read of the module's
    /// settings if it still waits for a connection.
    Uncertain,
}

/// What stays of an admitted plan.
struct Planned {
    digest: String,
    /// Whether applying it may open this computer's check.
    asks: bool,
    takes_effect: TakesEffect,
}

impl Planned {
    fn of(plan: &PlanView) -> Self {
        let waits = &plan.transitions;
        let takes_effect = if waits.iter().any(|each| each.waits_for_daemon_restart) {
            TakesEffect::AfterRestart
        } else if waits.iter().any(|each| each.waits_for_next_start) {
            TakesEffect::AtNextStart
        } else {
            TakesEffect::AtOnce
        };
        Self {
            digest: plan.digest.clone(),
            asks: !plan.unstamped && !plan.tightening_only,
            takes_effect,
        }
    }
}

/// What a running save does next, or waits for.
enum Step {
    Plan,
    Check(Planned),
    Apply(Planned),
    /// The apply's answer was lost, so the module's settings are read.
    Show(TakesEffect),
}

struct Run {
    press: Press,
    /// The connection of the press; for [`Step::Show`], of its request.
    link: LinkId,
    step: Step,
    /// The step's request, once it was given out to be sent.
    out: Option<StepId>,
}

/// The save under way, one for the whole app, and what the last one left to
/// say.
#[derive(Default)]
pub struct Save {
    /// The last number given to a request.
    serial: u64,
    /// Boxed, since the evidence it holds is large and saves are rare.
    run: Option<Box<Run>>,
    /// The plan a save asked for and ended without, because routing stopped
    /// serving the page. It is given back when it comes.
    late: Option<(StepId, LinkId)>,
    /// Plans to give back, by digest, over the connection they were made on.
    /// While there is one here or in `late`, no other plan is made:
    /// Subconscious names equal plans by one digest, so giving this one back
    /// could take the other along.
    discards: Vec<(LinkId, String)>,
    /// What the last save left to say.
    left: Option<Says>,
}

/// What the page shows.
impl Save {
    /// Whether a save is under way.
    pub fn runs(&self) -> bool {
        self.run.is_some()
    }

    /// What the bar says about a save. None as well where the draft's own
    /// state is what counts now ([`PageDraft::off`]): the settings changed,
    /// routing stopped serving the page, or a request failed.
    pub fn says(&self, draft: &PageDraft) -> Option<&Says> {
        if let Some(run) = &self.run {
            return Some(match &run.step {
                Step::Show(_) if run.out.is_none() => &Says::Uncertain,
                Step::Apply(plan) if plan.asks && run.out.is_some() => &Says::WaitingForCheck,
                _ => &Says::Saving,
            });
        }
        let off = matches!(
            draft.off(),
            Some(Off::NotEligible | Off::Stale | Off::Failed(_))
        );
        self.left
            .as_ref()
            .filter(|left| !(off && matches!(left, Says::NotSaved(_))))
    }

    /// What a press of Save changes authorizes at the input gate, while the
    /// draft can be saved: the module, the settings the draft starts from,
    /// and every edit with its exact value or removal.
    pub fn operation(&self, draft: &PageDraft, now: Settings<'_>) -> Result<Operation, NotYet> {
        let page = draft
            .page()
            .filter(|_| self.idle() && draft.settled())
            .ok_or(NotYet::Unsettled)?;
        if !page
            .changes
            .as_ref()
            .is_some_and(|changes| changes.complete)
        {
            return Err(NotYet::EffectUnknown);
        }
        let edits = savable(page, now.state, now.reads, now.names).map_err(NotYet::Unsavable)?;
        Ok(operation_of(&page.base, &edits))
    }

    /// Whether no plan of an earlier press is still used, awaited or to be
    /// given back.
    fn idle(&self) -> bool {
        self.run.is_none() && self.late.is_none() && self.discards.is_empty()
    }

    /// Whether Discard works now.
    pub fn can_discard(&self, draft: &PageDraft) -> bool {
        self.waits_for_link() || draft.can_discard()
    }

    /// Whether only a read of the module's settings can tell how the save
    /// ended, and it hasn't been sent for want of a connection.
    fn waits_for_link(&self) -> bool {
        self.run
            .as_ref()
            .is_some_and(|run| matches!(run.step, Step::Show(_)) && run.out.is_none())
    }
}

/// What the person does.
impl Save {
    /// Starts the save a press asked for, once the gate let it through for
    /// exactly `operation`. Does nothing when the draft is another one by
    /// then.
    pub fn press(
        &mut self,
        draft: &mut PageDraft,
        operation: &Operation,
        now: Settings<'_>,
    ) -> bool {
        if self.operation(draft, now).as_ref() != Ok(operation) {
            return false;
        }
        let press = draft
            .page()
            .and_then(|page| Press::new(page, now.state, now.reads, now.names).ok());
        let Some(press) = press else {
            return false;
        };
        let Some(start) = draft.begin_save() else {
            return false;
        };
        self.left = None;
        self.run = Some(Box::new(Run {
            press,
            link: start.link,
            step: Step::Plan,
            out: None,
        }));
        true
    }

    /// Discard on the page's bar: it empties the draft in every window, as
    /// [`PageDraft::discard`] does. A save that still waits for a connection
    /// to find out how it ended is given up.
    pub fn discard(&mut self, draft: &mut PageDraft) -> bool {
        if self.waits_for_link() {
            self.run = None;
            draft.end_save(SaveEnd::Stale);
        }
        let discarded = draft.discard();
        if discarded {
            self.left = None;
        }
        discarded
    }

    /// The person pressed something on one of the page's four tabs, so what
    /// the last save said goes. That it can't be told whether the settings
    /// were saved stays until Discard.
    pub fn pressed(&mut self) -> bool {
        self.left.take_if(|left| *left != Says::Uncertain).is_some()
    }
}

/// What travels.
impl Save {
    /// The calls to make now. `here` says whether the connection the draft
    /// was told of last is up. It is always this computer's own: while the
    /// app is linked to a paired computer, `here` is false.
    pub fn poll(&mut self, draft: &mut PageDraft, here: bool) -> Turn {
        let mut changed = self.follow(draft, here);
        let mut requests: Vec<_> = self
            .discards
            .drain(..)
            .map(|(_, digest)| Request::Discard { digest })
            .collect();
        if let Some(run) = self.run.as_mut().filter(|run| here && run.out.is_none()) {
            self.serial += 1;
            let id = StepId(self.serial);
            run.out = Some(id);
            requests.push(run.request(id));
            changed = true;
        }
        Turn { requests, changed }
    }

    /// Takes the answer to `config.plan`. Returns whether it was waited for.
    pub fn planned(
        &mut self,
        id: StepId,
        answer: PlanAnswer,
        draft: &mut PageDraft,
        now: Settings<'_>,
    ) -> bool {
        self.follow(draft, true);
        if self.late.take_if(|(late, _)| *late == id).is_some() {
            self.give_back_unused(draft, &answer, now);
            return true;
        }
        let Some(mut run) = self.answered(id) else {
            return false;
        };
        let admits = |plan: &PlanView| run.press.admits(plan, now.review, now.state, now.reads);
        let (end, left) = match &answer {
            PlanAnswer::Plan(plan) if changed_since(plan) => (SaveEnd::Stale, None),
            PlanAnswer::Plan(plan) if !plan.can_apply() => {
                let reasons = refusals(plan, now.state);
                (SaveEnd::Kept, Some(NotSaved::Refused(reasons)))
            }
            PlanAnswer::Plan(plan) if admits(plan) => {
                run.step = Step::Check(Planned::of(plan));
                self.run = Some(run);
                return true;
            }
            PlanAnswer::Plan(_) | PlanAnswer::Unreadable(_) => {
                (SaveEnd::Kept, Some(NotSaved::Mismatch))
            }
            PlanAnswer::Changed => (SaveEnd::Stale, None),
            PlanAnswer::Refused(why) => {
                let reasons = vec![why.clone()];
                (SaveEnd::Kept, Some(NotSaved::Refused(reasons)))
            }
            PlanAnswer::Lost => (SaveEnd::Kept, Some(NotSaved::NoAnswer)),
        };
        self.give_back_unused(draft, &answer, now);
        self.end(draft, end, left.map(Says::NotSaved));
        true
    }

    /// Takes the answer to the check read. Returns whether it was waited
    /// for.
    pub fn checked(
        &mut self,
        id: StepId,
        answer: Result<Page, Failure>,
        draft: &mut PageDraft,
    ) -> bool {
        self.follow(draft, true);
        let Some(mut run) = self.answered(id) else {
            return false;
        };
        let Step::Check(plan) = run.step else {
            unreachable!("a check read is asked for at its own step only");
        };
        let (end, left) = match (run.press.check_read(answer.as_ref()), answer) {
            (CheckRead::Same, _) => {
                run.step = Step::Apply(plan);
                self.run = Some(run);
                return true;
            }
            (CheckRead::Stale, _) => (SaveEnd::Stale, None),
            (CheckRead::OtherEffect, Ok(page)) => {
                (SaveEnd::Shown(Box::new(page)), Some(NotSaved::OtherEffect))
            }
            (CheckRead::OtherEffect | CheckRead::Failed, _) => {
                (SaveEnd::Kept, Some(NotSaved::Unchecked))
            }
        };
        self.discards.push((run.link, plan.digest));
        self.end(draft, end, left.map(Says::NotSaved));
        true
    }

    /// Takes the answer to `config.apply`. It counts also when routing has
    /// stopped serving the page since. Returns whether it was waited for.
    pub fn applied(&mut self, id: StepId, answer: ApplyAnswer, draft: &mut PageDraft) -> bool {
        self.follow(draft, true);
        let Some(mut run) = self.answered(id) else {
            return false;
        };
        let Step::Apply(plan) = run.step else {
            unreachable!("an apply is asked for at its own step only");
        };
        let (end, left) = match answer {
            ApplyAnswer::Applied => {
                let saved = Says::Saved(plan.takes_effect);
                self.end(draft, SaveEnd::Applied, Some(saved));
                return true;
            }
            // The plan may have been applied, so it is left alone.
            ApplyAnswer::Lost => {
                run.step = Step::Show(plan.takes_effect);
                self.run = Some(run);
                return true;
            }
            ApplyAnswer::Changed => (SaveEnd::Stale, None),
            ApplyAnswer::Declined => (SaveEnd::Kept, Some(NotSaved::Declined)),
            ApplyAnswer::Refused(why) => (SaveEnd::Kept, Some(NotSaved::Refused(vec![why]))),
        };
        self.discards.push((run.link, plan.digest));
        self.end(draft, end, left.map(Says::NotSaved));
        true
    }

    /// Takes the module's settings as read after the apply's answer was
    /// lost; None when they couldn't be read. Returns whether they were
    /// waited for.
    pub fn shown(&mut self, id: StepId, show: Option<&Show>, draft: &mut PageDraft) -> bool {
        self.follow(draft, true);
        let Some(run) = self.answered(id) else {
            return false;
        };
        let Step::Show(takes_effect) = run.step else {
            unreachable!("the settings are asked for at their own step only");
        };
        let (end, left) = match show.and_then(|show| run.press.held(show)) {
            Some(Held::All) => (SaveEnd::Applied, Says::Saved(takes_effect)),
            Some(Held::Nothing) => (SaveEnd::AskAgain, Says::NotSaved(NotSaved::NoAnswer)),
            Some(Held::Part) | None => (SaveEnd::Stale, Says::Uncertain),
        };
        self.end(draft, end, Some(left));
        true
    }

    /// Notices what happened around the save. Before its apply was sent, a
    /// save ends when its connection does or when routing stops serving the
    /// page. After that only the connection counts: without it the apply's
    /// answer is lost. Returns whether anything changed.
    fn follow(&mut self, draft: &mut PageDraft, here: bool) -> bool {
        let link = draft.link();
        self.late.take_if(|(_, on)| !here || *on != link);
        self.discards.retain(|(on, _)| here && *on == link);
        let Some(run) = &mut self.run else {
            return false;
        };
        let linked = here && run.link == link;
        let sent = run.out.is_some();
        match &run.step {
            Step::Show(_) | Step::Apply(_) if sent && linked => return false,
            Step::Apply(plan) if sent => {
                run.step = Step::Show(plan.takes_effect);
                run.link = link;
                run.out = None;
                return true;
            }
            // An answer to the read would come over the old connection, so
            // it is asked for once more on the next one.
            Step::Show(_) => {
                run.link = link;
                run.out = None;
                return sent;
            }
            _ if linked && draft.eligible() => return false,
            // A plan can be given back only over the connection it was made
            // on.
            _ if !linked => {}
            Step::Plan => self.late = run.out.map(|id| (id, link)),
            Step::Check(plan) | Step::Apply(plan) => {
                self.discards.push((link, plan.digest.clone()));
            }
        }
        self.run = None;
        let left = (!linked).then_some(Says::NotSaved(NotSaved::LinkChanged));
        self.end(draft, SaveEnd::AskAgain, left);
        true
    }

    /// The save that waits for the answer to request `id`.
    fn answered(&mut self, id: StepId) -> Option<Box<Run>> {
        let mut run = self.run.take_if(|run| run.out == Some(id))?;
        run.out = None;
        Some(run)
    }

    /// Gives back the plan an answer brought, which no apply will use. One
    /// that something else shows to the person for approval isn't this
    /// save's to take away, though it has the same digest.
    fn give_back_unused(&mut self, draft: &PageDraft, answer: &PlanAnswer, now: Settings<'_>) {
        let digest = match answer {
            PlanAnswer::Plan(plan) => &plan.digest,
            PlanAnswer::Unreadable(digest) => digest,
            PlanAnswer::Changed | PlanAnswer::Refused(_) | PlanAnswer::Lost => return,
        };
        if !now.review.named_elsewhere(now.state, digest) {
            self.discards.push((draft.link(), digest.clone()));
        }
    }

    fn end(&mut self, draft: &mut PageDraft, end: SaveEnd, left: Option<Says>) {
        self.left = left;
        draft.end_save(end);
    }
}

impl Run {
    /// The call its step makes.
    fn request(&self, id: StepId) -> Request {
        let draft = self.press.draft();
        match &self.step {
            Step::Plan => Request::Plan {
                id,
                bases: BTreeMap::from([(module(), draft.base.generation)]),
                edits: self.press.edits().to_vec(),
            },
            Step::Check(_) => Request::Check {
                id,
                query: PageQuery::Draft(draft.clone()),
            },
            Step::Apply(plan) => Request::Apply {
                id,
                digest: plan.digest.clone(),
            },
            Step::Show(_) => Request::Show {
                id,
                module_id: module(),
            },
        }
    }
}

/// The module whose settings this page saves.
fn module() -> String {
    Op::RoutingSettingsPage.module().to_owned()
}

fn operation_of(base: &Base, edits: &[Edit]) -> Operation {
    let edits: Vec<_> = edits.iter().map(Edit::config_edit).collect();
    Operation {
        kind: KIND,
        target: json!({"module": module(), "base": base, "edits": edits}).to_string(),
        choice: "Save changes".into(),
    }
}

/// Whether Subconscious refuses `plan` because other settings are saved
/// now.
fn changed_since(plan: &PlanView) -> bool {
    plan.refusals.iter().any(|refusal| refusal.code == CHANGED)
}

/// Why Subconscious refuses `plan`, a line for each setting as Settings'
/// review writes it.
fn refusals(plan: &PlanView, state: &SettingsState) -> Vec<String> {
    let schema = state
        .schemas
        .get(Op::RoutingSettingsPage.module())
        .and_then(|schema| schema.as_ref().ok());
    plan.refusals
        .iter()
        .map(|refusal| {
            let why = refusal_sentence(&refusal.code).unwrap_or(&refusal.message);
            match schema.and_then(|schema| label(schema, &refusal.path)) {
                Some(label) => format!("{label}: {why}"),
                None => why.to_owned(),
            }
        })
        .collect()
}

/// A setting's name as Settings' review gives it.
fn label(schema: &Schema, path: &str) -> Option<String> {
    known_field(schema, path)
        .filter(|field| field.title.is_some())
        .map(label_of)
        .or_else(|| change_label(schema, path))
}
