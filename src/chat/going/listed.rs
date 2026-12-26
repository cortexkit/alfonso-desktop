//! Looking for a place in a chat, which is one list.
//!
//! Where an entry of the target is held, the pane stands around it from the
//! same frame on. Where none is, Chat Views is asked for the place
//! ([`Live::find_in_chat_list`]), and the pane stays as it is until there is an
//! answer. That is one read, however far back the place is. A chat can be much
//! longer than what the app holds of it, so nothing is found by reading on until
//! it comes.
//!
//! [`Live::find_in_chat_list`]: crate::source::Live::find_in_chat_list

use alfonso_chat::list::follow::{Failure, Found, Target as Place};
use alfonso_chat::list::screens::Part;
use alfonso_chat::list::shared::{Entry, Held, View};
use alfonso_chat::list::shown;
use alfonso_core::panes::chat_notice;
use alfonso_core::wire::transcript::Key;

use super::{Answer, Here, Target, Why};
use crate::chat::pane::PaneChat;
use crate::chat::rows::Parts;
use crate::chat::subject::Subject;
use crate::source::chat_list::FindId;
use crate::state::chat_screens::{Spot, SpotPlace};
use crate::state::{App, WindowId};

/// What a search in a list has asked for so far.
#[derive(Debug, Default)]
pub(crate) struct Search {
    find: Option<FindId>,
    /// The place was asked for once, and couldn't be read.
    failed: bool,
}

/// The pane a target is looked for in.
pub(crate) struct At<'a> {
    pub window: WindowId,
    pub pane: u64,
    pub subject: &'a Subject,
    pub chat: &'a Key,
}

impl At<'_> {
    /// Whether a fold that the message `place` is under opens. A Fonso's map goes
    /// to the folded line and leaves it shut, a quick session's shows the row.
    fn opens(&self) -> bool {
        self.subject.quick_chat().is_some()
    }

    /// Whether the chat's history is still being taken in, so that a message can
    /// still come.
    fn is_loading(&self, s: &App) -> bool {
        let look = match self.subject {
            Subject::Quick(_) => {
                let look = s.windows.get(self.window).quick_look.as_ref();
                look.map(|look| &look.chat)
            }
            Subject::Alfonso(agent) => s.chat_look(agent),
            // A run's message was recorded long ago.
            _ => None,
        };
        look.is_some_and(|look| look.loading_history)
    }
}

/// Looks for `target`: the row that shows it, whether to look again, or that it
/// isn't there. `following` is the number of the list's change that was looked
/// through last for a message that is still to come.
pub(crate) fn look(
    s: &mut App,
    at: &At<'_>,
    target: &Target,
    following: Option<u64>,
    search: &mut Search,
) -> Answer {
    match target {
        Target::Message(message) => {
            if at.is_loading(s) {
                return Answer::Looking;
            }
            go(s, at, &Place::Message(message.clone()), at.opens(), search)
        }
        Target::Call(call) => look_for_call(s, at, call, following, search),
        Target::Stop(stop) => {
            let reader = s.chat_reader(at.window, at.pane, at.subject.key());
            let row = reader.and_then(|reader| reader.stop_row(stop));
            row.map_or(Answer::NotThere(Why::Gone), |row| {
                Answer::Here(Here::row(row))
            })
        }
    }
}

fn look_for_call(
    s: &mut App,
    at: &At<'_>,
    call: &chat_notice::Target,
    following: Option<u64>,
    search: &mut Search,
) -> Answer {
    if *at.chat != call.session {
        return Answer::NotThere(Why::EarlierChat);
    }
    let Some(follow) = s.data.held_chat_list(at.chat) else {
        // It is read as soon as there is a way to its computer.
        let may_come = s.live.is_some() && s.data.link.is_connected();
        return match may_come {
            true => Answer::Looking,
            false => Answer::NotThere(Why::Failed),
        };
    };
    if follow.refused().is_some() {
        return Answer::NotThere(Why::Failed);
    }
    let held = follow.held();
    if let Some(entry) = called(held, &call.call_key) {
        let place = Place::Entry(entry.id.clone());
        return go(s, at, &place, true, search);
    }
    let revision = s.data.chat_list_revision(at.chat);
    if following == Some(revision) {
        return Answer::Following(revision);
    }
    let looks_on = match follow.trouble() {
        Some(_) => Answer::NotThere(Why::Failed),
        None => Answer::Looking,
    };
    let Some(end) = End::of(held, call.notice_ms) else {
        return looks_on;
    };
    // A notice can come before its message. Once the chat has something later,
    // the message isn't on its way any more.
    let not_there = match end.has_later {
        true => Answer::NotThere(Why::Gone),
        false => Answer::Following(revision),
    };
    if end.goes_back || following.is_some() && !end.has_later {
        return not_there;
    }
    let place = Place::Call(call.call_key.clone());
    match find(s, at, &place, search) {
        Some(Found::Here(entry)) => turn(s, at, &Place::Entry(entry.clone()), &entry, true),
        Some(Found::Gone) => not_there,
        // The failure can have been a passing one, so the place is asked for
        // once more.
        Some(Found::Failed(why)) if !search.failed && !is_unsupported(&why) => {
            search.failed = true;
            find(s, at, &place, search);
            Answer::Looking
        }
        Some(Found::Failed(_)) => Answer::NotThere(Why::Failed),
        None => looks_on,
    }
}

/// Whether the runner of the chat can't look for a call by its key. It never
/// will, so it isn't asked again.
fn is_unsupported(why: &Failure) -> bool {
    matches!(why, Failure::Refused { code, .. } if code == "unsupported")
}

/// What the part of a chat that reaches its end says of a notice's message
/// that isn't in it.
struct End {
    /// It goes back to before the notice, so the message would be in it.
    goes_back: bool,
    /// The chat has something later than the notice.
    has_later: bool,
}

impl End {
    /// `None` while the chat's end isn't held.
    fn of(held: &Held, notice_ms: i64) -> Option<Self> {
        // The whole list can be held of another part of the chat alone.
        [View::Full, View::Simple].into_iter().find_map(|view| {
            let runs = held.runs(view);
            let mut stretches = runs
                .chunk_by(|a, b| a.stretch.before.is_some() && a.stretch.before == b.stretch.from);
            let end = stretches.next_back()?;
            if end.last()?.stretch.before.is_some() {
                return None;
            }
            let entries = end.iter().flat_map(|run| run.entries.iter());
            let mut dates = entries.filter_map(|entry| entry.at_ms);
            let oldest = dates.next();
            let begins = end.first()?.stretch.from.is_none();
            Some(Self {
                goes_back: begins || oldest.is_some_and(|at| at < notice_ms),
                has_later: oldest.into_iter().chain(dates).any(|at| at > notice_ms),
            })
        })
    }
}

/// The entry of the call with this key.
fn called<'a>(held: &'a Held, key: &str) -> Option<&'a Entry> {
    [View::Full, View::Simple].into_iter().find_map(|view| {
        let entries = held.runs(view).into_iter().flat_map(|run| run.entries);
        let mut entries = entries.filter(|entry| {
            let own = entry.content.get("callKey");
            own.and_then(|own| own.as_str()) == Some(key)
        });
        entries.next()
    })
}

/// Has the pane stand at `place`. `open`: a fold it is under opens.
fn go(s: &mut App, at: &At<'_>, place: &Place, open: bool, search: &mut Search) -> Answer {
    if let Some(here) = own_row(s, at, place, open) {
        return Answer::Here(here);
    }
    if let Some(entry) = first_of(s, at.chat, place) {
        // It can have come in since the rows were made, and what stands in for it
        // is chosen by the rows as they are now.
        s.draw_chat_lists();
        if let Some(here) = shows(s, at, place, open) {
            return Answer::Here(here);
        }
        return turn(s, at, place, &entry, open);
    }
    match find(s, at, place, search) {
        Some(Found::Here(entry)) => turn(s, at, place, &entry, open),
        Some(Found::Gone) => Answer::NotThere(Why::Gone),
        Some(Found::Failed(_)) => Answer::NotThere(Why::Failed),
        None => Answer::Looking,
    }
}

/// Asks Chat Views where `place` is, unless that is asked already, and says what
/// it answered once it has.
fn find(s: &mut App, at: &At<'_>, place: &Place, search: &mut Search) -> Option<Found> {
    let last = s.data.chat_list_found(at.chat);
    if let Some((_, found)) = last.filter(|(id, _)| Some(*id) == search.find) {
        let found = found.clone();
        search.find = None;
        return Some(found);
    }
    // Another search in this chat takes the place of an earlier one, and is
    // waited for before this asks again.
    let overtaken = last.is_some();
    if search.find.is_none() || overtaken {
        search.find = s.find_in_chat(at.chat, place.clone());
    }
    None
}

/// Has the pane stand around `entry`, and looks for its row there.
fn turn(s: &mut App, at: &At<'_>, place: &Place, entry: &str, open: bool) -> Answer {
    s.turn_chat_pane(
        at.window,
        at.pane,
        at.subject.key(),
        Part::Around(entry.to_owned()),
    );
    s.draw_chat_lists();
    let entry = Place::Entry(entry.to_owned());
    let here = shows(s, at, place, open).or_else(|| shows(s, at, &entry, open));
    here.map_or(Answer::Looking, Answer::Here)
}

/// The first entry of `place` that is held.
fn first_of(s: &App, chat: &Key, place: &Place) -> Option<String> {
    let held = s.data.held_chat_list(chat)?.held();
    match place {
        Place::Entry(id) => held.entry(id).map(|entry| entry.id.clone()),
        Place::Call(key) => called(held, key).map(|entry| entry.id.clone()),
        Place::Message(name) => [View::Full, View::Simple].into_iter().find_map(|view| {
            let entries = held.runs(view).into_iter().flat_map(|run| run.entries);
            let mut entries = entries.filter(|entry| entry.message.as_deref() == Some(name));
            entries.next().map(|entry| entry.id.clone())
        }),
    }
}

/// What the pane draws its part of the chat from, and the pane, once its rows
/// are made from that.
fn drawn<'a>(s: &'a App, at: &At<'_>) -> Option<(&'a shown::Shown, &'a PaneChat)> {
    let spot = Spot {
        window: at.window,
        place: SpotPlace::Pane(at.pane),
    };
    let screen = s.chat_screens.screen_at(spot)?;
    let drawn = s.data.chat_drawn.of(screen)?;
    let reader = s.chat_reader(at.window, at.pane, at.subject.key())?;
    reader.is_of(drawn).then(|| (drawn.shown(), reader))
}

/// The row that shows `place` itself.
fn own_row(s: &App, at: &At<'_>, place: &Place, open: bool) -> Option<Here> {
    let (shown, reader) = drawn(s, at)?;
    let parts = shown.making().parts();
    // A level can hide a message's words and show its calls, so any of its parts
    // that has a row will do. The first of those is the message's place.
    if let Place::Message(message) = place
        && let Some(row) = reader.row_for(message, parts)
    {
        return Some(Here {
            unfold: open.then(|| message.clone()),
            ..Here::row(row)
        });
    }
    let part = shown.part_of(place)?;
    let row = reader.row_of_part(part, parts)?;
    Some(Here {
        part: open.then(|| part.to_owned()),
        ..Here::row(row)
    })
}

/// The row that shows `place` in the part of the chat the pane has. An entry
/// that the pane's level hides is stood for by the nearest row above it, or
/// else the one below. One whose words are still to appear is waited for.
fn shows(s: &App, at: &At<'_>, place: &Place, open: bool) -> Option<Here> {
    if let Some(here) = own_row(s, at, place, open) {
        return Some(here);
    }
    let (shown, reader) = drawn(s, at)?;
    if shown.part_of(place).is_none() && shown.is_writing() {
        return None;
    }
    let parts = shown.making().parts();
    let held = s.data.held_chat_list(at.chat)?.held();
    let entry = held.entry(&first_of(s, at.chat, place)?)?;
    stand_in(held, reader, parts, &entry.place).map(Here::row)
}

/// The row nearest to where an entry without a row would stand, if that is in
/// this part of the chat.
fn stand_in<'a>(held: &Held, reader: &'a PaneChat, parts: &Parts, place: &str) -> Option<&'a str> {
    let mut above = None;
    for part in parts.iter() {
        let entry = part.entry.as_deref().and_then(|entry| held.entry(entry));
        let Some(entry) = entry else { continue };
        let Some(row) = reader.row_of_part(part.what.id(), parts) else {
            continue;
        };
        if *entry.place > *place {
            // Nothing above it is here, so the chat has more there that this
            // part doesn't have.
            return above;
        }
        above = Some(row);
    }
    above
}
