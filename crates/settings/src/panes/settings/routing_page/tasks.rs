//! What the Tasks tab shows: the quality scale, the notices, each task's
//! card, and a task's own page with its models, its order or its reviewers.
//!
//! Every control here comes with the exact change each of its choices
//! sends, so the window only has to send the one that is pressed.

use std::collections::HashMap;

use super::models::{by_score, model_rule};
use super::words::{self, Names, Part, Said};
use crate::wire::head_model::{self, Selection};
use crate::wire::ladder_choices::{self, Choices};
use crate::wire::routing_page as wire;
use crate::wire::routing_page::{
    CellState, Change, ChoiceKind, Number, Page, Setting, SuggestedChange, Task, TaskChoice,
};

/// Fonso chats, the one task routing defines itself: the person picks its
/// models, and the page only decides which ones a chat lists.
pub const HEAD: &str = "head";
/// The work Fonsos hand off. The scale is shown by what it does to this
/// task's jobs.
pub const DELEGATED: &str = "prefrontal.mason";
/// Fonsos' quick questions.
pub const LOOKUPS: &str = "prefrontal.sidekick";

pub fn is_chat(task: &Task) -> bool {
    task.id == HEAD || task.choice.value == ChoiceKind::Chat
}

pub fn follows_order(task: &Task) -> bool {
    task.choice.value == ChoiceKind::Order
}

/// The place each model has in a task's order, counted from 1. Empty while
/// the task doesn't follow one. A model can stand in an order twice, at two
/// thinking levels, and then its first place counts.
pub fn places(task: &Task) -> HashMap<&str, usize> {
    let mut places = HashMap::new();
    let order = task.order.iter().filter(|_| follows_order(task));
    for (at, entry) in order.flat_map(|order| &order.entries).enumerate() {
        places.entry(entry.model.as_str()).or_insert(at + 1);
    }
    places
}

/* --------------------------------------------------------------- a control */

/// A setting the person picks one of a few values for.
#[derive(Clone, Debug, PartialEq)]
pub struct Control {
    /// Why it can't be changed here. It then says so and sends nothing.
    pub locked: Option<&'static str>,
    /// What it is set to, where this app has a word for it. Routing can
    /// serve a value that isn't among the choices.
    pub value: Option<&'static str>,
    pub choices: Vec<Choice>,
    /// Where another value holds, for one plan or one model.
    pub apart: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub words: String,
    /// What it does, where the choice needs a line about it.
    pub about: Option<String>,
    pub chosen: bool,
    pub change: Change,
}

impl Control {
    /// The setting's own options, in the order served. One this app has no
    /// word for is left out.
    fn of<T: PartialEq>(
        setting: &Setting<T>,
        said: impl Fn(&T) -> Option<&'static str>,
        change: impl Fn(&T) -> Option<Change>,
    ) -> Self {
        Self {
            locked: setting.locked.as_ref().map(words::locked),
            value: said(&setting.value),
            apart: None,
            choices: setting
                .options
                .iter()
                .filter_map(|option| {
                    Some(Choice {
                        words: said(option)?.to_owned(),
                        about: None,
                        chosen: *option == setting.value,
                        change: change(option)?,
                    })
                })
                .collect(),
        }
    }
}

/// `value` as the whole number a slider sends, inside its limits. A limit
/// itself is sent as it was served.
pub(super) fn whole(value: f64, min: Number, max: Number) -> Number {
    let value = value.round();
    if value <= min.get() {
        min
    } else if value >= max.get() {
        max
    } else {
        Number::from(value as u32)
    }
}

/* -------------------------------------------------------------- the overview */

/// Everything on the tab while no task is open.
#[derive(Clone, Debug, PartialEq)]
pub struct Overview {
    pub scale: Scale,
    pub notices: Vec<Notice>,
    pub cards: Vec<Card>,
}

impl Overview {
    pub fn of(page: &Page, names: &Names) -> Self {
        Self {
            scale: Scale::of(page, names),
            notices: page
                .notices
                .iter()
                .map(|notice| Notice::of(page, names, notice))
                .collect(),
            cards: page
                .tasks
                .iter()
                .map(|task| Card::of(names, task))
                .collect(),
        }
    }
}

/// The card that says which quality score counts as a difficulty of 100.
#[derive(Clone, Debug, PartialEq)]
pub struct Scale {
    /// Why there are no scores to choose from.
    pub missing: Option<&'static str>,
    /// None without scores, and where routing leaves out what it needs.
    pub dial: Option<Dial>,
    /// Who would do the delegated work's recent jobs. None where routing
    /// doesn't say, and without scores.
    pub jobs: Option<ScaleJobs>,
}

/// The slider with its marks, its switch and what it is set to.
#[derive(Clone, Debug, PartialEq)]
pub struct Dial {
    /// Whether 100 follows the strongest model, so no score is set.
    pub follows: bool,
    /// The score that counts as 100 now: the one set, or the strongest
    /// model's.
    pub shown: Number,
    pub min: Number,
    pub max: Number,
    pub locked: Option<&'static str>,
    pub marks: Vec<Mark>,
    /// Whether it moves by itself.
    pub about: &'static str,
}

/// A model marked on the scale: a button for its score.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub model: String,
    pub name: String,
    pub score: Number,
    /// Whether 100 stands at it now.
    pub on: bool,
    pub spoken: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScaleJobs {
    pub title: String,
    /// Empty without recent jobs.
    pub parts: Vec<Part>,
}

/// A key pressed on a slider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Less,
    More,
    /// With Shift.
    FarLess,
    FarMore,
    Least,
    Most,
}

/// How near the pointer has to be to a mark to take its score.
const MARK_PULL: f64 = 5.;

impl Scale {
    fn of(page: &Page, names: &Names) -> Self {
        let missing = words::catalog(&page.catalog.state);
        let jobs = names
            .task_row(DELEGATED)
            .filter(|_| missing.is_none())
            .and_then(|task| match Recent::of(names, task) {
                Recent::Unknown => None,
                Recent::NoJobs => Some(ScaleJobs {
                    title: words::NO_RECENT_JOBS.to_owned(),
                    parts: Vec::new(),
                }),
                Recent::Jobs { total, parts } => Some(ScaleJobs {
                    title: words::would_go_to(names, DELEGATED, total),
                    parts,
                }),
            });
        Self {
            dial: missing.is_none().then(|| Dial::of(page, names)).flatten(),
            missing,
            jobs,
        }
    }
}

impl Dial {
    fn of(page: &Page, names: &Names) -> Option<Self> {
        let scale = &page.quality_scale;
        let setting = &scale.top_score;
        let shown = setting.value.or(scale.strongest_score)?;
        let follows = setting.value.is_none();
        let marks = scale
            .marks
            .iter()
            .map(|mark| {
                let name = names.model(&mark.model);
                Mark {
                    model: mark.model.clone(),
                    score: mark.score,
                    on: mark.score == shown,
                    spoken: words::mark_spoken(&name, mark.score),
                    name,
                }
            })
            .collect();
        Some(Self {
            follows,
            shown,
            min: setting.min?,
            max: setting.max?,
            locked: setting.locked.as_ref().map(words::locked),
            about: if follows {
                words::SCALE_MOVES
            } else {
                words::SCALE_STAYS
            },
            marks,
        })
    }

    /// What 100 asks for at `score`, and the score after it where a marked
    /// model stands for it.
    pub fn means(&self, score: Number) -> (String, Option<String>) {
        let mark = self.marks.iter().find(|mark| mark.score == score);
        words::scale_means(score, mark.map(|mark| mark.name.as_str()))
    }

    /// The score under the pointer: a mark's near one, else the whole
    /// number there.
    pub fn pointed(&self, score: f64) -> Number {
        let away = |mark: &&Mark| (mark.score.get() - score).abs();
        self.marks
            .iter()
            .filter(|mark| (self.min..=self.max).contains(&mark.score))
            .filter(|mark| away(mark) <= MARK_PULL)
            .min_by(|a, b| away(a).total_cmp(&away(b)))
            .map_or_else(|| self.exact(score), |mark| mark.score)
    }

    /// The score a key leads to from `from`, the last one asked for. Keys
    /// pass a mark like any other score, so they can step off one.
    pub fn stepped(&self, from: Number, step: Step) -> Number {
        match step {
            Step::Less => self.exact(from.get() - 1.),
            Step::More => self.exact(from.get() + 1.),
            Step::FarLess => self.exact(from.get() - 10.),
            Step::FarMore => self.exact(from.get() + 10.),
            Step::Least => self.min,
            Step::Most => self.max,
        }
    }

    /// The nearest score the slider can stand at.
    pub fn exact(&self, score: f64) -> Number {
        whole(score, self.min, self.max)
    }

    pub fn set(score: Number) -> Change {
        Change::QualityScale {
            top_score: Some(score),
        }
    }

    /// The switch: on, 100 follows the strongest model. Off, it stays at the
    /// score shown.
    pub fn follow(&self, on: bool) -> Change {
        Change::QualityScale {
            top_score: (!on).then_some(self.shown),
        }
    }
}

/// Something that deserves attention, with what the person can do about it.
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub said: Said,
    /// Whether jobs have no model at all now, which stands out more.
    pub stops: bool,
    /// The change routing offers, with the words on its button.
    pub offer: Option<(String, SuggestedChange)>,
    /// The task whose page the last button opens, and the button's words.
    pub open: Option<(&'static str, String)>,
}

impl Notice {
    fn of(page: &Page, names: &Names, notice: &wire::Notice) -> Self {
        let button = match notice.code {
            wire::NoticeCode::NoModelLeft => Some(words::CHOOSE_MODELS),
            wire::NoticeCode::OneAccountLeft => Some(words::ALLOW_ANOTHER),
            _ => None,
        };
        Self {
            said: words::notice(names, notice),
            stops: notice.code == wire::NoticeCode::NoModelLeft,
            offer: notice.suggestion.as_ref().and_then(|offer| {
                let said = words::suggestion(page, names, offer)?;
                Some((said, offer.change.clone()))
            }),
            open: button.and_then(|said| {
                let task = names.task_row(notice.task.as_deref()?)?;
                Some((said, task.id.clone()))
            }),
        }
    }
}

/// A task's card, which opens its page.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub task: String,
    pub name: String,
    pub description: Option<String>,
    /// How the task gets its model, for its icon.
    pub choice: ChoiceKind,
    pub state: Option<&'static str>,
    pub shows: Shows,
}

/// What a card says about who does the task's work.
#[derive(Clone, Debug, PartialEq)]
pub enum Shows {
    /// The person picks in each chat.
    Chat,
    /// Who sits on each group of reviewers.
    Reviewers(Vec<Seats>),
    /// The models of the task's order.
    Order(Vec<Entry>),
    Recent(Recent),
}

impl Card {
    fn of(names: &Names, task: &Task) -> Self {
        Self {
            task: task.id.clone(),
            name: names.task(&task.id),
            description: described(task),
            choice: task.choice.value.clone(),
            state: words::task_state(&task.choice.value),
            shows: if is_chat(task) {
                Shows::Chat
            } else {
                match (&task.choice.value, &task.panels, &task.order) {
                    (ChoiceKind::Panel, Some(_), _) => Shows::Reviewers(seats(names, task)),
                    (ChoiceKind::Order, _, Some(order)) => {
                        Shows::Order(entries(names, order, Offered::Reading))
                    }
                    _ => Shows::Recent(Recent::of(names, task)),
                }
            },
        }
    }
}

fn described(task: &Task) -> Option<String> {
    task.description.clone().filter(|said| !said.is_empty())
}

/// A task's recent jobs by who would do them under the settings shown.
#[derive(Clone, Debug, PartialEq)]
pub enum Recent {
    /// Routing doesn't say how many there were, or who would do them.
    Unknown,
    /// Routing counted them, and there were none.
    NoJobs,
    /// The jobs no model takes are the last part.
    Jobs { total: u64, parts: Vec<Part> },
}

/// How many models a card names under its strip.
const KEY_MODELS: usize = 3;

impl Recent {
    fn of(names: &Names, task: &Task) -> Self {
        let Some(jobs) = &task.jobs else {
            return Self::Unknown;
        };
        if jobs.total == 0 {
            return Self::NoJobs;
        }
        match words::parts(names, task.mix.as_deref(), task.refused.as_ref()) {
            Some(parts) if !parts.is_empty() => Self::Jobs {
                total: jobs.total,
                parts,
            },
            _ => Self::Unknown,
        }
    }

    /// The parts a card names: the first models, and always the jobs that no
    /// model takes.
    pub fn key(&self) -> Vec<&Part> {
        let Self::Jobs { parts, .. } = self else {
            return Vec::new();
        };
        let models = parts.iter().filter(|part| part.model.is_some());
        let nobody = parts.iter().filter(|part| part.model.is_none());
        models.take(KEY_MODELS).chain(nobody).collect()
    }
}

/* --------------------------------------------------------- a task's own page */

/// A task's own page.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskPage {
    pub task: String,
    pub name: String,
    pub description: Option<String>,
    /// How the task gets its model, for its icon.
    pub choice: ChoiceKind,
    /// Automatic or the person's order. None for a task that has no such
    /// choice.
    pub mode: Option<Control>,
    pub body: Body,
    /// The parts of the task that have settings of their own. Each opens its
    /// own page.
    pub parts: Vec<Card>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    Automatic(Automatic),
    Order(Order),
    Panel(Panel),
    /// Each chat keeps its own model, and the Models tab decides which ones
    /// it lists.
    Chat,
    /// A way of choosing this app doesn't know, so it offers nothing.
    Unknown,
}

impl TaskPage {
    /// None for a task the page doesn't have any more: the overview stands
    /// then. `offered` are the models an order can hold.
    pub fn of(page: &Page, names: &Names, task: &str, offered: Offered) -> Option<Self> {
        let task = names.task_row(task)?;
        Some(Self {
            task: task.id.clone(),
            name: names.task(&task.id),
            description: described(task),
            choice: task.choice.value.clone(),
            mode: mode(task),
            body: if is_chat(task) {
                Body::Chat
            } else {
                match task.choice.value {
                    ChoiceKind::Automatic => Body::Automatic(Automatic::of(page, names, task)),
                    ChoiceKind::Order => Body::Order(Order::of(names, task, offered)),
                    ChoiceKind::Panel => Body::Panel(Panel::of(page, names, task)),
                    ChoiceKind::Chat | ChoiceKind::Unknown(_) => Body::Unknown,
                }
            },
            parts: task
                .children
                .iter()
                .map(|child| Card::of(names, child))
                .collect(),
        })
    }
}

/// Offered where routing serves both ways, and shown with its reason where
/// it is locked at one of them.
fn mode(task: &Task) -> Option<Control> {
    let either = |choice: &ChoiceKind| matches!(choice, ChoiceKind::Automatic | ChoiceKind::Order);
    let setting = &task.choice;
    let both = setting.options.contains(&ChoiceKind::Automatic)
        && setting.options.contains(&ChoiceKind::Order);
    let shown = either(&setting.value) && (both || setting.locked.is_some());
    shown.then(|| {
        Control::of(setting, words::task_choice, |choice| {
            Some(Change::TaskChoice {
                task: task.id.clone(),
                choice: match choice {
                    ChoiceKind::Automatic => TaskChoice::Automatic,
                    ChoiceKind::Order => TaskChoice::Order,
                    _ => return None,
                },
            })
        })
    })
}

/// A task routing picks the models for.
#[derive(Clone, Debug, PartialEq)]
pub struct Automatic {
    pub about: String,
    pub recent: Recent,
    /// The recent jobs by difficulty, in twenty steps from 0 to 100. Empty
    /// without such jobs, and where routing doesn't say.
    pub bars: Vec<Bar>,
    /// Whether a single job can be tried. That needs the judgment the
    /// task's jobs normally ask for.
    pub tries: bool,
    pub models: Models,
    pub below_bar: Option<Control>,
    pub speed: Option<Control>,
}

/// One step of difficulty, with the recent jobs in it by who would do them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bar {
    pub from: u32,
    pub to: u32,
    /// The jobs of each model in the order served. None is no model.
    pub parts: Vec<(Option<String>, u64)>,
    pub spoken: String,
}

impl Bar {
    /// How high the bar stands against the others. It is never shown as a
    /// number.
    pub fn height(&self) -> u64 {
        self.parts.iter().map(|(_, jobs)| jobs).sum()
    }
}

/// The models of a task with their rules: first the ones routing may pick,
/// then, folded away, the ones it never picks by itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Models {
    pub allowed: Vec<Line>,
    pub fold: Vec<Line>,
}

/// One model of a task.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub model: String,
    pub name: String,
    pub plan: String,
    /// How many of the plan's sign-ins have quota. None for a plan without a
    /// row of its own.
    pub sign_ins: Option<String>,
    /// That the plan charges for every call.
    pub pays: Option<&'static str>,
    /// Up to which difficulty it is good enough. None without a score.
    pub reach: Option<Number>,
    /// The difficulties it really gets, both limits included.
    pub gets: Vec<(Number, Number)>,
    pub rule: Control,
}

impl Automatic {
    fn of(page: &Page, names: &Names, task: &Task) -> Self {
        let bars = bars(names, task);
        let counted = task.jobs.as_ref().filter(|_| !bars.is_empty());
        Self {
            about: words::who_gets_about(names, &task.id, counted.map(|jobs| jobs.total)),
            recent: Recent::of(names, task),
            tries: task.typical_eq.is_some(),
            models: Models::of(page, names, task),
            below_bar: task.below_bar.as_ref().map(|setting| {
                Control::of(setting, words::below_bar, |action| {
                    Some(Change::BelowBar {
                        task: task.id.clone(),
                        action: action.clone(),
                    })
                })
            }),
            speed: task.speed.as_ref().map(|setting| Control {
                apart: words::other_speeds(names, &setting.exceptions),
                ..Control::of(setting, words::speed, |speed| {
                    Some(Change::Speed {
                        task: task.id.clone(),
                        speed: speed.clone(),
                    })
                })
            }),
            bars,
        }
    }
}

/// How many steps of difficulty the bars stand for, and how wide each is.
/// The last one also holds 100.
const STEPS: u32 = 20;
const STEP: u32 = 5;

/// A bar for every step, also for one without jobs, which routing leaves
/// out. None at all when a row doesn't fit the steps, since its jobs would
/// stand at the wrong difficulty.
fn bars(names: &Names, task: &Task) -> Vec<Bar> {
    let Some(rows) = task.demand.given().filter(|rows| !rows.is_empty()) else {
        return Vec::new();
    };
    let mut bars: Vec<Bar> = (0..STEPS)
        .map(|at| Bar {
            from: at * STEP,
            to: if at + 1 == STEPS {
                100
            } else {
                at * STEP + STEP - 1
            },
            parts: Vec::new(),
            spoken: String::new(),
        })
        .collect();
    for row in rows {
        let fits = |bar: &&mut Bar| {
            row.from_iq == Number::from(bar.from) && row.to_iq == Number::from(bar.to)
        };
        let Some(bar) = bars.iter_mut().find(fits) else {
            return Vec::new();
        };
        bar.parts.push((row.model.clone(), row.jobs));
    }
    for bar in &mut bars {
        let parts: Vec<(String, u64)> = bar
            .parts
            .iter()
            .map(|(model, jobs)| {
                let name = model
                    .as_ref()
                    .map_or_else(|| words::NO_MODEL.to_owned(), |model| names.model(model));
                (name, *jobs)
            })
            .collect();
        bar.spoken = words::bar(bar.from, bar.to, &parts);
    }
    bars
}

impl Models {
    fn of(page: &Page, names: &Names, task: &Task) -> Self {
        let mut models = Self {
            allowed: Vec::new(),
            fold: Vec::new(),
        };
        for model in by_score(&page.models) {
            let (Some(cell), Some(rule)) =
                (model.tasks.get(&task.id), model_rule(names, model, task))
            else {
                continue;
            };
            let plan = names.plan_row(&model.plan);
            let line = Line {
                model: model.id.clone(),
                name: names.model(&model.id),
                plan: names.plan(&model.plan),
                sign_ins: plan.and_then(words::sign_ins_ready),
                pays: plan.and_then(|plan| words::pays(&plan.billing)),
                reach: cell.reach.map(|reach| reach.iq),
                gets: task
                    .ranges
                    .iter()
                    .flatten()
                    .filter(|range| range.model.as_ref() == Some(&model.id))
                    .map(|range| (range.from_iq, range.to_iq))
                    .collect(),
                rule,
            };
            if cell.state == CellState::Automatic {
                models.allowed.push(line);
            } else {
                models.fold.push(line);
            }
        }
        models
    }
}

/* ------------------------------------------------------------------ an order */

/// The models an order can hold, as routing lists them for the task.
#[derive(Clone, Copy, Debug)]
pub enum Offered<'a> {
    Reading,
    Failed,
    Read(&'a Choices),
}

/// A task that follows the person's own order of models.
///
/// Everything it sends is the whole order, made only of the texts routing
/// served for the entries and for the choices. None of them is read here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    task: String,
    /// Why it can't be changed here.
    pub locked: Option<&'static str>,
    pub entries: Vec<Entry>,
    pub add: Add,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// What the entry is sent as.
    value: String,
    pub model: String,
    pub name: String,
    pub plan: Option<String>,
    /// The thinking level served for it.
    pub level: String,
    /// The levels it can have instead, its own among them. Empty while they
    /// aren't known, and when the entry isn't among the choices any more.
    pub levels: Vec<Level>,
    /// Why it can't run now. It stays until the person removes it.
    pub why: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Level {
    value: String,
    pub words: String,
    pub chosen: bool,
}

/// The models that can join the order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Add {
    /// Why none can be picked now: they are being read, or couldn't be.
    pub note: Option<&'static str>,
    /// Whether reading them again can help.
    pub again: bool,
    pub models: Vec<Offer>,
}

/// A model that can join.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    /// The model as the model picker lists it. Its default effort is set only
    /// where the model can't join without one: it is the one the picker starts
    /// on then.
    pub choice: head_model::Choice,
    /// What the order is sent for the model without an effort and with each
    /// of them, as routing served it.
    sent: Vec<(Option<String>, String)>,
}

fn entries(names: &Names, order: &wire::Order, offered: Offered) -> Vec<Entry> {
    let in_order = |value: &str| order.entries.iter().any(|entry| entry.value == value);
    order
        .entries
        .iter()
        .map(|entry| {
            let choices = match offered {
                Offered::Read(choices) => choices.find(&entry.value),
                Offered::Reading | Offered::Failed => None,
            };
            Entry {
                value: entry.value.clone(),
                model: entry.model.clone(),
                name: names.model(&entry.model),
                plan: names
                    .model_row(&entry.model)
                    .map(|model| names.plan(&model.plan)),
                level: words::level(entry.variant.as_deref()),
                // A level another entry has would put the same entry in the
                // order twice.
                levels: choices.map_or_else(Vec::new, |(model, now)| {
                    levels(model, Some(now), |value| {
                        value == entry.value || !in_order(value)
                    })
                }),
                why: words::entry(&entry.state, entry.reason.as_ref()),
            }
        })
        .collect()
}

fn levels(
    model: &ladder_choices::Model,
    chosen: Option<&ladder_choices::Choice>,
    free: impl Fn(&str) -> bool,
) -> Vec<Level> {
    model
        .choices
        .iter()
        .filter(|choice| free(&choice.value))
        .map(|choice| Level {
            value: choice.value.clone(),
            words: words::level(choice.variant.as_deref()),
            chosen: chosen == Some(choice),
        })
        .collect()
}

impl Order {
    fn of(names: &Names, task: &Task, offered: Offered) -> Self {
        let order = task.order.as_ref();
        Self {
            task: task.id.clone(),
            locked: order
                .and_then(|order| order.locked.as_ref())
                .map(words::locked),
            entries: order.map_or_else(Vec::new, |order| entries(names, order, offered)),
            add: Add::of(order, offered),
        }
    }

    /// The order with the entry at `from` moved to `to`. None where that
    /// changes nothing.
    pub fn moved(&self, from: usize, to: usize) -> Option<Change> {
        let mut order = self.values();
        if from == to || from >= order.len() || to >= order.len() {
            return None;
        }
        let entry = order.remove(from);
        order.insert(to, entry);
        self.sent(order)
    }

    pub fn removed(&self, at: usize) -> Option<Change> {
        let mut order = self.values();
        (at < order.len()).then(|| order.remove(at))?;
        self.sent(order)
    }

    /// The order with another thinking level for the entry at `at`.
    pub fn leveled(&self, at: usize, level: &Level) -> Option<Change> {
        let entry = self.entries.get(at)?;
        if level.chosen || !entry.levels.contains(level) {
            return None;
        }
        let mut order = self.values();
        order[at].clone_from(&level.value);
        self.sent(order)
    }

    /// The order with the model and effort picked at its end. None for one
    /// that isn't offered.
    pub fn added(&self, pick: &Selection) -> Option<Change> {
        let offer = self.add.models.iter().find(|offer| {
            offer.choice.provider == pick.provider && offer.choice.model == pick.model
        })?;
        let mut sent = offer.sent.iter();
        let (_, value) = sent.find(|(variant, _)| *variant == pick.variant)?;
        let mut order = self.values();
        order.push(value.clone());
        self.sent(order)
    }

    fn values(&self) -> Vec<String> {
        self.entries
            .iter()
            .map(|entry| entry.value.clone())
            .collect()
    }

    fn sent(&self, order: Vec<String>) -> Option<Change> {
        self.locked.is_none().then(|| Change::TaskOrder {
            task: self.task.clone(),
            order,
        })
    }
}

/// The effort that the picker starts on for a model that can't join without
/// one.
const USUAL_EFFORT: &str = "medium";

impl Add {
    /// Whether there is anything to add.
    pub fn is_on(&self) -> bool {
        !self.models.is_empty()
    }

    /// The models as the model picker lists them.
    pub fn choices(&self) -> head_model::Choices {
        head_model::Choices {
            catalog_version: String::new(),
            runner_module: String::new(),
            models: self.models.iter().map(|o| o.choice.clone()).collect(),
            empty_reason: None,
        }
    }

    fn of(order: Option<&wire::Order>, offered: Offered) -> Self {
        let choices = match offered {
            Offered::Reading => {
                return Self {
                    note: Some(words::READING_MODELS),
                    again: false,
                    models: Vec::new(),
                };
            }
            Offered::Failed => {
                return Self {
                    note: Some(words::MODELS_FAILED),
                    again: true,
                    models: Vec::new(),
                };
            }
            Offered::Read(choices) => choices,
        };
        let entries = order.map_or(&[][..], |order| &order.entries);
        let models = choices.models.iter().filter_map(|model| {
            let id = format!("{}/{}", model.provider, model.model);
            let stands = entries.iter().any(|entry| {
                entry.model == id
                    || model
                        .choices
                        .iter()
                        .any(|choice| choice.value == entry.value)
            });
            if stands {
                return None;
            }
            let offered = model.choices.iter();
            let sent: Vec<(Option<String>, String)> = offered
                .map(|choice| (choice.variant.clone(), choice.value.clone()))
                .collect();
            let variants: Vec<String> = sent.iter().filter_map(|(v, _)| v.clone()).collect();
            let needs_one = variants.len() == sent.len();
            let default_variant = variants
                .iter()
                .find(|variant| *variant == USUAL_EFFORT)
                .or(variants.first())
                .filter(|_| needs_one)
                .cloned();
            Some(Offer {
                choice: head_model::Choice {
                    provider: model.provider.clone(),
                    model: model.model.clone(),
                    variants,
                    default_variant,
                    service_tiers: vec![head_model::STANDARD.into()],
                    pin_only: false,
                    billing: model.billing,
                },
                sent,
            })
        });
        let mut models: Vec<Offer> = models.collect();
        // The picker heads each provider's models once, so they stand together.
        models.sort_by(|a, b| {
            (&a.choice.provider, &a.choice.model).cmp(&(&b.choice.provider, &b.choice.model))
        });
        Self {
            note: None,
            again: false,
            models,
        }
    }
}

/* ------------------------------------------------------------------- a panel */

/// A task several reviewers do together.
#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    /// How routing chooses who sits in them.
    pub about: &'static str,
    /// None where routing doesn't serve them.
    pub groups: Option<Vec<Seats>>,
    pub models: Models,
}

/// One group of reviewers: how many the person wants and who they are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seats {
    task: String,
    class: String,
    pub name: String,
    pub wanted: u32,
    /// The limits of `wanted`. It can't be changed without both.
    pub limits: Option<(u32, u32)>,
    pub locked: Option<&'static str>,
    pub taken: Vec<Seat>,
    pub empty: usize,
    /// Why seats are empty. None when none is.
    pub why_empty: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seat {
    pub model: String,
    pub name: String,
    pub plan: Option<String>,
    pub level: String,
}

impl Panel {
    fn of(page: &Page, names: &Names, task: &Task) -> Self {
        let panels = task.panels.iter().flatten();
        let kinds: Vec<&str> = panels.map(|panel| panel.class.as_str()).collect();
        Self {
            about: words::panel_about(&kinds),
            groups: task.panels.as_ref().map(|_| seats(names, task)),
            models: Models::of(page, names, task),
        }
    }
}

/// Every group of a task's reviewers, as served.
pub(super) fn seats(names: &Names, task: &Task) -> Vec<Seats> {
    let groups = task.panels.iter().flatten();
    groups
        .map(|panel| {
            let wanted = &panel.wanted;
            let empty = (wanted.value as usize).saturating_sub(panel.seats.len());
            let limits = wanted
                .min
                .zip(wanted.max)
                .map(|(min, max)| (min.get().ceil().max(0.) as u32, max.get().floor() as u32));
            Seats {
                task: task.id.clone(),
                class: panel.class.clone(),
                name: words::reviewers_of(&panel.class),
                wanted: wanted.value,
                limits: limits.filter(|(min, max)| min <= max),
                locked: wanted.locked.as_ref().map(words::locked),
                taken: panel
                    .seats
                    .iter()
                    .map(|seat| Seat {
                        model: seat.model.clone(),
                        name: names.model(&seat.model),
                        plan: names
                            .model_row(&seat.model)
                            .map(|model| names.plan(&model.plan)),
                        level: words::level(seat.variant.as_deref()),
                    })
                    .collect(),
                empty,
                why_empty: (empty > 0).then(|| words::empty_seat(panel.missing.as_ref())),
            }
        })
        .collect()
}

impl Seats {
    /// Routing gives one reason per group, not one per seat. A lone reason
    /// stays next to the seat it explains.
    pub fn common_empty_reason(&self) -> Option<&'static str> {
        self.why_empty.filter(|_| self.empty > 1)
    }

    /// The change to `wanted` reviewers. None outside the limits, while the
    /// setting is locked, and for the number that already stands.
    pub fn wants(&self, wanted: u32) -> Option<Change> {
        let (min, max) = self.limits?;
        let sends = self.locked.is_none() && (min..=max).contains(&wanted) && wanted != self.wanted;
        sends.then(|| Change::PanelSeats {
            task: self.task.clone(),
            class: self.class.clone(),
            wanted,
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::super::words::samples::{
        CHANGED, CHILD, MASON, RESEARCH, SAVED, SUMMARIES, WITHDRAWN, built, page, row, with_child,
    };
    use super::*;

    const SUMMARY: &str = "magic-context.summary";
    const ATHENA: &str = "prefrontal.athena";
    const OPUS: &str = "anthropic/claude-opus-5-6";
    const SOL: &str = "openai/gpt-6.2-sol";
    const TERRA: &str = "openai/gpt-6.1-terra";

    fn overview(page: &Page) -> Overview {
        Overview::of(page, &Names::of(page))
    }

    fn task_page(page: &Page, task: &str) -> TaskPage {
        TaskPage::of(page, &Names::of(page), task, Offered::Reading).unwrap()
    }

    fn automatic(page: &Page, task: &str) -> Automatic {
        match task_page(page, task).body {
            Body::Automatic(automatic) => automatic,
            body => panic!("{body:?}"),
        }
    }

    fn body(change: &Change) -> Value {
        serde_json::to_value(change).unwrap()
    }

    fn models(lines: &[Line]) -> Vec<&str> {
        lines.iter().map(|line| line.model.as_str()).collect()
    }

    fn line<'a>(lines: &'a [Line], model: &str) -> &'a Line {
        lines.iter().find(|line| line.model == model).unwrap()
    }

    fn words_of(control: &Control) -> Vec<&str> {
        let choices = control.choices.iter();
        choices.map(|choice| choice.words.as_str()).collect()
    }

    fn chosen(control: &Control) -> Vec<&str> {
        let choices = control.choices.iter().filter(|choice| choice.chosen);
        choices.map(|choice| choice.words.as_str()).collect()
    }

    fn number(value: u32) -> Number {
        value.into()
    }

    /* The scale. */

    #[test]
    fn the_scale_follows_the_strongest_model_until_a_score_is_set() {
        let dial = overview(&page(SAVED)).scale.dial.unwrap();
        assert!(dial.follows);
        assert_eq!(dial.shown, number(2300));
        assert_eq!((dial.min, dial.max), (number(1500), number(2300)));
        assert_eq!(
            dial.means(dial.shown),
            (
                "100 means as good as Claude Opus 5.6".into(),
                Some("(score 2300)".into())
            )
        );
        let on: Vec<&str> = dial
            .marks
            .iter()
            .filter(|mark| mark.on)
            .map(|mark| mark.name.as_str())
            .collect();
        assert_eq!(on, ["Claude Opus 5.6"]);
        // Turned off, it stays at the score shown.
        assert_eq!(
            [dial.follow(false), dial.follow(true)].map(|change| body(&change)),
            [
                json!({"kind": "quality_scale", "top_score": 2300}),
                json!({"kind": "quality_scale", "top_score": null})
            ]
        );
        let dial = overview(&page(CHANGED)).scale.dial.unwrap();
        assert!(!dial.follows);
        assert_eq!(
            dial.means(dial.shown),
            ("100 means a score of 2189".into(), None)
        );
        assert_eq!(dial.about, words::SCALE_STAYS);
    }

    #[test]
    fn only_the_pointer_is_drawn_to_a_mark() {
        let dial = overview(&page(SAVED)).scale.dial.unwrap();
        // GPT-6.3 Astra is marked at 2198.
        for (pointed, score) in [
            (2192.4, 2192),
            (2193., 2198),
            (2203., 2198),
            (2204., 2204),
            (1000., 1500),
            (9999., 2300),
        ] {
            assert_eq!(dial.pointed(pointed), number(score), "{pointed}");
        }
        for (step, score) in [
            (Step::Less, 2197),
            (Step::More, 2199),
            (Step::FarLess, 2188),
            (Step::FarMore, 2208),
            (Step::Least, 1500),
            (Step::Most, 2300),
        ] {
            assert_eq!(dial.stepped(number(2198), step), number(score), "{step:?}");
        }
        assert_eq!(dial.stepped(number(2295), Step::FarMore), number(2300));
        assert_eq!(dial.exact(2199.), number(2199));
    }

    #[test]
    fn without_scores_the_scale_says_why_and_shows_nothing_else() {
        let scale = overview(&page(WITHDRAWN)).scale;
        assert_eq!(scale.missing, Some(words::CATALOG_WITHDRAWN));
        assert_eq!((scale.dial, scale.jobs), (None, None));
        // The strongest score is missing, so no number stands for it.
        let page = built(SAVED, |reply| {
            reply["quality_scale"]["strongest_score"] = Value::Null;
        });
        let scale = overview(&page).scale;
        assert_eq!((scale.missing, scale.dial), (None, None));
    }

    /* The jobs. */

    #[test]
    fn no_recent_jobs_stands_only_for_a_served_total_of_none() {
        let recent = |jobs: Value, mix: Value| {
            let page = built(SAVED, |reply| {
                reply["tasks"][MASON]["jobs"] = jobs;
                reply["tasks"][MASON]["mix"] = mix;
            });
            automatic(&page, DELEGATED).recent
        };
        let count = |total: u64| json!({"days": 14, "total": total});
        assert_eq!(recent(count(0), json!([])), Recent::NoJobs);
        // The list of models is withdrawn, but the count is still known.
        assert_eq!(recent(count(0), Value::Null), Recent::NoJobs);
        assert_eq!(recent(Value::Null, Value::Null), Recent::Unknown);
        assert_eq!(recent(count(852), Value::Null), Recent::Unknown);
        let withdrawn = overview(&page(WITHDRAWN));
        assert_eq!(withdrawn.cards[MASON].shows, Shows::Recent(Recent::Unknown));
    }

    #[test]
    fn refused_jobs_read_no_model_beside_others_and_alone() {
        let recent = |mix: Option<Value>, refused: Value| {
            let page = built(SAVED, |reply| {
                let task = &mut reply["tasks"][MASON];
                if let Some(mix) = mix {
                    task["mix"] = mix;
                }
                task["refused"] = refused;
            });
            let recent = automatic(&page, DELEGATED).recent;
            let said: Vec<String> = recent.key().iter().map(|part| part.share()).collect();
            (recent, said)
        };
        let (_, said) = recent(None, json!({"jobs": 5, "percent": 0.6}));
        assert_eq!(
            said,
            [
                "GPT-6.2 Sol (OpenAI) 55%",
                "Claude Opus 5.6 40%",
                "GPT-6.1 Terra 4.5%",
                "No model under 1%"
            ]
        );
        let (all, said) = recent(Some(json!([])), json!({"jobs": 852, "percent": 100.0}));
        assert_eq!(said, ["No model 100%"]);
        assert!(matches!(all, Recent::Jobs { total: 852, .. }), "{all:?}");
        // No refused jobs are not a part of nothing.
        let (_, said) = recent(None, json!({"jobs": 0, "percent": 0.0}));
        assert_eq!(said.len(), 3);
    }

    #[test]
    fn the_scale_shows_the_delegated_works_jobs() {
        let jobs = overview(&page(SAVED)).scale.jobs.unwrap();
        assert_eq!(jobs.title, "Your last 852 delegated jobs would go to");
        assert_eq!(jobs.parts[0].spoken(), "GPT-6.2 Sol (OpenAI) 55%, 470 jobs");
        let page = built(SAVED, |reply| {
            reply["tasks"][MASON]["jobs"]["total"] = json!(0);
        });
        let jobs = overview(&page).scale.jobs.unwrap();
        assert_eq!(
            (jobs.title.as_str(), jobs.parts.len()),
            ("No recent jobs", 0)
        );
    }

    /* The notices and the cards. */

    #[test]
    fn a_notice_offers_its_change_and_the_tasks_page() {
        let notices = overview(&page(SAVED)).notices;
        assert_eq!(notices.len(), 1);
        let notice = &notices[0];
        assert_eq!(
            notice.said.head,
            "40% of delegated jobs depend on one sign-in."
        );
        assert_eq!(
            notice.said.more.as_deref(),
            Some("Only Personal on Anthropic has quota for those jobs.")
        );
        let (said, change) = notice.offer.as_ref().unwrap();
        assert_eq!(said, "Set 100 to 2189");
        assert_eq!(
            serde_json::to_value(change).unwrap(),
            json!({"kind": "quality_scale", "top_score": 2189})
        );
        assert_eq!(
            notice.open,
            Some(("Allow another model", DELEGATED.to_owned()))
        );
        assert!(!notice.stops);
        let page = built(SAVED, |reply| {
            reply["notices"] = json!([
                {"code": "no_model_left", "task": DELEGATED, "from_iq": 75},
                {"code": "catalog_withdrawn"},
                {"code": "no_model_left", "task": "gone.task", "from_iq": 75}
            ]);
        });
        let notices = overview(&page).notices;
        assert_eq!(
            notices[0].said.line(),
            "Delegated work: jobs from difficulty 75 up have no model."
        );
        assert_eq!(
            notices[0].open,
            Some(("Choose models", DELEGATED.to_owned()))
        );
        assert!(notices[0].stops && notices[0].offer.is_none());
        assert_eq!(notices[1].said.line(), words::CATALOG_WITHDRAWN);
        assert_eq!((&notices[1].open, &notices[2].open), (&None, &None));
    }

    #[test]
    fn a_card_shows_how_its_task_gets_a_model() {
        let page = built(SAVED, |reply| {
            reply["tasks"][MASON]["description"] = json!("Coding and other jobs");
        });
        let cards = overview(&page).cards;
        let states: Vec<_> = cards.iter().map(|card| card.state.unwrap()).collect();
        assert_eq!(
            states,
            [
                "You choose",
                "Automatic",
                "Automatic",
                "Automatic",
                "Automatic",
                "Your order"
            ]
        );
        assert_eq!(cards[0].shows, Shows::Chat);
        assert_eq!(cards[1].name, "example.untitled");
        assert_eq!(cards[1].shows, Shows::Recent(Recent::NoJobs));
        assert_eq!(cards[1].description, None);
        assert_eq!(
            cards[MASON].description.as_deref(),
            Some("Coding and other jobs")
        );
        let Shows::Order(entries) = &cards[SUMMARIES].shows else {
            panic!("{:?}", cards[SUMMARIES].shows);
        };
        let entries: Vec<_> = entries
            .iter()
            .map(|entry| (entry.name.as_str(), entry.why))
            .collect();
        assert_eq!(
            entries,
            [
                ("Claude Sonnet 5.5", Some("No sign-in")),
                ("GPT-6.2 Sol (OpenAI)", None),
                ("example/retired-model", Some("Retired"))
            ]
        );
    }

    /* A task's page. */

    #[test]
    fn a_task_that_has_gone_has_no_page() {
        let page = page(SAVED);
        let names = Names::of(&page);
        assert_eq!(TaskPage::of(&page, &names, "gone", Offered::Reading), None);
        assert_eq!(task_page(&page, HEAD).body, Body::Chat);
        assert_eq!(task_page(&page, HEAD).mode, None);
        assert_eq!(task_page(&page, ATHENA).mode, None);
    }

    #[test]
    fn automatic_or_my_order_stands_where_both_are_offered() {
        let mode = task_page(&page(SAVED), DELEGATED).mode.unwrap();
        assert_eq!(words_of(&mode), ["Automatic", "My order"]);
        assert_eq!(chosen(&mode), ["Automatic"]);
        assert_eq!(
            mode.choices
                .iter()
                .map(|choice| body(&choice.change))
                .collect::<Vec<_>>(),
            [
                json!({"kind": "task_choice", "task": DELEGATED, "choice": "automatic"}),
                json!({"kind": "task_choice", "task": DELEGATED, "choice": "order"})
            ]
        );
        let mode = |options: Value, locked: Value| {
            let page = built(SAVED, |reply| {
                reply["tasks"][MASON]["choice"]["options"] = options;
                reply["tasks"][MASON]["choice"]["locked"] = locked;
            });
            task_page(&page, DELEGATED).mode
        };
        assert_eq!(mode(json!(["automatic"]), Value::Null), None);
        let locked = mode(json!([]), json!("set_for_all_computers")).unwrap();
        assert_eq!(locked.locked, Some("Set for all your computers."));
        assert_eq!(locked.value, Some("Automatic"));
    }

    #[test]
    fn a_tasks_lines_are_the_models_routing_may_pick_and_the_fold_holds_the_rest() {
        let models_of = automatic(&page(SAVED), DELEGATED).models;
        assert_eq!(
            models(&models_of.allowed),
            [OPUS, SOL, TERRA, "xai/grok-4.7", "example/new-model"]
        );
        let fold: Vec<_> = models_of
            .fold
            .iter()
            .map(|line| (line.model.as_str(), line.rule.value.unwrap()))
            .collect();
        assert_eq!(
            fold,
            [
                ("openai/gpt-6.3-astra", "Only when named"),
                ("openai-platform/gpt-6.2-sol", "Only when named"),
                ("openai/gpt-6-luna", "Never"),
                ("google/antigravity-claude-sonnet-5-5", "Only when named"),
                ("example/retired-model", "Only when named")
            ]
        );
        assert_eq!(words::show_models(models_of.fold.len()), "Show 5 models");
        let opus = &models_of.allowed[0];
        assert_eq!(opus.plan, "Anthropic");
        assert_eq!(opus.sign_ins.as_deref(), Some("1 of 2 sign-ins ready"));
        assert_eq!(opus.reach, Some(number(100)));
        assert_eq!(opus.gets, [(number(75), number(100))]);
        // Good enough, but it gets nothing: no quota.
        let grok = line(&models_of.allowed, "xai/grok-4.7");
        assert_eq!((grok.reach, grok.gets.len()), (Some(number(42)), 0));
        assert_eq!(grok.sign_ins.as_deref(), Some("0 of 1 sign-in ready"));
        // A model without a score has no reach, not one of zero.
        let new = line(&models_of.allowed, "example/new-model");
        assert_eq!(new.reach, None);
        assert_eq!(new.rule.locked, Some("No quality score yet"));
        // Its plan has no row.
        let google = line(&models_of.fold, "google/antigravity-claude-sonnet-5-5");
        assert_eq!((google.plan.as_str(), &google.sign_ins), ("Google", &None));
        let key = line(&models_of.fold, "openai-platform/gpt-6.2-sol");
        assert_eq!(key.pays, Some("pay per use"));
    }

    #[test]
    fn a_model_with_its_own_rule_can_go_back_to_its_plans() {
        let models = automatic(&page(SAVED), DELEGATED).models;
        let opus = &line(&models.allowed, OPUS).rule;
        assert_eq!(
            words_of(opus),
            ["Automatic", "Only when named", "Never", "Same as Anthropic"]
        );
        assert_eq!(opus.choices[3].about.as_deref(), Some("Only when named"));
        assert_eq!(
            body(&opus.choices[3].change),
            json!({"kind": "rule", "target": {"model": OPUS}, "task": DELEGATED, "state": "inherit"})
        );
        // Sol follows its plan already.
        let sol = &line(&models.allowed, SOL).rule;
        assert_eq!(words_of(sol), ["Automatic", "Only when named", "Never"]);
        assert_eq!(chosen(sol), ["Automatic"]);
    }

    #[test]
    fn a_child_finds_every_model_again_also_when_all_are_never_used() {
        let page = built(SAVED, |reply| {
            with_child(reply);
            for model in reply["models"].as_array_mut().unwrap() {
                model["tasks"][CHILD]["state"] = json!("never");
                model["tasks"][CHILD]["source"] = json!({"from": "own"});
            }
        });
        let parent = task_page(&page, ATHENA);
        assert_eq!(parent.parts.len(), 1);
        assert_eq!(
            (parent.parts[0].task.as_str(), parent.parts[0].name.as_str()),
            (CHILD, "Summary writer")
        );
        let models = automatic(&page, CHILD).models;
        assert!(models.allowed.is_empty());
        assert_eq!(models.fold.len(), page.models.len());
        let sol = &line(&models.fold, SOL).rule;
        assert_eq!((sol.value, sol.locked), (Some("Never"), None));
        assert_eq!(
            sol.choices
                .iter()
                .map(|choice| body(&choice.change))
                .collect::<Vec<_>>(),
            ["automatic", "named", "never", "inherit"].map(|state| json!({
                "kind": "rule", "target": {"model": SOL}, "task": CHILD, "state": state
            }))
        );
    }

    #[test]
    fn the_two_last_choices_send_the_tasks_own_change() {
        let task = automatic(&page(SAVED), DELEGATED);
        let below_bar = task.below_bar.unwrap();
        assert_eq!(
            words_of(&below_bar),
            ["Stop and say why", "Use the closest model"]
        );
        assert_eq!(chosen(&below_bar), ["Stop and say why"]);
        assert_eq!(
            body(&below_bar.choices[1].change),
            json!({"kind": "below_bar", "task": DELEGATED, "action": "best_effort"})
        );
        assert_eq!(
            body(&task.speed.unwrap().choices[1].change),
            json!({"kind": "speed", "task": DELEGATED, "speed": "fast"})
        );
        assert_eq!(
            automatic(&page(SAVED), DELEGATED).speed.unwrap().apart,
            None
        );
        // A speed set for a plan or a model goes before the task's.
        let page = built(SAVED, |reply| {
            reply["tasks"][MASON]["speed"]["exceptions"] = json!([
                {"target": {"plan": "openai"}, "value": "fast"},
                {"target": {"plan": "xai"}, "value": "fast"},
                {"target": {"model": "openai/gpt-6.2-sol"}, "value": "ultrafast"},
                {"target": {"model": "openai/gpt-6.2-sol"}, "value": "a_later_one"},
                {"target": {"region": "eu"}, "value": "fast"},
            ]);
        });
        let apart = automatic(&page, DELEGATED).speed.unwrap().apart.unwrap();
        let names = Names::of(&page);
        assert_eq!(
            apart,
            format!(
                "For {} and {} it\u{2019}s Fast. For {} it\u{2019}s Ultrafast.",
                names.plan("openai"),
                names.plan("xai"),
                names.model("openai/gpt-6.2-sol")
            )
        );
        let page = built(SAVED, |reply| {
            let task = &mut reply["tasks"][MASON];
            task["below_bar"] = Value::Null;
            task["speed"]["locked"] = json!("no_choice");
            task["speed"]["options"] = json!(["standard", "later"]);
        });
        let task = automatic(&page, DELEGATED);
        assert_eq!(task.below_bar, None);
        let speed = task.speed.unwrap();
        assert_eq!(speed.locked, Some("Only one value works here."));
        assert_eq!(words_of(&speed), ["Standard"]);
    }

    /* The bars. */

    fn with_demand(demand: Value) -> Automatic {
        let page = built(SAVED, |reply| {
            reply["tasks"][MASON]["demand"] = demand;
            reply["tasks"][MASON]["typical_eq"] = json!(20);
        });
        automatic(&page, DELEGATED)
    }

    #[test]
    fn each_step_of_difficulty_has_a_bar() {
        let task = with_demand(json!([
            {"from_iq": 75, "to_iq": 79, "jobs": 33, "model": SOL},
            {"from_iq": 75, "to_iq": 79, "jobs": 12, "model": OPUS},
            {"from_iq": 90, "to_iq": 94, "jobs": 4, "model": null},
            {"from_iq": 95, "to_iq": 100, "jobs": 1, "model": OPUS}
        ]));
        assert!(task.tries);
        assert_eq!(task.bars.len(), 20);
        let limits: Vec<_> = task.bars.iter().map(|bar| (bar.from, bar.to)).collect();
        assert_eq!(
            (limits[0], limits[18], limits[19]),
            ((0, 4), (90, 94), (95, 100))
        );
        let two = &task.bars[15];
        assert_eq!(
            two.parts,
            [(Some(SOL.to_owned()), 33), (Some(OPUS.to_owned()), 12)]
        );
        assert_eq!(two.height(), 45);
        assert_eq!(
            two.spoken,
            "Difficulty 75 to 79: GPT-6.2 Sol (OpenAI) 33 jobs, Claude Opus 5.6 12 jobs"
        );
        // A step without jobs isn't served.
        assert_eq!((task.bars[16].from, task.bars[16].parts.len()), (80, 0));
        assert_eq!(task.bars[16].spoken, "Difficulty 80 to 84: no jobs");
        assert_eq!(task.bars[18].parts, [(None, 4)]);
        assert_eq!(task.bars[18].spoken, "Difficulty 90 to 94: No model 4 jobs");
        assert_eq!(
            task.bars[19].spoken,
            "Difficulty 95 to 100: Claude Opus 5.6 1 job"
        );
        assert_eq!(
            task.about,
            "Routing takes the cheapest model that is good enough and has quota. Bars show your \
             last 852 delegated jobs."
        );
    }

    #[test]
    fn without_demand_there_are_no_bars_and_without_typical_eq_no_job_to_try() {
        let saved = automatic(&page(SAVED), DELEGATED);
        assert!(saved.bars.is_empty() && !saved.tries);
        assert_eq!(
            saved.about,
            "Routing takes the cheapest model that is good enough and has quota."
        );
        for demand in [Value::Null, json!([])] {
            assert!(with_demand(demand).bars.is_empty());
        }
        // A row between two steps would stand at the wrong difficulty.
        let odd = json!([{"from_iq": 72, "to_iq": 76, "jobs": 3, "model": SOL}]);
        assert!(with_demand(odd).bars.is_empty());
    }

    /* The order. */

    const SONNET_HIGH: &str = "google/antigravity-claude-sonnet-5-5:high";
    const SOL_HIGH: &str = "openai/gpt-6.2-sol:high";
    const RETIRED_HIGH: &str = "example/retired-model:high";

    /// The models and levels routing offers for the chat summaries' order: Sol
    /// and Terra, which can also run at their default level, and Grok, which
    /// has named levels only.
    fn choices() -> Choices {
        serde_json::from_value(json!({"models": [
            {"provider": "openai", "model": "gpt-6.2-sol", "billing": "subscription", "choices": [
                {"value": "openai/gpt-6.2-sol"},
                {"value": SOL_HIGH, "variant": "high"}
            ]},
            {"provider": "openai", "model": "gpt-6.1-terra", "billing": "per_token", "choices": [
                {"value": "openai/gpt-6.1-terra:low", "variant": "low"},
                {"value": TERRA}
            ]},
            {"provider": "xai", "model": "grok-4.7", "billing": "subscription", "choices": [
                {"value": "xai/grok-4.7:low", "variant": "low"},
                {"value": "xai/grok-4.7:high", "variant": "high"}
            ]}
        ]}))
        .unwrap()
    }

    fn order(page: &Page, offered: Offered) -> Order {
        match TaskPage::of(page, &Names::of(page), SUMMARY, offered)
            .unwrap()
            .body
        {
            Body::Order(order) => order,
            body => panic!("{body:?}"),
        }
    }

    fn sent(order: &[&str]) -> Value {
        json!({"kind": "task_order", "task": SUMMARY, "order": order})
    }

    #[test]
    fn an_order_moves_and_loses_entries_with_the_served_texts_alone() {
        let page = page(SAVED);
        let order = order(&page, Offered::Reading);
        assert_eq!(
            body(&order.moved(1, 0).unwrap()),
            sent(&[SOL_HIGH, SONNET_HIGH, RETIRED_HIGH])
        );
        assert_eq!(
            body(&order.moved(0, 2).unwrap()),
            sent(&[SOL_HIGH, RETIRED_HIGH, SONNET_HIGH])
        );
        assert_eq!(
            body(&order.removed(2).unwrap()),
            sent(&[SONNET_HIGH, SOL_HIGH])
        );
        assert_eq!((order.moved(0, 0), order.moved(0, 3)), (None, None));
        assert_eq!(order.removed(3), None);
    }

    #[test]
    fn an_order_offers_the_levels_and_models_routing_lists() {
        let page = page(SAVED);
        let choices = choices();
        let order = order(&page, Offered::Read(&choices));
        let levels: Vec<Vec<&str>> = order
            .entries
            .iter()
            .map(|entry| entry.levels.iter().map(|l| l.words.as_str()).collect())
            .collect();
        // The entries that aren't among the choices keep the served level.
        assert_eq!(levels, [vec![], vec!["Default", "High thinking"], vec![]]);
        assert_eq!(order.entries[0].level, "High thinking");
        let sol = &order.entries[1];
        assert_eq!(order.leveled(1, &sol.levels[1]), None, "it has that level");
        assert_eq!(
            body(&order.leveled(1, &sol.levels[0]).unwrap()),
            sent(&[SONNET_HIGH, SOL, RETIRED_HIGH])
        );
        assert_eq!(order.leveled(0, &sol.levels[0]), None);
        assert!(order.add.is_on());
        assert_eq!(order.add.note, None);
        let choices = order.add.choices().models;
        let [terra, grok] = &choices[..] else {
            panic!("{choices:?}")
        };
        assert_eq!(
            (terra.model.as_str(), terra.billing),
            ("gpt-6.1-terra", head_model::Billing::PayPerToken)
        );
        // Terra runs as it is. Grok needs an effort, so the picker starts on one.
        assert_eq!((&terra.default_variant, terra.variants.len()), (&None, 1));
        assert_eq!(grok.variants, ["low", "high"]);
        assert_eq!(grok.default_variant.as_deref(), Some("low"));
        let pick = |choice: &head_model::Choice, effort: Option<&str>| Selection {
            variant: effort.map(str::to_owned),
            ..Selection::plain(&choice.provider, &choice.model)
        };
        assert_eq!(
            body(&order.added(&pick(terra, None)).unwrap()),
            sent(&[SONNET_HIGH, SOL_HIGH, RETIRED_HIGH, TERRA])
        );
        assert_eq!(
            body(&order.added(&pick(grok, Some("high"))).unwrap()),
            sent(&[SONNET_HIGH, SOL_HIGH, RETIRED_HIGH, "xai/grok-4.7:high"])
        );
        // An effort or a model that isn't offered adds nothing.
        assert_eq!(order.added(&pick(grok, None)), None);
        assert_eq!(order.added(&pick(terra, Some("max"))), None);
        assert_eq!(
            order.added(&Selection::plain("openai", "gpt-6.2-sol")),
            None
        );
    }

    #[test]
    fn a_level_another_entry_has_isnt_offered_twice() {
        let page = built(SAVED, |reply| {
            let entries = &mut reply["tasks"][SUMMARIES]["order"]["entries"];
            entries[0] = json!({"value": SOL, "model": SOL, "variant": null, "state": "ready"});
        });
        let choices = choices();
        let order = order(&page, Offered::Read(&choices));
        for entry in &order.entries[..2] {
            assert_eq!(entry.levels.len(), 1);
            assert!(entry.levels[0].chosen);
        }
    }

    #[test]
    fn without_the_choices_an_order_can_still_be_moved() {
        let page = page(SAVED);
        for (offered, note, again) in [
            (Offered::Reading, "Reading the models…", false),
            (Offered::Failed, "Couldn’t read the models.", true),
        ] {
            let order = order(&page, offered);
            assert_eq!((order.add.note, order.add.again), (Some(note), again));
            assert!(!order.add.is_on());
            assert!(order.entries.iter().all(|entry| entry.levels.is_empty()));
            assert!(order.moved(0, 1).is_some() && order.removed(0).is_some());
        }
        let nothing_left = Choices { models: Vec::new() };
        let order = order(&page, Offered::Read(&nothing_left));
        assert_eq!((order.add.is_on(), order.add.note), (false, None));
    }

    #[test]
    fn a_locked_order_sends_nothing() {
        let page = built(SAVED, |reply| {
            reply["tasks"][SUMMARIES]["order"]["locked"] = json!("set_for_all_computers");
        });
        let choices = choices();
        let order = order(&page, Offered::Read(&choices));
        assert_eq!(order.locked, Some("Set for all your computers."));
        let choice = &order.add.models[0].choice;
        let pick = Selection::plain(&choice.provider, &choice.model);
        assert_eq!(
            [order.moved(0, 1), order.removed(0), order.added(&pick)],
            [None, None, None]
        );
    }

    /* The panel. */

    #[test]
    fn a_panel_shows_its_seats_and_changes_their_number_within_the_limits() {
        let page = built(SAVED, |reply| {
            reply["tasks"][RESEARCH]["panels"][0]["wanted"]["value"] = json!(4);
        });
        let Body::Panel(panel) = task_page(&page, ATHENA).body else {
            panic!()
        };
        let groups = panel.groups.unwrap();
        let audit = &groups[0];
        assert_eq!((audit.name.as_str(), audit.wanted), ("Audit", 4));
        assert_eq!(audit.taken[0].name, "Claude Opus 5.6");
        assert_eq!(audit.taken[0].level, "Extra high thinking");
        assert_eq!(audit.empty, 2);
        assert_eq!(
            audit.why_empty,
            Some("No other maker has an allowed model that is good enough and has quota.")
        );
        assert_eq!(
            body(&audit.wants(8).unwrap()),
            json!({"kind": "panel_seats", "task": ATHENA, "class": "audit", "wanted": 8})
        );
        assert_eq!(
            [audit.wants(0), audit.wants(9), audit.wants(4)],
            [None, None, None]
        );
        assert_eq!(
            models(&panel.models.allowed)[..2],
            [OPUS, "openai/gpt-6.3-astra"]
        );
        assert_eq!(line(&panel.models.fold, SOL).rule.value, Some("Never"));
        let page = built(SAVED, |reply| {
            let wanted = &mut reply["tasks"][RESEARCH]["panels"][0]["wanted"];
            wanted["locked"] = json!("set_for_all_computers");
        });
        let locked = &seats(&Names::of(&page), &page.tasks[RESEARCH])[0];
        assert_eq!(locked.wants(2), None);
    }

    #[test]
    fn a_withdrawn_list_leaves_every_seat_empty_and_says_why() {
        let page = page(WITHDRAWN);
        let audit = &seats(&Names::of(&page), &page.tasks[RESEARCH])[0];
        assert_eq!((audit.taken.len(), audit.empty), (0, 3));
        assert_eq!(audit.why_empty, Some(words::CATALOG_WITHDRAWN));
        // Without its panels a task shows none, and doesn't guess any.
        let page = built(SAVED, |reply| {
            row(reply, "tasks", ATHENA)["panels"] = Value::Null;
        });
        let Body::Panel(panel) = task_page(&page, ATHENA).body else {
            panic!()
        };
        assert_eq!(panel.groups, None);
    }
}
