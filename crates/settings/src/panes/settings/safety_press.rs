//! What the Safety level page holds between reads and presses: the last
//! read, the level picked, the Apply under way and the Undo on offer.

use std::collections::{BTreeMap, BTreeSet};

use super::{
    Listed, Operation, PlanView, Question, Read, Review, SafetyLevel, Said, UNDO_GONE, Why,
    apply_button, changed_since, check, listed, plan_asks, plan_modules, plans_match,
    reverse_edits, status, undo_button, words,
};
use crate::wire::settings::safety::Levels;
use crate::wire::settings::{Edit, EditAction, Show};

/// The gate kind of Apply: one press authorizes asking for the level's
/// plans and applying each, exactly the changes listed.
pub const APPLY_KIND: &str = "config.plan_level";
/// A press authorizes only the ordered plan digests from the review.
pub const APPLY_ALL_KIND: &str = "config.plan_level_all";
/// The gate kind of Undo: one press authorizes planning the edits that put
/// the level's settings back and applying that plan.
pub const UNDO_KIND: &str = "config.plan";

/// The calls the page makes.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// `config.safety_levels` and `config.safety_question`.
    Read { serial: u64 },
    /// `config.plan_level_all` for the review, before any Apply press.
    Review { serial: u64, level: SafetyLevel },
    /// `config.plan_level` for the level a press applies. Sent once.
    Plan { press: u64, level: SafetyLevel },
    /// `config.apply` of one plan a press makes.
    Apply { press: u64, digest: String },
    /// `config.plan_discard` of a plan that won't be applied.
    Discard(String),
    /// `config.show` of each module, the person's own settings: what the
    /// level left there, or whether it still holds, or the bases Undo's plan
    /// is made against.
    Shows { serial: u64, modules: Vec<String> },
    /// `config.plan` of the edits that put the level's settings back.
    UndoPlan {
        press: u64,
        bases: BTreeMap<String, u64>,
        edits: Vec<Edit>,
    },
}

/// How Subconscious answered `config.plan_level`, or Undo's `config.plan`.
#[derive(Clone, Debug, PartialEq)]
pub enum Planned {
    /// The plans, in the order they apply.
    Plans(Vec<PlanView>),
    /// A settings file changed since the bases were read.
    Changed,
    Failed(String),
    /// The reply never came.
    Lost,
}

/// How Subconscious answered one `config.apply`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Applied, at this settings generation.
    Applied(u64),
    /// The person declined this computer's check.
    Declined,
    /// A settings file changed after the plan was made.
    Changed,
    Failed(String),
    /// The reply never came, so whether it applied is unknown.
    Lost,
}

/// One Apply under way.
#[derive(Clone, Debug)]
struct Press {
    id: u64,
    level: SafetyLevel,
    /// What the page's first card called the settings before.
    from: String,
    listed: Vec<Listed>,
    /// None while the plans are being made.
    plans: Option<Vec<PlanView>>,
    /// The plan being applied.
    at: usize,
}

/// The Undo after a level applied. It is offered only while the level is
/// still the newest settings change, which the module rows' watch and
/// `config.show` tell: once the level lands, each module it touched is read
/// and kept as it stands. A watch `change` for a module the level didn't
/// touch is another setting changing, and Undo goes. A `change` for a
/// touched module reads that module again: the same as kept was the
/// level's own echo, and Undo stays; anything else is another change, and
/// it goes. A read that fails takes it away too, so Undo can never take
/// back a change it doesn't know of.
#[derive(Clone, Debug, PartialEq)]
struct Undo {
    from: String,
    /// The edits that put each setting the level changed back as it was.
    edits: Vec<Edit>,
    /// The modules the level changed.
    touched: Vec<String>,
    /// Each touched module as it stood once the level landed; None until
    /// that read answers, and Undo isn't offered before.
    kept: Option<BTreeMap<String, Show>>,
    /// The read of `kept` under way.
    keeping: Option<u64>,
    /// Reads that answered before `kept` did, of modules a watch said
    /// changed: each must read the same as `kept`.
    early: Vec<BTreeMap<String, Show>>,
    /// Reads under way of modules a watch said changed.
    checking: BTreeSet<u64>,
    /// When the level applied, by the app's clock; set once it lands.
    at: Option<i64>,
    sent: Option<UndoSent>,
    said: Option<Said>,
}

#[derive(Clone, Debug, PartialEq)]
struct UndoSent {
    id: u64,
    step: UndoStep,
}

#[derive(Clone, Debug, PartialEq)]
enum UndoStep {
    /// Reading the touched modules for the bases its plan is made against.
    Bases(u64),
    Planning,
    Applying(String),
}

/// What the first card shows of Undo.
#[derive(Clone, Debug, PartialEq)]
pub struct UndoView<'a> {
    pub from: &'a str,
    /// When the level applied, by the app's clock.
    pub at: Option<i64>,
    /// Whether this computer's check may be open for it.
    pub waiting: bool,
    pub said: Option<&'a Said>,
}

/// The Safety level page's state.
#[derive(Clone, Debug, Default)]
pub struct Safety {
    read: Option<Read>,
    question: Option<Question>,
    due: bool,
    reading: Option<u64>,
    serial: u64,
    picked: Option<SafetyLevel>,
    mode: ReviewMode,
    review: Option<ReviewRead>,
    /// The kind of review in sight when its connection went. It stays in
    /// sight until the service says again which kind it offers.
    shown_mode: Option<ReviewMode>,
    /// The review in sight when its connection went, until the next one is
    /// read. It's only drawn: Apply asks for [`Self::review`].
    shown_review: Option<Review>,
    /// Whether "Already as … sets them" is open.
    pub same_open: bool,
    /// Whether "What never changes, at any level" is open.
    pub never_open: bool,
    press: Option<Press>,
    said: Option<Said>,
    undo: Option<Undo>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ReviewMode {
    #[default]
    Legacy,
    Describing,
    All,
}

#[derive(Clone, Debug)]
enum ReviewRead {
    Reading(u64),
    Answered(Result<Review, String>),
}

impl Safety {
    /// The last read's answer, before any read: None.
    pub fn read(&self) -> Option<&Read> {
        self.read.as_ref()
    }

    pub fn levels(&self) -> Option<&Levels> {
        match &self.read {
            Some(Read::Levels(levels)) => Some(levels),
            _ => None,
        }
    }

    pub fn question(&self) -> Option<&Question> {
        self.question.as_ref()
    }

    /// Reads the page again. Returns whether a read wasn't already due.
    pub fn recheck(&mut self) -> bool {
        let invalidated = self.review.take().is_some();
        !std::mem::replace(&mut self.due, true) || invalidated
    }

    /// A description belongs only to the connection it was read on. Until
    /// the new connection answers, neither kind of Apply can go.
    pub fn describe(&mut self, plan_all: Option<bool>) -> bool {
        let mode = match plan_all {
            None => ReviewMode::Describing,
            Some(false) => ReviewMode::Legacy,
            Some(true) => ReviewMode::All,
        };
        if self.mode == mode {
            return false;
        }
        if mode == ReviewMode::Describing {
            // Before the levels were read, the page showed no review.
            self.shown_mode = self.levels().is_some().then_some(self.mode);
            if let Some(ReviewRead::Answered(Ok(review))) = self.review.take() {
                self.shown_review = Some(review);
            }
        } else {
            self.shown_mode = None;
            if mode == ReviewMode::Legacy {
                self.shown_review = None;
            }
        }
        self.mode = mode;
        self.review = None;
        true
    }

    pub fn legacy_review(&self) -> bool {
        self.mode == ReviewMode::Legacy
    }

    /// Whether the page draws the older kind of review: also while a new
    /// connection hasn't said yet which kind it offers.
    pub fn draws_legacy(&self) -> bool {
        self.shown_mode.unwrap_or(self.mode) == ReviewMode::Legacy
    }

    /// The review the page draws. After a lost connection that's the one from
    /// before, until the next is read; nothing can be applied from it.
    pub fn drawn_review(&self) -> Option<Result<&Review, &str>> {
        self.review().or_else(|| self.shown_review.as_ref().map(Ok))
    }

    pub fn review(&self) -> Option<Result<&Review, &str>> {
        match self.review.as_ref()? {
            ReviewRead::Reading(_) => None,
            ReviewRead::Answered(answer) => Some(answer.as_ref().map_err(String::as_str)),
        }
    }

    pub fn begin_review(&mut self) -> Option<Request> {
        if self.mode != ReviewMode::All
            || self.review.is_some()
            || self.due
            || self.reading.is_some()
            || self.busy()
        {
            return None;
        }
        self.levels()?;
        let serial = self.next();
        self.review = Some(ReviewRead::Reading(serial));
        Some(Request::Review {
            serial,
            level: self.picked(),
        })
    }

    /// Selection or a settings change retires even an in-flight review.
    /// Its unsent plans expire at the service; a late answer cannot be applied.
    pub fn review_answered(&mut self, serial: u64, answer: Planned) -> bool {
        if !matches!(self.review, Some(ReviewRead::Reading(id)) if id == serial) {
            return false;
        }
        let answer = match answer {
            Planned::Plans(plans) => self
                .levels()
                .and_then(|levels| Review::new(self.picked(), &levels.entries, plans))
                .ok_or_else(|| crate::wire::settings::lifecycle::UNREADABLE.to_owned()),
            Planned::Changed => Err(changed_since()),
            Planned::Failed(why) => Err(why),
            Planned::Lost => Err(super::REVIEW_NO_REPLY.into()),
        };
        self.review = Some(ReviewRead::Answered(answer));
        self.shown_review = None;
        true
    }

    /// Starts the read that is due, if none is under way: the first read,
    /// or one asked for since.
    pub fn begin_read(&mut self) -> Option<Request> {
        if self.reading.is_some() || !(self.due || self.read.is_none()) {
            return None;
        }
        self.due = false;
        let serial = self.next();
        self.reading = Some(serial);
        Some(Request::Read { serial })
    }

    fn next(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }

    /// Takes the answer of read `serial`; an answer to an older read is
    /// dropped. A failed read keeps the levels the last good one found.
    pub fn read_answered(&mut self, serial: u64, read: Read, question: Option<Question>) -> bool {
        if self.reading != Some(serial) {
            return false;
        }
        self.reading = None;
        match read {
            Read::Failed(_) if self.levels().is_some() => {}
            read => self.read = Some(read),
        }
        if question.is_some() {
            self.question = question;
        }
        true
    }

    /// The level shown below the cards: the person's pick, else the level
    /// the computer is at, else the closest, else the default.
    pub fn picked(&self) -> SafetyLevel {
        self.picked
            .or_else(|| {
                self.levels()
                    .and_then(|levels| levels.matches.or(levels.nearest))
            })
            .unwrap_or_else(|| super::default_level(self.question()))
    }

    /// Shows `level` below the cards. Picking changes nothing else; what a
    /// press said about another level goes.
    pub fn pick(&mut self, level: SafetyLevel) -> bool {
        let failed = matches!(self.review(), Some(Err(_)));
        if self.picked == Some(level) && !failed {
            return false;
        }
        if level != self.picked() || failed {
            self.review = None;
            self.shown_review = None;
        }
        self.picked = Some(level);
        self.same_open = false;
        if self.press.is_none() {
            self.said = None;
        }
        true
    }

    /// Opens the page afresh on the level the computer is at.
    pub fn enter(&mut self) {
        self.review = None;
        self.shown_review = None;
        self.picked = None;
        self.same_open = false;
        self.never_open = false;
        if self.press.is_none() {
            self.said = None;
        }
    }

    /// Whether an Apply or an Undo is under way.
    pub fn busy(&self) -> bool {
        self.press.is_some() || self.undo.as_ref().is_some_and(|undo| undo.sent.is_some())
    }

    /// Whether this computer's check may be open for the Apply under way.
    pub fn waiting(&self) -> bool {
        self.press.as_ref().is_some_and(|press| {
            press
                .plans
                .as_ref()
                .and_then(|plans| plans.get(press.at))
                .is_some_and(plan_asks)
        })
    }

    /// What the foot says after a press ended.
    pub fn said(&self) -> Option<&Said> {
        self.said.as_ref()
    }

    /// What a press of Apply authorizes at the input gate: applying the
    /// picked level's listed changes, while it changes something and
    /// nothing else is under way.
    pub fn operation(&self) -> Option<Operation> {
        if self.busy() {
            return None;
        }
        let levels = self.levels()?;
        let level = self.picked();
        if !self.legacy_review() {
            let review = self.review()?.ok()?;
            if !review.has_writes() {
                return None;
            }
            let digests: Vec<&str> = review
                .plans
                .iter()
                .map(|plan| plan.digest.as_str())
                .collect();
            return Some(Operation {
                kind: APPLY_ALL_KIND,
                target: format!("{}:{}", level.id(), digests.join(";")),
                choice: apply_button(level, review.check),
            });
        }
        let listed = listed(levels, level);
        if listed.is_empty() {
            return None;
        }
        Some(Operation {
            kind: APPLY_KIND,
            target: target(level, &listed),
            choice: apply_button(level, check(levels, level)),
        })
    }

    /// Records the Apply a press sent, once the gate let it through for
    /// exactly `operation`, and gives the first request to send.
    pub fn send_apply(&mut self, operation: &Operation) -> Option<Request> {
        if self.operation().as_ref() != Some(operation) {
            return None;
        }
        let levels = self.levels()?;
        let level = self.picked();
        let from = status(levels).0;
        let (listed, plans) = if self.legacy_review() {
            (listed(levels, level), None)
        } else {
            (Vec::new(), Some(self.review()?.ok()?.plans.clone()))
        };
        let id = self.next();
        let request = match &plans {
            Some(plans) => Request::Apply {
                press: id,
                digest: plans.first()?.digest.clone(),
            },
            None => Request::Plan { press: id, level },
        };
        self.press = Some(Press {
            id,
            level,
            from,
            listed,
            plans,
            at: 0,
        });
        self.said = None;
        // A new level replaces what Undo would put back.
        self.undo = None;
        Some(request)
    }

    /// Takes the plans for press `id`. Plans that make exactly the listed
    /// changes are applied, the first now; any others are discarded and the
    /// page reads again.
    pub fn planned(&mut self, id: u64, answer: Planned) -> Vec<Request> {
        if self.undo_sent(id).is_some() {
            return self.undo_planned(answer).into_iter().collect();
        }
        let Some(press) = self.press.as_mut().filter(|press| press.id == id) else {
            return Vec::new();
        };
        if press.plans.is_some() {
            return Vec::new();
        }
        match answer {
            Planned::Plans(plans) if !plans.is_empty() && plans_match(&plans, &press.listed) => {
                let first = Request::Apply {
                    press: id,
                    digest: plans[0].digest.clone(),
                };
                press.plans = Some(plans);
                vec![first]
            }
            Planned::Plans(plans) => {
                // The settings changed after the page was read, or already
                // match: nothing is applied, and the page shows them anew.
                self.press = None;
                self.recheck();
                plans
                    .into_iter()
                    .map(|plan| Request::Discard(plan.digest))
                    .collect()
            }
            Planned::Changed => {
                self.press = None;
                self.said = Some(Said::Refused(changed_since()));
                self.recheck();
                Vec::new()
            }
            Planned::Failed(why) => {
                self.press = None;
                self.said = Some(Said::Refused(why));
                Vec::new()
            }
            Planned::Lost => {
                self.press = None;
                self.said = Some(Said::Refused(words::APPLY_NO_REPLY.into()));
                self.recheck();
                Vec::new()
            }
        }
    }

    /// Takes the answer to an apply of plan `digest`: the next plan of
    /// press `id`, or the end of it. Gives the next call, and any plans to
    /// discard because nothing more is applied.
    pub fn applied(&mut self, id: u64, digest: &str, answer: Answer) -> Vec<Request> {
        if self.undo_sent(id) == Some(&UndoStep::Applying(digest.to_owned())) {
            self.undo_applied(answer);
            return Vec::new();
        }
        let Some(press) = self.press.as_mut().filter(|press| press.id == id) else {
            return Vec::new();
        };
        let Some(plans) = press.plans.as_ref() else {
            return Vec::new();
        };
        if plans.get(press.at).map(|plan| plan.digest.as_str()) != Some(digest) {
            return Vec::new();
        }
        if matches!(answer, Answer::Applied(_)) {
            press.at += 1;
            if let Some(next) = plans.get(press.at) {
                return vec![Request::Apply {
                    press: id,
                    digest: next.digest.clone(),
                }];
            }
            let press = self.press.take().expect("the press answered");
            let plans = press.plans.unwrap_or_default();
            self.picked = None;
            self.same_open = false;
            self.recheck();
            return self.landed(press.from, &plans).into_iter().collect();
        }
        let press = self.press.take().expect("the press answered");
        let plans = press.plans.unwrap_or_default();
        let changed = distinct(plans[..press.at].iter().flat_map(plan_modules));
        let unchanged: Vec<String> = distinct(plans[press.at..].iter().flat_map(plan_modules))
            .into_iter()
            .filter(|module| !changed.contains(module))
            .collect();
        let partly = |why| Said::Partly {
            level: press.level,
            changed: changed.clone(),
            unchanged: unchanged.clone(),
            why,
        };
        let some = press.at > 0;
        // A plan whose answer was lost may have applied: it is left alone.
        let left = match answer {
            Answer::Lost => press.at + 1,
            _ => press.at,
        };
        self.said = Some(match answer {
            Answer::Applied(_) => unreachable!("handled above"),
            Answer::Lost => Said::Refused(words::APPLY_NO_REPLY.into()),
            Answer::Declined if some => partly(Why::Declined),
            Answer::Declined => Said::Declined,
            Answer::Changed if some => partly(Why::FileChanged),
            Answer::Changed => Said::Refused(changed_since()),
            Answer::Failed(why) if some => partly(Why::Said(why)),
            Answer::Failed(why) => Said::Refused(why),
        });
        self.recheck();
        plans
            .into_iter()
            .skip(left)
            .map(|plan| Request::Discard(plan.digest))
            .collect()
    }

    /// Readies Undo once every plan of a level applied: the edits that put
    /// each setting back, and the read of each touched module as it stands
    /// now. A plan whose old values Subconscious didn't show leaves no Undo.
    fn landed(&mut self, from: String, plans: &[PlanView]) -> Option<Request> {
        let edits = reverse_edits(plans)?;
        let touched = distinct(edits.iter().map(|edit| edit.module_id.clone()));
        if touched.is_empty() {
            return None;
        }
        let serial = self.next();
        self.undo = Some(Undo {
            from,
            edits,
            touched: touched.clone(),
            kept: None,
            keeping: Some(serial),
            early: Vec::new(),
            checking: BTreeSet::new(),
            at: None,
            sent: None,
            said: None,
        });
        Some(Request::Shows {
            serial,
            modules: touched,
        })
    }

    /// Notes when the level applied, by the app's clock, for the words
    /// beside Undo. Returns whether it was new.
    pub fn stamp(&mut self, now: i64) -> bool {
        match self.undo.as_mut() {
            Some(undo) if undo.at.is_none() => {
                undo.at = Some(now);
                true
            }
            _ => false,
        }
    }

    /// The module rows' watch said `module`'s settings changed, or on a
    /// resync (None) that any might have. The page reads again. A module
    /// the level didn't touch takes Undo away; a touched one is read again,
    /// to tell the level's own echo from another change.
    pub fn settings_changed(&mut self, module: Option<&str>) -> Vec<Request> {
        self.recheck();
        let Some(undo) = self.undo.as_ref() else {
            return Vec::new();
        };
        // Undo's own plan changes these modules; what it finds is its own.
        if undo.sent.is_some() {
            return Vec::new();
        }
        let modules = match module {
            Some(module) if !undo.touched.iter().any(|touched| touched == module) => {
                self.undo = None;
                return Vec::new();
            }
            Some(module) => vec![module.to_owned()],
            None => undo.touched.clone(),
        };
        let serial = self.next();
        let undo = self.undo.as_mut().expect("Undo is on offer");
        undo.checking.insert(serial);
        vec![Request::Shows { serial, modules }]
    }

    /// Takes the answer to a read of modules' own settings: what the level
    /// left there, whether it still holds, or the bases Undo's plan is made
    /// against. A read that fails takes Undo away.
    pub fn shown(
        &mut self,
        serial: u64,
        shows: Result<BTreeMap<String, Show>, String>,
    ) -> Option<Request> {
        let undo = self.undo.as_mut()?;
        if undo.keeping == Some(serial) {
            undo.keeping = None;
            match shows {
                Ok(shows) if undo.touched.iter().all(|module| shows.contains_key(module)) => {
                    // A module a watch said changed before this read answered
                    // must read the same as this does.
                    let early = std::mem::take(&mut undo.early);
                    if early.iter().all(|early| still(&shows, early)) {
                        undo.kept = Some(shows);
                    } else {
                        self.undo = None;
                    }
                }
                _ => self.undo = None,
            }
            return None;
        }
        if undo.checking.remove(&serial) {
            // While Undo's own plan goes, what changes is its own.
            if undo.sent.is_some() {
                return None;
            }
            let holds = match (&undo.kept, shows) {
                (Some(kept), Ok(shows)) => still(kept, &shows),
                (None, Ok(shows)) => {
                    undo.early.push(shows);
                    true
                }
                (_, Err(_)) => false,
            };
            if !holds {
                self.undo = None;
            }
            return None;
        }
        if undo.sent.as_ref().map(|sent| &sent.step) != Some(&UndoStep::Bases(serial)) {
            return None;
        }
        let id = undo.sent.as_ref().map(|sent| sent.id)?;
        match shows {
            Ok(shows) if undo.kept.as_ref().is_some_and(|kept| still(kept, &shows)) => {
                let bases = shows
                    .iter()
                    .map(|(module, show)| (module.clone(), show.base_generation))
                    .collect();
                let edits = undo.edits.clone();
                if let Some(sent) = undo.sent.as_mut() {
                    sent.step = UndoStep::Planning;
                }
                Some(Request::UndoPlan {
                    press: id,
                    bases,
                    edits,
                })
            }
            Ok(_) => {
                // Another setting changed since the level: Undo would take
                // that back too.
                self.undo = None;
                self.said = Some(Said::Refused(UNDO_GONE.into()));
                None
            }
            Err(why) => {
                undo.sent = None;
                undo.said = Some(Said::Refused(why));
                None
            }
        }
    }

    /// Undo as the first card shows it, while it is offered.
    pub fn undo(&self) -> Option<UndoView<'_>> {
        let undo = self
            .undo
            .as_ref()
            .filter(|undo| self.press.is_none() && undo.kept.is_some())?;
        Some(UndoView {
            from: &undo.from,
            at: undo.at,
            waiting: undo
                .sent
                .as_ref()
                .is_some_and(|sent| matches!(sent.step, UndoStep::Applying(_))),
            said: undo.said.as_ref(),
        })
    }

    /// What a press of Undo authorizes at the input gate: putting back each
    /// setting the level changed, exactly as it was, once.
    pub fn undo_operation(&self) -> Option<Operation> {
        self.undo()?;
        if self.busy() {
            return None;
        }
        let undo = self.undo.as_ref()?;
        Some(Operation {
            kind: UNDO_KIND,
            target: undo_target(&undo.edits),
            choice: undo_button(),
        })
    }

    /// Records the Undo a press sent, once the gate let it through for
    /// exactly `operation`, and gives the read of the bases its plan needs.
    pub fn send_undo(&mut self, operation: &Operation) -> Option<Request> {
        if self.undo_operation().as_ref() != Some(operation) {
            return None;
        }
        let id = self.next();
        let serial = self.next();
        let undo = self.undo.as_mut()?;
        undo.sent = Some(UndoSent {
            id,
            step: UndoStep::Bases(serial),
        });
        undo.said = None;
        Some(Request::Shows {
            serial,
            modules: undo.touched.clone(),
        })
    }

    fn undo_sent(&self, id: u64) -> Option<&UndoStep> {
        self.undo
            .as_ref()
            .and_then(|undo| undo.sent.as_ref())
            .filter(|sent| sent.id == id)
            .map(|sent| &sent.step)
    }

    fn undo_planned(&mut self, answer: Planned) -> Option<Request> {
        let undo = self.undo.as_mut()?;
        let sent = undo.sent.as_mut()?;
        if sent.step != UndoStep::Planning {
            return None;
        }
        match answer {
            Planned::Plans(plans) if plans.len() == 1 && undoes(&plans[0], &undo.edits) => {
                let digest = plans[0].digest.clone();
                sent.step = UndoStep::Applying(digest.clone());
                Some(Request::Apply {
                    press: sent.id,
                    digest,
                })
            }
            Planned::Plans(plans) => {
                undo.sent = None;
                undo.said = Some(Said::Refused(UNDO_GONE.into()));
                plans
                    .into_iter()
                    .next()
                    .map(|plan| Request::Discard(plan.digest))
            }
            Planned::Changed => {
                self.undo = None;
                self.said = Some(Said::Refused(UNDO_GONE.into()));
                None
            }
            Planned::Failed(why) => {
                undo.sent = None;
                undo.said = Some(Said::Refused(why));
                None
            }
            Planned::Lost => {
                undo.sent = None;
                undo.said = Some(Said::Refused(words::APPLY_NO_REPLY.into()));
                self.recheck();
                None
            }
        }
    }

    fn undo_applied(&mut self, answer: Answer) {
        let Some(undo) = self.undo.as_mut() else {
            return;
        };
        let said = match answer {
            Answer::Applied(_) => {
                self.undo = None;
                self.recheck();
                return;
            }
            Answer::Lost => {
                self.undo = None;
                self.said = Some(Said::Refused(words::APPLY_NO_REPLY.into()));
                self.recheck();
                return;
            }
            Answer::Changed => {
                self.undo = None;
                self.said = Some(Said::Refused(UNDO_GONE.into()));
                self.recheck();
                return;
            }
            Answer::Declined => Said::Declined,
            Answer::Failed(why) => Said::Refused(why),
        };
        undo.sent = None;
        undo.said = Some(said);
    }
}

/// Whether a read finds every module as the level left it.
fn still(kept: &BTreeMap<String, Show>, shows: &BTreeMap<String, Show>) -> bool {
    shows.iter().all(|(module, show)| {
        kept.get(module)
            .is_some_and(|kept| kept.effective == show.effective && kept.layers == show.layers)
    })
}

/// Whether Undo's plan makes exactly its edits: each setting once, set to
/// the value it had or taken out of the person's own settings, and nothing
/// else.
fn undoes(plan: &PlanView, edits: &[Edit]) -> bool {
    if !plan.can_apply() || plan.nothing_to_approve || !plan.waiting_modules.is_empty() {
        return false;
    }
    let made: BTreeSet<(&str, &str)> = plan
        .fields
        .iter()
        .map(|field| (field.module_id.as_str(), field.path.as_str()))
        .collect();
    let undone: BTreeSet<(&str, &str)> = edits
        .iter()
        .map(|edit| (edit.module_id.as_str(), edit.path.as_str()))
        .collect();
    made == undone
        && plan.fields.len() == edits.len()
        && edits.iter().all(|edit| match &edit.action {
            EditAction::Set(value) => plan.fields.iter().any(|field| {
                field.module_id == edit.module_id
                    && field.path == edit.path
                    && field.new.as_ref() == Some(value)
            }),
            EditAction::Remove => true,
        })
}

fn distinct(names: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for name in names {
        if !found.contains(&name) {
            found.push(name);
        }
    }
    found
}

/// The gate's target for applying `level`: the level and every change it
/// lists, so a press authorizes exactly those.
fn target(level: SafetyLevel, listed: &[Listed]) -> String {
    let changes: Vec<String> = listed
        .iter()
        .map(|change| format!("{}{}={}", change.module_id, change.path, change.value))
        .collect();
    format!("{}:{}", level.id(), changes.join(";"))
}

/// The gate's target for Undo: every edit it makes.
fn undo_target(edits: &[Edit]) -> String {
    let changes: Vec<String> = edits
        .iter()
        .map(|edit| match &edit.action {
            EditAction::Set(value) => format!("{}{}={value}", edit.module_id, edit.path),
            EditAction::Remove => format!("{}{}-", edit.module_id, edit.path),
        })
        .collect();
    format!("undo:{}", changes.join(";"))
}
