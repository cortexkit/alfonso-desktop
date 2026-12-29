//! A session's chat as a virtual list of steps: an Alfonso's home, or a quick
//! session. The steps are the messages of the chat's list ([`stand`] says which
//! part of it).

use std::{
    borrow::Cow,
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
};

use alfonso_chat::list::messages::Messages;
use alfonso_chat::list::shown::Edge;
use alfonso_core::step_log;
use alfonso_core::wire::quick_chat::QuickChatKey;
use alfonso_core::wire::transcript::Key as ChatKey;
use rune::{El, GrowthSpec, Key, KeyEvent, Keybind, Mods, ScrollSpec, Tx, col, el};

use super::{About, Drawn};
use crate::holder::pane_key;
use crate::shown::{Shown, ShownBy};
use crate::source::chat_messages::Around;
use crate::state::{App, InWindow, Which};
use crate::views::Component;

pub(crate) mod draw;
pub(crate) mod preview;
pub(crate) mod scene;
pub(crate) mod stand;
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

pub(crate) use stand::{Sight, Stand, say_reads, settle};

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

/// The steps a log lists, for one draw.
pub(crate) struct Steps<'a> {
    pub(crate) messages: &'a Messages,
    pub(crate) in_turn: bool,
}

impl Log {
    /// The name the chat's list goes by. A quick session's has its computer.
    pub(crate) fn listed(&self) -> ChatKey {
        match self {
            Self::Chat(key) => key.clone(),
            Self::Quick(chat) => chat.listed(),
        }
    }

    /// The steps of the part of the chat that `around` names, as far as the app
    /// holds them. None of a chat that no app may read.
    pub(crate) fn steps<'a>(&self, s: &'a App, around: &Around) -> Option<Steps<'a>> {
        let chat = self.listed();
        if s.data.chat_list_is_forbidden(&chat) {
            return None;
        }
        Some(Steps {
            messages: s.data.messages(&chat, around.as_deref())?,
            in_turn: s.data.told_in_turn(&chat),
        })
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
    stand: Stand,
    /// The step a run's list was opened at, once it began to go there.
    went: Option<String>,
    sight: Option<Sight>,
    /// Whether the list is scrolled away from its end.
    away: bool,
    scene_focus: bool,
}

impl PaneLog {
    fn new(log: Log) -> Self {
        Self {
            log,
            picked: None,
            stand: Stand::default(),
            went: None,
            sight: None,
            away: false,
            scene_focus: false,
        }
    }
}

impl State {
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

    /// Which part of its chat the log in `pane` shows.
    pub(crate) fn around(&self, pane: u64, log: &Log) -> Around {
        let held = self.of(pane, log);
        held.and_then(|held| held.stand.around().clone())
    }

    /// The rows in sight now. True when the log has something else to say of
    /// what it reads.
    fn saw(&mut self, pane: u64, log: &Log, sight: Option<Sight>) -> bool {
        let held = self.for_log(pane, log);
        let changed = held.sight != sight;
        held.sight = sight;
        changed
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
    (key, around): (&Log, &Around),
    id: &str,
    run: bool,
    expanded: impl Fn(usize) -> bool,
) -> Option<(step_log::Line, Option<step_log::OpenedStep>)> {
    let Steps { messages, in_turn } = key.steps(s, around)?;
    let all = messages.all();
    let (at, message) = step_log::steps_of(all).find(|(_, m)| m.message_id == id)?;
    let Log::Chat(key) = key else {
        let line = step_log::line(all, at, in_turn, None, s.zone())?;
        let exact = s.data.exact_steps.of(&key.listed(), id);
        let body = step_log::held_details(message, &line, exact, expanded);
        return Some((line, body));
    };
    let counts = s.panes.step_log.counts(s, &key.into());
    let counts = counts.get(&(key.clone(), id.into())).map(Arc::as_ref);
    let line = if run {
        step_log::run_line(all, at, in_turn, counts, s.zone())
    } else {
        step_log::line(all, at, in_turn, counts, s.zone())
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

/// Whether any message of the Fonso's session was read.
pub(super) fn lists_any(s: &InWindow, agent: &alfonso_core::model::Agent) -> bool {
    let home = home(s, &agent.id);
    home.and_then(|chat| s.data.messages(&chat, None))
        .is_some_and(|messages| !messages.all().is_empty())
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
    let (body, count) = match marked_rows(s, pane, &key, &name, Place::Pane) {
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

/// The rows of a session's log beside its transcript, from the top of their
/// place, or the words in their place while there are none.
pub(super) fn session_rows(
    s: &InWindow,
    pane: u64,
    key: &ChatKey,
    name: &str,
) -> Result<(El, usize), String> {
    marked_rows(s, pane, &key.into(), name, Place::Beside(None))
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
    marked_rows(s, pane, &key.into(), name, Place::Beside(Some(run)))
}

/// Where a list of steps stands.
enum Place {
    /// In a pane of its own, where a log shorter than the pane stands at its
    /// bottom, as a chat does.
    Pane,
    /// Beside a transcript, under the side's tabs, where a list starts at the
    /// top as the other tab does. A run's says where its run starts.
    Beside(Option<RunSteps>),
}

fn marked_rows(
    s: &InWindow,
    pane: u64,
    key: &Log,
    name: &str,
    place: Place,
) -> Result<(El, usize), String> {
    let why = || s.data.chat_list_words(&key.listed());
    let held = s.window().panes.step_log.of(pane, key);
    let around = held.and_then(|held| held.stand.around().clone());
    let steps = key.steps(s, &around);
    let at: Vec<usize> = steps.iter().flat_map(|steps| places(steps)).collect();
    // A quick session's steps stay shown while it can't be read; with none
    // held, the pane says that it can't be.
    if key.chat().is_none()
        && at.is_empty()
        && let Some(why) = super::out_of_reach(s, s.id())
    {
        return Err(why.to_owned());
    }
    let is_read = steps
        .as_ref()
        .is_some_and(|steps| steps.messages.above() != Edge::Unknown);
    let steps = steps.filter(|_| !at.is_empty());
    let Some(steps) = steps else {
        return Err(step_log::empty_line(why(), is_read));
    };
    // The end of the chat isn't where the list opens, so it isn't shown on
    // the way.
    if held.is_some_and(|held| held.stand.goes()) {
        return Err(step_log::empty_line(why(), false));
    }
    let count = at.len();
    let (from_top, run) = match place {
        Place::Pane => (false, None),
        Place::Beside(run) => (true, run),
    };
    let shows = Shows {
        key: key.clone(),
        around,
        run,
        from_top,
    };
    Ok((rows(s, pane, shows, name, steps, at), count))
}

/// The first row of a list that older steps are still to join. The line that
/// names its day can go or come with the step that joins above it, so the row
/// changes its height. The rows below it are the ones that stay where they are.
pub(crate) fn holds_no_place(row: El) -> El {
    row.no_scroll_anchor()
}

/// Where the steps stand among the messages.
fn places<'a>(steps: &Steps<'a>) -> impl Iterator<Item = usize> + use<'a> {
    step_log::steps_of(steps.messages.all()).map(|(at, _)| at)
}

/// Which steps a list shows, and how.
struct Shows {
    key: Log,
    around: Around,
    run: Option<RunSteps>,
    /// Whether a list shorter than its place starts at the top of it.
    from_top: bool,
}

fn rows(
    s: &InWindow,
    pane: u64,
    Shows {
        key,
        around,
        run,
        from_top,
    }: Shows,
    name: &str,
    Steps { messages, in_turn }: Steps<'_>,
    at: Vec<usize>,
) -> El {
    let window = s.id();
    let held = messages.all();
    // A row shows its step's time alone under a line naming the step's day,
    // so the rows are built again when today becomes another day.
    let today = alfonso_core::panes::room::day_of(s.fleet_model().now, s.zone());
    let version = (
        (key.clone(), around.clone()),
        (messages.version(), in_turn),
        name.to_owned(),
        today,
        run.clone(),
    );
    let count = at.len();
    let at = Arc::new(at);
    let by_key = at.clone();
    let by_sight = at.clone();
    let keys = (key.clone(), around.clone());
    let build = (key.clone(), around.clone());
    let seen = (key.clone(), around);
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
            .filter_map(|&message| held.get(message)?.created_at_ms)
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
                let (key, around) = &keys;
                let id = key
                    .steps(s, around)
                    .and_then(|steps| steps.messages.all().get(by_key[row]))
                    .map(|message| row_key(pane, &message.message_id))
                    .unwrap_or_default();
                Cow::Owned(id)
            },
            move |s: &App, row| {
                let (build, around) = &build;
                let Some(steps) = build.steps(s, around) else {
                    return el();
                };
                let messages = steps.messages.all();
                let message_at = at[row];
                let Some(message) = messages.get(message_at) else {
                    return el();
                };
                let id = &message.message_id;
                let counts = build
                    .chat()
                    .and_then(|key| counts.get(&(key.clone(), id.clone())))
                    .map(Arc::as_ref);
                let zone = s.zone();
                let line = match &run_line {
                    Some(_) => step_log::run_line(messages, message_at, in_turn, counts, zone),
                    None => step_log::line(messages, message_at, in_turn, counts, zone),
                };
                let Some(line) = line else {
                    return el();
                };
                let around = draw::Around {
                    time: &|_| None,
                    pane,
                    key: build,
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
                        step_log::day_line(messages, message_at, now, s.zone())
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
                let whole = match (day, marked) {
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
                };
                match row == 0 && steps.messages.above() == Edge::More {
                    true => holds_no_place(whole),
                    false => whole,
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
            let (log, around) = &seen;
            let steps = log.steps(s, around);
            let sight = steps.and_then(|steps| Sight::new(steps.messages, &by_sight, &visible));
            // A window that has just closed can still lay out its last frame.
            if s.windows
                .live_mut(window)
                .is_some_and(|own| Shown::quiet(&mut own.panes.step_log).saw(pane, log, sight))
            {
                s.wake_for_poll();
            }
            false
        });
    // The unused room of a short log stands above its rows in a pane of its
    // own, and below them beside a transcript. A longer one follows its
    // newest step in both.
    let laid = if from_top {
        col().w_full().child(list)
    } else {
        let height = room.map_or(0., |[_, h]| h);
        col().min_h(height).justify_end().child(list)
    };
    let scope_of_rows = scroller.clone();
    let ends = key.clone();
    // Where the chat goes on below the rows, their end is no place to rest at:
    // the steps that come there must not carry the list along.
    let scrolls = match messages.below() {
        Edge::More => ScrollSpec::default(),
        _ => ScrollSpec::stick_bottom(),
    };
    let scroller = col()
        .key(scroller)
        .w_full()
        .grow(1.)
        .shrink()
        .min_h(0.)
        .scroll(scrolls)
        .on_at_bottom_if(move |s: &mut App, at| {
            // A window that has just closed can still lay out its last frame.
            if s.windows.has(window) {
                // Where it stands is only for Back: no draw reads it.
                Shown::quiet(&mut s.windows.get_mut(window).panes.step_log)
                    .for_log(pane, &ends)
                    .away = !at;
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
    let around = around_in(s, tx.window_key(), pane, &chat_key);
    if chat_key.steps(s, &around).is_none() {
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
    move_pick_in(s, pane, &chat_key, by, tx);
    true
}

/// Which part of its chat the log in `pane` shows.
pub(crate) fn around_in(s: &App, window: impl Which, pane: u64, key: &Log) -> Around {
    s.windows.get(window).panes.step_log.around(pane, key)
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
    let around = around_in(s, tx.window_key(), pane, key);
    let Some(steps) = key.steps(s, &around) else {
        return;
    };
    let picked = s
        .windows
        .get(tx.window_key())
        .panes
        .step_log
        .of(pane, key)
        .and_then(|log| log.picked.as_ref());
    let ids: Vec<_> = step_log::steps_of(steps.messages.all())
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
