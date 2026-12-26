//! One press of an answer: routing works out the edits, Subconscious plans
//! them and applies that plan. Each step is checked to do nothing but the
//! answer for that one plan, and each goes out once. An apply whose answer
//! was lost may have been made: one read of the page tells, and nothing is
//! sent again without another press.

use serde_json::{Value, json};

use super::super::draft::LinkId;
use super::super::save::{ApplyAnswer, PlanAnswer};
use super::{Facts, Question, Read, Request, Why, entry, only_the_answer, words};
use crate::gate::Operation;
use crate::panes::settings::editing::covers;
use crate::wire::Op;
use crate::wire::routing_page::{
    AskedChange, Base, Change, Draft, Edits, Failure, Locked, Page, PageQuery,
};
use crate::wire::settings::{ChangedField, Edit, EditAction, PlanView, refusal_sentence};

/// The gate kind of an answer: one press authorizes asking routing for the
/// edits of exactly this answer, one plan of them, and applying that plan.
pub const KIND: &str = "route.settings_page";

/// Why an answer wasn't saved, or that it can't be told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Note {
    /// Other settings are saved now, or the edits hold more than the answer.
    Changed,
    /// It can't be answered on this computer.
    NotHere,
    /// Subconscious's plan isn't exactly the edits.
    PlanDiffers,
    /// The person declined this computer's check.
    Declined,
    /// Refused, in Settings' words.
    Refused(String),
    NoAnswer,
    LinkChanged,
    /// The apply was sent, and the read after it failed as well.
    CantTell,
}

/// What the dialog about a plan shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face<'a> {
    /// The two buttons, and why the last answer wasn't saved. They are off
    /// while the settings are read again.
    Asks { ready: bool, note: Option<&'a Note> },
    /// The answer `on` is being saved. `check` says that this computer's own
    /// check may be open and wait for the person.
    Saves { on: bool, check: bool },
    /// The answer may not have arrived, and the settings are being read.
    Checks,
}

enum Step {
    /// Routing works out the edits.
    WorkOut,
    Plan(Vec<Edit>),
    Apply {
        digest: String,
        /// Whether applying it may open this computer's check.
        asks: bool,
    },
    /// The apply's answer was lost.
    Lookup,
}

/// The answer under way.
pub(super) struct Run {
    plan: String,
    on: bool,
    base: Base,
    link: LinkId,
    step: Step,
    /// The step's request, once it was given out to be sent.
    out: Option<u64>,
}

impl Run {
    pub(super) fn about(&self, plan: &str) -> bool {
        self.plan == plan
    }
}

/// What the app shows and what the person does.
impl Question {
    pub fn face(&self, plan: &str) -> Face<'_> {
        if let Some(run) = self.run.as_ref().filter(|run| run.plan == plan) {
            return match &run.step {
                Step::Lookup => Face::Checks,
                step => Face::Saves {
                    on: run.on,
                    check: matches!(step, Step::Apply { asks: true, .. }) && run.out.is_some(),
                },
            };
        }
        Face::Asks {
            ready: self.may_answer(plan).is_some(),
            note: self
                .note
                .as_ref()
                .filter(|(about, _)| about == plan)
                .map(|(_, note)| note),
        }
    }

    /// The settings an answer about `plan` starts from, while one can be
    /// given: nothing else is being saved, and the last reply says how the
    /// settings are now.
    fn may_answer(&self, plan: &str) -> Option<&Base> {
        let settled = self.run.is_none()
            && self.serves
            && !self.ended
            && !self.reads.iter().any(|read| read.why == Why::Again);
        let facts = self.facts.as_ref().filter(|_| settled)?;
        let undecided = facts.undecided(plan)?;
        undecided.locked.is_none().then_some(&facts.base)
    }

    /// What a press of an answer authorizes at the input gate, while one can
    /// be given: this plan, yes or no, on the settings as last read.
    pub fn operation(&self, plan: &str, on: bool) -> Option<Operation> {
        let base = self.may_answer(plan)?;
        Some(Operation {
            kind: KIND,
            target: json!({
                "module": Op::RoutingSettingsPage.module(),
                "base": base,
                "change": change(plan, on),
            })
            .to_string(),
            choice: words::button(on).into(),
        })
    }

    /// Starts the answer a press gave, once the gate let it through for
    /// exactly `operation`. Does nothing when a press would mean something
    /// else by now.
    pub fn answer(&mut self, plan: &str, on: bool, operation: &Operation) -> bool {
        if self.operation(plan, on).as_ref() != Some(operation) {
            return false;
        }
        let Some(base) = self.may_answer(plan).cloned() else {
            return false;
        };
        self.note = None;
        self.finished = None;
        self.run = Some(Run {
            plan: plan.to_owned(),
            on,
            base,
            link: self.link,
            step: Step::WorkOut,
            out: None,
        });
        true
    }

    /// The dialog about a plan was opened, so what an earlier answer left to
    /// say goes.
    pub fn opened(&mut self) {
        self.note = None;
    }

    /// For a picture: the apply of the answer under way got no answer.
    pub fn sample_lost(&mut self) {
        if let Some(run) = &mut self.run {
            run.step = Step::Lookup;
        }
    }

    /// The answer that was just saved, once.
    pub fn take_finished(&mut self) -> Option<(String, bool)> {
        self.finished.take()
    }
}

/// What travels.
impl Question {
    /// Whether the next step tells what became of an answer that was lost.
    pub(super) fn looks_up(&self) -> bool {
        self.run
            .as_ref()
            .is_some_and(|run| matches!(run.step, Step::Lookup))
    }

    /// The call the answer under way makes next, given out once.
    pub(super) fn next_step(&mut self) -> Option<Request> {
        self.run.as_ref().filter(|run| run.out.is_none())?;
        let id = self.number();
        let run = self.run.as_mut()?;
        run.out = Some(id);
        Some(match &run.step {
            Step::WorkOut => Request::Page {
                id,
                query: PageQuery::Change {
                    draft: Draft {
                        base: run.base.clone(),
                        edits: Edits::default(),
                    },
                    change: change(&run.plan, run.on),
                },
            },
            Step::Plan(edits) => Request::Plan {
                id,
                generation: run.base.generation,
                edits: edits.clone(),
            },
            Step::Apply { digest, .. } => Request::Apply {
                id,
                digest: digest.clone(),
            },
            Step::Lookup => {
                self.reads.push(Read {
                    id,
                    why: Why::Lookup,
                });
                Request::Page {
                    id,
                    query: PageQuery::Saved {},
                }
            }
        })
    }

    /// Takes routing's reply to the change. Returns whether it was waited
    /// for.
    pub(super) fn worked_out(&mut self, id: u64, reply: Result<Page, Failure>) -> bool {
        let Some(mut run) = self.stepped(id, |step| matches!(step, Step::WorkOut)) else {
            return false;
        };
        let page = match reply {
            Ok(page) => page,
            Err(failure) => {
                self.end(run, note_of(&failure));
                return true;
            }
        };
        // Without an edit the settings already hold the answer.
        if page.edits.is_empty()
            && page.base == run.base
            && Facts::of(&page).answered(&run.plan, run.on)
        {
            self.done(run);
        } else if let Some(edits) = only_the_answer(&page, &run.base, &run.plan, run.on) {
            run.step = Step::Plan(edits);
            self.run = Some(run);
        } else {
            self.end(run, Note::Changed);
        }
        true
    }

    /// Takes the answer to `config.plan`. `shown_elsewhere` says whether
    /// another place shows the plan with this digest to the person for
    /// approval: it is then neither applied nor given back here. Returns
    /// whether the answer was waited for.
    pub fn planned(
        &mut self,
        id: u64,
        answer: PlanAnswer,
        shown_elsewhere: impl Fn(&str) -> bool,
    ) -> bool {
        let Some(mut run) = self.stepped(id, |step| matches!(step, Step::Plan(_))) else {
            return false;
        };
        let Step::Plan(edits) = &run.step else {
            unreachable!("only a plan's answer comes here");
        };
        let (note, digest) = match answer {
            PlanAnswer::Plan(plan) if shown_elsewhere(&plan.digest) => (Note::PlanDiffers, None),
            PlanAnswer::Plan(plan) if !plan.can_apply() => {
                let changed = plan
                    .refusals
                    .iter()
                    .any(|refusal| refusal.code == super::super::save::CHANGED);
                let note = if changed {
                    Note::Changed
                } else {
                    let why = plan.refusals.first().map(|each| {
                        refusal_sentence(&each.code)
                            .map_or_else(|| each.message.clone(), str::to_owned)
                    });
                    Note::Refused(why.unwrap_or_default())
                };
                (note, Some(plan.digest))
            }
            PlanAnswer::Plan(plan) if does_only(&plan, edits, &run.plan) => {
                run.step = Step::Apply {
                    asks: plan.asks(),
                    digest: plan.digest,
                };
                self.run = Some(run);
                return true;
            }
            PlanAnswer::Plan(plan) => (Note::PlanDiffers, Some(plan.digest)),
            PlanAnswer::Unreadable(digest) => {
                let ours = !shown_elsewhere(&digest);
                (Note::PlanDiffers, ours.then_some(digest))
            }
            PlanAnswer::Changed => (Note::Changed, None),
            PlanAnswer::Refused(why) => (Note::Refused(why), None),
            PlanAnswer::Lost => (Note::NoAnswer, None),
        };
        self.discards.extend(digest);
        self.end(run, note);
        true
    }

    /// Takes the answer to `config.apply`. Returns whether it was waited
    /// for.
    pub fn applied(&mut self, id: u64, answer: ApplyAnswer) -> bool {
        let Some(mut run) = self.stepped(id, |step| matches!(step, Step::Apply { .. })) else {
            return false;
        };
        let note = match answer {
            ApplyAnswer::Applied => {
                self.done(run);
                return true;
            }
            // It may have been applied, so the plan is left alone.
            ApplyAnswer::Lost => {
                run.step = Step::Lookup;
                self.run = Some(run);
                return true;
            }
            ApplyAnswer::Changed => Note::Changed,
            ApplyAnswer::Declined => Note::Declined,
            ApplyAnswer::Refused(why) => Note::Refused(why),
        };
        if let Step::Apply { digest, .. } = &run.step {
            self.discards.push(digest.clone());
        }
        self.end(run, note);
        true
    }

    /// Takes the one read made after the apply's answer was lost.
    pub(super) fn looked_up(&mut self, facts: Option<&Facts>) {
        let Some(run) = self.run.take_if(|run| matches!(run.step, Step::Lookup)) else {
            return;
        };
        match facts {
            Some(facts) if facts.answered(&run.plan, run.on) => self.done(run),
            // The read says how the settings are, so no other is needed.
            Some(_) => self.note = Some((run.plan, Note::NoAnswer)),
            None => self.end(run, Note::CantTell),
        }
    }

    /// The connection of the answer under way is gone. Before its apply was
    /// sent nothing was saved. After that the apply may have been made, and
    /// the next connection tells. Returns whether anything changed.
    pub(super) fn lose_link(&mut self) -> bool {
        self.reads.clear();
        let Some(mut run) = self.run.take() else {
            return false;
        };
        let sent = run.out.take().is_some();
        match run.step {
            Step::Lookup => {}
            Step::Apply { .. } if sent => run.step = Step::Lookup,
            _ => {
                self.note = Some((run.plan, Note::LinkChanged));
                self.due = true;
                return true;
            }
        }
        run.link = self.link;
        self.run = Some(run);
        sent
    }

    /// The answer under way, when it waits for request `id` at a step like
    /// this.
    fn stepped(&mut self, id: u64, step: impl Fn(&Step) -> bool) -> Option<Run> {
        let link = self.link;
        let mut run = self
            .run
            .take_if(|run| run.out == Some(id) && run.link == link && step(&run.step))?;
        run.out = None;
        Some(run)
    }

    /// The answer is saved. The question about its plan is no longer shown,
    /// and the page is read for how everything else stands now.
    fn done(&mut self, run: Run) {
        if let Some(facts) = &mut self.facts {
            facts.undecided.retain(|plan| plan.id != run.plan);
        }
        self.finished = Some((run.plan, run.on));
        self.ended = true;
    }

    /// The answer wasn't saved. The next one starts from the settings as
    /// they are then, so they are read first.
    fn end(&mut self, run: Run, note: Note) {
        self.note = Some((run.plan, note));
        self.ended = true;
    }
}

fn change(plan: &str, on: bool) -> AskedChange {
    AskedChange::Own(Change::PaidChoice {
        plan: plan.to_owned(),
        on,
    })
}

/// Why routing didn't work out the answer. Nothing was sent to be saved.
fn note_of(failure: &Failure) -> Note {
    match failure {
        Failure::SettingsChanged(_) => Note::Changed,
        Failure::InvalidChange(Some(reason))
            if reason.code() == Locked::SetForAllComputers.code() =>
        {
            Note::NotHere
        }
        Failure::InvalidChange(_) => Note::Changed,
        Failure::Refused(_) | Failure::Unreachable | Failure::Malformed(_) => Note::NoAnswer,
    }
}

/// Whether `plan` does every one of `edits` for `about` and nothing else.
/// Subconscious lists every value that differs afterwards. So where the
/// settings held nothing of the plan yet, two kinds of row stand beside the
/// one an edit sets: a default for each other setting of the new entry, and,
/// if it is the first entry, the list of plans, which was empty and now holds
/// what the other rows say. Taking out an entry's last setting gives the same
/// rows the other way round.
fn does_only(plan: &PlanView, edits: &[Edit], about: &str) -> bool {
    // A plan that left out a part that doesn't run, or says nothing is left
    // to approve, isn't this choice's plan even if its rows match.
    if plan.nothing_to_approve || !plan.waiting_modules.is_empty() {
        return false;
    }
    let entry = entry(about);
    let told = |row: &ChangedField| {
        row.project_id.is_none()
            && edits.iter().any(|edit| edit.module_id == row.module_id)
            && (edits.iter().any(|edit| sets(edit, row))
                || comes_with(row, &entry)
                || repeats(row, &plan.fields))
    };
    plan.fields.iter().all(told)
        && edits.iter().all(|edit| {
            plan.fields
                .iter()
                .any(|row| row.module_id == edit.module_id && covers(&edit.path, &row.path))
        })
}

/// Whether `row` is the value `edit` sets, or stands where it removes.
fn sets(edit: &Edit, row: &ChangedField) -> bool {
    covers(&edit.path, &row.path)
        && match &edit.action {
            EditAction::Set(value) => {
                row.new.as_ref() == value.pointer(&row.path[edit.path.len()..])
            }
            EditAction::Remove => true,
        }
}

/// Whether `row` is a default that comes, or goes, with the settings of the
/// plan at `entry`: nobody wrote it, and on its other side is nothing.
fn comes_with(row: &ChangedField, entry: &str) -> bool {
    let default = |source: &Option<String>| source.as_deref() == Some("default");
    let nothing = |side: &Option<Value>| side.as_ref().is_some_and(Value::is_null);
    row.path != entry
        && covers(entry, &row.path)
        && default(&row.old_source)
        && default(&row.new_source)
        && (nothing(&row.old) || nothing(&row.new))
}

/// Whether `row` only repeats rows below it: a section that held nothing and
/// now holds what they set, or that held what they take out and is empty now.
fn repeats(row: &ChangedField, rows: &[ChangedField]) -> bool {
    let below: Vec<_> = rows
        .iter()
        .filter(|other| {
            other.module_id == row.module_id
                && other.project_id == row.project_id
                && other.path != row.path
                && covers(&row.path, &other.path)
        })
        .collect();
    let empty = |side: &Option<Value>| {
        side.as_ref()
            .is_some_and(|value| value.is_null() || value == &json!({}))
    };
    let holds = |side: &Option<Value>, of: fn(&ChangedField) -> &Option<Value>| {
        side.as_ref().is_some_and(|value| {
            value.is_object()
                && leaves(&row.path, value).iter().all(|(path, value)| {
                    below
                        .iter()
                        .any(|other| other.path == *path && of(other).as_ref() == Some(value))
                })
        })
    };
    !below.is_empty()
        && ((empty(&row.old) && holds(&row.new, |other| &other.new))
            || (empty(&row.new) && holds(&row.old, |other| &other.old)))
}

/// The single values in `value`, which stands at `path`, each with its own
/// path. A list is one value, and so is an empty section.
fn leaves<'a>(path: &str, value: &'a Value) -> Vec<(String, &'a Value)> {
    match value.as_object() {
        Some(members) if !members.is_empty() => members
            .iter()
            .flat_map(|(name, value)| {
                let name = name.replace('~', "~0").replace('/', "~1");
                leaves(&format!("{path}/{name}"), value)
            })
            .collect(),
        _ => vec![(path.to_owned(), value)],
    }
}
