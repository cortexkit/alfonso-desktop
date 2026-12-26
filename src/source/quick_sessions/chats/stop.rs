//! Stop in a quick session's chat: held, never pressed. It is offered only
//! while the chat's details give this app the right to stop its turn (the
//! boolean `sender.interrupt`; there is no call by that name) and a turn
//! runs that can be stopped. The press passes the input gate for exactly
//! that run of that chat; only a hold that ran its whole course
//! ([`STOP_HOLD`]) uses it, and sends one `session.stop` naming the run, over
//! the chat's own route. A hold let go early, or one the window cancels by
//! losing the front, moving or no longer showing the chat, sends nothing.
//!
//! A hold belongs to the pane it was begun in. Stop keeps one key in the
//! window, so when the panes are replaced, or the window goes to another
//! session and back, a new Stop stands where the old one was; the hold ends
//! there and never reaches the new one. It ends as well when the proof that
//! the session's row names this chat goes, even if it is back at once.
//!
//! The hold is the window's own and moves on with that window's frames
//! ([`poll_window`]); a frame that reaches the end of the hold waits for the
//! next one, so a release in that same frame still wins.

use std::sync::Arc;

use alfonso_core::gate::{Operation, Press};
use alfonso_core::hold::{TICK, Tick};
use alfonso_core::wire::conn::Write;
use alfonso_core::wire::quick_chat::QuickChatKey;
use alfonso_core::wire::stop::STOP_HOLD;
use alfonso_core::wire::transcript::{StopFailed, Stopped, send_stop};
use rune::{KeyEvent, Tx};

use super::Chats;
use super::send::target;
use super::{Authority, authority};
use crate::source::quick_sessions::area::{self, visit::Mounted};
use crate::source::reach::reach_quick_chat;
use crate::state::{App, Which};

/// The key of a quick chat's Stop, which its hold is kept under.
pub(crate) const STOP: &str = "quick-chat-stop";

/// The stop of one run, asked for last, and how far it got.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Asked {
    run: String,
    /// The id the stop went under; a stop that may have arrived goes again
    /// under it, so the session takes it at most once.
    request: String,
    pub(crate) state: Asking,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Asking {
    /// Sent, and not answered yet.
    Stopping,
    /// Answered: the run stopped, or was over already.
    Done,
    /// Failed, for this reason; whether it may have arrived.
    Failed { reason: String, maybe_sent: bool },
}

/// How a hold on Stop was begun, which decides what ends it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Input {
    Pointer,
    Return,
    Space,
}

/// Where a hold on Stop is begun: the pane, as it is mounted, and the
/// element that has the keyboard while a key holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct From {
    pub(crate) mounted: Mounted,
    pub(crate) keyboard: String,
}

/// A window's hold on a quick chat's Stop.
pub(crate) struct Holding {
    chat: QuickChatKey,
    run: String,
    from: From,
    authority: Authority,
    number: u64,
    /// When the hold's timer next moves it on, and when it ends, on the
    /// window's clock.
    next: f64,
    until: f64,
    deadline_seen_at: Option<f64>,
    input: Input,
    /// Where the window stood when the hold began.
    placed: Option<[f32; 4]>,
}

/// What a press on Stop authorizes: stopping run `run` of `chat`, and no
/// other run or chat.
pub(crate) fn operation(chat: &QuickChatKey, run: &str) -> Operation {
    Operation {
        kind: "session.stop",
        target: target(chat),
        choice: run.to_owned(),
    }
}

/// The run `chat`'s Stop would end, while Stop is offered: its details let
/// this app stop the chat's turn, a turn runs that can be stopped, and no
/// stop of that run is on its way or answered.
pub(crate) fn offered(s: &App, chat: &QuickChatKey) -> Option<String> {
    let chats = &s.data.quick_sessions.chats;
    if !chats.sendable(chat) || !chats.details(chat).is_some_and(|details| details.stops()) {
        return None;
    }
    let run = s.data.chat_stoppable(&chat.listed())?;
    let asked = chats.stops.get(chat).filter(|asked| asked.run == run);
    matches!(
        asked.map(|asked| &asked.state),
        None | Some(Asking::Failed { .. })
    )
    .then_some(run)
}

/// What the chat says of the stop asked for last, while it is for the run
/// going on now.
pub(crate) fn asked<'a>(s: &'a App, chat: &QuickChatKey) -> Option<&'a Asking> {
    let chats = &s.data.quick_sessions.chats;
    let now = s.data.chat_now(&chat.listed())?;
    let run = now.last_run.as_ref()?;
    chats
        .stops
        .get(chat)
        .filter(|asked| asked.run == run.run_id)
        .map(|asked| &asked.state)
}

/// How far window `which`'s hold on Stop has come, from 0 to 1.
pub(crate) fn progress(s: &App, which: impl Which, chat: &QuickChatKey) -> Option<f32> {
    let window = s.windows.number(which);
    let holding = s.data.quick_sessions.chats.holding.get(&window)?;
    if &holding.chat != chat {
        return None;
    }
    s.windows
        .get(which)
        .holds
        .progress(&hold_key(chat, &holding.run))
}

fn hold_key(chat: &QuickChatKey, run: &str) -> String {
    format!("{STOP}:{}/{run}", target(chat))
}

/// Whether the pane `from` names is still mounted in window `which` as it
/// was when it was drawn.
fn mounted(s: &App, which: impl Which, from: &From) -> bool {
    area::visit(s, which).is_some_and(|visit| visit.still_mounted(&from.mounted))
}

/// Stop pressed down in window `tx` runs in, on `chat`'s Stop drawn for
/// `run` in the pane `from` names: the hold starts if that pane is still
/// mounted, the session's row is proved and the press passes the input gate.
///
/// `press` is the kind of press the caller saw. A handler of drags has to
/// count the pointer's own clicks for it: Rune names the place of a press only
/// to handlers of presses, and without a place it would pass for one that a
/// program made, which asks the person to verify it's them.
pub(crate) fn down(
    s: &mut App,
    chat: &QuickChatKey,
    run: &str,
    from: &From,
    (input, press): (Input, Press),
    tx: &mut Tx,
) {
    let which = s.windows.id_of(tx.window_key());
    if offered(s, chat).as_deref() != Some(run) || !mounted(s, which, from) {
        return;
    }
    let Some((authority, _)) = authority(s, which, chat) else {
        return;
    };
    let window = s.windows.number(which);
    if s.data.quick_sessions.chats.holding.contains_key(&window) {
        return;
    }
    let now = crate::gate::now(s);
    let stop = operation(chat, run);
    let state = s.windows.get_mut(which);
    let Some(number) = state.holds.start(
        &hold_key(chat, run),
        stop.clone(),
        press,
        STOP_HOLD,
        &mut state.gate,
        now,
    ) else {
        return;
    };
    #[cfg(test)]
    crate::gate::passed(stop);
    #[cfg(not(test))]
    drop(stop);
    let placed = *s.windows.get(which).placed;
    let next = tx.clock() + TICK.as_secs_f64();
    s.data.quick_sessions.chats.holding.insert(
        window,
        Holding {
            chat: chat.clone(),
            run: run.to_owned(),
            from: from.clone(),
            authority,
            number,
            next,
            until: tx.clock() + STOP_HOLD.as_secs_f64(),
            deadline_seen_at: None,
            input,
            placed,
        },
    );
    tx.wake_at(next);
    tx.instant();
    crate::source::quick_sessions::look::refresh_window(s, which);
}

/// Lets go of window `which`'s hold on Stop, if `input` began it (any input
/// when none is named): nothing is stopped. Returns whether a hold ended.
pub(crate) fn release(s: &mut App, which: impl Which, input: Option<Input>) -> bool {
    let window = s.windows.number(which);
    let chats = &mut s.data.quick_sessions.chats;
    if !chats
        .holding
        .get(&window)
        .is_some_and(|holding| input.is_none_or(|input| input == holding.input))
    {
        return false;
    }
    chats.holding.remove(&window);
    s.windows.get_mut(which).holds.let_go();
    true
}

/// The pointer came up after a press on Stop in window `tx` runs in.
pub(crate) fn up(s: &mut App, tx: &mut Tx) {
    if release(s, tx.window_key(), Some(Input::Pointer)) {
        tx.instant();
    }
}

/// A key let go in window `tx` runs in: Return or Space ends a hold it
/// began.
pub(crate) fn release_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let input = match &ev.key {
        rune::Key::Enter => Input::Return,
        rune::Key::Text(text) if text == " " => Input::Space,
        _ => return false,
    };
    let released = release(s, tx.window_key(), Some(input));
    if released {
        tx.instant();
    }
    released
}

/// Moves window `tx`'s hold on Stop on by its window's clock. A hold whose
/// window left the front, moved, became look-only or no longer shows the
/// pane it began in, whose key lost the keyboard, whose chat's proof went
/// since, or whose run can no longer be stopped, ends with nothing sent. A
/// hold that ran its course uses the press's authorization, if it still
/// stands, and sends the stop. Returns whether the window should draw again.
pub(crate) fn poll_window(s: &mut App, tx: &mut Tx) -> bool {
    let which = s.windows.id_of(tx.window_key());
    let window = s.windows.number(which);
    let Some(holding) = s.data.quick_sessions.chats.holding.get(&window) else {
        return false;
    };
    let state = s.windows.get(which);
    let shows = mounted(s, which, &holding.from)
        && authority(s, which, &holding.chat)
            .is_some_and(|(authority, _)| authority == holding.authority);
    let stands = *state.window_active
        && tx.window_visible()
        && !state.gate.looks_only()
        && *state.placed == holding.placed
        && shows
        && (holding.input == Input::Pointer
            || tx.focused() == Some(holding.from.keyboard.as_str()))
        && offered(s, &holding.chat).as_deref() == Some(holding.run.as_str());
    if !stands {
        return release(s, which, None);
    }
    let now = tx.clock();
    if now < holding.next {
        return false;
    }
    let mut holding = s
        .data
        .quick_sessions
        .chats
        .holding
        .remove(&window)
        .expect("the hold looked at above");
    if crate::state::wait_past_deadline(tx, holding.until, &mut holding.deadline_seen_at) {
        s.data.quick_sessions.chats.holding.insert(window, holding);
        return false;
    }
    let tick = TICK.as_secs_f64();
    while now >= holding.next {
        if now < holding.until && holding.next + tick / 2. >= holding.until {
            holding.next = holding.until;
            break;
        }
        match s.windows.get_mut(which).holds.tick(holding.number) {
            Tick::Running => holding.next = (holding.next + tick).min(holding.until),
            Tick::Finished(done) => {
                let at = crate::gate::now(s);
                if done.finish(&mut s.windows.get_mut(which).gate, at) {
                    send(s, &holding.chat, &holding.run);
                }
                return true;
            }
            Tick::Gone => return true,
        }
    }
    tx.wake_at(holding.next);
    s.data.quick_sessions.chats.holding.insert(window, holding);
    true
}

/// Sends the stop of `run` of `chat`, which a completed hold authorized,
/// over the chat's own route as it stands now. A route since replaced, or
/// none, sends nothing.
fn send(s: &mut App, chat: &QuickChatKey, run: &str) {
    let Some(route) = reach_quick_chat(s, chat) else {
        return;
    };
    let chats = &mut s.data.quick_sessions.chats;
    if !chats
        .held_route(chat)
        .is_some_and(|held| held.same_route(&route))
    {
        return;
    }
    let Some(live) = s.live.as_ref() else {
        return;
    };
    let request = chats.begin_stop(chat, run);
    let write = Write::new(route.conn.clone(), Arc::default());
    let (out, chat, run) = (live.out.clone(), chat.clone(), run.to_owned());
    live.runtime.spawn(async move {
        let result = send_stop(&write, &chat.pair(), &run, &request).await;
        out.change(move |data| {
            data.quick_sessions.chats.stopped(&chat, &request, result);
        });
    });
}

impl Chats {
    /// A stop of `run` of `chat` goes out: under the id of one for that run
    /// that may have arrived, else under a fresh one.
    fn begin_stop(&mut self, chat: &QuickChatKey, run: &str) -> String {
        let request = match self.stops.get(chat) {
            Some(Asked {
                run: asked,
                request,
                state: Asking::Failed {
                    maybe_sent: true, ..
                },
            }) if asked == run => request.clone(),
            _ => self.new_id(),
        };
        self.stops.insert(
            chat.clone(),
            Asked {
                run: run.to_owned(),
                request: request.clone(),
                state: Asking::Stopping,
            },
        );
        request
    }

    /// The answer to the stop under `request`; one to a stop since asked
    /// again changes nothing.
    fn stopped(&mut self, chat: &QuickChatKey, request: &str, result: Result<Stopped, StopFailed>) {
        let Some(asked) = self
            .stops
            .get_mut(chat)
            .filter(|asked| asked.request == request)
        else {
            return;
        };
        asked.state = match result {
            Ok(_) => Asking::Done,
            Err(failed) => Asking::Failed {
                reason: failed.reason,
                maybe_sent: failed.maybe_sent,
            },
        };
    }
}
