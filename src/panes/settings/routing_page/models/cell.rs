//! One cell of the table: how one task uses one model, or a plan's models.
//! It shows its rule by a shape, and by an outline that the rule was set for
//! exactly this model. A press opens the menu of the rules, or the task's
//! own page where the task follows an order the model is in.

use alfonso_core::panes::settings::routing_page::draft::Control;
use alfonso_core::panes::settings::routing_page::models::{CellView, Press, Shape};
use alfonso_core::panes::settings::routing_page::tasks::is_chat;
use alfonso_core::panes::settings::routing_page::words::{self, Names};
use alfonso_core::wire::routing_page::{
    AskedChange, CellState, Change, Page, RuleState, Target, Task,
};
use rune::{Color, Cursor, El, HasPopup, Icon, TextStyle, el, row, text};

use super::super::super::fields;
use super::super::{go_to_task, part_key};
use super::rows::{At, RowId};
use super::{Sizes, menu};
use crate::icons;
use crate::palette::Palette;
use crate::state::App;
use crate::ui::scale::{RADIUS_CONTROL, pill};
use crate::ui::{SEMIBOLD, icon};

/// What a press takes in: the shape and some room round it.
const WIDTH: f32 = 34.;
const HEIGHT: f32 = 30.;
const SHAPE: f32 = 17.;
const OUTLINE: f32 = 1.5;
/// The badge of a model's place in a task's order.
const BADGE: f32 = 20.;
const BADGE_SIZE: f32 = 11.;
const BADGE_TEXT: TextStyle = TextStyle::new(BADGE_SIZE, SEMIBOLD).lh(BADGE);

/// A filled circle, a half-filled one, and an empty one struck through: each
/// is told from the others without its colour.
static AUTOMATIC: Icon = Icon {
    name: "rule-automatic",
    view: 24.,
    body: r#"<circle cx="12" cy="12" r="8" fill="currentColor" />"#,
};
static NAMED: Icon = Icon {
    name: "rule-named",
    view: 24.,
    body: r#"<circle cx="12" cy="12" r="7.2" fill="none" stroke="currentColor" stroke-width="1.8" /><path d="M12 4.8a7.2 7.2 0 0 1 0 14.4z" fill="currentColor" />"#,
};
static NEVER: Icon = Icon {
    name: "rule-never",
    view: 24.,
    body: r#"<circle cx="12" cy="12" r="7.2" fill="none" stroke="currentColor" stroke-width="1.8" /><path d="M7 17L17 7" fill="none" stroke="currentColor" stroke-width="1.8" />"#,
};

/// The glyph of a rule, or the number that stands for a place in an order.
pub(super) fn glyph(shape: Shape) -> Result<&'static Icon, usize> {
    Ok(match shape {
        Shape::Automatic => &AUTOMATIC,
        Shape::Named => &NAMED,
        Shape::Never => &NEVER,
        Shape::Unknown => &icons::CIRCLE_QUESTION_MARK,
        Shape::Place(place) => return Err(place),
    })
}

/// A shape as the cells, the legend and the menu draw it.
pub(super) fn shape(shape: Shape, ink: Color, p: &Palette) -> El {
    let drawn = match glyph(shape) {
        Ok(drawn) => drawn,
        Err(place) => {
            return row()
                .min_w(BADGE)
                .h(BADGE)
                .radius(pill(BADGE))
                .fill(ink)
                .center()
                .a11y_hidden()
                .child(text(place.to_string()).font(BADGE_TEXT).color(p.raised));
        }
    };
    icon(drawn, SHAPE, ink).a11y_hidden()
}

/// The outline of a rule set for exactly one model, on `face`.
pub(super) fn outlined(face: El, p: &Palette) -> El {
    face.border(OUTLINE, p.ask_rule)
        .border_layout()
        .fill(p.ask_wash)
}

/// The shape of a rule the person asks for. A chat's list only shows a model
/// or hides it.
pub(super) fn asked(state: RuleState, chat: bool) -> Shape {
    match state {
        RuleState::Named if chat => Shape::Automatic,
        RuleState::Automatic => Shape::Automatic,
        RuleState::Named => Shape::Named,
        // Inherit has the shape of the plan's rule, which the caller knows.
        RuleState::Never | RuleState::Inherit => Shape::Never,
    }
}

/// The setting a cell writes.
pub(super) fn control(target: &Target, task: &str) -> Control {
    Control::Rule {
        target: target.clone(),
        task: task.to_owned(),
    }
}

/// A cell while its last press has no reply: it shows the rule asked for.
/// None once there is nothing to wait for.
fn pending(s: &App, page: &Page, target: &Target, task: &str) -> Option<CellView> {
    let draft = s.data.routing_page.draft();
    let AskedChange::Own(Change::Rule { state, .. }) = draft.pending(&control(target, task))?
    else {
        return None;
    };
    let names = Names::of(page);
    let chat = names.task_row(task).is_some_and(is_chat);
    let rule = match state {
        RuleState::Automatic => CellState::Automatic,
        RuleState::Named => CellState::Named,
        RuleState::Never => CellState::Never,
        RuleState::Inherit => plans_rule(&names, target, names.task_row(task)?)?,
    };
    let shape = match &rule {
        CellState::Automatic => asked(RuleState::Automatic, chat),
        CellState::Named => asked(RuleState::Named, chat),
        CellState::Never => asked(RuleState::Never, chat),
        CellState::Unknown(_) => Shape::Unknown,
    };
    let (row, model) = match target {
        Target::Plan(id) => (words::all_models_of(&names.plan(id)), false),
        Target::Model(id) => (names.model(id), true),
    };
    let own = *state != RuleState::Inherit;
    let said = words::rule(&rule, chat).map_or(words::NOT_KNOWN, |(rule, _)| rule);
    Some(CellView {
        task: task.to_owned(),
        shape,
        own,
        why: None,
        press: Press::None,
        spoken: words::cell_spoken(&row, &names.task(task), said, own && model, None),
    })
}

/// The rule of the plan of the model `target` for `task`.
fn plans_rule(names: &Names, target: &Target, task: &Task) -> Option<CellState> {
    let Target::Model(model) = target else {
        return None;
    };
    let plan = names.plan_row(&names.model_row(model)?.plan)?;
    Some(plan.tasks.get(&task.id)?.state.clone())
}

/// The part of the page's keys that names the room a cell needs in sight.
const REACH: &str = "models-reach";

/// The key of the room that has to be in sight with the cell the keyboard
/// is at: the cell and, left of it, as much as the pinned column covers.
pub(super) fn reach_key(pane: u64) -> String {
    part_key(pane, REACH)
}

/// What a row knows of the page as it draws its cells.
pub(super) struct Around<'a> {
    pub(super) s: &'a App,
    pub(super) pane: u64,
    pub(super) page: &'a Page,
    pub(super) sizes: Sizes,
    /// Whether every control of the page is off.
    pub(super) off: bool,
    /// Where the keyboard is in the table, or was last.
    pub(super) at: Option<&'a At>,
    /// Whether it is there now, moved by keys.
    pub(super) by_keys: bool,
    /// Where the menu of the rules is open.
    pub(super) menu: Option<&'a At>,
}

impl Around<'_> {
    /// The cell of column `column` in the row of `target`.
    pub(super) fn cell(&self, target: &Target, column: usize, served: &CellView) -> El {
        let Self { s, pane, sizes, .. } = *self;
        let p = &s.palette;
        let at = At {
            row: RowId::Of(target.clone()),
            task: served.task.clone(),
        };
        let waiting = pending(s, self.page, target, &served.task);
        let view = waiting.as_ref().unwrap_or(served);
        let model = matches!(target, Target::Model(_));
        let refused = s.data.routing_page.draft();
        let refused = refused.refusal(&control(target, &served.task)).is_some();
        // A rule the person set, or a plan's, stands out from the many that
        // only follow their plan, and from one that can't be changed.
        let ink = match view.press {
            Press::None if waiting.is_none() => p.ink_3,
            Press::OpenTask if view.why.is_some() => p.ink_3,
            Press::OpenTask => p.ink,
            _ if view.own || !model => p.ink,
            _ => p.ink_3,
        };
        let here = self.at == Some(&at);
        let open = self.menu == Some(&at);
        let mut face = row()
            .role("gridcell")
            .label(view.spoken.clone())
            .column_index(column + 2)
            .help(view.spoken.clone())
            // Without a pointer over it, the words of a cell that takes no
            // press still have to be readable.
            .help_open(here && self.by_keys && view.why.is_some())
            .size(WIDTH, HEIGHT)
            .mx((sizes.column - WIDTH) / 2.)
            .shrink_by(0.)
            .center()
            .radius(RADIUS_CONTROL)
            // The arrows go from cell to cell. The table itself is the one
            // stop for Tab.
            .focusable(true)
            .tab_index(-1)
            .child(shape(view.shape, ink, p));
        if model && view.own {
            face = outlined(face, p);
        }
        if refused {
            face = face.border(OUTLINE, p.danger).border_layout();
        }
        if waiting.is_some() {
            face = face.fill(p.sheet_3).busy(true);
        }
        if here {
            face = face.child(self.reach());
        }
        let key = at.key(pane);
        match view.press {
            Press::OpenTask => {
                let task = served.task.clone();
                fields::activate(pressed(face, p), key, move |s, tx| {
                    go_to_task(s, pane, &task, tx);
                })
            }
            Press::Menu if !self.off => {
                let face = pressed(face, p)
                    .has_popup(HasPopup::Menu)
                    .expanded(open)
                    .controls(menu::key(pane));
                fields::activate(face, key, move |s, tx| menu::open(s, &at, tx))
            }
            Press::Menu | Press::None => face.key(key).aria_disabled(true).cursor(Cursor::Default),
        }
    }

    /// [`reach_key`]'s room round the cell it stands in. It takes no height
    /// and so no pointer.
    fn reach(&self) -> El {
        let Sizes { model, column, .. } = self.sizes;
        let beside = (column - WIDTH) / 2.;
        el().key(reach_key(self.pane))
            .absolute(-beside - model, HEIGHT / 2.)
            .size(model + column, 0.)
            .a11y_hidden()
    }
}

/// `face` as something a press acts on.
fn pressed(face: El, p: &Palette) -> El {
    face.cursor(Cursor::Pointer).hover_fill(p.sheet_3)
}
