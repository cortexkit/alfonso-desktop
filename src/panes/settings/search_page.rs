//! The page of a search's matches. Each match is a destination: Settings'
//! own pages and controls, every module's page, and every setting and
//! named map entry at every depth (core's
//! [`alfonso_core::panes::settings::search`]). Return or a press opens where
//! it leads, one step in the window's history, so Back finds the search as
//! typed with that match picked. Nothing is changed, reviewed or discarded
//! from here.
//!
//! The search reads the window's own scope. A match that scope can't
//! change says which scope can and never opens at a wider one by itself:
//! its first Return or press puts the keyboard on the link to Everywhere or
//! the button that picks a scope, and only that control moves the window.

use std::rc::Rc;

use alfonso_core::panes::settings::navigation::{Anchor, Tab};
use alfonso_core::panes::settings::search::{self, Found, Goal, Reach, Results};
use alfonso_core::panes::settings::{self as rules, Page, editing, forms, rows, words};
use alfonso_core::wire::settings::{DraftKey, Level, Schema};
use rune::{Cursor, El, GrowthSpec, HasPopup, Tx, col, row};

use super::toolbar::styled;
use super::{
    Edge, fields, frame, go, go_on, note, pages, pick_key, places, query, scroll, set_level, views,
    views_mut,
};
use crate::source::settings_reads::Driver;
use crate::state::{App, InWindow, WindowId};
use crate::ui::icon;
use crate::ui::scale::{
    HEADING, LABEL, META, RADIUS_CHIP, S2, S4, S8, S12, S16, SETTINGS_ROW_MIN, TEXT, TITLE,
};

/// How tall a match's row is taken to be before it is laid out.
const ROW_PITCH: f32 = 62.;

/// What a window's search was built from: when none of it changes, a
/// redraw neither walks every module's settings again nor looks through
/// the model catalog.
#[derive(Clone, PartialEq)]
struct Built {
    settings: u64,
    reads: u64,
    names: u64,
    level: Level,
    /// Whether this window may request the model catalog and whether the
    /// desktop is connected to the daemon.
    asks: (bool, bool),
    /// What Appearance & input's controls hold, which their matches say.
    app: String,
    /// What the Remote Builds rule lets the search find.
    shows: rules::Visibility,
}

/// The search last drawn, kept while what it was built from and the
/// words searched for stay the same.
pub(super) struct Cache {
    built: Built,
    index: Rc<search::Index>,
    query: String,
    results: Rc<Results>,
    /// Counts each new set of results, so the list knows its rows changed.
    version: u64,
}

impl Built {
    fn of(s: &App, window: WindowId) -> Self {
        let input = &s.input;
        Self {
            settings: crate::shown::Shown::version(&s.data.settings),
            reads: Driver::reads_version(&s.data),
            names: crate::shown::Shown::version(&s.data.module_names),
            level: views(s, window).level.clone(),
            asks: (
                !s.windows.get(window).gate.looks_only(),
                s.data.link.is_connected(),
            ),
            app: format!(
                "{:?} {:?} {:?} {:?} {:?} {} {:?}",
                s.appearance.theme,
                s.appearance.accent,
                super::app_icon::offered(s),
                input.keys(),
                input.microphone,
                s.panes.settings.input_mac,
                super::own_pages(s)
            ),
            shows: super::visibility(s),
        }
    }
}

/// What window `window`'s search finds now, and the version of those
/// results. None while its search box holds no words.
pub(super) fn results(s: &App, window: WindowId) -> Option<(Rc<Results>, u64)> {
    let query = query(s, window)?;
    let built = Built::of(s, window);
    let mut cache = views(s, window).search_cache.borrow_mut();
    if let Some(held) = cache.as_mut().filter(|held| held.built == built) {
        if held.query != query {
            held.results = Rc::new(held.index.find(&query));
            held.query = query;
            held.version += 1;
        }
        return Some((held.results.clone(), held.version));
    }
    let level = built.level.clone();
    let input = &s.input;
    let index = Rc::new(search::index_visible(
        &search::Sources {
            state: &s.data.settings,
            reads: Driver::level_reads(&s.data),
            names: &s.data.module_names,
            level: &level,
            catalog: Driver::search_catalog(s, window),
            app: search::AppValues {
                theme: s.appearance.theme,
                accent: s.appearance.accent,
                icon: super::app_icon::offered(s),
                keys: input.keys(),
                microphone: input.microphone.as_deref(),
                mac: s.panes.settings.input_mac,
                own: super::own_pages(s),
            },
        },
        built.shows,
    ));
    let results = Rc::new(index.find(&query));
    let version = cache.as_ref().map_or(0, |held| held.version + 1);
    *cache = Some(Cache {
        built,
        index,
        query,
        results: results.clone(),
        version,
    });
    Some((results, version))
}

/// Where the match the window holds as `anchor` stands among its search's
/// matches now.
pub(super) fn position(s: &App, window: WindowId, anchor: &Anchor) -> Option<usize> {
    let (results, _) = results(s, window)?;
    results
        .found
        .iter()
        .position(|found| found.goal.anchor() == *anchor)
}

/// The page under the search box while it holds words: the matches, with
/// what may be missing from them said over them, or in their place.
pub(super) fn page(s: &InWindow, pane: u64) -> El {
    let p = &s.palette;
    let window = s.id();
    let Some((results, version)) = results(s, window) else {
        return col();
    };
    // The settings of the modules the search still needs read, at the
    // window's scope; the poll asks for each once per search.
    let level = &views(s, window).level;
    views(s, window).record_search(
        s,
        results
            .wanted
            .iter()
            .map(|module| DraftKey::new(module, level.clone()))
            .collect(),
    );
    let found = !results.found.is_empty();
    col()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .children(found.then(|| {
            row()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .center_y()
                .child(
                    styled(words::SEARCH_MATCHES, HEADING, p.ink)
                        .role("heading")
                        .min_w(0.)
                        .grow(1.)
                        .shrink()
                        .wrap_anywhere(),
                )
                .child(
                    styled(words::ALL_LEVELS, META, p.ink_2)
                        .px(S8)
                        .py(S2)
                        .radius(RADIUS_CHIP)
                        .fill(p.sheet_2),
                )
        }))
        .children(results.notes().iter().map(|why| note(why, p)))
        .children(found.then(|| list(s, pane, results.clone(), version)))
}

/// The matches, built only near sight.
fn list(s: &InWindow, pane: u64, results: Rc<Results>, version: u64) -> El {
    let window = s.id();
    let count = results.found.len();
    col()
        .key(pages::list_key(pane, "search"))
        .w_full()
        .min_w(0.)
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            ROW_PITCH,
            move |_: &App, i| pick_key(pane, i).into(),
            move |s, i| {
                #[cfg(test)]
                crate::screen_tests::kept_rows::List::Settings.built();
                frame(
                    match_row(s, window, pane, &results.found[i], i),
                    Edge::at(i, count),
                    &s.palette,
                )
            },
        )
        .virtual_rows_version(format!("search#{version}"))
}

/// The key of the link or button at the end of the `at`th match.
pub(super) fn action_key(pane: u64, at: usize) -> String {
    format!("settings-found-action-{pane}-{at}")
}

/// What a match says, under its parents, when the window's scope can't
/// change it.
fn scope_words(reach: &Reach) -> Option<&'static str> {
    match reach {
        Reach::Here => None,
        Reach::Everywhere => Some(words::CHANGE_UNDER_EVERYWHERE),
        Reach::Choose { why, .. } | Reach::Nowhere(why) => Some(why),
    }
}

/// One match: its title, its parents, why the window's scope can't change
/// it, and at its end a few words about its value and a chevron, or the
/// control that moves to a scope that can.
fn match_row(s: &App, window: WindowId, pane: u64, found: &Found, at: usize) -> El {
    let p = &s.palette;
    let anchor = found.goal.anchor();
    let picked = views(s, window).anchor.as_ref() == Some(&anchor);
    let trail = found.trail.join(" / ");
    let scope = scope_words(&found.reach);
    let spoken = [
        Some(found.title.as_str()),
        Some(trail.as_str()),
        found
            .summary
            .as_deref()
            .filter(|_| found.reach == Reach::Here),
        scope,
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ");
    let named = col()
        .min_w(0.)
        .grow(1.)
        .shrink()
        .gap(S4)
        .child(styled(&found.title, TITLE, p.ink).min_w(0.).wrap_anywhere())
        .child(styled(trail, TEXT, p.ink_2).min_w(0.).wrap_anywhere())
        .children(scope.map(|why| styled(why, TEXT, p.ink_3).min_w(0.).wrap_anywhere()));
    let end = match &found.reach {
        Reach::Here => Some(
            row()
                .min_w(0.)
                .shrink()
                .gap(S8)
                .center_y()
                .a11y_hidden()
                .children(
                    found
                        .summary
                        .as_ref()
                        .map(|summary| styled(summary, TEXT, p.ink).min_w(0.).shrink().truncate()),
                )
                .child(icon(&crate::icons::CHEVRON_RIGHT, 14., p.ink_3)),
        ),
        Reach::Everywhere => Some(everywhere_link(s, pane, found, at)),
        Reach::Choose { .. } => Some(choose_button(s, window, pane, found, at)),
        Reach::Nowhere(_) => None,
    };
    // A folded pane's rows keep less room around their words.
    let (across, down) = super::row_room(pane);
    row()
        .role("link")
        .label(spoken)
        .cursor(Cursor::Pointer)
        .w_full()
        .min_w(0.)
        .min_h(SETTINGS_ROW_MIN)
        .px(across)
        .py(down)
        .gap(S16)
        .center_y()
        .hover_fill(p.sheet_2)
        .child(named)
        .children(end)
        .on_press(move |s: &mut App, tx: &mut Tx| press(s, pane, &anchor, tx))
        .focus_selected(picked)
}

/// The link at the end of a match only Everywhere can change.
fn everywhere_link(s: &App, pane: u64, found: &Found, at: usize) -> El {
    let p = &s.palette;
    let anchor = found.goal.anchor();
    fields::activate(
        styled(words::VIEW_EVERYWHERE, LABEL, p.link_ink)
            .role("link")
            .label(format!("{}, {}", words::VIEW_EVERYWHERE, found.title))
            .focusable(true)
            .cursor(Cursor::Pointer),
        action_key(pane, at),
        move |s: &mut App, tx| switch(s, pane, &anchor, Level::User, tx),
    )
}

/// The button at the end of a match other scopes change: it opens the
/// scope picker with only those scopes to pick.
fn choose_button(s: &App, window: WindowId, pane: u64, found: &Found, at: usize) -> El {
    let p = &s.palette;
    let key = action_key(pane, at);
    let open = crate::ui::picker::open_from(s, window, &key);
    let anchor = found.goal.anchor();
    let button = key.clone();
    fields::activate(
        fields::action(words::CHOOSE_SCOPE, p)
            .label(format!("{}, {}", words::CHOOSE_SCOPE, found.title))
            .has_popup(HasPopup::Listbox)
            .expanded(open)
            .controls(crate::ui::picker::PANEL),
        key,
        move |s: &mut App, tx| {
            let window = s.windows.id_of(tx.window_key());
            if let Some(Reach::Choose { eligible, .. }) =
                current(s, window, &anchor).map(|found| found.reach)
            {
                super::scope_picker::choose(s, pane, button.clone(), anchor.clone(), eligible, tx);
            }
        },
    )
}

/// The match the window holds as `anchor` among its search's matches now,
/// if its search still shows it.
fn current(s: &App, window: WindowId, anchor: &Anchor) -> Option<Found> {
    let (results, _) = results(s, window)?;
    results
        .found
        .iter()
        .find(|found| found.goal.anchor() == *anchor)
        .cloned()
}

/// Picks the `at`th match and brings it into sight. Moving the pick is no
/// step in the window's history.
fn pick(s: &mut App, pane: u64, window: WindowId, at: usize, anchor: Anchor, tx: &mut Tx) {
    let own = views_mut(s, window);
    own.picked = Some(at);
    own.anchor = Some(anchor);
    tx.scroll_into_view_in(scroll(pane, "page"), pick_key(pane, at));
}

/// A press on the match the window holds as `anchor`: it is picked and
/// acted on as Return acts on it.
fn press(s: &mut App, pane: u64, anchor: &Anchor, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if let Some(at) = position(s, window, anchor) {
        act(s, pane, window, at, tx);
    }
}

/// Return or a press on the `at`th match: a match the window's scope can
/// change opens; one it can't puts the keyboard on the control that moves
/// to a scope that can, and changes nothing else.
fn act(s: &mut App, pane: u64, window: WindowId, at: usize, tx: &mut Tx) {
    let Some(found) = results(s, window).and_then(|(results, _)| results.found.get(at).cloned())
    else {
        return;
    };
    pick(s, pane, window, at, found.goal.anchor(), tx);
    match found.reach {
        Reach::Here => open(s, pane, window, &found, None, tx),
        Reach::Everywhere | Reach::Choose { .. } => {
            crate::ui::focus_when_shown(tx, action_key(pane, at));
        }
        Reach::Nowhere(_) => {}
    }
}

/// Up, Down and Return on the pane while its window's search shows: the
/// pick moves among the matches as they are now, found by identity, and
/// Return acts on the match picked.
pub(super) fn key(s: &mut App, pane: u64, key: rules::Key, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let Some((results, _)) = results(s, window) else {
        return false;
    };
    let picked = views(s, window).anchor.as_ref().and_then(|anchor| {
        results
            .found
            .iter()
            .position(|found| found.goal.anchor() == *anchor)
    });
    match key {
        rules::Key::Enter => {
            if let Some(at) = picked
                && !tx.key_repeat()
            {
                act(s, pane, window, at, tx);
            }
            true
        }
        rules::Key::Up | rules::Key::Down => {
            let Some(next) = rules::step_row(picked, key, results.found.len()) else {
                return false;
            };
            pick(s, pane, window, next, results.found[next].goal.anchor(), tx);
            true
        }
        _ => false,
    }
}

/// A new query starts with no pick, so Return opens the first match. A
/// refresh that removed a pick must not substitute a different match.
pub(super) fn enter(s: &mut App, pane: u64, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let Some((results, _)) = results(s, window) else {
        return false;
    };
    if !tx.key_repeat() {
        let picked = match &views(s, window).anchor {
            Some(anchor) => results
                .found
                .iter()
                .position(|found| found.goal.anchor() == *anchor),
            None => (!results.found.is_empty()).then_some(0),
        };
        if let Some(at) = picked {
            act(s, pane, window, at, tx);
        }
    }
    true
}

/// The person moved to `level` for the match the window holds as `anchor`,
/// by its link to Everywhere or by picking a scope that can change it: the
/// window switches there and opens the match as one step. Nothing happens
/// when the search no longer shows the match, or `level` can't change it.
pub(super) fn switch(s: &mut App, pane: u64, anchor: &Anchor, level: Level, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(found) = current(s, window, anchor) else {
        return;
    };
    let allowed = match &found.reach {
        Reach::Everywhere => level == Level::User,
        Reach::Choose { eligible, .. } => eligible.allows(&level),
        Reach::Here | Reach::Nowhere(_) => false,
    };
    if allowed {
        open(s, pane, window, &found, Some(level), tx);
    }
}

/// Opens what `found` leads to in window `window`, at `level` when the
/// person picked one, else at the window's scope: one step in the window's
/// history, so Back shows the search as typed with this match picked. A
/// setting deeper than the switch shows is revealed on its page; the
/// switch stays.
fn open(
    s: &mut App,
    pane: u64,
    window: WindowId,
    found: &Found,
    level: Option<Level>,
    tx: &mut Tx,
) {
    // A match found before the Remote Builds rule hid it opens nothing.
    let module = match &found.goal {
        Goal::Page(page) => page.listed_module(),
        Goal::Setting { module, .. } => Some(module.as_str()),
        Goal::Control(_) => None,
    };
    if let Some(module) = module {
        super::settle_proof(s, module);
    }
    let state = &s.data.settings;
    if !super::visibility(s).goal_allowed(state, &found.goal)
        && rules::Visibility::new(true).goal_allowed(state, &found.goal)
    {
        return;
    }
    let anchor = found.goal.anchor();
    let began = views(s, window).page.clone();
    if views(s, window).anchor.as_ref() != Some(&anchor) {
        views_mut(s, window).anchor = Some(anchor.clone());
    }
    // The search as it is, with this match picked, is the place Back
    // returns to.
    places::keep(s, window);
    if let Some(level) = level
        && views(s, window).level != level
    {
        set_level(s, window, level);
    }
    match &found.goal {
        Goal::Page(page) => go(s, pane, page.clone(), tx),
        Goal::Control(control) => {
            go(s, pane, Page::Appearance, tx);
            let key = super::appearance::control_key(s, pane, *control);
            places::reveal_control(s, window, pane, key.clone(), tx);
            crate::ui::focus_when_shown(tx, key);
        }
        Goal::Setting { module, path } => setting(s, pane, window, module, path, tx),
    }
    // Going to a match on the page the search began on still leaves the
    // window at that match, so the step isn't taken for a search emptied.
    if views(s, window).page == began && views(s, window).anchor.is_none() {
        views_mut(s, window).anchor = Some(anchor);
    }
}

fn schema<'a>(s: &'a App, module: &str) -> Option<&'a Schema> {
    s.data.settings.schemas.get(module)?.as_ref().ok()
}

/// Opens the setting at `path`: its own page when its values have one;
/// else the page that shows it, with the map entries on the way to it
/// open, the setting revealed, in sight and, where it has a control,
/// holding the keyboard. A setting of AI Model Routing shows on its
/// Advanced tab, whichever tab the window was at.
pub(super) fn setting(
    s: &mut App,
    pane: u64,
    window: WindowId,
    module: &str,
    path: &str,
    tx: &mut Tx,
) {
    let Some(schema) = schema(s, module) else {
        go_on(s, pane, Page::Module(module.into()), Tab::Advanced, tx);
        return;
    };
    let field = editing::known_field(schema, path);
    let own_page = field.is_some_and(|field| !field.pointer.is_empty() && rows::opens_page(field));
    let control = field.is_some_and(|field| {
        matches!(
            forms::form(field, forms::Position::Row),
            forms::Form::Scalar(_) | forms::Form::Json | forms::Form::Key
        )
    });
    let owner = rows::owner_page(schema, path).map(str::to_owned);
    let entries = open_along(schema, owner.as_deref(), path);
    let reveal = Some(Anchor {
        module: module.into(),
        path: path.into(),
    });
    if own_page {
        go(s, pane, Page::Values(module.into(), path.into()), tx);
        views_mut(s, window).reveal = reveal;
        return;
    }
    if let Some(owner) = owner {
        go(s, pane, Page::Values(module.into(), owner), tx);
        let key = DraftKey::new(module, views(s, window).level.clone());
        let focus = control || entries.last().is_some_and(|entry| entry == path);
        let own = views_mut(s, window);
        own.open_entries
            .extend(entries.into_iter().map(|entry| (key.clone(), entry)));
        own.anchor = reveal.clone();
        own.reveal = reveal;
        places::reveal(s, window, pane, focus, tx);
        return;
    }
    go_on(s, pane, Page::Module(module.into()), Tab::Advanced, tx);
    views_mut(s, window).reveal = reveal;
    let rows = pages::pick_rows(s, window);
    if let Some(at) = rows
        .iter()
        .position(|row| rules::depth::holds(row.path(), Some(path)))
    {
        let anchor = rows[at].anchor();
        let own = views_mut(s, window);
        own.picked = Some(at);
        own.anchor = Some(anchor);
        // Usually another page is still drawn, on which the row has no place.
        places::reveal(s, window, pane, false, tx);
    }
    if control {
        crate::ui::focus_when_shown(tx, fields::control_key(pane, path));
    }
}

/// The entries of maps on the way from the page of the setting at `owner`
/// to `path`, `path` itself included, that open in place: each is opened
/// so the setting shows.
fn open_along(schema: &Schema, owner: Option<&str>, path: &str) -> Vec<String> {
    let Some(owner) = owner else {
        return Vec::new();
    };
    path.match_indices('/')
        .map(|(at, _)| &path[..at])
        .chain(std::iter::once(path))
        .filter(|prefix| {
            prefix.len() > owner.len()
                && rules::depth::holds(owner, Some(prefix))
                && rows::map_key(schema, prefix)
                && editing::known_field(schema, prefix).is_some_and(|field| {
                    matches!(
                        forms::form(field, forms::Position::Row),
                        forms::Form::Object | forms::Form::Switches
                    )
                })
        })
        .map(str::to_owned)
        .collect()
}
