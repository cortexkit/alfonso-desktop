//! The strip in a computer's row that pairs this computer with it. What it
//! says and offers at each step is core's (`panes::computers::pairing`);
//! this file draws it and passes each press through the input gate.

use alfonso_core::gate::Press;
use alfonso_core::panes::computers::desktop::Joining;
use alfonso_core::panes::computers::introductions::Confirmation;
use alfonso_core::panes::computers::together::{Along, Facts};
use alfonso_core::panes::computers::{self as cards, Control, Disclosure, pairing as rules};
use alfonso_core::wire::computers::Candidate;
use alfonso_core::wire::pairing::Step;
use rules::{Action, Button, Names, Part, UnderCode};
use rune::{Cursor, El, TextStyle, Tx, col, row, text};

use super::sight::{self, Drawn};
use super::{
    actions, control_if, control_with_glyph, desktop, disclose, introductions, line, list,
    local_name, onward, press_if, visible_open,
};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{ACTION_MAX_WIDTH, S2, S4, S6, S8, S10, S12, S16};
use crate::ui::tick::tick_box;
use crate::{
    holder::pane_key,
    palette::Palette,
    source::computer_pairing,
    state::{App, InWindow, WindowId},
    ui::{MEDIUM, REGULAR, SEMIBOLD, key_cap, pressable},
};

pub(super) mod scenes;

/// What a Copy reads once its words are on the clipboard.
pub(super) const COPIED: &str = "Copied";

/// What the pairing strip in the open row of `computer` shows, with `also`
/// under the code.
fn parts(s: &App, computer: &Candidate, also: Option<&Confirmation>) -> Vec<Part> {
    let held = &s.data.computers;
    let inventory = held.inventory.as_ref();
    let names = Names {
        name: super::called(s, &computer.fingerprint),
        here: local_name(s),
        here_id: inventory.and_then(|inventory| inventory.fingerprint.as_deref()),
        listed: listed(s),
        again: cards::needs_pairing_again(
            computer,
            cards::details(inventory, &computer.fingerprint),
        ),
    };
    let automatic = held
        .read
        .as_ref()
        .and_then(|read| read.as_ref().ok())
        .and_then(|list| list.automatic_shares.as_deref());
    rules::strip(
        computer,
        names,
        &s.data.computer_pairing,
        automatic,
        along(s, computer).as_ref(),
        also,
        s.model.now,
    )
}

/// What a "They match" now would take along beside the two computers: this
/// app and, where it can go, its approval key.
fn along(s: &App, computer: &Candidate) -> Option<Along> {
    let own = &s.panes.computers;
    if let Some(scene) = &own.together.scene {
        return Some(scene.clone());
    }
    let pairing = &s.data.computer_pairing;
    let session = rules::session(pairing, &computer.fingerprint)?;
    if !matches!(session.step, Step::Code { .. })
        || own.desktop.preview.is_some()
        || !matches!(desktop::joining(s), Some(Joining::Joined { .. }))
    {
        return None;
    }
    Along::of(Facts {
        system: s.data.approval_keys.system,
        device_key: own.account.device_key(),
        paired: own.account.paired(&computer.fingerprint),
        busy: own.account.pairing.is_some()
            || own.together.adds_to().is_some()
            || own.adding_open(&s.data.remote_pairing)
            || !s.data.one_step.ended(),
        approval: s.data.approval_keys.approval_slot(),
        computers: cards::introductions::offered(
            &s.data.computers,
            session,
            own.together.adds_computers == Some(pairing.generation()),
        ),
    })
}

/// Ticks that the computer `fingerprint` may add computers here, or takes the
/// tick off, as the box that was pressed showed. It sends nothing: "They
/// match" does, and allows what the box then shows.
fn tick(s: &mut App, fingerprint: &str, on: bool, tx: &Tx) {
    if tx.key_repeat() || crate::gate::strays(s, tx) || !offers_box(s, fingerprint) {
        return;
    }
    // Counted, so that the second click of a double click isn't the first of
    // another press.
    if actions::press_kind(s, "pairing-computers", tx) == Press::Refused {
        return;
    }
    let generation = s.data.computer_pairing.generation();
    s.panes.computers.together.adds_computers = on.then_some(generation);
}

/// Whether the strip of the computer `fingerprint` shows the box now, and what
/// is ticked can still change.
fn offers_box(s: &App, fingerprint: &str) -> bool {
    computer(s, fingerprint).is_some_and(|computer| {
        rules::offers(computer, &s.data.computer_pairing).contains(&Action::Match)
            && along(s, computer).is_some_and(|along| along.computers.is_some())
    })
}

/// The account's computers, as the list last read has them.
fn listed(s: &App) -> &[Candidate] {
    match &s.data.computers.read {
        Some(Ok(list)) => &list.devices,
        _ => &[],
    }
}

/// The recessed box of a strip in an open row.
pub(super) fn strip_sheet(p: &Palette) -> El {
    col()
        .min_w(0.)
        .shrink()
        .gap(S10)
        .px(14.)
        .py(S12)
        .radius(8.)
        .fill(p.sheet_2)
}

/// The heading of a strip in an open row.
pub(super) fn strip_title(words: String, p: &Palette) -> El {
    line(words, 12.5, MEDIUM, p.ink).min_w(0.).wrap_anywhere()
}

/// A line of a strip in an open row.
pub(super) fn strip_words(words: String, ink: rune::Color) -> El {
    line(words, 12., REGULAR, ink).min_w(0.).wrap_anywhere()
}

/// `words` drawn by `draw`, where they may quote a command to run on the other
/// computer: the command shows as code and can be selected and copied.
pub(super) fn quoting(s: &InWindow, words: &str, draw: impl FnOnce(&str) -> El) -> El {
    crate::ui::refusal_text(words, !s.windows.get(s.id()).gate.looks_only(), draw)
}

/// A list in a strip: each thing on a line of its own, with what more there is
/// to say of it below.
fn strip_list(listed: Vec<rules::Listed>, p: &Palette) -> El {
    let dot = || {
        let dot = row().size(S4, S4).radius(S2).fill(p.ink_3);
        row().h(S16).center_y().child(dot).a11y_hidden()
    };
    col()
        .role("list")
        .min_w(0.)
        .gap(S4)
        .children(listed.into_iter().map(|one| {
            row()
                .role("listitem")
                .min_w(0.)
                .items_start()
                .gap(S8)
                .child(dot())
                .child(
                    col()
                        .min_w(0.)
                        .shrink()
                        .child(strip_words(one.words, p.ink))
                        .children(one.more.map(|more| strip_words(more, p.ink_3))),
                )
        }))
}

/// The pairing strip in the open row of `computer`, under its pairing id.
/// `narrow` stacks the buttons, which take no press unless `enabled`.
pub(super) fn strip(
    s: &InWindow,
    pane: u64,
    computer: &Candidate,
    narrow: bool,
    enabled: bool,
) -> El {
    let p = &s.palette;
    let id = computer.fingerprint.as_str();
    let under = rules::under_code(
        computer,
        &s.data.computer_pairing,
        along(s, computer).as_ref(),
        &s.data.computers,
    );
    let parts = parts(s, computer, under.also.as_ref());
    let place = rules::copy_place(&s.data.computer_pairing, &parts).unwrap_or_default();
    let buttons = || {
        parts.iter().flat_map(|part| match part {
            Part::Buttons(buttons) => buttons.as_slice(),
            _ => &[],
        })
    };
    let actions: Vec<_> = buttons().map(|button| button.action).collect();
    // A click that began with one set of notes or choices must not end under
    // another. Rune gives the release only to a control at the path where the
    // click went down, so the strip's key changes with what "They match" allows.
    let showing = introductions::drew_code(s, pane, id, &under);
    let key = match showing.revision {
        0 => format!("computers-{pane}-pairing-{id}"),
        revision => format!("computers-{pane}-pairing-{id}-{revision}"),
    };
    let drawn = Drawn {
        place: sight::ROW,
        step: format!("pairing/{actions:?}"),
        key,
        main: buttons()
            .find(|button| button.strong)
            .map(|button| format!("computers-{pane}-pairing-{}", control_name(button.action))),
    };
    let strip = strip_sheet(p).children(parts.into_iter().map(|part| {
        match part {
            Part::Title(words) => strip_title(words, p),
            Part::Code(code) => {
                let label = cards::desktop::code_label(&code);
                text(code)
                    .font(TextStyle::new(28., SEMIBOLD).lh(32.).tracking(0.08).mono())
                    .color(p.ink)
                    .role("label")
                    .label(label)
                    .nowrap()
            }
            Part::Line(words) => strip_words(words, p.ink_2),
            Part::PeerStillPaired(words) => strip_words(words.clone(), p.ink_2)
                .key("peer-still-paired")
                .role("label")
                .label(words)
                .live_region(rune::LiveRegion::Polite),
            Part::Replacement { title, advice } => col()
                .min_w(0.)
                .shrink()
                .gap(S4)
                .child(strip_title(title.clone(), p).role("label").label(title))
                .child(
                    strip_words(advice.into(), p.ink_3)
                        .role("label")
                        .label(advice),
                ),
            Part::List(listed) => strip_list(listed, p),
            Part::Refusal(words) => {
                let ink = p.write_failure(&words);
                line(words, 12., REGULAR, ink).min_w(0.).wrap_anywhere()
            }
            Part::Command(command) => command_with_copy(
                s,
                pane,
                command,
                place.clone(),
                Some(rules::COPY_COMMAND_KEY),
            ),
            Part::Tick { label, ticked } => tick_row(pane, id, label, ticked, enabled, p),
            Part::Buttons(buttons) => buttons_row(pane, id, &under, buttons, narrow, enabled, p),
        }
    }));
    // Both measure what they hold, and an element can be measured for one.
    let el = col().min_w(0.).shrink().child(showing.on(strip));
    sight::step(s, s.id(), pane, drawn, el)
}

/// A command the person types on the other computer: set apart as code,
/// and selectable to copy, except in a window a script drives.
pub(super) fn command_line(s: &InWindow, command: String, p: &Palette) -> El {
    let size = 12.;
    let style = TextStyle::new(size, REGULAR)
        .lh(size * crate::panes::LINE_HEIGHT)
        .mono();
    // The row lets the box take only the width its command needs.
    row().min_w(0.).child(
        row()
            .min_w(0.)
            .shrink()
            .px(S8)
            .py(S4)
            .radius(6.)
            .fill(p.sheet)
            .border(1., p.rule)
            .border_layout()
            .child(
                text(command)
                    .font(style)
                    .color(p.ink)
                    .min_w(0.)
                    .shrink()
                    .wrap_anywhere()
                    .selectable(!s.window().gate.looks_only()),
            ),
    )
}

/// The command that the row open in `pane` of `which` shows, after the name
/// of this showing of it, for the key that copies it.
pub(super) fn open_command(s: &App, which: WindowId, pane: u64) -> Option<(String, String)> {
    let computer = computer(s, visible_open(s, which, pane)?)?;
    if onward::on_way(s, &computer.fingerprint) {
        return onward::command(s, which, pane, computer);
    }
    if !rules::shows(computer, &s.data.computer_pairing) {
        return None;
    }
    let parts = parts(s, computer, None);
    let place = rules::copy_place(&s.data.computer_pairing, &parts)?;
    parts.into_iter().find_map(|part| match part {
        Part::Command(command) => Some((place.clone(), command)),
        _ => None,
    })
}

/// A command to run on the other computer, with a button that copies it.
/// `place` names this showing of it, for which the button reads "Copied"
/// after a press; `key` is the pane key that does the same.
pub(super) fn command_with_copy(
    s: &InWindow,
    pane: u64,
    command: String,
    place: String,
    key: Option<&'static str>,
) -> El {
    let p = &s.palette;
    let copy = copy_button(s, pane, command.clone(), place);
    // A command too long to share the line with its button has it whole, and
    // the button goes under it.
    row()
        .min_w(0.)
        .flex_wrap()
        .center_y()
        .gap(S8)
        .child(command_line(s, command, p).shrink())
        .child(
            row()
                .center_y()
                .gap(S6)
                .child(copy)
                .children(key.map(|key| key_cap(key, p))),
        )
}

/// Whether the button at `place` reads "Copied" now.
pub(super) fn is_copied(s: &InWindow, pane: u64, place: &str) -> bool {
    let held = s.window().panes.computers.panes.get(&pane);
    held.and_then(|held| held.copied.as_ref())
        .is_some_and(|(at, _)| at == place)
}

/// Copies `command`. The button reads "Copied" for `place` after a press
/// until its strip changes, at the same width.
fn copy_button(s: &InWindow, pane: u64, command: String, place: String) -> El {
    use cards::desktop::Mark;
    let p = &s.palette;
    let (label, spoken, mark) = if is_copied(s, pane, &place) {
        (COPIED, COPIED, Mark::Copied)
    } else {
        ("Copy", rules::COPY_COMMAND, Mark::Copy)
    };
    let width = action::draw(
        p,
        COPIED,
        Weight::Plain,
        Size::Compact,
        Some(desktop::copy_glyph(Mark::Copied)),
        ACTION_MAX_WIDTH,
    )
    .1;
    control_with_glyph(
        label,
        &Control::Plain,
        Size::Compact,
        desktop::copy_glyph(mark),
        p,
    )
    .key(format!("computers-{pane}-copy-{place}"))
    .label(spoken)
    .w(width)
    .min_w(width)
    .on_press(move |s: &mut App, tx: &mut Tx| {
        copy(s, pane, command.clone(), place.clone(), None, tx);
    })
}

/// Puts `command` on the clipboard and, once it is there, notes it for the
/// button at `place`, for `lasts` seconds or until its strip changes.
pub(super) fn copy(
    s: &App,
    pane: u64,
    command: String,
    place: String,
    lasts: Option<f64>,
    tx: &mut Tx,
) {
    crate::panes::document::outside::copy_text_then(
        s,
        command,
        tx,
        move |s, window, result, tx| {
            if result.is_err() {
                return;
            }
            let until = lasts.map(|lasts| tx.clock() + lasts);
            if let Some(until) = until {
                tx.wake_at(until);
            }
            let own = &mut s.windows.get_mut(window).panes.computers;
            own.panes.entry(pane).or_default().copied = Some((place, until));
        },
    );
}

fn tick_key(pane: u64) -> String {
    format!("computers-{pane}-pairing-computers")
}

/// The box under the code, pressed anywhere on its line, with its key beside
/// it.
fn tick_row(
    pane: u64,
    fingerprint: &str,
    label: String,
    ticked: bool,
    enabled: bool,
    p: &Palette,
) -> El {
    let fingerprint = fingerprint.to_owned();
    let line = row()
        .key(tick_key(pane))
        .role("checkbox")
        .label(label.clone())
        .checked(ticked)
        .min_w(0.)
        .shrink()
        .items_start()
        .gap(S8)
        .child(row().h(S16).center_y().child(tick_box(p, ticked, enabled)))
        .child(strip_words(label, p.ink).shrink().a11y_hidden());
    let line = if enabled {
        let line = line
            .focusable(true)
            .keyboard_focus_only()
            .focus_on_press()
            .cursor(Cursor::Pointer);
        pressable(line, move |s, tx| {
            tick(s, &fingerprint, !ticked, tx);
            crate::ui::focus(tx, pane_key(pane));
        })
    } else {
        line
    };
    row()
        .min_w(0.)
        .items_start()
        .gap(S6)
        .child(line)
        .child(key_cap(rules::TICK_KEY, p))
}

/// A strip's buttons, each with its key beside it.
pub(super) fn button_group(
    buttons: impl IntoIterator<Item = (El, Option<&'static str>)>,
    narrow: bool,
    p: &Palette,
) -> El {
    // Stacked, each button's row takes the strip's width, so a long label
    // gives way inside it instead of pushing its key out of sight.
    let group = if narrow {
        col().items_stretch()
    } else {
        row().center_y().flex_wrap()
    };
    group
        .gap(S8)
        .min_w(0.)
        .shrink()
        .children(buttons.into_iter().map(|(button, key)| {
            row()
                .min_w(0.)
                .shrink()
                .center_y()
                .gap(S6)
                .child(button)
                .children(key.map(|key| key_cap(key, p)))
        }))
}

fn buttons_row(
    pane: u64,
    fingerprint: &str,
    under: &UnderCode,
    buttons: Vec<Button>,
    narrow: bool,
    enabled: bool,
    p: &Palette,
) -> El {
    let buttons = buttons.into_iter().map(|button| {
        let action = button.action;
        let look = if button.strong {
            Control::Primary
        } else {
            Control::Plain
        };
        let (fingerprint, under) = (fingerprint.to_owned(), under.clone());
        let el = press_if(
            enabled,
            control_if(button.label, &look, Size::Form, enabled, p)
                .key(format!("computers-{pane}-pairing-{}", control_name(action))),
            move |s: &mut App, tx: &mut Tx| {
                if action == Action::ShowOld {
                    show_old(s, pane, &fingerprint, tx);
                } else {
                    press(s, &fingerprint, action, &under, tx);
                }
                crate::ui::focus(tx, pane_key(pane));
            },
        );
        (el, action.key())
    });
    button_group(buttons, narrow, p)
}

/// The name of an action's control, for the gate's log and element keys.
fn control_name(action: Action) -> &'static str {
    match action {
        Action::Pair => "pair",
        Action::Match => "match",
        Action::Mismatch => "no-match",
        Action::Cancel => "cancel",
        Action::Close => "close",
        Action::ShowOld => "show-old",
    }
}

/// Goes from the row of the computer `fingerprint`, whose pairing ended
/// because a computer with the same ID is paired here, to that one's row, and
/// opens it: Unpair is there. Nothing is unpaired by going there. When it is
/// among the removed computers, they are shown first.
fn show_old(s: &mut App, pane: u64, fingerprint: &str, tx: &mut Tx) {
    let Some(old) = computer(s, fingerprint)
        .and_then(|computer| rules::old_one(computer, &s.data.computer_pairing, listed(s)))
        .map(|old| old.fingerprint.clone())
    else {
        return;
    };
    let window = s.windows.id_of(tx.window_key());
    let own = &mut s.windows.get_mut(window).panes.computers;
    let removed = own.panes.get(&pane).is_some_and(|pick| pick.show_removed);
    if !cards::shows_computer(&s.data.computers, removed, &old) {
        own.toggle_removed(pane);
    }
    own.pick(pane, old.clone());
    disclose(s, window, pane, &old, Disclosure::Open);
    tx.scroll_into_view_in(format!("computers-{pane}"), list::row_key(pane, &old));
}

/// The account's computer `fingerprint`, as the list last read names it.
pub(super) fn computer<'a>(s: &'a App, fingerprint: &str) -> Option<&'a Candidate> {
    let list = s.data.computers.read.as_ref()?.as_ref().ok()?;
    list.devices
        .iter()
        .find(|computer| computer.fingerprint == fingerprint)
}

/// A press of `action` in the row of the computer `fingerprint`, by pointer
/// or key. A write goes out only when the strip offers it now and the
/// input gate allows exactly that write for this press. `under` is what stood
/// under the code: once that has changed, "They match" does nothing, and the
/// person looks again.
fn press(s: &mut App, fingerprint: &str, action: Action, under: &UnderCode, tx: &Tx) {
    let Some(computer) = computer(s, fingerprint).cloned() else {
        return;
    };
    let control = format!("pairing-{}-{fingerprint}", control_name(action));
    let kind = actions::press_kind(s, &control, tx);
    if kind == Press::Refused {
        return;
    }
    let along = along(s, &computer);
    let pairing = &s.data.computer_pairing;
    let held = &s.data.computers;
    match rules::press_reviewed(action, &computer, pairing, along, held, under) {
        rules::Press::Ignore => {}
        rules::Press::PutAway => s.data.computer_pairing.put_away(),
        rules::Press::Send(write) => {
            if s.allows_press(tx.window_key(), &control, &write.operation(), kind) {
                computer_pairing::send(s, write);
            }
        }
    }
}

/// A press that pairs this computer with `computer` from a card outside its
/// row: the pairing the row offers, opened once the input gate allows exactly
/// that write for this press. The row then opens under the cursor, so its code
/// shows there.
pub(super) fn open_from_card(
    s: &mut App,
    pane: u64,
    computer: &Candidate,
    control: &str,
    tx: &mut Tx,
) {
    let kind = actions::press_kind(s, control, tx);
    if kind == Press::Refused {
        return;
    }
    let rules::Press::Send(write) =
        rules::press(Action::Pair, computer, &s.data.computer_pairing, None)
    else {
        return;
    };
    if !s.allows_press(tx.window_key(), control, &write.operation(), kind) {
        return;
    }
    computer_pairing::send(s, write);
    let window = s.windows.id_of(tx.window_key());
    let id = &computer.fingerprint;
    if super::cursor(s, window, pane) != Some(id.as_str()) {
        let own = &mut s.windows.get_mut(window).panes.computers;
        own.pick(pane, id.clone());
    }
    disclose(s, window, pane, id, Disclosure::Open);
    tx.scroll_into_view_in(format!("computers-{pane}"), list::row_key(pane, id));
}

/// A pane key for the pairing strip of the open row: `p`, `m`, `n` and `c`
/// press the button they are shown beside, only while it is shown, and `b` the
/// box under the code.
pub(super) fn key(s: &mut App, pane: u64, key: &str, tx: &Tx) -> bool {
    if key == rules::TICK_KEY {
        let window = s.windows.id_of(tx.window_key());
        let Some(id) = visible_open(s, window, pane).map(str::to_owned) else {
            return false;
        };
        let shown =
            introductions::drawn_code(s, window, pane, &id).and_then(|under| under.computers);
        let Some(ticked) = shown.filter(|_| offers_box(s, &id)) else {
            return false;
        };
        tick(s, &id, !ticked, tx);
        return true;
    }
    let Some(action) = Action::of_key(key) else {
        return false;
    };
    let Some(computer) = visible_open(s, tx.window_key(), pane)
        .and_then(|id| computer(s, id))
        .cloned()
    else {
        return false;
    };
    let pairing = &s.data.computer_pairing;
    if !rules::shows(&computer, pairing) || !rules::offers(&computer, pairing).contains(&action) {
        return false;
    }
    let window = s.windows.id_of(tx.window_key());
    let under = introductions::drawn_code(s, window, pane, &computer.fingerprint);
    if action != Action::Match || under.is_some() {
        press(
            s,
            &computer.fingerprint,
            action,
            &under.unwrap_or_default(),
            tx,
        );
    }
    true
}
