//! The scope picker at the end of a module page's title: where the page's
//! settings are read and changed. Its choices and their names are core's
//! (`alfonso_core::panes::settings::scope`); this draws its button, opens
//! the window's searchable picker under it, and keeps an open picker's
//! choices current as the project registry is read again.

use alfonso_core::panes::settings::navigation::Anchor;
use alfonso_core::panes::settings::search::Eligible;
use alfonso_core::panes::settings::{scope as rules, words};
use alfonso_core::wire::settings::Level;
use rune::{Align, Cursor, El, HasPopup, Tx};

use super::{select_level, settings_pane, views, views_mut};
use crate::icons;
use crate::source::settings_reads::Driver;
use crate::state::{App, InWindow, Which};
use crate::ui::icon;
use crate::ui::picker::{self, Lead, Opened, Words};
use crate::ui::scale::SETTINGS_SCOPE_WIDTH;

/// The least a scope button takes across, so switching between short names
/// doesn't move the title beside it; a narrow pane's button takes less.
const BUTTON_MIN: f32 = 132.;
const BUTTON_MIN_FOLDED: f32 = 125.;

/// The scope button's key, which the picker hangs under.
pub(super) fn key(pane: u64) -> String {
    format!("settings-level-{pane}")
}

/// Whether window `which` has its scope picker open, under the page's
/// scope button or a search match's: only then does the window ask for the
/// project registry on its behalf.
pub(super) fn open_in(s: &App, which: impl Which) -> bool {
    let window = s.windows.id_of(which);
    settings_pane(s, window).is_some_and(|pane| picker::open_from(s, window, &key(pane)))
        || views(s, window)
            .choosing
            .as_ref()
            .is_some_and(|choosing| picker::open_from(s, window, &choosing.button))
}

/// A search's match that only other scopes can change, whose button opened
/// the scope picker: the picker offers only the scopes of `eligible`, and
/// picking one opens the match there.
#[derive(Clone)]
pub(super) struct Choosing {
    /// The key of the button the picker hangs under.
    pub(super) button: String,
    /// The match, as the window holds it.
    pub(super) anchor: Anchor,
    pub(super) eligible: Eligible,
}

fn choices(s: &App) -> Vec<rules::Choice> {
    let (registry, failed) = Driver::level_registry(&s.data);
    rules::choices(registry, failed)
}

fn opened_from(s: &App, which: impl Which) -> Option<(&str, &str)> {
    views(s, which)
        .opened_from
        .as_ref()
        .map(|(id, name)| (id.as_str(), name.as_str()))
}

/// `level` as the button over window `which`'s page names it, for the
/// foot under the page to say where a draft is saved in the same words.
pub(super) fn label(s: &App, which: impl Which, level: &Level) -> String {
    rules::button_label(&choices(s), level, opened_from(s, which))
}

/// The button over a module's page that names its scope and opens the
/// picker. `folded` while the list of pages is folded away.
pub(super) fn button(s: &InWindow, pane: u64, folded: bool) -> El {
    let p = &s.palette;
    let window = s.id();
    let level = &views(s, window).level;
    let choices = choices(s);
    let label = rules::button_label(&choices, level, opened_from(s, window));
    let spoken = rules::spoken(&choices, level, opened_from(s, window));
    let glyph = if *level == Level::User {
        &icons::GLOBE
    } else {
        &icons::FOLDER
    };
    let open = picker::open_from(s, window, &key(pane));
    let face = super::toolbar::outline(glyph, &label, p)
        // The button keeps its words whole beside a long title, up to the
        // width of the list it opens; past that its words are cut short.
        .min_w(if folded {
            BUTTON_MIN_FOLDED
        } else {
            BUTTON_MIN
        })
        .max_w(SETTINGS_SCOPE_WIDTH)
        .shrink_by(0.)
        .child(icon(&icons::CHEVRON_DOWN, 13., p.ink_3).a11y_hidden())
        .label(spoken)
        .has_popup(HasPopup::Listbox)
        .expanded(open)
        .controls(picker::PANEL)
        .cursor(Cursor::Pointer);
    super::fields::activate_with(
        face,
        key(pane),
        move |s, tx| open_picker(s, pane, tx),
        move |s, ev, tx| {
            // Down opens the list as a picker's own button does.
            if ev.key != rune::Key::Down || ev.mods != rune::Mods::default() {
                return false;
            }
            if !tx.key_repeat() {
                open_picker(s, pane, tx);
            }
            true
        },
    )
}

/// The picker for window `which` as its choices are now: Everywhere, then
/// each workspace with its projects indented under it. A pick names the
/// level it stands for, never its place in a list a later read may change.
/// Opened for a search's match (`choosing`), it hangs under the match's
/// button, a scope that can't change the match can't be picked, and a pick
/// opens the match there.
fn picker_of(
    s: &App,
    which: impl Which,
    pane: u64,
    choices: &[rules::Choice],
    choosing: Option<&Choosing>,
) -> Opened {
    let level = &views(s, which).level;
    let picked = choices
        .iter()
        .position(|choice| choice.level.as_ref() == Some(level));
    let rows = choices
        .iter()
        .map(|choice| picker::Row {
            line: None,
            label: choice.label.clone(),
            lead: match choice.kind {
                rules::Kind::Everywhere => Lead::Mark(&icons::GLOBE),
                rules::Kind::Workspace => Lead::Named {
                    kind: words::WORKSPACE_KIND,
                    parent: None,
                },
                rules::Kind::Project => Lead::Named {
                    kind: words::PROJECT_KIND,
                    parent: choice.parent.clone(),
                },
                rules::Kind::Notice => Lead::Mark(&icons::INFO),
            },
            mark: choice.why.clone().or_else(|| {
                let level = choice.level.as_ref()?;
                choosing
                    .filter(|choosing| !choosing.eligible.allows(level))
                    .map(|_| words::SCOPE_CANT_CHANGE.to_owned())
            }),
        })
        .collect();
    let levels: Vec<Option<Level>> = choices.iter().map(|choice| choice.level.clone()).collect();
    let anchor = choosing.map(|choosing| choosing.anchor.clone());
    Opened::new(
        choosing.map_or_else(|| key(pane), |choosing| choosing.button.clone()),
        Words {
            list: words::SCOPES,
            find: words::FIND_SCOPE,
            none: words::NO_SCOPE_MATCHES,
        },
        rows,
        picked,
        move |s, at, tx| {
            let Some(Some(level)) = levels.get(at) else {
                return;
            };
            match &anchor {
                Some(anchor) => super::search_page::switch(s, pane, anchor, level.clone(), tx),
                None => select_level(s, pane, level.clone(), tx),
            }
        },
    )
    .panel(SETTINGS_SCOPE_WIDTH, Align::End)
}

fn open_picker(s: &mut App, pane: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let choices = choices(s);
    let opened = picker_of(s, window, pane, &choices, None);
    picker::open(s, opened, tx);
    views_mut(s, window).scope_rows = Some(choices);
    // The registry is read while a window's scope picker is open.
    s.wake_for_poll();
}

/// Opens the scope picker under the button `button` of a search's match,
/// held as `anchor`, with only the scopes of `eligible` to pick. Picking
/// one switches the window there and opens the match as one step;
/// closing the picker leaves the search as it was.
pub(super) fn choose(
    s: &mut App,
    pane: u64,
    button: String,
    anchor: Anchor,
    eligible: Eligible,
    tx: &mut Tx,
) {
    let window = s.windows.id_of(tx.window_key());
    let choosing = Choosing {
        button,
        anchor,
        eligible,
    };
    let choices = choices(s);
    let opened = picker_of(s, window, pane, &choices, Some(&choosing));
    picker::open(s, opened, tx);
    let own = views_mut(s, window);
    own.scope_rows = Some(choices);
    own.choosing = Some(choosing);
    s.wake_for_poll();
}

/// Keeps window `tx`'s open scope picker current: a registry read that
/// changes its choices replaces them, keeping what the person typed. Once
/// the picker closes the window forgets the choices it showed.
pub(super) fn refresh(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let forget = |s: &mut App| {
        // Written only when something is held, so a refresh that finds
        // nothing to forget builds nothing again.
        if views(s, window).scope_rows.is_some() || views(s, window).choosing.is_some() {
            let own = views_mut(s, window);
            own.scope_rows = None;
            own.choosing = None;
        }
    };
    let Some(pane) = settings_pane(s, window) else {
        forget(s);
        return;
    };
    let choosing = views(s, window)
        .choosing
        .clone()
        .filter(|choosing| picker::open_from(s, window, &choosing.button));
    if choosing.is_none() && !picker::open_from(s, window, &key(pane)) {
        forget(s);
        return;
    }
    let choices = choices(s);
    if views(s, window).scope_rows.as_ref() != Some(&choices) {
        let opened = picker_of(s, window, pane, &choices, choosing.as_ref());
        // A refresh can give a duplicate name's number to a different
        // project. Only a level identifies the choice across both lists.
        let previous = views_mut(s, window).scope_rows.take();
        picker::refresh(
            s,
            opened,
            |at| {
                let level = previous.as_ref()?.get(at)?.level.as_ref()?;
                choices
                    .iter()
                    .position(|choice| choice.level.as_ref() == Some(level))
            },
            tx,
        );
        views_mut(s, window).scope_rows = Some(choices);
    }
}

/// A scene's scope picker, open under its button with `query` typed.
pub(super) fn scene(s: &mut App, query: &str) {
    let window = s.windows.first_id();
    let Some(pane) = settings_pane(s, window) else {
        return;
    };
    let choices = choices(s);
    let opened = picker_of(s, window, pane, &choices, None);
    *s.windows.get_mut(window).picker = picker::Window::scene(opened, query);
    views_mut(s, window).scope_rows = Some(choices);
}
