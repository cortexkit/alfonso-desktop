//! Runs the reads and the exact command requests admitted for Magic Context.

mod notes;
mod removed;
pub(crate) use removed::delete::declared as leftovers_declared;
pub(crate) use removed::for_review as look_for_removed;
pub(crate) mod simulator;
mod storyboard;

use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};

use alfonso_core::{
    magic_context::{
        SceneFocus,
        dispatch::{
            CommandHold, CommandRead, Control, HoldTick, ListRead, MountedRead, MountedReads,
            Target,
        },
        dreamer,
        memories::{
            BulkAction, PageKey, PageRead, PageStep, Paged, SEARCH_PAUSE, Took, detail_actions,
        },
        panes::REFUSED_THERE,
        place::{Action, Destination, TITLE, Tab, workspaces_unlisted},
        scene_focus,
        watch::{Subscription, Watch, WatchAction, WatchView},
    },
    panes::notes::Home,
    wire::{
        self, Op,
        ask_again::AskAgain,
        commands::{self, AppPreviewRequest, AppRunRequest, Commands, PreviewRead},
        conn::{Conn, PairedError, PairedFailure, Write},
        context::{self, SessionMoves, SessionRef, WatchChange, WatchNotice},
        memories::{self, MemoryFilter, Owner, Paging},
    },
};
use rune::{Tx, WakeKey};
use serde_json::Value;
use subc_client_rs::CallError;

use crate::{
    magic_context::home::{self as whereabouts, MemoryHome},
    shared_clock,
    shown::Shown,
    state::{
        App,
        magic_context::{Line, PaneFilter, PaneLine, PaneQuery, Place, Seen, Slot, TabLine},
        window::{MagicView, Windows},
    },
};

use super::{Data, Live, Out};
use crate::state::{Which, WindowId, add_new};
use alfonso_core::views::Component;

/// Each window's one wake for the next memory of a run's details that
/// couldn't be read. Any number no other wake in the window uses.
const WAKE: WakeKey = WakeKey::new(0x4D43_5255_4E4D_454D);
/// The same for the end of a pause in typing into one of its searches.
const SEARCH_WAKE: WakeKey = WakeKey::new(0x4D43_5345_4152_4348);
const MEMORY_FILTER_WAKE: WakeKey = WakeKey::new(0x4D43_4649_4C54_4552);
const MEMORY_FADE_DELAY: f64 = 0.12;

#[derive(Default)]
pub(super) struct Driver {
    watch: Watch,
    stream: Option<tokio::task::JoinHandle<()>>,
    one_stream: Arc<tokio::sync::Mutex<()>>,
    /// What each window that shows the Magic Context page shows of it, each
    /// once: the watch and the reads cover them all.
    scopes: Vec<Scope>,
    wanted: MountedReads,
    /// The paired computers Alfonsos were on when last looked, each with the
    /// name of its place then ([`places_in_use`]).
    places: Vec<(String, String)>,
    sent: Vec<MountedRead>,
    opening: Vec<MountedRead>,
    due: Vec<MountedRead>,
    arrived: Vec<Arrival>,
    notices: Vec<(u64, WatchNotice)>,
    generation: Option<u64>,
    sessions: Vec<SessionRef>,
    /// The write controls each window shows, with the previews each asks.
    plans: Vec<(WindowId, BTreeMap<Slot, Plan>)>,
    /// The hold each window has on one of its write controls, by the window
    /// it started in: each is timed by that window's own poll, and two
    /// windows can each hold one at once.
    holds: Vec<Held>,
    pane_projects: Vec<String>,
    pane_pages: Vec<MountedRead>,
    run_memory_reads: Vec<u64>,
    /// The memories of a run's details whose read failed, and when each goes
    /// again, on the clock all windows share.
    run_memory_again: AskAgain<u64, f64>,
    simulator: simulator::Driver,
    removed: removed::Driver,
    /// The words typed into a search that it doesn't look for yet.
    typing: Vec<Typing>,
    #[cfg(test)]
    pub(super) calls: Option<Calls>,
    /// Which recorded answers a test holds back, to hand in later and out
    /// of order ([`hold_answers`], [`release_held`]).
    #[cfg(test)]
    hold: Option<Hold>,
    #[cfg(test)]
    held_back: Vec<Arrival>,
}

#[cfg(test)]
pub(crate) type Calls = Box<dyn FnMut(Op, Value) -> Option<Vec<u8>>>;
/// Which recorded answers a test holds back.
#[cfg(test)]
type Hold = Box<dyn Fn(Op, &Value) -> bool>;

/// Words in a search field of `window`, which take effect at `at` on the
/// windows' clock unless the person types on.
struct Typing {
    window: WindowId,
    /// The Memories pane whose search it is, or none for the page's.
    pane: Option<(String, u64)>,
    words: String,
    at: f64,
}

#[derive(PartialEq, Eq)]
struct Scope {
    you: bool,
    project: Option<String>,
    /// The projects whose rows are in sight in its menu.
    rows: Vec<String>,
    /// The workspace it shows, or the one its project is in.
    workspace: Option<String>,
    /// The workspaces whose rows are in sight in its menu.
    workspace_rows: Vec<String>,
}

impl Driver {
    #[cfg(test)]
    pub(super) fn holds_watch(&self) -> bool {
        self.stream.is_some()
    }
}

enum Token {
    Read(MountedRead),
    /// A memory list page, with the windows whose answered bulk run waits
    /// for this read to see which picks it archived.
    Page(MountedRead, PageRead, Vec<(WindowId, String)>),
    /// A write control's command list, preview or run, for the window
    /// whose control it is.
    List(WindowId, Slot, ListRead),
    Preview(WindowId, Slot, PreviewRead),
    Run(WindowId, Slot, Box<AppRunRequest>),
    RunMemory {
        project: String,
        id: u64,
    },
    PanePage(MountedRead),
    Notes(Home, Option<String>),
    /// A memory's words, for a row of the Simulator tab, from the paired
    /// computer that has it or from this one.
    Words(Option<Home>, u64),
    /// Every project Magic Context keeps something of.
    Projects,
    /// The names of the removed projects.
    RemovedNames,
    Leftovers(removed::delete::Read),
    LeftoversRun(WindowId, u64, Box<AppRunRequest>),
}

struct Arrival(Token, Result<Vec<u8>, CallError>);

impl Token {
    fn wire(&self) -> (Op, Value) {
        match self {
            Self::Read(read) => (read.op, read.params.clone()),
            Self::Page(_, page, _) => {
                let read = page.read();
                (read.op(), read.params().clone())
            }
            Self::List(_, _, read) => (Op::OccipitalCommandsList, value(&read.request)),
            Self::Preview(_, _, read) => (Op::OccipitalCommandsPreview, value(&read.params)),
            Self::Run(_, _, run) | Self::LeftoversRun(_, _, run) => {
                (Op::OccipitalCommandsRun, value(run))
            }
            Self::RunMemory { id, .. } => (Op::McMemoriesGet, serde_json::json!({"id": id})),
            Self::PanePage(read) => (read.op, read.params.clone()),
            Self::Words(_, id) => (Op::McMemoriesGet, simulator::words_params(*id)),
            Self::Projects => {
                let read = memories::projects();
                (read.op(), read.params().clone())
            }
            Self::RemovedNames => {
                let request = wire::projects::removed::removed();
                (request.op(), request.params().clone())
            }
            Self::Leftovers(read) => {
                let request = read.request();
                (request.op(), request.params().clone())
            }
            Self::Notes(home, cursor) => {
                let read = home.read(cursor.clone());
                (read.op(), read.params().clone())
            }
        }
    }
}

fn value(params: &impl serde::Serialize) -> Value {
    serde_json::to_value(params).expect("command parameters encode")
}

fn send(s: &mut App, token: Token) {
    let (op, params) = token.wire();
    #[cfg(test)]
    if let Some(calls) = &mut s.data.magic_context_driver.calls {
        if let Some(body) = calls(op, params.clone()) {
            let driver = &mut s.data.magic_context_driver;
            let arrival = Arrival(token, Ok(body));
            if driver.hold.as_ref().is_some_and(|hold| hold(op, &params)) {
                driver.held_back.push(arrival);
            } else {
                driver.arrived.push(arrival);
                s.wake_for_poll();
            }
        }
        return;
    }
    let Some(live) = s.live.as_ref() else {
        return;
    };
    if matches!(token, Token::Leftovers(_) | Token::LeftoversRun(..)) {
        let out = live.out.clone();
        let consumer = live.consumer.get().cloned();
        live.launch(async move {
            use wire::projects::removal::reads;
            let answer = match (&token, consumer) {
                (Token::Leftovers(read), Some(consumer)) => {
                    reads::Here::new(consumer, read.epoch())
                        .read(&read.request())
                        .await
                }
                (Token::LeftoversRun(_, epoch, _), Some(consumer)) => {
                    removed::delete::call_once(&consumer, *epoch, &params).await
                }
                _ => Err(reads::another_connection()),
            };
            out.change(move |data| {
                data.magic_context_driver
                    .arrived
                    .push(Arrival(token, answer))
            });
        });
        return;
    }
    let via = match route(s, &token) {
        None => live.here_conn().map(Via::Read),
        Some(home) => there(live, &mut s.data, &home, op),
    };
    let out = live.out.clone();
    let Some(via) = via else {
        // The computer can't be reached the way the control or the list was
        // shown for: the answer is a failure, so the read or run isn't left
        // waiting for an answer that never comes.
        if route(s, &token).is_some() {
            let failed = PairedError::NotSent(PairedFailure::CannotBeReached).into();
            out.change(move |data| {
                data.magic_context_driver
                    .arrived
                    .push(Arrival(token, Err(failed)))
            });
        }
        return;
    };
    let moves = match &via {
        Via::Read(conn) if matches!(op, Op::McNotesPage | Op::McFactsPage) => {
            Some(s.data.context_moves.on(conn))
        }
        _ => None,
    };
    live.launch(async move {
        let mut options = wire::call_options();
        if op == Op::OccipitalCommandsRun {
            options.timeout = commands::RUN_TIMEOUT;
        }
        let answered = match (&via, moves) {
            (Via::Read(conn), Some(moves)) => {
                moves.read(conn, op, params).await.map(|(body, _)| body)
            }
            (Via::Read(conn), None) => conn.call(op, &params, options).await,
            (Via::Write(write), _) => write.call(op, &params, options).await,
        };
        out.change(move |data| {
            data.magic_context_driver
                .arrived
                .push(Arrival(token, answered))
        });
    });
}

/// How a token is sent: a read over a connection, or a command run as a
/// write that keeps to one connection.
enum Via {
    Read(Conn),
    Write(Write),
}

/// Sends `request` as the run of a note's control in Notes pane `pane` of
/// window `window`, as a press the gate let through does.
#[cfg(test)]
pub(crate) fn run_note(s: &mut App, window: WindowId, pane: u64, request: AppRunRequest) {
    send(s, Token::Run(window, Slot::Note(pane), Box::new(request)));
}

/// The paired computer a read goes to, by the home of the Alfonso it is
/// for.
fn home_there(read: &MountedRead) -> Option<Home> {
    Some(Home {
        place: Some(read.place.clone()?),
        project: read.owner.as_ref()?.owner.clone()?,
        session: read.session.clone()?,
        // The link says where the read goes. Only a list of notes is looked
        // up by its computer.
        computer: None,
    })
}

/// The home chat of the Alfonso a token is for, when that is read from a
/// paired computer: its notes and their commands go there, and so do the
/// reads of its memories and upkeep. Every other token goes to this
/// computer.
fn route(s: &App, token: &Token) -> Option<Home> {
    let home = match token {
        Token::Read(read) | Token::PanePage(read) => home_there(read),
        Token::Words(home, _) => home.clone(),
        Token::Notes(home, _) => Some(home.clone()),
        Token::List(window, Slot::Note(pane), _)
        | Token::Preview(window, Slot::Note(pane), _)
        | Token::Run(window, Slot::Note(pane), _) => crate::magic_context::notes::shown(s, *window)
            .into_iter()
            .find(|(shown, _)| shown == pane)
            .map(|(_, home)| home),
        _ => None,
    };
    home.filter(|home| home.place.is_some())
}

/// The connection to the paired computer that holds the Alfonso whose home
/// is `home`, while it is still read over the link `home` names: a write
/// for a command run, a read for anything else.
fn there(live: &Live, data: &mut Data, home: &Home, op: Op) -> Option<Via> {
    let key = (home.session.harness.clone(), home.session.session.clone());
    let agent = data.chat_agent(&key)?.to_owned();
    if crate::magic_context::notes::place(data, &agent) != home.place {
        return None;
    }
    if op == Op::OccipitalCommandsRun {
        live.write_to(data, &agent).map(Via::Write)
    } else {
        live.reach(data, &agent)
            .map(|reached| Via::Read(reached.conn))
    }
}

fn connected(s: &App) -> bool {
    #[cfg(test)]
    if s.data.magic_context_driver.calls.is_some() {
        return true;
    }
    s.live.as_ref().and_then(Live::here_conn).is_some()
}

/// Whether the window `which` shows the Magic Context page.
pub(crate) fn visible(s: &App, which: impl Which) -> bool {
    s.view_of(which).id == TITLE
}

/// Whether the Magic Context page is in sight in any open window.
fn page_in_sight(s: &App) -> bool {
    !page_windows(s).is_empty()
}

/// Every open window that shows the Magic Context page with no quick session
/// over it, in the order the windows were opened.
fn page_windows(s: &App) -> Vec<WindowId> {
    s.windows
        .ids()
        .into_iter()
        .filter(|&window| visible(s, window) && !s.covered(window))
        .collect()
}

/// The window `window`'s own view, read without making it a dependency of
/// whatever runs this: only the poll and handlers read it this way.
fn view_of(s: &App, window: WindowId) -> &MagicView {
    Shown::peek(&s.windows.get(window).magic)
}

fn mounted<T: serde::de::DeserializeOwned>(owner: Owner, read: &memories::Read<T>) -> MountedRead {
    MountedRead::from_read(read, owner, None)
}

fn add_project(reads: &mut Vec<MountedRead>, id: &str, attention: bool) {
    let owner = Destination::Project(id.into()).owner();
    reads.push(mounted(owner.clone(), &memories::stats(owner.clone())));
    if attention {
        reads.push(mounted(owner, &memories::dreamer_status(id)));
    }
}

fn memory_page(view: &MagicView, category: &str) -> MountedRead {
    let mut key = view.memories.key().clone();
    key.category = Some(category.to_owned());
    mounted(key.owner.clone(), &key.read(Paging::default()))
}

/// A search needs every category because the counts do not say what matches.
/// For status and category changes, only read enough to fill the first view.
/// An empty answer uses no room, so the first view can reach the next kind.
fn pending_memory_pages(seen: Seen<'_>, key: &PageKey) -> (bool, Vec<MountedRead>) {
    if seen.stats().is_none() {
        return (false, Vec::new());
    }
    let needed: Vec<_> = key
        .first_pages(
            &seen.held.pages,
            seen.memory_categories(key)
                .map(|(kind, count)| (kind, count, !seen.view.closed.contains(kind))),
            seen.view.memory_viewport,
        )
        .into_iter()
        .map(|key| mounted(key.owner.clone(), &key.read(Paging::default())))
        .collect();
    (needed.is_empty(), needed)
}

fn tab_reads(view: &MagicView, project: &str, reads: &mut Vec<MountedRead>) {
    let owner = Destination::Project(project.into()).owner();
    match view.tab {
        Tab::Dreamer => {
            let status = mounted(owner.clone(), &memories::dreamer_status(project));
            if !reads.contains(&status) {
                reads.push(status);
            }
            reads.push(mounted(
                owner,
                &dreamer::runs_read(project, Paging::default()),
            ));
            if let Some(id) = view.tabs.run {
                reads.push(dreamer::opened_run(project, id).1);
            }
        }
        Tab::Notes => reads.push(removed::notes_read(project)),
        Tab::Memories | Tab::Simulator => {}
    }
}

/// `read` sent to the computer `home` names, when that is a paired one.
fn there_or_here(read: MountedRead, home: &MemoryHome) -> MountedRead {
    match home {
        MemoryHome::There(home) => MountedRead {
            place: home.place.clone(),
            session: Some(home.session.clone()),
            ..read
        },
        MemoryHome::Here | MemoryHome::Away { .. } => read,
    }
}

fn pane_page(query: &PaneQuery, category: &str, cursor: Option<String>) -> MountedRead {
    let owner = Destination::Project(query.project.clone()).owner();
    let key = alfonso_core::magic_context::memories::PageKey {
        owner: owner.clone(),
        status: query.status(),
        category: Some(category.into()),
        text: query.text.clone(),
    };
    mounted(
        owner,
        &key.read(Paging {
            limit: Some(12),
            cursor,
        }),
    )
}

/// A Memories or Dreamer pane a window shows.
struct PaneAt {
    /// The page it is on and its id there.
    key: (String, u64),
    component: Component,
    project: String,
    /// Where its Alfonso's memories are read.
    home: MemoryHome,
}

/// The Magic Context panes the window `window` shows.
fn panes_of(s: &App, window: WindowId) -> Vec<PaneAt> {
    let page = &s.view_of(window).id;
    s.magic_context_panes(window)
        .into_iter()
        .map(|(pane, component, agent, project)| PaneAt {
            key: (page.clone(), pane),
            component,
            project: project.to_owned(),
            home: whereabouts::of(s, agent),
        })
        .collect()
}

/// Keeps each window's Memories pane filters to the panes that window
/// shows: a pane it shows has a filter for its project, and the filter of
/// a pane it no longer shows goes. The panes of a page a quick session covers
/// read nothing, but Back shows them with their filters as they were.
fn sync_pane_filters(s: &mut App) {
    for window in s.windows.ids() {
        if s.covered(window) {
            continue;
        }
        let bound: BTreeMap<_, _> = panes_of(s, window)
            .into_iter()
            .filter(|pane| pane.component == Component::Memories)
            .map(|pane| {
                let place = pane.home.place().map(str::to_owned);
                (pane.key, (pane.project, place))
            })
            .collect();
        let filters = &view_of(s, window).pane_filters;
        if filters.len() == bound.len()
            && bound.iter().all(|(pane, (project, place))| {
                filters
                    .get(pane)
                    .is_some_and(|filter| &filter.project == project && &filter.place == place)
            })
        {
            continue;
        }
        let filters = &mut s.windows.get_mut(window).magic.pane_filters;
        filters.retain(|pane, filter| {
            bound
                .get(pane)
                .is_some_and(|(project, _)| *project == filter.project)
        });
        for (pane, (project, place)) in bound {
            let filter = filters
                .entry(pane)
                .or_insert_with(|| PaneFilter::new(&project));
            // The same project on another computer keeps the search and the
            // folds, but not the memory shown whole, whose number means
            // another memory there.
            if filter.place != place {
                filter.place = place;
                filter.whole = None;
            }
        }
    }
}

fn pane_demand(s: &App, reads: &mut Vec<MountedRead>) -> (Vec<String>, Vec<MountedRead>) {
    let mut projects = Vec::new();
    let mut pages = Vec::new();
    let mut homes: Vec<Home> = Vec::new();
    for window in s.windows.ids() {
        let view = view_of(s, window);
        for pane in panes_of(s, window) {
            let project = pane.project.as_str();
            // This computer's watch follows the projects read here. What is
            // read from a paired one is read again as its own context watch
            // names the chat it was read for.
            let home = match pane.home {
                MemoryHome::Here => {
                    add_new(&mut projects, [project.to_owned()]);
                    MemoryHome::Here
                }
                // Two Alfonsos of one project there share its reads.
                MemoryHome::There(home) => {
                    let same =
                        |held: &&Home| held.place == home.place && held.project == home.project;
                    if let Some(first) = homes.iter().find(same) {
                        MemoryHome::There(first.clone())
                    } else {
                        homes.push(home.clone());
                        MemoryHome::There(home)
                    }
                }
                MemoryHome::Away { .. } => continue,
            };
            let place = home.place();
            let owner = Destination::Project(project.into()).owner();
            let mut read = |read| reads.push(there_or_here(read, &home));
            match pane.component {
                Component::Dreamer => {
                    read(mounted(owner.clone(), &memories::dreamer_status(project)));
                    read(mounted(
                        owner,
                        &dreamer::runs_read(project, Paging::default()),
                    ));
                }
                Component::Memories => {
                    read(mounted(owner.clone(), &memories::stats(owner)));
                    let (Some(filter), Some(held)) = (
                        view.pane_filters.get(&pane.key),
                        s.data.magic_context.at(place),
                    ) else {
                        continue;
                    };
                    let sight = &filter.sight;
                    let query = filter.query();
                    let mut page = |category: &str| {
                        let read = there_or_here(pane_page(&query, category, None), &home);
                        if !pages.contains(&read) {
                            pages.push(read);
                        }
                    };
                    // Which kinds have the words is only known once each
                    // was asked.
                    if !query.text.is_empty() {
                        for (category, _) in held.pane_kinds(&query) {
                            page(category);
                        }
                        continue;
                    }
                    for line in held
                        .pane_lines(filter)
                        .into_iter()
                        .skip(sight.start)
                        .take(sight.len())
                    {
                        let category = match line {
                            PaneLine::Category(_, _, false) => continue,
                            PaneLine::Category(category, _, true)
                            | PaneLine::Memory(category, ..)
                            | PaneLine::Reading(category)
                            | PaneLine::More(category, ..) => category,
                        };
                        page(&category);
                    }
                }
                _ => unreachable!(),
            }
        }
    }
    reads.extend(pages.iter().cloned());
    let mut unique = Vec::new();
    reads.retain(|read| {
        if unique.contains(read) {
            false
        } else {
            unique.push(read.clone());
            true
        }
    });
    (projects, pages)
}

/// The reads the Magic Context page shows in the window `window`, and what
/// the watch must cover of it.
fn page_reads(s: &App, window: WindowId) -> (Vec<MountedRead>, Scope) {
    let mut wanted = Vec::new();
    let seen = Seen {
        held: &s.data.magic_context,
        view: view_of(s, window),
    };
    let view = seen.view;
    let you = view.destination == Destination::You;
    let project = view.project().map(str::to_owned);
    let listing = s.data.projects.registry.as_ref();
    let [rows, workspace_rows] =
        listing.map_or_else(Default::default, |list| seen.visible_owners(list));
    let workspace = view
        .workspace()
        .or_else(|| listing?.project(view.project()?)?.workspace_id.as_deref())
        .map(str::to_owned);
    let you_owner = Destination::You.owner();
    wanted.push(mounted(
        you_owner.clone(),
        &memories::stats(you_owner.clone()),
    ));
    for id in &rows {
        add_project(&mut wanted, id, true);
    }
    if let Some(project) = &project
        && !rows.contains(project)
    {
        add_project(&mut wanted, project, false);
    }
    for id in workspace.iter().chain(&workspace_rows) {
        let owner = Destination::Workspace(id.clone()).owner();
        add_new(
            &mut wanted,
            [mounted(owner.clone(), &memories::stats(owner))],
        );
    }
    if let Some(project) = &project {
        tab_reads(view, project, &mut wanted);
        simulator::reads(s, window, &mut wanted);
    }
    if view.tab == Tab::Memories || you {
        if let Some(filter) = &view.memory_filter {
            add_new(&mut wanted, pending_memory_pages(seen, &filter.key).1);
        }
        let lines = seen.lines();
        let near = lines
            .get(view.memory_sight.start.min(lines.len())..view.memory_sight.end.min(lines.len()))
            .unwrap_or(&[]);
        // Which kinds have the words searched for is only known once each was
        // asked, so a search asks them all.
        let kinds: Vec<&str> = if seen.searching() {
            seen.categories().map(|(category, _)| category).collect()
        } else {
            near.iter()
                .map(Line::category)
                .filter(|category| !view.closed.contains(*category))
                .collect()
        };
        for kind in kinds {
            add_new(&mut wanted, [memory_page(view, kind)]);
        }
        if let Some((_, request)) = view.memories.detail_read() {
            wanted.push(mounted(view.destination.owner(), &request));
        }
    }
    if you {
        wanted.push(mounted(
            you_owner,
            &memories::observations(Paging::default()),
        ));
    }
    let scope = Scope {
        you,
        project,
        rows,
        workspace,
        workspace_rows,
    };
    (wanted, scope)
}

/// The first You view needs its counts, review list and the first page of
/// each open kind. Until it opens, no visible rows tell us which kinds are in view.
fn opening_reads(s: &App) -> Vec<MountedRead> {
    let view = view_of(s, s.windows.first_id());
    let held = &s.data.magic_context;
    let owner = Destination::You.owner();
    let mut reads = Vec::new();
    if held.you.is_none() {
        reads.push(mounted(owner.clone(), &memories::stats(owner.clone())));
    }
    if held.observations.is_none() {
        reads.push(mounted(owner, &memories::observations(Paging::default())));
    }
    if view.destination == Destination::You {
        let seen = Seen { held, view };
        reads.extend(
            seen.categories()
                .filter(|(kind, _)| {
                    !view.closed.contains(*kind)
                        && seen.page(Some(kind)).and_then(|page| page.rows()).is_none()
                })
                .map(|(kind, _)| memory_page(view, kind)),
        );
    }
    reads
}

/// Drops the shared replies no window's view shows any more: the page of a
/// query no window lists, the runs of a Dreamer tab no window shows, and
/// the detail of a run or a memory no window has open. A window keeps its
/// view while it shows another page, so coming back to Magic Context finds
/// what it showed still held until a read refreshes it.
fn forget_unseen(s: &mut App) {
    let views: Vec<&MagicView> = s
        .windows
        .iter()
        .map(|window| Shown::peek(&window.magic))
        .collect();
    apply_place(&mut s.data.magic_context, |held| {
        let mut changed = held.pages.keep(|key| {
            views.iter().any(|view| {
                view.memories.shows(key)
                    || view
                        .chosen_memories()
                        .for_category(key.category.as_deref())
                        .as_ref()
                        == Some(key)
            })
        });
        let count = held.runs.len() + held.details.len();
        held.runs
            .retain(|project, _| views.iter().any(|view| view.shows_runs(project)));
        held.details
            .retain(|id, _| views.iter().any(|view| view.open_id() == Some(*id)));
        changed |= count != held.runs.len() + held.details.len();
        // Kept while the project's other tab shows, so going back to its
        // notes finds them there.
        let count = held.project_notes.len();
        held.project_notes
            .retain(|project, _| views.iter().any(|view| view.project() == Some(project)));
        changed |= count != held.project_notes.len();
        for (project, runs) in &mut held.run_details {
            let count = runs.len();
            runs.retain(|id, _| {
                views
                    .iter()
                    .any(|view| view.shows_runs(project) && view.tabs.run == Some(*id))
            });
            changed |= count != runs.len();
        }
        held.run_details.retain(|_, runs| !runs.is_empty());
        changed
    });
}

/// Shows You in every window whose page is of a workspace the project list
/// doesn't name any more, as after the workspace was removed.
fn leave_lost_workspaces(s: &mut App) {
    let Some(listing) = &s.data.projects.registry else {
        return;
    };
    // A list that says nothing about workspaces hasn't lost one.
    if listing.workspaces.is_none() {
        return;
    }
    let lost: Vec<_> = s
        .windows
        .ids()
        .into_iter()
        .filter(|&window| {
            view_of(s, window)
                .workspace()
                .is_some_and(|id| listing.workspace(id).is_none())
        })
        .collect();
    for window in lost {
        s.change_magic(window, |view, pages| view.select(Destination::You, pages));
    }
}

/// Capture the draw's visible rows before the session reader starts or stops
/// the reads every window asks for. The pane never starts reads from inside a
/// draw.
///
/// What is read is the union of what every open window shows, worked out
/// from each window's own stored state, so frames that alternate between
/// windows start and stop nothing.
pub(crate) fn demand(s: &mut App) {
    let moves = s
        .live
        .as_ref()
        .and_then(|live| live.here_conn())
        .map(|conn| s.data.context_moves.on(&conn));
    notices(&mut s.data, moves.as_ref());
    leave_lost_workspaces(s);
    follow_links(s);
    sync_pane_filters(s);
    let queries: Vec<(Option<String>, PaneQuery)> = s
        .windows
        .iter()
        .flat_map(|window| Shown::peek(&window.magic).pane_filters.values())
        .map(|filter| (filter.place.clone(), filter.query()))
        .collect();
    apply_place(&mut s.data.magic_context, |held| {
        let mut changed = false;
        let mut keep = |place: Option<&str>, pages: &mut BTreeMap<PaneQuery, _>| {
            let before = pages.len();
            pages.retain(|query, _| {
                queries
                    .iter()
                    .any(|(at, asked)| at.as_deref() == place && asked == query)
            });
            changed |= before != pages.len();
        };
        keep(None, &mut held.pane_memories);
        for (place, there) in &mut held.there {
            keep(Some(place), &mut there.pane_memories);
        }
        changed
    });
    let shown = page_windows(s);
    forget_unseen(s);
    simulator::forget_unseen(s);
    // Each window that shows the page asks for what its own view shows;
    // two windows that show the same ask once, and the watch covers each
    // window's scope.
    let mut wanted = Vec::new();
    let mut scopes = Vec::new();
    for &window in &shown {
        let (reads, scope) = page_reads(s, window);
        add_new(&mut wanted, reads);
        add_new(&mut scopes, [scope]);
    }
    let (mut pane_projects, pane_pages) = pane_demand(s, &mut wanted);
    notes::demand(s, &mut wanted, &mut pane_projects);
    first_page_demand(s, &mut wanted);
    let driver = &mut s.data.magic_context_driver;
    let old = std::mem::replace(&mut driver.wanted.0, wanted);
    let old_scopes = std::mem::replace(&mut driver.scopes, scopes);
    let old_panes = std::mem::replace(&mut driver.pane_projects, pane_projects);
    driver.pane_pages = pane_pages;
    for read in &driver.wanted.0 {
        if (!old.contains(read) || row_only(read, &old_scopes, &old_panes))
            && !row_only(read, &driver.scopes, &driver.pane_projects)
            && !driver.due.contains(read)
        {
            driver.due.push(read.clone());
        }
    }
    driver.due.retain(|read| driver.wanted.0.contains(read));
}

fn first_page_demand(s: &mut App, wanted: &mut Vec<MountedRead>) {
    use super::first_reads::Place::Memories;
    if !s.data.first_reads.wants(Memories) {
        return;
    }
    let missing = opening_reads(s);
    let driver = &mut s.data.magic_context_driver;
    if s.data.first_reads.needs_call(Memories) {
        driver.opening.clear();
        s.data.first_reads.asked(Memories);
    }
    let mut left = false;
    for read in &missing {
        if !driver.opening.contains(read) {
            driver.opening.push(read.clone());
            if !driver.sent.contains(read) {
                queue(driver, read.clone());
            }
            left = true;
        }
        left |= driver.sent.contains(read) || driver.due.contains(read);
    }
    if left {
        add_new(wanted, missing);
    } else {
        s.data.first_reads.answered(Memories, missing.is_empty());
    }
}

/// The paired computers Alfonsos are on, by fingerprint, each with the name
/// of the place read there now: the link to it, or the computer alone while it
/// has none ([`crate::magic_context::notes::place`]). None while nothing of
/// theirs is held.
fn places_in_use(s: &App) -> Vec<(String, String)> {
    let mut places = Vec::new();
    if s.data.magic_context.there.is_empty() {
        return places;
    }
    for agent in &s.model.agents {
        let computer = s.data.write_place(&agent.id).computer().map(str::to_owned);
        let place = crate::magic_context::notes::place(&s.data, &agent.id);
        add_new(&mut places, computer.zip(place));
    }
    places
}

/// Keeps what was read of a paired computer when its link goes and when
/// another one takes its place: it moves to the new place, and stays shown
/// there until the reads over the new link answer. An answer still under way
/// over the old one names the old place, and is dropped. What was read of a
/// computer that has no Alfonso any more is let go.
fn follow_links(s: &mut App) {
    let now = places_in_use(s);
    let before = std::mem::replace(&mut s.data.magic_context_driver.places, now.clone());
    let current = |place: &str| now.iter().any(|(_, now)| now == place);
    let mut moved = BTreeMap::new();
    apply_place(&mut s.data.magic_context, |held| {
        for (computer, place) in &now {
            let old = before
                .iter()
                .find(|(on, old)| on == computer && !current(old) && held.there.contains_key(old));
            if let Some((_, old)) = old
                && !held.there.contains_key(place)
                && let Some(read) = held.there.remove(old)
            {
                held.there.insert(place.clone(), read);
                moved.insert(old.clone(), place.clone());
            }
        }
        let count = held.there.len();
        held.there.retain(|place, _| current(place));
        !moved.is_empty() || count != held.there.len()
    });
    if moved.is_empty() {
        return;
    }
    // Each pane keeps its list and the memory it shows whole.
    for window in s.windows.iter_mut() {
        Shown::apply(&mut window.magic, |view| {
            let mut changed = false;
            for filter in view.pane_filters.values_mut() {
                if let Some(place) = filter.place.as_ref().and_then(|place| moved.get(place)) {
                    filter.place = Some(place.clone());
                    changed = true;
                }
            }
            changed
        });
    }
}

/// Whether `read` is wanted only for a project's row on the page's left:
/// such a read waits for the watch to admit its project. It holds only if
/// it holds for every window that wants the read: no pane shows the
/// project, and no window picked it.
fn row_only(read: &MountedRead, scopes: &[Scope], panes: &[String]) -> bool {
    match (read.op, &read.owner) {
        (Op::McMemoriesStats | Op::McDreamerStatus, Some(owner))
            if owner.level == memories::Level::Project && read.place.is_none() =>
        {
            owner.owner.as_ref().is_some_and(|id| {
                !panes.contains(id)
                    && scopes.iter().any(|scope| scope.rows.contains(id))
                    && scopes
                        .iter()
                        .all(|scope| scope.project.as_ref() != Some(id))
            })
        }
        _ => false,
    }
}

impl Live {
    pub(super) fn watch_magic_context(&self, data: &mut Data, conn: Conn, sessions: &[SessionRef]) {
        let driver = &mut data.magic_context_driver;
        // The first window's pick leads; a project another window picked is
        // watched like a pane's, never only as a row.
        let picked = driver
            .scopes
            .first()
            .and_then(|scope| scope.project.clone());
        let mut pane_projects = driver.pane_projects.clone();
        add_new(
            &mut pane_projects,
            driver
                .scopes
                .iter()
                .filter_map(|scope| scope.project.clone())
                .filter(|project| picked.as_ref() != Some(project)),
        );
        let mut rows = Vec::new();
        for scope in &driver.scopes {
            add_new(&mut rows, scope.rows.iter().cloned());
        }
        // A Magic Context that lists no workspace may refuse a watch that
        // names one, and with it the notices about everything else.
        let unlisted = &Shown::peek(&data.magic_context).workspaces_unlisted;
        let mut workspaces = Vec::new();
        add_new(
            &mut workspaces,
            driver
                .scopes
                .iter()
                .filter_map(|scope| scope.workspace.as_ref())
                .chain(driver.scopes.iter().flat_map(|scope| &scope.workspace_rows))
                .filter(|id| !unlisted.contains(*id))
                .cloned(),
        );
        let view = WatchView {
            you_visible: driver.scopes.iter().any(|scope| scope.you),
            picked_project: picked.as_deref(),
            visible_projects: &rows,
            pane_projects: &pane_projects,
            workspaces: &workspaces,
            existing_sessions: sessions,
        };
        let update = driver.watch.update(view, &driver.wanted);
        for read in update.reads {
            queue(driver, read);
        }
        let Some(action) = update.action else { return };
        let old = driver.stream.take();
        if let Some(old) = &old {
            old.abort();
        }
        match action {
            WatchAction::Start(subscription) | WatchAction::Replace(subscription) => {
                driver.sessions = subscription
                    .params
                    .get("sessions")
                    .and_then(|sessions| serde_json::from_value(sessions.clone()).ok())
                    .unwrap_or_default();
                driver.generation = Some(subscription.generation);
                let out = self.out.clone();
                let one_stream = driver.one_stream.clone();
                let moves = data.context_moves.on(&conn);
                driver.stream = Some(self.runtime.spawn(async move {
                    // Dropping the old stream releases this lock, even when
                    // the scope changes several times before a task starts.
                    let _one = one_stream.lock().await;
                    follow(conn, moves, subscription, out).await;
                }));
            }
            WatchAction::Stop => {
                driver.sessions.clear();
                driver.generation = None;
            }
        }
    }
}

async fn follow(conn: Conn, moves: SessionMoves, mut request: Subscription, out: Out) {
    let mut pause = Duration::from_secs(1);
    loop {
        let options = subc_client_rs::SubscribeOptions {
            event_buffer: 16,
            ..Default::default()
        };
        let end = match conn
            .watch(Op::McContextWatch, &request.params, options)
            .await
        {
            Err(error) => Err(error),
            Ok(mut watch) => loop {
                let Some(bytes) = watch.next().await else {
                    break watch.ended().await;
                };
                match context::watch_notice(&bytes) {
                    Ok(notice) => {
                        pause = Duration::from_secs(1);
                        request.params["cursor"] = Value::String(notice.cursor.clone());
                        let generation = request.generation;
                        if !out.change(move |data| {
                            data.magic_context_driver.notices.push((generation, notice))
                        }) {
                            return;
                        }
                    }
                    Err(error) => {
                        alfonso_core::log_line!("context notice: {error}");
                        break Ok(());
                    }
                }
            },
        };
        if matches!(&end, Err(CallError::Module(error)) if error.code == "lagged") {
            continue;
        }
        if let Err(error) = &end
            && moves.watch_refused(&conn, &request.params, error).await == Some(true)
        {
            // Wake the window so it replaces the watch with its new scope.
            (out.waker)();
            return;
        }
        tokio::time::sleep(pause).await;
        pause = (pause * 2).min(Duration::from_secs(30));
    }
}

/// The app has a new link to Magic Context: what couldn't be read over the
/// one before, memories of a run's details and pages of the Simulator's list,
/// goes again at once.
pub(super) fn link_changed(data: &mut Data) {
    let driver = &mut data.magic_context_driver;
    driver.run_memory_again.all_at_once();
    driver.simulator.link_changed();
    driver.removed.read_again();
}

fn queue(driver: &mut Driver, read: MountedRead) {
    if !driver.due.contains(&read) {
        driver.due.push(read);
    }
}

impl Data {
    /// A paired computer's context watch named `sessions` as changed: their
    /// context is read again, and so is what is shown of any of them besides:
    /// notes, memories and upkeep. Only this computer's watch says when those
    /// change, so a paired computer's are read again whenever the chat does.
    pub(crate) fn read_context_again_there(&mut self, sessions: Vec<SessionRef>) {
        let driver = &mut self.magic_context_driver;
        let shown: Vec<MountedRead> = driver
            .wanted
            .0
            .iter()
            .filter(|read| {
                read.place.is_some()
                    && read
                        .session
                        .as_ref()
                        .is_some_and(|session| sessions.contains(session))
            })
            .cloned()
            .collect();
        for read in shown {
            queue(driver, read);
        }
        self.read_context_again(sessions);
    }
}

fn notices(data: &mut Data, moves: Option<&SessionMoves>) {
    for (generation, notice) in std::mem::take(&mut data.magic_context_driver.notices) {
        let driver = &mut data.magic_context_driver;
        if driver.generation != Some(generation) {
            continue;
        }
        let sessions = match &notice.change {
            WatchChange::Resync(watched) | WatchChange::Changes(watched) => watched
                .sessions
                .iter()
                .filter(|session| driver.sessions.contains(session))
                .flat_map(|session| match moves {
                    Some(moves) => moves.aliases(session),
                    None => vec![session.clone()],
                })
                .collect(),
            _ => Vec::new(),
        };
        if let (
            Some(moves),
            WatchChange::Notes {
                project,
                session: Some(session),
            },
        ) = (moves, &notice.change)
        {
            for alias in moves
                .aliases(session)
                .into_iter()
                .filter(|alias| alias != session)
            {
                let hint = WatchNotice {
                    cursor: notice.cursor.clone(),
                    change: WatchChange::Notes {
                        project: project.clone(),
                        session: Some(alias),
                    },
                };
                for read in driver.watch.notice(generation, hint, &driver.wanted) {
                    queue(driver, read);
                }
            }
        }
        for read in driver.watch.notice(generation, notice, &driver.wanted) {
            queue(driver, read);
        }
        if !sessions.is_empty() {
            data.read_context_again(sessions);
        }
    }
}

/// The words typed into this window's searches take effect once the person
/// paused: the page's, and those of its Memories panes. Until then nothing is
/// asked for them.
fn search_after_a_pause(s: &mut App, tx: &mut Tx) {
    let Some(window) = s.windows.id(tx.window_key()) else {
        return;
    };
    let view = view_of(s, window);
    let page = (visible(s, window) && view.search.text != view.chosen_memories().text)
        .then(|| (None, view.search.text.clone()));
    let panes = view
        .pane_filters
        .iter()
        .filter(|(_, filter)| filter.search.text != filter.text)
        .map(|(pane, filter)| (Some(pane.clone()), filter.search.text.clone()));
    let typed: Vec<_> = page.into_iter().chain(panes).collect();
    let now = tx.clock();
    let typing = &mut s.data.magic_context_driver.typing;
    let before: Vec<Typing> = typing
        .extract_if(.., |typing| typing.window == window)
        .collect();
    let mut due = Vec::new();
    let mut next = f64::INFINITY;
    for (pane, words) in typed {
        let at = before
            .iter()
            .find(|held| held.pane == pane && held.words == words)
            .map_or(now + SEARCH_PAUSE, |held| held.at);
        if at <= now {
            due.push(pane);
            continue;
        }
        next = next.min(at);
        typing.push(Typing {
            window,
            pane,
            words,
            at,
        });
    }
    tx.wake_at_key(SEARCH_WAKE, next);
    for pane in due {
        match pane {
            None => {
                let key = view_of(s, window).chosen_memories().clone();
                s.change_magic(window, |view, pages| {
                    view.filter(key.status, key.category, pages)
                });
            }
            Some(pane) => {
                let filters = &mut s.windows.get_mut(window).magic.pane_filters;
                if let Some(filter) = filters.get_mut(&pane) {
                    filter.text.clone_from(&filter.search.text);
                    filter.sight = 0..1;
                    filter.whole = None;
                }
            }
        }
        s.wake_for_poll();
    }
}

pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    search_after_a_pause(s, tx);
    crate::magic_context::settle_text(s, tx);
    if s.live.is_none() {
        demand(s);
    }
    // The page's reads, its next pages and its commands follow every
    // window that shows it, whichever window's frame this is.
    if page_in_sight(s) {
        crate::panes::projects::read_list(s);
    }
    let mut changed = removed::delete::link(s);
    let can_read = connected(s);
    if can_read {
        show_commands(s);
    }
    for Arrival(token, answer) in std::mem::take(&mut s.data.magic_context_driver.arrived) {
        changed |= apply(s, token, answer, tx);
    }
    changed |= advance_memory_filter(s, tx);
    changed |= simulator::advance_display(s, tx);
    changed |= removed::poll(s, tx);
    if !can_read {
        return changed;
    }
    let pending = std::mem::take(&mut s.data.magic_context_driver.due);
    for read in pending {
        if s.data.magic_context_driver.sent.contains(&read) {
            queue(&mut s.data.magic_context_driver, read);
        } else {
            start(s, read, PageStep::Refresh);
        }
    }
    more_panes(s);
    notes::more(s);
    removed::more_notes(s);
    more(s);
    let now = shared_clock::now(s, tx);
    let due = more_tab(s, now.seconds());
    tx.wake_at_key(WAKE, now.wake(due.unwrap_or(f64::INFINITY)));
    simulator::poll(s);
    show_commands(s);
    changed | tick_hold(s, tx)
}

fn advance_memory_filter(s: &mut App, tx: &mut Tx) -> bool {
    let Some(window) = s.windows.id(tx.window_key()) else {
        return false;
    };
    let view = view_of(s, window);
    let Some(filter) = &view.memory_filter else {
        return false;
    };
    let seen = Seen {
        held: &s.data.magic_context,
        view,
    };
    if pending_memory_pages(seen, &filter.key).0 {
        let key = filter.key.clone();
        let rooms = seen
            .memory_categories(&key)
            .filter(|(category, _)| key.text.is_empty() && !view.closed.contains(*category))
            .filter(|(category, _)| {
                key.for_category(Some(category))
                    .is_some_and(|key| seen.held.pages.page(&key).is_none())
            })
            .map(|(category, count)| (category.to_owned(), count))
            .collect();
        s.change_magic(window, |view, pages| {
            view.publish_memories(key, pages);
            view.memory_rooms = rooms;
        });
        s.wake_for_poll();
        return true;
    }
    if filter.faded {
        return false;
    }
    let now = tx.clock();
    let since = match filter.since {
        Some(since) => since,
        None => {
            Shown::quiet(&mut s.windows.get_mut(window).magic)
                .memory_filter
                .as_mut()
                .unwrap()
                .since = Some(now);
            now
        }
    };
    let due = since + MEMORY_FADE_DELAY;
    if now < due {
        tx.wake_at_key(MEMORY_FILTER_WAKE, due);
        return false;
    }
    s.windows
        .get_mut(window)
        .magic
        .memory_filter
        .as_mut()
        .unwrap()
        .faded = true;
    true
}

fn start(s: &mut App, read: MountedRead, step: PageStep) {
    if s.data.magic_context_driver.sent.contains(&read) {
        return;
    }
    let token = if read.op == Op::McNotesPage && read.session.is_some() {
        let Some(home) = notes::mounted_home(s, &read) else {
            return;
        };
        Token::Notes(home, None)
    } else if s.data.magic_context_driver.pane_pages.contains(&read) {
        Token::PanePage(read.clone())
    } else if read.op == Op::McMemoriesPage {
        let Some((page, bulk)) = begin_page(s, &read, step) else {
            return;
        };
        Token::Page(read.clone(), page, bulk)
    } else {
        Token::Read(read.clone())
    };
    s.data.magic_context_driver.sent.push(read);
    send(s, token);
}

/// Begins the memory list page `read` asks for, under the query of a window
/// whose list shows it. A refresh also names the windows whose answered
/// bulk run on that owner waits for a fresh page to see what it archived.
fn begin_page(
    s: &mut App,
    read: &MountedRead,
    step: PageStep,
) -> Option<(PageRead, Vec<(WindowId, String)>)> {
    let category = read.params["category"].as_str();
    let key = s.windows.iter().find_map(|window| {
        let view = Shown::peek(&window.magic);
        [view.memories.key(), view.chosen_memories()]
            .into_iter()
            .filter_map(|key| key.for_category(category))
            .find(|key| mounted(key.owner.clone(), &key.read(Paging::default())) == *read)
    })?;
    let bulk = if step == PageStep::Refresh {
        s.windows
            .ids()
            .into_iter()
            .filter_map(|window| {
                let view = &view_of(s, window).memories;
                let run = view
                    .bulk_reread_id()
                    .filter(|_| view.key().owner == key.owner)?;
                Some((window, run.to_owned()))
            })
            .collect()
    } else {
        Vec::new()
    };
    let page = Shown::quiet(&mut s.data.magic_context)
        .pages
        .begin_page(key, step)?;
    Some((page, bulk))
}

fn more_panes(s: &mut App) {
    let driver = &s.data.magic_context_driver;
    let mut due = Vec::new();
    for window in s.windows.iter() {
        for filter in Shown::peek(&window.magic).pane_filters.values() {
            let Some(held) = s.data.magic_context.at(filter.place.as_deref()) else {
                continue;
            };
            if held.read_failed {
                continue;
            }
            let query = filter.query();
            let range = &filter.sight;
            for line in held
                .pane_lines(filter)
                .into_iter()
                .skip(range.start)
                .take(range.len())
            {
                let PaneLine::More(category, cursor, _) = line else {
                    continue;
                };
                let first = pane_page(&query, &category, None);
                let Some(first) = driver
                    .pane_pages
                    .iter()
                    .find(|held| held.place == filter.place && held.params == first.params)
                else {
                    continue;
                };
                let read = MountedRead {
                    params: pane_page(&query, &category, Some(cursor)).params,
                    ..first.clone()
                };
                if !driver.sent.contains(first)
                    && !driver.sent.contains(&read)
                    && !due.contains(&read)
                {
                    due.push(read);
                }
            }
        }
    }
    for read in due {
        s.data.magic_context_driver.sent.push(read.clone());
        send(s, Token::PanePage(read));
    }
}

/// Reads what the tab in sight still lacks, at `now` on the clock all windows
/// share.
/// Returns when a memory in sight whose read failed goes again.
fn more_tab(s: &mut App, now: f64) -> Option<f64> {
    let mut due = Vec::new();
    let mut pauses = Vec::new();
    // The windows whose list of runs asked for an older page: the window,
    // the cursor it reads from, and how many runs of its task it held.
    let mut asked = Vec::new();
    let mut changes = Vec::new();
    let driver = &s.data.magic_context_driver;
    let room = 20usize.saturating_sub(driver.run_memory_reads.len());
    for window in page_windows(s) {
        let seen = Seen {
            held: &s.data.magic_context,
            view: view_of(s, window),
        };
        let Some(project) = seen.project() else {
            continue;
        };
        let owner = seen.view.destination.owner();
        for line in crate::magic_context::tab_lines_in_sight(seen) {
            match line {
                // Runs are read for the whole project and listed by task,
                // so an older page is read by itself only as the rule in
                // `dreamer::more_runs` allows; otherwise the person presses.
                TabLine::MoreRuns => {
                    let Some(cursor) = seen.runs().and_then(|page| page.next.clone()) else {
                        continue;
                    };
                    if seen.older_runs() != Some(dreamer::MoreRuns::Read) {
                        continue;
                    }
                    let next = mounted(
                        owner.clone(),
                        &dreamer::runs_read(
                            project,
                            Paging {
                                cursor: Some(cursor.clone()),
                                ..Default::default()
                            },
                        ),
                    );
                    let refreshing = driver
                        .sent
                        .iter()
                        .any(|sent| sent.op == next.op && sent.owner == next.owner);
                    if refreshing {
                        continue;
                    }
                    asked.push((window, cursor, seen.task_run_count()));
                    if !due.contains(&next) {
                        due.push(next);
                    }
                }
                TabLine::Change(id) => {
                    let into = seen
                        .run_detail()
                        .and_then(|detail| dreamer::merge_target(dreamer::change(detail, id)));
                    pauses.extend(queue_run_memories(
                        seen,
                        driver,
                        project,
                        &mut changes,
                        (room, now),
                        std::iter::once(id).chain(into),
                    ));
                }
                TabLine::Reason(at) => {
                    let id = seen
                        .run_detail()
                        .and_then(|detail| detail.dropped.get(at)?.memory_id);
                    pauses.extend(queue_run_memories(
                        seen,
                        driver,
                        project,
                        &mut changes,
                        (room, now),
                        id,
                    ));
                }
                _ => {}
            }
        }
    }
    for (window, cursor, matches) in asked {
        change_view(&mut s.windows, window, |view| {
            view.tabs.older = dreamer::OlderRuns::Asked {
                cursor,
                matches,
                pending: true,
            };
            true
        });
    }
    for read in due {
        start(s, read, PageStep::More);
    }
    for (project, id) in changes {
        let driver = &mut s.data.magic_context_driver;
        driver.run_memory_reads.push(id);
        driver.run_memory_again.begin(&id);
        send(s, Token::RunMemory { project, id });
    }
    pauses.into_iter().reduce(f64::min)
}

/// The older page of `project`'s runs after `cursor` was answered, or
/// failed: each window that asked for it decides afresh whether to read on.
fn runs_answered(windows: &mut Windows, project: &str, cursor: &str) {
    for window in windows.ids() {
        change_view(windows, window, |view| {
            let answered = view.project() == Some(project)
                && matches!(
                    &view.tabs.older,
                    dreamer::OlderRuns::Asked { cursor: asked, pending: true, .. } if asked == cursor
                );
            if answered && let dreamer::OlderRuns::Asked { pending, .. } = &mut view.tabs.older {
                *pending = false;
            }
            answered
        });
    }
}

/// Adds to `due` each memory of `ids` the tab still lacks, up to `room` of
/// them: those never read, and those whose read failed and goes again at
/// `now`. Returns when the first of the others goes again.
fn queue_run_memories(
    seen: Seen,
    driver: &Driver,
    project: &str,
    due: &mut Vec<(String, u64)>,
    (room, now): (usize, f64),
    ids: impl IntoIterator<Item = u64>,
) -> Option<f64> {
    let mut pauses = None;
    for id in ids {
        if id == 0
            || driver.run_memory_reads.contains(&id)
            || seen.held_memory(project, id).is_some()
            || due.iter().any(|(_, asked)| *asked == id)
        {
            continue;
        }
        let again = &driver.run_memory_again;
        if !seen.held.run_memories.contains_key(&id) || again.is_due(&id, now) {
            if due.len() < room {
                due.push((project.to_owned(), id));
            }
        } else if let Some(at) = again.pause_ends(&id) {
            pauses = Some(pauses.map_or(at, |first: f64| first.min(at)));
        }
    }
    pauses
}

fn more(s: &mut App) {
    let held = &s.data.magic_context;
    let mut due = Vec::new();
    for window in page_windows(s) {
        let view = view_of(s, window);
        let seen = Seen { held, view };
        let lines = seen.lines();
        for at in view.memory_sight.clone() {
            if let Some(Line::More(category, ..)) = lines.get(at)
                && seen
                    .page(Some(category))
                    .is_some_and(|page| page.failure().is_none())
            {
                let read = (memory_page(view, category), PageStep::More);
                if !due.contains(&read) {
                    due.push(read);
                }
            }
        }
        if view.destination == Destination::You
            && !held.read_failed
            && let (Some(rows), Some(next)) = (&held.observations, &held.observations_next)
            && view.observation_sight.end >= rows.len()
        {
            let owner = view.destination.owner();
            let spec = memories::observations(Paging {
                limit: None,
                cursor: Some(next.clone()),
            });
            let first = mounted(owner.clone(), &memories::observations(Paging::default()));
            let driver = &s.data.magic_context_driver;
            let read = (mounted(owner, &spec), PageStep::More);
            if !driver.sent.contains(&first) && !driver.due.contains(&first) && !due.contains(&read)
            {
                due.push(read);
            }
        }
    }
    for (read, step) in due {
        start(s, read, step);
    }
}

fn apply_place(held: &mut Shown<Place>, apply: impl FnOnce(&mut Place) -> bool) -> bool {
    let mut changed = false;
    Shown::apply(held, |held| {
        changed = apply(held);
        changed
    });
    changed
}

/// Changes the window `window`'s own view, if that window is still open,
/// and writes it only when `change` says something changed.
fn change_view(
    windows: &mut Windows,
    window: WindowId,
    change: impl FnOnce(&mut MagicView) -> bool,
) -> bool {
    let Some(state) = windows.find_mut(window) else {
        return false;
    };
    let mut changed = false;
    Shown::apply(&mut state.magic, |view| {
        changed = change(view);
        changed
    });
    changed
}

fn apply(s: &mut App, token: Token, answer: Result<Vec<u8>, CallError>, tx: &mut Tx) -> bool {
    match token {
        Token::Page(mounted, page, bulk) => {
            if s.data
                .first_reads
                .wants(super::first_reads::Place::Memories)
                && s.data.magic_context_driver.opening.contains(&mounted)
            {
                s.wake_for_poll();
            }
            s.data
                .magic_context_driver
                .sent
                .retain(|sent| sent != &mounted);
            let reply = decode(&page.read(), answer);
            let mut on = None;
            let windows = &mut s.windows;
            let changed = apply_place(&mut s.data.magic_context, |held| {
                let evidence = (!bulk.is_empty())
                    .then(|| reply.as_ref().ok())
                    .flatten()
                    .map(|page| page.memories.clone());
                if let Ok(page) = &reply {
                    for window in windows.ids() {
                        if Shown::peek(&windows.get(window).magic).follows_lists() {
                            change_view(windows, window, |view| view.follow_list(&page.memories));
                        }
                    }
                }
                let applied = held.pages.apply_page(&page, reply);
                if applied && let Some(rows) = evidence {
                    for (window, run) in &bulk {
                        change_view(windows, *window, |view| {
                            view.memories.apply_bulk_reread(
                                run,
                                &page.key().owner,
                                &rows,
                                &mut held.pages,
                            )
                        });
                    }
                }
                // A list that is read again shows its earlier rows until as
                // many are read, so nothing changed to draw yet.
                on = held.pages.read_on(page.key());
                applied && on.is_none()
            });
            if let Some(next) = on {
                s.data.magic_context_driver.sent.push(mounted.clone());
                send(s, Token::Page(mounted, next, bulk));
            }
            changed
        }
        Token::Read(read) => {
            if s.data
                .first_reads
                .wants(super::first_reads::Place::Memories)
                && s.data.magic_context_driver.opening.contains(&read)
            {
                s.wake_for_poll();
            }
            s.data
                .magic_context_driver
                .sent
                .retain(|sent| sent != &read);
            if read.op == Op::McDreamerRuns
                && let (Some(project), Some(cursor)) = (
                    read.owner.as_ref().and_then(|owner| owner.owner.as_deref()),
                    read.params["cursor"].as_str(),
                )
            {
                runs_answered(&mut s.windows, project, cursor);
            }
            let mounted = s.data.magic_context_driver.wanted.0.contains(&read);
            let observation = read.op == Op::McObservationsPage
                && read.params.get("cursor").is_some()
                && page_windows(s)
                    .into_iter()
                    .any(|window| view_of(s, window).destination == Destination::You);
            let tab_page = read.params.get("cursor").is_some()
                && s.data.magic_context_driver.wanted.0.iter().any(|held| {
                    read.op == held.op
                        && read.owner == held.owner
                        && read.session == held.session
                        && read.place == held.place
                });
            if !mounted && !observation && !tab_page {
                return false;
            }
            if matches!(read.op, Op::McMemoriesFit | Op::McContextHead) {
                return simulator::apply(s, &read, answer);
            }
            if read.op == Op::McNotesPage {
                return removed::notes_answered(s, &read, answer, tx);
            }
            let windows = &mut s.windows;
            let why = why_failed(&read, &answer);
            apply_place(&mut s.data.magic_context, |held| {
                let held = held.at_mut(read.place.as_deref());
                apply_read(held, windows, &read, answer) | say_why(held, why)
            })
        }
        Token::Notes(home, cursor) => notes::answer(s, home, cursor.as_deref(), answer, tx),
        Token::Words(home, id) => simulator::apply_words(s, home, id, answer),
        Token::Projects => removed::projects_answered(s, answer),
        Token::RemovedNames => removed::names_answered(s, answer),
        Token::Leftovers(read) => removed::delete::read_answered(s, read, answer, tx),
        Token::RunMemory { project, id } => {
            let now = shared_clock::now(s, tx).seconds();
            s.data
                .magic_context_driver
                .run_memory_reads
                .retain(|asked| *asked != id);
            let reply = decode(&memories::get(id), answer);
            let again = &mut s.data.magic_context_driver.run_memory_again;
            match &reply {
                Ok(_)
                | Err(memories::Failure::Refused {
                    kind: memories::RefusalKind::MemoryNotFound,
                    ..
                }) => again.answered(&id),
                Err(_) => again.failed(id, now),
            }
            let memory = reply
                .ok()
                .map(|detail| detail.memory.memory)
                .filter(|memory| {
                    memory.id == id
                        && memory.owner == project
                        && memory.level == memories::Level::Project
                });
            apply_place(&mut s.data.magic_context, |held| {
                held.run_memories.insert(id, memory);
                true
            })
        }
        Token::PanePage(read) => {
            // The first page of the same list, which it goes by.
            let mut first = read.clone();
            if let Some(params) = first.params.as_object_mut() {
                params.remove("cursor");
            }
            let driver = &mut s.data.magic_context_driver;
            driver.sent.retain(|sent| sent != &read && sent != &first);
            let Some(project) = read.owner.as_ref().and_then(|owner| owner.owner.as_deref()) else {
                return false;
            };
            let Some(category) = read.params["category"].as_str() else {
                return false;
            };
            let query = PaneQuery {
                project: project.into(),
                archived: read.params["status"] == "archived",
                text: read.params["text"].as_str().unwrap_or_default().into(),
            };
            if !driver.pane_pages.contains(&first) {
                return false;
            }
            let why = why_failed(&read, &answer);
            let mut on = None;
            let changed = apply_place(&mut s.data.magic_context, |held| {
                let held = held.at_mut(read.place.as_deref());
                let (changed, next) = apply_pane_page(held, query.clone(), category, &read, answer);
                on = next;
                changed | say_why(held, why)
            });
            if let Some(cursor) = on {
                let next = MountedRead {
                    params: pane_page(&query, category, Some(cursor)).params,
                    ..first.clone()
                };
                // The list isn't read from its start again in the middle.
                let sent = &mut s.data.magic_context_driver.sent;
                sent.extend([first, next.clone()]);
                send(s, Token::PanePage(next));
            }
            changed
        }
        Token::List(window, slot, read) => {
            let answer = answer
                .map_err(commands::Failure::from_call)
                .and_then(|bytes| commands::decode_list(&bytes));
            let now = crate::gate::now(s);
            let mut previews = Vec::new();
            let changed = change_view(&mut s.windows, window, |view| {
                let Some(dispatch) = view.commands.get_mut(&slot) else {
                    return false;
                };
                previews = dispatch.apply_list(read, answer, now);
                true
            });
            send_reads(s, window, slot, previews);
            changed
        }
        Token::Preview(window, slot, read) => {
            let answer = command_reply(answer);
            let mut leftovers = None;
            let changed = change_view(&mut s.windows, window, |view| {
                let Some(dispatch) = view.commands.get_mut(&slot) else {
                    return false;
                };
                dispatch.apply_preview(&read, answer);
                if slot == Slot::Leftovers {
                    leftovers = dispatch.preview(&read.params).cloned();
                }
                true
            });
            changed
                | leftovers
                    .is_some_and(|preview| removed::delete::preview_answered(s, &read, &preview))
        }
        Token::Run(window, slot, run) => apply_run(s, window, slot, &run, command_reply(answer)),
        Token::LeftoversRun(window, _, run) => {
            apply_run(s, window, Slot::Leftovers, &run, command_reply(answer))
        }
    }
}

/// Why a read of a paired computer wasn't answered, as a sentence for the
/// pane that says where the memories are.
fn why_failed(read: &MountedRead, answer: &Result<Vec<u8>, CallError>) -> Option<String> {
    read.place.as_ref()?;
    Some(match answer {
        Ok(_) | Err(CallError::Module(_)) => REFUSED_THERE.into(),
        Err(error) => wire::out_of_reach("magic-context", error),
    })
}

/// Keeps `why` beside a read that failed, and lets go of it once one
/// answered.
fn say_why(held: &mut Place, why: Option<String>) -> bool {
    let why = why.filter(|_| held.read_failed);
    let changed = held.why_failed != why;
    held.why_failed = why;
    changed
}

/// Applies a page of a Memories pane's list. Returns whether the list shows
/// anything else now, and the cursor it reads on from before it does.
fn apply_pane_page(
    held: &mut Place,
    query: PaneQuery,
    category: &str,
    read: &MountedRead,
    answer: Result<Vec<u8>, CallError>,
) -> (bool, Option<String>) {
    let cursor = read.params["cursor"].as_str();
    let owner = Destination::Project(query.project.clone()).owner();
    let request = memories::page(owner, MemoryFilter::default(), Paging::default());
    match decode(&request, answer) {
        Ok(page) if page.owner == query.project && page.level == memories::Level::Project => {
            let pages = held.pane_memories.entry(query).or_default();
            let list = pages.entry(category.to_owned()).or_default();
            let recovered = std::mem::replace(&mut held.read_failed, false);
            match list.take(cursor, page.memories, page.next) {
                Took::Shown => (true, None),
                Took::ReadOn(cursor) => (recovered, Some(cursor)),
                Took::Nothing => (recovered, None),
            }
        }
        Ok(_) => (false, None),
        Err(failure) => {
            if let Some(list) = held
                .pane_memories
                .get_mut(&query)
                .and_then(|pages| pages.get_mut(category))
            {
                list.stop_refresh();
            }
            log_failed(held.read_failed, read, &failure);
            (!std::mem::replace(&mut held.read_failed, true), None)
        }
    }
}

fn append<T, K: PartialEq>(rows: &mut Vec<T>, next: Vec<T>, key: impl Fn(&T) -> K) {
    for row in next {
        if !rows.iter().any(|held| key(held) == key(&row)) {
            rows.push(row);
        }
    }
}

fn decode<T: serde::de::DeserializeOwned>(
    read: &memories::Read<T>,
    answer: Result<Vec<u8>, CallError>,
) -> Result<T, memories::Failure> {
    let bytes = answer.map_err(|error| memories::Failure::from_call(&error))?;
    read.decode(&bytes).map(|reply| reply.data)
}

fn command_reply<T: serde::de::DeserializeOwned>(
    answer: Result<Vec<u8>, CallError>,
) -> Result<T, commands::Failure> {
    let bytes = answer.map_err(commands::Failure::from_call)?;
    commands::decode(&bytes)
}

fn replace<T: PartialEq>(held: &mut Option<T>, value: T) -> bool {
    if held.as_ref() == Some(&value) {
        false
    } else {
        *held = Some(value);
        true
    }
}

fn insert<T: PartialEq>(held: &mut BTreeMap<String, T>, key: String, value: T) -> bool {
    if held.get(&key) == Some(&value) {
        false
    } else {
        held.insert(key, value);
        true
    }
}

/// Applies a reply to the shared replies. A memory's or a run's detail also
/// reaches each window that has it open: the memory's edits not yet sent
/// follow the new reading, and a run or memory that is gone closes there.
fn apply_read(
    held: &mut Place,
    windows: &mut Windows,
    read: &MountedRead,
    answer: Result<Vec<u8>, CallError>,
) -> bool {
    let Some(owner) = &read.owner else {
        return false;
    };
    let project = owner.owner.as_deref();
    let answer = match read.op {
        Op::McMemoriesStats => decode(&memories::stats(owner.clone()), answer).map(|stats| {
            if stats.level == owner.level && Some(stats.owner.as_str()) == project.or(Some("self"))
            {
                match (&owner.level, project) {
                    (memories::Level::Workspace, Some(id)) => {
                        held.workspaces_unlisted.remove(id)
                            | insert(&mut held.workspace_stats, id.to_owned(), stats)
                    }
                    (_, Some(project)) => {
                        held.unknown_projects.remove(project)
                            | insert(&mut held.project_stats, project.to_owned(), stats)
                    }
                    (_, None) => replace(&mut held.you, stats),
                }
            } else {
                false
            }
        }),
        Op::McDreamerStatus => {
            let Some(project) = project else { return false };
            decode(&memories::dreamer_status(project), answer).map(|status| {
                status.project == project && insert(&mut held.dreamer, project.to_owned(), status)
            })
        }
        Op::McDreamerRuns => {
            let Some(project) = project else { return false };
            let cursor = read.params["cursor"].as_str();
            // The Dreamer tab shows this computer's runs only.
            let tab = read.place.is_none()
                && windows
                    .iter()
                    .any(|window| Shown::peek(&window.magic).shows_runs(project));
            let request = dreamer::runs_read(project, Paging::default());
            decode(&request, answer).map(|mut page| {
                if page.project != project {
                    return false;
                }
                dreamer::newest_first(&mut page.runs);
                if let Some(cursor) = cursor {
                    // Older runs are read only as a Dreamer tab scrolls.
                    let Some(current) = held
                        .runs
                        .get_mut(project)
                        .filter(|page| tab && page.next.as_deref() == Some(cursor))
                    else {
                        return false;
                    };
                    append(&mut current.runs, page.runs, |row| row.id);
                    dreamer::newest_first(&mut current.runs);
                    current.next = page.next.filter(|next| next != cursor);
                    return true;
                }
                // The first page serves a Dreamer tab and a Dreamer pane
                // alike, and another window may show either.
                let mut changed = insert(&mut held.pane_runs, project.into(), page.clone());
                if tab {
                    changed |= insert(&mut held.runs, project.into(), page);
                }
                changed
            })
        }
        Op::McDreamerRun => {
            let (Some(id), Some(project)) = (read.params["id"].as_u64(), project) else {
                return false;
            };
            let open = |view: &MagicView| view.shows_runs(project) && view.tabs.run == Some(id);
            if !windows
                .iter()
                .any(|window| open(Shown::peek(&window.magic)))
            {
                return false;
            }
            match decode(&memories::dreamer_run(id), answer) {
                Ok(detail) if detail.run.run.id == id && detail.run.project == project => {
                    for window in windows.ids() {
                        change_view(windows, window, |view| {
                            open(view) && view.tabs.run_in_view.take().is_some()
                        });
                    }
                    let runs = held.run_details.entry(project.to_owned()).or_default();
                    Ok(if runs.get(&id) == Some(&detail.run) {
                        false
                    } else {
                        runs.insert(id, detail.run);
                        true
                    })
                }
                Ok(_) => Ok(false),
                Err(memories::Failure::Refused {
                    kind: memories::RefusalKind::RunNotFound,
                    ..
                }) => {
                    for window in windows.ids() {
                        change_view(windows, window, |view| {
                            open(view) && {
                                view.toggle_run(id);
                                true
                            }
                        });
                    }
                    if let Some(runs) = held.run_details.get_mut(project) {
                        runs.remove(&id);
                    }
                    Ok(true)
                }
                Err(failure) => Err(failure),
            }
        }
        Op::McMemoriesGet => {
            let Some(id) = read.params["id"].as_u64() else {
                return false;
            };
            let open =
                |view: &MagicView| view.open_id() == Some(id) && view.destination.owner() == *owner;
            let open_in: Vec<WindowId> = windows
                .ids()
                .into_iter()
                .filter(|&window| open(Shown::peek(&windows.get(window).magic)))
                .collect();
            let Some(item) = open_in.first().and_then(|&window| {
                let (item, _) = Shown::peek(&windows.get(window).magic)
                    .memories
                    .detail_read()?;
                Some(item.clone())
            }) else {
                return false;
            };
            match decode(&memories::get(id), answer) {
                Ok(detail) => {
                    let memory = &detail.memory.memory;
                    // A save can bring a memory to where it already was, and
                    // its fields then still wait for that answer.
                    let awaited = open_in
                        .iter()
                        .any(|&window| Shown::peek(&windows.get(window).magic).awaits_reading());
                    if memory.level != owner.level
                        || Some(memory.owner.as_str()) != project.or(Some("self"))
                        || memory.id != id
                        || (!awaited && held.details.get(&id) == Some(&detail.memory))
                    {
                        Ok(false)
                    } else {
                        for &window in &open_in {
                            change_view(windows, window, |view| {
                                view.accept_detail(&detail.memory);
                                true
                            });
                        }
                        held.details.insert(id, detail.memory);
                        Ok(true)
                    }
                }
                Err(failure) => {
                    if let Some(change) = item.read_refused(&failure) {
                        for &window in &open_in {
                            change_view(windows, window, |view| {
                                view.forget_gone(&change);
                                view.memories.apply_column_change(&change);
                                view.close();
                                true
                            });
                        }
                        held.details.remove(&id);
                        Ok(true)
                    } else {
                        Err(failure)
                    }
                }
            }
        }
        Op::McObservationsPage => {
            let cursor = read.params.get("cursor").and_then(Value::as_str);
            if cursor.is_some() && cursor != held.observations_next.as_deref() {
                return false;
            }
            decode(
                &memories::observations(Paging {
                    limit: None,
                    cursor: cursor.map(str::to_owned),
                }),
                answer,
            )
            .map(|page| {
                let mut changed = held.observations_next != page.next;
                held.observations_next = page.next;
                if cursor.is_some() {
                    let rows = held.observations.get_or_insert_with(Vec::new);
                    for observation in page.observations {
                        if !rows.iter().any(|row| row.id == observation.id) {
                            rows.push(observation);
                            changed = true;
                        }
                    }
                } else {
                    changed |= replace(&mut held.observations, page.observations);
                }
                changed
            })
        }
        _ => return false,
    };
    // Magic Context knows only the projects it has a chat in, while the list
    // names every registered project, so a project row's counts can come back
    // `project_unknown`. It lists none of that project's memories and keeps
    // no nightly upkeep for it; it is not a read that failed, and must not
    // put the failure line on whichever page is showing. Neither the counts
    // nor the dreamer status ever come, so the refusals are kept: a pane
    // would otherwise wait for them forever, or say that there are none.
    let answer = match answer {
        // An older Magic Context lists no workspace. Its page says so in
        // the list's place, and the other pages have nothing to say about it.
        Err(failure)
            if read.op == Op::McMemoriesStats
                && owner.level == memories::Level::Workspace
                && workspaces_unlisted(&failure) =>
        {
            let Some(id) = project else { return false };
            let first = held.workspaces_unlisted.insert(id.to_owned());
            if first {
                log_failed(false, read, &failure);
            }
            Ok(first | held.workspace_stats.remove(id).is_some())
        }
        Err(memories::Failure::Refused {
            kind: memories::RefusalKind::ProjectUnknown,
            ..
        }) if matches!(read.op, Op::McMemoriesStats | Op::McDreamerStatus) => Ok(project
            .is_some_and(|project| match read.op {
                Op::McMemoriesStats => {
                    held.project_stats.remove(project).is_some()
                        | held.unknown_projects.insert(project.to_owned())
                }
                _ => held.dreamer_unknown.insert(project.to_owned()),
            })),
        // A status read that answers says Magic Context knows the project
        // now. Only a status read can take the refusal back: the refusal
        // came from one, and another read of the project may answer even
        // while the status is still refused.
        Ok(changed) if read.op == Op::McDreamerStatus => {
            Ok(changed | project.is_some_and(|project| held.dreamer_unknown.remove(project)))
        }
        other => other,
    };
    match answer {
        Ok(changed) => changed | std::mem::replace(&mut held.read_failed, false),
        Err(failure) => {
            log_failed(held.read_failed, read, &failure);
            !std::mem::replace(&mut held.read_failed, true)
        }
    }
}

/// The place shows one plain line when a read fails; the log says which read
/// and why, without what the person searches for. It says so once each time the
/// place goes from reading well to failing, so a read failing on every poll
/// doesn't fill the log.
fn log_failed(already: bool, read: &MountedRead, failure: &memories::Failure) {
    if !already {
        alfonso_core::log_line!(
            "memories: {:?} ({}) failed: {failure:?}",
            read.op,
            memories::for_log(&read.params)
        );
    }
}

type Plan = (Target, Vec<AppPreviewRequest>);

/// The write controls one window's Magic Context page shows, with the
/// previews each asks for. `lines` are the project tab's rows in sight.
fn plans(seen: Seen, lines: &[TabLine]) -> BTreeMap<Slot, Plan> {
    let (held, view) = (seen.held, seen.view);
    let subject = view.destination.subject();
    let mut plans = BTreeMap::new();
    plans.extend(removed::delete::plan(seen).map(|plan| (Slot::Leftovers, plan)));
    if view.destination == Destination::You
        && let Some(rows) = &held.observations
    {
        for at in view.observation_sight.clone() {
            let Some(row) = rows.get(at) else { break };
            let mut previews = Vec::new();
            if let Some(category) = view.keep_category(row) {
                previews.extend(Commands::observation_promote(row.id, category));
            }
            previews.extend(Commands::observation_dismiss(row.id));
            plans.insert(
                Slot::Observation(row.id),
                (Target::Observation(row.id), previews),
            );
        }
    }
    if view.tab == Tab::Notes {
        let plan = seen
            .project()
            .zip(seen.note())
            .and_then(|(project, note)| alfonso_core::panes::notes::project_actions(project, note));
        plans.extend(plan.map(|plan| (Slot::ProjectNote, plan)));
        return plans;
    }
    if view.tab != Tab::Memories {
        if let Some(project) = seen.project() {
            for line in lines {
                let plan = match *line {
                    TabLine::Task(at) => seen
                        .task_action(at)
                        .map(|(target, request)| (Slot::Task(at), (target, vec![request]))),
                    TabLine::Run(at) => seen.runs().and_then(|page| {
                        let run = page.runs.get(at)?;
                        let (target, request) = dreamer::RunRow::from(run).undo(project)?;
                        Some((Slot::Run(run.id), (target, vec![request])))
                    }),
                    _ => None,
                };
                if let Some((slot, plan)) = plan {
                    plans.insert(slot, plan);
                }
            }
        }
        return plans;
    }
    if let Some(id) = view.open_id() {
        let mut previews = Vec::new();
        if let (Some(detail), Some(draft)) = (seen.detail(), &view.draft) {
            previews.extend(
                draft
                    .edit()
                    .and_then(|edit| edit.preview(&subject, id).ok()),
            );
            for action in detail_actions(&detail.memory) {
                previews.extend(detail_request(&subject, id, *action));
            }
            if view.history_open == Some(id) {
                for at in view.history_sight.clone() {
                    if let Some(revision) =
                        detail.history.get(at).and_then(|history| history.revision)
                    {
                        previews.extend(Commands::memory_undo(&subject, id, revision));
                    }
                }
            }
        }
        plans.insert(
            Slot::Detail,
            (
                Target::Memory {
                    subject: subject.clone(),
                    ids: vec![id],
                },
                previews,
            ),
        );
    }
    if let Some(bar) = seen.bulk_bar() {
        let ids = bar.ids.to_vec();
        let previews = bar
            .actions
            .iter()
            .filter_map(|action| bulk_action(*action)?.preview(&subject, &ids).ok())
            .collect();
        plans.insert(Slot::Bulk, (Target::Memory { subject, ids }, previews));
    }
    plans
}

pub(crate) fn detail_request(
    subject: &commands::Subject,
    id: u64,
    action: Action,
) -> Option<AppPreviewRequest> {
    match action {
        Action::Archive => Commands::memory_archive(subject, &[id]).ok(),
        Action::Restore => Commands::memory_restore(subject, id).ok(),
        Action::Delete => Commands::memory_delete(subject, &[id]).ok(),
        _ => None,
    }
}

pub(crate) fn bulk_action(action: Action) -> Option<BulkAction> {
    match action {
        Action::Archive => Some(BulkAction::Archive),
        Action::Delete => Some(BulkAction::Delete),
        _ => None,
    }
}

/// Shows each window the write controls its own view has, and asks for the
/// previews they need. A control acts in the window it is pressed in, so
/// each window's lists, previews and pending runs are its own, and one
/// window's change leaves another's controls as they were.
fn show_commands(s: &mut App) {
    let windows = s.windows.ids();
    s.data
        .magic_context_driver
        .plans
        .retain(|(window, _)| windows.contains(window));
    for window in windows {
        let mut next = if visible(s, window) {
            let seen = Seen {
                held: &s.data.magic_context,
                view: view_of(s, window),
            };
            plans(seen, &crate::magic_context::tab_lines_in_sight(seen))
        } else {
            BTreeMap::new()
        };
        notes::plans(s, window, &mut next);
        let now = crate::gate::now(s);
        let driver = &mut s.data.magic_context_driver;
        let at = match driver.plans.iter().position(|(held, _)| *held == window) {
            Some(at) => at,
            None => {
                driver.plans.push((window, BTreeMap::new()));
                driver.plans.len() - 1
            }
        };
        let shown = &mut driver.plans[at].1;
        // The pending bulk bar has no actionable buttons. Keep the submitted
        // preview visible to dispatch so a stale answer can refresh it once.
        if let Some((target, previews)) = next.get_mut(&Slot::Bulk)
            && previews.is_empty()
            && let Some((previous, submitted)) = shown.get(&Slot::Bulk)
            && previous == target
        {
            previews.clone_from(submitted);
        }
        if *shown == next {
            continue;
        }
        shown.clone_from(&next);
        let mut reads = Vec::new();
        let view = &mut *s.windows.get_mut(window).magic;
        for (slot, dispatch) in &mut view.commands {
            if !next.contains_key(slot) {
                dispatch.show(None, [], now);
            }
        }
        for (slot, (target, previews)) in next {
            let dispatch = view.commands.entry(slot).or_default();
            reads.push((slot, dispatch.show(Some(target), previews, now)));
        }
        for (slot, due) in reads {
            send_reads(s, window, slot, due);
        }
    }
}

fn send_reads(s: &mut App, window: WindowId, slot: Slot, reads: Vec<CommandRead>) {
    for read in reads {
        send(
            s,
            match read {
                CommandRead::List(list) => Token::List(window, slot, list),
                CommandRead::Preview(preview) => Token::Preview(window, slot, preview),
            },
        );
    }
}

/// Applies a run's reply to the window whose press sent it. What the run
/// did is shared: the bulk run's outcome shows in every window that lists
/// its owner, and a memory or run it removed closes in every window.
fn apply_run(
    s: &mut App,
    window: WindowId,
    slot: Slot,
    run: &AppRunRequest,
    answer: Result<commands::RunReply, commands::Failure>,
) -> bool {
    let now = crate::gate::now(s);
    if slot == Slot::Leftovers {
        let changed = removed::delete::run_answered(s, window, run, answer.as_ref());
        return changed
            | change_view(&mut s.windows, window, |view| {
                let Some(dispatch) = view.commands.get_mut(&slot) else {
                    return false;
                };
                dispatch.apply_run(&run.request_id, answer, &MountedReads::default(), now);
                true
            });
    }
    if !s
        .windows
        .find(window)
        .is_some_and(|state| Shown::peek(&state.magic).commands.contains_key(&slot))
    {
        return false;
    }
    // An edit of the opened memory that went through, and the importance it
    // sent: the fields then follow what Magic Context made of it.
    let argument = |key: &str| run.args.get(key).and_then(Value::as_u64);
    let applied = matches!(&answer, Ok(reply) if reply.outcome == "applied");
    let saved = (applied && slot == Slot::Detail && run.id.ends_with("_memory_edit"))
        .then(|| argument("id"))
        .flatten();
    if applied && let commands::Subject::Project { project_id } = &run.subject {
        removed::changed(s, project_id);
    }
    let mounted = &s.data.magic_context_driver.wanted;
    let windows = &mut s.windows;
    let mut update = None;
    Shown::apply(&mut s.data.magic_context, |held| {
        let before = held.pages.revision();
        change_view(windows, window, |view| {
            let Some(dispatch) = view.commands.get_mut(&slot) else {
                return false;
            };
            if slot == Slot::Bulk {
                view.memories
                    .apply_bulk_reply(&run.request_id, answer.as_ref(), &mut held.pages);
            }
            update = Some(dispatch.apply_run(&run.request_id, answer, mounted, now));
            if let Some(id) = saved {
                view.saved(id, argument("importance"));
            }
            true
        });
        held.pages.revision() != before
    });
    let Some(update) = update else {
        return false;
    };
    if let Some(change) = &update.column {
        use alfonso_core::magic_context::dispatch::{ColumnChange::Missing, OpenItem};
        for window in s.windows.ids() {
            change_view(&mut s.windows, window, |view| {
                let picked = view.memories.picked().len();
                let forgotten = view.forget_gone(change);
                let mut changed = view.memories.apply_column_change(change);
                if changed {
                    view.close();
                }
                // The memory open here may be another than the one that went.
                changed |= forgotten;
                changed |= picked != view.memories.picked().len();
                if let Missing(OpenItem::Run { project, id }) = change
                    && view.project() == Some(project)
                    && view.tabs.run == Some(*id)
                {
                    view.toggle_run(*id);
                    changed = true;
                }
                changed
            });
        }
    }
    for read in update.rereads {
        queue(&mut s.data.magic_context_driver, read);
    }
    for preview in update.previews {
        send(s, Token::Preview(window, slot, preview));
    }
    true
}

fn shown(
    s: &App,
    which: impl Which,
    slot: Slot,
    params: &AppPreviewRequest,
    control: &Control,
) -> bool {
    let window = s.windows.id_of(which);
    let state = s.windows.get(window);
    connected(s)
        && state.menu.is_none()
        && match slot {
            // A note's commands stand in its own dialog, so they are shown
            // only while that dialog is the one on top.
            Slot::Note(pane) => notes::plan(s, window, pane),
            Slot::Leftovers if visible(s, window) => {
                let seen = Seen {
                    held: &s.data.magic_context,
                    view: view_of(s, window),
                };
                seen.project()
                    .filter(|project| {
                        crate::magic_context::is_leftovers_question(state.dialog.as_ref(), project)
                    })
                    .and_then(|_| removed::delete::plan(seen))
            }
            _ if visible(s, window) && state.dialog.is_none() => {
                let seen = Seen {
                    held: &s.data.magic_context,
                    view: view_of(s, window),
                };
                plans(seen, &crate::magic_context::tab_lines_in_sight(seen)).remove(&slot)
            }
            _ => None,
        }
        .is_some_and(|(target, requests)| {
            s.data
                .magic_context_driver
                .plans
                .iter()
                .find(|(held, _)| *held == window)
                .and_then(|(_, plans)| plans.get(&slot))
                .is_some_and(|(was, _)| &target == was)
                // A change that goes out again is the one that was sent,
                // whatever its button would send now.
                && (control.goes_again() || requests.contains(params))
        })
        && view_of(s, window)
            .commands
            .get(&slot)
            .is_some_and(|dispatch| dispatch.still_shown(control))
}

/// Sends `request`, which a press or a hold let through; `again` when it was
/// sent before and its answer was lost.
fn run(s: &mut App, window: WindowId, slot: Slot, request: Box<AppRunRequest>, again: bool) {
    if slot == Slot::Leftovers {
        if !again && let Some(epoch) = removed::delete::begin(s, window, &request) {
            send(s, Token::LeftoversRun(window, epoch, request));
        }
        return;
    }
    if slot == Slot::Bulk {
        let action = if request.id.ends_with("_archive") {
            BulkAction::Archive
        } else {
            BulkAction::Delete
        };
        let request_id = request.request_id.clone();
        s.change_magic(window, |view, pages| {
            let pick = view.memories.picked().to_vec();
            view.memories
                .begin_bulk(request_id, action, &pick, again, pages);
        });
    }
    if slot == Slot::Detail
        && request.id.ends_with("_memory_edit")
        && let (Some(id), Some(text)) = (
            request.args.get("id").and_then(Value::as_u64),
            request.args.get("content").and_then(Value::as_str),
        )
    {
        Shown::quiet(&mut s.windows.get_mut(window).magic).sent(id, text);
    }
    send(s, Token::Run(window, slot, request));
}

pub(crate) fn press(
    s: &mut App,
    slot: Slot,
    params: &AppPreviewRequest,
    control: &Control,
    key: &str,
    tx: &Tx,
) {
    if !shown(s, tx.window_key(), slot, params, control) {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    let now = crate::gate::now(s);
    let press = s.press_kind(key, tx);
    let state = s.windows.get_mut(window);
    let gate = &mut state.gate;
    if let Some(request) = state
        .magic
        .commands
        .get_mut(&slot)
        .and_then(|dispatch| dispatch.press(control, press, gate, now))
    {
        run(s, window, slot, Box::new(request), control.goes_again());
    }
}

struct Held {
    /// The window the hold started in, whose poll times it.
    window: WindowId,
    slot: Slot,
    params: AppPreviewRequest,
    shown: Control,
    key: String,
    hold: CommandHold,
    pointer: bool,
    deadline: f64,
    deadline_seen_at: Option<f64>,
}

pub(crate) enum HoldInput {
    Pointer(alfonso_core::gate::Press),
    Key,
}

pub(crate) fn hold(
    s: &mut App,
    slot: Slot,
    params: &AppPreviewRequest,
    control: &Control,
    key: &str,
    input: HoldInput,
    tx: &mut Tx,
) {
    if !shown(s, tx.window_key(), slot, params, control)
        || s.windows.get(tx.window_key()).holds.is_holding()
        || !*s.windows.get(tx.window_key()).window_active
        || !tx.window_visible()
    {
        return;
    }
    let (pointer, press) = match input {
        HoldInput::Pointer(press) => (true, press),
        HoldInput::Key => (false, s.press_kind(key, tx)),
    };
    let now = crate::gate::now(s);
    let window = s.windows.id_of(tx.window_key());
    let state = s.windows.get_mut(window);
    let Some(hold) = state.magic.commands.get(&slot).and_then(|dispatch| {
        dispatch.begin_hold(control, key, press, &mut state.holds, &mut state.gate, now)
    }) else {
        return;
    };
    let driver = &mut s.data.magic_context_driver;
    driver.holds.retain(|held| held.window != window);
    driver.holds.push(Held {
        window,
        slot,
        params: params.clone(),
        shown: control.clone(),
        key: key.to_owned(),
        hold,
        pointer,
        deadline: tx.clock() + alfonso_core::magic_context::dispatch::HOLD.as_secs_f64(),
        deadline_seen_at: None,
    });
    tx.wake_at(tx.clock() + alfonso_core::hold::TICK.as_secs_f64());
}

pub(crate) fn release(s: &mut App, which: impl Which, key: &str) -> bool {
    if !s.windows.has(which) {
        return false;
    }
    let window = s.windows.id_of(which);
    let holds = &s.data.magic_context_driver.holds;
    let Some(at) = holds
        .iter()
        .position(|held| held.key == key && held.window == window)
    else {
        return false;
    };
    s.data.magic_context_driver.holds.remove(at);
    s.windows.get_mut(window).holds.let_go();
    true
}

fn tick_hold(s: &mut App, tx: &mut Tx) -> bool {
    // A hold is timed by the poll of the window it started in, on that
    // window's clock and keyboard, and its control is that window's own;
    // another window's poll leaves it alone. A hold whose window has closed
    // goes with it.
    let windows = &s.windows;
    let driver = &mut s.data.magic_context_driver;
    if driver.holds.iter().any(|held| !windows.has(held.window)) {
        driver.holds.retain(|held| windows.has(held.window));
    }
    let Some(window) = s.windows.id(tx.window_key()) else {
        return false;
    };
    let holds = &mut s.data.magic_context_driver.holds;
    let Some(at) = holds.iter().position(|held| held.window == window) else {
        return false;
    };
    let mut held = holds.remove(at);
    if !*s.windows.get(held.window).window_active
        || !tx.window_visible()
        || (!held.pointer && tx.focused() != Some(&held.key))
        || !shown(s, held.window, held.slot, &held.params, &held.shown)
    {
        s.windows.get_mut(held.window).holds.let_go();
        return true;
    }
    if tx.clock() >= held.deadline
        && crate::state::wait_past_deadline(tx, held.deadline, &mut held.deadline_seen_at)
    {
        s.data.magic_context_driver.holds.push(held);
        return false;
    }
    let now = crate::gate::now(s);
    let state = s.windows.get_mut(held.window);
    let dispatch = Shown::quiet(&mut state.magic)
        .commands
        .get_mut(&held.slot)
        .expect("shown command");
    match dispatch.tick_hold(&mut held.hold, &mut state.holds, &mut state.gate, now) {
        HoldTick::Running => {
            s.data.magic_context_driver.holds.push(held);
            tx.wake_at(tx.clock() + alfonso_core::hold::TICK.as_secs_f64());
        }
        HoldTick::Gone => {}
        HoldTick::Run(request) => run(s, held.window, held.slot, request, false),
    }
    true
}

const ATLAS: &str = "pj-atlas";

macro_rules! captured {
    ($name:literal) => {
        include_str!(concat!(
            "../../fixtures/mc-app-read-samples-v26/",
            $name,
            ".json"
        ))
    };
}

macro_rules! command_sample {
    ($name:literal) => {
        include_str!(concat!(
            "../../fixtures/mc-user-commands-samples-v4/",
            $name,
            ".json"
        ))
    };
}

macro_rules! latest {
    ($name:literal) => {
        include_str!(concat!(
            "../../fixtures/mc-app-read-samples-v29/",
            $name,
            ".json"
        ))
    };
}

macro_rules! latest_command {
    ($name:literal) => {
        include_str!(concat!(
            "../../fixtures/mc-user-commands-samples-v5/",
            $name,
            ".json"
        ))
    };
}

fn response(fixture: &str) -> Vec<u8> {
    let fixture: Value = serde_json::from_str(fixture).expect("recorded read fixture");
    serde_json::to_vec(&fixture["response"]).expect("recorded read body")
}

fn envelope(body: &str) -> Vec<u8> {
    format!(r#"{{"result":{body}}}"#).into_bytes()
}

macro_rules! leftovers_sample {
    ($name:literal) => {
        include_str!(concat!(
            "../../fixtures/mc-user-commands-leftovers-delete-v1/",
            $name,
            ".json"
        ))
    };
}

pub(crate) fn leftovers_declaration() -> Value {
    let description: Value =
        serde_json::from_str(leftovers_sample!("describe")).expect("command recording");
    let declaration = description["commands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|cmd| cmd["id"] == commands::magic_context::PROJECT_LEFTOVERS_DELETE)
        .unwrap();
    serde_json::json!({"module":"magic-context","command":declaration})
}

fn declared() -> Vec<u8> {
    let description: Value =
        serde_json::from_str(command_sample!("describe")).expect("command recording");
    let list: Vec<_> = description["commands"]
        .as_array()
        .expect("commands")
        .iter()
        .map(|command| serde_json::json!({"module":"magic-context","command":command}))
        .collect();
    serde_json::to_vec(&serde_json::json!({"result":{"commands":list}})).unwrap()
}

fn recorded_preview(id: &str) -> Option<Vec<u8>> {
    Some(envelope(match id {
        "workspace_memory_archive" => command_sample!("workspace-memory-archive-preview"),
        // Only a workspace's archive is recorded; its other commands answer
        // in the shape a project's do.
        "workspace_memory_edit" | "project_memory_edit" => {
            command_sample!("project-memory-edit-preview")
        }
        "project_memory_archive" => command_sample!("project-memory-archive-preview"),
        "workspace_memory_delete" | "project_memory_delete" => {
            command_sample!("project-memory-delete-preview")
        }
        "workspace_memory_undo" | "project_memory_undo" => {
            command_sample!("project-memory-undo-preview")
        }
        "observation_promote" => command_sample!("observation-promote-preview"),
        "observation_dismiss" => command_sample!("observation-dismiss-preview"),
        "note_dismiss" => latest_command!("note-dismiss-preview"),
        "note_delete" => latest_command!("note-delete-preview"),
        "dreamer_run_now" => latest_command!("dreamer-run-now-preview"),
        "dreamer_undo_run" => latest_command!("dreamer-undo-run-preview"),
        _ => return None,
    }))
}

fn project_pages() -> Vec<memories::Memory> {
    let recorded = Owner {
        level: memories::Level::Project,
        owner: Some("pj-sample".into()),
    };
    let read = memories::page(recorded, MemoryFilter::default(), Paging::default());
    [captured!("memories-page"), captured!("memories-page-2")]
        .into_iter()
        .flat_map(|fixture| read.decode(&response(fixture)).unwrap().data.memories)
        .map(|mut row| {
            row.owner = ATLAS.into();
            row
        })
        .collect()
}

fn global_pages() -> Vec<memories::Memory> {
    let mut rows = memories::page(
        Destination::You.owner(),
        MemoryFilter::default(),
        Paging::default(),
    )
    .decode(&response(captured!("memories-page-global")))
    .unwrap()
    .data
    .memories;
    for row in &mut rows {
        row.importance = None;
    }
    rows
}

fn summary_detail() -> memories::MemoryDetail {
    memories::get(2)
        .decode(&response(captured!("memories-get-summary")))
        .unwrap()
        .data
        .memory
}

fn seed_pages(held: &mut Place, view: &MagicView, recordings: Vec<memories::Memory>) {
    let categories: Vec<_> = Seen { held, view }
        .categories()
        .map(|(key, _)| key.to_owned())
        .collect();
    for category in categories {
        let rows: Vec<_> = recordings
            .iter()
            .filter(|row| {
                row.category == category && alfonso_core::magic_context::memories::is_live(row)
            })
            .cloned()
            .collect();
        let owner = view.destination.owner();
        let Some(read) =
            view.memories
                .begin_page(&mut held.pages, Some(&category), PageStep::Start)
        else {
            continue;
        };
        held.pages.apply_page(
            &read,
            Ok(memories::MemoryPage {
                level: owner.level,
                owner: owner.owner.unwrap_or_else(|| "self".into()),
                memories: rows,
                next: None,
            }),
        );
    }
}

/// The window a scene draws, as the scene sets up its Magic Context.
fn scene_seen(s: &App) -> Seen<'_> {
    Seen {
        held: &s.data.magic_context,
        view: &s.windows.scene().magic,
    }
}

pub(crate) fn scene(s: &mut App, state: &str) {
    let story = state.strip_prefix("story-");
    let state = match story {
        Some("opened") => "you",
        Some("edited" | "left" | "changed" | "changed-all" | "changed-long") => "memories",
        Some(scene) => scene,
        None => state,
    };
    // The recorded Magic Context replies name pj-sample but do not include
    // a project registry. This scene binds that owner to the recorded Atlas
    // project so the same project supplies both the heading and memories.
    let registry: Value =
        serde_json::from_str(include_str!("../../fixtures/projects-place-v1/list.json")).unwrap();
    let list = registry
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["case"] == "list")
        .unwrap();
    let bytes = serde_json::to_vec(&list["reply"]).unwrap();
    s.data.projects.registry = Some(wire::projects::listing(&bytes).unwrap());
    let global = Destination::You.owner();
    let body = response(captured!("memories-stats-global"));
    let global_stats = memories::stats(global.clone()).decode(&body).unwrap();
    s.pin_sample_time(global_stats.as_of_ms);
    let held = &mut *s.data.magic_context;
    let view = &mut *s.windows.scene_mut().magic;
    view.scene_focus = true;
    let project = Destination::Project(ATLAS.into());
    held.you = Some(global_stats.data);
    let body = response(captured!("memories-stats"));
    let mut stats = project.stats_read().decode(&body).unwrap().data;
    stats.owner = ATLAS.into();
    held.project_stats.insert(ATLAS.into(), stats);
    let body = if matches!(state, "dreamer" | "run" | "panes") {
        response(latest!("dreamer-status"))
    } else {
        response(captured!("dreamer-status"))
    };
    let mut dreamer = memories::dreamer_status(ATLAS).decode(&body).unwrap().data;
    dreamer.project = ATLAS.into();
    held.dreamer.insert(ATLAS.into(), dreamer);
    if state == "you" {
        view.select(Destination::You, &mut held.pages);
        let body = response(captured!("observations-page"));
        held.observations = Some(
            memories::observations(Paging::default())
                .decode(&body)
                .unwrap()
                .data
                .observations,
        );
        seed_pages(held, view, global_pages());
    } else {
        view.select(project, &mut held.pages);
        seed_pages(held, view, project_pages());
        if state == "opened" {
            view.open(2, held);
            let mut detail = summary_detail();
            detail.memory.owner = ATLAS.into();
            view.accept_detail(&detail);
            held.details.insert(2, detail);
        } else if state == "selected" {
            for id in [2, 6, 3] {
                view.memories.toggle_pick(id, &mut held.pages);
            }
        }
    }
    if let Some(story) = story {
        storyboard::seed(s, story);
    }
    let view = &mut *s.windows.scene_mut().magic;
    view.row_focus = match scene_focus(&view.destination, &view.memories) {
        SceneFocus::Memory(id) => Some(id),
        SceneFocus::You | SceneFocus::Project(_) | SceneFocus::Workspace(_) => None,
    };
    seed_tabs(s, state);
    let seen = scene_seen(s);
    let plans = plans(seen, &crate::magic_context::tab_lines_in_sight(seen));
    let view = &mut *s.windows.scene_mut().magic;
    let now = Instant::now();
    for (slot, (target, previews)) in plans {
        let dispatch = view.commands.entry(slot).or_default();
        for read in dispatch.show(Some(target), previews, now) {
            if let CommandRead::List(list) = read {
                for read in dispatch.apply_list(list, commands::decode_list(&declared()), now) {
                    if let CommandRead::Preview(preview) = read
                        && let Some(bytes) = recorded_preview(&preview.params.id)
                    {
                        dispatch.apply_preview(&preview, commands::decode(&bytes));
                    }
                }
            }
        }
    }
    if state == "panes" {
        pane_scene(s);
    } else {
        s.show_view_keyed(TITLE);
    }
}

fn seed_tabs(s: &mut App, state: &str) {
    let held = &mut *s.data.magic_context;
    let windows = &mut s.windows;
    let owner = Destination::Project(ATLAS.into()).owner();
    match state {
        "dreamer" | "run" => {
            windows.scene_mut().magic.select_tab(Tab::Dreamer);
            let body = alias_response(latest!("dreamer-runs"), |result| {
                result["project"] = ATLAS.into()
            })
            .unwrap();
            apply_read(
                held,
                windows,
                &mounted(owner.clone(), &dreamer::runs_read(ATLAS, Paging::default())),
                Ok(body),
            );
            if state == "run" {
                windows.scene_mut().magic.toggle_run(2);
                let body = alias_response(latest!("dreamer-run"), |result| {
                    result["run"]["project"] = ATLAS.into()
                })
                .unwrap();
                apply_read(held, windows, &dreamer::opened_run(ATLAS, 2).1, Ok(body));
                let detail = &held.run_details[ATLAS][&2];
                let known: Vec<_> = detail
                    .changed_memory_ids
                    .iter()
                    .copied()
                    .chain(detail.dropped.iter().filter_map(|row| row.memory_id))
                    .collect();
                held.run_memories.extend(
                    project_pages()
                        .into_iter()
                        .filter(|row| known.contains(&row.id))
                        .map(|row| (row.id, Some(row))),
                );
            }
        }
        "dreamer-idle" => {
            windows.scene_mut().magic.select_tab(Tab::Dreamer);
            let status = held.dreamer.get_mut(ATLAS).unwrap();
            status.tasks.clear();
            status.lock = None;
            held.runs.insert(
                ATLAS.into(),
                memories::RunPage {
                    project: ATLAS.into(),
                    runs: Vec::new(),
                    next: None,
                },
            );
        }
        "panes" => {
            let mut kinds: BTreeMap<String, Vec<memories::Memory>> = BTreeMap::new();
            for memory in project_pages() {
                if alfonso_core::magic_context::memories::is_live(&memory) {
                    kinds
                        .entry(memory.category.clone())
                        .or_default()
                        .push(memory);
                }
            }
            let kinds = kinds
                .into_iter()
                .map(|(kind, rows)| (kind, Paged::new(rows, None)));
            held.pane_memories
                .insert(PaneQuery::live(ATLAS), kinds.collect());
        }
        _ => return,
    }
    // Headless scene capture does not fetch command previews from the daemon.
    let (tasks, runs) = crate::magic_context::tab_lists(scene_seen(s));
    let tabs = &mut s.windows.scene_mut().magic.tabs;
    tabs.task_sight = 0..tasks.len();
    tabs.sight = 0..runs.len();
}

pub(crate) fn pane_scene(s: &mut App) {
    use alfonso_core::views::{Axis, Child, Component, Extent, Node};
    let Some(agent) = s.model.agents.first_mut() else {
        return;
    };
    agent.project_id = Some(ATLAS.into());
    let agent = agent.id.clone();
    s.show_page("Focus");
    s.show_alone(agent.clone());
    let split = |axis, children| Node::Split { axis, children };
    let part = |node| Child {
        node,
        size: Extent::Fr(1.),
    };
    s.set_shown_root(Node::Group {
        id: 1,
        agent,
        root: Box::new(split(
            Axis::Row,
            vec![
                Child {
                    node: Node::pane(2, Component::Chat),
                    size: Extent::Fr(2.),
                },
                part(split(
                    Axis::Column,
                    vec![
                        part(Node::pane(3, Component::Memories)),
                        part(Node::pane(4, Component::Dreamer)),
                    ],
                )),
            ],
        )),
    });
    sync_pane_filters(s);
}

/// A sample home with no daemon connection, for the Notes pictures.
pub(crate) fn notes_home(
    s: &mut App,
    which: impl Which,
) -> (u64, alfonso_core::panes::notes::Home) {
    use alfonso_core::views::{Component, focus};

    s.show_page("Focus");
    let agent = &mut s.model.agents[0];
    agent.project_id = Some(ATLAS.into());
    let agent = agent.id.clone();
    s.show_alone(agent.clone());
    let mut focus = focus();
    if let alfonso_core::views::Node::Group { agent: subject, .. } = &mut focus {
        subject.clone_from(&agent);
    }
    s.set_shown_root(focus);
    notes_residence(s, &agent, "s");
    let [(pane, home)] = crate::magic_context::notes::shown(s, which)
        .try_into()
        .expect("one sample Notes pane");
    debug_assert!(s.shown_panes(which).contains(&(pane, Component::Notes)));
    (pane, home)
}

/// Gives a sample agent a named home session without a daemon connection.
pub(crate) fn notes_residence(s: &mut App, agent: &str, session: &str) {
    let key = ("opencode2".into(), session.into());
    s.data.residences.rows.insert(
        agent.to_owned(),
        serde_json::from_value(serde_json::json!({
            "agentId": agent, "activity": "idle",
            "residence": {"harness": key.0, "session": key.1, "state": "active"},
        }))
        .expect("sample home"),
    );
    s.data.runners.answered(
        key,
        Ok(Some("thalamus-harness".into())),
        None,
        Instant::now(),
    );
}

pub(crate) enum NotesScene {
    Rest,
    Preview,
    Open,
    Empty,
    Refused,
}

impl NotesScene {
    pub(crate) fn rest(s: &mut App) {
        notes_scene(s, Self::Rest);
    }
    pub(crate) fn preview(s: &mut App) {
        notes_scene(s, Self::Preview);
    }
    pub(crate) fn open(s: &mut App) {
        notes_scene(s, Self::Open);
    }
    pub(crate) fn empty(s: &mut App) {
        notes_scene(s, Self::Empty);
    }
    pub(crate) fn refused(s: &mut App) {
        notes_scene(s, Self::Refused);
    }
}

fn notes_scene(s: &mut App, scene: NotesScene) {
    use crate::magic_context::notes::View;
    use alfonso_core::{
        magic_context::dispatch::Dispatch,
        panes::notes::List,
        wire::memories::{Failure, Note, NotePage},
    };

    let (pane, home) = notes_home(s, s.windows.first_id());
    let now = s.fleet_model().now;
    let hour = 3_600_000;
    let rows = [
        (
            14,
            "Ask Ada whether the shop closes early on New Year’s Eve",
        ),
        (
            15,
            "Check: a pickup time at midnight lands on the wrong day\n\
             An order for 00:00 shows under the day before on the week page, but under the \
             right day on its own page.\n\n\
             ## What to check\n\n\
             - Whether the week page takes the day from the **order** or from the slot.\n\
             - Whether `opens_at` counts midnight as the end of a day or as its start.\n\
             - How the same order looks on the shop’s printed slip.\n\n\
             ## Then\n\n\
             1. Fix it where the slots are made, not on the page.\n\
             2. Add a test with an order at midnight on a Sunday.\n\n\
             > Ada saw it on the order for the wedding cake, so start there.",
        ),
        (
            48,
            "Compare the two calendar tools again when both have prices",
        ),
        (
            72,
            "The green of a free slot is hard to tell from the shop’s green",
        ),
        (73, "The price list doesn’t fit on a phone held upright"),
        (
            74,
            "Take the old opening hours out of the footer after the move",
        ),
    ];
    let notes = rows
        .into_iter()
        .enumerate()
        .map(|(i, (hours, content))| (i, hours, content.to_owned()))
        .chain((6..35).map(|i| {
            (
                i,
                75 + i as i64,
                format!(
                    "Look through the photos of week {} for the start page",
                    i + 1
                ),
            )
        }))
        .map(|(i, hours, content)| Note {
            id: i as u64 + 1,
            kind: "session".into(),
            status: "active".into(),
            content,
            created_at: now - hours * hour,
            updated_at: now - hours * hour,
            session: None,
            condition: None,
            ready_reason: None,
        })
        .collect();
    let mut list = List::default();
    list.answer(
        None,
        match scene {
            NotesScene::Rest | NotesScene::Preview | NotesScene::Open => {
                Ok(NotePage { notes, next: None })
            }
            NotesScene::Empty => Ok(NotePage {
                notes: vec![],
                next: None,
            }),
            NotesScene::Refused => Err(Failure::refusal("store_unavailable", "sample refusal")),
        },
    );
    let view = View::new(home.clone());
    let window = s.windows.first_id();
    let state = s.windows.get_mut(window);
    state.panes.notes.page = state.view.id.clone();
    state.panes.notes.by_pane.insert(pane, view);
    s.panes.notes.lists.insert(home.clone(), list);
    // The second note is the long one, written in Markdown.
    let id = 2;
    if matches!(scene, NotesScene::Preview) {
        crate::magic_context::notes::preview::stage(s, window, pane, id);
    }
    if matches!(scene, NotesScene::Open) {
        crate::magic_context::notes::dialog::stage(s, window, pane, &home, id);
        let (target, previews) = home.actions(id).unwrap();
        let mut dispatch = Dispatch::default();
        let now = crate::gate::now(s);
        for read in dispatch.show(Some(target), previews, now) {
            if let CommandRead::List(read) = read {
                for preview in dispatch.apply_list(read, commands::decode_list(&declared()), now) {
                    if let CommandRead::Preview(preview) = preview {
                        let reply = recorded_preview(&preview.params.id).unwrap();
                        dispatch.apply_preview(&preview, command_reply(Ok(reply)));
                    }
                }
            }
        }
        s.windows
            .scene_mut()
            .magic
            .commands
            .insert(Slot::Note(pane), dispatch);
    }
}

#[cfg(test)]
pub(crate) fn record_window(s: &mut App, calls: Calls) {
    scene(s, "you");
    let view = &mut *s.windows.scene_mut().magic;
    view.scene_focus = false;
    view.commands.clear();
    s.data.magic_context_driver.calls = Some(calls);
    s.show_view_keyed("Focus");
}

/// Holds back the recorded answers `hold` picks until [`release_held`], so a
/// test can hand an answer in after a newer one.
#[cfg(test)]
pub(crate) fn hold_answers(s: &mut App, hold: impl Fn(Op, &Value) -> bool + 'static) {
    s.data.magic_context_driver.hold = Some(Box::new(hold));
}

/// Hands in the answers held back, after any already in.
#[cfg(test)]
pub(crate) fn release_held(s: &mut App) {
    let driver = &mut s.data.magic_context_driver;
    driver.hold = None;
    let held = std::mem::take(&mut driver.held_back);
    driver.arrived.extend(held);
    s.wake_for_poll();
}

/// Has every list in sight of `project`'s memories read again, as Magic
/// Context's notice that they changed does.
#[cfg(test)]
pub(crate) fn memories_changed(s: &mut App, project: &str) {
    let change = WatchChange::Memories {
        level: memories::Level::Project,
        owner: project.into(),
    };
    let driver = &mut s.data.magic_context_driver;
    for read in driver.wanted.for_hint(&change) {
        queue(driver, read);
    }
    s.wake_for_poll();
}

/// The reads the Magic Context driver wants, and those due to be sent, each
/// by its operation and parameters.
#[cfg(test)]
pub(crate) fn reads_for_test(s: &App) -> [Vec<(Op, Value)>; 2] {
    let driver = &s.data.magic_context_driver;
    let wire = |reads: &[MountedRead]| {
        reads
            .iter()
            .map(|read| (read.op, read.params.clone()))
            .collect()
    };
    [wire(&driver.wanted.0), wire(&driver.due)]
}

#[cfg(test)]
pub(crate) fn recorded_call(op: Op, params: &Value) -> Option<Vec<u8>> {
    match op {
        Op::OccipitalCommandsList => Some(declared()),
        Op::OccipitalCommandsPreview => recorded_preview(params["id"].as_str()?),
        Op::OccipitalCommandsRun => Some(envelope(match params["id"].as_str()? {
            "project_memory_edit" => command_sample!("project-memory-edit-run"),
            "project_memory_archive" => command_sample!("project-memory-archive-run"),
            "workspace_memory_archive" => command_sample!("workspace-memory-archive-run"),
            "observation_dismiss" => command_sample!("observation-dismiss-run"),
            "note_dismiss" => latest_command!("note-dismiss-run"),
            "note_delete" => latest_command!("note-delete-run"),
            "dreamer_run_now" => latest_command!("dreamer-run-now-run"),
            "dreamer_undo_run" => latest_command!("dreamer-undo-run-run"),
            _ => return None,
        })),
        Op::McMemoriesStats if params["level"] == "global" => {
            Some(response(captured!("memories-stats-global")))
        }
        Op::McMemoriesStats if params["owner"] == ATLAS => {
            alias_response(captured!("memories-stats"), |_| {})
        }
        Op::McMemoriesGet if params["id"] == 2 => {
            alias_response(captured!("memories-get-summary"), |result| {
                result["memory"]["owner"] = ATLAS.into();
            })
        }
        Op::McMemoriesGet if params["id"] == 3 => {
            alias_response(latest!("memories-get-dreamer"), |result| {
                result["memory"]["owner"] = ATLAS.into();
            })
        }
        Op::McMemoriesGet if params["id"] == 4 => {
            alias_response(latest!("memories-get-person"), |result| {
                result["memory"]["owner"] = ATLAS.into()
            })
        }
        Op::McMemoriesGet if params["id"] == 7 => {
            alias_response(latest!("memories-get-no-history"), |result| {
                result["memory"]["owner"] = ATLAS.into()
            })
        }
        Op::McMemoriesPage if params["level"] == "global" => {
            alias_response(captured!("memories-page-global"), |result| {
                result["owner"] = "self".into();
                for row in result["memories"].as_array_mut().unwrap() {
                    row["importance"] = Value::Null;
                }
            })
        }
        Op::McMemoriesPage if params["owner"] == ATLAS => {
            let category = params["category"].as_str()?;
            alias_response(captured!("memories-page"), |result| {
                let second: Value =
                    serde_json::from_slice(&response(captured!("memories-page-2"))).unwrap();
                let mut both = result["memories"].as_array().unwrap().clone();
                both.extend(
                    second["result"]["memories"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .cloned(),
                );
                both.retain(|row| row["category"] == category);
                for row in &mut both {
                    row["owner"] = ATLAS.into();
                }
                result["memories"] = both.into();
                result.as_object_mut().unwrap().remove("next");
            })
        }
        Op::McObservationsPage if params.get("cursor").is_none() => {
            Some(response(captured!("observations-page")))
        }
        Op::McObservationsPage => Some(response(captured!("observations-page-2"))),
        Op::McDreamerStatus if params["project"] == ATLAS => {
            alias_response(latest!("dreamer-status"), |result| {
                result["project"] = ATLAS.into()
            })
        }
        Op::McDreamerRuns if params["project"] == ATLAS && params["cursor"].is_null() => {
            alias_response(latest!("dreamer-runs"), |result| {
                result["project"] = ATLAS.into()
            })
        }
        Op::McDreamerRuns if params["project"] == ATLAS => {
            alias_response(latest!("dreamer-runs-2"), |result| {
                result["project"] = ATLAS.into()
            })
        }
        Op::McDreamerRun if params["id"] == 2 => alias_response(latest!("dreamer-run"), |result| {
            result["run"]["project"] = ATLAS.into()
        }),
        Op::McDreamerRun if params["id"] == 3 => {
            alias_response(latest!("dreamer-run-running"), |result| {
                result["run"]["project"] = ATLAS.into()
            })
        }
        _ => None,
    }
}

fn alias_response(fixture: &str, project: impl FnOnce(&mut Value)) -> Option<Vec<u8>> {
    let mut body: Value = serde_json::from_slice(&response(fixture)).unwrap();
    let result = &mut body["result"];
    if result.get("owner").is_some() {
        result["owner"] = ATLAS.into();
    }
    project(result);
    Some(serde_json::to_vec(&body).unwrap())
}

#[cfg(test)]
pub(crate) fn busy(s: &mut App) {
    use memories::CategoryCount;
    use serde_json::json;

    scene(s, "memories");
    s.data.projects.registry = Some(serde_json::from_value(json!({
        "workspaces": (0..8).map(|i| json!({"workspaceId": format!("ws-{i}"), "name": format!("Workspace {i}")})).collect::<Vec<_>>(),
        "projects": (0..40).map(|i| json!({"projectId": if i == 0 { ATLAS.to_owned() } else { format!("pj-{i}") }, "workspaceId": format!("ws-{}", i / 5), "name": format!("Project {i:02} with a name long enough to make room for its memory count")})).collect::<Vec<_>>(),
    })).unwrap());
    let held = &mut *s.data.magic_context;
    let view = &mut *s.windows.scene_mut().magic;
    let stats = held.project_stats.get_mut(ATLAS).unwrap();
    stats.by_category = (0..6)
        .map(|i| {
            (
                format!("project:category-{i}"),
                CategoryCount {
                    active: 500,
                    archived: 0,
                    permanent: 0,
                },
            )
        })
        .collect();
    stats.total = 3_000;
    // Start the list again on the same query, its scene pages gone.
    view.memories =
        alfonso_core::magic_context::memories::MemoryView::new(view.memories.key().clone());
    held.pages = Default::default();
    let example = project_pages().swap_remove(0);
    let all = (0..3_000)
        .map(|i| memories::Memory {
            id: i + 1,
            category: format!("project:category-{}", i / 500),
            content: format!("Busy memory {}. {}", i + 1, example.content),
            ..example.clone()
        })
        .collect();
    seed_pages(held, view, all);
    for i in 1..=200 {
        view.memories.toggle_pick(i, &mut held.pages);
    }
    view.open(1, held);
    // Measure the busy editor with the history list actually mounted.
    view.history_open = Some(1);
    view.history_sight = 0..6;
    view.row_focus = Some(1);
    let mut detail = memories::get(2)
        .decode(&response(captured!("memories-get-summary")))
        .unwrap()
        .data
        .memory;
    detail.memory = view
        .memories
        .page(&held.pages, Some("project:category-0"))
        .unwrap()
        .rows()
        .unwrap()[0]
        .clone();
    let one = detail.history[0].clone();
    detail.history = (0..50)
        .map(|i| memories::History {
            revision: Some(51 - i),
            ..one.clone()
        })
        .collect();
    view.accept_detail(&detail);
    held.details.insert(detail.memory.id, detail);
}

#[cfg(test)]
pub(crate) fn busy_tabs(s: &mut App, state: &str) {
    busy(s);
    if state == "panes" {
        let seen = scene_seen(s);
        let pages = seen
            .categories()
            .map(|(category, _)| {
                let rows = seen.page(Some(category)).unwrap().rows().unwrap().to_vec();
                (category.to_owned(), Paged::new(rows, None))
            })
            .collect();
        s.data
            .magic_context
            .pane_memories
            .insert(PaneQuery::live(ATLAS), pages);
        pane_scene(s);
    } else {
        seed_tabs(s, state);
        let run = s.windows.scene().magic.tabs.run;
        if let Some(detail) = run.and_then(|run| {
            s.data
                .magic_context
                .run_details
                .get_mut(ATLAS)?
                .get_mut(&run)
        }) {
            detail.changed_memory_ids = (1..=100).collect();
        }
    }
}
