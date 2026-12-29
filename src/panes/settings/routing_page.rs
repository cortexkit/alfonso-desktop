//! AI Model Routing's own page: four tabs that share one draft in every
//! window, and the Advanced tab, which is the module's list of settings
//! with the draft Settings itself keeps. It stands in place of that list
//! while routing serves it, and as long as its draft holds a change. The
//! tabs stand only under Everywhere; a workspace's or a project's settings
//! show Advanced alone.
//!
//! This file says which of it a window shows ([`shown`]), takes a window
//! from tab to tab, and keeps the two drafts apart ([`locks`]). Each tab,
//! a task's own page and the bar are drawn in a file of their own. What
//! the page holds and sends is in [`crate::source::routing_page`], and its
//! rules and words are core's ([`alfonso_core::panes::settings::routing_page`]).

use alfonso_core::panes::settings::navigation::{RoutingPlace, Tab};
use alfonso_core::panes::settings::routing_page::draft::{HeldId, Off, RequestId};
use alfonso_core::panes::settings::routing_page::models::Colour;
use alfonso_core::panes::settings::routing_page::save::{Says, TakesEffect};
use alfonso_core::panes::settings::routing_page::tasks::follows_order;
use alfonso_core::panes::settings::routing_page::words::{self, Names};
use alfonso_core::panes::settings::{self as rules, Page, rows};
use alfonso_core::wire::Op;
use alfonso_core::wire::routing_page::Task;
use alfonso_core::wire::settings::{DraftKey, Level};
use rune::{Color, Cursor, El, LiveRegion, TextStyle, Tx, col, el, row, text};

use super::{
    Fit, Views, fields, leave_page, note, query, scroll, set_level, shows_settings, views,
    views_mut,
};
use crate::palette::Palette;
use crate::shown::Shown;
use crate::source::routing_page::{self as source, Sight, presses};
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{BODY, HEADING, RADIUS_CHIP, RADIUS_PANEL, S4, S8};
use crate::ui::{REGULAR, SEMIBOLD};

mod advanced;
mod asks;
mod bar;
mod keys_withheld;
mod models;
mod paid_choice;
mod plans;
pub(super) mod scenes;
mod simulation;
mod tabs;
mod task_page;
mod tasks;
#[cfg(test)]
tests_in! { settings: mod tests; }

pub(super) use advanced::{controls_off, says_locked};
pub(super) use bar::bar;
pub(crate) use task_page::{add_to_order, order_joins};

/// The page's type: 14-point words and its smaller ones, at 1.45 lines.
const BASE_SIZE: f32 = 14.;
const SMALL_SIZE: f32 = 12.5;
const LEADING: f32 = 1.45;
const BASE: TextStyle = TextStyle::new(BASE_SIZE, REGULAR).lh(BASE_SIZE * LEADING);
const STRONG: TextStyle = TextStyle::new(BASE_SIZE, SEMIBOLD).lh(BASE_SIZE * LEADING);
const SMALL: TextStyle = TextStyle::new(SMALL_SIZE, REGULAR).lh(SMALL_SIZE * LEADING);

/// A white card's room inside, across and down.
const CARD_PAD_X: f32 = 20.;
const CARD_PAD_Y: f32 = 18.;
/// The room under a card or a notice.
const CARD_GAP: f32 = 14.;
/// A model's colour dot: its side, its rounding and the room after it.
const DOT: f32 = 9.;
const DOT_RADIUS: f32 = 3.;
const DOT_GAP: f32 = 6.;
/// How strong a hue is the second time it is given to a model.
const PALE: f32 = 0.55;
/// The room round a link's words.
const LINK_PAD_X: f32 = 2.;

/// What one window keeps of the page besides its tab and its open task. A
/// window's scroll place is the pane's own.
#[derive(Default)]
pub(super) struct View {
    /// Whether the bar lists every task the draft changes, not only the
    /// first few.
    all_changes: bool,
    /// The pointer's press under way on a control that asks for a change.
    held: Option<HeldId>,
    tasks: tasks::View,
    task_page: task_page::View,
    models: models::View,
    plans: plans::View,
    simulation: simulation::View,
    /// What a control that a test adds to the tab asks for.
    #[cfg(test)]
    added: Option<alfonso_core::wire::routing_page::AskedChange>,
    /// Part key of a card to place at the top of the page's scroll view on
    /// its first draw, for a scene that pictures a card partway down a tab.
    reveal_part: Option<&'static str>,
}

impl View {
    /// The window goes from the tab or the task at `from` to another, or to
    /// another page. It stays there under a search, and while the window
    /// shows another part of the app.
    fn leave(&mut self, from: &RoutingPlace) {
        match (from.tab, &from.task) {
            (Tab::Tasks, None) => self.tasks.leave(),
            (Tab::Tasks, Some(_)) => self.task_page.leave(),
            (Tab::Models, _) => self.models.leave(),
            (Tab::Plans, _) => self.plans.leave(),
            (Tab::Simulation, _) => self.simulation.leave(),
            (Tab::Advanced, _) => {}
        }
    }
}

/// The module whose settings the page is about.
pub(super) fn module() -> &'static str {
    Op::RoutingSettingsPage.module()
}

/// The settings the four tabs change: the module's own on this computer,
/// for every project.
fn key() -> DraftKey {
    DraftKey::new(module(), Level::User)
}

/// Whether `page` is this module's list of settings, which the tabs stand
/// in place of.
fn is_module(page: &Page) -> bool {
    matches!(page, Page::Module(id) if id == module())
}

/// Whether the page stands: routing serves it, or its draft holds a change
/// that would be lost without it.
pub(super) fn stands(s: &App) -> bool {
    s.data.routing_page.draft().stands()
}

/// Whether window `which` is on one of this module's pages while the page
/// stands. Every setting shows there, and the switch of how far pages go
/// doesn't, at every scope.
pub(super) fn shows_everything(s: &App, which: impl Which) -> bool {
    views(s, which).page.listed_module() == Some(module()) && stands(s)
}

/// The tab window `which` shows. None where no tabs stand: on another
/// page, at a narrower scope than Everywhere, under a search, or while
/// routing doesn't serve the page.
pub(super) fn shown(s: &App, which: impl Which) -> Option<Tab> {
    let own = views(s, which);
    (is_module(&own.page) && own.level == Level::User && query(s, which).is_none() && stands(s))
        .then_some(own.routing.tab)
}

/// Whether window `which` shows one of the four tabs that share the
/// page's own draft, rather than Settings' own list and draft.
pub(super) fn shows_own_draft(s: &App, which: impl Which) -> bool {
    shown(s, which).is_some_and(|tab| tab != Tab::Advanced)
}

/// What the page calls `task`.
pub(crate) fn task_name(s: &App, task: &str) -> String {
    let page = s.data.routing_page.draft().page();
    page.map_or_else(|| task.to_owned(), |page| Names::of(page).task(task))
}

/// The task whose own page is open in window `which`, while the page still
/// has it.
fn open_task(s: &App, which: impl Which) -> Option<&Task> {
    let id = views(s, which).routing.task.as_deref()?;
    let page = s.data.routing_page.draft().page()?;
    words::every_task(page)
        .into_iter()
        .find(|task| task.id == id)
}

/// Whether the page's own draft holds a change that keeps Settings from
/// changing `key`'s draft: one setting is never changed in both at once.
/// The drafts of workspaces and projects stay free.
pub(super) fn locks(s: &App, key: &DraftKey) -> bool {
    *key == self::key() && s.data.routing_page.draft().holds_change()
}

/// Where a window that opens `page` is on this page: on `tab` for the
/// module's own page, and on Advanced for the pages that belong to it.
pub(super) fn place_on(page: &Page, tab: Tab) -> RoutingPlace {
    if page.listed_module() != Some(module()) {
        return RoutingPlace::default();
    }
    RoutingPlace::on(if is_module(page) { tab } else { Tab::Advanced })
}

/// The page keeps a change that routing can't take now, and window
/// `window` opens `page` to come back to it: the tabs stand only under
/// Everywhere, so the window goes there from any other scope.
pub(super) fn reach_kept(s: &mut App, window: WindowId, page: &Page) {
    let kept = is_module(page) && stands(s) && !s.data.routing_page.draft().eligible();
    if kept && views(s, window).level != Level::User {
        set_level(s, window, Level::User);
    }
}

/// Moves window `window` to `to` on the page it shows. What was under way
/// where it was ends, on Advanced as when the person leaves a page.
pub(super) fn put(s: &mut App, window: WindowId, to: RoutingPlace) {
    if views(s, window).routing == to {
        return;
    }
    leave_page(s, window);
    let own = views_mut(s, window);
    arrive(own, to);
    own.picked = None;
    own.anchor = None;
    own.reveal = None;
    own.pending = None;
    s.wake_for_poll();
}

/// `own` shows `to` from now on.
pub(super) fn arrive(own: &mut Views, to: RoutingPlace) {
    let from = std::mem::replace(&mut own.routing, to);
    own.routing_page.leave(&from);
}

/// The person goes to `to` in window `window`: another tab, a task's page
/// or back from it. Each is a step in the window's history.
pub(super) fn go_to(s: &mut App, window: WindowId, pane: u64, to: RoutingPlace, tx: &mut Tx) {
    super::clear_restoring_page(s, window);
    if views(s, window).routing == to {
        return;
    }
    super::places::keep(s, window);
    // What a save said stands until the next press on one of the four
    // tabs, so going to Advanced leaves it.
    if to.tab != Tab::Advanced {
        presses::pressed(s, window);
    }
    put(s, window, to);
    tx.scroll_to_instant(scroll(pane, "page"), 0., 0.);
}

/// Opens the page of the task `id`, from any tab.
fn go_to_task(s: &mut App, pane: u64, id: &str, tx: &mut Tx) {
    leave_for(s, pane, RoutingPlace::task(id), tx);
}

/// From a task's page back to every task.
fn go_to_tasks(s: &mut App, pane: u64, tx: &mut Tx) {
    leave_for(s, pane, RoutingPlace::on(Tab::Tasks), tx);
}

/// A press on one of the four tabs that goes to `to`. The control pressed
/// goes with what it stood on, so the pane takes the keyboard.
fn leave_for(s: &mut App, pane: u64, to: RoutingPlace, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if shows_own_draft(s, window) {
        go_to(s, window, pane, to, tx);
        crate::ui::focus(tx, crate::holder::pane_key(pane));
    }
}

/// Tells the page what each window shows of it, at every poll before its
/// requests go out.
pub(super) fn sync(s: &mut App) {
    for window in s.windows.ids() {
        task_page::sync(s, window);
        let sight = sight(s, window);
        source::look(s, window, sight);
        if views(s, window).routing_page.all_changes && !s.data.routing_page.draft().holds_change()
        {
            views_mut(s, window).routing_page.all_changes = false;
        }
    }
}

/// What window `window` shows of the four tabs, or None of them.
fn sight(s: &App, window: WindowId) -> Option<Sight> {
    let tab = shown(s, window).filter(|_| shows_settings(s, window))?;
    let own = &views(s, window).routing_page;
    Some(match tab {
        Tab::Advanced => return None,
        Tab::Models | Tab::Plans => Sight {
            tab: Some(tab),
            ..Sight::default()
        },
        Tab::Simulation => Sight {
            order: None,
            job: own
                .simulation
                .job(s.data.routing_page.draft().page().map(|page| &**page)),
            tab: Some(tab),
        },
        Tab::Tasks => open_task(s, window).map_or(
            Sight {
                tab: Some(tab),
                ..Sight::default()
            },
            |task| Sight {
                order: follows_order(task).then(|| task.id.clone()),
                job: own.task_page.job(task),
                tab: Some(tab),
            },
        ),
    })
}

/// Says that settings were saved, once, in the window the person is in.
/// The page's own bar shows it too, but the page may be gone by then.
pub(super) fn speak(s: &mut App, tx: &mut Tx) {
    let page = Shown::peek(&s.data.routing_page);
    let saved = match page.save().says(page.draft()) {
        Some(Says::Saved(when)) => Some(*when),
        _ => None,
    };
    if Shown::peek(&s.panes.settings).routing_saved == saved {
        return;
    }
    let active = |window: WindowId| *s.windows.get(window).window_active;
    let here = s.windows.id_of(tx.window_key());
    if saved.is_some() && !active(here) && s.windows.ids().into_iter().any(active) {
        return;
    }
    let state = Shown::quiet(&mut s.panes.settings);
    state.routing_saved = saved;
    let Some(when) = saved else {
        return;
    };
    let said = saved_words(s, when);
    #[cfg(test)]
    Shown::quiet(&mut s.panes.settings)
        .routing_spoken
        .push((here, said.clone()));
    tx.announce(said, LiveRegion::Polite);
}

/// What the bar says about settings that were saved. Where they aren't in
/// use yet, it is in the words Settings has for that.
fn saved_words(s: &App, when: TakesEffect) -> String {
    let apply = match when {
        TakesEffect::AtOnce => return words::SAVED.to_owned(),
        TakesEffect::AfterRestart => "daemon_restart",
        TakesEffect::AtNextStart => "next_supervision",
    };
    rows::apply_label(apply, &title(s)).map_or_else(
        || words::SAVED.to_owned(),
        |when| words::saved_for_later(&when),
    )
}

/// What the page is called: as the list of modules names it, also once the
/// module has gone from it.
pub(super) fn title(s: &App) -> String {
    let names = &s.data.module_names;
    match rules::module_row(&s.data.settings, module()) {
        Some(row) => rules::module_title(row, names),
        None => names
            .display_name(module())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(words::TITLE)
            .to_owned(),
    }
}

/// The key of part `part` of the page in pane `pane`.
fn part_key(pane: u64, part: &str) -> String {
    format!("settings-routing-page-{pane}-{part}")
}

/// The page at `tab`: the row of tabs, and under it the tab's own content.
pub(super) fn page(s: &InWindow, pane: u64, fit: Fit, tab: Tab) -> El {
    col()
        .key(part_key(pane, "page"))
        .w_full()
        .min_w(0.)
        .child(tabs::strip(s, pane, tab))
        .child(if tab == Tab::Advanced {
            advanced::page(s, pane, fit)
        } else {
            own_draft(s, pane, fit, tab)
        })
}

/// One of the four tabs that share the page's draft, or what stands there
/// until the page was read once.
fn own_draft(s: &InWindow, pane: u64, fit: Fit, tab: Tab) -> El {
    let p = &s.palette;
    let draft = s.data.routing_page.draft();
    let Some(page) = draft.page() else {
        return match draft.off() {
            Some(Off::ReadFailed(failed)) => read_failed(s, pane, failed),
            _ => {
                // The poll asks for the page once it sees a window here.
                s.wake_for_poll();
                super::notice(s, pane, words::READING)
            }
        };
    };
    let names = &source::names(s, page);
    let content = match (tab, open_task(s, s.id())) {
        (Tab::Tasks, Some(task)) => task_page::page(s, pane, fit, names, task),
        (Tab::Tasks, None) => tasks::page(s, pane, fit, names, page),
        (Tab::Models, _) => models::page(s, pane, fit, names, page),
        (Tab::Plans, _) => plans::page(s, pane, fit, names, page),
        (Tab::Simulation, _) => simulation::page(s, pane, fit, names, page),
        (Tab::Advanced, _) => el(),
    };
    col()
        .w_full()
        .min_w(0.)
        .children(presses::advanced_in_use(&s.data).then(|| {
            note(words::FINISH_IN_ADVANCED, p)
                .key(part_key(pane, "locked"))
                .mb(CARD_GAP)
        }))
        .children(keys_withheld::notice(s, pane, page).map(|notice| notice.mb(CARD_GAP)))
        .children(paid_choice::card(s, pane, names).map(|card| card.mb(CARD_GAP)))
        .child(content.key(part_key(pane, "content")))
        .children(added(s, pane))
        .on_mount(move |s: &mut App, tx: &mut Tx| {
            let window = s.windows.id_of(tx.window_key());
            let Some(part) = views_mut(s, window).routing_page.reveal_part.take() else {
                return;
            };
            tx.instant();
            tx.scroll_key_to(part_key(pane, part), 0.);
        })
}

#[cfg(not(test))]
fn added(_: &InWindow, _: u64) -> Option<El> {
    None
}

#[cfg(test)]
fn added(s: &InWindow, pane: u64) -> Option<El> {
    let change = views(s, s.id()).routing_page.added.clone()?;
    let face = el().size(80., 24.).focusable(true).focus_on_press();
    Some(asks::asks(pane, "added", face, change))
}

/// The page couldn't be read at all.
fn read_failed(s: &InWindow, pane: u64, failed: RequestId) -> El {
    col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(super::notice(s, pane, words::READ_FAILED))
        .child(row().child(try_again(&s.palette, pane, failed)))
}

/// Try again, for the request that failed.
fn try_again(p: &Palette, pane: u64, failed: RequestId) -> El {
    fields::activate(
        fields::command(p, words::TRY_AGAIN, Weight::Plain, Size::Form, true),
        part_key(pane, "again"),
        move |s: &mut App, tx| {
            presses::try_again(s, tx.window_key(), failed);
            crate::ui::focus(tx, crate::holder::pane_key(pane));
        },
    )
}

/// `face` as a control that takes no press now. While the page takes none
/// for a moment, as during a save or until a reply comes, a control that has
/// the keyboard keeps it: a disabled one would hand it to the next control,
/// which the person's next key would then press. One that is `locked` never
/// has it.
fn unpressable(face: El, locked: bool) -> El {
    let face = face.cursor(Cursor::Default);
    if locked {
        face.disabled(true)
    } else {
        face.disabled(false)
            .focusable(true)
            .keyboard_focus_only()
            .aria_disabled(true)
    }
}

/// A white card.
fn card(p: &Palette) -> El {
    col()
        .w_full()
        .min_w(0.)
        .px(CARD_PAD_X)
        .py(CARD_PAD_Y)
        .radius(RADIUS_PANEL)
        .fill(p.raised)
        .border(1., p.rule)
        .border_layout()
}

/// Words in `style` and `ink` that wrap within their row.
fn wrapping(said: impl Into<String>, style: TextStyle, ink: Color) -> El {
    text(said.into())
        .font(style)
        .color(ink)
        .min_w(0.)
        .wrap_anywhere()
}

/// A card's heading.
fn heading(said: &str, p: &Palette) -> El {
    wrapping(said, HEADING, p.ink).role("heading").label(said)
}

/// The quieter line under a heading.
fn sub(said: impl Into<String>, p: &Palette) -> El {
    wrapping(said, BODY, p.ink_3)
}

/// What a tab about the plans says while nobody has signed in to one, with
/// the way to do so.
fn no_plan(pane: u64, said: &str, p: &Palette) -> El {
    col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(sub(said, p))
        .child(row().child(fields::activate(
            fields::command(p, words::OPEN_SIGN_INS, Weight::Plain, Size::Form, true),
            part_key(pane, "open-sign-ins"),
            |s, tx| {
                s.press_view(crate::panes::sign_ins::TITLE, tx);
            },
        )))
}

/// A link that does `press`.
fn link(
    pane: u64,
    part: &str,
    said: &str,
    p: &Palette,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    fields::activate(link_face(said, BASE, p), part_key(pane, part), press)
}

/// A link with its words in `style`, before it does anything.
fn link_face(said: &str, style: TextStyle, p: &Palette) -> El {
    link_look(said, style, p)
        .role("link")
        .label(said)
        .focusable(true)
        .cursor(Cursor::Pointer)
}

/// What a link looks like, and so the room it takes.
fn link_look(said: &str, style: TextStyle, p: &Palette) -> El {
    row()
        .px(LINK_PAD_X)
        .py(S4)
        .radius(RADIUS_CHIP)
        .min_w(0.)
        .shrink()
        .child(wrapping(said, style, p.link_ink).shrink().a11y_hidden())
}

/// The colour of `model`, the same on every tab as long as the page is
/// open. It never says anything alone: the model's name stands beside it.
fn tint(s: &App, model: &str) -> Color {
    let p = &s.palette;
    let h = p.hues;
    let hues = [h.yellow, h.cyan, h.green, h.blue, h.magenta, h.red];
    let hue = |at: usize| hues.get(at).map(|hue| hue.color());
    match s.data.routing_page.colours().of(model) {
        Colour::Hue(at) => hue(at),
        Colour::Pale(at) => hue(at).map(|hue| hue.alpha(PALE)),
        Colour::Grey => None,
    }
    .unwrap_or(p.ink_4)
}

/// A model's colour dot. The words after it stand [`DOT_GAP`] away.
fn dot(colour: Color) -> El {
    el().size(DOT, DOT)
        .radius(DOT_RADIUS)
        .fill(colour)
        .a11y_hidden()
}
