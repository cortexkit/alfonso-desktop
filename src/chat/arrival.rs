//! Opens a chat card's reading using the ids from its wake record and the
//! text the chat kept.

use std::sync::Arc;

use alfonso_core::{
    panes::{
        opens::Opens,
        words::{self, Body, Mark, Page, Words},
    },
    wire::ask_calls::Standing,
};
use rune::{Cursor, El, Tx};

use super::items::{Arrival, Party};
use crate::{
    dialog::{self, work::lookup},
    panes::ask_dialog,
    state::App,
};

pub(super) fn pressable(
    row: El,
    label: String,
    action: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    row.role("button")
        .label(label)
        .cursor(Cursor::Pointer)
        .on_press(action)
        .focusable(false)
        .preserve_focus_on_press(true)
}

pub(super) fn card(row: El, arrival: &Arrival, agent: Option<&str>, app: &App) -> El {
    let peer = match &arrival.from {
        Party::Alfonso { name, .. } if name != "Unknown" => Some(name.as_str()),
        _ => None,
    };
    let room = room_title(arrival, app);
    let label = arrival.reading.opens.spoken_label(peer, room);
    pressable(row, label, press(arrival, agent, app))
}

fn room_title<'a>(arrival: &'a Arrival, app: &'a App) -> Option<&'a str> {
    match &arrival.reading.opens {
        Opens::Room { room, .. } => arrival.subject.as_deref().or_else(|| {
            app.data
                .rooms
                .rows
                .get(room)
                .map(|room| room.title.as_str())
        }),
        _ => None,
    }
}

pub(super) fn press(
    arrival: &Arrival,
    agent: Option<&str>,
    app: &App,
) -> impl Fn(&mut App, &mut Tx) + 'static {
    let agent = agent.map(str::to_owned);
    let room = room_title(arrival, app).map(str::to_owned);
    let mut arrival = arrival.clone();
    if let Some(room) = room {
        Arc::make_mut(&mut arrival.reading).title = Some(room);
    }
    move |s, tx| open(s, agent.as_deref(), &arrival, tx)
}

pub(super) fn page(arrival: &Arrival, reason: Option<&'static str>) -> Page {
    let (mark, title) = match (&arrival.from, &arrival.to) {
        (
            Party::Alfonso { name: from, .. },
            Some(Party::Alfonso { name: to, .. } | Party::Worker { kind: to }),
        ) => (Mark::Message, format!("{from} → {to}")),
        (Party::Alfonso { name, .. } | Party::Worker { kind: name }, _) => {
            (Mark::Message, name.clone())
        }
        (Party::Mark(mark, label), _) => {
            let kind = label.as_deref().unwrap_or_else(|| mark.name());
            let subject = arrival.subject.as_deref();
            let title = match (mark, subject) {
                (Mark::Rooms, Some(room)) => room.to_owned(),
                (_, Some(subject)) => format!("{kind} · {subject}"),
                _ => kind.to_owned(),
            };
            (*mark, title)
        }
    };
    let body = arrival
        .reading
        .body
        .clone()
        .unwrap_or_else(|| Body::Text(Words::whole(arrival.text.as_str())));
    let mark = if mark == Mark::Command && matches!(body, Body::Text(_)) {
        Mark::Notice
    } else {
        mark
    };
    Page {
        mark,
        title: arrival.reading.title.clone().unwrap_or(title),
        time: arrival.time.clone(),
        woke: arrival.reading.woke.clone(),
        reason: reason.map(Into::into),
        body,
    }
}

/// Opens the same destination for pointer, assistive or keyboard activation.
pub(crate) fn open(s: &mut App, agent: Option<&str>, arrival: &Arrival, tx: &mut Tx) {
    let focus = tx.focused().map(str::to_owned);
    let reason = match &arrival.reading.opens {
        Opens::Work { item, task } => {
            if let Some(target) = item
                .as_deref()
                .map(lookup::Target::Item)
                .or_else(|| task.as_deref().map(lookup::Target::Execution))
            {
                lookup::open(
                    s,
                    agent,
                    target,
                    lookup::Place::Card {
                        page: Arc::new(page(arrival, None)),
                        focus,
                    },
                    tx,
                );
                return;
            } else {
                Some(lookup::NOT_FOUND)
            }
        }
        Opens::Sidekick { id } => {
            lookup::open(
                s,
                agent,
                lookup::Target::Item(id),
                lookup::Place::Card {
                    page: Arc::new(page(arrival, None)),
                    focus,
                },
                tx,
            );
            return;
        }
        Opens::Approval { id } => {
            let target = alfonso_core::panes::approvals_panel::Target::Ask(id.clone());
            if crate::approvals_panel::ordered(s)
                .into_iter()
                .any(|approval| target.matches(approval))
                && ask_dialog::open(s, crate::dialog::one_holder::By::Press(tx), id)
            {
                return;
            }
            Some(words::APPROVAL_CLOSED)
        }
        Opens::Ask { id } => {
            if let Some(agent) = agent {
                let row = Standing::Checking.closed_row(id, &arrival.text);
                let opens = super::items::Opens {
                    ask: row.id,
                    outcome: row.outcome,
                    answer: row.answer,
                    closed_at: row.closed_at,
                };
                let landed = ask_dialog::open_from_chat(
                    s,
                    crate::dialog::one_holder::By::Press(tx),
                    agent,
                    &opens,
                    &arrival.text,
                );
                if let Some(landed) = landed {
                    ask_dialog::fallback_to_words(
                        s,
                        landed.window(),
                        &opens.ask,
                        Arc::new(page(arrival, Some(words::ASK_UNAVAILABLE))),
                        focus,
                    );
                }
                return;
            }
            Some(words::ASK_UNAVAILABLE)
        }
        // The two Alfonsos' conversation at this message. The dialog shows
        // the card's own text itself when the read is refused or the message
        // is not found, so no fallback to Words is needed here.
        Opens::Conversation { from, to, message } => {
            // The Alfonso whose chat this is stands on the dialog's own side.
            let (other, own) = match agent {
                Some(agent) if agent == from => (to, from),
                _ => (from, to),
            };
            // The most complete text the chat holds for the card, as Words
            // would show it.
            let held = match &arrival.reading.body {
                Some(Body::Text(words)) => words.text.to_string(),
                _ => arrival.text.clone(),
            };
            dialog::conversation::open(
                s,
                other,
                own,
                Some(message),
                arrival
                    .reading
                    .woke
                    .clone()
                    .map(|line| alfonso_core::panes::conversation::Wake { line }),
                Some(&held),
                tx,
            );
            return;
        }
        // A message this chat's Alfonso sent: the same conversation, on the
        // same side. The model's list of the person's Alfonsos says which
        // one the recipient is: by the id the card holds where it holds one,
        // since two Alfonsos can share a name, and otherwise by its name. A
        // recipient not on that list (an outside session, or an id the list
        // doesn't hold), or a chat with no Alfonso of its own, opens the
        // card's words.
        Opens::Sent { to, message } => {
            let agents = &s.model.agents;
            let other = match &arrival.to {
                Some(Party::Alfonso { id: Some(id), .. }) if !id.is_empty() => {
                    agents.iter().find(|listed| listed.id == *id)
                }
                _ => agents.iter().find(|listed| listed.name == *to),
            }
            .map(|listed| listed.id.clone());
            if let (Some(own), Some(other)) = (agent, other) {
                let held = match &arrival.reading.body {
                    Some(Body::Text(words)) => words.text.to_string(),
                    _ => arrival.text.clone(),
                };
                dialog::conversation::open_sent(s, &other, own, message.as_deref(), &held, tx);
                return;
            }
            None
        }
        // The room at this post. The dialog shows the card's own text
        // itself when the room can't be read, so no fallback to Words is
        // needed here. A card for several posts opens at the first of them.
        Opens::Room { room, seq } => {
            let held = match &arrival.reading.body {
                Some(Body::Text(words)) => words.text.to_string(),
                _ => arrival.text.clone(),
            };
            dialog::room::open(
                s,
                room,
                Some(*seq),
                arrival
                    .reading
                    .woke
                    .clone()
                    .map(|line| alfonso_core::panes::room::dialog::Woke { line }),
                Some(held),
                tx,
            );
            return;
        }
        Opens::Command { .. } | Opens::Words => None,
    };
    dialog::words::open(s, Arc::new(page(arrival, reason)), focus, tx);
}

pub(crate) struct ReadFailure {
    page: Arc<Page>,
    focus: Option<String>,
}

impl ReadFailure {
    pub(crate) fn new(mut page: Arc<Page>, focus: Option<String>) -> Self {
        Arc::make_mut(&mut page).reason =
            Some("The app couldn’t read the work this card names.".into());
        Self { page, focus }
    }
}

/// An already readable window stays open through a later failed refresh.
/// Only the initial transcript or chart read can fall back to the card.
pub(crate) fn poll_read_failure(s: &mut App, tx: &mut Tx) -> bool {
    use alfonso_core::wire::transcript::{Readable, State};
    use dialog::Dialog;

    if s.arrival_read_failure.is_none() {
        return false;
    }
    let failed = match &*s.windows.get(tx.window_key()).dialog {
        Some(Dialog::Work(work)) => work.reader().and_then(|(_, key)| {
            let transcript = s.data.transcript(&key)?;
            if !transcript.messages.is_empty()
                || matches!(transcript.state, State::Live | State::Empty(_))
            {
                Some(false)
            } else if transcript.readable == Readable::Unsupported
                || matches!(transcript.state, State::Failed(_))
            {
                Some(true)
            } else {
                None
            }
        }),
        Some(Dialog::RunChart(_)) => s
            .data
            .run_chart
            .as_ref()
            .and_then(|read| read.runs.read.as_ref().map(Result::is_err)),
        _ => None,
    };
    let Some(failed) = failed else { return false };
    let held = s
        .arrival_read_failure
        .take()
        .expect("a card opened the work");
    if failed {
        s.close_dialog(tx.window_key());
        dialog::words::open(s, held.page, held.focus, tx);
    }
    failed
}
