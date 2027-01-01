//! The quick-session rail's reads: one engine and one driver for the whole
//! app, fed the computers the rail may list and the one exact link each was
//! proven over, and the rail consumers of every window that shows the
//! Sessions list.
//!
//! The pass runs once per poll, after Projects and the account have taken
//! what arrived, so it sees this poll's directory read and the account's
//! latest links. Answers from the driver's tasks come back as changes on
//! the app's change channel and wait in [`Host`] until the pass has handed
//! the driver its current links; only then are they delivered, so an answer
//! over a link that has since been replaced is never taken for the new
//! link's.
//!
//! A computer whose session some window shows, or goes back to, is held as
//! well, whatever the rail lists: what the window reads and sends rests on
//! that computer's list ([`proof`]).
//!
//! What a window shows is held per window in `Data::quick_session_rails`,
//! written only when a computer is listed or dropped, a consumer is taken
//! or let go, a status changes, or rows may have changed.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;

use alfonso_core::panes::quick_sessions::{
    ConsumerId, OwnerKey, RailLabel, RowKey, ScopeStatus, Sessions,
};
use alfonso_core::wire::bindings::{Computer, LinkAnswer};
use alfonso_core::wire::conn::Conn;
use alfonso_core::wire::places::PairedComputer;
use alfonso_core::wire::quick_sessions::Activity;
use alfonso_core::wire::quick_sessions::driver::{Binding, Driver, Event, Sink};
use alfonso_core::wire::residence::LastTurnFailed;
use tokio::task::AbortHandle;
use tokio::time::Instant;

use super::{Data, Live};
use crate::shown::{Change, Shown, ShownBy};
use crate::state::window::WindowState;
use crate::state::{App, Which};

pub(crate) mod activity;
mod adapter;
pub(crate) mod area;
mod cache;
pub(crate) mod chats;
pub(crate) mod deletes;
pub(crate) mod forms;
pub(crate) mod look;
pub(crate) mod models;
mod proof;
pub(crate) mod readers;
pub(crate) mod readiness;
pub(crate) mod rename;
pub(crate) mod restore;
pub(crate) mod saves;
pub(crate) mod scene;

pub(crate) use adapter::Standing;
use adapter::{Evidence, LocalLink, On, Owners, Route};

#[cfg(test)]
pub(crate) mod recorders;
#[cfg(test)]
pub(crate) mod tests;

/// Rows asked for in each list page.
const PAGE: u32 = 50;

/// The engine, the driver and what the pass keeps between polls. The rail
/// draws from `Data::quick_session_rails` instead; of this, a draw reads only
/// what [`readers`] keeps, which is tracked on its own.
pub(crate) struct Host {
    engine: Sessions,
    /// Made with the app's connection runtime, once there is one.
    driver: Option<Driver>,
    owners: Owners,
    /// The links last handed to the driver.
    bindings: Vec<Binding>,
    interactions: readiness::Readiness,
    /// Quick sessions' chats: their transcripts, each window's unsent words
    /// and what was pressed for, each under the chat's whole key.
    pub(crate) chats: chats::Chats,
    pub(crate) restore: Shown<restore::Choices>,
    /// What the panes beside a session's Chat read of it.
    pub(crate) readers: readers::Readers,
    /// The deletes asked for, and what each window has yet to do of those
    /// that ended.
    pub(crate) deletes: deletes::Deletes,
    /// The answers to changes of sessions' models.
    models: models::Models,
    renames: rename::Renames,
    /// The last number given to a visit to a session, and those given to the
    /// panes visits are drawn in. None is given twice.
    last_visit: u64,
    pane_numbers: area::visit::Numbers,
    /// The hold on the list of each computer whose session a window shows or
    /// goes back to.
    holds: BTreeMap<OwnerKey, ConsumerId>,
    /// Which shown sessions' rows are proved, as the pass last saw.
    proofs: proof::Proofs,
    /// What the pass saw of those lists for the sessions' Cache panes.
    lists: cache::Lists,
    /// The first messages' forms of every window.
    pub(crate) forms: forms::Forms,
    /// The changes of a computer's three personas on their way, from any
    /// window's sheet.
    saves: saves::Saves,
    /// Answers the driver's tasks sent, waiting for the next pass.
    staged: Vec<Event>,
    /// Computers an account change took out of scope since the last pass.
    dropped: BTreeSet<OwnerKey>,
    /// Computers a test asks the persona choices of, beside those a first
    /// message's form in sight and a session in sight is on. The rail alone
    /// never reads them.
    personas: BTreeSet<OwnerKey>,
    /// The computers whose persona choices are read again once.
    refresh: BTreeSet<OwnerKey>,
    /// The one wake set for the driver's next due time.
    wake: Option<(Instant, AbortHandle)>,
    /// Whether a window has shown the Sessions list or persona choices were
    /// asked for since the app started. Until then the pass only notes which
    /// computer each paired link was made for.
    active: bool,
    /// The links' revision and the binding table's version those notes
    /// were last taken at.
    witnessed: Option<(u64, u64)>,
    /// Moves the pass's clock on in a test, past a deadline the driver set.
    #[cfg(test)]
    pub(crate) ahead: std::time::Duration,
    /// How each computer stood after each pass that changed it.
    #[cfg(test)]
    pub(crate) record: BTreeMap<OwnerKey, Vec<Standing>>,
    /// How many times a pass asked for another poll to recheck a link.
    #[cfg(test)]
    pub(crate) rechecks: u64,
    /// The computers the driver refused in the last pass.
    #[cfg(test)]
    pub(crate) rejected: Vec<OwnerKey>,
    /// Changes the account's links at the start of the next pass, after the
    /// binding table was worked out in that poll.
    #[cfg(test)]
    pub(crate) before_pass: Option<LinksChange>,
    /// While set, the driver's answers are kept here instead of being
    /// delivered, so a test can hand them over later.
    #[cfg(test)]
    pub(crate) stash: Option<Vec<Event>>,
    /// How many times a pass asked the engine for a list's rows.
    #[cfg(test)]
    pub(crate) projections: u64,
}

/// A test's change to the account's links.
#[cfg(test)]
pub(crate) type LinksChange = Box<dyn FnOnce(&mut super::links::Links)>;

impl Default for Host {
    fn default() -> Self {
        Self {
            engine: Sessions::new(PAGE),
            driver: None,
            owners: Owners::default(),
            bindings: Vec::new(),
            interactions: readiness::Readiness::default(),
            chats: chats::Chats::default(),
            restore: Default::default(),
            readers: readers::Readers::default(),
            deletes: deletes::Deletes::default(),
            models: models::Models::default(),
            renames: rename::Renames::default(),
            last_visit: 0,
            pane_numbers: area::visit::Numbers::default(),
            holds: BTreeMap::new(),
            proofs: proof::Proofs::default(),
            lists: cache::Lists::default(),
            forms: forms::Forms::default(),
            saves: saves::Saves::default(),
            staged: Vec::new(),
            dropped: BTreeSet::new(),
            personas: BTreeSet::new(),
            refresh: BTreeSet::new(),
            wake: None,
            active: false,
            witnessed: None,
            #[cfg(test)]
            ahead: std::time::Duration::ZERO,
            #[cfg(test)]
            record: BTreeMap::new(),
            #[cfg(test)]
            rechecks: 0,
            #[cfg(test)]
            rejected: Vec::new(),
            #[cfg(test)]
            before_pass: None,
            #[cfg(test)]
            stash: None,
            #[cfg(test)]
            projections: 0,
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        if let Some((_, wake)) = self.wake.take() {
            wake.abort();
        }
    }
}

impl Host {
    /// The computers whose persona choices are wanted now. `sessions` are
    /// those whose session some window shows: the same answer says whether
    /// the computer changes a session's model.
    fn personas_wanted(&self, sessions: BTreeSet<OwnerKey>) -> BTreeSet<OwnerKey> {
        self.personas
            .iter()
            .chain(self.forms.personas())
            .cloned()
            .chain(sessions)
            .collect()
    }

    /// The link the last pass handed the driver for `owner`, if it has one.
    pub(crate) fn binding(&self, owner: &OwnerKey) -> Option<&Binding> {
        self.bindings.iter().find(|binding| &binding.owner == owner)
    }

    /// The title the session of row `row` has, while the list holds that row.
    pub(crate) fn title(&self, row: &RowKey) -> Option<String> {
        self.engine.row(row)?.title.clone()
    }

    pub(crate) fn project_id(&self, row: &RowKey) -> Option<&str> {
        self.engine.row(row)?.project_id.as_deref()
    }

    pub(crate) fn last_failure_at(&self, row: &RowKey) -> Option<i64> {
        Some(self.engine.row(row)?.last_turn_failed.as_ref()?.at_ms)
    }

    pub(crate) fn confirmed_absent(&self, row: &RowKey) -> bool {
        self.engine.confirmed_absent(row)
    }

    fn now(&self) -> Instant {
        #[cfg(test)]
        return Instant::now() + self.ahead;
        #[cfg(not(test))]
        Instant::now()
    }

    /// The engine, for a test that checks what it holds.
    #[cfg(test)]
    pub(crate) fn engine(&self) -> &Sessions {
        &self.engine
    }
}

/// What one window's Sessions list holds, by window number.
pub(crate) type Rails = BTreeMap<u64, Rail>;

/// One window's Sessions list: the computers it lists and its hold on each.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Rail {
    /// Whether a directory read has named this computer yet. Until it has,
    /// the list is still loading, never empty.
    pub(crate) identified: bool,
    pub(crate) owners: BTreeMap<OwnerKey, Held>,
    /// Raised whenever the rows of a computer the window holds may have
    /// changed.
    pub(crate) revision: u64,
    /// The rows of every computer the window holds, newest first, as the
    /// engine last listed them. Shared with every window holding the same
    /// computers, so keeping a copy per window costs nothing.
    pub(crate) rows: Arc<Vec<Line>>,
    /// Whether some computer was ready for new quick sessions when the pass
    /// last looked ([`readiness::entry_ready`]). A draw reads this, never the
    /// links themselves; a press checks readiness again.
    pub(crate) ready: bool,
}

/// One session row as the rail draws it, copied out of the engine so a
/// draw never reads the engine itself.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Line {
    /// The computer and row id the row is selected by.
    pub(crate) key: RowKey,
    /// The title the computer gave the session, if it gave one. Without one
    /// the rail calls it a new session, over its folder and start time.
    pub(crate) title: Option<String>,
    /// The folder the session opened in, exactly as the computer gave it.
    /// Empty where that folder is the session's own ([`Self::own_folder`]).
    pub(crate) folder: String,
    /// Whether the session has a folder of its own, made for it alone: the
    /// rail then says No project, and never that folder's name, which only
    /// holds an id.
    pub(crate) own_folder: bool,
    /// The computer's name as the row gives it, for display only.
    pub(crate) computer: String,
    /// Whether the session is on the computer the app runs on, which the
    /// rail leaves unnamed.
    pub(crate) here: bool,
    pub(crate) created_at_ms: u64,
    pub(crate) activity: Option<Activity>,
    pub(crate) last_activity_at_ms: Option<u64>,
    pub(crate) last_turn_failed: Option<LastTurnFailed>,
}

/// A window's hold on one listed computer's sessions.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Held {
    pub(crate) consumer: ConsumerId,
    /// Whether the computer has a link now. Without one its rows are shown
    /// as they were, out of date.
    pub(crate) bound: bool,
    pub(crate) status: Option<ScopeStatus>,
    /// This computer's service did not recognize the list or watch operation.
    pub(crate) needs_update: bool,
}

/// Each window's own Sessions state, which no saved record holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct WindowChoice {
    /// Whether the rail lists sessions rather than Fonsos.
    pub(crate) sessions: bool,
    /// The order the Sessions list is drawn in.
    pub(crate) sort: Sort,
    /// The session row the window selected, kept while its computer is
    /// listed, even while it has no link.
    pub(crate) selection: Option<RowKey>,
    /// The places the sessions keep while the person is in the list.
    pub(crate) activity_hold: activity::Hold,
    /// What the viewport last reported, so a reorder at its start doesn't
    /// scroll past the newly first session just to keep the previous one.
    pub(crate) activity_scrolled: Rc<Cell<bool>>,
    /// The quick-session area standing in place of the window's page, if
    /// one is open ([`area`]).
    pub(crate) area: Option<area::Area>,
    /// The keys the form the area shows takes now, noted by the pass so the
    /// status bar kept between frames is built again for them.
    pub(crate) form_keys: forms::Keys,
    /// Set while a person who asked for the Sessions list by a command waits
    /// for its first row, which then takes the keyboard. No draw reads it.
    pub(crate) to_first_row: Option<crate::rail::by_command::Waiting>,
}

/// The order of a window's Sessions list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Sort {
    /// Newest first, by when each session started.
    #[default]
    MostRecent,
    /// Grouped by computer and folder, each group newest first.
    Folder,
}

/// Whether a window shows the Sessions list now: on screen, with its rail
/// open and on Sessions.
fn interested(window: &WindowState) -> bool {
    window.on_screen
        && *Shown::peek(&window.rail_open)
        && Shown::peek(&window.quick_sessions).sessions
}

/// Whether the Sessions list, a session some window shows or goes back to,
/// persona choices or a first message's form need this computer's directory,
/// which names this computer's id.
pub(crate) fn wants_directory(s: &App) -> bool {
    s.windows.iter().any(interested)
        || !proof::owners(s, None).is_empty()
        || !s.data.quick_sessions.personas.is_empty()
        || s.data.quick_sessions.forms.shown()
        || readiness::wanted(s)
}

/// The account's paired inventory changed to `computers`. A computer that
/// no entry claims now leaves scope here, even if a later change in the
/// same batch brings it back before the links follow.
pub(crate) fn account_changed(data: &mut Data, computers: &[alfonso_fed::PairedComputer]) {
    let entries: Vec<PairedComputer<'_>> = computers
        .iter()
        .map(|computer| PairedComputer {
            fingerprint: &computer.fingerprint,
            box_id: computer.box_id.as_deref(),
        })
        .collect();
    let host = &mut data.quick_sessions;
    let gone = host.owners.unclaimed(&entries);
    host.dropped.extend(gone);
}

/// A window closed while another stays open: its holds go now, and the
/// driver stops any watch no other window holds, without waiting for a
/// frame.
pub(crate) fn window_closed(s: &mut App, number: u64) {
    // Keep edits even when the close preceded the next frame.
    chats::keep_drafts(s);
    s.data.quick_sessions.chats.window_closed(number);
    s.data.quick_sessions.deletes.window_closed(number);
    s.data.quick_sessions.saves.window_closed(number);
    area::window_closed(s, number);
    let wanted = proof::owners(s, Some(number));
    let held = s.data.quick_sessions.holds.len();
    s.data.quick_sessions.let_go(&wanted);
    let listed = ShownBy::peek(&s.data.quick_session_rails).contains_key(&number);
    if !listed && s.data.quick_sessions.holds.len() == held {
        return;
    }
    let mut closed = None;
    if listed {
        ShownBy::apply(&mut s.data.quick_session_rails, |rails| {
            closed = rails.remove(&number);
            Change::Keys(vec![number])
        });
    }
    let sessions = proof::in_sight(s, Some(number));
    let host = &mut s.data.quick_sessions;
    for held in closed
        .into_iter()
        .flat_map(|rail| rail.owners.into_values())
    {
        host.engine.release(held.consumer);
    }
    let now = host.now();
    let personas = host.personas_wanted(sessions);
    if let Some(driver) = &mut host.driver {
        driver.reconcile(
            &mut host.engine,
            &host.bindings,
            &personas,
            &BTreeSet::new(),
            now,
        );
    }
}

/// Selects the session row `key` in window `which`, as a press on its row
/// does, whether the row is up to date or not. The engine decides: a row it
/// no longer has, or one the window holds no consumer for, is refused, and
/// nothing changes. Otherwise the window's selection becomes `key`, and the
/// window's consumers of other computers let go of theirs while staying
/// held. Says whether the row was selected.
pub(crate) fn select(s: &mut App, which: impl Which, key: &RowKey) -> bool {
    let number = s.windows.number(which);
    let data = &mut s.data;
    let Some(rail) = ShownBy::peek(&data.quick_session_rails).get(&number) else {
        return false;
    };
    let Some(held) = rail.owners.get(&key.owner) else {
        return false;
    };
    let engine = &mut data.quick_sessions.engine;
    if !engine.select(held.consumer, Some(key.clone())) {
        return false;
    }
    for (owner, other) in &rail.owners {
        if owner != &key.owner {
            engine.select(other.consumer, None);
        }
    }
    let window = s.windows.get_mut(which);
    if Shown::peek(&window.quick_sessions).selection.as_ref() != Some(key) {
        window.quick_sessions.selection = Some(key.clone());
    }
    true
}

impl Host {
    /// Whether the sessions of `owner`, a computer's id, are on this one.
    pub(crate) fn is_here(&self, owner: &str) -> bool {
        self.owners.on(&OwnerKey::new(owner)) == Some(adapter::On::Here)
    }

    /// Whether this computer's own id has been read since the app started.
    pub(crate) fn knows_here(&self) -> bool {
        self.owners.identified()
    }
}

/// The rows `consumers` hold, newest first. The engine's order by start stays
/// here, because the list makes its folder headings from it. `owners` knows
/// which computer is this one, also while its directory can't be read.
fn project(engine: &Sessions, consumers: &[ConsumerId], owners: &Owners) -> Vec<Line> {
    engine
        .rail(consumers, |_| None, |_| None)
        .into_iter()
        .map(|shown| Line {
            title: match shown.label {
                RailLabel::Title(title) => Some(title.to_owned()),
                RailLabel::FirstMessage(words) => Some(words),
                RailLabel::Fallback { .. } => None,
            },
            folder: if shown.row.own_folder {
                String::new()
            } else {
                shown.row.folder.clone()
            },
            own_folder: shown.row.own_folder,
            computer: shown.row.computer.name.clone(),
            here: matches!(owners.on(&shown.key.owner), Some(On::Here)),
            created_at_ms: shown.row.created_at_ms,
            activity: shown.row.activity,
            last_activity_at_ms: shown.row.last_activity_at_ms,
            last_turn_failed: shown.row.last_turn_failed.clone(),
            key: shown.key,
        })
        .collect()
}
/// The driver's tasks queue their answers here, through the change
/// channel, for the next pass.
fn sink(live: &Live) -> Sink {
    let out = live.out.clone();
    Arc::new(move |event| {
        out.change(move |data| data.quick_sessions.staged.push(event));
    })
}

/// This computer's connection, when it is the one the directory reads over
/// and the app has been told of its current epoch.
fn local_link(live: &Live, data: &Data) -> Option<LocalLink> {
    let consumer = live.consumer.get()?;
    let Conn::Here(reader) = live.here_conn()? else {
        return None;
    };
    if !Arc::ptr_eq(consumer, &reader) {
        return None;
    }
    let epoch = consumer.current_epoch();
    let reported = data.sign_ins_transport_epoch;
    (reported != Some(0) && reported.is_none_or(|reported| reported == epoch)).then(|| LocalLink {
        consumer: consumer.clone(),
        epoch,
    })
}

/// Each paired fingerprint's link as the shared binding table holds it,
/// and whether the account still offers that very link.
fn routes(data: &Data) -> BTreeMap<String, Route> {
    Shown::peek(&data.computer_bindings)
        .iter()
        .filter_map(|(fingerprint, binding)| {
            let Computer::Paired { link, .. } = &binding.computer else {
                return None;
            };
            let current = matches!(
                data.links.link_for(fingerprint),
                LinkAnswer::Ready(now) if Arc::ptr_eq(&now, link)
            );
            Some((
                fingerprint.to_owned(),
                Route {
                    number: binding.number,
                    link: link.clone(),
                    conn: super::computer_lists::paired_conn(data, binding)?,
                    current,
                },
            ))
        })
        .collect()
}

/// Notes which computer each paired link was made for, once the pairings
/// or the binding table changed. A link noted for one computer never
/// proves another, so this runs even while nothing shows the Sessions list:
/// a pairing that names a new computer over a link made before the list
/// was first shown must not be read as that new computer.
fn witness(data: &mut Data) {
    let table = Shown::peek(&data.computer_bindings);
    let at = (
        data.links.revision(),
        Shown::version(&data.computer_bindings),
    );
    let host = &mut data.quick_sessions;
    if host.witnessed == Some(at) {
        return;
    }
    host.witnessed = Some(at);
    host.owners
        .witness(&data.links.paired_entries(), |fingerprint| {
            match &table.get(fingerprint)?.computer {
                Computer::Paired { link, .. } => Some(link.clone()),
                Computer::Here => None,
            }
        });
}

/// The shared pass, run in the frame of window `tx`, then what only that
/// window's frame does: a session a form there made is opened, a sheet whose
/// personas were saved closes, a session deleted there is left, and a quick
/// chat's Stop held there moves on. Returns whether what a window shows may
/// have changed.
pub(crate) fn poll(s: &mut App, tx: &mut rune::Tx) -> bool {
    chats::speak_sends(s, tx);
    let shared = pass(s, tx) | area::refocus(s, tx);
    let followed = forms::send::follow(s, tx) | saves::follow(s, tx) | deletes::follow(s, tx);
    let edited = crate::rail::session_name::follow(s, tx);
    let held = chats::poll_window(s, tx);
    let reached = crate::rail::by_command::follow(s, tx);
    let answered =
        crate::rail::quick_form::follow_computers(s) | crate::rail::quick_folder::poll(s, tx);
    // What each window draws of its session, from everything above.
    let looks = look::refresh(s);
    looks | leaves_check_again(s, tx) | held | followed | shared | reached | answered | edited
}

/// Once the session's computer can be reached again, the line with Check again
/// goes. Its keyboard would go on to the message box behind it, where the person's
/// next Return would send what stands there. It goes to the chat's rows instead.
fn leaves_check_again(s: &mut App, tx: &mut rune::Tx) -> bool {
    use crate::chat::quick::CHECK_AGAIN;
    let window = s.windows.id_of(tx.window_key());
    let look = Shown::peek(&s.windows.get(window).quick_look).as_ref();
    let goes = look.is_some_and(|look| !look.away) && tx.focus_within(CHECK_AGAIN);
    let Some(visit) = area::visit(s, window).filter(|_| goes) else {
        return false;
    };
    crate::ui::focus(tx, crate::holder::pane_key(visit.chat_pane()));
    true
}

/// The pass every window's frame runs, once per poll.
fn pass(s: &mut App, tx: &mut rune::Tx) -> bool {
    #[cfg(test)]
    if let Some(change) = s.data.quick_sessions.before_pass.take() {
        change(&mut s.data.links);
    }
    // Until the list is first shown or persona choices are asked for, no
    // driver, consumer or link is needed: only the notes of which computer
    // each link was made for.
    if !s.data.quick_sessions.active {
        if !wants_directory(s) {
            witness(&mut s.data);
            return false;
        }
        s.data.quick_sessions.active = true;
    }
    forms::note_sight(s);
    let Some(live) = s.live.as_ref() else {
        return false;
    };
    let local = local_link(live, &s.data);
    let routes = routes(&s.data);
    let data = &mut s.data;
    let host = &mut data.quick_sessions;
    if host.driver.is_none() {
        host.driver = Some(Driver::new(live.runtime.handle().clone(), sink(live)));
    }
    let now = host.now();
    let dropped = std::mem::take(&mut host.dropped);
    let outcome = {
        let evidence = Evidence {
            this_computer: Shown::peek(&data.project_computers).this_computer(),
            local,
            paired: data.links.paired_entries(),
            routes,
        };
        data.quick_sessions.owners.observe(&evidence, &dropped)
    };
    #[cfg(test)]
    let host = &mut data.quick_sessions;
    #[cfg(test)]
    {
        for key in &outcome.exits {
            host.record
                .entry(key.clone())
                .or_default()
                .push(Standing::Exit);
        }
        for (key, standing) in &outcome.standings {
            let record = host.record.entry(key.clone()).or_default();
            if *standing != Standing::Exit
                && (record.last() != Some(standing) || outcome.exits.contains(key))
            {
                record.push(*standing);
            }
        }
    }

    // Whether anything a window shows changed besides the rows the driver
    // reports: a selection, a hold, a status or a link.
    let mut shown = false;
    // A computer that left scope takes every window's selection of it with
    // it, including windows that hold no consumer now.
    if !outcome.exits.is_empty() {
        for window in s.windows.iter_mut() {
            let gone = Shown::peek(&window.quick_sessions)
                .selection
                .as_ref()
                .is_some_and(|key| outcome.exits.contains(&key.owner));
            if gone {
                window.quick_sessions.selection = None;
                shown = true;
            }
        }
    }

    let interested: BTreeMap<u64, Option<alfonso_core::panes::quick_sessions::RowKey>> = s
        .windows
        .numbered()
        .filter(|(_, window)| interested(window))
        .map(|(number, window)| {
            (
                number,
                Shown::peek(&window.quick_sessions).selection.clone(),
            )
        })
        .collect();
    let watched = proof::watched(s);
    let in_sight = proof::in_sight(s, None);
    let cached = cache::watched(s);
    let shown_owners: BTreeSet<OwnerKey> = proof::owners(s, None)
        .into_iter()
        .chain(deletes::listed_sheets(s).map(|(_, asked)| asked.shown.row.owner.clone()))
        .chain(
            s.data
                .quick_sessions
                .engine
                .rename_changes()
                .filter(|(_, change)| change.state.pending())
                .map(|(row, _)| row.owner.clone()),
        )
        .filter(|owner| outcome.listed.contains(owner) && !outcome.exits.contains(owner))
        .collect();
    let serving = readiness::serving(&s.data, &outcome.bindings);
    let data = &mut s.data;
    let host = &mut data.quick_sessions;
    let listed: BTreeSet<&OwnerKey> = outcome.listed.iter().collect();
    let exits: BTreeSet<&OwnerKey> = outcome.exits.iter().collect();
    let identified = host.owners.identified();

    host.proofs.watch(&host.engine, watched);
    // Held before the rails let go of theirs, and let go of after they hold
    // theirs, so a list that goes from one to the other is never read again.
    host.hold(shown_owners.iter().cloned());
    host.lists.watch(&host.engine, &host.holds, cached);

    // Let go of what no window shows now, then hold what each interested
    // window shows, before the driver sees the links.
    let mut rails = ShownBy::peek(&data.quick_session_rails).clone();
    let mut touched = BTreeSet::new();
    // The windows whose computers changed, whose rows are listed again.
    let mut regrown = BTreeSet::new();
    let mut lost_selections = Vec::new();
    rails.retain(|number, rail| {
        let keep = interested.contains_key(number);
        let before = rail.owners.len();
        rail.owners.retain(|owner, held| {
            let stays = keep && listed.contains(owner) && !exits.contains(owner);
            if !stays {
                host.engine.release(held.consumer);
            }
            stays
        });
        if rail.owners.len() != before {
            regrown.insert(*number);
        }
        if rail.owners.len() != before || !keep {
            touched.insert(*number);
        }
        keep
    });
    for (number, selection) in &interested {
        let rail = rails.entry(*number).or_insert_with(|| {
            touched.insert(*number);
            Rail::default()
        });
        for owner in &outcome.listed {
            if rail.owners.contains_key(owner) {
                continue;
            }
            let consumer = host.engine.acquire(owner, None);
            // A selection outlives its consumers; it comes back only through
            // the engine, and goes if the engine no longer has the row.
            if let Some(key) = selection.as_ref().filter(|key| &key.owner == owner)
                && !host.engine.select(consumer, Some(key.clone()))
            {
                lost_selections.push((*number, key.clone()));
            }
            rail.owners.insert(
                owner.clone(),
                Held {
                    consumer,
                    bound: false,
                    status: None,
                    needs_update: false,
                },
            );
            touched.insert(*number);
            regrown.insert(*number);
        }
    }

    host.let_go(&shown_owners);

    let mut changed = false;
    let personas = host.personas_wanted(in_sight);
    if let Some(driver) = &mut host.driver {
        let reconciled = driver.reconcile(
            &mut host.engine,
            &outcome.bindings,
            &personas,
            &host.refresh,
            now,
        );
        changed |= reconciled.changed;
        host.proofs.look(&host.engine);
        host.lists.look(&host.engine, &host.holds);
        #[cfg(test)]
        {
            host.rejected = reconciled.rejected;
        }
        host.refresh.clear();
        #[cfg(test)]
        if let Some(stash) = &mut host.stash {
            stash.append(&mut host.staged);
        }
        for event in std::mem::take(&mut host.staged) {
            changed |= driver.handle(&mut host.engine, event, now);
            // After each answer, not after all of them: a proof that goes
            // and comes back within one pass is gone all the same for what
            // was asked under it.
            host.proofs.look(&host.engine);
            host.lists.look(&host.engine, &host.holds);
        }
    }
    host.bindings = outcome.bindings;
    host.interactions.follow(&host.bindings, &serving);
    // After core has this poll's links, so an answer over a link since
    // replaced is taken as one. A receipt ends its row's proof with the row.
    let (settled, refused) = host.answer_deletes();
    changed |= settled;
    changed |= host.answer_opens();
    let models_answered = host.answer_models();
    let names_answered = host.answer_renames();
    changed |= models_answered | names_answered;
    shown |= rename::sync(host);
    host.proofs.look(&host.engine);
    host.lists.look(&host.engine, &host.holds);
    let withdrawn = host.proofs.take_withdrawn();
    for chat in &withdrawn {
        host.chats.withdraw(chat);
        host.readers.drop_steps(chat);
    }
    for chat in &host.lists.take_doubted() {
        host.readers.drop_steps(chat);
    }
    shown |= !withdrawn.is_empty();
    let retired = host.engine.take_retired();
    // Notes the chat each listed row names, so a row's retirement reaches
    // its chat and that chat's saved copy even where no window shows it.
    if changed || !regrown.is_empty() {
        for (owner, held) in rails.values().flat_map(|rail| &rail.owners) {
            host.chats
                .note_rows(owner, host.engine.projection(held.consumer));
        }
    }
    let retired_chats = host.chats.retire_rows(&retired);
    for chat in &retired_chats {
        data.drop_deleted_chat(&chat.listed());
    }
    deletes::before_rail_removes(s, &retired);
    let data = &mut s.data;
    let host = &mut data.quick_sessions;

    // Rows are listed again only when the driver changed some or a window's
    // computers changed, never on a steady poll. Windows holding the same
    // computers share one list.
    let needs_update = host.bindings.iter().find_map(|binding| {
        (matches!(binding.conn, Conn::Here(_))
            && host
                .driver
                .as_ref()
                .is_some_and(|driver| driver.list_unsupported(&binding.owner)))
        .then_some(&binding.owner)
    });
    let mut lists: BTreeMap<Vec<OwnerKey>, Arc<Vec<Line>>> = BTreeMap::new();
    for (number, rail) in &mut rails {
        if rail.identified != identified {
            rail.identified = identified;
            touched.insert(*number);
        }
        for (owner, held) in &mut rail.owners {
            let status = host.engine.status(held.consumer);
            let is_bound = outcome.standings.get(owner) == Some(&Standing::Bound);
            let needs_update = is_bound && needs_update == Some(owner);
            if held.status != status || held.bound != is_bound || held.needs_update != needs_update
            {
                held.status = status;
                held.bound = is_bound;
                held.needs_update = needs_update;
                touched.insert(*number);
            }
        }
        if changed && !rail.owners.is_empty() {
            rail.revision += 1;
            touched.insert(*number);
        }
        if changed || regrown.contains(number) {
            let rows = if rail.owners.is_empty() {
                Arc::default()
            } else {
                let owners = rail.owners.keys().cloned().collect();
                lists
                    .entry(owners)
                    .or_insert_with(|| {
                        let consumers: Vec<ConsumerId> =
                            rail.owners.values().map(|held| held.consumer).collect();
                        #[cfg(test)]
                        {
                            host.projections += 1;
                        }
                        Arc::new(project(&host.engine, &consumers, &host.owners))
                    })
                    .clone()
            };
            if rail.rows != rows {
                rail.rows = rows;
                touched.insert(*number);
            }
        }
    }
    if !touched.is_empty() {
        shown = true;
        let previous = ShownBy::peek(&data.quick_session_rails);
        for (number, window) in s.windows.numbered_mut() {
            if touched.contains(&number) {
                if let Some(rail) = rails.get(&number) {
                    if previous
                        .get(&number)
                        .is_some_and(|old| !Arc::ptr_eq(&old.rows, &rail.rows))
                    {
                        // Rune preserves its keyed scroll anchor for a reorder
                        // that lands immediately, not one that slides its rows.
                        tx.instant();
                    }
                    activity::refresh(&mut window.quick_sessions, &rail.rows);
                } else {
                    activity::clear(&mut window.quick_sessions);
                }
            }
        }
        ShownBy::apply(&mut data.quick_session_rails, |held| {
            *held = rails;
            Change::Keys(touched.into_iter().collect())
        });
    }

    // A retired row is gone from every window's selection; a selection the
    // engine could not restore goes from its window.
    if !retired.is_empty() || !lost_selections.is_empty() {
        for (number, window) in s.windows.numbered_mut() {
            let gone = Shown::peek(&window.quick_sessions)
                .selection
                .as_ref()
                .is_some_and(|key| {
                    retired.iter().any(|retired| &retired.key == key)
                        || lost_selections.contains(&(number, key.clone()))
                });
            if gone {
                window.quick_sessions.selection = None;
                shown = true;
            }
        }
    }

    for window in s.windows.ids() {
        shown |= proof::learn(s, window);
        shown |= crate::rail::sessions::menu::refresh(s, window);
    }
    deletes::refused(s, &refused);
    deletes::retired(s, &retired);
    changed |= deletes::sync(s);
    // Before the forms, whose Send rests on the personas as they stand now.
    changed |= saves::poll(s);
    changed |= forms::poll(s, tx);
    shown |= cache::settle(s);
    changed |= chats::poll(s);
    // The next step of each message whose last one was answered, then what
    // each window shows of the chats it shows.
    changed |= chats::send::advance(s);
    changed |= readers::poll(s);
    shown |= note_readiness(s);
    wake_when_due(s, now);
    if models_answered || names_answered {
        // A row that is to be read once more is asked for at the start of
        // the pass, which is over for this poll.
        s.wake_for_poll();
    }
    if outcome.recheck {
        #[cfg(test)]
        {
            s.data.quick_sessions.rechecks += 1;
        }
        s.wake_for_poll();
    }
    changed || shown
}

/// Notes in every window's Sessions list whether some computer is ready for
/// new quick sessions now, writing only the lists where that changed. Says
/// whether it wrote any.
fn note_readiness(s: &mut App) -> bool {
    let ready = s
        .data
        .quick_sessions
        .bindings
        .iter()
        .any(|binding| readiness::ready_for(s, &binding.owner).is_some());
    let changed: Vec<u64> = ShownBy::peek(&s.data.quick_session_rails)
        .iter()
        .filter(|(_, rail)| rail.ready != ready)
        .map(|(number, _)| *number)
        .collect();
    if changed.is_empty() {
        return false;
    }
    ShownBy::apply(&mut s.data.quick_session_rails, |rails| {
        for number in &changed {
            if let Some(rail) = rails.get_mut(number) {
                rail.ready = ready;
            }
        }
        Change::Keys(changed)
    });
    true
}

/// Keeps one wake set for the driver's next due time, replacing the last
/// one when the time moves, so a wake for a subscription since replaced
/// never fires for another.
fn wake_when_due(s: &mut App, now: Instant) {
    let Some(live) = s.live.as_ref() else {
        return;
    };
    let host = &mut s.data.quick_sessions;
    let due = host.driver.as_ref().and_then(Driver::next_due);
    if host.wake.as_ref().map(|(at, _)| *at) == due {
        return;
    }
    if let Some((_, wake)) = host.wake.take() {
        wake.abort();
    }
    let Some(due) = due else {
        return;
    };
    let wait = due.saturating_duration_since(now);
    let wake = live.poll_waker();
    let task = live.runtime.spawn(async move {
        tokio::time::sleep(wait).await;
        wake();
    });
    host.wake = Some((due, task.abort_handle()));
}
