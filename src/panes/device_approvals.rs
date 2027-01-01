//! Draw core's pending device requests and the record of answers from here.

use std::collections::HashMap;

use alfonso_core::panes::device_approvals::{
    self as rules, Actions, CardView, Key as Shortcut, OwnRequest, View,
};
use alfonso_core::spoken;
use alfonso_core::wire::device_approvals::{Answer, Card, Decision};
use rune::{Cursor, El, Key, KeyEvent, Mods, Tx, col, el, row};

use super::flows::caption;
use super::room_list::{END, scroll, step_key, words};
use super::{Drawn, GUTTER, note, notice, room};
use crate::dialog::one_holder::By;
use crate::palette::Palette;
use crate::state::{App, InWindow};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{CONTROL_REGULAR, S2, S4, S6, S8, S10, S12};
use crate::ui::{REGULAR, SEMIBOLD};
use crate::views::Component;

#[cfg(test)]
pub(crate) mod calls;
mod code_entry;
pub(crate) mod dialog;

/// This app's own request while it waits to join the account.
pub(crate) fn own_request(s: &App) -> Option<OwnRequest> {
    crate::panes::computers::desktop::own_request(s)
}

/// Each approvals pane holds its own position in the shared list. Each
/// window keeps its own, in its `PaneViews`.
#[derive(Default)]
pub struct State {
    cursor: HashMap<u64, Option<usize>>,
    check: Option<CheckFeedback>,
}

const CHECK_WAKE: rune::WakeKey = rune::WakeKey::new(0x4445_5649_4345_4348);

struct CheckFeedback {
    wait: action::Waiting,
    was_stale: bool,
}

/// Draws the account's pending requests, not of any one Alfonso.
pub fn pane(s: &InWindow, pane: u64) -> Option<Drawn> {
    let [_, h] = room(pane)?;
    let own = own_request(s);
    let shown = match rules::view(
        &s.data.device_approvals,
        // The card the arrows reached shows its ring only while the pane
        // holds the keyboard.
        super::ringed(
            s,
            pane,
            s.window()
                .panes
                .device_approvals
                .cursor
                .get(&pane)
                .copied()
                .flatten(),
        ),
        s.model.now,
        s.zone(),
        own.as_ref(),
    ) {
        View::Reading => return Some(notice(s, pane, Component::DeviceApprovals, rules::READING)),
        View::Failed(reason) => return Some(notice(s, pane, Component::DeviceApprovals, &reason)),
        View::List(list) => list,
    };
    let p = &s.palette;
    let key = format!("device-approvals-{pane}");
    // Keep what stands under the cards in one column whose height an empty
    // list's look leaves room for.
    let below = format!("device-approvals-below-{pane}");
    let mut tail = col().key(below.clone()).w_full().min_w(0.).gap(S8);
    let has_tail = shown.unreadable.is_some() || shown.ended.is_some() || shown.stale.is_some();
    tail = tail.children(shown.unreadable.as_deref().map(|line| note(line, p)));
    if let Some(ended) = shown.ended {
        tail = tail
            .child(el().pt(S8).child(caption(ended.heading, p)))
            .children(
                ended
                    .lines
                    .into_iter()
                    .map(|line| words(line, 12., REGULAR, p.ink_2).wrap_anywhere()),
            );
    }
    let tail = tail.children(shown.stale.map(|line| note(line, p)));
    // An empty list's look fills the scrolling viewport inside the list's
    // gutters and its padding at the end, above whatever stands under it.
    let under = rune::memo::layout_size(&below).map_or(0., |[_, h]| h + 8.);
    let room = super::empty_room(
        pane,
        &key,
        [2. * GUTTER, END + if has_tail { under } else { 0. }],
    );
    let content = col()
        .w_full()
        .min_w(0.)
        .px(GUTTER)
        .pb(END)
        .gap(S8)
        .children(shown.empty.map(|empty| {
            super::empty(p, &crate::icons::SHIELD_CHECK, &empty, room, |short| {
                note(short, p)
            })
        }))
        .children(shown.cards.into_iter().map(|item| {
            let target = rules::picked(&s.data.device_approvals, Some(item.index));
            card(s, item, target, pane, p)
        }))
        .children(has_tail.then_some(tail));
    Some(Drawn {
        body: scroll(key, h).child(content),
        count: Some(shown.count),
        bare: false,
        trailing: None,
        recessed: true,
        column: None,
    })
}

fn card(s: &InWindow, item: CardView, target: Option<&Card>, pane: u64, p: &Palette) -> El {
    let index = item.index;
    let own = item.own;
    let sending = matches!(&item.actions, Actions::Sending(_));
    let actions = match item.actions {
        Actions::CheckAgain { reason, label } => {
            let key = format!("device-check-{pane}-{index}");
            let check = s.window().panes.device_approvals.check.as_ref();
            let title = check.map_or(label, |check| check.wait.words(label, "Checking…"));
            let control = if check.is_some() || s.data.device_approvals.checking_again() {
                action::waiting_face(
                    p,
                    label,
                    title,
                    Weight::Plain,
                    Size::Compact,
                    crate::ui::scale::ACTION_MAX_WIDTH,
                )
                .0
            } else {
                button(key.clone(), label, false, p)
                    .focusable(true)
                    .keyboard_focus_only()
                    .press_on_return()
                    .on_press(check_again)
            };
            col()
                .gap(S6)
                .child(words(reason, 12., REGULAR, p.page_warning).wrap_anywhere())
                .child(
                    row().child(
                        control
                            .key(key)
                            .label(spoken::about(
                                title,
                                &item.name,
                                sentences::Language::English,
                            ))
                            .preserve_focus_on_press(true),
                    ),
                )
        }
        Actions::Decide(controls) | Actions::Sending(controls) => {
            row()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .flex_wrap()
                .children(controls.into_iter().map(|control| {
                    let primary = control.decision == Decision::Approve;
                    let suffix = if primary { "approve" } else { "cancel" };
                    // A press acts on the device on this card, not whatever a new
                    // read has since put at this position.
                    let target = target.cloned();
                    let key = format!("device-{suffix}-{pane}-{index}");
                    let control_key = key.clone();
                    let button = button(key, control.label, primary, p).label(spoken::about(
                        control.label,
                        &item.name,
                        sentences::Language::English,
                    ));
                    if sending {
                        return action::dim_waiting(button);
                    }
                    button.on_press(move |s: &mut App, tx: &mut Tx| {
                        let Some(card) = &target else {
                            return;
                        };
                        if own && primary {
                            approve_own(s, card, &control_key, tx);
                        } else {
                            tx.instant();
                            dialog::open(s, By::Press(tx), card.clone(), control.decision);
                        }
                    })
                }))
        }
    };
    col()
        .key(format!("device-{pane}-{index}"))
        .w_full()
        .min_w(0.)
        .gap(S4)
        .px(S12)
        .py(S10)
        .radius(12.)
        .fill(p.sheet)
        .border(1., if item.reached { p.picked_rule } else { p.rule })
        .border_layout()
        .child(words(item.title, 12., REGULAR, p.ink_2).wrap())
        .child(words(item.name, 14., SEMIBOLD, p.ink).min_w(0.).truncate())
        .child(words(item.facts, 11.5, REGULAR, p.ink_3).wrap())
        .children(
            (item.code.is_some() || item.instructions.is_some()).then(|| {
                col()
                    .min_w(0.)
                    .gap(S2)
                    .py(S4)
                    .children(
                        item.code
                            .map(|code| words(code, 20., SEMIBOLD, p.ink).wrap()),
                    )
                    .children(
                        item.instructions
                            .map(|line| words(line, 11.5, REGULAR, p.ink_3).wrap_anywhere()),
                    )
            }),
        )
        .children(
            item.deadline
                .map(|line| words(line, 12., REGULAR, p.ink_2).wrap()),
        )
        .children(
            item.reach
                .map(|line| words(line, 12., REGULAR, p.ink_2).wrap()),
        )
        .children(
            item.hold
                .map(|line| words(line, 11.5, REGULAR, p.ink_3).wrap()),
        )
        .children(
            item.replacement
                .map(|line| words(line, 12., REGULAR, p.page_warning).wrap()),
        )
        .children(item.refusal.as_ref().map(|line| {
            let draw_line =
                |text: &str| words(text, 12., REGULAR, p.write_failure(text)).wrap_anywhere();
            if item.refusal_setup_required {
                let offer = crate::ui::setup_offer::confirmation(s, line, true);
                crate::ui::setup_offer::element(
                    s,
                    &format!("device-setup-offer-{pane}-{index}"),
                    &offer,
                    draw_line,
                )
            } else {
                draw_line(line)
            }
        }))
        .child(col().w_full().min_w(0.).pt(S4).child(actions))
}

/// A card's command. It takes no keyboard focus: the pane's own keys move
/// between the cards and answer the one reached.
fn button(key: String, label: &'static str, primary: bool, p: &Palette) -> El {
    let weight = if primary {
        Weight::Primary
    } else {
        Weight::Plain
    };
    action::draw(
        p,
        label,
        weight,
        Size::Compact,
        None,
        crate::ui::scale::ACTION_MAX_WIDTH,
    )
    .0
    .key(key)
    .cursor(Cursor::Pointer)
}

/// Approves this app's own request from its card in one press, filling in
/// the code the app holds. The press passes the input gate like any answer;
/// Callosum then asks for this computer's own check before it sends.
fn approve_own(s: &mut App, card: &Card, control: &str, tx: &mut Tx) {
    // The request may have ended since the card was drawn. Only a card still
    // known for certain to be this app's own is approved without a code.
    let own = own_request(s);
    if !rules::own(card, own.as_ref()) || !rules::answerable(card, &s.data.device_approvals) {
        return;
    }
    let Ok(code) = rules::dialog::code(card, Decision::Approve, "", own.as_ref(), false) else {
        return;
    };
    if !s.allows(
        control,
        &rules::dialog::operation(card, Decision::Approve),
        tx,
    ) {
        return;
    }
    tx.instant();
    if s.answer_device(card.clone(), Decision::Approve, code)
        .is_none()
    {
        s.data
            .device_approvals
            .answered(card.clone(), Answer::Refused(rules::dialog::NO_LINK.into()));
    }
}

pub(super) fn button_face(label: &str, primary: bool, p: &Palette) -> El {
    let face = row()
        .h(CONTROL_REGULAR)
        .px(S12)
        .radius(8.)
        .center_y()
        .child(
            words(
                label,
                12.5,
                SEMIBOLD,
                if primary { p.main_ink } else { p.ink },
            )
            .nowrap(),
        );
    if primary {
        face.fill(p.main_fill)
    } else {
        face.border(1., p.control_rule).border_layout()
    }
}

fn check_again(s: &mut App, tx: &mut Tx) {
    if s.data.device_approvals.checking_again()
        || s.windows
            .get(tx.window_key())
            .panes
            .device_approvals
            .check
            .is_some()
    {
        return;
    }
    let now = crate::gate::now(s);
    let wait = action::Waiting::start(now);
    let was_stale = s.data.device_approvals.failed.is_some();
    s.windows
        .get_mut(tx.window_key())
        .panes
        .device_approvals
        .check = Some(CheckFeedback { wait, was_stale });
    wait.wake(now, CHECK_WAKE, tx);
    let held = &mut s.data.device_approvals;
    held.want_recheck();
    held.ask_now();
    s.wake_for_poll();
}

pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let changed = dialog::poll(s, tx);
    let now = crate::gate::now(s);
    let Some(check) = &s.windows.get(tx.window_key()).panes.device_approvals.check else {
        action::Waiting::Ready.wake(now, CHECK_WAKE, tx);
        return changed;
    };
    let old = check.wait;
    let next = if s.data.device_approvals.checking_again()
        || matches!(old, action::Waiting::Finishing { .. })
    {
        old.advance(now)
    } else {
        let failed = s.data.device_approvals.failed.is_some();
        old.answered(now, failed && check.was_stale, failed)
    };
    next.wake(now, CHECK_WAKE, tx);
    if next == old {
        return changed;
    }
    let check = &mut s
        .windows
        .get_mut(tx.window_key())
        .panes
        .device_approvals
        .check;
    if next.busy() {
        check.as_mut().unwrap().wait = next;
    } else {
        *check = None;
    }
    true
}

/// Handles a key while Device approvals holds the keyboard.
pub fn key(s: &mut App, pane: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    if let Some(by) = step_key(&ev.key) {
        let own = &mut s.windows.get_mut(tx.window_key()).panes.device_approvals;
        let cursor = own.cursor.entry(pane).or_default();
        *cursor = rules::step(&s.data.device_approvals, *cursor, by);
        return true;
    }
    let Key::Text(letter) = &ev.key else {
        return false;
    };
    match rules::key(letter) {
        Some(Shortcut::Decide(decision)) => {
            let cursor = s
                .windows
                .get(tx.window_key())
                .panes
                .device_approvals
                .cursor
                .get(&pane)
                .copied()
                .flatten();
            if !tx.key_repeat()
                && let Some(card) = rules::picked(&s.data.device_approvals, cursor).cloned()
            {
                tx.instant();
                dialog::open(s, By::Press(tx), card, decision);
            }
            true
        }
        Some(Shortcut::CheckAgain) => {
            check_again(s, tx);
            true
        }
        None => false,
    }
}

#[cfg(test)]
mod tests;
