use alfonso_core::gate::Operation;
use alfonso_core::panes::computers::main_computer::Action;
use rune::{El, Key, Mods, Tx, col, row};

use super::{App, FootAction, InWindow, Session, Shown, Weight, WindowId, foot_action, pressable};
use crate::source::setup::enrollment::hub::{self as driver, Review};
use crate::ui::{scale::S8, tick::round_mark};

const KEY: &str = "setup-add-look-at-changes";
pub(super) const LOOK: &str = "Look at what changes";

fn picked(session: &Session) -> Option<&alfonso_core::add_computer::lines::HubChoice> {
    let choices = session.flow.hub_choices();
    choices.get(if choices.len() == 1 {
        0
    } else {
        session.hub_pick?
    })
}

pub(super) fn choices(s: &InWindow, session: &Session) -> El {
    let choices = session.flow.hub_choices();
    if let [choice] = choices {
        return super::p(s, &choice.name);
    }
    let owner = s.id();
    let setup = s.data.setup.as_ref().map(|read| read.run);
    col()
        .role("radiogroup")
        .label("Choose a computer")
        .gap(S8)
        .min_w(0.)
        .children(choices.iter().enumerate().map(|(index, choice)| {
            let selected = session.hub_pick == Some(index);
            let target = choice.to.clone();
            let count = choices.len();
            pressable(
                row()
                    .key(format!("setup-add-hub-choice-{index}"))
                    .focusable(true)
                    .role("radio")
                    .label(&choice.name)
                    .checked(selected)
                    .min_w(0.)
                    .gap(S8)
                    .center_y()
                    .focus_visible_within_ring(2., 0., s.palette.control_ring)
                    .on_key_preview(move |_: &mut App, ev, tx| {
                        if ev.mods != Mods::default() || !tx.key_on_focused() {
                            return false;
                        }
                        let next = match ev.key {
                            Key::Up | Key::Left => (index + count - 1) % count,
                            Key::Down | Key::Right => (index + 1) % count,
                            _ => return false,
                        };
                        tx.focus(format!("setup-add-hub-choice-{next}"), true);
                        true
                    })
                    .child(round_mark(&s.palette, selected, true))
                    .child(super::p(s, &choice.name)),
                move |s: &mut App, _| {
                    Shown::apply(&mut s.data.setup, |read| {
                        let Some(session) = read
                            .as_mut()
                            .filter(|read| Some(read.run) == setup)
                            .and_then(|read| read.enrollment.as_mut())
                        else {
                            return false;
                        };
                        if session.owner != owner
                            || session.hub_review.is_some()
                            || !session
                                .flow
                                .hub_choices()
                                .get(index)
                                .is_some_and(|choice| choice.to == target)
                        {
                            return false;
                        }
                        session.hub_pick.replace(index) != Some(index)
                    });
                },
            )
        }))
}

pub(super) fn look(s: &InWindow, session: &Session) -> FootAction {
    let control = foot_action(s, KEY, LOOK, Weight::Primary);
    let Some(choice) = ready_choice(session) else {
        return control.bind(|control| control.disabled(true));
    };
    let target = choice.to.clone();
    let owner = s.id();
    let setup = s.data.setup.as_ref().map(|read| read.run);
    control.bind(move |control| {
        pressable(control.focusable(true), move |s, tx| {
            press_look(s, owner, setup, &target, tx)
        })
    })
}

pub(super) fn ready_choice(
    session: &Session,
) -> Option<&alfonso_core::add_computer::lines::HubChoice> {
    picked(session).filter(|_| session.flow.ready_for_hub_review())
}

pub(super) fn press_look(
    s: &mut App,
    owner: WindowId,
    setup: Option<u64>,
    target: &str,
    tx: &mut Tx,
) {
    let Some(read) = s.data.setup.as_ref().filter(|read| Some(read.run) == setup) else {
        return;
    };
    let Some(session) = super::page_for(s, owner, &super::super::step(s)) else {
        return;
    };
    if session.hub_review.is_some()
        || !picked(session).is_some_and(|choice| choice.to == target)
        || !driver::runs(s.run(), s.live.as_ref(), read, owner, target)
    {
        return;
    }
    let op = Operation {
        kind: if s.run().is_setup() {
            "setup.add_computer.hub_review"
        } else {
            "add_computer.hub_review"
        },
        target: format!("{}:{target}", read.run),
        choice: LOOK.to_owned(),
    };
    if s.allows(KEY, &op, tx) {
        send(s, owner, target, Action::Join, tx);
    }
}

pub(super) fn review(s: &InWindow, review: &Review) -> Option<El> {
    let owner = s.id();
    let target = review.target.clone();
    crate::panes::computers::main_computer::setup::draw(
        s,
        review,
        move |s, key, action, displayed, tx| {
            let Some(session) = super::page_for(s, owner, &super::super::step(s)) else {
                return;
            };
            let Some(review) = session
                .hub_review
                .as_ref()
                .filter(|review| review.target == target)
            else {
                return;
            };
            if action == Action::Done {
                super::back(s, owner, tx);
                return;
            }
            let Some(mut op) = review
                .held
                .operation(&target, action, s.data.sign_ins_transport_epoch)
                .filter(|op| Some(op) == displayed)
            else {
                return;
            };
            let Some(read) = s.data.setup.as_ref() else {
                return;
            };
            if !driver::runs(s.run(), s.live.as_ref(), read, owner, &target) {
                return;
            }
            if s.run().is_setup() {
                op.kind = "setup.add_computer.hub_answer";
            }
            if s.allows(key, &op, tx) {
                send(s, owner, &target, action, tx);
            }
        },
    )
}

fn send(s: &mut App, owner: WindowId, target: &str, action: Action, tx: &mut Tx) {
    let run = s.run();
    let now = crate::shared_clock::now(s, tx).seconds();
    if s.setup_run.enrollment.hub.press(
        &mut s.data,
        s.live.as_ref(),
        run,
        owner,
        target,
        action,
        now,
    ) {
        s.wake_for_poll();
    }
}
