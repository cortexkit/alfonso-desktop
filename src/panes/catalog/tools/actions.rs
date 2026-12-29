//! What a tool's row lets the person do: the switch, Review… or the
//! state's words at the end of its line; under it, why the last change to
//! the tool didn't go through; among an open row's details, Change label…
//! and the Turn off a line without a switch can't carry (the controls each
//! row offers are `alfonso_core::panes::connections::tools::face`); the
//! inline review of a tool awaiting approval and the label editor; and what
//! each press does.
//!
//! Review… and Change label… only open a draft in this window, and Cancel
//! or Escape only closes it: none of them sends anything. The switch (Turn
//! off or Turn on…), Turn off, Approve… and Save are ordinary presses
//! through the input gate, with no hold and no question of the app's own:
//! Service Connections asks this computer's own confirmation where a change
//! needs it. Each press is checked against the target, row and draft the
//! window drew it for (`Shared::check`) before the gate is asked, so a
//! control drawn before any of them changed does nothing, and the change it
//! asks for goes out once. While a review or label editor is open on a row,
//! its own controls are the row's only ones.

use alfonso_core::panes::connections::tools::shared::{DraftKind, Local, Press, View};
use alfonso_core::panes::connections::tools::target::Target;
use alfonso_core::panes::connections::tools::write::Action;
use alfonso_core::panes::connections::tools::{
    self as rules, CHOICES, Choice, Face, Offer, StateControl,
};
use alfonso_core::spoken;
use alfonso_core::wire::connections::tools::Tool;
use rune::{Cursor, El, Key, KeyEvent, Tx, col, el, row, text};

use super::rows::{chip, status_tone};
use super::{CANCEL, LABEL_HELP, LABEL_QUESTION, SAVE, review_question, tool_id, words};
use crate::icons;
use crate::shown::Shown;
use crate::state::{App, WindowId};
use crate::ui::action::{Size, Weight};
use crate::ui::icon;
use crate::ui::scale::{
    self, RADIUS_CARD, S8, S10, TEXT, TOOL_CHOICE, TOOL_DESCRIPTION, TOOL_GAP, TOOL_LOCK,
    TOOL_MARK, pill,
};
use crate::ui::tick::round_mark;

/// The switch's track, and the knob that slides in it.
const TRACK_WIDTH: f32 = 29.;
const TRACK_HEIGHT: f32 = 17.;
const KNOB: f32 = 13.;
/// The room between the knob and the track's ends.
const KNOB_INSET: f32 = (TRACK_HEIGHT - KNOB) / 2.;
/// How a switch that can't be pressed now is drawn: faded, as a plain
/// button that can't be pressed is.
const UNPRESSABLE: f32 = 0.55;

/// The control `control` of the row of the tool `id` ([`tool_id`]).
pub(super) fn control_key(pane: u64, id: &str, control: &str) -> String {
    format!("catalog-{pane}-tool-{id}-{control}")
}

/// A control of the one draft a window can have open. Its row changes as
/// the draft moves, so its key names no row.
pub(super) fn draft_key(pane: u64, control: &str) -> String {
    format!("catalog-{pane}-tools-draft-{control}")
}

/// The label editor's choice `choice`.
pub(super) fn choice_key(pane: u64, choice: Choice) -> String {
    draft_key(pane, &format!("label-{}", choice_name(choice)))
}

/// The name a key gives the choice `choice`.
fn choice_name(choice: Choice) -> &'static str {
    match choice {
        Choice::Read => "read",
        Choice::Write => "write",
        Choice::Destructive => "destructive",
    }
}

/// The open draft as a whole: the review or the label editor.
pub(super) fn whole_key(pane: u64) -> String {
    draft_key(pane, "whole")
}

/// Where a row is drawn: the window, the pane, the part of its keys that
/// names its tool and the target whose list it is.
pub(super) struct At<'a> {
    pub window: WindowId,
    pub pane: u64,
    pub id: &'a str,
    pub target: &'a Target,
}

/// The draft this window has open on `tool`'s row, if any.
fn drafted(local: &Local, at: &At, tool: &Tool) -> Option<DraftKind> {
    local
        .draft()
        .filter(|draft| draft.target == *at.target && draft.tool == tool.name)
        .map(|draft| draft.kind)
}

/// `controls`, under a key that names `part` of the row and the row and
/// draft as they have stood since they were drawn: Rune releases a held
/// pointer on the current handler at the pressed path, so the path is
/// reused only while the same row and draft have stood.
fn held(at: &At, view: &View, local: &Local, tool: &Tool, part: &str, controls: El) -> El {
    row()
        .key(control_key(
            at.pane,
            at.id,
            &format!("{part}-{}", view.controls_key(local, &tool.name)),
        ))
        .min_w(0.)
        .child(controls)
}

/// The state's words in a chip, with nothing to press.
fn state_words(s: &App, status: &'static str) -> El {
    chip(status, status_tone(status, &s.palette))
}

/// What the end of `tool`'s line shows for its state ([`Face::state_control`]):
/// a switch, Review… or the state's words. A switch can be pressed only
/// while the list is fresh, no change to the tool is out and no draft is
/// open on the row; Review… gives way to the state's words while its
/// review is open.
pub(super) fn state(s: &App, at: &At, tool: &Tool, face: &Face) -> El {
    let control = face.state_control();
    let Some(view) = s.data.connection_tools.shared.view(at.target) else {
        return state_words(s, face.status);
    };
    let local = &s.windows.get(at.window).panes.catalog.tools.local;
    let live = view.live(&tool.name);
    let drafted = drafted(local, at, tool);
    let drawn = match control {
        StateControl::Switch { on, pressable } => {
            let action = if on { Action::TurnOff } else { Action::TurnOn };
            switch(
                s,
                at,
                tool,
                (on, pressable && drafted.is_none()),
                live,
                view.press(tool, action, local),
            )
        }
        StateControl::Review if drafted.is_some() => state_words(s, face.status),
        StateControl::Review => opener(s, at, tool, DraftKind::Review, live),
        StateControl::Words(status) => state_words(s, status),
    };
    held(at, &view, local, tool, "state", drawn)
}

/// The switch at the end of an on or off tool's line: On or Off beside its
/// track. Where the row offers the change (`offered`), a press, Space or
/// Return sends Turn off or Turn on… as `press`, while `live`; elsewhere
/// it only shows the state. A screen reader hears it as a switch named for
/// the tool, on or off.
fn switch(
    s: &App,
    at: &At,
    tool: &Tool,
    (on, offered): (bool, bool),
    live: bool,
    press: Press,
) -> El {
    let p = &s.palette;
    let control = match (offered, on) {
        (false, _) => "switch",
        (true, true) => "turn-off",
        (true, false) => "turn-on",
    };
    let enabled = offered && live;
    let key = control_key(at.pane, at.id, control);
    let track = row()
        .size(TRACK_WIDTH, TRACK_HEIGHT)
        .radius(pill(TRACK_HEIGHT))
        .fill(if on { p.ok } else { p.ink_4 })
        .px(KNOB_INSET)
        .center_y()
        .child(el().size(KNOB, KNOB).radius(pill(KNOB)).fill(p.sheet));
    let track = if on { track.justify_end() } else { track };
    let face = row()
        .key(key.clone())
        .role("switch")
        .label(tool.title.clone())
        .checked(on)
        .focusable(enabled)
        .keyboard_focus_only()
        .disabled(!enabled)
        .cursor(crate::ui::hand_if(enabled))
        .gap(TOOL_GAP)
        .center_y()
        .child(words(if on { rules::ON } else { rules::OFF }, TEXT, p.ink_2).a11y_hidden())
        .child(track.a11y_hidden());
    if !enabled {
        return face.opacity(UNPRESSABLE);
    }
    let pane = at.pane;
    crate::ui::pressable(face, move |s: &mut App, tx: &mut Tx| {
        write(s, pane, &key, &press, tx);
    })
}

/// Why the last change to `tool` didn't go through, or may not have.
pub(super) fn notice(s: &App, at: &At, tool: &Tool) -> Option<El> {
    let words = s
        .data
        .connection_tools
        .shared
        .view(at.target)?
        .notice(&tool.name)?;
    let p = &s.palette;
    Some(
        row()
            .key(control_key(at.pane, at.id, "notice"))
            .role("status")
            .label(words)
            .w_full()
            .min_w(0.)
            .items_start()
            .gap(S8)
            .px(S10)
            .py(S8)
            .radius(RADIUS_CARD)
            .fill(p.warn.alpha(0.08))
            .child(icon(&icons::SHIELD_ALERT, TOOL_MARK, p.warn).a11y_hidden())
            .child(
                text(words)
                    .font(TOOL_DESCRIPTION)
                    .color(p.ink)
                    .grow(1.)
                    .min_w(0.)
                    .wrap()
                    .a11y_hidden(),
            ),
    )
}

/// The last line of an open row: who gave the tool its label, then Change
/// label… and the Turn off its line has no switch for, where the row
/// offers them and no draft is open on it.
pub(super) fn footer(s: &App, at: &At, tool: &Tool, face: &Face) -> El {
    let p = &s.palette;
    let line = row()
        .w_full()
        .min_w(0.)
        .flex_wrap()
        .gap(S8)
        .center_y()
        .child(words(face.source, TEXT, p.ink_3));
    let Some(view) = s.data.connection_tools.shared.view(at.target) else {
        return line;
    };
    let local = &s.windows.get(at.window).panes.catalog.tools.local;
    if drafted(local, at, tool).is_some() {
        return line;
    }
    let live = view.live(&tool.name);
    let mut controls = Vec::new();
    if face.offer.label {
        controls.push(opener(s, at, tool, DraftKind::Label(None), live));
    }
    if face.turn_off_in_details() {
        controls.push(
            write_button(
                s,
                at.pane,
                control_key(at.pane, at.id, "turn-off"),
                rules::TURN_OFF,
                (Weight::Plain, Size::Compact),
                live,
                view.press(tool, Action::TurnOff, local),
            )
            .label(spoken::about(
                rules::TURN_OFF,
                &tool.title,
                sentences::Language::English,
            )),
        );
    }
    if controls.is_empty() {
        return line;
    }
    line.child(held(
        at,
        &view,
        local,
        tool,
        "footer",
        row().min_w(0.).flex_wrap().gap(S8).children(controls),
    ))
}

/// The review or the label editor this window has open on `tool`'s row,
/// which offers `offer`: none when none is, or the row no longer offers
/// it.
pub(super) fn draft(s: &App, at: &At, tool: &Tool, offer: Offer) -> Option<El> {
    let view = s.data.connection_tools.shared.view(at.target)?;
    let local = &s.windows.get(at.window).panes.catalog.tools.local;
    let draft = local
        .draft()
        .filter(|draft| draft.target == *at.target && draft.tool == tool.name)?;
    let live = view.live(&tool.name);
    let press = |action| view.press(tool, action, local);
    // A draft still open on a row that changed under it is closed at the
    // next poll; until then nothing in it can be pressed.
    let fits = draft.revision == tool.revision;
    let drawn = match draft.kind {
        DraftKind::Review if offer.review => {
            review(s, at, tool, live && fits, press(Action::Approve))
        }
        DraftKind::Label(chosen) if offer.label => {
            let save = chosen
                .filter(|_| live && local.can_save(tool))
                .map(|choice| press(Action::Label(choice)));
            label_editor(s, at, chosen, save)
        }
        _ => return None,
    };
    Some(held(at, &view, local, tool, "draft", drawn.w_full()))
}

/// A button of the row, at the row height, or of its draft, at the form
/// height of a form's answers. A disabled one has no press at all, so
/// pressing it does nothing.
fn button(
    s: &App,
    key: String,
    words: &'static str,
    (weight, size): (Weight, Size),
    enabled: bool,
    pressed: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let button = super::super::command(&s.palette, words, weight, size, enabled).key(key);
    if enabled {
        button.on_press(pressed)
    } else {
        button
    }
}

/// A button that sends the change `press` asks for, through the gate.
fn write_button(
    s: &App,
    pane: u64,
    key: String,
    words: &'static str,
    look: (Weight, Size),
    enabled: bool,
    press: Press,
) -> El {
    let control = key.clone();
    button(s, key, words, look, enabled, move |s, tx| {
        write(s, pane, &control, &press, tx);
    })
}

/// Review… or Change label…, which open the draft `kind` on `tool`'s row
/// in this window.
fn opener(s: &App, at: &At, tool: &Tool, kind: DraftKind, live: bool) -> El {
    let (control, words, weight) = match kind {
        DraftKind::Review => ("review", rules::REVIEW, Weight::Primary),
        DraftKind::Label(_) => ("change-label", rules::CHANGE_LABEL, Weight::Plain),
    };
    let (pane, target, row) = (at.pane, at.target.clone(), tool.clone());
    button(
        s,
        control_key(at.pane, at.id, control),
        words,
        (weight, Size::Compact),
        live,
        move |s, tx| open(s, pane, &target, &row, kind, tx),
    )
    .label(spoken::about(
        words,
        &tool.title,
        sentences::Language::English,
    ))
}

/// A line across the row, over its open draft.
fn rule(s: &App) -> El {
    el().w_full().h(1.).fill(s.palette.rule)
}

/// The inline review of `tool`, held for approval: what approving it means,
/// Cancel, and Approve…, which can be pressed when `enabled`.
fn review(s: &App, at: &At, tool: &Tool, enabled: bool, approve: Press) -> El {
    let p = &s.palette;
    let question = review_question(&tool.title);
    col()
        .key(whole_key(at.pane))
        .role("group")
        .label(question.clone())
        .w_full()
        .min_w(0.)
        .gap(TOOL_GAP)
        .child(rule(s))
        .child(
            text(question)
                .font(scale::TITLE)
                .color(p.ink)
                .min_w(0.)
                .wrap_anywhere(),
        )
        .child(
            text(rules::review_sentence(tool))
                .font(TOOL_DESCRIPTION)
                .color(p.ink_3)
                .min_w(0.)
                .wrap(),
        )
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .center_y()
                .child(cancel(s, at.pane))
                .child(write_button(
                    s,
                    at.pane,
                    draft_key(at.pane, "approve"),
                    rules::APPROVE,
                    (Weight::Primary, Size::Form),
                    enabled,
                    approve,
                ))
                // This computer's own confirmation follows the press.
                .child(icon(&icons::LOCK, TOOL_LOCK, p.ink_3).a11y_hidden()),
        )
}

/// The label editor: the labels the person may give the tool, the one
/// chosen marked, and Save, which can be pressed with `save` once a label
/// other than the tool's own is chosen.
fn label_editor(s: &App, at: &At, chosen: Option<Choice>, save: Option<Press>) -> El {
    let p = &s.palette;
    let pane = at.pane;
    let choices = col()
        .key(draft_key(pane, "labels"))
        .role("radiogroup")
        .label(LABEL_QUESTION)
        .focus_group()
        .w_full()
        .min_w(0.)
        .children(
            CHOICES
                .iter()
                .enumerate()
                .map(|(i, &choice)| choice_row(s, pane, i, choice, chosen == Some(choice))),
        );
    let saving = save.clone();
    let save_key = draft_key(pane, "save");
    let control = save_key.clone();
    col()
        .key(whole_key(pane))
        .w_full()
        .min_w(0.)
        .gap(TOOL_GAP)
        .child(rule(s))
        .child(
            text(LABEL_QUESTION)
                .font(scale::TITLE)
                .color(p.ink)
                .min_w(0.)
                .wrap(),
        )
        .child(choices)
        .child(
            text(LABEL_HELP)
                .font(TOOL_DESCRIPTION)
                .color(p.ink_3)
                .min_w(0.)
                .wrap(),
        )
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .center_y()
                .child(cancel(s, pane))
                // Under a key naming the label chosen: a press held on
                // Save while the choice changed does nothing.
                .child(
                    row()
                        .key(draft_key(
                            pane,
                            &format!("save-for-{}", chosen.map_or("none", choice_name)),
                        ))
                        .child(button(
                            s,
                            save_key,
                            SAVE,
                            (Weight::Primary, Size::Form),
                            save.is_some(),
                            move |s, tx| {
                                if let Some(press) = &saving {
                                    write(s, pane, &control, press, tx);
                                }
                            },
                        )),
                ),
        )
}

/// One label the editor offers. Pressing it, by a click, Return or Space,
/// chooses it, and so does an arrow. Save saves the choice made.
fn choice_row(s: &App, pane: u64, index: usize, choice: Choice, picked: bool) -> El {
    let p = &s.palette;
    row()
        .key(choice_key(pane, choice))
        .role("radio")
        .label(choice.words())
        .position_in_set(index + 1, CHOICES.len())
        .checked(picked)
        .focusable(true)
        .focus_selected(picked)
        .cursor(Cursor::Pointer)
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S8)
        .pt(if index == 0 { 0. } else { TOOL_GAP })
        .child(round_mark(p, picked, true))
        .child(
            text(choice.words())
                .font(TOOL_CHOICE)
                .color(p.ink)
                .min_w(0.)
                .shrink()
                .truncate()
                .a11y_hidden(),
        )
        .on_press(move |s: &mut App, tx: &mut Tx| choose(s, choice, tx))
}

/// Cancel, which closes the draft and changes nothing else.
fn cancel(s: &App, pane: u64) -> El {
    button(
        s,
        draft_key(pane, "cancel"),
        CANCEL,
        (Weight::Plain, Size::Form),
        true,
        move |s, tx| {
            close(s, pane, tx);
        },
    )
}

// ---- Presses

/// The window a press or a key `tx` handles came from.
fn window_of(s: &App, tx: &Tx) -> Option<WindowId> {
    s.windows.id(tx.window_key())
}

/// Opens the draft `kind` on `row` of `target`, drawn in the window `tx`
/// handles, while that row is still the one listed and can be changed.
pub(super) fn open(
    s: &mut App,
    pane: u64,
    target: &Target,
    row: &Tool,
    kind: DraftKind,
    tx: &mut Tx,
) {
    let Some(window) = window_of(s, tx).filter(|&window| super::shows(s, window, target)) else {
        return;
    };
    let shared = &Shown::peek(&s.data.connection_tools).shared;
    let mut opened = false;
    Shown::apply(&mut s.windows.get_mut(window).panes.catalog, |own| {
        let local = &mut own.tools.local;
        opened = match kind {
            DraftKind::Review => local.review(shared, target, row),
            DraftKind::Label(_) => local.edit_label(shared, target, row),
        };
        opened
    });
    if !opened {
        return;
    }
    // The keyboard goes into the draft: to Cancel in the review, so a stray
    // Return approves nothing; to the label chosen in the editor.
    let focus = match kind {
        DraftKind::Review => draft_key(pane, "cancel"),
        DraftKind::Label(_) => choice_key(pane, Choice::of(row.label).unwrap_or(CHOICES[0])),
    };
    crate::ui::focus_when_shown(tx, focus);
    crate::ui::sight::show(tx, super::super::side::scroll_key(pane), whole_key(pane));
}

/// Picks `choice` in the label editor open in the window `tx` handles.
fn choose(s: &mut App, choice: Choice, tx: &mut Tx) {
    let Some(window) = window_of(s, tx) else {
        return;
    };
    Shown::apply(&mut s.windows.get_mut(window).panes.catalog, |own| {
        own.tools.local.choose(choice)
    });
}

/// Closes the draft open in the window `tx` handles, and gives the keyboard
/// back to the control that opened it. False when none is open.
pub(super) fn close(s: &mut App, pane: u64, tx: &mut Tx) -> bool {
    let Some(window) = window_of(s, tx) else {
        return false;
    };
    let own = &Shown::peek(&s.windows.get(window).panes.catalog).tools;
    let Some(draft) = own.local.draft() else {
        return false;
    };
    let opener = match draft.kind {
        DraftKind::Review => "review",
        DraftKind::Label(_) => "change-label",
    };
    // A draft opens only on a row that offers it, never on one whose name
    // the server repeats, so its tool is the first and only of its name.
    let listed = s
        .data
        .connection_tools
        .shared
        .view(&draft.target)
        .and_then(|view| view.list())
        .is_some_and(|list| list.tools.iter().any(|tool| tool.name == draft.tool));
    let opener = control_key(pane, &tool_id(&draft.target, &draft.tool, 0), opener);
    Shown::apply(&mut s.windows.get_mut(window).panes.catalog, |own| {
        own.tools.local.cancel()
    });
    if listed {
        crate::ui::focus_when_shown(tx, opener);
    }
    true
}

/// Tab, or Shift+Tab, while the keyboard is in the draft open in pane
/// `pane`: it moves through the draft's controls in order (the choices as
/// one stop, Cancel, then Approve… or Save when they can be pressed). Past
/// the last one the key isn't taken, so it goes on to the side's next control;
/// before the first one the keyboard goes to the pane. The caller has checked
/// that the keyboard is in the draft.
pub(super) fn tab(s: &App, pane: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key != Key::Tab || ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || ev.mods.logo {
        return false;
    }
    let stops = stops(s, pane, tx);
    let choices = draft_key(pane, "label-");
    let at = tx.focused().and_then(|focused| {
        if focused.starts_with(&choices) {
            Some(0)
        } else {
            stops.iter().position(|stop| stop == focused)
        }
    });
    let next = match (at, ev.mods.shift) {
        (Some(at), true) => at.checked_sub(1).and_then(|at| stops.get(at)),
        (Some(at), false) => stops.get(at + 1),
        (None, false) => stops.first(),
        (None, true) => stops.last(),
    };
    match next {
        Some(stop) => crate::ui::focus(tx, stop.clone()),
        None if ev.mods.shift => crate::ui::focus(tx, crate::holder::pane_key(pane)),
        None => return false,
    }
    true
}

/// The draft's controls Tab stops at, in order: those that can be pressed.
fn stops(s: &App, pane: u64, tx: &Tx) -> Vec<String> {
    let Some(window) = window_of(s, tx) else {
        return Vec::new();
    };
    let local = &s.windows.get(window).panes.catalog.tools.local;
    let Some(draft) = local.draft() else {
        return Vec::new();
    };
    let view = s.data.connection_tools.shared.view(&draft.target);
    let row = view
        .and_then(|view| view.list())
        .and_then(|list| list.tools.iter().find(|tool| tool.name == draft.tool))
        .filter(|row| row.revision == draft.revision);
    let live = row.is_some() && view.is_some_and(|view| view.live(&draft.tool));
    let cancel = draft_key(pane, "cancel");
    match draft.kind {
        DraftKind::Review => {
            let mut stops = vec![cancel];
            stops.extend(live.then(|| draft_key(pane, "approve")));
            stops
        }
        DraftKind::Label(chosen) => {
            let mut stops = vec![choice_key(pane, chosen.unwrap_or(CHOICES[0])), cancel];
            let saves = live && row.is_some_and(|row| local.can_save(row));
            stops.extend(saves.then(|| draft_key(pane, "save")));
            stops
        }
    }
}

/// A press on the write control keyed `control` in pane `pane`, drawn as
/// `press`: when the window still shows what it drew, and the input gate
/// lets the press through, the change goes out once.
pub(super) fn write(s: &mut App, pane: u64, control: &str, press: &Press, tx: &mut Tx) {
    let Some(window) = window_of(s, tx).filter(|&window| super::shows(s, window, &press.target))
    else {
        return;
    };
    let local = &Shown::peek(&s.windows.get(window).panes.catalog)
        .tools
        .local;
    // Checked before the gate, which uses up the press's one authorisation.
    let Some(write) = Shown::peek(&s.data.connection_tools)
        .shared
        .check(press, local)
    else {
        return;
    };
    if !s.allows(control, &write.operation(), tx) {
        return;
    }
    let drafted = matches!(write.action, Action::Approve | Action::Label(_));
    crate::source::connection_tools::write(s, write);
    // The draft the change came from closes now that its tool is changing,
    // and the keyboard goes back to the pane it was in.
    super::keep(s);
    if drafted {
        crate::ui::focus(tx, crate::holder::pane_key(pane));
    }
}
