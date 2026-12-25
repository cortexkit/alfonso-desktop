//! The lists that open from a task's page: a model's rules, an entry's
//! thinking levels, the models that can join an order, and how many
//! reviewers there are.
//!
//! A list is made from the page as it was when it opened, and a change of an
//! order is the whole order. So the list remembers what it was made from
//! ([`Basis`]). Once that is something else, in this window or another one,
//! the list closes ([`close_outdated`]), and a pick made in that same moment
//! sends nothing.

use std::rc::Rc;

use alfonso_core::menus::Row;
use alfonso_core::panes::model_dialog::NO_MATCH;
use alfonso_core::panes::settings::navigation::Tab;
use alfonso_core::panes::settings::routing_page::draft::{By, LinkId};
use alfonso_core::panes::settings::routing_page::tasks::{
    Body, Control, Level, Models, Offer, Offered, Order, Seats, TaskPage,
};
use alfonso_core::panes::settings::routing_page::words::{self, Names};
use alfonso_core::wire::routing_page::Change;
use rune::Tx;

use super::super::{open_task, shown};
use super::control::{Live, asked, live, own};
use super::order::any_order;
use crate::icons;
use crate::menu::{Item, Opened};
use crate::panes::settings::{views, views_mut};
use crate::source::routing_page::orders::Choices;
use crate::source::routing_page::presses;
use crate::state::{App, WindowId};
use crate::ui::picker as search;

/// What a list offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum What {
    /// The rules for this model.
    Rule(String),
    /// The thinking levels of the order's entry at this place.
    Level(usize),
    /// The models that can join the order.
    Add,
    /// The number of reviewers in the group at this place.
    Reviewers(usize),
}

/// The list open in a window, and the key of the control it opened opening.
#[derive(Debug)]
pub(super) struct Open {
    anchor: String,
    what: What,
    on: Rc<Basis>,
    /// The rule keeps the keyboard while the reply is on its way. If the
    /// row joins the hidden models, the button that shows them takes focus.
    picked_rule: Option<Change>,
    /// The person took the keyboard off the rule while the reply was on its
    /// way.
    left: bool,
}

/// Everything a list was made opening.
#[derive(Debug, PartialEq)]
struct Basis {
    task: String,
    link: LinkId,
    offers: Offers,
}

#[derive(Debug, PartialEq)]
enum Offers {
    Rules(Control),
    Order(Order),
    Reviewers(Seats),
}

/// The models the order of `task` can hold, as the last read left them.
pub(super) fn offered<'a>(s: &'a App, task: &str) -> Offered<'a> {
    match s.data.routing_page.choices(task) {
        Choices::Reading => Offered::Reading,
        Choices::Failed => Offered::Failed,
        Choices::Read(choices) => Offered::Read(choices),
    }
}

impl Basis {
    /// What a list of `what` would be made from now. None while its control
    /// takes no press, and when it is gone.
    fn now(s: &App, window: WindowId, what: &What) -> Option<Self> {
        if !s.windows.has(window) || shown(s, window) != Some(Tab::Tasks) {
            return None;
        }
        let task = open_task(s, window)?;
        let draft = s.data.routing_page.draft();
        let page = draft.page()?;
        let names = Names::of(page);
        let view = TaskPage::of(page, &names, &task.id, offered(s, &task.id))?;
        let (offers, change) = match (what, view.body) {
            (What::Rule(model), Body::Automatic(automatic)) => rules(automatic.models, model)?,
            (What::Rule(model), Body::Panel(panel)) => rules(panel.models, model)?,
            (What::Level(_) | What::Add, Body::Order(order)) => {
                order.locked.is_none().then_some(())?;
                (Offers::Order(order), any_order(&task.id))
            }
            (What::Reviewers(at), Body::Panel(panel)) => {
                let group = panel.groups?.into_iter().nth(*at)?;
                let change = numbers(&group).find_map(|(_, change)| change)?;
                (Offers::Reviewers(group), change)
            }
            _ => return None,
        };
        (live(s, &change) == Live::On).then(|| Self {
            task: task.id.clone(),
            link: draft.link(),
            offers,
        })
    }
}

fn rules(models: Models, model: &str) -> Option<(Offers, Change)> {
    let mut lines = models.allowed.into_iter().chain(models.fold);
    let rule = lines.find(|line| line.model == model)?.rule;
    if rule.locked.is_some() {
        return None;
    }
    let change = rule.choices.first()?.change.clone();
    Some((Offers::Rules(rule), change))
}

/// Every number of reviewers `group` can have, each with what asks for it.
/// None for the number it has.
fn numbers(group: &Seats) -> impl Iterator<Item = (u32, Option<Change>)> {
    let limits = group.limits.map(|(least, most)| least..=most);
    limits
        .into_iter()
        .flatten()
        .map(|wanted| (wanted, group.wants(wanted)))
}

/// Whether the control keyed `anchor` has its list open.
pub(super) fn is_open(s: &App, window: WindowId, anchor: &str) -> bool {
    let menu = &*s.windows.get(window).menu;
    menu.as_ref().is_some_and(|menu| menu.anchored_to(anchor))
        || search::open_from(s, window, anchor)
}

/// Opens the list of `what` under the control keyed `anchor`.
pub(super) fn open(s: &mut App, anchor: &str, what: &What, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(on) = Basis::now(s, window, what) else {
        return;
    };
    presses::pressed(s, window);
    let on = Rc::new(on);
    let opening = Opening {
        window,
        anchor: anchor.to_owned(),
        what: what.clone(),
        on: on.clone(),
    };
    match (&on.offers, what) {
        (Offers::Rules(rule), _) => opening.show(rules_menu(&opening, rule), s, tx),
        (Offers::Order(order), What::Add) => {
            let opened = models_to_add(s, &opening, order);
            opening.note(s);
            search::open(s, opened, tx);
        }
        (Offers::Order(order), What::Level(at)) => {
            let Some(entry) = order.entries.get(*at) else {
                return;
            };
            let menu = levels_menu(&opening, None, &entry.levels, |level| {
                order.leveled(*at, level)
            });
            opening.show(menu, s, tx);
        }
        (Offers::Order(_), _) => {}
        (Offers::Reviewers(group), _) => opening.show(numbers_menu(&opening, group), s, tx),
    }
}

/// Where a list opens from, for every pick in it.
#[derive(Clone)]
struct Opening {
    window: WindowId,
    anchor: String,
    what: What,
    on: Rc<Basis>,
}

impl Opening {
    /// Notes the list as this window's open one.
    fn note(&self, s: &mut App) {
        let own = &mut views_mut(s, self.window).routing_page.task_page;
        own.picker = Some(Open {
            anchor: self.anchor.clone(),
            what: self.what.clone(),
            on: self.on.clone(),
            picked_rule: None,
            left: false,
        });
    }

    fn show(&self, menu: Opened, s: &mut App, tx: &mut Tx) {
        self.note(s);
        menu.show(s, tx);
    }

    fn still_stands(&self, s: &App) -> bool {
        Basis::now(s, self.window, &self.what).as_ref() == Some(&*self.on)
    }

    /// Asks for `change`, if the list still stands on what it was made from.
    fn ask(&self, s: &mut App, change: &Change) -> bool {
        self.still_stands(s) && presses::press(s, self.window, &own(change), By::Press)
    }

    /// A row of a menu. One without a change is what stands already.
    fn item(&self, said: impl Into<String>, change: Option<Change>) -> Item {
        let opening = self.clone();
        Item::action(said, move |s, tx| {
            if let Some(change) = &change
                && opening.ask(s, change)
                && tx.by_keys()
                && matches!(opening.what, What::Rule(_))
                && let Some(open) = &mut views_mut(s, opening.window).routing_page.task_page.picker
            {
                open.picked_rule = Some(change.clone());
            }
        })
    }
}

/// What a screen reader calls a list whose control already says what it is
/// for.
const CHOICES: &str = "Choices";

fn rules_menu(opening: &Opening, rule: &Control) -> Opened {
    let choices = &rule.choices;
    let items = choices
        .iter()
        .map(|choice| {
            let change = (!choice.chosen).then(|| choice.change.clone());
            opening.item(choice.words.as_str(), change)
        })
        .collect();
    let about = choices.iter().enumerate();
    Opened::new(opening.anchor.clone(), CHOICES, items)
        .checked(choices.iter().position(|choice| choice.chosen))
        .highlight_checked()
        .descriptions(
            about
                .filter_map(|(at, choice)| Some((at, choice.about.clone()?)))
                .collect(),
        )
}

/// The thinking levels to pick from, under the name of the model they are
/// for where the control doesn't stand beside it.
fn levels_menu(
    opening: &Opening,
    model: Option<&str>,
    levels: &[Level],
    change: impl Fn(&Level) -> Option<Change>,
) -> Opened {
    let title = model.map(|model| Row::Text(model.to_owned()));
    let rows = title.into_iter().chain(levels.iter().map(Row::Command));
    let menu = Opened::from_rows(
        opening.anchor.clone(),
        words::THINKING_LEVEL,
        rows,
        |level: &Level| opening.item(level.words.as_str(), change(level)),
    );
    menu.unwrap_or_else(|| Opened::new(opening.anchor.clone(), words::THINKING_LEVEL, Vec::new()))
        .checked(levels.iter().position(|level| level.chosen))
        .highlight_checked()
}

fn numbers_menu(opening: &Opening, group: &Seats) -> Opened {
    let (said, items): (Vec<u32>, Vec<Item>) = numbers(group)
        .map(|(wanted, change)| (wanted, opening.item(wanted.to_string(), change)))
        .unzip();
    Opened::new(opening.anchor.clone(), words::REVIEWERS, items)
        .checked(said.iter().position(|wanted| *wanted == group.wanted))
        .highlight_checked()
}

/// The words of the list of models that can join an order.
const MODELS: search::Words = search::Words {
    list: words::ADD_A_MODEL,
    find: words::FIND_MODEL,
    none: NO_MATCH,
};

/// The models that can join the order, each with its plan. Some have named
/// thinking levels only, and the person picks one of those next, before
/// anything is asked for.
fn models_to_add(s: &App, opening: &Opening, order: &Order) -> search::Opened {
    let page = s.data.routing_page.draft().page();
    let names = page.map(|page| Names::of(page));
    let name = |offer: &Offer| {
        let names = names.as_ref();
        names.map_or_else(
            || offer.name.clone(),
            // The plan stands beside it, so it isn't named twice.
            |names| names.model_in_plan(&offer.model),
        )
    };
    let rows = order
        .add
        .models
        .iter()
        .map(|offer| search::Row {
            label: format!("{} \u{b7} {}", name(offer), offer.plan),
            lead: search::Lead::Mark(&icons::CPU),
            mark: None,
            line: offer.pays.map(str::to_owned),
        })
        .collect();
    let opening = opening.clone();
    search::Opened::new(
        opening.anchor.clone(),
        MODELS,
        rows,
        None,
        move |s, at, tx| pick_model(s, &opening, at, tx),
    )
    .align_start()
}

fn pick_model(s: &mut App, opening: &Opening, at: usize, tx: &mut Tx) {
    let Offers::Order(order) = &opening.on.offers else {
        return;
    };
    let Some(offer) = order.add.models.get(at) else {
        return;
    };
    if offer.direct {
        if let Some(change) = offer.levels.first().and_then(|level| order.added(level)) {
            opening.ask(s, &change);
        }
    } else if opening.still_stands(s) {
        let menu = levels_menu(opening, Some(&offer.name), &offer.levels, |level| {
            order.added(level)
        });
        opening.show(menu.align_start(), s, tx);
    }
}

/// Closes the list open from this page in `window` once what it was made
/// from is something else. The app does so at every poll.
pub(super) fn close_outdated(s: &mut App, window: WindowId) {
    let Some(open) = &views(s, window).routing_page.task_page.picker else {
        return;
    };
    let drawn = is_open(s, window, &open.anchor);
    if let Some(change) = &open.picked_rule
        && shown(s, window) == Some(Tab::Tasks)
        && open_task(s, window).is_some_and(|task| task.id == open.on.task)
        && s.data.routing_page.draft().link() == open.on.link
        && (asked(s, change).is_some() || in_closed_fold(s, window, open))
    {
        return;
    }
    if drawn && Basis::now(s, window, &open.what).as_ref() == Some(&*open.on) {
        return;
    }
    let own = &mut views_mut(s, window).routing_page.task_page;
    let Some(open) = own.picker.take().filter(|_| drawn) else {
        return;
    };
    let state = s.windows.get_mut(window);
    let menu = state.menu.as_ref();
    if menu.is_some_and(|menu| menu.anchored_to(&open.anchor)) {
        *state.menu = None;
    } else {
        *state.picker = search::Window::default();
    }
}

fn in_closed_fold(s: &App, window: WindowId, open: &Open) -> bool {
    if views(s, window).routing_page.task_page.fold_open {
        return false;
    }
    let What::Rule(model) = &open.what else {
        return false;
    };
    let Some(page) = s.data.routing_page.draft().page() else {
        return false;
    };
    let names = Names::of(page);
    let Some(task) = TaskPage::of(page, &names, &open.on.task, offered(s, &open.on.task)) else {
        return false;
    };
    let models = match task.body {
        Body::Automatic(automatic) => automatic.models,
        Body::Panel(panel) => panel.models,
        _ => return false,
    };
    models.fold.iter().any(|line| line.model == *model)
}

pub(super) fn folded_pick<'a>(s: &'a App, window: WindowId, models: &Models) -> Option<&'a str> {
    let open = views(s, window).routing_page.task_page.picker.as_ref()?;
    let What::Rule(model) = &open.what else {
        return None;
    };
    (open.picked_rule.is_some()
        && open_task(s, window).is_some_and(|task| task.id == open.on.task)
        && models.fold.iter().any(|line| line.model == *model))
    .then_some(open.anchor.as_str())
}

/// The keyboard went off the rule `anchor`. A row that goes into the fold
/// loses it too, by then with the reply that puts it there: that isn't the
/// person's doing.
pub(super) fn left_rule(s: &mut App, window: WindowId, anchor: &str) {
    let open = views(s, window).routing_page.task_page.picker.as_ref();
    if open.is_some_and(|open| {
        open.picked_rule.is_some() && open.anchor == anchor && !in_closed_fold(s, window, open)
    }) && let Some(open) = &mut views_mut(s, window).routing_page.task_page.picker
    {
        open.left = true;
    }
}

pub(super) fn focus_fold(s: &mut App, window: WindowId, anchor: &str, fold: &str, tx: &mut Tx) {
    let picker = &mut views_mut(s, window).routing_page.task_page.picker;
    let waits = |open: &mut Open| open.picked_rule.is_some() && open.anchor == anchor;
    // By now Rune has handed the keyboard of the row that went to the control
    // after it, so where it stands doesn't say whether the person moved it.
    if let Some(open) = picker.take_if(waits)
        && !open.left
    {
        crate::ui::focus_when_shown(tx, fold);
    }
}
