//! The strip a computer's row goes on with once it is paired with this
//! computer: pairing the app itself with it, then "Set up". Which step it
//! shows, and its words, are core's (`panes::computers::onward`). This file
//! draws them and hands each press to the part that already does it: the
//! app's own pairing (`desktop`) and the approvals row (`approvals`), each
//! behind the input gate as it is everywhere else.

use std::time::Instant;

use alfonso_core::gate::{DWELL, Press};
use alfonso_core::panes::computers::pairing::{COPY_COMMAND_KEY, Names};
use alfonso_core::panes::computers::{self as cards, desktop as app_pairing, onward as rules};
use alfonso_core::wire::computers::Candidate;
use alfonso_core::wire::pairing::Step as PairingStep;
use rules::{Action, App as Stands, Button, Part, Step, Strip};
use rune::{El, Tx, col, row, text};

use super::pairing::{
    button_group, command_with_copy, quoting, strip_sheet, strip_title, strip_words,
};
use super::sight::{self, Drawn};
use super::{
    Control, actions, approvals, control_if, desktop, local_name, main_computer, visible_open,
};
use crate::holder::pane_key;
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::action::Size;
use crate::ui::key_cap;
use crate::ui::scale::{S6, S8, TEXT};

pub(super) mod scenes;

/// Pairing with the main computer, from the box of the row's choice.
pub(super) const PAIR_MAIN: Action = Action::PairMain;

/// A button of the row's choice of a main computer.
pub(super) fn main_action(action: alfonso_core::panes::computers::main_computer::Action) -> Action {
    Action::Main(action)
}

/// What an open row's strip last offered, and since when it has been on the
/// screen. The buttons of a new step can come up under a finger that was
/// pressing the last one, so they act only after the time that the input gate
/// also makes a window wait.
#[derive(Default)]
pub(super) struct Offered {
    what: Option<Offer>,
    since: Option<Instant>,
    /// Counts the changes. It is part of the strip's key, and Rune gives a
    /// click's release only to a control at the path where it went down, so
    /// a click that began on one step never ends on the next.
    revision: u64,
}

/// A step with what can be pressed on it.
type Offers = (Step, Vec<(Action, bool)>);

/// The computer, what its strip offers, and which state of the approvals row
/// the buttons were drawn from.
type Offer = (String, Offers, u64);

impl Offered {
    fn draw(&mut self, what: Offer, now: Instant) -> u64 {
        if self.what.as_ref() != Some(&what) {
            self.what = Some(what);
            self.since = Some(now);
            self.revision += 1;
        }
        self.revision
    }

    /// The row closed: opened again, its buttons are new on the screen.
    pub(super) fn close(&mut self) {
        self.what = None;
        self.since = None;
    }

    /// Whether `offers` of `computer` have been on the screen long enough at
    /// `now` for a press on them to be meant for them.
    fn settled(&self, computer: &str, offers: &Offers, now: Instant) -> bool {
        let drawn = self.what.as_ref();
        drawn.is_some_and(|(id, drawn, _)| id == computer && drawn == offers)
            && self
                .since
                .is_some_and(|since| now.saturating_duration_since(since) >= DWELL)
    }
}

/// Where the app itself stands with `computer`, which this computer was
/// paired with.
pub(super) fn stands<'a>(s: &'a App, computer: &Candidate) -> Stands<'a> {
    let id = computer.fingerprint.as_str();
    let adds_to = s.panes.computers.together.adds_to();
    if adds_to == Some(id) {
        return Stands::Together;
    }
    if let Some(preview) = &s.panes.computers.desktop.preview {
        if let Some(before) = Stands::before_joining(Some(&preview.joining)) {
            return before;
        }
        return match preview.pairing(id) {
            None => Stands::Reading,
            Some(pair) if pair.paired => Stands::Paired,
            Some(pair) => pair.panel.map_or(Stands::Ready, Stands::Pairing),
        };
    }
    if let Some(before) = Stands::before_joining(desktop::joining(s).as_ref()) {
        return before;
    }
    let account = &s.panes.computers.account;
    if account.companion_pairing() == Some(id) {
        return Stands::Together;
    }
    if account.paired(id) || s.panes.computers.onward.is_added(id) {
        return Stands::Paired;
    }
    if let Some(other) = adds_to.and_then(|other| super::pairing::computer(s, other)) {
        return Stands::Busy(super::called(s, &other.fingerprint));
    }
    match &account.pairing {
        Some(pair) if pair.target == id => match desktop::pair_state(s) {
            // The account names the app as paired a moment after its attempt
            // was granted.
            Some(
                app_pairing::PairState::Granted
                | app_pairing::PairState::Superseded { pinned: true },
            ) => Stands::Paired,
            Some(state) => Stands::Pairing(state),
            None => Stands::Reading,
        },
        Some(pair) => Stands::Busy(super::called(s, &pair.target)),
        None if computer.state != "paired" || !account.target(id) => Stands::Reading,
        None => Stands::Ready,
    }
}

/// The strip of `computer` in pane `pane` of `which`, while it is on its way.
pub(super) fn view(s: &App, which: WindowId, pane: u64, computer: &Candidate) -> Option<Strip> {
    let id = computer.fingerprint.as_str();
    let way = s.panes.computers.onward.of(&s.data.computer_pairing, id)?;
    let inventory = s.data.computers.inventory.as_ref();
    let held = s.windows.get(which).panes.computers.panes.get(&pane);
    let app = stands(s, computer);
    // The approvals row is read only where it decides the step.
    let approvals = matches!(app, Stands::Paired)
        .then(|| approvals::shown_row(s, which, pane, id, super::called(s, id)))
        .flatten();
    Some(rules::strip(rules::Facts {
        names: Names {
            name: super::called(s, id),
            here: local_name(s),
            here_id: inventory.and_then(|inventory| inventory.fingerprint.as_deref()),
            // Only a pairing that failed goes to an old computer's row.
            listed: &[],
            // The two are paired by now.
            again: false,
        },
        way,
        took_place_of: s
            .panes
            .computers
            .onward
            .took_place_of(&s.data.computer_pairing, id),
        device: cards::details(inventory, id),
        app,
        joined_again: s.panes.computers.account.joined_again(id),
        main: main_computer::stage(s, id),
        shows_all: held.is_some_and(|pick| pick.shows_all),
        approvals,
    }))
}

/// Whether the computer `id` is on its way, so its row shows this strip.
pub(super) fn on_way(s: &App, id: &str) -> bool {
    let ways = &s.panes.computers.onward;
    ways.of(&s.data.computer_pairing, id).is_some()
}

/// Whether pane `pane` of `which` shows the strip of the computer `id`, and
/// in it the app's own pairing with that computer.
pub(super) fn shows(s: &App, which: impl Which, pane: u64, id: &str) -> bool {
    visible_open(s, which, pane) == Some(id) && on_way(s, id)
}

/// The command `strip` of the computer `id` shows, after the name of this
/// showing of it for its Copy.
fn command_of(id: &str, strip: &Strip) -> Option<(String, String)> {
    let command = strip.command()?.to_owned();
    let place = match strip.card() {
        Some(card) => main_computer::copy_place(&card.hub),
        None => format!("onward/{id}/{}", strip.failure.unwrap_or_default()),
    };
    Some((place, command))
}

/// The command the strip of `computer` shows, as [`command_of`] gives it.
pub(super) fn command(
    s: &App,
    which: WindowId,
    pane: u64,
    computer: &Candidate,
) -> Option<(String, String)> {
    command_of(&computer.fingerprint, &view(s, which, pane, computer)?)
}

/// The strip in the open row of `computer`. `room` is the width a typed
/// confirmation's words had at the last layout.
pub(super) fn strip(
    s: &InWindow,
    pane: u64,
    computer: &Candidate,
    narrow: bool,
    room: Option<f32>,
) -> Option<El> {
    let p = &s.palette;
    let id = computer.fingerprint.as_str();
    let strip = view(s, s.id(), pane, computer)?;
    let place = command_of(id, &strip).map(|(place, _)| place);
    let place = place.unwrap_or_default();
    let bound = (strip.step == Step::AppPaired)
        .then(|| approvals::bind(s, pane, id, super::called(s, id), room))
        .flatten();
    let whole = bound.is_none_or(|bound| bound.whole);
    let offer = (
        id.to_owned(),
        strip.offers(),
        bound.map_or(0, |bound| bound.revision),
    );
    let revision = {
        let held = s.window().panes.computers.panes.get(&pane)?;
        let mut offered = held.offered.borrow_mut();
        offered.draw(offer, crate::gate::now(s))
    };
    let main = strip
        .main()
        .map(|button| match (button.action, strip.card()) {
            (Action::Main(action), Some(card)) => {
                let place = main_computer::Place::Row(id);
                main_computer::control_key(pane, &card.hub, action.name(), place)
            }
            (action, _) => control_name(pane, id, action),
        });
    let step = format!("onward/{}", strip.step_name());
    let parts = strip.parts.into_iter().map(|part| match part {
        Part::Title(words) => strip_title(words, p),
        Part::Line(words) => quoting(s, &words, |words| strip_words(words.to_owned(), p.ink_2)),
        Part::Quiet(words) => strip_words(words, p.ink_3),
        Part::Warning(words) => strip_words(words, p.page_warning),
        Part::Refusal(words) => {
            let ink = p.write_failure(&words);
            quoting(s, &words, |words| strip_words(words.to_owned(), ink))
        }
        Part::Command(command) => {
            command_with_copy(s, pane, command, place.clone(), Some(COPY_COMMAND_KEY))
        }
        // Wrapped at its words only: a word too wide for the strip counts as
        // not shown whole, and then nothing confirms it.
        Part::Summary(words) => col()
            .key(approvals::words_key(pane, id))
            .w_full()
            .min_w(0.)
            .child(text(words).font(TEXT).color(p.ink_2).min_w(0.).wrap()),
        Part::Pairing(part) => desktop::pair_part(s, part),
        Part::Main(card) => main_computer::body(s, pane, &card, main_computer::Place::Row(id)).0,
        Part::Fold { words, button } => {
            let key = button.key;
            row()
                .min_w(0.)
                .items_start()
                .gap(S8)
                .child(strip_words(words, p.ink_2).shrink())
                .child(
                    row()
                        .center_y()
                        .gap(S6)
                        .child(draw_button(s, pane, id, button, whole))
                        .children(key.map(|key| key_cap(key, p))),
                )
        }
        Part::Buttons(buttons) => {
            let buttons = buttons.into_iter().map(|button| {
                let key = button.key;
                (draw_button(s, pane, id, button, whole), key)
            });
            button_group(buttons, narrow, p)
        }
    });
    let el = strip_sheet(p).children(parts);
    let drawn = Drawn {
        place: sight::ROW,
        step,
        key: format!("computers-{pane}-onward-{id}-{revision}"),
        main,
    };
    Some(sight::step(s, s.id(), pane, drawn, el))
}

/// The name of an action's control, for the gate's log and element keys.
fn control_name(pane: u64, id: &str, action: Action) -> String {
    let name = match action {
        Action::NotNow => "not-now",
        Action::Join => "join",
        Action::PairApp => "pair-app",
        Action::Done => "done",
        Action::Main(action) => action.name(),
        Action::PairMain => "pair-main",
        Action::LeaveMain => "leave-main",
        Action::ShowAll => "show-all",
        Action::App(action) => {
            let key = action.key().unwrap_or("action");
            return format!("computers-{pane}-onward-app-{key}");
        }
        // The approvals row knows a set-up by the control that started it and
        // goes on with it after "Not now", so both use one name.
        Action::Approvals => return approvals::button_key(pane, id),
        Action::CancelApprovals => return approvals::cancel_key(pane, id),
    };
    format!("computers-{pane}-onward-{name}")
}

fn draw_button(s: &InWindow, pane: u64, id: &str, button: Button, whole: bool) -> El {
    let look = if button.strong {
        Control::Primary
    } else {
        Control::Plain
    };
    let action = button.action;
    let enabled = button.enabled && (whole || action != Action::Approvals);
    let size = if action == Action::ShowAll {
        Size::Compact
    } else {
        Size::Form
    };
    let el = control_if(button.label, &look, size, enabled, &s.palette)
        .key(control_name(pane, id, action));
    if !enabled {
        return el;
    }
    let id = id.to_owned();
    el.on_press(move |s: &mut App, tx: &mut Tx| {
        press(s, pane, &id, action, false, tx);
        crate::ui::focus(tx, pane_key(pane));
    })
}

/// A pointer's press on the choice of a main computer in the row of `id`.
pub(super) fn press_main(s: &mut App, pane: u64, id: &str, action: Action, tx: &mut Tx) {
    press(s, pane, id, action, false, tx);
}

/// The computer whose strip pane `pane` of `which` shows.
fn open(s: &App, which: WindowId, pane: u64) -> Option<&Candidate> {
    let id = visible_open(s, which, pane)?;
    if !on_way(s, id) {
        return None;
    }
    super::pairing::computer(s, id)
}

/// A pane key for the strip of the open row: each presses the button it is
/// shown beside. False when the strip has no such button.
pub(super) fn key(s: &mut App, pane: u64, key: &str, tx: &mut Tx) -> bool {
    let which = s.windows.id_of(tx.window_key());
    let Some(computer) = open(s, which, pane) else {
        return false;
    };
    let Some(strip) = view(s, which, pane, computer) else {
        return false;
    };
    let cap = match key {
        "escape" => "Esc",
        "enter" => "Enter",
        letter => letter,
    };
    let Some(button) = strip.buttons().find(|button| button.key == Some(cap)) else {
        return false;
    };
    if button.enabled && !tx.key_repeat() {
        let (id, action) = (computer.fingerprint.clone(), button.action);
        press(s, pane, &id, action, true, tx);
    }
    true
}

/// A press of `action` on the strip of the computer `id`, by pointer or
/// (`key`) by its pane key. It acts only while the strip offers it and has
/// done so long enough to be read. What it then sends, if anything, passes the
/// input gate where the app sends it from everywhere else.
fn press(s: &mut App, pane: u64, id: &str, action: Action, key: bool, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let now = crate::gate::now(s);
    let strip = open(s, which, pane)
        .filter(|computer| computer.fingerprint == id)
        .and_then(|computer| view(s, which, pane, computer));
    let hub = strip.as_ref().and_then(Strip::card);
    let hub = hub.map(|card| card.hub.clone());
    let offers = strip.map(|strip| strip.offers());
    let Some(offers) = offers.filter(|(_, offers)| offers.contains(&(action, true))) else {
        return;
    };
    let held = s.windows.get(which).panes.computers.panes.get(&pane);
    if !held.is_some_and(|held| held.offered.borrow().settled(id, &offers, now)) {
        alfonso_core::log_line!(
            "computers: the press on {action:?} did nothing: it has only just come up"
        );
        return;
    }
    match action {
        Action::NotNow | Action::Done => {
            let control = control_name(pane, id, action);
            if actions::press_kind(s, &control, tx) == Press::Refused {
                return;
            }
            put_away(s, id);
        }
        Action::Main(action) => {
            if let Some(hub) = hub {
                let place = main_computer::Place::Row(id);
                main_computer::press(s, pane, &hub, action, place, tx);
            }
        }
        Action::PairMain => {
            if let Some(hub) = hub {
                main_computer::pair(s, pane, &hub, tx);
            }
        }
        Action::LeaveMain => {
            let control = control_name(pane, id, action);
            if actions::press_kind(s, &control, tx) == Press::Refused {
                return;
            }
            main_computer::leave_row(s, id);
        }
        Action::ShowAll => {
            let own = &mut s.windows.get_mut(which).panes.computers;
            if let Some(pick) = own.panes.get_mut(&pane) {
                pick.shows_all = !pick.shows_all;
            }
        }
        Action::Join => {
            desktop::act(s, pane, app_pairing::Action::Choose, None, key, tx);
            tx.scroll_into_view_in(format!("computers-{pane}"), desktop::steps_key(pane));
        }
        Action::PairApp => {
            desktop::act(s, pane, app_pairing::Action::Pair, Some(id), key, tx);
            let pair = s.panes.computers.account.pairing.as_ref();
            if pair.is_some_and(|pair| pair.target == id) {
                s.panes.computers.onward.trying(id);
            }
        }
        Action::App(action) => desktop::act(s, pane, action, Some(id), key, tx),
        Action::Approvals => {
            s.panes.computers.onward.went_on(id);
            approvals::press_shown(s, pane, id, false, tx);
        }
        Action::CancelApprovals => approvals::press_shown(s, pane, id, true, tx),
    }
    s.wake_for_poll();
}

/// The way of the computer `id` ends: its row shows what a computer paired
/// that far shows, with the buttons for the rest. An end of the app's own
/// pairing that isn't known goes with it, as its Done would put it away.
fn put_away(s: &mut App, id: &str) {
    if rules::ended_paired(&s.data.computer_pairing, id) {
        s.data.computer_pairing.put_away();
    }
    if desktop::pair_ended(s, id) {
        desktop::put_pair_away(s);
    }
    s.panes.computers.onward.end(id);
}

/// Follows the computers on their way: a pairing that has ended paired starts
/// one, and an end of the app's own pairing moves its computer to the next
/// step or notes why it failed, so that another computer's can start.
pub(super) fn poll(s: &mut App) -> bool {
    let list = s.data.computers.read.as_ref();
    let list = list.and_then(|read| read.as_ref().ok());
    let list = list.map(|list| list.devices.as_slice());
    let ways = &s.panes.computers.onward;
    let next = ways.follow(&s.data.computer_pairing, list);
    let followed = next.is_some();
    if let Some(next) = next {
        s.panes.computers.onward = next;
    }
    // The way holds it from here on, so another pairing can take its place.
    let session = s.data.computer_pairing.session.as_ref();
    let paired = session.is_some_and(|held| matches!(held.step, PairingStep::Paired { .. }));
    if paired {
        s.data.computer_pairing.put_away();
    }
    let ended = app_ended(s);
    followed || paired || ended
}

fn app_ended(s: &mut App) -> bool {
    if s.panes.computers.desktop.preview.is_some() {
        return false;
    }
    let account = &s.panes.computers.account;
    let Some(pair) = account.pairing.as_ref() else {
        return false;
    };
    let id = pair.target.clone();
    if !on_way(s, &id) || !desktop::pair_ended(s, &id) {
        return false;
    }
    let failed = if account.paired(&id) {
        None
    } else {
        let end = desktop::pair_state(s)
            .and_then(|state| rules::end(super::called(s, &pair.target), state, pair.not_allowed));
        match end {
            Some(rules::End::Failed(failed)) => Some(failed),
            // Granted, but not in the account's list of paired computers yet,
            // or an end that isn't known.
            Some(rules::End::Paired) | None => return false,
        }
    };
    desktop::put_pair_away(s);
    match failed {
        Some(failed) => s.panes.computers.onward.fail(&id, failed),
        None => {
            s.panes.computers.onward.trying(&id);
            s.panes.computers.account.check_connections();
        }
    }
    true
}
