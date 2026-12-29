//! What the Models tab shows: every plan and its models against every
//! top-level task, and what a press on one of those cells offers. The rules
//! a task's own page offers for its models are the same ones, and every tab
//! takes its models' colours from here.

use std::collections::{BTreeSet, HashMap};

use super::tasks::{Choice, Control, is_chat, places};
use super::words::{self, Names};
use crate::wire::routing_page::{
    Cell, CellState, Change, Map, Model, Number, Page, Plan, Range, RuleState, Share, SourceKind,
    Target, Task,
};

/* -------------------------------------------------------------- the colours */

/// How many colours a model can have at full strength. The same ones come
/// again paler.
pub const HUES: usize = 6;

/// The colour of a model, wherever the page draws it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Colour {
    /// One of the palette's hues, counted from 0.
    Hue(usize),
    /// The same hue, paler.
    Pale(usize),
    /// For a model past the last colour, and one the page doesn't list.
    Grey,
}

/// The colours given so far. They are given in the order models first
/// appear where they do work: in a mix, a range, a seat, an order or the
/// simulation's map. One lasts as long as the page is open, so it is kept
/// between replies and only added to.
#[derive(Clone, Debug, Default)]
pub struct Colours {
    given: HashMap<String, usize>,
}

impl Colours {
    /// Gives a colour to every model that first appears in this reply. The
    /// tasks come in the order served, each followed by its parts, and then
    /// what the draft changes.
    pub fn read(&mut self, page: &Page) {
        let listed: BTreeSet<&str> = page.models.iter().map(|model| model.id.as_str()).collect();
        let mix = |mix: &Option<Vec<Share>>| -> Vec<String> {
            let mix = mix.iter().flatten();
            mix.map(|share| share.model.clone()).collect()
        };
        let ranges = |ranges: &Option<Vec<Range>>| -> Vec<String> {
            let ranges = ranges.iter().flatten();
            ranges.filter_map(|range| range.model.clone()).collect()
        };
        let mut seen = Vec::new();
        for task in words::every_task(page) {
            seen.extend(mix(&task.mix));
            seen.extend(ranges(&task.ranges));
            let panels = task.panels.iter().flatten();
            seen.extend(
                panels
                    .flat_map(|panel| &panel.seats)
                    .map(|seat| seat.model.clone()),
            );
            let entries = task.order.iter().flat_map(|order| &order.entries);
            seen.extend(entries.map(|entry| entry.model.clone()));
        }
        if let Some(changes) = &page.changes {
            for side in changes
                .tasks
                .iter()
                .flat_map(|task| [&task.before, &task.after])
            {
                seen.extend(mix(&side.mix));
                seen.extend(ranges(&side.ranges));
            }
            for panel in &changes.panels {
                seen.extend(panel.before.iter().chain(&panel.after).cloned());
            }
        }
        self.give(seen.iter().filter(|id| listed.contains(id.as_str())));
    }

    /// The same for a simulation's map, drawn beside `page`.
    pub fn read_map(&mut self, page: &Page, map: &Map) {
        let listed = |id: &&String| page.models.iter().any(|model| model.id == **id);
        self.give(map.models().iter().filter(listed));
    }

    fn give<'a>(&mut self, models: impl Iterator<Item = &'a String>) {
        for model in models {
            let next = self.given.len();
            if next < 2 * HUES && !self.given.contains_key(model) {
                self.given.insert(model.clone(), next);
            }
        }
    }

    pub fn of(&self, model: &str) -> Colour {
        match self.given.get(model) {
            Some(&at) if at < HUES => Colour::Hue(at),
            Some(&at) => Colour::Pale(at - HUES),
            None => Colour::Grey,
        }
    }
}

/* ---------------------------------------------------------------- the rules */

/// The models by score, the strongest first, and those without a score
/// after them by name.
pub fn by_score<'a>(models: impl IntoIterator<Item = &'a Model>) -> Vec<&'a Model> {
    let mut models: Vec<&Model> = models.into_iter().collect();
    let name = |model: &'a Model| {
        let name = model.name.as_deref().unwrap_or(&model.id);
        (name.to_lowercase(), &model.id)
    };
    let score = |model: &Model| model.scores.map(|scores| scores.iq.get());
    models.sort_by(|a, b| {
        match (score(a), score(b)) {
            (Some(a), Some(b)) => b.total_cmp(&a),
            (a, b) => b.is_some().cmp(&a.is_some()),
        }
        .then_with(|| name(a).cmp(&name(b)))
    });
    models
}

/// Why a rule can't be changed here, or can't make the model run.
pub fn held(cell: &Cell) -> Option<&'static str> {
    let locked = cell.locked.as_ref().map(words::locked);
    locked.or_else(|| cell.fixed.as_ref().map(words::unavailable))
}

/// What one task may do with one model. None where routing gives no rule
/// for the two.
pub fn model_rule(names: &Names, model: &Model, task: &Task) -> Option<Control> {
    let cell = model.tasks.get(&task.id)?;
    let own = cell.source.from == SourceKind::Own;
    let same = own.then(|| Choice {
        words: words::same_as(&names.plan(&model.plan)),
        about: names
            .plan_row(&model.plan)
            .and_then(|plan| plan.tasks.get(&task.id))
            .and_then(|cell| words::rule(&cell.state, is_chat(task)))
            .map(|(rule, _)| rule.to_owned()),
        chosen: false,
        change: rule_change(Target::Model(model.id.clone()), task, RuleState::Inherit),
    });
    let mut rule = rule(cell, Target::Model(model.id.clone()), task);
    rule.choices.extend(same);
    Some(rule)
}

/// What one task may do with a plan's models that have no rule of their
/// own.
pub fn plan_rule(plan: &Plan, task: &Task) -> Option<Control> {
    let cell = plan.tasks.get(&task.id)?;
    Some(rule(cell, Target::Plan(plan.id.clone()), task))
}

fn rule(cell: &Cell, target: Target, task: &Task) -> Control {
    let chat = is_chat(task);
    // The chats' list only shows a model or hides it. A model is shown by
    // the rule that lets a person name it.
    let offered: &[(CellState, RuleState)] = if chat {
        &[
            (CellState::Named, RuleState::Named),
            (CellState::Never, RuleState::Never),
        ]
    } else {
        &[
            (CellState::Automatic, RuleState::Automatic),
            (CellState::Named, RuleState::Named),
            (CellState::Never, RuleState::Never),
        ]
    };
    let now = words::rule(&cell.state, chat).map(|(rule, _)| rule);
    Control {
        locked: held(cell),
        value: now,
        apart: None,
        choices: offered
            .iter()
            .filter_map(|(state, sent)| {
                let (rule, about) = words::rule(state, chat)?;
                Some(Choice {
                    words: rule.to_owned(),
                    about: Some(about.to_owned()),
                    chosen: now == Some(rule),
                    change: rule_change(target.clone(), task, *sent),
                })
            })
            .collect(),
    }
}

fn rule_change(target: Target, task: &Task, state: RuleState) -> Change {
    Change::Rule {
        target,
        task: task.id.clone(),
        state,
    }
}

/* ---------------------------------------------------------------- the table */

/// A plan with more models than this shows only those that stand out.
const MODELS_SHOWN: usize = 12;

/// The table: its columns, and its rows one under the other. Only which
/// rows there are is worked out here. What a row says is worked out when it
/// is asked for, since hundreds of them can be out of sight.
pub struct Table<'a> {
    names: &'a Names<'a>,
    columns: Vec<Column<'a>>,
    rows: Vec<RowAt<'a>>,
}

/// A top-level task, and the place each model has in its order while it
/// follows one.
struct Column<'a> {
    task: &'a Task,
    places: HashMap<&'a str, usize>,
}

enum RowAt<'a> {
    Plan(&'a Plan),
    OtherModels,
    Model {
        model: &'a Model,
        in_plan: bool,
    },
    Fold {
        plan: &'a Plan,
        hidden: usize,
        open: bool,
    },
}

/// One row of the table.
#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    /// A plan, whose cells set the rule its models follow.
    Plan {
        plan: String,
        name: String,
        about: String,
        cells: Vec<Option<CellView>>,
    },
    /// The title over the models whose plan has no row of its own. It has
    /// no cells: there is no plan to set a rule for.
    OtherModels,
    Model {
        model: String,
        name: String,
        /// None without a score, which is not a score of zero.
        score: Option<Number>,
        cells: Vec<Option<CellView>>,
    },
    /// The button that shows the rest of a plan's models, or hides them.
    Fold {
        plan: String,
        words: String,
        open: bool,
    },
}

/// One cell: how one task uses one model, or a plan's models. None in a row
/// where routing gives no rule for the two.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellView {
    pub task: String,
    pub shape: Shape,
    /// Whether the rule was set for exactly this row, which an outline shows.
    pub own: bool,
    /// Why the cell can't be changed, or can't make the model run.
    pub why: Option<&'static str>,
    pub press: Press,
    pub spoken: String,
}

/// What a cell looks like. Each is a shape of its own, so that no cell is
/// told from another by colour alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Automatic,
    Named,
    Never,
    /// The model's place in the task's order, counted from 1.
    Place(usize),
    /// A rule this app doesn't know.
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// Opens the [`Menu`] of the rules.
    Menu,
    /// Opens the task's own page, where its order is. Sends nothing.
    OpenTask,
    /// Nothing. [`CellView::why`] says why.
    None,
}

/// The rules a press on a cell offers, under the names of what it sets.
#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    pub title: String,
    pub task: String,
    pub rule: Control,
}

impl<'a> Table<'a> {
    /// The table for a search, with the plans in `opened` showing all their
    /// models. A search shows every model it finds.
    pub fn of(
        page: &'a Page,
        names: &'a Names<'a>,
        search: &str,
        opened: &BTreeSet<String>,
    ) -> Self {
        let columns: Vec<Column> = page.tasks.iter().map(Column::of).collect();
        let search = search.trim().to_lowercase();
        let finds = |said: &str| said.to_lowercase().contains(&search);
        let finds_plan = |plan: &str| finds(&names.plan(plan)) || finds(plan);
        let finds_model = |model: &&Model| {
            finds(&names.model_in_plan(&model.id)) || finds(&model.id) || finds_plan(&model.plan)
        };
        let mut rows = Vec::new();
        for plan in &page.plans {
            let models = by_score(page.models.iter().filter(|model| model.plan == plan.id));
            let whole_plan = finds_plan(&plan.id);
            let found: Vec<&Model> = models
                .into_iter()
                .filter(|model| whole_plan || finds_model(model))
                .collect();
            if !whole_plan && found.is_empty() {
                continue;
            }
            rows.push(RowAt::Plan(plan));
            let open = opened.contains(&plan.id);
            let folds = search.is_empty() && found.len() > MODELS_SHOWN;
            let mut hidden = 0;
            for model in found {
                if folds && !stands_out(&columns, model) {
                    hidden += 1;
                    if !open {
                        continue;
                    }
                }
                rows.push(RowAt::Model {
                    model,
                    in_plan: true,
                });
            }
            if hidden > 0 {
                rows.push(RowAt::Fold { plan, hidden, open });
            }
        }
        let others = page.models.iter().filter(|model| {
            names.plan_row(&model.plan).is_none()
                && (finds(words::OTHER_MODELS) || finds_model(model))
        });
        let others = by_score(others);
        if !others.is_empty() {
            rows.push(RowAt::OtherModels);
            rows.extend(others.into_iter().map(|model| RowAt::Model {
                model,
                in_plan: false,
            }));
        }
        Self {
            names,
            columns,
            rows,
        }
    }

    /// The tasks over the columns, by id and name.
    pub fn columns(&self) -> Vec<(String, String)> {
        let tasks = self.columns.iter().map(|column| &column.task.id);
        tasks.map(|id| (id.clone(), self.names.task(id))).collect()
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Whether the search finds nothing.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn row(&self, at: usize) -> Option<Row> {
        Some(match self.rows.get(at)? {
            RowAt::Plan(plan) => {
                let name = self.names.plan(&plan.id);
                let spoken = words::all_models_of(&name);
                Row::Plan {
                    plan: plan.id.clone(),
                    about: words::plan_about(plan),
                    cells: self.cells(&spoken, false, |column| {
                        plan.tasks.get(&column.task.id).map(|cell| (cell, None))
                    }),
                    name,
                }
            }
            RowAt::OtherModels => Row::OtherModels,
            RowAt::Model { model, in_plan } => Row::Model {
                model: model.id.clone(),
                name: if *in_plan {
                    self.names.model_in_plan(&model.id)
                } else {
                    self.names.model(&model.id)
                },
                score: model.scores.map(|scores| scores.iq),
                // A cell is heard without the plan's row over it.
                cells: self.cells(&self.names.model(&model.id), true, |column| {
                    let place = column.places.get(model.id.as_str()).copied();
                    model.tasks.get(&column.task.id).map(|cell| (cell, place))
                }),
            },
            RowAt::Fold { plan, hidden, open } => Row::Fold {
                plan: plan.id.clone(),
                words: if *open {
                    words::HIDE.to_owned()
                } else {
                    words::show_models(*hidden)
                },
                open: *open,
            },
        })
    }

    fn cells<'c>(
        &'c self,
        row: &str,
        in_plan: bool,
        cell: impl Fn(&'c Column<'a>) -> Option<(&'c Cell, Option<usize>)>,
    ) -> Vec<Option<CellView>> {
        let view = |column: &'c Column<'a>| {
            let (cell, place) = cell(column)?;
            Some(self.cell(row, in_plan, column.task, cell, place))
        };
        self.columns.iter().map(view).collect()
    }

    /// `in_plan` is whether the row is a model, whose own rule differs from
    /// its plan's. A plan's own rule differs from nothing above it here.
    fn cell(
        &self,
        row: &str,
        in_plan: bool,
        task: &Task,
        cell: &Cell,
        place: Option<usize>,
    ) -> CellView {
        let why = held(cell);
        let own = cell.source.from == SourceKind::Own;
        let (shape, state) = match (place, words::rule(&cell.state, is_chat(task))) {
            (Some(place), _) => (Shape::Place(place), words::place_in_order(place)),
            (None, Some((rule, _))) => (Shape::of(&cell.state, is_chat(task)), rule.to_owned()),
            (None, None) => (Shape::Unknown, words::NOT_KNOWN.to_owned()),
        };
        let press = match (place, why) {
            (Some(_), _) => Press::OpenTask,
            (None, Some(_)) => Press::None,
            (None, None) => Press::Menu,
        };
        CellView {
            task: task.id.clone(),
            shape,
            own,
            why,
            press,
            spoken: words::cell_spoken(
                row,
                &self.names.task(&task.id),
                &state,
                own && in_plan,
                why,
            ),
        }
    }

    /// What a press on the cell of `target` and the task `task` opens now.
    /// None when it has gone, is locked, or opens the task instead.
    pub fn menu(&self, target: &Target, task: &str) -> Option<Menu> {
        let column = self.columns.iter().find(|column| column.task.id == task)?;
        let (title, rule) = match target {
            Target::Plan(id) => {
                let plan = self.names.plan_row(id)?;
                let title = words::all_models_of(&self.names.plan(id));
                (title, plan_rule(plan, column.task)?)
            }
            Target::Model(id) => {
                if column.places.contains_key(id.as_str()) {
                    return None;
                }
                let model = self.names.model_row(id)?;
                let rule = model_rule(self.names, model, column.task)?;
                (self.names.model(id), rule)
            }
        };
        rule.locked.is_none().then(|| Menu {
            title,
            task: self.names.task(task),
            rule,
        })
    }
}

impl<'a> Column<'a> {
    fn of(task: &'a Task) -> Self {
        Self {
            task,
            places: places(task),
        }
    }
}

impl Shape {
    fn of(state: &CellState, chat: bool) -> Self {
        match state {
            CellState::Named if chat => Self::Automatic,
            CellState::Automatic => Self::Automatic,
            CellState::Named => Self::Named,
            CellState::Never => Self::Never,
            CellState::Unknown(_) => Self::Unknown,
        }
    }
}

/// Whether a column shows something about the model that its plan's row
/// doesn't: a rule of its own, or a place in an order.
fn stands_out(columns: &[Column], model: &Model) -> bool {
    columns.iter().any(|column| {
        let cell = model.tasks.get(&column.task.id);
        cell.is_some_and(|cell| cell.source.from == SourceKind::Own)
            || column.places.contains_key(model.id.as_str())
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::super::words::samples::{
        CHANGED, CHILD, MASON, RESEARCH, SAVED, SUMMARIES, WITHDRAWN, built, page, row, with_child,
    };
    use super::*;
    use crate::wire::routing_page::simulation_reply;

    const OPUS: &str = "anthropic/claude-opus-5-6";
    const SOL: &str = "openai/gpt-6.2-sol";
    const TERRA: &str = "openai/gpt-6.1-terra";
    const LUNA: &str = "openai/gpt-6-luna";
    const ASTRA: &str = "openai/gpt-6.3-astra";
    const GROK: &str = "xai/grok-4.7";
    const SONNET: &str = "google/antigravity-claude-sonnet-5-5";
    const RETIRED: &str = "example/retired-model";
    const DELEGATED: &str = "prefrontal.mason";
    const SUMMARY: &str = "magic-context.summary";

    /* The table. */

    /// The rows of the table, one line each: a plan's name, a model's name
    /// after two spaces, or a button's words.
    fn lines(page: &Page, search: &str, opened: &[&str]) -> Vec<String> {
        let names = Names::of(page);
        let opened = opened.iter().map(|plan| (*plan).to_owned()).collect();
        let table = Table::of(page, &names, search, &opened);
        (0..table.len())
            .map(|at| match table.row(at).unwrap() {
                Row::Plan { name, .. } => name,
                Row::OtherModels => words::OTHER_MODELS.to_owned(),
                Row::Model { name, .. } => format!("  {name}"),
                Row::Fold { words, .. } => format!("[{words}]"),
            })
            .collect()
    }

    fn with_table<T>(page: &Page, read: impl FnOnce(&Table) -> T) -> T {
        let names = Names::of(page);
        read(&Table::of(page, &names, "", &BTreeSet::new()))
    }

    /// The cells of one model's or one plan's row, by the id of the row.
    fn cells(page: &Page, id: &str) -> Vec<Option<CellView>> {
        with_table(page, |table| {
            (0..table.len())
                .find_map(|at| match table.row(at).unwrap() {
                    Row::Plan { plan, cells, .. } if plan == id => Some(cells),
                    Row::Model { model, cells, .. } if model == id => Some(cells),
                    _ => None,
                })
                .unwrap()
        })
    }

    fn cell(page: &Page, id: &str, column: usize) -> CellView {
        cells(page, id)[column].clone().unwrap()
    }

    #[test]
    fn a_plans_models_stand_under_it_by_score_and_the_rest_come_last() {
        assert_eq!(
            lines(&page(SAVED), "", &[]),
            [
                "Anthropic",
                "  Claude Opus 5.6",
                "OpenAI",
                "  GPT-6.3 Astra",
                "  GPT-6.2 Sol",
                "  GPT-6.1 Terra",
                "  GPT-6 Luna",
                "  New Model",
                "xAI",
                "  Grok 4.7",
                "OpenAI Platform",
                "  GPT-6.2 Sol",
                "Other models",
                "  Claude Sonnet 5.5",
                "  example/retired-model"
            ]
        );
    }

    #[test]
    fn models_without_a_score_follow_by_name() {
        let page = built(SAVED, |reply| {
            row(reply, "models", ASTRA)["scores"] = Value::Null;
            row(reply, "models", TERRA)["scores"] = Value::Null;
            row(reply, "models", TERRA)["name"] = json!("an early name");
        });
        assert_eq!(
            lines(&page, "", &[])[2..8],
            [
                "OpenAI",
                "  GPT-6.2 Sol",
                "  GPT-6 Luna",
                "  an early name",
                "  GPT-6.3 Astra",
                "  New Model"
            ]
        );
        // A withdrawn list serves no score at all.
        let withdrawn = lines(&self::page(WITHDRAWN), "", &[]);
        assert_eq!(withdrawn.len(), 15);
        with_table(&self::page(WITHDRAWN), |table| {
            let Some(Row::Model { score, .. }) = table.row(1) else {
                panic!()
            };
            assert_eq!(score, None);
        });
    }

    #[test]
    fn a_model_of_a_plan_without_a_row_goes_by_its_full_name() {
        let page = built(SAVED, |reply| {
            row(reply, "models", SONNET)["name"] = json!("GPT-6.2 Sol");
        });
        assert_eq!(
            lines(&page, "", &[])[13..],
            ["  example/retired-model", "  GPT-6.2 Sol (Google)"]
        );
        with_table(&page, |table| {
            assert_eq!(table.row(12), Some(Row::OtherModels))
        });
    }

    #[test]
    fn every_top_level_task_has_a_column_and_a_child_none() {
        let page = built(SAVED, with_child);
        with_table(&page, |table| {
            let columns = table.columns();
            assert_eq!(columns.len(), page.tasks.len());
            assert_eq!(columns[MASON], (DELEGATED.into(), "Delegated work".into()));
            assert!(columns.iter().all(|(task, _)| task != CHILD));
        });
        assert_eq!(cells(&page, SOL).len(), page.tasks.len());
    }

    #[test]
    fn a_cell_shows_its_rule_by_shape_and_its_own_rule_by_an_outline() {
        let page = page(SAVED);
        let opus = cell(&page, OPUS, MASON);
        assert_eq!((opus.shape, opus.own), (Shape::Automatic, true));
        assert_eq!(opus.press, Press::Menu);
        assert_eq!(
            opus.spoken,
            "Claude Opus 5.6, Delegated work: Automatic, differs from its plan"
        );
        let luna = cell(&page, LUNA, MASON);
        assert_eq!((luna.shape, luna.own), (Shape::Never, true));
        let sol = cell(&page, SOL, MASON);
        assert_eq!((sol.shape, sol.own), (Shape::Automatic, false));
        assert_eq!(
            sol.spoken,
            "GPT-6.2 Sol (OpenAI), Delegated work: Automatic"
        );
        let plan = cell(&page, "anthropic", 3);
        assert_eq!((plan.shape, plan.own), (Shape::Never, true));
        assert_eq!(plan.spoken, "Anthropic, all models, Quick lookups: Never");
        // A rule this app doesn't know, and one routing doesn't give.
        let page = built(SAVED, |reply| {
            row(reply, "models", SOL)["tasks"][DELEGATED]["state"] = json!("later");
            let cells = row(reply, "models", TERRA)["tasks"]
                .as_object_mut()
                .unwrap();
            cells.remove(DELEGATED);
        });
        let unknown = cell(&page, SOL, MASON);
        assert_eq!(unknown.shape, Shape::Unknown);
        assert_eq!(
            unknown.spoken,
            "GPT-6.2 Sol (OpenAI), Delegated work: Not known"
        );
        assert_eq!(cells(&page, TERRA)[MASON], None);
    }

    #[test]
    fn the_chats_only_list_a_model_or_hide_it() {
        let mut shapes = Vec::new();
        for state in ["automatic", "named", "never"] {
            let page = built(SAVED, |reply| {
                row(reply, "models", TERRA)["tasks"]["head"]["state"] = json!(state);
            });
            let shown = cell(&page, TERRA, 0);
            shapes.push((shown.shape, shown.spoken));
        }
        assert_eq!(
            shapes,
            [
                (
                    Shape::Automatic,
                    "GPT-6.1 Terra, Fonso chats: In the list".into()
                ),
                (
                    Shape::Automatic,
                    "GPT-6.1 Terra, Fonso chats: In the list".into()
                ),
                (Shape::Never, "GPT-6.1 Terra, Fonso chats: Hidden".into())
            ]
        );
        let page = page(SAVED);
        let menu = with_table(&page, |table| {
            table.menu(&Target::Model(TERRA.into()), "head").unwrap()
        });
        assert_eq!(
            (menu.title.as_str(), menu.task.as_str()),
            ("GPT-6.1 Terra", "Fonso chats")
        );
        let choices: Vec<_> = menu
            .rule
            .choices
            .iter()
            .map(|choice| {
                (
                    choice.words.as_str(),
                    choice.chosen,
                    serde_json::to_value(&choice.change).unwrap(),
                )
            })
            .collect();
        let sends = |state: &str| json!({"kind": "rule", "target": {"model": TERRA}, "task": "head", "state": state});
        assert_eq!(
            choices,
            [
                ("In the list", true, sends("named")),
                ("Hidden", false, sends("never"))
            ]
        );
    }

    #[test]
    fn a_model_in_an_order_shows_its_place_and_opens_the_task() {
        let page = page(SAVED);
        let sol = cell(&page, SOL, SUMMARIES);
        assert_eq!((sol.shape, sol.press), (Shape::Place(2), Press::OpenTask));
        assert_eq!(sol.why, None);
        assert_eq!(
            sol.spoken,
            "GPT-6.2 Sol (OpenAI), Chat summaries: number 2 in your order"
        );
        // It also opens the task when nothing could make the model run.
        let sonnet = cell(&page, SONNET, SUMMARIES);
        assert_eq!(
            (sonnet.shape, sonnet.press),
            (Shape::Place(1), Press::OpenTask)
        );
        assert_eq!(sonnet.why, Some("No sign-in"));
        assert_eq!(
            sonnet.spoken,
            "Claude Sonnet 5.5, Chat summaries: number 1 in your order. No sign-in"
        );
        with_table(&page, |table| {
            assert_eq!(table.menu(&Target::Model(SOL.into()), SUMMARY), None);
            // A model outside the order has its rule there.
            assert!(table.menu(&Target::Model(TERRA.into()), SUMMARY).is_some());
        });
        // A task that went back to automatic shows the rules again.
        let page = built(SAVED, |reply| {
            reply["tasks"][SUMMARIES]["choice"]["value"] = json!("automatic");
        });
        assert_eq!(cell(&page, SOL, SUMMARIES).shape, Shape::Automatic);
    }

    #[test]
    fn a_locked_or_fixed_cell_says_why_and_takes_no_press() {
        let page = built(SAVED, |reply| {
            row(reply, "models", SOL)["tasks"][DELEGATED]["locked"] =
                json!("set_for_all_computers");
        });
        let locked = cell(&page, SOL, MASON);
        assert_eq!(
            (locked.press, locked.why),
            (Press::None, Some("Set for all your computers."))
        );
        let fixed = cell(&page, "example/new-model", MASON);
        assert_eq!(
            (fixed.press, fixed.why, fixed.shape),
            (Press::None, Some("No quality score yet"), Shape::Automatic)
        );
        with_table(&page, |table| {
            for model in [SOL, "example/new-model", "gone/model"] {
                assert_eq!(table.menu(&Target::Model(model.into()), DELEGATED), None);
            }
        });
    }

    #[test]
    fn a_menu_offers_the_rules_and_the_plans_own() {
        let page = page(SAVED);
        with_table(&page, |table| {
            let menu = table.menu(&Target::Model(OPUS.into()), DELEGATED).unwrap();
            let said: Vec<_> = menu
                .rule
                .choices
                .iter()
                .map(|choice| (choice.words.as_str(), choice.about.as_deref().unwrap()))
                .collect();
            assert_eq!(
                said,
                [
                    ("Automatic", "Routing may pick it"),
                    (
                        "Only when named",
                        "Runs only when you or a Fonso asks for it"
                    ),
                    ("Never", "Refused, even by name"),
                    ("Same as Anthropic", "Only when named")
                ]
            );
            let menu = table
                .menu(&Target::Plan("openai".into()), DELEGATED)
                .unwrap();
            assert_eq!(menu.title, "OpenAI, all models");
            assert_eq!(
                serde_json::to_value(&menu.rule.choices[2].change).unwrap(),
                json!({"kind": "rule", "target": {"plan": "openai"}, "task": DELEGATED,
                    "state": "never"})
            );
            assert_eq!(menu.rule.choices.len(), 3);
            // A child has no column.
            assert_eq!(table.menu(&Target::Model(OPUS.into()), CHILD), None);
        });
    }

    /// Gives the OpenAI plan models that follow it in everything, until it
    /// has `count`.
    fn with_models(reply: &mut Value, count: usize) {
        let like = row(reply, "models", GROK).clone();
        let models = reply["models"].as_array_mut().unwrap();
        let mut now = models
            .iter()
            .filter(|model| model["plan"] == "openai")
            .count();
        while now < count {
            let mut model = like.clone();
            model["id"] = json!(format!("openai/extra-{now}"));
            model["name"] = json!(format!("Extra {now}"));
            model["plan"] = json!("openai");
            models.push(model);
            now += 1;
        }
    }

    #[test]
    fn a_plan_with_more_than_twelve_models_shows_the_ones_that_stand_out() {
        let twelve = built(SAVED, |reply| with_models(reply, 12));
        let shown = lines(&twelve, "", &[]);
        assert!(!shown.iter().any(|line| line.starts_with('[')), "{shown:?}");
        let page = built(SAVED, |reply| with_models(reply, 13));
        let shown = lines(&page, "", &[]);
        // Astra, Sol and Luna have rules of their own, and Sol also stands
        // in an order.
        assert_eq!(
            shown[2..8],
            [
                "OpenAI",
                "  GPT-6.3 Astra",
                "  GPT-6.2 Sol",
                "  GPT-6 Luna",
                "[Show 10 models]",
                "xAI"
            ]
        );
        let opened = lines(&page, "", &["openai"]);
        assert_eq!(opened.len(), shown.len() + 10);
        assert_eq!(opened[2 + 14], "[Hide]");
        // A place in an order is enough, and a search shows all it finds.
        let page = built(SAVED, |reply| {
            with_models(reply, 13);
            reply["tasks"][SUMMARIES]["order"]["entries"][1]["model"] = json!(TERRA);
        });
        assert!(lines(&page, "", &[]).contains(&"  GPT-6.1 Terra".to_owned()));
        // Thirteen models under OpenAI, and one under its key's plan.
        assert_eq!(lines(&page, "openai", &[]).len(), 14 + 2);
    }

    #[test]
    fn a_search_finds_models_and_plans_by_name_and_id() {
        let page = page(SAVED);
        assert_eq!(lines(&page, " Terra ", &[]), ["OpenAI", "  GPT-6.1 Terra"]);
        assert_eq!(
            lines(&page, "anthropic", &[]),
            ["Anthropic", "  Claude Opus 5.6"]
        );
        assert_eq!(
            lines(&page, "sonnet", &[]),
            ["Other models", "  Claude Sonnet 5.5"]
        );
        // The key's plan by the name shown, and by its id.
        for search in ["openai platform", "openai-platform"] {
            assert_eq!(
                lines(&page, search, &[]),
                ["OpenAI Platform", "  GPT-6.2 Sol"]
            );
        }
        let names = Names::of(&page);
        assert!(Table::of(&page, &names, "nothing like it", &BTreeSet::new()).is_empty());
    }

    #[test]
    fn a_plans_row_says_what_it_does_for_new_models() {
        with_table(&page(SAVED), |table| {
            let abouts: Vec<String> = (0..table.len())
                .filter_map(|at| match table.row(at) {
                    Some(Row::Plan { about, .. }) => Some(about),
                    _ => None,
                })
                .collect();
            assert_eq!(
                abouts,
                [
                    "1 of 2 sign-ins ready. New models follow this row.",
                    "2 of 2 sign-ins ready. New models follow this row.",
                    "0 of 1 sign-in ready. New models follow this row.",
                    "1 of 1 sign-in ready, pay per use. New models follow this row."
                ]
            );
        });
    }

    /* The colours. */

    #[test]
    fn colours_follow_the_first_place_a_model_does_work_in() {
        let mut colours = Colours::default();
        assert_eq!(colours.of(SOL), Colour::Grey);
        colours.read(&page(SAVED));
        // The first task with ranges names Luna, Terra, Sol and Astra, the
        // delegated work adds Opus, and the order its other two.
        let order = [LUNA, TERRA, SOL, ASTRA, OPUS, SONNET, RETIRED];
        for (at, model) in order.into_iter().enumerate() {
            let colour = if at < HUES {
                Colour::Hue(at)
            } else {
                Colour::Pale(at - HUES)
            };
            assert_eq!(colours.of(model), colour, "{model}");
        }
        // Grok is listed but does nothing.
        assert_eq!(colours.of(GROK), Colour::Grey);
        assert_eq!(colours.of("nobody/knows"), Colour::Grey);
    }

    #[test]
    fn within_a_task_a_mix_comes_before_a_range_a_seat_and_an_order() {
        let page = built(SAVED, |reply| {
            let mut task = reply["tasks"][MASON].clone();
            task["mix"] = json!([{"model": GROK, "jobs": 1, "percent": 100.0}]);
            task["ranges"] = json!([
                {"from_iq": 0, "to_iq": 9, "model": null},
                {"from_iq": 10, "to_iq": 100, "model": TERRA}
            ]);
            task["panels"] = reply["tasks"][RESEARCH]["panels"].clone();
            task["order"]["entries"] = json!([
                {"value": "x", "model": "not/listed", "state": "ready"},
                {"value": "y", "model": LUNA, "state": "ready"}
            ]);
            reply["tasks"] = json!([task]);
        });
        let mut colours = Colours::default();
        colours.read(&page);
        for (at, model) in [GROK, TERRA, OPUS, ASTRA, LUNA].into_iter().enumerate() {
            assert_eq!(colours.of(model), Colour::Hue(at), "{model}");
        }
        assert_eq!(colours.of("not/listed"), Colour::Grey);
    }

    #[test]
    fn a_colour_stays_for_as_long_as_the_page_is_open() {
        let mut colours = Colours::default();
        colours.read(&page(CHANGED));
        let before: Vec<Colour> = [LUNA, TERRA, SOL, ASTRA, OPUS]
            .map(|model| colours.of(model))
            .into();
        // Another reply names them in another order, and one that is new.
        let later = built(SAVED, |reply| {
            reply["tasks"].as_array_mut().unwrap().reverse();
            let mix = &mut reply["tasks"][3]["mix"];
            mix[0]["model"] = json!(GROK);
        });
        colours.read(&later);
        let after: Vec<Colour> = [LUNA, TERRA, SOL, ASTRA, OPUS]
            .map(|model| colours.of(model))
            .into();
        assert_eq!(before, after);
        assert_eq!(colours.of(GROK), Colour::Pale(1));
    }

    #[test]
    fn the_map_gives_colours_and_the_last_ones_are_grey() {
        let page = built(SAVED, |reply| {
            with_models(reply, 30);
            reply["tasks"] = json!([]);
        });
        let reply = json!({
            "base": {"generation": 17, "digest": "d"},
            "catalog": {"state": "ready"},
            "applies": {"iq": true, "eq": true},
            "pick": null, "refused": null, "next": [], "candidates": [],
            "map": {
                "iq": [0], "eq": [0],
                "models": (10..24).map(|at| format!("openai/extra-{at}")).collect::<Vec<_>>(),
                "cells": [[0]]
            }
        });
        let reply = simulation_reply(reply.to_string().as_bytes()).unwrap();
        let mut colours = Colours::default();
        colours.read_map(&page, reply.map.as_ref().unwrap());
        assert_eq!(colours.of("openai/extra-10"), Colour::Hue(0));
        assert_eq!(colours.of("openai/extra-16"), Colour::Pale(0));
        assert_eq!(colours.of("openai/extra-21"), Colour::Pale(5));
        assert_eq!(colours.of("openai/extra-22"), Colour::Grey);
        assert_eq!(colours.of("openai/extra-23"), Colour::Grey);
    }
}
