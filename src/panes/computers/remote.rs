use alfonso_core::gate::Press;
use alfonso_core::panes::computers::{Control, actions as access, remote as rules};
use rules::{Action, AddStep, Button, Choices, Line, Part, Tone};
use rune::{Cursor, El, Phase, PhysicalInput, col, el, row};

use crate::{
    holder::pane_key,
    palette::Palette,
    state::App,
    ui::{REGULAR, SEMIBOLD},
};

use super::{actions, control, line};
use crate::state::InWindow;
use crate::ui::action::Size;
use crate::ui::scale::{S6, S8, S10, S12};
use actions::{Access, AccessInput};

pub(super) fn panel(s: &InWindow, pane: u64, id: &str) -> Option<El> {
    let adding = s
        .panes
        .computers
        .adding_on(s.id(), pane)
        .filter(|adding| adding.target == id)?;
    let state = &s.data.remote_pairing;
    let p = &s.palette;
    let armed = s.panes.computers.match_armed.is_some();
    let target_name = super::called(s, &adding.target);
    let frame = col()
        .key(format!("computers-{pane}-add-panel"))
        .min_w(0.)
        .shrink()
        .gap(S6)
        .px(S12)
        .py(S10)
        .radius(10.)
        .fill(p.sheet_2);
    Some(match &adding.step {
        AddStep::Picking { at } => {
            let (question, choices) = rules::chooser(target_name, *at, state);
            let frame = frame.child(line(question, 11.5, REGULAR, p.ink).wrap());
            let frame = match choices {
                Choices::List(choices) => frame
                    .children(choices.into_iter().map(|choice| {
                        let index = choice.index;
                        row()
                            .key(format!(
                                "computers-{pane}-add-device-{}",
                                choice.device.fingerprint
                            ))
                            .role("button")
                            .label(choice.label)
                            .focusable(true)
                            .focus_selected(choice.picked)
                            .min_w(0.)
                            .shrink()
                            .gap(S10)
                            .px(S10)
                            .py(S6)
                            .radius(8.)
                            .fill(p.sheet)
                            .border(1., if choice.picked { p.picked_rule } else { p.rule })
                            .border_layout()
                            .cursor(Cursor::Pointer)
                            .child(
                                col()
                                    .min_w(0.)
                                    .shrink()
                                    .grow(1.)
                                    .child(
                                        line(choice.device.name.clone(), 12.5, SEMIBOLD, p.ink)
                                            .truncate(),
                                    )
                                    .child(line(choice.summary, 11., REGULAR, p.ink_3).wrap()),
                            )
                            .on_press(move |s: &mut App, tx: &mut rune::Tx| {
                                actions::pick(s, pane, Some(index), tx);
                                crate::ui::focus(tx, pane_key(pane));
                            })
                    }))
                    .child(line(rules::CHOOSER_KEYS, 11.5, REGULAR, p.ink_3).wrap()),
                Choices::Message(message) => frame.child(status(message, p)),
            };
            frame.child(row().child(button(Action::Cancel.button(), false, pane, p)))
        }
        AddStep::Started { device, class } => {
            let here = rules::this_computer_in_a_command(s.data.computers.inventory.as_ref());
            frame.children(
                rules::started(
                    (device, *class),
                    (target_name, here.as_deref()),
                    state,
                    armed,
                    s.model.now,
                )
                .into_iter()
                .map(|part| match part {
                    Part::Line(message) => status(message, p),
                    Part::Code(code) => line(code, 30., SEMIBOLD, p.ink),
                    Part::Buttons(buttons) => row().gap(S8).min_w(0.).shrink().center_y().children(
                        buttons
                            .into_iter()
                            .map(|shown| button(shown, armed, pane, p)),
                    ),
                }),
            )
        }
    })
}

fn status(message: Line, p: &Palette) -> El {
    let colour = match message.tone {
        Tone::Main => p.ink,
        Tone::Soft => p.ink_2,
        Tone::Quiet => p.ink_3,
        Tone::Danger => p.write_failure(&message.words),
    };
    line(message.words, 11.5, REGULAR, colour).min_w(0.).wrap()
}

fn button(shown: Button, armed: bool, pane: u64, p: &Palette) -> El {
    let is_match = matches!(shown.action, Action::Match);
    let el = control(
        shown.label,
        if is_match {
            &Control::Primary
        } else {
            &Control::Plain
        },
        Size::Form,
        p,
    );
    let el = if is_match && armed {
        el.fill(p.main_fill)
    } else {
        el
    };
    el.key(format!(
        "computers-{pane}-{}",
        actions::action_key(shown.action)
    ))
    .on_press(move |s: &mut App, tx: &mut rune::Tx| {
        actions::attempt(s, pane, shown.action, tx);
        crate::ui::focus(tx, pane_key(pane));
    })
}

/// How far the hold on `target`'s button is, if it is held now.
fn held(s: &InWindow, target: &Access) -> Option<f32> {
    let key = target.key();
    s.windows.get(s.id()).holds.progress(&key).or_else(|| {
        s.panes
            .computers
            .preview_hold
            .as_ref()
            .and_then(|(id, progress)| (*id == key).then_some(*progress))
    })
}

/// The words on `target`'s button: `label`, or what to do while it is held.
pub(super) fn hold_words(s: &InWindow, label: &'static str, target: &Access) -> &'static str {
    if held(s, target).is_some() {
        access::KEEP_HOLDING
    } else {
        label
    }
}

pub(super) fn hold_control(s: &InWindow, pane: u64, label: &'static str, target: Access) -> El {
    let p = &s.palette;
    let progress = held(s, &target);
    let label = hold_words(s, label, &target);
    row()
        .key(target.button(pane))
        .role("button")
        .label(label)
        .focusable(true)
        .no_focus_ring()
        .cursor(Cursor::Pointer)
        .h(26.)
        .px(S12)
        .center_y()
        .radius(7.)
        .fill(p.ink)
        .clip_rounded(7.)
        .children(progress.map(|progress| {
            row()
                .absolute(0., 0.)
                .w_full()
                .h_full()
                .a11y_hidden()
                .children([
                    el().grow(progress.max(0.001))
                        .h_full()
                        .fill(p.sheet.alpha(0.25)),
                    el().grow((1. - progress).max(0.001)).h_full(),
                ])
        }))
        .child(line(label, 12., SEMIBOLD, p.sheet).nowrap())
        .on_drag(move |s: &mut App, drag, tx| match drag.phase {
            Phase::Down => actions::access(
                s,
                pane,
                target.clone(),
                AccessInput::Down,
                Press::of_pointer(false, drag.clicks as usize),
                tx,
            ),
            Phase::Up => {
                s.release_computer_hold(None, tx);
            }
            Phase::Move => {}
        })
        .on_key_up(actions::release_key)
        .on_physical_input(move |s: &mut App, input, tx| {
            if matches!(input, PhysicalInput::FocusLost) {
                s.reset_focus_lost(tx);
            }
            false
        })
}
