//! Pairing this computer with another computer of the account, run on the
//! connection's runtime: opening the pairing window and following it,
//! answering its code, and cancelling it.
//!
//! Nothing here decides whether a write may go out. The caller in
//! `panes/computers/pairing.rs` calls [`send`] only after `App::allows_press`
//! said yes for exactly that write: a real press on the control, good for
//! one send. A write is sent once; the app never sends it again on its own.
//! A "They match" that takes this app along names more than one write, and
//! [`together`] sends what follows it.

use alfonso_core::panes::computers::{introductions, pairing::Write};
use alfonso_core::wire::pairing::{self, Allows, NO_LINK, Notice, Step, Unconfirmed, Window};
use tokio::sync::mpsc;

use super::{Data, Live};
use crate::{shown::Shown, state::App};

#[cfg(test)]
use super::computer_actions::{recorded, reply, request};

pub(crate) mod together;

/// Sends `write`, which a press has just authorized at the input gate.
pub(crate) fn send(s: &mut App, write: Write) {
    if let Write::Answer {
        window,
        matches: true,
        also_pairs,
        take_place_of,
        ..
    } = &write
        && !still_matches(s, *window, also_pairs, take_place_of.as_deref())
    {
        return;
    }
    match write {
        Write::Open { fingerprint, name } => open(s, fingerprint, name),
        Write::Answer {
            window,
            along: Some(along),
            also_pairs,
            take_place_of,
            ..
        } => together::start(s, window, along, also_pairs, take_place_of),
        Write::Answer {
            window,
            matches,
            take_place_of,
            ..
        } => answer(
            s,
            window,
            matches,
            Allows {
                take_place_of,
                ..Allows::default()
            },
        ),
        Write::Cancel { window } => cancel(s, window),
    }
}

fn still_matches(
    s: &App,
    window: u64,
    also_pairs: &[pairing::AlsoPair],
    take_place_of: Option<&str>,
) -> bool {
    let session = s
        .data
        .computer_pairing
        .session
        .as_ref()
        .filter(|session| session.window == Some(window));
    session.is_some_and(|session| {
        introductions::named(session).unwrap_or_default() == also_pairs
            && matches!(session.step, Step::Code { .. })
            && session
                .step
                .takes_place_of()
                .map(|old| old.fingerprint.as_str())
                == take_place_of
    })
}

/// Starts a pairing with the computer `fingerprint` in place of any that
/// has ended, opens its window and follows it. A window test plays back
/// the open call's reply and gives the watch's notices itself, through
/// [`arrive`].
fn open(s: &mut App, fingerprint: String, name: String) {
    let generation = s.data.computer_pairing.begin(&fingerprint, &name);
    #[cfg(test)]
    if let Some(transport) = s.computer_call.as_mut() {
        if let Some(result) = recorded(pairing::open_using(&fingerprint, async |op, params| {
            reply(transport(op, request(op, &params), None)).await
        })) {
            opened(&mut s.data, generation, result);
        }
        return;
    }
    let started = s
        .live
        .as_ref()
        .is_some_and(|live| live.open_pairing(generation, fingerprint));
    if !started {
        opened(&mut s.data, generation, Err(NO_LINK.into()));
    }
}

/// Applies Callosum's answer to opening the window of the pairing of
/// `generation`: the window, or why it didn't open, which ends the pairing.
fn opened(data: &mut Data, generation: u64, result: Result<Window, String>) {
    match result {
        Ok(window) => data.computer_pairing.change(generation, |session| {
            session.window = Some(window.id);
            session.expires_at = Some(window.expires_at);
            session.app_may_allow_introductions = window.app_may_allow_introductions;
        }),
        Err(words) => {
            alfonso_core::log_line!("computers: the pairing window didn't open: {words}");
            Shown::apply(&mut data.computer_pairing, |held| {
                held.apply(generation, Err(words))
            });
        }
    }
}

#[cfg(test)]
pub(crate) fn arrive(data: &mut Data, generation: u64, event: Result<Step, String>) {
    arrive_notice(
        data,
        generation,
        event.map(|step| Notice {
            step,
            also_pairs: None,
        }),
    );
}

/// Applies what the watch of the pairing of `generation` sent. Once the
/// computers are paired, the list of computers is read again, so the row
/// reads as a paired computer's even while the list's watch is down.
pub(crate) fn arrive_notice(data: &mut Data, generation: u64, event: Result<Notice, String>) {
    match &event {
        Ok(notice) => alfonso_core::log_line!("computers: the pairing is {}", logged(&notice.step)),
        Err(words) => alfonso_core::log_line!("computers: the pairing can't be followed: {words}"),
    }
    let paired = event
        .as_ref()
        .is_ok_and(|notice| matches!(notice.step, Step::Paired { .. }));
    let mut changed = false;
    Shown::apply(&mut data.computer_pairing, |held| {
        changed = held.apply_notice(generation, event);
        changed
    });
    if paired {
        Shown::quiet(&mut data.computers).ask_now();
        if changed
            && data.computers.introduction_epoch.is_some()
            && let Some(session) = data.computer_pairing.session.as_ref()
        {
            data.computers.introduced_after_pairing.insert(
                session.fingerprint.clone(),
                alfonso_core::wire::computers::introductions::Follow {
                    generation,
                    peer_name: session.name.clone(),
                    promised: introductions::named(session).unwrap_or_default().to_vec(),
                    inventory_fresh: false,
                    inventory_requested: false,
                },
            );
        }
    }
}

/// A step as the log names it: never the code it shows.
fn logged(step: &Step) -> String {
    match step {
        Step::Waiting { .. } => "waiting".into(),
        Step::Connecting { .. } => "connecting".into(),
        Step::Code { peer_confirmed, .. } => format!(
            "showing a code to compare{}",
            if *peer_confirmed {
                ", which the other computer said matches"
            } else {
                ""
            }
        ),
        Step::Paired { typed, .. } => format!("paired{}", if *typed { " (typed)" } else { "" }),
        Step::Failed { reason, .. } => format!("failed ({reason})"),
        other => format!("{other:?}").to_lowercase(),
    }
}

/// Answers the code of window `window`, with what the answer `allows`.
/// "They match" then waits while Callosum asks the person to confirm on this
/// computer.
fn answer(s: &mut App, window: u64, matches: bool, allows: Allows) {
    waits(s, matches);
    let generation = s.data.computer_pairing.generation();
    let with_app = allows.app.is_some();
    #[cfg(test)]
    if let Some(transport) = s.computer_call.as_mut() {
        if let Some(result) = recorded(pairing::send_confirm_using(
            window,
            matches,
            &allows,
            async |op, params, options: subc_client_rs::CallOptions| {
                reply(transport(op, request(op, &params), Some(options.timeout))).await
            },
        )) {
            confirmed(&mut s.data, generation, result, with_app);
        }
        return;
    }
    let sent = s
        .live
        .as_ref()
        .is_some_and(|live| live.answer_pairing(generation, window, matches, allows));
    if !sent {
        confirmed(&mut s.data, generation, Err(not_sent()), with_app);
    }
}

/// The strip waits for an answer to the code.
fn waits(s: &mut App, matches: bool) {
    let generation = s.data.computer_pairing.generation();
    s.data.computer_pairing.change(generation, |session| {
        session.sending = true;
        session.confirming = matches;
        session.refusal = None;
        session.answer = None;
    });
}

fn not_sent() -> Unconfirmed {
    Unconfirmed {
        code: None,
        words: NO_LINK.into(),
    }
}

/// Applies how an answer to the code went. One that named this app waits for
/// the poll: a refusal of the app is followed by the same answer without it,
/// and only then is there anything to say.
fn confirmed(data: &mut Data, generation: u64, result: Result<(), Unconfirmed>, with_app: bool) {
    if with_app {
        data.computer_pairing.change(generation, |session| {
            session.answer = Some(result);
        });
    } else {
        let result = result.map_err(|refused| refused.words);
        answered(data, generation, result, false);
    }
}

/// Ends window `window` early, so its end reads as cancelled.
fn cancel(s: &mut App, window: u64) {
    let generation = s.data.computer_pairing.generation();
    s.data.computer_pairing.change(generation, |session| {
        session.sending = true;
        session.cancelled = true;
        session.refusal = None;
    });
    #[cfg(test)]
    if let Some(transport) = s.computer_call.as_mut() {
        if let Some(result) = recorded(pairing::send_cancel_using(window, async |op, params| {
            reply(transport(op, request(op, &params), None)).await
        })) {
            answered(&mut s.data, generation, result, true);
        }
        return;
    }
    let sent = s
        .live
        .as_ref()
        .is_some_and(|live| live.cancel_pairing(generation, window));
    if !sent {
        answered(&mut s.data, generation, Err(NO_LINK.into()), true);
    }
}

/// Applies how an answer, or a cancel when `cancelling`, went. One that
/// didn't go through says why while the pairing goes on.
fn answered(data: &mut Data, generation: u64, result: Result<(), String>, cancelling: bool) {
    if let Err(words) = &result {
        alfonso_core::log_line!("computers: the pairing answer didn't go through: {words}");
    }
    data.computer_pairing.change(generation, |session| {
        session.sending = false;
        session.confirmed |= session.confirming && result.is_ok();
        session.confirming = false;
        if let Err(words) = result {
            session.refusal = Some(words);
            if cancelling {
                session.cancelled = false;
            }
        }
    });
}

impl Live {
    /// Opens the window of the pairing of `generation` and sends what its
    /// watch says to the window until the pairing ends. False with no
    /// connection to send it on.
    fn open_pairing(&self, generation: u64, fingerprint: String) -> bool {
        let Some(consumer) = self.consumer.get().cloned() else {
            return false;
        };
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let (tx, mut rx) = mpsc::unbounded_channel();
            let result = pairing::open_window(consumer, &fingerprint, tx).await;
            out.change(move |data| opened(data, generation, result));
            while let Some(event) = rx.recv().await {
                if !out.change(move |data| arrive_notice(data, generation, event)) {
                    break;
                }
            }
        });
        true
    }

    /// Answers window `window`'s code. False with no connection to send it on.
    fn answer_pairing(&self, generation: u64, window: u64, matches: bool, allows: Allows) -> bool {
        let Some(consumer) = self.consumer.get().cloned() else {
            return false;
        };
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let with_app = allows.app.is_some();
            let result = pairing::send_confirm(&consumer, window, matches, &allows).await;
            out.change(move |data| confirmed(data, generation, result, with_app));
        });
        true
    }

    /// Cancels window `window`. False with no connection to send it on.
    fn cancel_pairing(&self, generation: u64, window: u64) -> bool {
        let Some(consumer) = self.consumer.get().cloned() else {
            return false;
        };
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let result = pairing::send_cancel(&consumer, window).await;
            out.change(move |data| answered(data, generation, result, true));
        });
        true
    }
}
