//! The reads of a project's Simulator tab: Magic Context's ranking of the
//! project's memories at the limit that applies now and, when the person
//! moves the limit, at that one; what the picked Alfonso's context holds now
//! (`context.head`); and the words of the memories in sight
//! (`memories.get`, until the ranking carries them). Every one is a read:
//! the tab sends nothing that changes anything, and reads only while a
//! window shows it.

mod scenes;

pub(crate) use scenes::{Story, scene};

use std::time::{Duration, Instant};

use alfonso_core::{
    magic_context::{
        dispatch::MountedRead,
        memories::PageStep,
        place::{Destination, Tab},
        simulator::{
            self as rules, Answer, HasNow, Line, Query, Ranking, Section, Seen, Typed, Who,
        },
    },
    model::{Agent, number},
    panes::notes::Home,
    wire::{
        Op,
        ask_again::AskAgain,
        context::{self, SessionRef},
        context_head,
        memories::{
            self,
            fit::{self, FitFailure},
        },
    },
};
use rune::TextEdit;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::{Token, apply_place, page_windows, send, start, view_of};
use crate::{
    shown::Shown,
    state::{App, WindowId, magic_context::Place, window::MagicView},
};

/// How many memories' words are read at once.
const WORDS_AT_ONCE: usize = 12;

#[derive(Default)]
pub(super) struct Driver {
    /// The rankings Magic Context wasn't ready with, and when each is asked
    /// for again.
    retry: Vec<(MountedRead, Instant)>,
    /// The memories whose words are being read, each with the paired computer
    /// it is read from, or none for this one.
    words: Vec<(Option<String>, u64)>,
    /// Pages that failed, and when each goes again, so the list doesn't ask
    /// for them on every poll and doesn't stop at them for good.
    failed_pages: AskAgain<PageAsked, Instant>,
    /// Reads whose refusal is logged, so one shown again isn't logged again.
    logged: Vec<MountedRead>,
}

/// A further page of a ranking, named by what tells it from another: the
/// computer, its chat there and what was asked, cursor and all.
type PageAsked = (Option<String>, String);

fn page_asked(read: &MountedRead) -> PageAsked {
    (read.place.clone(), read.params.to_string())
}

impl Driver {
    /// The app has a new link to Magic Context: a page that couldn't be read
    /// over the one before goes again at once.
    pub(super) fn link_changed(&mut self) {
        self.failed_pages.all_at_once();
    }
}

/// The project's Alfonsos, in the order the app lists them, wherever each
/// lives: one on a paired computer is ranked there.
pub(crate) fn alfonsos<'a>(s: &'a App, project: &str) -> Vec<&'a Agent> {
    s.model
        .agents
        .iter()
        .filter(|agent| agent.project_id.as_deref() == Some(project))
        .collect()
}

/// Who the window's list is for: the person's pick, or the project's first
/// Alfonso until they pick, or no Alfonso when the project has none.
pub(crate) fn who(s: &App, view: &MagicView) -> Who {
    let alfonsos = view
        .project()
        .map(|project| alfonsos(s, project))
        .unwrap_or_default();
    match &view.simulator.who {
        Some(Who::Alfonso(id)) if alfonsos.iter().any(|agent| &agent.id == id) => {
            Who::Alfonso(id.clone())
        }
        Some(Who::LimitOnly) => Who::LimitOnly,
        // An Alfonso picked before it left the project gives way as no
        // pick does.
        _ => alfonsos
            .first()
            .map_or(Who::LimitOnly, |agent| Who::Alfonso(agent.id.clone())),
    }
}

/// The Alfonso picked in the Simulator the window `which` shows, if it
/// shows one: its runner is looked up while it is.
pub(crate) fn picked_agent(s: &App, which: WindowId) -> Option<String> {
    if !super::visible(s, which) || s.covered(which) {
        return None;
    }
    let view = view_of(s, which);
    if view.tab != Tab::Simulator || view.project().is_none() {
        return None;
    }
    match who(s, view) {
        Who::Alfonso(id) => Some(id),
        Who::LimitOnly => None,
    }
}

/// What one window's Simulator shows and the rankings it asks for.
pub(crate) struct Picked {
    pub project: String,
    /// The picked Alfonso's name.
    pub name: Option<String>,
    /// The Alfonso's home on the paired computer that holds it, which
    /// everything is then read from; none for this computer.
    pub there: Option<Home>,
    /// The ranking at the limit that applies now.
    pub setting: Query,
    /// The ranking at the limit the person moved to, when it differs from
    /// the one that applies now.
    pub other: Option<Query>,
}

impl Picked {
    /// The paired computer everything is read from, or none for this one.
    pub fn place(&self) -> Option<&str> {
        self.there.as_ref()?.place.as_deref()
    }

    /// Whether that computer has no link now to read it over.
    fn waits(&self) -> bool {
        self.there.as_ref().is_some_and(Home::waits)
    }

    /// What that computer's Magic Context, or this one's, has answered. While
    /// the computer has no link this is nothing, and the list says so.
    pub fn held<'a>(&self, s: &'a App) -> Option<&'a rules::Held> {
        if self.waits() {
            return None;
        }
        let at = s.data.magic_context.at(self.place())?;
        Some(&at.simulator)
    }

    /// The ranking the list shows.
    pub fn query(&self) -> &Query {
        self.other.as_ref().unwrap_or(&self.setting)
    }
}

/// What the window `window` shows on its Simulator tab; `None` when it
/// shows another tab, or the picked Alfonso's context isn't known yet.
pub(crate) fn shown(s: &App, view: &MagicView) -> Option<Picked> {
    if view.tab != Tab::Simulator {
        return None;
    }
    let project = view.project()?.to_owned();
    let who = who(s, view);
    let (name, home) = match &who {
        Who::LimitOnly => (None, None),
        Who::Alfonso(id) => {
            let agent = s.model.agents.iter().find(|agent| &agent.id == id)?;
            let home = crate::magic_context::notes::home(s, agent)?;
            (Some(agent.name.clone()), Some(home))
        }
    };
    let session = home.as_ref().map(|home| home.session.clone());
    let there = home.filter(|home| home.place.is_some());
    let setting = Query {
        project: project.clone(),
        session,
        budget: None,
    };
    let applies = s
        .data
        .magic_context
        .at(there.as_ref().and_then(|home| home.place.as_deref()))
        .and_then(|held| held.simulator.ranking(&setting))
        .map(|ranking| ranking.fit.limit.tokens);
    let other = view
        .simulator
        .limit
        .filter(|&limit| applies != Some(u64::from(limit)))
        .map(|limit| Query {
            budget: Some(limit),
            ..setting.clone()
        });
    Some(Picked {
        project,
        name,
        there,
        setting,
        other,
    })
}

fn owner(project: &str) -> memories::Owner {
    Destination::Project(project.into()).owner()
}

fn ranking_read(query: &Query, cursor: Option<String>, place: Option<&str>) -> MountedRead {
    MountedRead {
        place: place.map(str::to_owned),
        ..MountedRead::from_read(
            &query.read(cursor),
            owner(&query.project),
            query.session.clone(),
        )
    }
}

fn head_read(project: &str, session: &SessionRef, place: Option<&str>) -> MountedRead {
    MountedRead {
        op: Op::McContextHead,
        params: json!({ "session": session }),
        owner: Some(owner(project)),
        session: Some(session.clone()),
        place: place.map(str::to_owned),
    }
}

/// The reads the window's Simulator tab shows: the first page of each
/// ranking and the picked Alfonso's head. A ranking moved past is no longer
/// wanted, so its answer, if it comes, doesn't land.
pub(super) fn reads(s: &App, window: WindowId, wanted: &mut Vec<MountedRead>) {
    let Some(shown) = shown(s, view_of(s, window)).filter(|shown| !shown.waits()) else {
        return;
    };
    let mut add = |read: MountedRead| {
        if !wanted.contains(&read) {
            wanted.push(read);
        }
    };
    let place = shown.place();
    add(ranking_read(&shown.setting, None, place));
    if let Some(other) = &shown.other {
        add(ranking_read(other, None, place));
    }
    if let Some(session) = &shown.setting.session {
        add(head_read(&shown.project, session, place));
    }
}

/// The query a ranking read asked, read back from its parameters.
fn query_of(read: &MountedRead) -> Option<(Query, Option<String>)> {
    let params = &read.params;
    Some((
        Query {
            project: params["project"].as_str()?.to_owned(),
            session: read.session.clone(),
            budget: params["budget_tokens"]
                .as_u64()
                .and_then(|n| u32::try_from(n).ok()),
        },
        params["cursor"].as_str().map(str::to_owned),
    ))
}

/// What the list shows in `view`: who, the rankings and the picked
/// Alfonso's head, as held.
pub(crate) fn seen<'a>(s: &'a App, view: &MagicView, shown: &'a Picked) -> Option<Seen<'a>> {
    let held = shown.held(s)?;
    let asked = shown.query();
    let ranking = held.ranking(asked).or_else(|| {
        // The ranking this window showed last stays while the newest is
        // read, as long as it is for the same Alfonso. A newest one Magic
        // Context refused shows its refusal instead.
        if held.answer(asked).is_some() {
            return None;
        }
        view.simulator
            .landed
            .as_ref()
            .filter(|landed| {
                landed.project == shown.project && landed.session == shown.setting.session
            })
            .and_then(|landed| held.ranking(landed))
    })?;
    let at_setting = ranking.fit.limit.source != fit::LimitSource::Override;
    let setting = if at_setting {
        None
    } else {
        Some(held.ranking(&shown.setting)?)
    };
    Some(Seen {
        name: shown.name.as_deref(),
        shown: ranking,
        setting,
        has_now: shown
            .setting
            .session
            .as_ref()
            .map_or_else(HasNow::default, |session| held.has_now(session)),
    })
}

/// Applies an answer to a ranking or head read the page still wants.
pub(super) fn apply(s: &mut App, read: &MountedRead, answer: Result<Vec<u8>, CallError>) -> bool {
    match read.op {
        Op::McMemoriesFit => apply_ranking(s, read, answer),
        Op::McContextHead => apply_head(s, read, answer),
        _ => false,
    }
}

fn apply_ranking(s: &mut App, read: &MountedRead, answer: Result<Vec<u8>, CallError>) -> bool {
    let Some((query, cursor)) = query_of(read) else {
        return false;
    };
    let why = super::why_failed(read, &answer);
    let reply = fit::answer(&query.read(cursor.clone()), answer).and_then(|reply| {
        if reply.data.project == query.project {
            Ok(reply)
        } else {
            Err(FitFailure::Other(memories::Failure::Unreadable(
                "an answer for another project".into(),
            )))
        }
    });
    let place = read.place.as_deref();
    let driver = &mut s.data.magic_context_driver.simulator;
    match reply {
        Ok(reply) => {
            driver.logged.retain(|logged| logged != read);
            driver.failed_pages.answered(&page_asked(read));
            let changed = apply_place(&mut s.data.magic_context, |held| {
                let held = held.at_mut(place);
                match &cursor {
                    None => held.simulator.set(
                        query.clone(),
                        Answer::Ranked(Box::new(Ranking::first(reply))),
                    ),
                    Some(cursor) => held
                        .simulator
                        .ranking_mut(&query)
                        .is_some_and(|ranking| ranking.append(cursor, reply)),
                }
            });
            if cursor.is_none() {
                land(s, &query, place);
            }
            changed
        }
        Err(FitFailure::NotReady { retry_after_ms }) => {
            // Magic Context keeps ranking; the list says it is reading and
            // asks again once the wait is over.
            let wait = Duration::from_millis(retry_after_ms);
            let at = crate::gate::now(s) + wait;
            let driver = &mut s.data.magic_context_driver.simulator;
            driver.retry.retain(|(held, _)| held != read);
            driver.retry.push((read.clone(), at));
            if let Some(live) = s.live.as_ref() {
                live.wake_in(wait);
            }
            false
        }
        Err(FitFailure::StaleCursor) => {
            // A memory changed between pages: the pages read are of an old
            // ranking, so the list starts again from the first page.
            let changed = apply_place(&mut s.data.magic_context, |held| {
                held.at_mut(place).simulator.forget(&query)
            });
            let first = ranking_read(&query, None, place);
            let driver = &mut s.data.magic_context_driver;
            if driver.wanted.0.contains(&first) && !driver.due.contains(&first) {
                driver.due.push(first);
            }
            s.wake_for_poll();
            changed
        }
        Err(failure) => {
            if !driver.logged.contains(read) {
                driver.logged.push(read.clone());
                alfonso_core::log_line!(
                    "memories: the Simulator's ranking {} was refused: {}",
                    read.params,
                    failure.logged()
                );
            }
            if cursor.is_some() {
                let now = crate::gate::now(s);
                let driver = &mut s.data.magic_context_driver.simulator;
                let page = page_asked(read);
                driver.failed_pages.failed(page.clone(), now);
                let ends = driver.failed_pages.pause_ends(&page);
                if let (Some(live), Some(at)) = (s.live.as_ref(), ends) {
                    live.wake_in(at.saturating_duration_since(now));
                }
                return false;
            }
            apply_place(&mut s.data.magic_context, |held| {
                let held = held.at_mut(place);
                held.why_failed = why;
                held.simulator.set(query, Answer::Refused(failure))
            })
        }
    }
}

/// Marks `query` as the ranking each window that asked for it shows now.
fn land(s: &mut App, query: &Query, place: Option<&str>) {
    for window in page_windows(s) {
        let asked = shown(s, view_of(s, window))
            .is_some_and(|shown| shown.query() == query && shown.place() == place);
        if asked && view_of(s, window).simulator.landed.as_ref() != Some(query) {
            // Written quietly: the list draws from the held ranking, and
            // this only names which one to keep on screen later.
            if let Some(state) = s.windows.live_mut(window) {
                Shown::quiet(&mut state.magic).simulator.landed = Some(query.clone());
            }
        }
    }
}

fn apply_head(s: &mut App, read: &MountedRead, answer: Result<Vec<u8>, CallError>) -> bool {
    let Some(session) = read.session.clone() else {
        return false;
    };
    let head = answer
        .map_err(|error| format!("{error:?}"))
        .and_then(|body| context::result_of(&body))
        .and_then(|body| context_head::head(&body));
    match head {
        Ok(head) => apply_place(&mut s.data.magic_context, |held| {
            held.at_mut(read.place.as_deref())
                .simulator
                .set_has_now(session, HasNow::of(&head))
        }),
        Err(error) => {
            // The band leaves out what it has now; the rest still shows.
            let driver = &mut s.data.magic_context_driver.simulator;
            if !driver.logged.contains(read) {
                driver.logged.push(read.clone());
                alfonso_core::log_line!("memories: the Simulator's head read failed: {error}");
            }
            false
        }
    }
}

/// The lines of the window's list in its sight.
fn lines_in_sight(seen: Seen, view: &MagicView) -> (Vec<Line>, Vec<Line>) {
    let unfolded = |section: Section| view.simulator.unfolded.contains(&section);
    let lines = rules::lines(seen, unfolded);
    let sight =
        view.simulator.sight.start.min(lines.len())..view.simulator.sight.end.min(lines.len());
    let in_sight = lines[sight].to_vec();
    (lines, in_sight)
}

/// Asks again for the rankings whose wait is over, reads further pages as
/// the lists need them, and reads the words of the memories in sight.
pub(super) fn poll(s: &mut App) {
    follow_field(s);
    let now = crate::gate::now(s);
    let driver = &mut s.data.magic_context_driver;
    let (due, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut driver.simulator.retry)
        .into_iter()
        .partition(|(_, at)| *at <= now);
    driver.simulator.retry = waiting;
    for (read, _) in due {
        if s.data.magic_context_driver.wanted.0.contains(&read)
            || read.params.get("cursor").is_some()
        {
            start(s, read, PageStep::Refresh);
        }
    }
    let mut pages = Vec::new();
    let mut words = Vec::new();
    for window in page_windows(s) {
        let view = view_of(s, window);
        let Some(shown) = shown(s, view) else {
            continue;
        };
        let Some(seen) = seen(s, view, &shown) else {
            continue;
        };
        let (_, in_sight) = lines_in_sight(seen, view);
        let unfolded = |section: Section| view.simulator.unfolded.contains(&section);
        let wanted = rules::wanted(seen, unfolded, &in_sight);
        // Only the newest ranking reads on; one kept on screen while the
        // newest is read waits.
        let place = shown.place();
        let newest = shown
            .held(s)
            .and_then(|held| held.ranking(shown.query()))
            .is_some_and(|ranking| std::ptr::eq(ranking, seen.shown));
        if newest && rules::needs_page(seen, wanted) {
            pages.extend(next_page(shown.query(), seen.shown, place));
        }
        if newest && rules::setting_needs_page(seen) {
            pages.extend(
                seen.setting
                    .and_then(|setting| next_page(&shown.setting, setting, place)),
            );
        }
        for line in &in_sight {
            if let Line::Memory { section, at, .. } = *line
                && let Some(row) = seen.shown.rows(section).nth(at)
                && row.text.is_none()
            {
                words.push((shown.there.clone(), row.id));
            }
        }
    }
    let driver = &s.data.magic_context_driver;
    pages.retain(|read| {
        let failed = &driver.simulator.failed_pages;
        failed.may_ask(&page_asked(read), now) && !driver.sent.contains(read)
    });
    pages.dedup();
    for read in pages {
        let failed = &mut s.data.magic_context_driver.simulator.failed_pages;
        failed.begin(&page_asked(&read));
        start(s, read, PageStep::More);
    }
    read_words(s, words);
}

fn next_page(query: &Query, ranking: &Ranking, place: Option<&str>) -> Option<MountedRead> {
    Some(ranking_read(query, Some(ranking.fit.next.clone()?), place))
}

/// Keeps each window's number field with its limit while the person isn't
/// typing in it; what they type takes effect as soon as it reads as a
/// limit Magic Context takes, so the list follows the typing. Words that
/// don't, such as the first digits of a larger number, change nothing, and
/// nor do words naming the limit already shown: the keyboard selecting the
/// field's words counts as typing, and taking them as a limit of their own
/// would keep the list at that number after the saved limit changed.
fn follow_field(s: &mut App) {
    for window in page_windows(s) {
        let view = view_of(s, window);
        let Some(picked) = shown(s, view) else {
            continue;
        };
        let sim = &view.simulator;
        let applies = picked
            .held(s)
            .and_then(|held| held.ranking(&picked.setting))
            .map(|ranking| ranking.fit.limit.tokens);
        let limit = sim.limit.map(u64::from).or(applies);
        if sim.typing {
            if let Typed::Limit(value) = rules::typed_limit(&sim.field.text)
                && limit != Some(u64::from(value))
                && let Some(state) = s.windows.live_mut(window)
            {
                state.magic.simulator.set_limit(Some(value));
            }
            continue;
        }
        let words = limit.map(|value| number(value as f64)).unwrap_or_default();
        if sim.field.text != words
            && let Some(state) = s.windows.live_mut(window)
        {
            state.magic.simulator.field = TextEdit::new(words);
        }
    }
}

/// Reads the words of `ids` not held or being read, each from the computer
/// that has it, a few at a time, and lets go of words no window shows once
/// there are many.
fn read_words(s: &mut App, ids: Vec<(Option<Home>, u64)>) {
    let at = |home: &Option<Home>| home.as_ref().and_then(|home| home.place.clone());
    let wanted = |place: Option<&str>| -> std::collections::BTreeSet<u64> {
        ids.iter()
            .filter(|(home, _)| at(home).as_deref() == place)
            .map(|(_, id)| *id)
            .collect()
    };
    apply_place(&mut s.data.magic_context, |held| {
        let mut changed = held.simulator.keep_words(&wanted(None));
        for (place, there) in &mut held.there {
            changed |= there.simulator.keep_words(&wanted(Some(place)));
        }
        changed
    });
    for (home, id) in ids {
        let asked = (at(&home), id);
        let held = s.data.magic_context.at(asked.0.as_deref());
        let driver = &mut s.data.magic_context_driver.simulator;
        if driver.words.len() >= WORDS_AT_ONCE {
            break;
        }
        if driver.words.contains(&asked)
            || held.is_some_and(|held| held.simulator.words.contains_key(&id))
        {
            continue;
        }
        driver.words.push(asked);
        send(s, Token::Words(home, id));
    }
}

/// The parameters of a words read.
pub(super) fn words_params(id: u64) -> Value {
    json!({ "id": id })
}

/// Holds a memory's words, or that it is gone.
pub(super) fn apply_words(
    s: &mut App,
    home: Option<Home>,
    id: u64,
    answer: Result<Vec<u8>, CallError>,
) -> bool {
    let asked = (home.and_then(|home| home.place), id);
    s.data
        .magic_context_driver
        .simulator
        .words
        .retain(|held| *held != asked);
    let read = memories::get(id);
    let memory = match answer
        .map_err(|error| memories::Failure::from_call(&error))
        .and_then(|bytes| read.decode(&bytes))
    {
        Ok(reply) => Some(reply.data.memory.memory).filter(|memory| memory.id == id),
        Err(memories::Failure::Refused {
            kind: memories::RefusalKind::MemoryNotFound,
            ..
        }) => None,
        // A read that failed is asked again when the row next comes into
        // sight.
        Err(_) => return false,
    };
    apply_place(&mut s.data.magic_context, |held| {
        let held = held.at_mut(asked.0.as_deref());
        let changed = held.simulator.words.get(&id) != Some(&memory);
        held.simulator.words.insert(id, memory);
        changed
    })
}

/// Drops the rankings no window shows, keeping each window's last shown
/// one while its newest is read.
pub(super) fn forget_unseen(s: &mut App) {
    let mut kept: Vec<Query> = Vec::new();
    for window in s.windows.ids() {
        let view = view_of(s, window);
        if let Some(shown) = shown(s, view) {
            kept.push(shown.setting.clone());
            kept.extend(shown.other.clone());
        }
        kept.extend(view.simulator.landed.clone());
    }
    apply_place(&mut s.data.magic_context, |held: &mut Place| {
        let mut changed = held.simulator.keep(|query| kept.contains(query));
        for there in held.there.values_mut() {
            changed |= there.simulator.keep(|query| kept.contains(query));
        }
        changed
    });
}
