//! What a window draws of a quick session's chat: the chat pane's own rows,
//! made from the chat's transcript in its own store and kept under the
//! chat's own subject, beside every other chat the app draws and never under
//! an ordinary chat's key. A chat is made again only when its transcript or
//! the day changes, so a steady poll builds nothing.
//!
//! A quick session has no Alfonso: nothing asks on its behalf, no record of
//! a reply's recipient or of a context map is kept for it, and its replies
//! show whole as they come rather than paced.

use std::time::Instant;

use alfonso_core::chat_levels::{Level, Stretches};
use alfonso_core::wire::ask_calls::Standing;
use alfonso_core::wire::quick_chat::QuickChatKey;
use alfonso_core::wire::transcript::{NoFacts, Running, Transcript, moving_words};

use crate::chat::items::Item;
use crate::chat::live::{Held, History, Identity, Writing, run_ending};
use crate::chat::pane::{Chat, Made as MadeFrom};
use crate::chat::subject::Subject;
use crate::shown::{Shown, ShownBy};
use crate::state::App;

/// The level a quick session's chat shows until the person picks another
/// in its header: its messages and each call of its work.
pub(crate) const LEVEL: Level = Level::Work;

/// Who answers in a quick session's chat, where a row names its speaker.
const SPEAKER: &str = crate::chat::subject::QUICK_SPEAKER;

/// What a chat was last made from: its transcript's revision, the day its
/// times were written on, the level it shows at, and what its lines call
/// the computer that serves it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Made {
    revision: u64,
    day: Option<chrono::NaiveDate>,
    level: Level,
    computer: String,
}

/// Makes each quick chat some window shows from its transcript, where that
/// changed since it was last made, and words how long its turn has run and
/// what it does now.
/// Returns whether any changed, and when one that waits to be drawn whole is
/// to be looked at again.
pub(crate) fn fill(s: &mut App) -> (bool, Option<Instant>) {
    let shown = s.quick_chats_in_sight();
    let zone = s.zone();
    let now = s.model.now;
    let day = alfonso_core::panes::room::day_of(now, zone);
    // How long a turn has run is told by the clock every chat's Working line
    // goes by: on live data, when data last arrived, so it moves with what
    // the chat reads and never asks for frames of its own.
    let arrived = if s.live.is_some() {
        *Shown::peek(&s.arrival_clock)
    } else {
        s.clock.now()
    };
    let mut changed = false;
    let mut due: Option<Instant> = None;
    for (subject, chat) in shown {
        let Some(transcript) = s.data.quick_sessions.chats.transcripts.of(&chat) else {
            continue;
        };
        let elapsed = elapsed(transcript, &chat, arrived);
        let level = s.data.quick_sessions.chats.level_of(&chat);
        let hides_work = s.chat_levels.view(level).stretches == Stretches::Hidden;
        let running = running(transcript, hides_work);
        let doing = moving_words(running, &NoFacts);
        let runs = running.map(|call| call.call_key.as_str());
        let made = Made {
            revision: transcript.revision(),
            day,
            level,
            computer: serving(&s.data, &chat),
        };
        let key = subject.key().to_owned();
        // A chat shown at another level before is made again at this one,
        // from the start.
        let another_level = s
            .data
            .quick_sessions
            .chats
            .made
            .get(&chat)
            .is_some_and(|was| was.level != level);
        if another_level {
            ShownBy::apply_key(&mut s.chats, &key, |store| store.remove(&key).is_some());
        }
        if s.chats.contains_key(&key) && s.data.quick_sessions.chats.made.get(&chat) == Some(&made)
        {
            // Only the working line reads the words, by a cell of their own.
            if let Some(held) = ShownBy::quiet(&mut s.chats).get_mut(&key).filter(|held| {
                !held.shows_elapsed(&elapsed)
                    || !held.shows_doing(&doing)
                    || !held.names_running(runs)
            }) {
                held.set_elapsed(elapsed);
                held.set_doing(doing);
                held.set_running(runs);
                changed = true;
            }
            continue;
        }
        let live = transcript.in_turn();
        if !s.chats.contains_key(&key) {
            let fresh = Chat::new(Vec::new(), false, String::new(), level);
            ShownBy::apply_key(&mut s.chats, &key, |store| {
                store.insert(key.clone(), fresh);
                true
            });
        }
        let held = ShownBy::quiet(&mut s.chats)
            .get_mut(&key)
            .expect("made above");
        let at = Instant::now();
        if held.made_from().is_none()
            && !another_level
            && let Some(wait) = held.opens.wait(transcript.opening(), at)
        {
            due = [due, Some(at + wait)].into_iter().flatten().min();
            continue;
        }
        changed = true;
        let (items, origins, from, history_changed) = {
            let held = ShownBy::quiet(&mut s.chats)
                .get_mut(&key)
                .expect("made above");
            let stored = held.stored_history.as_ref();
            let history_changed = !History::holds(stored, &chat.pair(), transcript, false);
            let (items, origins, from) = project(
                held,
                &subject,
                &chat,
                transcript,
                (now, zone, &made.computer),
            );
            (items, origins, from, history_changed)
        };
        ShownBy::apply_key(&mut s.chats, &key, |store| {
            let held = store.get_mut(&key).expect("made above");
            held.set_origins(origins, history_changed);
            held.set_doing(doing);
            held.set_running(runs);
            held.replace(items, live, elapsed, from);
            true
        });
        s.data.quick_sessions.chats.made.insert(chat, made);
    }
    (changed, due)
}

/// What a line in `chat` calls the computer that serves it. The chat names
/// that computer by its machine id, and a paired one's name is kept by the
/// fingerprint of its pairing.
fn serving(data: &crate::source::Data, chat: &QuickChatKey) -> String {
    let here = Shown::peek(&data.project_computers).this_computer();
    let paired = data
        .links
        .paired_entries()
        .into_iter()
        .find(|paired| paired.box_id == Some(chat.computer()));
    let (name, paired) = match paired {
        Some(paired) if here != Some(chat.computer()) => {
            (data.display_paired_name(paired.fingerprint), true)
        }
        _ => (data.display_this_name(), false),
    };
    alfonso_core::wire::transcript::computer_label(name, paired).to_owned()
}

/// The call the line at the end of a chat in a turn names, where its level
/// `hides_work`: the one its own transcript says runs. Its row in this chat
/// words it, or the tool's name alone. What the app holds of an ordinary
/// chat's calls is kept only by the program its session runs in (OpenCode,
/// say) and the session's id. Another chat can share both, so none of it words
/// the call here.
fn running(transcript: &Transcript, hides_work: bool) -> Option<&Running> {
    let named = hides_work && transcript.in_turn();
    transcript.running.as_ref().filter(|_| named)
}

/// How long `chat`'s turn has run at `now`, in words, counted as an
/// Alfonso's chat counts it: from the person's message after the last turn
/// the chat knows ended. Empty while no turn runs, or nothing says when it
/// began. A quick session has no Alfonso and no outbox of the app's own.
fn elapsed(transcript: &Transcript, chat: &QuickChatKey, now: i64) -> String {
    if !transcript.in_turn() {
        return String::new();
    }
    alfonso_core::panes::chat_working::working_since(
        transcript,
        alfonso_core::model::AgentState::Idle,
        0,
        &alfonso_core::wire::outbox::Outbox::default(),
        &chat.pair(),
    )
    .map_or_else(String::new, |since| {
        crate::chat::fold::lasted((now - since).max(0))
    })
}

/// The rows of `chat`'s `transcript`, as `held` shows them, with where each
/// came from and what they were made from. The part no reply being written
/// can change is kept in `held` and made again only when it changes.
fn project(
    held: &mut Chat,
    subject: &Subject,
    chat: &QuickChatKey,
    transcript: &Transcript,
    (now, zone, computer): (i64, alfonso_core::clock::Zone, &str),
) -> (Vec<Item>, crate::chat::live::Origins, MadeFrom) {
    let pair = chat.pair();
    let live = transcript.in_turn();
    let at = Instant::now();
    let history = History::keep(&mut held.stored_history, &pair, transcript, false);
    let calls_run = transcript.calls_run();
    let live_copy = transcript
        .live
        .as_ref()
        .and_then(|reply| history.stored_copy(reply, &transcript.messages));
    // The replies the display stream holds that the messages don't hold
    // whole yet, each in its stored copy's place when there is one.
    let writing: Vec<Writing> = transcript
        .finished
        .iter()
        .map(|reply| (reply, history.stored_copy(reply, &transcript.messages)))
        .chain(transcript.live.iter().map(|reply| (reply, live_copy)))
        .map(|(reply, stored)| Writing::new(reply, stored, None, calls_run))
        .filter(|one| match one.in_place_of {
            Some(_) => !one.pieces.landed,
            None => !one.reply.unmatched(&[], live, at),
        })
        .collect();
    let rows = Held {
        zone,
        now,
        messages: &transcript.messages,
        wakes: &transcript.wakes,
        notice_records: &transcript.notice_records,
        rode: &transcript.notices,
        writing: &writing,
        standing: &|_, _| (Standing::Checking, None),
        recipient: &|_, _| None,
        live,
    };
    let name_of = |_: &str| None;
    let identity = Identity {
        transcript: Some(transcript),
        ..subject.identity(SPEAKER, &name_of)
    };
    let projection = history.project(&rows, &[], &identity, &name_of, &pair, false);
    let cut = history.cut(&projection);
    let (mut items, origins) = projection.resume(
        &mut held.stored_prefix,
        transcript.content_revision(),
        cut,
        false,
        None,
    );
    items.extend(
        transcript
            .last_run
            .as_ref()
            .and_then(|run| run_ending(run, now, zone, computer))
            .map(Item::Line),
    );
    let from = MadeFrom {
        mark: transcript.revision(),
        messages: projection.len(),
        simple_reads: transcript.simple.reads,
        says: false,
    };
    (items, origins, from)
}
