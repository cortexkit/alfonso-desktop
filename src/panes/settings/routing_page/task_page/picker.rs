//! The lists that open from a task's page: a model's rules, an entry's
//! thinking levels, and how many reviewers there are; and what the model
//! picker ([`crate::dialog::choose_model`]) adds to an order.
//!
//! A list is made from the page as it was when it opened, and a change of an
//! order is the whole order. So the list remembers what it was made from
//! ([`Basis`]). Once that is something else, in this window or another one,
//! the list closes ([`close_outdated`]), and a pick made in that same moment
//! sends nothing.

use std::rc::Rc;

use alfonso_core::panes::settings::navigation::Tab;
use alfonso_core::panes::settings::routing_page::draft::{By, LinkId};
use alfonso_core::panes::settings::routing_page::tasks::{
    Body, Control, Level, Models, Offered, Order, Seats, TaskPage,
};
use alfonso_core::panes::settings::routing_page::words::{self, Names};
use alfonso_core::wire::head_model::Selection;
use alfonso_core::wire::routing_page::Change;
use rune::Tx;

use super::super::{open_task, shown};
use super::control::{Live, asked, live, own};
use super::order::any_order;
use crate::dialog::choose_model::{self, Of};
use crate::menu::{Item, Opened};
use crate::panes::settings::{views, views_mut};
use crate::source::routing_page::orders::Choices;
use crate::source::routing_page::presses;
use crate::state::{App, WindowId};

/// What a list offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum What {
    /// The rules for this model.
    Rule(String),
    /// The thinking levels of the order's entry at this place.
    Level(usize),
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
            (What::Level(_), Body::Order(order)) => {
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
        (Offers::Order(order), What::Level(at)) => {
            let Some(entry) = order.entries.get(*at) else {
                return;
            };
            let menu = levels_menu(&opening, &entry.levels, |level| order.leveled(*at, level));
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
    /// Opens the list as this window's own.
    fn show(&self, menu: Opened, s: &mut App, tx: &mut Tx) {
        let own = &mut views_mut(s, self.window).routing_page.task_page;
        own.picker = Some(Open {
            anchor: self.anchor.clone(),
            what: self.what.clone(),
            on: self.on.clone(),
            picked_rule: None,
            left: false,
        });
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

/// The thinking levels to pick from.
fn levels_menu(
    opening: &Opening,
    levels: &[Level],
    change: impl Fn(&Level) -> Option<Change>,
) -> Opened {
    let items = levels
        .iter()
        .map(|level| opening.item(level.words.as_str(), change(level)))
        .collect();
    Opened::new(opening.anchor.clone(), words::THINKING_LEVEL, items)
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

/// Opens the model picker over the order of `task`. The button keyed `field`
/// has the keyboard again once it closes.
pub(super) fn add_model(s: &mut App, task: &str, field: String, tx: &mut Tx) {
    presses::pressed(s, tx.window_key());
    choose_model::open(s, Of::Order(task.to_owned()), field, tx);
}

/// The order of `task` as window `window` shows it. None once the window
/// shows something else, or the order can't be changed here.
fn open_order(s: &App, window: WindowId, task: &str) -> Option<Order> {
    if !s.windows.has(window) || shown(s, window) != Some(Tab::Tasks) {
        return None;
    }
    let open = open_task(s, window).filter(|open| open.id == task)?;
    let page = s.data.routing_page.draft().page()?;
    let view = TaskPage::of(page, &Names::of(page), &open.id, offered(s, &open.id))?;
    match view.body {
        Body::Order(order) if order.locked.is_none() => Some(order),
        _ => None,
    }
}

/// What can join the order of `task`, for the model picker over it. While the
/// page takes no change of the order, as before the reply to the last one, the
/// list counts as still to come: the picker keeps the pick and waits.
pub(crate) fn order_joins(
    s: &App,
    window: WindowId,
    task: &str,
) -> Option<choose_model::List<'static>> {
    let order = open_order(s, window, task)?;
    Some(if order.add.again {
        choose_model::List::Failed
    } else if order.add.note.is_some() || live(s, &any_order(task)) != Live::On {
        choose_model::List::Reading
    } else {
        choose_model::List::Joins(order.add.choices())
    })
}

/// Asks for the order of `task` with `pick` at its end. Returns whether the
/// page took the press.
pub(crate) fn add_to_order(s: &mut App, window: WindowId, task: &str, pick: &Selection) -> bool {
    let change = open_order(s, window, task).and_then(|order| order.added(pick));
    change.is_some_and(|change| presses::press(s, window, &own(&change), By::Press))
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
