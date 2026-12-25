//! A session's transcript as a virtual list of steps: an Alfonso's home, or
//! a quick session.

use std::{
    borrow::Cow,
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
};

use alfonso_core::step_log;
use alfonso_core::wire::quick_chat::QuickChatKey;
use alfonso_core::wire::transcript::{self, Key as ChatKey};
use rune::{El, GrowthSpec, Key, KeyEvent, Keybind, Mods, ScrollSpec, Tx, col, el};

use super::{About, Drawn};
use crate::holder::pane_key;
use crate::shown::{Shown, ShownBy};
use crate::state::{App, InWindow};
use crate::views::Component;

pub(crate) mod draw;
pub(crate) mod preview;
pub(crate) mod scene;
#[cfg(test)]
mod tests;

// Step log spacing.
const GUTTER: f32 = 14.;
const END: f32 = 14.;
const CARD_GAP: f32 = 10.;
const CARD_X: f32 = 12.;
const CARD_Y: f32 = 10.;
const ROW_X: f32 = 8.;
const LOG_ROW: f32 = 30.;
const LOG_TIME: f32 = 58.;
/// The note beside a count in an opened step's figures, room for
/// "reasoning not reported" on one line. A narrow card gives it less, and
/// the note wraps.
const FIGURE_NOTE: f32 = LOG_TIME * 2.5;
const OLDER_AHEAD: usize = 30;

/// The usage rows joined for one chat, shared with the list's row builder.
type Counts = Rc<step_log::Counts>;

/// The usage rows joined for each chat and the step a pointer rests on,
/// shared by every window. Each log's pick and rows in sight are the
/// window's own ([`Logs`]).
#[derive(Default)]
pub struct State(Joined, preview::Hover);

/// Each step log pane's picked step and the rows it has in sight, in one
/// window. Kept in the window's `PaneViews`, so picking a step in one
/// window leaves another's pick where it was.
#[derive(Default)]
pub struct Logs(HashMap<u64, PaneLog>);

/// Whose steps a log lists: a chat the app reads by its harness and session,
/// or a quick session, by its whole key. A quick session's steps come from
/// its own transcript alone: no usage feed is joined to them, and no step's
/// whole message is asked for.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Log {
    Chat(ChatKey),
    Quick(QuickChatKey),
}

impl Log {
    /// The transcript the steps are in, as far as the app holds it.
    pub(crate) fn transcript<'a>(&self, s: &'a App) -> Option<&'a transcript::Transcript> {
        match self {
            Self::Chat(key) => s.data.transcript(key),
            Self::Quick(chat) => s.data.quick_sessions.transcript(chat),
        }
    }

    /// The chat's own key, for what is asked for by it.
    pub(crate) fn chat(&self) -> Option<&ChatKey> {
        match self {
            Self::Chat(key) => Some(key),
            Self::Quick(_) => None,
        }
    }
}

impl From<&ChatKey> for Log {
    fn from(key: &ChatKey) -> Self {
        Self::Chat(key.clone())
    }
}

impl From<&QuickChatKey> for Log {
    fn from(chat: &QuickChatKey) -> Self {
        Self::Quick(chat.clone())
    }
}

impl From<&Log> for Log {
    fn from(log: &Log) -> Self {
        log.clone()
    }
}

impl PartialEq<ChatKey> for Log {
    fn eq(&self, key: &ChatKey) -> bool {
        self.chat() == Some(key)
    }
}

impl PartialEq<QuickChatKey> for Log {
    fn eq(&self, chat: &QuickChatKey) -> bool {
        matches!(self, Self::Quick(own) if own == chat)
    }
}

/// Counts are published by session; the feed's revision only tells the poll
/// when to rejoin. A newly mounted log can draw its first counts immediately,
/// then the next poll adopts that join instead of doing the work twice.
#[derive(Default)]
struct Joined {
    by_chat: ShownBy<ChatKey, HashMap<ChatKey, Counts>>,
    revisions: HashMap<ChatKey, u64>,
    first_draw: RefCell<HashMap<ChatKey, (u64, Counts)>>,
    /// How many times rows were joined, for the test that they are kept.
    #[cfg(test)]
    joins: std::cell::Cell<usize>,
    #[cfg(test)]
    built_rows: std::cell::Cell<usize>,
}

/// What a pane keeps of the log it lists.
struct PaneLog {
    log: Log,
    picked: Option<String>,
    short_or_at_top: Option<usize>,
    visible_start: Option<(usize, usize)>,
    /// How many messages the chat held when an older page was last asked for
    /// from here.
    asked: Option<usize>,
    /// Whether the list is scrolled away from its end.
    away: bool,
    scene_focus: bool,
}

impl PaneLog {
    fn new(log: Log) -> Self {
        Self {
            log,
            picked: None,
            short_or_at_top: None,
            visible_start: None,
            asked: None,
            away: false,
            scene_focus: false,
        }
    }
}

impl State {
    #[cfg(test)]
    pub(crate) fn count_cell_names(&self) -> impl Iterator<Item = (u64, &'static str)> {
        let cell = &self.0.by_chat;
        ShownBy::key_ids(cell)
            .into_iter()
            .chain([Shown::id(ShownBy::snapshot(cell, false))])
            .map(|id| (id, "States::step_log counts"))
    }

    fn counts(&self, s: &App, log: &Log) -> Counts {
        // The step feed knows a session by its harness and id alone, so what
        // it says may be another session's than a quick one.
        let Log::Chat(key) = log else {
            return Counts::default();
        };
        // This computer's step feed says nothing of a chat read from another
        // computer, even one that once ran here under the same session.
        if s.data.chat_elsewhere(key) {
            return Counts::default();
        }
        if let Some(counts) = ShownBy::of(&self.0.by_chat, key).get(key) {
            return counts.clone();
        }
        let steps = Shown::peek(&s.data.steps);
        let mut first = self.0.first_draw.borrow_mut();
        if let Some((revision, counts)) = first.get(key)
            && *revision == steps.revision
        {
            return counts.clone();
        }
        let counts = self.0.join(steps, key);
        first.insert(key.clone(), (steps.revision, counts.clone()));
        counts
    }
}

impl Logs {
    fn of<K>(&self, pane: u64, key: &K) -> Option<&PaneLog>
    where
        Log: PartialEq<K>,
    {
        self.0.get(&pane).filter(|held| held.log == *key)
    }

    fn for_log<'k, K>(&mut self, pane: u64, key: &'k K) -> &mut PaneLog
    where
        Log: PartialEq<K> + From<&'k K>,
    {
        let held = self
            .0
            .entry(pane)
            .or_insert_with(|| PaneLog::new(key.into()));
        if held.log != *key {
            *held = PaneLog::new(key.into());
        }
        held
    }

    /// Lets go of the panes `gone` names.
    pub(crate) fn forget(&mut self, gone: impl Fn(u64) -> bool) {
        self.0.retain(|pane, _| !gone(*pane));
    }

    /// The element that holds the rows of quick session `chat` in `pane`,
    /// while the person has scrolled it away from its end.
    pub(crate) fn away_from_end(&self, pane: u64, chat: &QuickChatKey) -> Option<String> {
        self.of(pane, chat)
            .filter(|held| held.away)
            .map(|held| rows_key(&log_viewport(pane, &held.log)))
    }

    /// Whether the log of a quick session in `pane` wants the page before
    /// the messages `chat` holds: by [`Self::near_top`], and only once for
    /// the messages held, so a page that brought none, or failed, isn't
    /// asked for in a loop.
    pub(crate) fn wants_older(
        &self,
        pane: u64,
        log: &QuickChatKey,
        chat: &transcript::Transcript,
    ) -> bool {
        self.near_top(pane, log, chat)
            && self
                .of(pane, log)
                .is_some_and(|held| held.asked != Some(chat.messages.len()))
    }

    /// That page was asked for.
    pub(crate) fn asked_older(&mut self, pane: u64, messages: usize) {
        if let Some(held) = self.0.get_mut(&pane) {
            held.asked = Some(messages);
        }
    }

    /// The page asked for was let go of with the pane out of sight, so the
    /// pane may ask again.
    pub(crate) fn older_let_go(&mut self, pane: u64) {
        if let Some(held) = self.0.get_mut(&pane) {
            held.asked = None;
        }
    }

    pub(crate) fn near_top<K>(&self, pane: u64, key: &K, chat: &transcript::Transcript) -> bool
    where
        Log: PartialEq<K>,
    {
        // At its last draw the pane noted how many steps it had laid out when
        // it found the log short or near its top. That only says "read an
        // older page" while the chat still holds that many steps: once a
        // page has arrived, wait for the draw that lays its rows out, or the
        // old measure asks for one page too many.
        self.of(pane, key)
            .and_then(|log| log.short_or_at_top)
            .is_some_and(|count| count == step_log::steps_of(&chat.messages).count())
    }

    fn saw(&mut self, pane: u64, key: &Log, first: usize, count: usize) -> bool {
        let next = (first < OLDER_AHEAD).then_some(count);
        let log = self.for_log(pane, key);
        // Scrolling there again asks again for a page that failed.
        if log.visible_start.replace((first, count)) != Some((first, count)) {
            log.asked = None;
        }
        std::mem::replace(&mut log.short_or_at_top, next) != next
    }

    pub(crate) fn shows_none_of(
        &self,
        pane: u64,
        key: &ChatKey,
        chat: &transcript::Transcript,
        dropped: &HashSet<&str>,
    ) -> bool {
        let Some((first, count)) = self.of(pane, key).and_then(|log| log.visible_start) else {
            return false;
        };
        step_log::steps_of(&chat.messages).count() == count
            && step_log::steps_of(&chat.messages)
                .skip(first)
                .all(|(_, row)| !dropped.contains(row.message_id.as_str()))
    }

    pub(crate) fn retain_steps(&mut self, key: &ChatKey, held: impl Fn(&str) -> bool) {
        for log in self.0.values_mut().filter(|held| held.log == *key) {
            if log.picked.as_deref().is_some_and(|id| !held(id)) {
                log.picked = None;
            }
        }
    }

    /// Sets up the recorded scenes without dispatching any read.
    fn stage(&mut self, pane: u64, key: &ChatKey, id: String, focus: bool) {
        let log = self.for_log(pane, key);
        log.picked = Some(id);
        log.scene_focus = focus;
    }

    /// The step picked in pane `pane`'s list of chat `key`.
    pub(crate) fn picked(&self, pane: u64, key: &ChatKey) -> Option<&str> {
        self.of(pane, key).and_then(|log| log.picked.as_deref())
    }

    /// Picks step `id` in pane `pane`'s list of chat `key`, as the list
    /// beside a run's transcript picks the step its run starts at.
    pub(crate) fn pick(&mut self, pane: u64, key: &ChatKey, id: &str) {
        let log = self.for_log(pane, key);
        if log.picked.as_deref() != Some(id) {
            log.picked = Some(id.to_owned());
        }
    }
}

impl Joined {
    fn join(&self, steps: &alfonso_core::wire::steps::Steps, key: &ChatKey) -> Counts {
        #[cfg(test)]
        self.joins.set(self.joins.get() + 1);
        Rc::new(step_log::joined_kept(steps.session_rows(&key.1), key))
    }
}

pub(crate) fn poll_counts(s: &mut App, wanted: HashSet<ChatKey>) -> bool {
    let wanted: HashSet<ChatKey> = wanted
        .into_iter()
        .filter(|key| !s.data.chat_elsewhere(key))
        .collect();
    let steps = Shown::peek(&s.data.steps);
    let joined = &mut Shown::quiet(&mut s.panes.step_log).0;
    let first = std::mem::take(joined.first_draw.get_mut());
    let gone: Vec<_> = joined
        .revisions
        .keys()
        .filter(|key| !wanted.contains(*key))
        .cloned()
        .collect();
    for key in gone {
        joined.revisions.remove(&key);
        ShownBy::quiet(&mut joined.by_chat).remove(&key);
        ShownBy::forget(&mut joined.by_chat, &key);
    }
    let mut changed = false;
    for key in wanted {
        if joined.revisions.get(&key) == Some(&steps.revision) {
            continue;
        }
        let counts = first
            .get(&key)
            .filter(|(revision, _)| *revision == steps.revision)
            .map_or_else(|| joined.join(steps, &key), |(_, counts)| counts.clone());
        joined.revisions.insert(key.clone(), steps.revision);
        ShownBy::apply_key(&mut joined.by_chat, &key, |held| {
            if held.get(&key) == Some(&counts) {
                return false;
            }
            held.insert(key.clone(), counts);
            changed = true;
            true
        });
    }
    changed
}

fn home(s: &App, agent: &str) -> Option<ChatKey> {
    s.data.chat_of(agent)
}

pub(crate) fn viewport(pane: u64, key: &ChatKey) -> String {
    format!("step-log-{pane}-{:?}", key)
}

/// [`viewport`] of any log. A quick session's pane has a number no other pane
/// is ever drawn under, so its key names no session.
fn log_viewport(pane: u64, log: &Log) -> String {
    match log {
        Log::Chat(key) => viewport(pane, key),
        Log::Quick(_) => format!("step-log-{pane}-quick"),
    }
}

/// The element inside the viewport `viewport` that holds the rows.
fn rows_key(viewport: &str) -> String {
    format!("{viewport}-rows")
}

fn row_key(pane: u64, id: &str) -> String {
    format!("step-log-row-{pane}-{id}")
}

pub(crate) fn head_key(pane: u64, id: &str) -> String {
    format!("step-log-head-{pane}-{id}")
}

pub(crate) fn row_has_focus(pane: u64, tx: &Tx) -> bool {
    tx.focused()
        .is_some_and(|key| key.starts_with(&format!("step-log-head-{pane}-")))
}

/// The step whose row has the keyboard.
fn focused_step(pane: u64, tx: &Tx) -> Option<String> {
    let head = head_key(pane, "");
    tx.focused()?.strip_prefix(&head).map(str::to_owned)
}

/// A step's row and body use the same message and token counts. A step of
/// a run's transcript opened from Analytics' Runs (`run`) names its sender
/// as that transcript's list of steps does ([`step_log::run_line`]).
pub(crate) fn step(
    s: &App,
    key: &Log,
    id: &str,
    run: bool,
    expanded: impl Fn(usize) -> bool,
) -> Option<(step_log::Line, Option<step_log::OpenedStep>)> {
    let chat = key.transcript(s)?;
    let (at, message) = step_log::steps_of(&chat.messages).find(|(_, m)| m.message_id == id)?;
    let Log::Chat(key) = key else {
        let line = step_log::line(&chat.messages, at, chat.in_turn(), None, s.zone())?;
        let body = step_log::held_details(message, &line, expanded);
        return Some((line, body));
    };
    let counts = s.panes.step_log.counts(s, &key.into());
    let counts = counts.get(&(key.clone(), id.into())).map(Arc::as_ref);
    let line = if run {
        step_log::run_line(&chat.messages, at, chat.in_turn(), counts, s.zone())
    } else {
        step_log::line(&chat.messages, at, chat.in_turn(), counts, s.zone())
    }?;
    let exact = s.data.exact_steps.of(key, id);
    let body = step_log::details(message, &line, counts, exact, expanded);
    Some((line, body))
}

fn open(s: &mut App, pane: u64, key: &Log, id: &str, name: &str, tx: &mut Tx) {
    let log = s
        .windows
        .get_mut(tx.window_key())
        .panes
        .step_log
        .for_log(pane, key);
    if log.picked.as_deref() != Some(id) {
        log.picked = Some(id.into());
    }
    preview::clear(s);
    match key {
        Log::Chat(key) => {
            crate::dialog::step::open(s, pane, key.clone(), id.into(), name.into(), tx);
        }
        Log::Quick(chat) => crate::dialog::step::open_quick(s, pane, chat, id, name, tx),
    }
}

/// The log the pane about `about` lists, while it has one.
fn log_of(s: &App, about: &About) -> Option<Log> {
    match about {
        About::Agent(agent) => home(s, agent).filter(|_| !s.sample()).map(Log::Chat),
        About::Quick(chat, _) => Some(Log::Quick(chat.clone())),
    }
}

pub(super) fn pane(s: &InWindow, pane: u64, about: &About, headed: bool) -> Option<Drawn> {
    let say = |why| {
        let component = Component::StepLog;
        Some(super::notice_headed(s, pane, component, why, headed))
    };
    let Some(key) = log_of(s, about) else {
        return say(&s.data.no_session(&about.key()));
    };
    let name = about.name(s, s.id())?;
    let (body, count) = match marked_rows(s, pane, &key, &name, None) {
        Ok(rows) => rows,
        Err(why) => return say(&why),
    };
    // The header counts the messages beside its title, as other panes count
    // theirs. The pane's group already names the agent whose log this is,
    // and each row's time shows the order.
    Some(Drawn {
        recessed: false,
        column: None,
        body,
        count: Some(count.to_string()),
        bare: false,
        trailing: None,
    })
}

/// The rows of a session's log, or the words in their place while there are none.
pub(super) fn session_rows(
    s: &InWindow,
    pane: u64,
    key: &ChatKey,
    name: &str,
) -> Result<(El, usize), String> {
    marked_rows(s, pane, &key.into(), name, None)
}

/// How the list of steps beside a run's transcript opened from Analytics'
/// Runs differs from a session's log: each step names its sender
/// ([`step_log::run_line`]), a line stands over the step where the
/// selected run starts, and the list opens with the picked step in sight.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct RunSteps {
    /// The message whose step the line stands over.
    pub at: String,
    /// The line's words.
    pub words: String,
}

/// [`session_rows`] beside a run's transcript, as `run` says.
pub(crate) fn run_rows(
    s: &InWindow,
    pane: u64,
    key: &ChatKey,
    name: &str,
    run: RunSteps,
) -> Result<(El, usize), String> {
    marked_rows(s, pane, &key.into(), name, Some(run))
}

fn marked_rows(
    s: &InWindow,
    pane: u64,
    key: &Log,
    name: &str,
    run: Option<RunSteps>,
) -> Result<(El, usize), String> {
    if key.chat().is_some_and(|key| s.data.chat_refused(key)) {
        return Err(transcript::NotReadable::WORDS.into());
    }
    let chat = key.transcript(s);
    // A quick session's steps stay shown while it can't be read; with none
    // held, the pane says that it can't be.
    if key.chat().is_none()
        && chat.is_none_or(|chat| step_log::steps_of(&chat.messages).next().is_none())
        && let Some(why) = super::out_of_reach(s, s.id())
    {
        return Err(why.to_owned());
    }
    let chat = chat.ok_or_else(|| step_log::READING_CHAT.to_owned())?;
    let at: Vec<_> = step_log::steps_of(&chat.messages)
        .map(|(at, _)| at)
        .collect();
    if let Some(why) = step_log::empty_line(!at.is_empty(), chat) {
        return Err(why);
    }
    let count = at.len();
    Ok((rows(s, pane, key.clone(), name, chat, at, run), count))
}

fn rows(
    s: &InWindow,
    pane: u64,
    key: Log,
    name: &str,
    chat: &transcript::Transcript,
    at: Vec<usize>,
    run: Option<RunSteps>,
) -> El {
    let window = s.id();
    // A row shows its step's time alone under a line naming the step's day,
    // so the rows are built again when today becomes another day.
    let today = alfonso_core::panes::room::day_of(s.fleet_model().now, s.zone());
    let version = (
        key.clone(),
        chat.revision(),
        name.to_owned(),
        today,
        run.clone(),
    );
    let count = at.len();
    let at = Arc::new(at);
    let by_key = at.clone();
    let keys = key.clone();
    let build = key.clone();
    let seen = key.clone();
    let name = Rc::<str>::from(name);
    let scroller = log_viewport(pane, &key);
    let room = rune::memo::layout_size(&scroller);
    let width = room
        .or_else(|| super::body_room(pane))
        .map_or(0., |size| size[0]);
    let counts = s.panes.step_log.counts(s, &key);
    let run_line = run.clone();
    // Beside a run's transcript a day's line shows only where the run's
    // session runs over more than one day, at each day it starts: a
    // session of one day needs no line to say which day each step is.
    let several_days = run.is_none() || {
        let zone = s.zone();
        let mut days = at
            .iter()
            .filter_map(|&message| chat.messages.get(message)?.created_at_ms)
            .filter_map(|ms| alfonso_core::panes::room::day_of(ms, zone));
        let first = days.next();
        days.any(|day| Some(day) != first)
    };
    // The list builds its rows while it is laid out, after the pane has
    // returned, so the step that shows its wash is settled here, where the
    // pane notices the keyboard coming and going. The step the arrows or a
    // press reached shows its wash only while the pane holds the keyboard.
    let ring = super::ringed(
        s,
        pane,
        s.window()
            .panes
            .step_log
            .of(pane, &key)
            .and_then(|log| log.picked.clone()),
    );
    let list = col()
        .key(rows_key(&scroller))
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            LOG_ROW + 1.,
            move |s: &App, row| {
                let id = keys
                    .transcript(s)
                    .and_then(|chat| chat.messages.get(by_key[row]))
                    .map(|message| row_key(pane, &message.message_id))
                    .unwrap_or_default();
                Cow::Owned(id)
            },
            move |s: &App, row| {
                let Some(chat) = build.transcript(s) else {
                    return el();
                };
                let message_at = at[row];
                let Some(message) = chat.messages.get(message_at) else {
                    return el();
                };
                let id = &message.message_id;
                let counts = build
                    .chat()
                    .and_then(|key| counts.get(&(key.clone(), id.clone())))
                    .map(Arc::as_ref);
                let (messages, in_turn, zone) = (&chat.messages, chat.in_turn(), s.zone());
                let line = match &run_line {
                    Some(_) => step_log::run_line(messages, message_at, in_turn, counts, zone),
                    None => step_log::line(messages, message_at, in_turn, counts, zone),
                };
                let Some(line) = line else {
                    return el();
                };
                let around = draw::Around {
                    pane,
                    key: &build,
                    id,
                    p: &s.palette,
                };
                #[cfg(test)]
                {
                    let built = &s.panes.step_log.0.built_rows;
                    built.set(built.get() + 1);
                }
                let day = several_days
                    .then(|| {
                        let now = s.fleet_model().now;
                        step_log::day_line(&chat.messages, message_at, now, s.zone())
                    })
                    .flatten();
                let step = draw::render_row(
                    line,
                    &around,
                    name.clone(),
                    ring.as_ref() == Some(id),
                    width,
                );
                let marked = run_line
                    .as_ref()
                    .filter(|run| run.at == *id)
                    .map(|run| draw::run_divider(run.words.clone(), &s.palette));
                match (day, marked) {
                    (None, None) => step,
                    (day, marked) => col()
                        .w_full()
                        .children(day.map(|day| draw::day_line(day, &s.palette)))
                        .children(marked.map(|line| {
                            el().w_full()
                                .px(GUTTER)
                                .pt(crate::ui::scale::S16)
                                .pb(crate::ui::scale::S6)
                                .child(line)
                        }))
                        .child(step),
                }
            },
        )
        .virtual_rows_version(version)
        // The list builds every row it shows as the reader scrolls, so
        // there is no need to lay out extra steps on every key press.
        // Set the reach explicitly: otherwise Rune keeps at least 32 rows
        // built when the log rests at its end.
        .virtual_overscan(0.0, 0.0)
        .on_visible_rows(move |s: &mut App, visible| {
            // A window that has just closed can still lay out its last frame.
            if s.windows
                .live_mut(window)
                .is_some_and(|own| own.panes.step_log.saw(pane, &seen, visible.start, count))
            {
                s.wake_for_poll();
            }
            false
        });
    // A short log leaves its unused room above the rows; beside a run's
    // transcript, below them, so its steps start under its caption.
    let laid = if run.is_some() {
        col().w_full().child(list)
    } else {
        let height = room.map_or(0., |[_, h]| h);
        col().min_h(height).justify_end().child(list)
    };
    let (page, _) = s.pane_chat_key(s.id(), pane);
    let scope = scroller.clone();
    let scope_of_rows = scroller.clone();
    let upward = scope.clone();
    let ends = matches!(key, Log::Quick(_)).then(|| key.clone());
    let scroller = col()
        .key(scroller)
        .w_full()
        .grow(1.)
        .shrink()
        .min_h(0.)
        .scroll(ScrollSpec::stick_bottom())
        .on_wheel(move |s: &mut App, ev: rune::WheelEvent, tx| {
            if ev.dy > 0. && !ev.momentum && !ev.touch && s.windows.has(tx.window_key()) {
                s.resume_history(tx.window_key(), &upward);
            }
            false
        })
        .on_at_bottom_if(move |s: &mut App, at| {
            // A window that has just closed can still lay out its last frame.
            if s.windows.has(window) {
                match &ends {
                    // Where it stands is only for Back: no draw reads it.
                    Some(log) => {
                        Shown::quiet(&mut s.windows.get_mut(window).panes.step_log)
                            .for_log(pane, log)
                            .away = !at;
                    }
                    None => s.note_chat_position(window, &page, &scope, at),
                }
            }
            false
        })
        .child(laid);
    // Beside a run's transcript the list opens with its picked step in
    // sight, not at its end: the step the run starts at, or the one the
    // person picked before the list was last shown.
    let scroller = if run.is_some() {
        let (picked, scope) = (key.clone(), scope_of_rows);
        scroller.on_mount(move |s: &mut App, tx: &mut Tx| {
            if !s.windows.has(window) {
                return;
            }
            let picked = s
                .windows
                .get(window)
                .panes
                .step_log
                .of(pane, &picked)
                .and_then(|log| log.picked.clone());
            if let Some(id) = picked {
                tx.scroll_into_view_in(scope.clone(), row_key(pane, &id));
            }
        })
    } else {
        scroller
    };
    if s.window()
        .panes
        .step_log
        .of(pane, &key)
        .is_some_and(|log| log.scene_focus)
    {
        scroller.on_layout_tx(move |s: &mut App, _, tx| {
            if let Some(own) = s.windows.live_mut(window) {
                own.panes.step_log.for_log(pane, &key).scene_focus = false;
                crate::ui::focus(tx, pane_key(pane));
            }
        })
    } else {
        scroller
    }
}

pub(super) fn key(s: &mut App, pane: u64, about: &About, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(chat_key) = log_of(s, about) else {
        return false;
    };
    if chat_key.transcript(s).is_none() {
        return false;
    }
    let picked = s
        .windows
        .get(tx.window_key())
        .panes
        .step_log
        .of(pane, &chat_key)
        .and_then(|log| log.picked.clone());
    if Keybind::new("mod+alt+c").matches_tx(ev, tx) {
        if let Some(id) = picked {
            crate::panes::document::copy_text(s, id, tx);
        }
        return true;
    }
    if ev.mods != Mods::default() {
        return false;
    }
    let by = match &ev.key {
        Key::Up | Key::Left => -1,
        Key::Down | Key::Right => 1,
        Key::Home => isize::MIN,
        Key::End => isize::MAX,
        Key::Text(letter) if matches!(letter.as_str(), "h" | "k") => -1,
        Key::Text(letter) if matches!(letter.as_str(), "j" | "l") => 1,
        Key::PageUp | Key::PageDown => {
            if ev.key == Key::PageUp {
                s.resume_history(tx.window_key(), &log_viewport(pane, &chat_key));
            }
            tx.scroll_page(
                log_viewport(pane, &chat_key),
                if ev.key == Key::PageUp { -1 } else { 1 },
            );
            return true;
        }
        Key::Text(key) if key == " " => {
            tx.scroll_page(log_viewport(pane, &chat_key), 1);
            return true;
        }
        Key::Enter => {
            // A focused control keeps its own Return action.
            if tx.focused().is_some_and(|focus| focus != pane_key(pane)) && !row_has_focus(pane, tx)
            {
                return false;
            }
            // An Alfonso the fleet no longer lists has no name to open under.
            if matches!(about, About::Agent(agent) if s.agent(agent).is_none()) {
                return false;
            }
            let Some(name) = about.name(s, tx.window_key()) else {
                return false;
            };
            open_picked_in(s, pane, &chat_key, &name, tx);
            return true;
        }
        _ => return false,
    };
    if by < 0 {
        s.resume_history(tx.window_key(), &log_viewport(pane, &chat_key));
    }
    move_pick_in(s, pane, &chat_key, by, tx);
    true
}

/// Opens the step picked in the session shown.
pub(crate) fn open_picked(s: &mut App, pane: u64, key: &ChatKey, name: &str, tx: &mut Tx) {
    open_picked_in(s, pane, &key.into(), name, tx);
}

fn open_picked_in(s: &mut App, pane: u64, key: &Log, name: &str, tx: &mut Tx) {
    let Some(id) = s
        .windows
        .get(tx.window_key())
        .panes
        .step_log
        .of(pane, key)
        .and_then(|log| log.picked.clone())
        .or_else(|| focused_step(pane, tx))
    else {
        return;
    };
    open(s, pane, key, &id, name, tx);
}

/// Moves the pick within the session shown and brings that row into sight.
pub(crate) fn move_pick(s: &mut App, pane: u64, key: &ChatKey, by: isize, tx: &mut Tx) {
    move_pick_in(s, pane, &key.into(), by, tx);
}

fn move_pick_in(s: &mut App, pane: u64, key: &Log, by: isize, tx: &mut Tx) {
    let Some(chat) = key.transcript(s) else {
        return;
    };
    let picked = s
        .windows
        .get(tx.window_key())
        .panes
        .step_log
        .of(pane, key)
        .and_then(|log| log.picked.as_ref());
    let ids: Vec<_> = step_log::steps_of(&chat.messages)
        .map(|(_, m)| &m.message_id)
        .collect();
    if let Some(last) = ids.len().checked_sub(1) {
        let current = picked.and_then(|id| ids.iter().position(|other| *other == id));
        let next = match (by, current) {
            (isize::MIN, _) => 0,
            (isize::MAX, _) => last,
            (by, Some(at)) => at.saturating_add_signed(by).min(last),
            (by, None) if by > 0 => 0,
            (_, None) => last,
        };
        let id = ids[next].clone();
        crate::ui::focus(tx, pane_key(pane));
        tx.scroll_into_view_in(log_viewport(pane, key), row_key(pane, &id));
        let own = &mut s.windows.get_mut(tx.window_key()).panes.step_log;
        own.for_log(pane, key).picked = Some(id);
    }
}
