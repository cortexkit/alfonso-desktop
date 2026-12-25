//! The model choice as a dialog on the window's sheet: its title and the
//! page it adds to, the Fonso's search, switch and two columns of
//! providers and models, the values a map's new entry goes in with, and
//! Cancel beside the button that puts the pick in the draft. While the
//! models are being read, and when none can be offered, the list's place
//! says so instead, and no values show.

use alfonso_core::panes::model_dialog::{self as picker, Place, Provider};
use alfonso_core::panes::settings::editing::model_keys::Restriction;
use alfonso_core::panes::settings::models::{LOADING, NO_MODELS, Outcome, SOME_UNCHECKED};
use alfonso_core::panes::settings::{preview, rows, words};
use rune::{Cursor, El, Key, KeyEvent, Mods, ScrollSpec, Tx, col, el, row, text};
use serde_json::Value;

use super::{ALREADY_SET, NOT_ALLOWED, Opened, own, update, values};
use crate::dialog::model::{self as shared, Acts, ChoiceLine};
use crate::dialog::{BODY_TAB, Dialog, Foot, Frame, Ground, Head, Weight, foot_action};
use crate::panes::settings::routing_page::says_locked;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::Size;
use crate::ui::scale::{BODY, FLOW_HEADING, S12};

/// The button that puts the pick in the draft, and the one that closes
/// the dialog without changing anything.
pub(in crate::panes::settings) const SUBMIT: &str = "settings-model-submit";
pub(in crate::panes::settings) const CANCEL: &str = "settings-model-cancel";
/// Try again, after a failure, with no models, or beside a list that
/// misses some.
pub(in crate::panes::settings) const RETRY: &str = "settings-model-retry";
/// The row over the columns that says some models couldn't be checked;
/// its height comes out of the list's.
pub(in crate::panes::settings) const PARTIAL: &str = "settings-model-partial";
const PARTIAL_HEIGHT: f32 = 40.;
/// The row under the columns that says why nothing can be added now.
pub(in crate::panes::settings) const LOCKED: &str = "settings-model-locked";
/// The list's place while there is no list to show.
const EMPTY: &str = "settings-model-empty";
/// The columns never shrink below this, however short the window.
const LEAST_COLUMNS: f32 = 3. * shared::LINE;

const ADD_TITLE: &str = "Add a model";
const CHOOSE_TITLE: &str = "Choose a model";
/// The button that puts the model picked in place of a setting's value.
const CHOOSE_MODEL: &str = "Choose model";
/// What the subtitle says after the page's title.
const SUBTITLE: &str = " \u{b7} Models available on this computer";
/// Over the reason the models couldn't be listed.
const COULD_NOT_LOAD: &str = "Couldn\u{2019}t load available models";

/// What the Fonso's shared parts do in this dialog.
const ACTS: Acts = Acts {
    edit: |s, window| super::opened_mut(s, window).map(|opened| &mut opened.edit),
    searched,
    clear,
    list_key,
    unkey: |s, window| {
        super::change(s, window, |opened| std::mem::take(&mut opened.keyed));
    },
    toggle_paid,
    show_paid,
    providers_key,
    show_provider,
};

/// The window's choice as its dialog draws it, read so the draw follows
/// every change.
fn shown(s: &App, window: WindowId) -> Option<&Opened> {
    match s.windows.get(window).dialog.as_ref()? {
        Dialog::SettingsModel(opened) => Some(opened),
        _ => None,
    }
}

fn window_of(s: &App, tx: &Tx) -> WindowId {
    s.windows.id_of(tx.window_key())
}

/// The search's words changed.
fn searched(s: &mut App, tx: &mut Tx) {
    let window = window_of(s, tx);
    let Some(query) = own(s, window).map(|opened| opened.edit.text.clone()) else {
        return;
    };
    if super::find(s, window, &query) {
        tx.scroll_to_instant(shared::LIST, 0., 0.);
        tx.scroll_to_instant(shared::PROVIDERS, 0., 0.);
        tx.instant();
    }
}

/// Empties the search and gives it the keyboard.
fn clear(s: &mut App, tx: &mut Tx) {
    let window = window_of(s, tx);
    if let Some(opened) = super::opened_mut(s, window) {
        opened.edit = rune::TextEdit::new("");
    }
    searched(s, tx);
    crate::ui::focus(tx, shared::SEARCH);
}

/// The arrows move the pick among the models in sight that the setting
/// can take and bring it into view; Return puts it in the draft.
fn list_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    let window = window_of(s, tx);
    let by = match ev.key {
        Key::Up => -1,
        Key::Down => 1,
        Key::Enter => {
            if !tx.key_repeat() {
                super::confirm(s, tx, window, None);
            }
            return true;
        }
        _ => return false,
    };
    if update(s, window, |choice, _| choice.step(by)) {
        super::change(s, window, |opened| {
            let keyed = opened.choice.picked().is_some();
            std::mem::replace(&mut opened.keyed, keyed) != keyed
        });
        if let Some(opened) = own(s, window)
            && let Some(line) = opened.choice.picked_line()
        {
            tx.scroll_into_view_in(shared::LIST, line_key(opened, line));
        }
    }
    tx.instant();
    true
}

fn toggle_paid(s: &mut App, tx: &mut Tx) {
    let window = window_of(s, tx);
    update(s, window, |choice, _| {
        let shown = !choice.paid_shown();
        choice.show_paid(shown)
    });
    tx.instant();
}

/// The empty list's button: shows the models charged by the token.
fn show_paid(s: &mut App, tx: &mut Tx) {
    let window = window_of(s, tx);
    update(s, window, |choice, _| choice.show_paid(true));
    crate::ui::focus_when_shown(tx, shared::LIST);
    tx.instant();
}

fn providers_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    let by = match ev.key {
        Key::Down => 1,
        Key::Up => -1,
        _ => return false,
    };
    let window = window_of(s, tx);
    if update(s, window, |choice, _| choice.step_provider(by)) {
        let active = own(s, window).and_then(|opened| {
            opened
                .choice
                .providers()
                .into_iter()
                .find(|line| line.active)
                .map(|line| shared::provider_key(line.id))
        });
        if let Some(active) = active {
            tx.scroll_into_view_in(shared::PROVIDERS, active);
        }
        tx.scroll_to_instant(shared::LIST, 0., 0.);
        tx.instant();
    }
    true
}

fn show_provider(s: &mut App, window: WindowId, id: Option<&str>, tx: &mut Tx) {
    if update(s, window, |choice, _| choice.show_provider(id)) {
        tx.scroll_to_instant(shared::LIST, 0., 0.);
        tx.instant();
    }
}

/// A press on a model's row picks that exact model, while it is in sight
/// and the setting can take it. Nothing goes into the draft yet.
fn press_option(s: &mut App, tx: &mut Tx, window: WindowId, provider: &str, model: &str) {
    if window_of(s, tx) != window {
        return;
    }
    update(s, window, |choice, _| choice.pick(provider, model));
}

fn cancel(s: &mut App, tx: &mut Tx) {
    crate::dialog::close(s, tx);
}

/// The key of line `line` of the list, which stays with the exact model or
/// heading it shows whatever the list around it.
fn line_key(opened: &Opened, line: usize) -> String {
    match opened.choice.place(line) {
        Some(Place::Group(_)) => opened.choice.group(line).map_or_else(
            || format!("model-line-{line}"),
            |group| shared::group_key(&group),
        ),
        Some(Place::Model(at)) => opened.choice.offers().get(at).map_or_else(
            || format!("model-line-{line}"),
            |offer| shared::choice_key(&offer.provider, &offer.model),
        ),
        None => format!("model-line-{line}"),
    }
}

pub(crate) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let window = s.id();
    let adds = opened.opener.target.adds();
    let title = if adds { ADD_TITLE } else { CHOOSE_TITLE };
    let mut head = Head::new(s, title);
    head.subtitle = Some(format!("{}{SUBTITLE}", opened.page_title));
    let outcome = opened.choice.outcome();
    let listed = matches!(outcome, Outcome::Listed(_) | Outcome::Partial(_));
    // While no setting here can be changed, the dialog says why and keeps
    // what was picked.
    let locked = says_locked(s, &opened.opener.key);
    let partial = matches!(outcome, Outcome::Partial(_));
    // The row that says some models couldn't be checked takes its height
    // from the list, so nothing under the list moves.
    let height = shared::COLUMNS_HEIGHT - if partial { PARTIAL_HEIGHT } else { 0. };
    let columns = shared::columns(s, window, ACTS, height)
        .min_h(LEAST_COLUMNS)
        .shrink();
    let columns = if listed {
        columns
            .child(shared::providers(s, &opened.choice.providers(), true, ACTS))
            .child(models(s, opened))
    } else {
        let all = Provider {
            id: None,
            name: picker::ALL_PROVIDERS,
            count: 0,
            active: true,
        };
        columns
            .child(shared::providers(s, &[all], false, ACTS))
            .child(empty(s, outcome))
    };
    let body = col()
        .w_full()
        .min_w(0.)
        .min_h(0.)
        .shrink()
        .child(shared::tools(
            s,
            &opened.edit,
            opened.choice.paid_shown(),
            ACTS,
        ))
        .children(partial.then(|| partial_row(s)))
        .child(columns)
        .children(listed.then(|| values::rows(s, opened)).flatten())
        .children(locked.map(|why| {
            row()
                .key(LOCKED)
                .w_full()
                .min_w(0.)
                .min_h(PARTIAL_HEIGHT)
                .px(shared::INSET)
                .center_y()
                .child(
                    text(why)
                        .font(BODY)
                        .color(p.ink_2)
                        .role("status")
                        .label(why)
                        .min_w(0.)
                        .wrap(),
                )
        }));
    let mut foot = Foot::new([(&["\u{2191}", "\u{2193}"][..], picker::MOVE_MODEL_HINT)]);
    foot.cancel = true;
    foot.actions.push(
        foot_action(s, CANCEL, picker::CANCEL, Weight::Plain).bind(|button| {
            button
                .focusable(true)
                .tab_index(BODY_TAB)
                .press_on_return()
                .cursor(Cursor::Pointer)
                .on_press(cancel)
        }),
    );
    let label = if adds { words::ADD_MODEL } else { CHOOSE_MODEL };
    let ready = opened.ready && locked.is_none();
    let generation = opened.choice.generation();
    foot.actions.push(
        foot_action(
            s,
            SUBMIT,
            label,
            if ready {
                Weight::Primary
            } else {
                Weight::Preparing
            },
        )
        .bind(|button| {
            if !ready {
                return button
                    .disabled(true)
                    .focusable(false)
                    .cursor(Cursor::Default);
            }
            button
                .focusable(true)
                .tab_index(BODY_TAB)
                .press_on_return()
                .cursor(Cursor::Pointer)
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    super::confirm(s, tx, window, Some(generation));
                })
        })
        // Keyed by the choice's count, so a press held while the pick, the
        // list or the values changed is released on a button that is no
        // longer there.
        .bind(|control| {
            row()
                .key(format!("settings-model-foot-{generation}-{ready}"))
                .child(control)
        }),
    );
    Frame {
        width: picker::WIDTH,
        label: title.to_owned(),
        ground: Ground::Flat(p.sheet),
        focus_surface: false,
        scroll: false,
        head,
        body,
        foot,
    }
}

/// The fixed row over the columns that says the list misses the models of
/// a request that failed, with Try again.
fn partial_row(s: &InWindow) -> El {
    let p = &s.palette;
    row()
        .key(PARTIAL)
        .w_full()
        .min_w(0.)
        .h(PARTIAL_HEIGHT)
        .min_h(PARTIAL_HEIGHT)
        .px(shared::INSET)
        .gap(S12)
        .center_y()
        .child(
            shared::say(SOME_UNCHECKED, BODY, p.ink_2)
                .role("status")
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .child(el().grow(1.))
        .child(retry(s))
}

fn retry(s: &InWindow) -> El {
    let window = s.id();
    super::fields::activate(
        super::fields::command(
            &s.palette,
            preview::TRY_AGAIN,
            Weight::Plain,
            Size::Compact,
            true,
        )
        .tab_index(BODY_TAB),
        RETRY,
        move |s, tx| super::try_again(s, tx, window),
    )
}

/// The list's place while there is no list: the models being read, why
/// none could be listed with Try again, or that this computer lists none.
fn empty(s: &InWindow, outcome: Outcome<'_>) -> El {
    let p = &s.palette;
    let words = |line: &str| {
        text(line.to_owned())
            .font(BODY)
            .color(p.ink_3)
            .min_w(0.)
            .wrap()
            .align(rune::Align::Center)
    };
    let content = match outcome {
        Outcome::Loading => col().child(words(LOADING).role("status")),
        Outcome::Failed(reason) => col()
            .child(shared::say(COULD_NOT_LOAD, FLOW_HEADING, p.ink).role("status"))
            .child(words(reason))
            .child(retry(s)),
        Outcome::NoModels => col()
            .child(shared::say(NO_MODELS, FLOW_HEADING, p.ink).role("status"))
            .child(retry(s)),
        Outcome::Listed(_) | Outcome::Partial(_) => col(),
    };
    shared::list_column(s.id(), ACTS).center().child(
        content
            .key(EMPTY)
            .max_w(360.)
            .min_w(0.)
            .px(shared::INSET)
            .gap(shared::EMPTY_GAP)
            .items_center(),
    )
}

/// The list of models in sight, built only near sight, or why the search
/// leaves none.
fn models(s: &InWindow, opened: &Opened) -> El {
    let window = s.id();
    let column = shared::list_column(window, ACTS);
    if let Some(empty) = opened.choice.empty() {
        return column.center().child(shared::empty_list(s, empty, ACTS));
    }
    let selected = opened
        .choice
        .picked()
        .map(|offer| shared::choice_key(&offer.provider, &offer.model));
    let lines = shared::lines(
        opened.choice.line_count(),
        opened.choice.heading_lines(),
        selected.as_deref(),
        move |s, line| {
            shown(s, window).map_or_else(|| format!("model-line-{line}"), |o| line_key(o, line))
        },
        move |s: &App, line| {
            // Rune builds the lines in sight later, handing each the app.
            let s = &InWindow::new(s, window);
            let Some(opened) = shown(s, window) else {
                return el();
            };
            match opened.choice.place(line) {
                Some(Place::Group(_)) => opened
                    .choice
                    .group(line)
                    .map_or_else(el, |group| shared::group_line(s, &group)),
                Some(Place::Model(at)) => model_line(s, opened, at),
                None => el().h(shared::LINE),
            }
        },
    )
    // Lines built before a name arrived, a rule changed or the arrows
    // moved the pick are built again.
    .virtual_rows_version((opened.choice.version(), opened.keyed));
    column.scroll(ScrollSpec::default()).child(lines)
}

/// One model: its name, a check on the pick, and why the setting refuses
/// it, when it does. A refused model takes no press.
fn model_line(s: &InWindow, opened: &Opened, at: usize) -> El {
    let window = s.id();
    let Some(offer) = opened.choice.offers().get(at) else {
        return el();
    };
    let (provider, model) = opened
        .choice
        .label(at)
        .unwrap_or((offer.provider.as_str(), offer.model.as_str()));
    let refused = opened
        .choice
        .restriction(at)
        .map(|restriction| why(opened, &offer.value(), restriction));
    let can_pick = refused.is_none();
    let line = shared::choice_line(
        s,
        ChoiceLine {
            provider_id: &offer.provider,
            model_id: &offer.model,
            name: model,
            spoken: format!(
                "{model}, {provider}, {}",
                picker::billing_words(offer.billing)
            ),
            exact: format!("{} / {}", offer.provider, offer.model),
            picked: opened.choice.picked_at() == Some(at),
            keyed: opened.keyed,
            beside: None,
            refused,
        },
    );
    if !can_pick {
        return line;
    }
    let (provider, model) = (offer.provider.clone(), offer.model.clone());
    line.on_press(move |s: &mut App, tx: &mut Tx| press_option(s, tx, window, &provider, &model))
}

/// Why a model can't be picked: the setting's rules refuse it, or the map
/// already holds it at this level, with its value when the map is the
/// single percentage.
fn why(opened: &Opened, key: &str, restriction: Restriction) -> String {
    match restriction {
        Restriction::NotAllowed => NOT_ALLOWED.to_owned(),
        Restriction::AlreadySet => match held_percent(opened, key) {
            Some(value) => format!("{ALREADY_SET} \u{b7} {value}%"),
            None => ALREADY_SET.to_owned(),
        },
    }
}

/// The percentage the level holds for `key`, when the map is a single
/// column of percentages.
fn held_percent(opened: &Opened, key: &str) -> Option<String> {
    let [column] = opened.columns.as_slice() else {
        return None;
    };
    if !column.percent() {
        return None;
    }
    let held = opened.held.as_ref()?;
    let (_, _, Some(Value::Object(entries))) = held.first()? else {
        return None;
    };
    entries.get(key).map(rows::number_text)
}
