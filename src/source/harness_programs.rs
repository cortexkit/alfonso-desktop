//! Reads how the programs some sign-ins and chats need stand on this
//! computer, and sends the installation or removal a press asked for. When
//! to read and what an answer means is decided in
//! [`alfonso_core::wire::harness_programs`]; this file says which windows
//! show a program now and runs the calls.
//!
//! The status is read when a place that shows it comes into sight, or its
//! window comes forward, after a sign-in, after a write's answer, and once
//! a second while an installation runs in sight. Nothing is read otherwise,
//! and nothing is ever installed or removed without a press.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use alfonso_core::panes::harness_install::chat_program;
use alfonso_core::wire::harness_programs::{self as wire, Programs, Ticket, Unread, Write};
use alfonso_core::wire::outbox::SendState;

use super::Data;
use crate::dialog::Dialog;
use crate::shown::Shown;
use crate::state::{App, WindowId};

pub(crate) mod paired;

/// How the programs stand, for every window.
#[derive(Default)]
pub(crate) struct Held {
    pub(crate) programs: Programs,
    paired: Shown<paired::Opened>,
    /// The places that showed a program at the last poll, each with whether
    /// its window was the active one.
    seen: BTreeSet<(Place, bool)>,
    /// The messages refused over their chat's program, each with how many
    /// status reads had been answered when it was first seen refused.
    refused: BTreeMap<String, u64>,
    /// In a test, the calls that would have left, in order. None leaves.
    #[cfg(test)]
    pub(crate) sent: Option<Vec<Sent>>,
}

/// One call, as it would have gone.
#[cfg(test)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Sent {
    Status(Ticket),
    Write(Write, String),
}

/// A place in a window that tells how a program stands.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
    /// The dialog that installs or removes one.
    Dialog(u64),
    /// Sign-ins & keys, or its Add dialog.
    SignIns(u64),
    /// Third-Party Harnesses' settings page.
    Settings(u64),
    /// The hire form, with this program picked.
    Hire(u64, &'static str),
    /// The sheet that imports from Magic Context 0.49, and whether it is on
    /// its Review or past it.
    Import(u64, bool),
    /// The chat of a message that was refused, by the message's id.
    Chat(String),
}

impl Held {
    /// Whether the programs were looked at since message `id` was refused:
    /// what was known before can't say that all is well.
    pub(crate) fn checked_since(&self, id: &str) -> bool {
        self.refused
            .get(id)
            .is_some_and(|answers| self.programs.answers() > *answers)
    }
}

/// The places in window `window` that show a program now.
fn places(s: &App, window: WindowId) -> Vec<Place> {
    let number = s.windows.number(window);
    let state = s.windows.get(window);
    let mut places = Vec::new();
    match Shown::peek(&state.dialog) {
        Some(Dialog::HarnessProgram(_)) => places.push(Place::Dialog(number)),
        Some(Dialog::AddSignIn(_)) => places.push(Place::SignIns(number)),
        Some(Dialog::Hire(opened)) => {
            if let Some(harness) = opened.program_here() {
                places.push(Place::Hire(number, harness));
            }
        }
        Some(Dialog::Import049(opened)) => {
            if let Some(review) = crate::dialog::import049::programs::in_sight(s, opened) {
                places.push(Place::Import(number, review));
            }
        }
        _ => {}
    }
    if s.view_of(window).template_name() == crate::panes::sign_ins::TITLE {
        places.push(Place::SignIns(number));
    }
    if crate::panes::settings::programs::shown_in(s, window) {
        places.push(Place::Settings(number));
    }
    places
}

/// The messages in a chat in sight that were refused over the program their
/// chat on this computer runs in.
fn refused_in_sight(s: &App) -> Vec<String> {
    let refused = |sent: &&alfonso_core::wire::outbox::Sent| {
        matches!(sent.state, SendState::NeedsProgram(_))
            && sent.computer.is_none()
            && chat_program(&sent.harness).is_some()
    };
    let outbox = &s.data.outbox;
    if !outbox.sent.iter().any(|sent| refused(&sent)) {
        return Vec::new();
    }
    let shown: BTreeSet<String> = s
        .chats_in_sight()
        .into_iter()
        .map(|(subject, _)| subject.key().to_owned())
        .collect();
    outbox
        .sent
        .iter()
        .filter(refused)
        .filter(|sent| shown.contains(&sent.agent))
        .map(|sent| sent.id.clone())
        .collect()
}

/// Notes what is in sight, starts the read that is due and says when to
/// look again.
pub(crate) fn poll(s: &mut App) -> Option<Duration> {
    paired::retire(s);
    let chats = refused_in_sight(s);
    let front = s.windows.iter().any(|window| *window.window_active);
    let mut seen: BTreeSet<(Place, bool)> = chats
        .iter()
        .map(|id| (Place::Chat(id.clone()), front))
        .collect();
    for window in s.windows.ids() {
        let active = *Shown::peek(&s.windows.get(window).window_active);
        seen.extend(places(s, window).into_iter().map(|place| (place, active)));
    }
    let held = Shown::quiet(&mut s.data.harness_programs);
    // A place that stays in sight while its window goes to the back asks
    // for nothing; one whose window comes forward does, since the person
    // may have installed something meanwhile.
    let came = seen.iter().any(|(place, active)| {
        !held.seen.contains(&(place.clone(), *active))
            && (*active || !held.seen.contains(&(place.clone(), true)))
    });
    let in_sight = !seen.is_empty();
    held.seen = seen;
    let answers = held.programs.answers();
    for id in &chats {
        held.refused.entry(id.clone()).or_insert(answers);
    }
    if came {
        held.programs.look();
    }
    let kept: BTreeSet<String> = s
        .data
        .outbox
        .sent
        .iter()
        .filter(|sent| matches!(sent.state, SendState::NeedsProgram(_)))
        .map(|sent| sent.id.clone())
        .collect();
    let now = crate::gate::now(s);
    let held = Shown::quiet(&mut s.data.harness_programs);
    held.refused.retain(|id, _| kept.contains(id));
    let ticket = held.programs.next_read(in_sight, now);
    let due = held.programs.follows_in(in_sight, now);
    if let Some(ticket) = ticket {
        read(s, ticket);
    }
    due
}

fn read(s: &mut App, ticket: Ticket) {
    #[cfg(test)]
    if let Some(sent) = &mut Shown::quiet(&mut s.data.harness_programs).sent {
        sent.push(Sent::Status(ticket));
        return;
    }
    let started = Shown::peek(&s.live).as_ref().and_then(|live| {
        let consumer = live.consumer.get()?.clone();
        let out = live.out.clone();
        live.runtime.spawn(async move {
            let answer = wire::read(&consumer).await;
            out.change(move |data| read_answered(data, ticket, answer, std::time::Instant::now()));
        });
        Some(())
    });
    if started.is_none() {
        let now = crate::gate::now(s);
        read_answered(&mut s.data, ticket, Err(Unread), now);
    }
}

pub(crate) fn read_answered(
    data: &mut Data,
    ticket: Ticket,
    answer: Result<Vec<wire::Program>, Unread>,
    now: std::time::Instant,
) {
    let before = ready_programs(data);
    Shown::apply(&mut data.harness_programs, |held| {
        // An answer also settles whether a refused message's program was
        // looked at since, which its line shows.
        let waited = !held.refused.is_empty();
        // The import's Review waits for a first answer, even one that says
        // nothing.
        let first = held.programs.answers() == 0;
        held.programs.read_answered(ticket, answer, now) || waited || first
    });
    refresh_models(data, before);
}

// Compare the accepted rows, not the incoming reply: a late read can be
// rejected, and a download's progress by itself changes no model choices.
fn ready_programs(data: &Data) -> std::collections::BTreeSet<String> {
    Shown::peek(&data.harness_programs)
        .programs
        .rows()
        .unwrap_or_default()
        .iter()
        .filter(|row| row.ready())
        .map(|row| row.harness.clone())
        .collect()
}

fn refresh_models(data: &mut Data, before: std::collections::BTreeSet<String>) {
    let ready = ready_programs(data);
    if before != ready {
        super::programs::changed_here(data);
    }
    for program in before.symmetric_difference(&ready) {
        super::model_lists::program_changed(data, program);
    }
}

/// Sends `write` for `harness`, once, for a press the input gate let
/// through. False, sending nothing, while an earlier press there awaits its
/// answer.
pub(crate) fn send(s: &mut App, write: Write, harness: &str) -> bool {
    if !s.data.harness_programs.programs.begin(write, harness) {
        return false;
    }
    #[cfg(test)]
    if let Some(sent) = &mut Shown::quiet(&mut s.data.harness_programs).sent {
        sent.push(Sent::Write(write, harness.to_owned()));
        return true;
    }
    let harness = harness.to_owned();
    let started = Shown::peek(&s.live).as_ref().and_then(|live| {
        let consumer = live.consumer.get()?.clone();
        let out = live.out.clone();
        let harness = harness.clone();
        live.runtime.spawn(async move {
            let answer = wire::send(&consumer, write, &harness).await;
            out.change(move |data| answered(data, &harness, answer));
        });
        Some(())
    });
    if started.is_none() {
        let answer = wire::answer(write, &harness, Err(alfonso_core::wire::no_link()));
        answered(&mut s.data, &harness, answer);
        s.wake_for_poll();
    }
    true
}

/// Takes the answer of a press. Where this computer couldn't ask the person,
/// the page gives the service's advice for that, which is read anew.
fn answered(data: &mut Data, harness: &str, answer: wire::Answer) {
    let cannot_ask =
        matches!(&answer, wire::Answer::Refused(refusal) if refusal.why == wire::Why::CannotAsk);
    let before = ready_programs(data);
    data.harness_programs.programs.answered(harness, answer);
    refresh_models(data, before);
    data.operator_prompt_after_refusal(cannot_ask);
}

/// A sign-in ended: which programs are needed may have changed.
pub(crate) fn signed_in(s: &mut App) {
    Shown::quiet(&mut s.data.harness_programs)
        .programs
        .look_now();
}

/// The connection to this computer's daemon came back.
pub(super) fn connection_changed(data: &mut Data) {
    Shown::quiet(&mut data.harness_programs).programs.look();
}

/// Counts message `id` as refused before the last status read, for a
/// picture.
pub(crate) fn scene_checked(s: &mut App, id: &str) {
    let held = Shown::quiet(&mut s.data.harness_programs);
    held.programs.look_now();
    if let Some(ticket) = held.programs.next_read(true, std::time::Instant::now()) {
        let rows = held.programs.rows().map(<[_]>::to_vec).ok_or(Unread);
        held.refused.insert(id.to_owned(), held.programs.answers());
        held.programs
            .read_answered(ticket, rows, std::time::Instant::now());
    }
}

/// A paired computer called `name` behind the fingerprint `scene-studio`,
/// for a picture of a chat that runs there.
pub(crate) fn scene_computer(s: &mut App, name: &str) {
    let devices = serde_json::json!({"devices": [{
        "fingerprint": "scene-studio", "name": name,
        "device_class": "computer", "tunnel": "established",
    }]});
    if let Ok((inventory, _)) =
        alfonso_core::wire::computers::inventory(devices.to_string().as_bytes())
    {
        s.data.computers.inventory = Some(inventory);
    }
}
