//! The dialog that follows a new approval key: the shared settings that the
//! replaced key signed, each with its value and ticked, and Confirm, which
//! signs the ticked ones with the new key after this computer's check. Its
//! words are core's (`panes::approval_key::shared_settings`), and
//! `source::approval_key::renewal` keeps the step and runs its calls, so that
//! what was sent is followed to its end also once this closes.

use std::cell::{Cell, RefCell};

use alfonso_core::gate::{Operation, Press};
use alfonso_core::panes::approval_key::shared_settings::{self as words, Line, Main, View};
use alfonso_core::panes::computer_check;
use alfonso_core::panes::settings::signed_names::{self, Named};
use alfonso_core::setting_renewal::Step;
use alfonso_core::wire::settings::Schema;
use rune::{El, LiveRegion, Tx, col, el, row};

use super::permission_review::{button, footer, plain};
use super::{BODY_TAB, Dialog, Foot, Frame, Ground, Head, Weight, foot_action};
use crate::icons;
use crate::source::approval_key::renewal;
use crate::state::{App, InWindow, WindowId};
use crate::ui::scale::{META, RADIUS_CARD, S2, S4, S6, S8, S10, S12, S16};
use crate::ui::{hand_if, icon};

/// Later, or Close, which signs nothing.
pub(crate) const LEAVE: &str = "shared-settings-leave";
pub(crate) const CONFIRM: &str = "shared-settings-confirm";
pub(crate) const TRY_AGAIN: &str = "shared-settings-try-again";

const WIDTH: f32 = 520.;
const MARK: f32 = 14.;

/// The key of the setting at `at`.
pub(crate) fn line_key(at: usize) -> String {
    format!("shared-settings-line-{at}")
}

pub struct Opened {
    serial: u64,
    /// What Confirm drawn last would sign. A press is for that alone.
    drawn: RefCell<Option<Operation>>,
    /// How often that changed.
    redrawn: Cell<u64>,
}

/// Opens the dialog for the step `serial` in `window`, which shows no other.
pub(crate) fn open(s: &mut App, window: WindowId, serial: u64) {
    let opened = Opened {
        serial,
        drawn: RefCell::default(),
        redrawn: Cell::default(),
    };
    s.open_dialog(window, Dialog::SharedSettings(Box::new(opened)));
}

fn is(dialog: &Dialog, serial: u64) -> bool {
    matches!(dialog, Dialog::SharedSettings(opened) if opened.serial == serial)
}

/// Whether the dialog of the step `serial` is the one on top of `window`.
pub(crate) fn on_top(s: &App, window: WindowId, serial: u64) -> bool {
    let dialog = s.windows.get(window).dialog.as_ref();
    dialog.is_some_and(|dialog| is(dialog, serial))
}

/// Whether it is open in `window`, also under another one.
pub(crate) fn stands(s: &App, window: WindowId, serial: u64) -> bool {
    let covered = &s.windows.get(window).covered_dialogs;
    on_top(s, window, serial) || covered.iter().any(|(dialog, _)| is(dialog, serial))
}

/// The settings of `step` in the words Settings and Budgets have for them.
fn named(s: &App, step: &Step) -> Vec<Named> {
    let settings = step.round().map_or(&[][..], |round| round.settings());
    settings
        .iter()
        .map(|setting| {
            signed_names::named(
                &setting.module,
                &setting.pointer,
                &setting.value,
                s.data.approval_keys.renewal_schema(&setting.module),
                &s.data.settings,
                &s.data.module_names,
                &|category| super::budget::named::named(s, category),
            )
        })
        .collect()
}

/// Whether the app has words for the setting at `pointer` of `module` with
/// `value`, `schema` being what the service says of its settings.
pub(crate) fn has_words(
    s: &App,
    module: &str,
    pointer: &str,
    value: &serde_json::Value,
    schema: Option<&Schema>,
) -> bool {
    let (state, names) = (&s.data.settings, &s.data.module_names);
    let entries = |category| super::budget::named::named(s, category);
    signed_names::named(module, pointer, value, schema, state, names, &entries)
        .name
        .is_some()
}

fn press(s: &mut App, serial: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if tx.key_repeat() || s.sample() || s.windows.get(window).menu.is_some() {
        return;
    }
    let drawn = match s.windows.get(window).dialog.as_ref() {
        Some(Dialog::SharedSettings(opened)) if opened.serial == serial => {
            opened.drawn.borrow().clone()
        }
        _ => None,
    };
    let Some(drawn) = drawn else {
        return;
    };
    let press = s.press_kind(CONFIRM, tx);
    if press != Press::Refused {
        renewal::press(s, window, serial, CONFIRM, &drawn, press);
        tx.instant();
    }
}

pub(crate) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let serial = opened.serial;
    let keys = &s.data.approval_keys;
    let ended = Step::unread();
    // The step ended with what it was about: the dialog closes at the poll.
    let step = keys.renewal_step(serial).unwrap_or(&ended);
    let operation = keys.renewal_operation(serial);
    // A picture's settings can't be signed, and its button looks as it would.
    let can = operation.is_some() || s.sample();
    if *opened.drawn.borrow() != operation {
        *opened.drawn.borrow_mut() = operation;
        opened.redrawn.set(opened.redrawn.get() + 1);
    }
    let view = words::view(step, named(s, step), keys.system, can);
    let changes = step.ready();
    let body = col()
        .w_full()
        .min_w(0.)
        .padding(S16)
        .gap(S12)
        .children(view.about.map(|line| plain(line, p.ink_2)))
        .children(view.later.as_deref().map(|line| plain(line, p.ink_2)))
        .children((!view.lines.is_empty()).then(|| list(s, serial, &view.lines, changes)))
        .children(view.unshown.as_deref().map(|line| plain(line, p.ink_2)))
        .children(
            view.lines
                .is_empty()
                .then(|| {
                    view.note
                        .as_ref()
                        .map(|(line, warns)| told(s, line, *warns))
                })
                .flatten(),
        );
    let foot = foot(s, opened, &view);
    Frame {
        width: WIDTH,
        label: words::TITLE.into(),
        ground: Ground::Flat(p.sheet_2),
        // The keyboard starts on the dialog itself, never on Confirm, so a
        // Return meant for something else confirms nothing.
        focus_surface: true,
        scroll: true,
        head: Head::new(s, words::TITLE),
        body,
        foot,
    }
}

/// A line on how things stand.
fn told(s: &App, line: &str, warns: bool) -> El {
    let p = &s.palette;
    let (glyph, mark, ink) = if warns {
        (&icons::INFO, p.warn, p.ink)
    } else {
        (&icons::CLOCK, p.ink_3, p.ink_2)
    };
    row()
        .key("shared-settings-note")
        .role("status")
        .live_region(LiveRegion::Polite)
        .w_full()
        .min_w(0.)
        .items_start()
        .gap(S6)
        .child(el().pt(S2).child(icon(glyph, MARK, mark)).a11y_hidden())
        .child(plain(line, ink).grow(1.).shrink())
}

fn foot(s: &InWindow, opened: &Opened, view: &View) -> Foot {
    let serial = opened.serial;
    let mut foot = Foot::new([]);
    foot.cancel = true;
    foot.hide_escape_hint();
    // Over the buttons, so that a long list can't scroll them out of sight.
    let over: Vec<El> = view
        .each
        .map(|line| told(s, line, false).key("shared-settings-each"))
        .into_iter()
        .chain(
            view.note
                .as_ref()
                .filter(|_| !view.lines.is_empty())
                .map(|(line, warns)| told(s, line, *warns)),
        )
        .collect();
    if !over.is_empty() {
        foot.over = Some(col().w_full().min_w(0.).gap(S6).children(over));
    }
    let leave = button(s, LEAVE, view.leave, super::close);
    if view.main == Main::None {
        foot.actions.push(leave);
        return foot;
    }
    foot.leading = Some(leave);
    let (label, ready) = match view.main {
        Main::Confirm { ready } => (words::CONFIRM, ready),
        Main::Busy(label) => (label, false),
        Main::TryAgain => {
            foot.actions
                .push(button(s, TRY_AGAIN, words::TRY_AGAIN, move |s, _| {
                    renewal::try_again(s, serial);
                }));
            return foot;
        }
        Main::None => unreachable!("no main button was drawn above"),
    };
    // The button's spoken label says it, so the note is silent.
    let check = computer_check::badge();
    foot.actions
        .push(footer(s, check).bind(|note| note.a11y_hidden()));
    let spoken = format!("{label}, {}", computer_check::badge_spoken(check));
    let weight = if ready {
        Weight::Primary
    } else {
        Weight::Preparing
    };
    let look = foot_action(s, CONFIRM, label, weight).bind(|button| {
        let button = button
            .label(spoken)
            .focusable(ready)
            .disabled(!ready)
            .cursor(hand_if(ready))
            .tab_index(BODY_TAB);
        if !ready {
            return button;
        }
        button
            .press_on_return()
            .on_press(move |s: &mut App, tx: &mut Tx| press(s, serial, tx))
    });
    // A press that began on what stood here before must not end on this.
    foot.actions
        .push(look.for_review(serial, opened.redrawn.get(), None, None, ready));
    foot
}

fn list(s: &InWindow, serial: u64, lines: &[Line], changes: bool) -> El {
    let p = &s.palette;
    col()
        .role("list")
        .w_full()
        .min_w(0.)
        .radius(RADIUS_CARD)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
        .children(
            lines
                .iter()
                .enumerate()
                .map(|(at, line)| setting(s, serial, at, line, at + 1 < lines.len(), changes)),
        )
}

/// One setting: its box, its name, its value and the service it belongs to.
fn setting(s: &InWindow, serial: u64, at: usize, line: &Line, ruled: bool, changes: bool) -> El {
    let p = &s.palette;
    let quiet = |words: &str| plain(words, p.ink_3).font(META).min_w(0.).wrap_anywhere();
    let ink = if line.ticked { p.ink } else { p.ink_3 };
    let control = row()
        .key(line_key(at))
        .role("checkbox")
        .label(line.spoken())
        .checked(line.ticked)
        .focusable(changes)
        .disabled(!changes)
        .tab_index(BODY_TAB)
        .keyboard_focus_only()
        .cursor(hand_if(changes))
        .w_full()
        .min_w(0.)
        .px(S12)
        .py(S8)
        .items_start()
        .gap(S10)
        .border_sides([0., 0., if ruled { 1. } else { 0. }, 0.], p.rule)
        .border_layout()
        .child(
            el().pt(S2)
                .child(crate::ui::tick::tick_box(&s.palette, line.ticked, changes))
                .a11y_hidden(),
        )
        .child(
            col()
                .grow(1.)
                .w(0.)
                .min_w(0.)
                .shrink()
                .gap(S4)
                .a11y_hidden()
                .child(
                    col()
                        .w_full()
                        .min_w(0.)
                        .child(plain(&line.title, ink))
                        .children(line.values.iter().map(|value| plain(value, p.ink_2))),
                )
                .children(line.service.as_deref().map(quiet))
                .children((!line.ticked).then(|| quiet(words::LEFT_ALONE))),
        );
    if changes {
        crate::ui::pressable(control, move |s, _| renewal::toggle(s, serial, at))
    } else {
        control
    }
}
