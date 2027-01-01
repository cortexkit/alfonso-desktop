//! Settling which of the person's computers is the main one: the cards at
//! the top of the Computers place, and the same choice as a step in the row
//! of a computer that was just paired ([`super::onward`]). What they say and
//! offer is core's (`panes::computers::main_computer`); this file draws
//! them, passes each press through the input gate, and has the poll carry on
//! what core decides (`source::main_computer` runs the program).

use std::time::Instant;

use alfonso_core::gate::{DWELL, Operation, Press};
use alfonso_core::panes::computers::Control;
use alfonso_core::panes::computers::main_computer::{
    self as rules, Action, Asks, Body, Button, Card, Failure, Here, Offer, Settled, Stage, Steps,
    There, Waits,
};
use rune::{El, TextStyle, Tx, col, row, text};

use super::pairing::{button_group, command_with_copy, copy};
use super::sight::{self, Drawn};
use super::{control_if, cursor, narrow, sheet};
use crate::icons::{CIRCLE_CHECK, LOADER_CIRCLE};
use crate::shown::Shown;
use crate::ui::action::Size;
use crate::ui::scale::{
    FLOW_CHIP, FLOW_CHIP_PAD_X, FLOW_CHIP_RADIUS, FOLDER_COMPUTER, PLAN_INSET, PLAN_RADIUS,
    QUESTION, S6, S8, S10, S12, S16, TEXT, TITLE,
};
use crate::ui::{icon, key_cap};
use crate::{
    holder::pane_key,
    palette::Palette,
    state::{App, InWindow, Which, WindowId},
};

pub(crate) mod scenes;
pub(crate) mod setup;

/// A step's mark, as high as the first line of its words.
const MARK: f32 = 14.;
const MARK_ROW: f32 = 16.;

/// Where the choice stands, which decides how a key reaches its buttons.
#[derive(Clone, Copy)]
pub(super) enum Place<'a> {
    /// The card at the top: its buttons are stops of the pane's cursor.
    Top,
    /// The open row of this computer: each button has a key beside it.
    Row(&'a str),
}

/// What a card's buttons stood for when they were last drawn in a pane. A
/// press counts only for exactly that, and only once it has been on the
/// screen long enough to be read.
pub(super) struct Offered {
    /// Each control by its name.
    operations: Vec<(String, Option<Operation>)>,
    since: Instant,
    /// Counts the changes. It is part of the buttons' keys, and Rune gives a
    /// click's release only to the control it began on.
    revision: u64,
}

/// Whether the app settles the main computer here. Otherwise the cards with
/// the two commands stand ([`super::hub`]).
pub(super) fn on(s: &App) -> bool {
    #[cfg(test)]
    if s.main_computer_run.switched_off {
        return false;
    }
    s.data.main_computer.serves(*s.data.hub_commands)
}

/// This step in the row of the computer `id`, while it is there.
pub(super) fn stage(s: &App, id: &str) -> Option<Stage> {
    if !on(s) {
        return None;
    }
    let held = &s.data.main_computer;
    held.stage(id, &s.data.computers, &s.data.computer_pairing)
}

/// The cards at the top of pane `pane`. The one whose step the pane's open
/// row shows isn't there twice.
fn cards_of(s: &App, which: WindowId, pane: u64) -> Vec<Card> {
    let held = &s.data.main_computer;
    let in_row = super::visible_open(s, which, pane)
        .filter(|id| super::onward::on_way(s, id))
        .and_then(|id| held.row_hub(id));
    held.cards(&s.data.computers, &s.data.computer_pairing)
        .into_iter()
        .filter(|card| Some(card.hub.as_str()) != in_row)
        .collect()
}

/// The cards at the top of the place.
pub(super) fn cards(s: &InWindow, pane: u64) -> Vec<El> {
    let cards = cards_of(s, s.id(), pane);
    cards.iter().map(|card| top(s, pane, card)).collect()
}

fn top(s: &InWindow, pane: u64, card: &Card) -> El {
    let p = &s.palette;
    let key = format!("computers-{pane}-main-{}", card.hub);
    let (body, main) = body(s, pane, card, Place::Top);
    let el = sheet(false, p)
        .gap(S10)
        .px(S16)
        .py(PLAN_INSET)
        .role("group")
        .label(card.title.clone())
        .child(body);
    let step = Drawn {
        place: &card.hub,
        step: step_name(card),
        key,
        main,
    };
    sight::step(s, s.id(), pane, step, el)
}

pub(super) fn reveal_resume(s: &mut App, window: WindowId, shown: &[u64], tx: &mut Tx) {
    let generation = s.data.computer_pairing.generation();
    if generation != s.panes.computers.resume_pairing_seen
        && let Some(session) = s.data.computer_pairing.session.as_ref()
        && matches!(
            session.step,
            alfonso_core::wire::pairing::Step::Paired { .. }
        )
    {
        s.panes.computers.resume_pairing_seen = generation;
        s.panes
            .computers
            .resume_sight
            .paired(session.fingerprint.clone());
    }
    let Some(target) = s.panes.computers.resume_sight.target() else {
        return;
    };
    if shown.is_empty() {
        if !super::desktop::computers_shown(s) {
            crate::shown::Shown::quiet(&mut s.panes.computers)
                .resume_sight
                .visit(false, false, false);
        }
        return;
    }
    let Some((pane, key)) = shown.iter().find_map(|&pane| {
        cards_of(s, window, pane)
            .iter()
            .find(|card| {
                card.hub == target
                    && card
                        .buttons()
                        .iter()
                        .any(|button| button.action == rules::Action::GoOn)
            })
            .map(|card| (pane, format!("computers-{pane}-main-{}", card.hub)))
    }) else {
        return;
    };
    let busy = sight::interacting(s, window, pane, tx);
    if crate::shown::Shown::quiet(&mut s.panes.computers)
        .resume_sight
        .visit(true, true, busy)
    {
        crate::ui::sight::show(tx, format!("computers-{pane}"), key);
    }
}

/// Names the step a card is at, whichever of its lines change.
fn step_name(card: &Card) -> String {
    let body = match &card.body {
        Body::Boxes(..) => "choice",
        Body::Steps(_) => "steps",
        Body::Asks(_) => "asks",
        Body::Waits(_) => "waits",
        Body::Settled(_) => "settled",
    };
    let button = card.buttons().last().map(|button| button.action);
    match button.filter(|_| body != "steps") {
        Some(action) => format!("{body}/{}", action.name()),
        None => body.to_owned(),
    }
}

pub(super) fn words(words: impl Into<String>, style: TextStyle, ink: rune::Color) -> El {
    text(words.into())
        .font(style)
        .color(ink)
        .min_w(0.)
        .wrap_anywhere()
}

/// The key of a button of the card about `hub`.
pub(super) fn control_key(pane: u64, hub: &str, control: &str, place: Place<'_>) -> String {
    let place = match place {
        Place::Top => "main",
        Place::Row(_) => "row-main",
    };
    format!("computers-{pane}-{place}-{hub}-{control}")
}

/// The cursor's stop on a control of the card about `hub`.
fn stop_id(hub: &str, control: &str) -> String {
    format!("main-computer/{hub}/{control}")
}

const COPY: &str = "copy";
const PAIR: &str = "pair";

/// The stops of the pane's cursor on the cards at the top, in the order the
/// buttons stand.
pub(super) fn stops(s: &App, which: impl Which, pane: u64) -> Vec<String> {
    if !on(s) {
        return Vec::new();
    }
    let mut stops = Vec::new();
    for card in cards_of(s, s.windows.id_of(which), pane) {
        let pair = card.pair().filter(|pair| !pair.resting);
        stops.extend(pair.map(|_| stop_id(&card.hub, PAIR)));
        let buttons = card.buttons().into_iter().filter(|button| button.enabled);
        stops.extend(buttons.map(|button| stop_id(&card.hub, button.action.name())));
        stops.extend(card.command().map(|_| stop_id(&card.hub, COPY)));
    }
    stops
}

/// The control the cursor's stop `stop` stands on, for bringing it in sight.
pub(super) fn stop_key(pane: u64, stop: &str) -> Option<String> {
    let (hub, control) = stop.strip_prefix("main-computer/")?.split_once('/')?;
    Some(control_key(pane, hub, control, Place::Top))
}

/// Enter on the cursor's stop `stop`: presses what it stands on. False when
/// the cards have no such stop now.
pub(super) fn press_stop(s: &mut App, pane: u64, stop: &str, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    if !stops(s, window, pane).iter().any(|held| held == stop) {
        return false;
    }
    if tx.key_repeat() {
        return true;
    }
    let cards = cards_of(s, window, pane);
    for card in cards {
        if stop == stop_id(&card.hub, PAIR) {
            pair(s, pane, &card.hub, tx);
        } else if stop == stop_id(&card.hub, COPY) {
            if let Some(command) = card.command() {
                copy(s, pane, command.to_owned(), copy_place(&card.hub), None, tx);
            }
        } else if let Some(action) = card
            .buttons()
            .into_iter()
            .map(|button| button.action)
            .find(|action| stop == stop_id(&card.hub, action.name()))
        {
            press(s, pane, &card.hub, action, Place::Top, tx);
        }
    }
    true
}

/// Names the showing of the command on the card about `hub`, for its Copy.
pub(super) fn copy_place(hub: &str) -> String {
    format!("main-computer/{hub}")
}

/// What stands on the card about `card.hub`, and the key of its main button.
pub(super) fn body(s: &InWindow, pane: u64, card: &Card, place: Place<'_>) -> (El, Option<String>) {
    let p = &s.palette;
    let revision = offered(s, pane, card);
    let button = |button: &Button| draw_button(s, pane, &card.hub, button, place);
    let main = card
        .buttons()
        .into_iter()
        .max_by_key(|button| button.strong)
        .map(|button| control_key(pane, &card.hub, button.action.name(), place));
    let narrow = narrow(s, pane);
    let inside = contents(s, &card.body, button, narrow, |there, here| {
        boxes(s, pane, card, (there, here), place)
    });
    let el = col()
        .key(format!("main-{}-{revision}", card.hub))
        .w_full()
        .min_w(0.)
        .gap(S10)
        .child(words(card.title.clone(), TITLE, p.ink))
        .children(
            card.words
                .as_ref()
                .map(|line| words(line.clone(), QUESTION, p.ink_2)),
        )
        .child(inside);
    (el, main)
}

fn contents(
    s: &App,
    body: &Body,
    button: impl Fn(&Button) -> El,
    narrow: bool,
    boxes: impl FnOnce(&There, &Here) -> El,
) -> El {
    let p = &s.palette;
    match body {
        Body::Boxes(there, here) => boxes(there, here),
        Body::Steps(Steps {
            steps,
            prompt,
            cancel,
        }) => col()
            .min_w(0.)
            .gap(S10)
            .child(step_list(steps, prompt.as_deref(), p))
            .child(words(rules::GO_ON_WORKING, TEXT, p.ink_3))
            .children(cancel.as_ref().map(|cancel| row().child(button(cancel)))),
        Body::Asks(Asks {
            title,
            words: lines,
            buttons,
        }) => boxed(p)
            .child(words(title.clone(), FOLDER_COMPUTER, p.ink))
            .children(
                lines
                    .iter()
                    .map(|line| words(line.clone(), QUESTION, p.ink_2)),
            )
            .child(button_group(
                buttons.iter().map(|held| (button(held), None)),
                narrow,
                p,
            )),
        Body::Waits(Waits {
            failure,
            words: lines,
            button: go_on,
        }) => boxed(p)
            .children(failure.as_ref().map(|failure| {
                let ink = p.write_failure(failure);
                words(failure.clone(), QUESTION, ink)
            }))
            .children(
                lines
                    .as_ref()
                    .map(|line| words(line.clone(), QUESTION, p.ink_2)),
            )
            .child(row().child(button(go_on))),
        Body::Settled(Settled {
            renamed,
            button: done,
        }) => col()
            .min_w(0.)
            .gap(S10)
            .children(
                renamed
                    .iter()
                    .map(|line| words(line.clone(), QUESTION, p.ink_2)),
            )
            .child(row().child(button(done))),
    }
}

pub(super) fn boxed(p: &Palette) -> El {
    col()
        .min_w(0.)
        .gap(S8)
        .px(S12)
        .py(S10)
        .radius(PLAN_RADIUS)
        .fill(p.paper)
}

/// The mark beside this computer's name.
pub(super) fn this_computer(p: &Palette) -> El {
    text(rules::THIS_COMPUTER)
        .font(FLOW_CHIP)
        .color(p.ink_2)
        .px(FLOW_CHIP_PAD_X)
        .radius(FLOW_CHIP_RADIUS)
        .fill(p.sheet_2)
        .nowrap()
}

/// The two to choose from, side by side, or one below the other when the
/// pane is narrow. Neither is picked beforehand.
fn boxes(
    s: &InWindow,
    pane: u64,
    card: &Card,
    (there, here): (&There, &Here),
    place: Place<'_>,
) -> El {
    let p = &s.palette;
    let there = there_box(s, pane, card, there, place);
    let copy_key = match place {
        Place::Top => None,
        Place::Row(_) => Some(alfonso_core::panes::computers::pairing::COPY_COMMAND_KEY),
    };
    let reached = reached(s, pane, &card.hub, COPY, place);
    let command = command_with_copy(
        s,
        pane,
        here.command.clone(),
        copy_place(&card.hub),
        copy_key,
    )
    .key(control_key(pane, &card.hub, COPY, place))
    .focus_selected(reached);
    let command = if reached && crate::panes::shows_ring(s, pane) {
        command.border(1., p.picked_rule_strong).border_layout()
    } else {
        command
    };
    let here = boxed(p)
        .child(
            row()
                .min_w(0.)
                .center_y()
                .gap(S8)
                .child(
                    text(here.head.clone())
                        .font(FOLDER_COMPUTER)
                        .color(p.ink)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .child(this_computer(p)),
        )
        .child(words(here.words.clone(), QUESTION, p.ink_2))
        .child(words(here.no_screen.clone(), TEXT, p.ink_3))
        .child(command);
    if narrow(s, pane) {
        col().w_full().min_w(0.).gap(S8).children([there, here])
    } else {
        // Both as wide as each other, whatever stands in them.
        let half = |el: El| el.w(0.).grow(1.).shrink();
        row()
            .w_full()
            .min_w(0.)
            .items_stretch()
            .gap(S8)
            .children([half(there), half(here)])
    }
}

fn there_box(s: &InWindow, pane: u64, card: &Card, there: &There, place: Place<'_>) -> El {
    let p = &s.palette;
    let frame = boxed(p).child(words(there.head.clone(), FOLDER_COMPUTER, p.ink));
    match &there.offer {
        Offer::Join {
            words: comes,
            asides,
            failure,
            button,
        } => frame
            .child(words(comes.clone(), QUESTION, p.ink_2))
            .children(
                asides
                    .iter()
                    .map(|aside| words(aside.clone(), TEXT, p.ink_3)),
            )
            .children(failure.iter().flat_map(
                |Failure {
                     words: why,
                     unchanged,
                 }| {
                    let ink = p.write_failure(why);
                    let certain = unchanged.then(|| words(rules::NOTHING_CHANGED, TEXT, p.ink_3));
                    [Some(words(why.clone(), QUESTION, ink)), certain]
                        .into_iter()
                        .flatten()
                },
            ))
            .children(button.as_ref().map(|button| {
                row()
                    .min_w(0.)
                    .child(draw_button(s, pane, &card.hub, button, place))
            })),
        Offer::Pair { pair: held, note } => frame
            .child(words(rules::PAIR_FIRST, QUESTION, p.ink_2))
            .children(note.as_ref().map(|note| words(note.clone(), TEXT, p.ink_3)))
            .children(held.as_ref().map(|held| {
                let hub = card.hub.clone();
                let look = if held.resting {
                    Control::Plain
                } else {
                    Control::Primary
                };
                let el = control_if(held.label.clone(), &look, Size::Form, !held.resting, p)
                    .key(control_key(pane, &hub, PAIR, place))
                    .focus_selected(reached(s, pane, &hub, PAIR, place));
                let row_of = row_id(place);
                let el = if held.resting {
                    el
                } else {
                    el.on_press(move |s: &mut App, tx: &mut Tx| {
                        match &row_of {
                            Some(id) => {
                                super::onward::press_main(s, pane, id, super::onward::PAIR_MAIN, tx)
                            }
                            None => pair(s, pane, &hub, tx),
                        }
                        crate::ui::focus(tx, pane_key(pane));
                    })
                };
                let cap = matches!(place, Place::Row(_)).then(|| key_cap("o", p));
                row().min_w(0.).center_y().gap(S6).child(el).children(cap)
            })),
    }
}

/// The program's steps, the last of them running, with the system's own
/// question under it.
fn step_list(steps: &[String], prompt: Option<&str>, p: &Palette) -> El {
    let last = steps.len().saturating_sub(1);
    boxed(p)
        .role("list")
        .label("Steps")
        .children(steps.iter().enumerate().map(|(at, step)| {
            let running = at == last;
            let (mark, ink, words_ink, state) = if running {
                (&LOADER_CIRCLE, p.ink_2, p.ink, "under way")
            } else {
                (&CIRCLE_CHECK, p.ok, p.ink_2, "done")
            };
            let prompt = prompt.filter(|_| running);
            row()
                .role("listitem")
                .label(format!("{step} {state}"))
                .min_w(0.)
                .items_start()
                .gap(S8)
                .child(
                    row()
                        .h(MARK_ROW)
                        .center_y()
                        .child(icon(mark, MARK, ink).a11y_hidden()),
                )
                .child(
                    col()
                        .min_w(0.)
                        .shrink()
                        .grow(1.)
                        .gap(S6)
                        .child(words(step.clone(), TEXT, words_ink))
                        .children(
                            prompt.map(|prompt| words(prompt, FOLDER_COMPUTER, p.page_warning)),
                        ),
                )
        }))
}

fn row_id(place: Place<'_>) -> Option<String> {
    match place {
        Place::Top => None,
        Place::Row(id) => Some(id.to_owned()),
    }
}

/// Whether the pane's cursor stands on this control of the card at the top.
fn reached(s: &InWindow, pane: u64, hub: &str, control: &str, place: Place<'_>) -> bool {
    matches!(place, Place::Top) && cursor(s, s.id(), pane) == Some(&stop_id(hub, control))
}

fn draw_button(s: &InWindow, pane: u64, hub: &str, button: &Button, place: Place<'_>) -> El {
    let p = &s.palette;
    let action = button.action;
    let look = if button.strong {
        Control::Primary
    } else {
        Control::Plain
    };
    let reached = reached(s, pane, hub, action.name(), place);
    let el = control_if(button.label.clone(), &look, Size::Form, button.enabled, p)
        .key(control_key(pane, hub, action.name(), place))
        .focus_selected(reached);
    let el = if reached && crate::panes::shows_ring(s, pane) {
        el.border(1., p.picked_rule_strong).border_layout()
    } else {
        el
    };
    let el = if button.enabled {
        let (hub, row_of) = (hub.to_owned(), row_id(place));
        el.on_press(move |s: &mut App, tx: &mut Tx| {
            match &row_of {
                Some(id) => {
                    let action = super::onward::main_action(action);
                    super::onward::press_main(s, pane, id, action, tx);
                }
                None => press(s, pane, &hub, action, Place::Top, tx),
            }
            crate::ui::focus(tx, pane_key(pane));
        })
    } else {
        el
    };
    let cap = matches!(place, Place::Row(_)).then(|| key_cap(action.key(), p));
    row()
        .min_w(0.)
        .shrink()
        .center_y()
        .gap(S6)
        .child(el)
        .children(cap)
}

/// Notes what the buttons of `card` stand for in this draw, and returns how
/// often that has changed.
fn offered(s: &InWindow, pane: u64, card: &Card) -> u64 {
    let held = &s.data.main_computer;
    let link = s.data.sign_ins_transport_epoch;
    let operations: Vec<_> = card
        .buttons()
        .into_iter()
        .filter(|button| button.enabled)
        .map(|button| {
            let operation = held.operation(&card.hub, button.action, link);
            (button.action.name().to_owned(), operation)
        })
        .collect();
    note(s, pane, &card.hub, operations)
}

/// Notes what the controls of the card `card` in pane `pane` stand for in
/// this draw, and returns how often that has changed.
pub(super) fn note(
    s: &InWindow,
    pane: u64,
    card: &str,
    operations: Vec<(String, Option<Operation>)>,
) -> u64 {
    let Some(pick) = s.window().panes.computers.panes.get(&pane) else {
        return 0;
    };
    let mut cards = pick.main.borrow_mut();
    let now = crate::gate::now(s);
    let shown = cards.entry(card.to_owned()).or_insert_with(|| Offered {
        operations: Vec::new(),
        since: now,
        revision: 0,
    });
    if shown.operations != operations {
        shown.operations = operations;
        shown.since = now;
        shown.revision += 1;
    }
    shown.revision
}

/// Whether the control `control` of the card `card` was drawn for
/// `operation`, long enough ago to be read.
pub(super) fn stands(
    s: &App,
    which: impl Which,
    pane: u64,
    card: &str,
    control: &str,
    operation: Option<&Operation>,
) -> bool {
    let now = crate::gate::now(s);
    let own = &s.windows.get(which).panes.computers;
    own.panes.get(&pane).is_some_and(|pick| {
        pick.main.borrow().get(card).is_some_and(|offered| {
            now.saturating_duration_since(offered.since) >= DWELL
                && offered
                    .operations
                    .iter()
                    .any(|(name, held)| name == control && held.as_ref() == operation)
        })
    })
}

/// A press of `action` on the card about `hub`, by pointer or key. It does
/// something only while the button still stands for what it was drawn for,
/// long enough to be read; and what goes to the program passes the input
/// gate, which names the computer, the report the person was shown and the
/// connection to the service.
pub(super) fn press(
    s: &mut App,
    pane: u64,
    hub: &str,
    action: Action,
    place: Place<'_>,
    tx: &mut Tx,
) {
    // Where no program runs, a button is only a picture of one.
    if !on(s) || !s.main_computer_run.runs(s.live.as_ref(), s.run()) {
        return;
    }
    let link = s.data.sign_ins_transport_epoch;
    let operation = s.data.main_computer.operation(hub, action, link);
    let which = tx.window_key();
    let stands = stands(s, which, pane, hub, action.name(), operation.as_ref());
    let control = control_key(pane, hub, action.name(), place);
    if !stands {
        alfonso_core::log_line!(
            "main computer: the press on {} did nothing: it was drawn for something else, or \
             has only just come up",
            action.name()
        );
        return;
    }
    let kind = super::actions::press_kind(s, &control, tx);
    if kind == Press::Refused {
        return;
    }
    if let Some(operation) = &operation
        && !s.allows_press(tx.window_key(), &control, operation, kind)
    {
        return;
    }
    let cards = s
        .data
        .main_computer
        .cards(&s.data.computers, &s.data.computer_pairing);
    let name = cards
        .into_iter()
        .find(|card| card.hub == hub)
        .and_then(|card| card.name);
    let now = crate::gate::now(s);
    let now = s.main_computer_run.seconds(now);
    let next = s
        .data
        .main_computer
        .press(hub, action, name.as_deref(), now);
    s.main_computer_run.carry_out(s.live.as_ref(), next);
    s.wake_for_poll();
}

/// A press on the pairing in the box of a computer that this one isn't
/// paired with: the pairing its row offers, as from that row.
pub(super) fn pair(s: &mut App, pane: u64, hub: &str, tx: &mut Tx) {
    let hub = alfonso_core::panes::computers::hub::pairable(&s.data.computers, hub).cloned();
    if let Some(hub) = hub {
        let control = format!("main-pair-{}", hub.fingerprint);
        super::pairing::open_from_card(s, pane, &hub, &control, tx);
    }
}

/// The person goes on from this step in the row of `id`. Nothing is sent.
pub(super) fn leave_row(s: &mut App, id: &str) {
    s.data.main_computer.leave_row(id);
}

/// Takes what the program said and goes on with it: starts it for a
/// conflict that was found, answers it for a press that waited, and closes
/// its question once no window has shown it for a while.
pub(super) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    #[cfg(test)]
    if s.main_computer_run.switched_off {
        return false;
    }
    let run = s.run();
    if !s.main_computer_run.runs(s.live.as_ref(), run) {
        return false;
    }
    if s.main_computer_run.kept.is_none() {
        let note = s.kept_main_computer();
        *s.data.main_computer = rules::Held::starting(note.clone());
        s.main_computer_run.kept = Some(note);
    }
    let mut changed = s.main_computer_run.take(&mut s.data);
    let list = s.data.computers.read.as_ref();
    let ways: Vec<String> = list
        .and_then(|read| read.as_ref().ok())
        .into_iter()
        .flat_map(|list| &list.devices)
        .filter(|computer| super::onward::on_way(s, &computer.fingerprint))
        .map(|computer| computer.fingerprint.clone())
        .collect();
    let arriving = super::added::arriving(s);
    let in_sight = super::desktop::computers_shown(s);
    let now = crate::gate::now(s);
    let now = s.main_computer_run.seconds(now);
    let mut followed = rules::Followed::default();
    let data = &mut s.data;
    let facts = rules::Facts {
        now,
        computers: Shown::peek(&data.computers),
        commands: *Shown::peek(&data.hub_commands),
        ways: &ways,
        arriving: &arriving,
        in_sight,
    };
    Shown::apply(&mut data.main_computer, |held| {
        followed = held.follow(&facts);
        followed.changed
    });
    changed |= followed.changed;
    if let Some(at) = followed.wake {
        tx.wake_at(tx.clock() + (at - now));
    }
    s.main_computer_run
        .carry_out(s.live.as_ref(), followed.next);
    let note = Shown::peek(&s.data.main_computer).note().cloned();
    if s.main_computer_run.kept.as_ref() != Some(&note) {
        s.save_main_computer(note.as_ref());
        s.main_computer_run.kept = Some(note);
    }
    changed
}
