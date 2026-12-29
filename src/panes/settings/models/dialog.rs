//! The model choice as a dialog on the window's sheet: its title and the
//! page it adds to, the Fonso's search, switch and two columns of
//! providers and models, the values a map's new entry goes in with, and
//! Cancel beside the button that puts the pick in the draft. While the
//! models are being read, and when none can be offered, the list's place
//! says so instead, and no values show.

use alfonso_core::analytics::provider_name;
use alfonso_core::panes::model_dialog::{self as picker, Place, Provider};
use alfonso_core::panes::settings::editing;
use alfonso_core::panes::settings::editing::model_keys::Restriction;
use alfonso_core::panes::settings::models::kinds::{self, Kind};
use alfonso_core::panes::settings::models::{LOADING, NO_MODELS, Outcome, SOME_UNCHECKED};
use alfonso_core::panes::settings::{label_of, preview, rows, words};
use alfonso_core::wire::voice::engines::{Engines, State};
use rune::{Cursor, El, Key, KeyEvent, Mods, ScrollSpec, Tx, col, el, row, text};
use serde_json::Value;

use super::{ALREADY_SET, NOT_ALLOWED, Opened, Target, own, update, values};
use crate::dialog::model::{self as shared, Acts, ChoiceLine};
use crate::dialog::{BODY_TAB, Dialog, Foot, Frame, Ground, Head, Weight, foot_action};
use crate::panes::settings::routing_page::says_locked;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::Size;
use crate::ui::scale::{BODY, FLOW_HEADING, S8, S12, TEXT};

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
/// The button that leaves the list for typing an id or a key.
pub(in crate::panes::settings) const TYPE: &str = "settings-model-type";
/// The list's place while there is no list to show.
const EMPTY: &str = "settings-model-empty";
/// The columns never shrink below this, however short the window.
const LEAST_COLUMNS: f32 = 3. * shared::LINE;

const ADD_TITLE: &str = "Add a model";
const CHOOSE_TITLE: &str = "Choose a model";
/// The button that puts the model picked in place of a setting's value.
const CHOOSE_MODEL: &str = "Choose model";
/// The button that leads on to the sheet for a new entry, which is added
/// there.
const CONTINUE: &str = "Continue";
/// What the subtitle says after the page's title.
const SUBTITLE: &str = "Models available on this computer";
/// A global override names a catalog entry, not a task's effort.
const ONE_LEVEL_KEY: &str = "For a custom override, type the exact model key.";
const TYPE_KEY: &str = "Type a key\u{2026}";
/// Also where no list offers a model whose id alone is stored.
const TYPE_ID: &str = "Type an id\u{2026}";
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
    pick_option: |s, window, _, value| {
        update(s, window, |choice, _| choice.choose_effort(value));
    },
    option_key: |s, _, ev, tx| {
        if ev.mods != Mods::default() {
            return false;
        }
        let by = match ev.key {
            Key::Left => -1,
            Key::Right => 1,
            _ => return false,
        };
        let window = window_of(s, tx);
        if update(s, window, |choice, _| choice.step_effort(by)) {
            tx.instant();
        }
        true
    },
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

/// The line under the title: the page, and which models the list holds. A
/// setting that lists its own names itself there, since nothing says which of
/// those this computer has.
fn subtitle(s: &InWindow, opened: &Opened) -> String {
    let page = &opened.page_title;
    let what = match opened.choice.kind() {
        Kind::Any | Kind::Id => SUBTITLE.to_owned(),
        Kind::Of(provider) => format!("{} models", provider_name(provider)),
        Kind::Closed(_) => match setting_title(s, opened) {
            Some(title) if title != *page => title,
            _ => return page.clone(),
        },
    };
    format!("{page} \u{b7} {what}")
}

fn setting_title(s: &InWindow, opened: &Opened) -> Option<String> {
    let opener = &opened.opener;
    let schema = s.data.settings.schemas.get(&opener.key.module_id)?;
    let field = editing::known_field(schema.as_ref().ok()?, &opener.path)?;
    Some(label_of(field))
}

pub(crate) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let window = s.id();
    let adds = opened.opener.target.adds();
    let title = if adds { ADD_TITLE } else { CHOOSE_TITLE };
    let mut head = Head::new(s, title);
    head.subtitle = Some(subtitle(s, opened));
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
    let columns = if !opened.choice.by_provider() {
        // One provider's models, and models whose provider doesn't count,
        // need no list of providers beside them.
        columns.child(if listed {
            models(s, opened)
        } else {
            empty(s, opened, outcome)
        })
    } else if listed {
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
            .child(empty(s, opened, outcome))
    };
    let body = col()
        .w_full()
        .min_w(0.)
        .min_h(0.)
        .shrink()
        .child(shared::tools(
            s,
            &opened.edit,
            if opened.choice.by_provider() {
                picker::SEARCH
            } else {
                "Search models"
            },
            (opened.choice.priced()
                && (opened.choice.by_provider() || !opened.choice.offers().is_empty()))
            .then(|| opened.choice.paid_shown()),
            ACTS,
        ))
        .children(partial.then(|| partial_row(s)))
        .child(columns)
        .children(listed.then(|| values::rows(s, opened)).flatten())
        .children(opened.levels.then(|| one_level(s, opened)))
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
    let label = match opened.opener.target {
        Target::Entry => CONTINUE,
        _ if adds => words::ADD_MODEL,
        _ => CHOOSE_MODEL,
    };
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

/// Keep the same height before and after the pick, so the list stays still.
fn one_level(s: &InWindow, opened: &Opened) -> El {
    let p = &s.palette;
    let (control, button) = match opened.opener.target {
        Target::Keys | Target::Entry => (
            shared::say(ONE_LEVEL_KEY, TEXT, p.ink_3)
                .min_w(0.)
                .shrink()
                .truncate(),
            TYPE_KEY,
        ),
        Target::Field | Target::Item(_) | Target::Append => {
            let control = match (opened.choice.efforts(), opened.choice.picked_value()) {
                (Some(choices), Some(picked))
                    if choices.len() > 1 || choices.iter().any(|c| c.variant.is_some()) =>
                {
                    shared::option_row(
                        s,
                        picker::Options::Effort,
                        "model-effort",
                        choices
                            .iter()
                            .map(|c| (c.value.as_str(), c.variant.as_deref())),
                        &picked,
                        ACTS,
                    )
                }
                _ => el(),
            };
            (control, TYPE_ID)
        }
    };
    row()
        .w_full()
        .min_w(0.)
        .h(PARTIAL_HEIGHT)
        .min_h(PARTIAL_HEIGHT)
        .px(shared::INSET)
        .gap(S12)
        .center_y()
        .child(control)
        .child(el().grow(1.))
        .child(type_button(s, button))
}

fn type_button(s: &InWindow, label: &str) -> El {
    let window = s.id();
    super::fields::activate(
        super::fields::command(&s.palette, label, Weight::Plain, Size::Compact, true)
            .tab_index(BODY_TAB)
            .shrink_by(0.),
        TYPE,
        move |s, tx| super::type_instead(s, tx, window),
    )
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
/// none could be listed with Try again, or that this computer lists none. A
/// setting that stores a model's id alone can have it typed instead, as long
/// as nothing here offers any.
fn empty(s: &InWindow, opened: &Opened, outcome: Outcome<'_>) -> El {
    let p = &s.palette;
    let words = |line: &str| {
        text(line.to_owned())
            .font(BODY)
            .color(p.ink_3)
            .min_w(0.)
            .wrap()
            .align(rune::Align::Center)
    };
    let only = opened.choice.only();
    let ways = || {
        row()
            .gap(S8)
            .center_y()
            .child(retry(s))
            .children((!opened.choice.by_provider()).then(|| type_button(s, TYPE_ID)))
    };
    let content = match outcome {
        Outcome::Loading => col().child(words(LOADING).role("status")),
        Outcome::Failed(reason) => col()
            .child(shared::say(COULD_NOT_LOAD, FLOW_HEADING, p.ink).role("status"))
            .child(words(reason))
            .child(ways()),
        Outcome::NoModels => {
            let none = only.map_or_else(|| NO_MODELS.to_owned(), kinds::none_of);
            col()
                .child(
                    text(none.clone())
                        .font(FLOW_HEADING)
                        .color(p.ink)
                        .role("status")
                        .label(none)
                        .min_w(0.)
                        .wrap()
                        .align(rune::Align::Center),
                )
                .child(ways())
        }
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
    .virtual_rows_version((
        opened.choice.version(),
        opened.keyed,
        crate::shown::Shown::version(&s.data.module_names),
        engines(s, opened).is_some(),
    ));
    column.scroll(ScrollSpec::default()).child(lines)
}

fn engines<'a>(s: &App, opened: &'a Opened) -> Option<&'a Engines> {
    if opened.catalog != crate::shown::Shown::version(&s.data.module_names) {
        return None;
    }
    opened.speech.as_ref()
}

/// These shortcuts open existing dialogs. A key, a model choice or a
/// download always needs another press in its own form.
fn with_setup(s: &InWindow, opened: &Opened, at: usize, line: El) -> El {
    let offer = &opened.choice.offers()[at];
    let value = offer.value();
    let state = engines(s, opened).and_then(|list| list.state(&value));
    let label = match state {
        Some(State::Downloadable) => "Download…",
        Some(State::NeedsKey) => "Add a key…",
        _ => return line,
    };
    let key = format!("settings-speech-setup-{}-{at}", opened.choice.attempt());
    let window = s.id();
    let attempt = opened.choice.attempt();
    let button = super::fields::activate(
        super::fields::command(&s.palette, label, Weight::Plain, Size::Compact, true)
            .shrink_by(0.)
            .tab_index(BODY_TAB)
            .label(format!(
                "{label} {}",
                offer.title.as_deref().unwrap_or(&offer.model)
            )),
        key.clone(),
        move |s, tx| {
            let Some(opened) = shown(s, window) else {
                return;
            };
            if tx.key_repeat()
                || window_of(s, tx) != window
                || !super::bound(s, window, opened)
                || opened.choice.attempt() != attempt
                || engines(s, opened).and_then(|list| list.state(&value)) != state
                || opened.choice.restriction(at).is_some()
            {
                return;
            }
            let offer = &opened.choice.offers()[at];
            if state == Some(State::Downloadable) {
                crate::dialog::speech_model::open_at(s, &key, Some(offer.model.clone()), tx);
            } else {
                let entry = s.panes.sign_ins.vault.providers().and_then(|rows| {
                    let mut keys = rows.iter().filter(|row| {
                        row.provider == offer.provider
                            && row.mode == alfonso_core::wire::login::ProviderMode::Key
                    });
                    let only = keys.next()?;
                    keys.next().is_none().then(|| only.id.clone())
                });
                crate::panes::sign_ins::add_at(s, entry.as_deref(), tx);
            }
        },
    );
    row()
        .w_full()
        .min_w(0.)
        .h(shared::LINE)
        .center_y()
        .child(line.shrink())
        .child(button)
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
        .map(|restriction| why(opened, &opened.choice.kind().written(offer), restriction));
    let can_pick = refused.is_none();
    let needs = match opened.choice.kind() {
        Kind::Closed(offers)
            if engines(s, opened).is_some_and(|list| {
                offer.provider.is_empty() || list.state(&offer.value()).is_some()
            }) =>
        {
            engines(s, opened).and_then(|list| kinds::speech_note(list, offer, offers))
        }
        Kind::Closed(_) => kinds::availability_note(
            (&opened.opener.key.module_id, &opened.opener.path),
            offer,
            if opened.opener.path == kinds::SPEECH_MODEL.1 {
                s.data.module_names.speech_models()
            } else {
                s.data.module_names.call_models()
            },
        ),
        Kind::Any | Kind::Of(_) | Kind::Id => None,
    };
    let bare = *opened.choice.kind() == Kind::Id || offer.provider.is_empty();
    let mut spoken = if bare {
        model.to_owned()
    } else {
        format!("{model}, {provider}")
    };
    if opened.choice.priced() {
        spoken = format!("{spoken}, {}", picker::billing_words(offer.billing));
    }
    if let Some(needs) = &needs {
        spoken = format!("{spoken}, {needs}");
    }
    let line = shared::choice_line(
        s,
        ChoiceLine {
            provider_id: &offer.provider,
            model_id: &offer.model,
            name: model,
            spoken,
            exact: if bare {
                offer.model.clone()
            } else {
                format!("{} / {}", offer.provider, offer.model)
            },
            picked: opened.choice.picked_at() == Some(at),
            keyed: opened.keyed,
            beside: needs.map(|needs| {
                shared::say(needs, TEXT, s.palette.ink_3)
                    .a11y_hidden()
                    .min_w(0.)
                    .shrink()
                    .truncate()
            }),
            refused,
        },
    );
    if !can_pick {
        return line;
    }
    let (provider, model) = (offer.provider.clone(), offer.model.clone());
    let line = line
        .on_press(move |s: &mut App, tx: &mut Tx| press_option(s, tx, window, &provider, &model));
    with_setup(s, opened, at, line)
}

/// Why a model can't be picked: the setting's rules refuse it, or the map
/// already holds it at this level, with its value when the map is the
/// single percentage.
fn why(opened: &Opened, key: &str, restriction: Restriction) -> String {
    match restriction {
        Restriction::NotAllowed => NOT_ALLOWED.to_owned(),
        Restriction::Unmet => opened
            .unmet
            .iter()
            .find(|(value, _)| value == key)
            .map_or_else(|| NOT_ALLOWED.to_owned(), |(_, why)| why.clone()),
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
