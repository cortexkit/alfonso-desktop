//! The Computer row of the details dialog: the computer the Alfonso lives
//! on, the choice of another of the person's computers to move it to, the
//! move's steps and how it ended. Core decides every word and what each
//! press authorises (`alfonso_core::panes::details_dialog::computer`); this
//! file draws them with the parts of the move to another harness, and sends
//! each press's one operation once the input gate admits it.
//!
//! For an Alfonso a paired computer holds, the choice is read from that
//! computer and the start goes there, as a paired change
//! (`details::remote`, `change`). The move is then followed on the computer
//! it started on, over the link it was captured on: its reads, Stop and Try
//! again go there whoever holds the Alfonso later.

use std::time::Instant;

use alfonso_core::gate::Operation;
use alfonso_core::model::Agent;
use alfonso_core::panes::approval_key;
use alfonso_core::panes::computers;
use alfonso_core::panes::details_dialog::Page;
use alfonso_core::panes::details_dialog::computer::{
    self as rules, Action, At, Follow, Here, Link, NOT_STARTED, Origin, Picker, Shown, Tile,
};
use alfonso_core::panes::details_dialog::elsewhere::{ANOTHER_COMPUTER, Control};
use alfonso_core::panes::details_dialog::remote_actions::{
    Action as Paired, Done, Offer, Outcome, Reads, Review,
};
use alfonso_core::panes::details_dialog::shown_source::{ComputerLink, Holder, ShownSource};
use alfonso_core::panes::details_dialog::window;
use alfonso_core::wire::Op;
use alfonso_core::wire::agent_details::Request;
use alfonso_core::wire::agent_move::{Failure, Started};
use alfonso_core::wire::archive::Targets;
use alfonso_core::wire::outbox;
use rune::{El, Key, KeyEvent, Tx, col, row};

use super::draw::{button, line, wrap};
use super::harness::{
    computer_tile, control_row, done_banner, framed, heading, note_banner, step_line, stuck,
};
use super::remote::{self, Subject};
use super::window::cards::{fact_of, glyph, title as card_title, under};
use super::{Opened, opened, opened_mut, send};
use crate::dialog::{FootAction, Weight};
use crate::icons;
use crate::source::agent_dialogs::details::change::{
    Change, Changed, Destination, MoveAbort, MoveStart, Proof,
};
use crate::source::agent_dialogs::details::{Answer, Call};
use crate::state::{App, InWindow, WindowId};
use crate::ui::computer_name;
use crate::ui::scale::{S6, S8, S10};

pub(crate) const MOVE: &str = "details-computer-move";
pub(crate) const START: &str = "details-computer-start";
pub(crate) const CANCEL: &str = "details-computer-cancel";
pub(crate) const STOP: &str = "details-computer-stop";
pub(crate) const TRY_AGAIN: &str = "details-computer-try-again";
pub(crate) const READ_AGAIN: &str = "details-computer-read-again";
pub(super) const REFUSAL: &str = "details-computer-refusal";
const ROW: &str = "details-computer-row";
/// The quiet lines under the computer's name.
const UNDER_SIZE: f32 = 12.;
const TILES: &str = "details-computer-tiles";
/// Holds the height of a line that says nothing now.
const EMPTY_LINE: &str = "\u{a0}";
/// What a move to a picked computer that isn't connected means.
pub(super) const AWAY: &str = "details-computer-away";
/// The line about services the picked computer doesn't run.
const WAITS: &str = "details-computer-waits";

pub(crate) fn tile_key(at: usize) -> String {
    format!("details-computer-tile-{at}")
}

/// This computer's member id, from the places Entorhinal answered.
fn this_member(s: &App) -> Option<&str> {
    rules::this_member(
        s.model
            .agents
            .iter()
            .filter_map(|agent| agent.place.as_ref()),
    )
}

/// The paired computer that holds the Alfonso, through a link the app can
/// name.
fn paired_holder(s: &App, agent: &str) -> Option<Holder> {
    match s.data.shown_source(agent) {
        ShownSource::Paired(holder) => Some(holder),
        ShownSource::Local | ShownSource::Unavailable(_) => None,
    }
}

/// The paired holder as the computer a move there would start on: with
/// its computer link generation now.
fn holder_origin(s: &App, holder: &Holder) -> Option<Origin> {
    let link = s.data.computer_bindings.get(&holder.fingerprint)?;
    Some(Origin {
        link: ComputerLink {
            pair: holder.pair(),
            generation: link.number,
        },
        name: holder.name.clone(),
    })
}

/// Whether the paired computer `computer` shares `op` with the details over
/// its link now.
fn shares(s: &App, computer: &str, op: Op) -> bool {
    s.data
        .details_actions
        .offers
        .offer(computer, s.data.computer_bindings.get(computer), op)
        == Offer::Shared
}

/// How the link to the followed move's starting computer stands now: the
/// one it was captured on, a new one to the same pairing, or none. Either
/// link waits until its offers are known: nothing is read over it before.
pub(super) fn origin_link(s: &App, origin: &Origin) -> Link {
    let computer = origin.link.pair.fingerprint.as_str();
    let Some(link) = s.data.computer_bindings.get(computer) else {
        return Link::Gone;
    };
    let repaired = origin.link.pair.pairing_id.is_some()
        && s.data.approval_keys.pairing_id(computer) != origin.link.pair.pairing_id.as_deref();
    let known = s
        .data
        .details_actions
        .offers
        .catalog(computer, link)
        .is_some();
    if repaired {
        Link::Gone
    } else if !known {
        Link::Waiting
    } else if link.number == origin.link.generation {
        Link::Same
    } else {
        Link::New(link.number)
    }
}

/// What Computers says of the computer with the member id `member` while that
/// isn't connected; none while it is, and while nobody here knows.
fn not_connected(s: &App, member: &str) -> Option<(String, Option<String>)> {
    let computer = s.data.machines().id_of(member)?;
    let inventory = s.data.computers.inventory.as_ref();
    computers::not_connected(
        computers::details(inventory, computer),
        s.fleet_model().now,
        s.zone(),
    )
}

/// Whether the dialog says of another computer whether it is connected: one an
/// Alfonso may move to, or one it is moving to.
pub(super) fn wants_connections(opened: &Opened) -> bool {
    picking(opened) || opened.computer.shows_open()
}

/// The computers the Alfonso may move to, once its holder's list is read:
/// every other one of this computer's for an Alfonso here, every other one
/// of the paired holder's for one there, none while its holder can't be
/// named. Each says when it isn't connected.
pub(super) fn tiles(s: &App, opened: &Opened) -> Vec<Tile> {
    let mut tiles = match s.data.shown_source(opened.agent()) {
        ShownSource::Local => opened.computer.tiles(
            this_member(s),
            s.data.this_computer.as_deref(),
            &s.data.machines(),
            &s.data.module_names,
        ),
        ShownSource::Paired(holder) => {
            opened
                .computer
                .holder_tiles(&holder.member, &s.data.machines(), &s.data.module_names)
        }
        ShownSource::Unavailable(_) => Vec::new(),
    };
    for tile in &mut tiles {
        if let Some((words, heard)) = not_connected(s, &tile.member) {
            tile.isnt_connected(words, heard);
        }
    }
    tiles
}

fn row_rules<'a>(s: &'a App, opened: &'a Opened, agent: &'a Agent) -> rules::Row<'a> {
    rules::Row {
        name: &agent.name,
        here: Here::this(),
        this_name: s.data.this_label(),
        computers: s.data.machines(),
        this_member: this_member(s),
        place: agent.place.as_ref(),
        follow: &opened.computer,
        away: opened
            .computer
            .record()
            .and_then(|record| record.peer.as_deref())
            .is_some_and(|peer| not_connected(s, peer).is_some()),
        names: &s.data.module_names,
    }
}

/// The dialog stays open on a move it follows, so its ending shows even
/// once the other computer holds the Alfonso.
pub(super) fn keeps_open(opened: &Opened) -> bool {
    opened.computer.following()
}

/// The control that opens the choice of computer, as the shared rule for a
/// paired holder's actions draws it; none for an Alfonso on this computer,
/// whose row keeps its own rule.
fn open_control(s: &App, opened: &Opened) -> Option<Control> {
    remote::control(s, opened, Paired::OpenMove, &Subject::default())
}

/// The control of Stop or Try again under a move that started on a paired
/// computer: that computer's offers and approvals, the row's own rule and
/// the changes in flight decide it. None for a move from this computer.
fn origin_control(s: &App, opened: &Opened, action: Paired) -> Option<Control> {
    let origin = opened.computer.origin()?;
    let agent = s.agent(opened.agent())?;
    let row = row_rules(s, opened, agent);
    let subject = Subject {
        reads: Reads {
            stoppable: row.can_stop(),
            abort_stuck: row.can_retry(),
            ..Reads::default()
        },
        own: opened.computer.stop_key(),
        origin: Some(&origin.link),
        root: None,
    };
    remote::control(s, opened, action, &subject)
}

/// Whether Stop or Try again can act now: as the row's own rule says for a
/// move from this computer, as the shared rule says for one from a paired
/// computer.
fn stop_enabled(s: &App, opened: &Opened, action: Paired) -> bool {
    match opened.computer.origin() {
        None => true,
        Some(_) => {
            origin_control(s, opened, action).and_then(|control| control.button()) == Some(true)
        }
    }
}

/// The control of the start on the choice of a paired holder's computers:
/// the computer picked must be able to take the Alfonso, by the holder's
/// list read through the link it is read through now, and the holder's own
/// list must show no move of it under way.
fn confirm_control(s: &App, opened: &Opened) -> Option<Control> {
    let Page::Computer(picker) = &opened.page else {
        return None;
    };
    let tiles = tiles(s, opened);
    let (_, tile) = picker.picked(&tiles)?;
    let follow = &opened.computer;
    let own = follow
        .start_key()
        .filter(|(member, _)| *member == tile.member)
        .map(|(_, key)| key);
    let subject = Subject {
        reads: Reads {
            target: follow.target(&tile.member),
            no_source_move: follow.source_clear(),
            ..Reads::default()
        },
        own,
        origin: None,
        root: None,
    };
    remote::control(s, opened, Paired::ConfirmMove, &subject)
}

/// The row's own control the dialog's ↑ and ↓ step to, when it shows one.
pub(super) fn control(s: &App, opened: &Opened, agent: &Agent) -> Option<&'static str> {
    let moves = |movable: bool| match open_control(s, opened) {
        Some(control) => (control.button() == Some(true)).then_some(MOVE),
        None => movable.then_some(MOVE),
    };
    match row_rules(s, opened, agent).shown() {
        Shown::Rest { movable, .. } => moves(movable),
        Shown::Unsure { movable, .. } => moves(movable).filter(|_| movable),
        Shown::Stopped { .. } => moves(true),
        Shown::Moving {
            action: Some(Action::Stop),
            ..
        } => stop_enabled(s, opened, Paired::Stop).then_some(STOP),
        Shown::Stuck { .. } => stop_enabled(s, opened, Paired::TryAgain).then_some(TRY_AGAIN),
        _ => None,
    }
}

/// Opens the row in place to choose the computer the Alfonso moves to.
fn open(s: &mut App, tx: &mut Tx) {
    let Some(opened) = opened_mut(s, tx.window_key()) else {
        return;
    };
    if opened.computer.held_elsewhere() {
        return;
    }
    opened.change_page(Page::Computer(Picker::default()));
    crate::ui::focus_when_shown(tx, CANCEL);
    tx.instant();
}

/// Opens the choice of computer for an Alfonso a paired computer holds:
/// that computer's list of computers and its own list of moves are read
/// again through the link it is read through now.
fn open_there(s: &mut App, tx: &mut Tx) {
    let Some(held) = opened(s, tx.window_key()) else {
        return;
    };
    if open_control(s, held).and_then(|control| control.button()) != Some(true) {
        return;
    }
    let Some(holder) = paired_holder(s, held.agent()).and_then(|holder| holder_origin(s, &holder))
    else {
        return;
    };
    let Some(opened) = opened_mut(s, tx.window_key()) else {
        return;
    };
    opened.change_page(Page::Computer(Picker::default()));
    opened.computer.open_holder_choice(holder);
    crate::ui::focus_when_shown(tx, CANCEL);
    tx.instant();
}

/// ← and → pick the computer, stepping over those that can't take it.
pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if !matches!(ev.key, Key::Left | Key::Right) {
        return false;
    }
    let Some(tiles) = opened(s, tx.window_key()).map(|held| tiles(s, held)) else {
        return false;
    };
    let Some(Page::Computer(picker)) = opened_mut(s, tx.window_key()).map(|held| &mut held.page)
    else {
        return false;
    };
    let by = if ev.key == Key::Left { -1 } else { 1 };
    if let Some(at) = picker.step(&tiles, by) {
        if tx
            .focused()
            .is_some_and(|key| key.starts_with("details-computer-tile-"))
        {
            crate::ui::focus_when_shown(tx, tile_key(at));
        }
        tx.instant();
    }
    true
}

fn pick(s: &mut App, at: usize, tx: &mut Tx) {
    let Some(tiles) = opened(s, tx.window_key()).map(|held| tiles(s, held)) else {
        return;
    };
    if let Some(Page::Computer(picker)) = opened_mut(s, tx.window_key()).map(|held| &mut held.page)
        && picker.pick(&tiles, at)
    {
        tx.instant();
    }
}

/// Try again under a list of computers that couldn't be read: the poll
/// reads it again.
fn read_again(s: &mut App, tx: &mut Tx) {
    if opened_mut(s, tx.window_key()).is_some_and(|held| held.computer.read_list_again()) {
        tx.instant();
    }
}

/// What a fresh opening finds already known of a move this app asked a
/// paired computer to start, or of a stop or a try this app sent to the
/// computer a move leaves, perhaps from an opening since closed.
enum Resume {
    Nothing,
    /// Follow it at the computer it was sent to: by its id, or waiting for
    /// its start's answer.
    With(Box<MoveStart>),
    /// Its start went unanswered: look for it there.
    Lost(Box<MoveStart>),
    /// Follow the move a stop or a try was sent for, at the computer it
    /// was sent to.
    Abort(Box<MoveAbort>),
    /// The followed move's stop or try whose answer was lost, by its
    /// request key and whether it was Try again.
    Seed(String, bool),
    /// It is no longer kept: follow nothing.
    Abandon,
}

fn resume(s: &App, follow: &Follow, agent: &str) -> Resume {
    let actions = crate::shown::Shown::peek(&s.data.details_actions);
    let abort = actions.move_abort(agent).cloned();
    if follow.following() {
        // A stop or a try of the followed move, at the computer it was sent
        // to, whose answer was lost after this opening saw it go.
        return match abort {
            Some(abort)
                if abort.lost
                    && !abort.in_flight
                    && !follow.presses.sending
                    && follow.cut_id() == Some(abort.cut.as_str())
                    && follow
                        .origin()
                        .is_some_and(|origin| origin.link.pair == abort.origin.pair)
                    && follow.uncertain_abort() != Some(abort.request_key.as_str()) =>
            {
                Resume::Seed(abort.request_key, abort.retry)
            }
            _ => Resume::Nothing,
        };
    }
    let start = actions.move_start(agent).cloned();
    // A start this opening sent ends with its own answer.
    let own = follow.starting() && !follow.resumed_start();
    match start {
        Some(start) if start.cut.is_some() && !own => Resume::With(Box::new(start)),
        Some(start) if start.in_flight && !own && !follow.resumed_start() && !follow.lost() => {
            Resume::With(Box::new(start))
        }
        Some(start) if start.lost && !own && !follow.lost() => Resume::Lost(Box::new(start)),
        Some(_) => Resume::Nothing,
        None if follow.resumed_start() || follow.lost() => Resume::Abandon,
        None => match abort {
            Some(abort) if !follow.starting() => Resume::Abort(Box::new(abort)),
            _ => Resume::Nothing,
        },
    }
}

/// Takes in the Alfonso's place, the location watch's notices and the link
/// to the followed move's starting computer, and has the window woken when
/// a move it shows is next due a read without one. A fresh opening of an
/// Alfonso a paired computer holds asks that computer for its own list of
/// moves, once it shares it, and picks up a move this app asked a paired
/// computer to start, or sent a stop of, wherever the Alfonso is now.
/// Returns whether what the row shows changed.
pub(super) fn observe(s: &mut App, tx: &mut Tx, now: Instant) -> bool {
    let Some(held) = opened(s, tx.window_key()) else {
        return false;
    };
    let agent = held.agent().to_owned();
    if picking(held) {
        let tiles = tiles(s, held);
        if let Some(Page::Computer(picker)) =
            super::opened_quiet(s, tx.window_key()).map(|held| &mut held.page)
        {
            picker.note_away(&tiles);
        }
    }
    let held = opened(s, tx.window_key()).expect("the dialog observing its move");
    let place = s.agent(&agent).and_then(|agent| agent.place.clone());
    let notices = s.data.where_notices;
    let check = paired_holder(s, &agent)
        .filter(|holder| {
            held.computer.check_unasked() && shares(s, &holder.fingerprint, Op::AgentMoves)
        })
        .and_then(|holder| holder_origin(s, &holder));
    let resume = resume(s, &held.computer, &agent);
    let mut changed = !matches!(resume, Resume::Nothing);
    let follow = &mut super::opened_quiet(s, tx.window_key())
        .expect("the dialog observing its move")
        .computer;
    match resume {
        Resume::Nothing => {}
        Resume::With(start) => {
            let MoveStart {
                origin,
                name,
                cut,
                to_name,
                ..
            } = *start;
            follow.resume(Origin { link: origin, name }, cut, Some(to_name));
        }
        Resume::Lost(start) => {
            let MoveStart {
                origin,
                name,
                request_key,
                to,
                to_name,
                ..
            } = *start;
            follow.resume_lost(Origin { link: origin, name }, request_key, to, to_name);
        }
        Resume::Abort(abort) => {
            let MoveAbort {
                origin,
                name,
                cut,
                request_key,
                retry,
                in_flight,
                lost,
                ..
            } = *abort;
            follow.resume(Origin { link: origin, name }, Some(cut), None);
            if lost && !in_flight {
                follow.resume_abort(request_key, retry);
            }
        }
        Resume::Seed(request_key, retry) => follow.resume_abort(request_key, retry),
        Resume::Abandon => follow.abandon(),
    }
    // The link of the move's computer as it stands now, the move just
    // resumed included: nothing is read over it before its offers are known.
    let link = opened(s, tx.window_key())
        .and_then(|held| held.computer.origin())
        .map(|origin| origin_link(s, origin));
    let follow = &mut super::opened_quiet(s, tx.window_key())
        .expect("the dialog observing its move")
        .computer;
    follow.observe(place.as_ref(), notices, now);
    if let Some(link) = link {
        changed |= follow.observe_origin(link);
    }
    if let Some(holder) = check {
        changed |= follow.queue_check(holder);
    }
    if let Some(wait) = follow.next_poll(now) {
        tx.wake_after(wait);
    }
    if changed {
        // Marks the row to be drawn again; an unchanged look at the move
        // leaves what is drawn, and a press on it, as they are.
        opened_mut(s, tx.window_key());
    }
    changed
}

fn picking(opened: &Opened) -> bool {
    matches!(opened.page, Page::Computer(_))
}

pub(super) fn reads_due(opened: &Opened) -> bool {
    opened.computer.reads_due(picking(opened))
}

/// What the row's reads asked now must show to settle an attempt whose
/// answer was lost: a status read, a stop or a try of the followed move;
/// the starting computer's list of moves, its start.
#[derive(Default)]
pub(super) struct Proofs {
    status: Option<Proof>,
    start: Option<Proof>,
}

/// The proofs for the reads of the dialog `opened` asked now: only for an
/// attempt on a paired computer whose last sending has ended unanswered.
pub(super) fn proofs(s: &App, opened: &Opened) -> Proofs {
    let follow = &opened.computer;
    let Some(origin) = follow.origin() else {
        return Proofs::default();
    };
    let actions = crate::shown::Shown::peek(&s.data.details_actions);
    let agent = opened.agent();
    let proof = |action: Paired, attempt: &str| {
        let key = action.conflict_key(&origin.link.pair, agent, None)?;
        match action {
            Paired::ConfirmMove => Proof::of(actions, key, attempt),
            _ => Proof::of_abort(actions, key, agent, attempt),
        }
    };
    Proofs {
        status: follow
            .uncertain_abort()
            .and_then(|attempt| proof(Paired::Stop, attempt)),
        start: follow
            .start_key()
            .filter(|_| follow.lost())
            .and_then(|(_, attempt)| proof(Paired::ConfirmMove, attempt)),
    }
}

/// The row's reads due now, each sent where it belongs: this computer, the
/// paired holder (`holder_paired`), or the followed move's starting
/// computer, with what each must show to settle an attempt.
pub(super) fn begin_reads(
    opened: &mut Opened,
    holder_paired: bool,
    proofs: Proofs,
    calls: &mut Vec<(Call, usize)>,
    now: Instant,
) {
    let (phase, picking) = (opened.phase, picking(opened));
    let agent = opened.agent().to_owned();
    for (read, at) in opened
        .computer
        .reads_at(&agent, picking, holder_paired, now)
    {
        let proof = match (read.op(), &at) {
            (Op::AgentMoveStatus, At::Origin(_)) => proofs.status.clone().map(Box::new),
            (Op::AgentMoves, At::Origin(_)) => proofs.start.clone().map(Box::new),
            _ => None,
        };
        calls.push((Call::MoveRead(read, at, proof), phase));
    }
}

/// What a read about a move settled, beside what the row shows.
enum Settled {
    Nothing,
    /// A stop or a try whose answer was lost, by its request key.
    Abort(String),
    /// A start whose answer was lost, sent with that request key, which
    /// started the move it names.
    Start(String, String),
}

/// A read about the move, from where it was sent. A read that `proof`
/// came with, which shows how a lost attempt went, settles that attempt,
/// its conflict key and what is kept of it, only while that proof's
/// sending is still the attempt's last; a move read as ended has its start
/// no longer kept.
pub(super) fn read(
    s: &mut App,
    which: WindowId,
    at: At,
    proof: Option<Box<Proof>>,
    answer: Answer,
    tx: &mut Tx,
) -> bool {
    let proof = proof.map(|proof| *proof);
    let Some(agent) = opened(s, which).map(|held| held.agent().to_owned()) else {
        return false;
    };
    let current = proof
        .as_ref()
        .is_some_and(|proof| proof.current(crate::shown::Shown::peek(&s.data.details_actions)));
    let away = s.data.elsewhere(&agent);
    let opened = opened_mut(s, which).expect("the dialog taking its read");
    let generation = match &at {
        At::Origin(link) => Some(link.generation),
        At::Here | At::Holder => None,
    };
    let mut settled = Settled::Nothing;
    let changed = match (at, answer) {
        (_, Answer::ComputerStatus(result)) => {
            let follow = &mut opened.computer;
            // Only the move's own record, over the link it must come by,
            // proves anything, and only of the attempt the proof is for.
            let proven = current
                && proof
                    .as_ref()
                    .is_some_and(|proof| follow.uncertain_abort() == Some(proof.attempt.as_str()))
                && matches!(&result, Ok(record)
                    if follow.status_fits(&agent, record, generation)
                        && follow.proves_abort(&agent, record));
            let attempt = follow.uncertain_abort().map(str::to_owned);
            let changed = follow.read_on(&agent, result, generation);
            if proven && let Some(attempt) = attempt {
                follow.abort_settled();
                settled = Settled::Abort(attempt);
            }
            changed || proven
        }
        (At::Origin(link), Answer::ComputerMoveList(result)) => {
            let key = opened.computer.start_key().map(|(_, key)| key.to_owned());
            // A list asked before a later try of the start, or with no
            // proof at all, says nothing of it.
            let result = if current {
                result
            } else {
                Err(Failure::Unanswered)
            };
            let found = opened
                .computer
                .found_at_origin(&agent, result, link.generation);
            if let (Some(cut), Some(key)) = (found, key) {
                settled = Settled::Start(key, cut);
                if picking(opened) {
                    opened.change_page(Page::Rows);
                    super::rest_focus(opened, tx);
                }
            }
            true
        }
        (At::Holder, Answer::ComputerMoveList(result)) => opened.computer.checked(&agent, result),
        // A move from this computer, of an Alfonso another one holds now,
        // is followed only where no other list has it too.
        (At::Here, Answer::ComputerMoveList(result)) if away => {
            opened.computer.found_here(&agent, result)
        }
        (At::Here, Answer::ComputerMoveList(result)) => opened
            .computer
            .found(&agent, result.map(|listing| listing.moves)),
        (At::Here | At::Holder, Answer::ComputerTargets(result)) => listed(opened, result, tx),
        _ => false,
    };
    let ended = ended(opened);
    keep_settled(s, &agent, proof, settled, ended);
    changed
}

/// The id of the followed move from a paired computer, once it is read as
/// ended.
fn ended(opened: &Opened) -> Option<String> {
    let follow = &opened.computer;
    follow.origin()?;
    follow
        .record()
        .filter(|record| !record.open())
        .map(|record| record.cut_id.clone())
}

/// Keeps, for every window, what a read or an answer settled: the lost
/// attempt's conflict key released by its proof together with what is
/// kept of the attempt, and the start of a move read as ended no longer
/// kept. A stop or a try of that move stays kept until it is settled.
fn keep_settled(
    s: &mut App,
    agent: &str,
    proof: Option<Proof>,
    settled: Settled,
    ended: Option<String>,
) {
    if matches!(settled, Settled::Nothing) && ended.is_none() {
        return;
    }
    crate::shown::Shown::apply(&mut s.data.details_actions, |actions| {
        match (&settled, &proof) {
            (Settled::Abort(key), Some(proof)) if proof.current(actions) => {
                proof.settle(actions);
                actions.abort_settled(agent, key);
            }
            (Settled::Start(key, cut), Some(proof)) if proof.current(actions) => {
                proof.settle(actions);
                actions.found_move(agent, key, cut);
            }
            _ => {}
        }
        if let Some(cut) = &ended {
            actions.retire_move(agent, cut);
        }
        true
    });
}
fn start(s: &mut App, tx: &mut Tx) {
    let Some(held) = opened(s, tx.window_key()) else {
        return;
    };
    let Page::Computer(picker) = &held.page else {
        return;
    };
    let tiles = tiles(s, held);
    let Some((operation, req)) =
        picker.request(&held.computer, held.agent(), &tiles, outbox::new_id)
    else {
        return;
    };
    let to = picker
        .picked(&tiles)
        .map(|(_, tile)| tile.name.clone())
        .unwrap_or_default();
    if !s.allows(START, &operation, tx) {
        return;
    }
    let opened = opened_mut(s, tx.window_key()).expect("the choice is open");
    if let Page::Computer(picker) = &mut opened.page {
        picker.start(&mut opened.computer, &req, &to);
    }
    send(s, Call::Agent(req), tx);
}

/// Whether a start a paired holder's choice confirmed still stands as it
/// was reviewed: the choice waits for it, the computer it names can take
/// the Alfonso, and the holder's own list shows no move of it, all read
/// through the link the Alfonso is read through now.
fn start_still_holds(s: &App, review: &Review<WindowId>) -> bool {
    opened(s, review.window).is_some_and(|opened| {
        let follow = &opened.computer;
        matches!(&opened.page, Page::Computer(picker) if picker.sending())
            && follow.source_clear()
            && follow
                .start_key()
                .and_then(|(member, _)| follow.target(member))
                .is_some_and(|target| target.can_take)
    })
}

/// The start of a move of an Alfonso a paired computer holds, to the
/// computer `member` the choice showed when it was drawn as `drawn`: one
/// paired change to that holder, which the input gate lets through once.
/// Where the move starts is kept from this moment, so it is followed there
/// whatever happens to this dialog.
fn start_there(s: &mut App, tx: &mut Tx, drawn: &Review<WindowId>, member: &str) {
    let which = s.windows.id_of(tx.window_key());
    let ShownSource::Paired(holder) = &drawn.source else {
        return;
    };
    let Some(held) = opened(s, which) else {
        return;
    };
    let Page::Computer(picker) = &held.page else {
        return;
    };
    let tiles = tiles(s, held);
    // A press goes only to the computer the choice showed: a list read
    // again since then may have picked another.
    let Some((_, tile)) = picker
        .picked(&tiles)
        .filter(|(_, tile)| tile.member == member)
    else {
        return;
    };
    let to_name = tile.name.clone();
    let Some((operation, req)) =
        picker.request(&held.computer, held.agent(), &tiles, outbox::new_id)
    else {
        return;
    };
    let agent = held.agent().to_owned();
    let Some(key) = Paired::ConfirmMove.conflict_key(&holder.pair(), &agent, None) else {
        return;
    };
    let press = s.press_kind(START, tx);
    let Some(pressed) = remote::press(
        s,
        which,
        START,
        drawn,
        Paired::ConfirmMove,
        None,
        confirm_control,
        operation,
        press,
    ) else {
        return;
    };
    let opened = opened_mut(s, which).expect("the choice is open");
    // A start tried again after its answer was lost is this opening's own
    // again until it answers.
    opened.computer.abandon();
    if let Page::Computer(picker) = &mut opened.page {
        picker.start(&mut opened.computer, &req, &to_name);
    }
    let attempt = request_key(&req);
    crate::shown::Shown::quiet(&mut s.data.details_actions).start_move(MoveStart {
        agent,
        origin: ComputerLink {
            pair: holder.pair(),
            generation: pressed.catalog.binding_number(),
        },
        name: holder.name.clone(),
        request_key: attempt.clone(),
        to: member.to_owned(),
        to_name,
        cut: None,
        in_flight: true,
        lost: false,
    });
    let change = Change {
        pressed,
        destination: Destination::Holder,
        op: req.op(),
        params: req.params().clone(),
        options: req.options(),
        key,
        attempt,
        reads: start_still_holds,
    };
    send(s, Call::Change(Box::new(change)), tx);
}

fn request_key(req: &Request) -> String {
    req.params()["request_key"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

fn stop(s: &mut App, tx: &mut Tx, drawn: Option<&Review<WindowId>>) {
    if opened(s, tx.window_key()).is_some_and(|held| held.computer.origin().is_some()) {
        if let Some(drawn) = drawn {
            stop_there(s, tx, drawn, Paired::Stop);
        }
        return;
    }
    press(
        s,
        STOP,
        |follow, agent, handed| follow.stop(agent, handed, outbox::new_id),
        tx,
    );
}

fn try_again(s: &mut App, tx: &mut Tx, drawn: Option<&Review<WindowId>>) {
    if opened(s, tx.window_key()).is_some_and(|held| held.computer.origin().is_some()) {
        if let Some(drawn) = drawn {
            stop_there(s, tx, drawn, Paired::TryAgain);
        }
        return;
    }
    press(
        s,
        TRY_AGAIN,
        |follow, agent, _| follow.retry(agent, outbox::new_id),
        tx,
    );
}

/// Whether a stop of a move from a paired computer still stands as it was
/// reviewed: the row still offers Stop, for the move it was pressed for.
fn stop_still_holds(s: &App, review: &Review<WindowId>) -> bool {
    press_still_holds(s, review, Paired::Stop)
}

/// The same for Try again under a stop that got stuck.
fn retry_still_holds(s: &App, review: &Review<WindowId>) -> bool {
    press_still_holds(s, review, Paired::TryAgain)
}

fn press_still_holds(s: &App, review: &Review<WindowId>, action: Paired) -> bool {
    opened(s, review.window).is_some_and(|opened| {
        let follow = &opened.computer;
        follow.cut_id().is_some()
            && follow.pressed_cut() == follow.cut_id()
            && s.agent(opened.agent()).is_some_and(|agent| {
                let row = row_rules(s, opened, agent);
                match action {
                    Paired::TryAgain => row.can_retry(),
                    _ => row.can_stop(),
                }
            })
    })
}

/// Stop the move or Try again under a move that started on a paired
/// computer, drawn as `drawn`: one paired change to that computer, over the
/// link the move was captured on or read afresh over since, whoever holds
/// the Alfonso now.
fn stop_there(s: &mut App, tx: &mut Tx, drawn: &Review<WindowId>, action: Paired) {
    let which = s.windows.id_of(tx.window_key());
    let Some(held) = opened(s, which) else {
        return;
    };
    let Some(origin) = held.computer.origin().cloned() else {
        return;
    };
    let agent = held.agent().to_owned();
    let request = match action {
        Paired::TryAgain => held.computer.retry(&agent, outbox::new_id),
        _ => held.computer.stop(&agent, false, outbox::new_id),
    };
    let Some((operation, req)) = request else {
        return;
    };
    let Some(cut) = req.params()["cut_id"].as_str().map(str::to_owned) else {
        return;
    };
    let Some(key) = action.conflict_key(&origin.link.pair, &agent, None) else {
        return;
    };
    let control = if action == Paired::TryAgain {
        TRY_AGAIN
    } else {
        STOP
    };
    let press = s.press_kind(control, tx);
    let Some(pressed) = remote::press(
        s,
        which,
        control,
        drawn,
        action,
        Some(&origin.link),
        |s, opened| origin_control(s, opened, action),
        operation,
        press,
    ) else {
        return;
    };
    let opened = opened_mut(s, which).expect("the move's row is open");
    opened.computer.pressed(&req);
    let attempt = request_key(&req);
    // Where it goes and for which move is kept from this moment, so it is
    // settled there whatever happens to this dialog.
    crate::shown::Shown::quiet(&mut s.data.details_actions).abort_move(MoveAbort {
        agent,
        origin: origin.link.clone(),
        name: origin.name.clone(),
        cut,
        request_key: attempt.clone(),
        retry: action == Paired::TryAgain,
        in_flight: true,
        lost: false,
    });
    let change = Change {
        pressed,
        destination: Destination::Origin(origin.link),
        op: req.op(),
        params: req.params().clone(),
        options: req.options(),
        key,
        attempt,
        reads: match action {
            Paired::TryAgain => retry_still_holds,
            _ => stop_still_holds,
        },
    };
    send(s, Call::Change(Box::new(change)), tx);
}

/// Sends the one operation a press on a move's control authorises.
fn press(
    s: &mut App,
    key: &'static str,
    request: impl Fn(&Follow, &str, bool) -> Option<(Operation, Request)>,
    tx: &mut Tx,
) {
    let Some(held) = opened(s, tx.window_key()) else {
        return;
    };
    let handed = rules::handed(s.agent(held.agent()).and_then(|agent| agent.place.as_ref()));
    let Some((operation, req)) = request(&held.computer, held.agent(), handed) else {
        return;
    };
    if !s.allows(key, &operation, tx) {
        return;
    }
    let opened = opened_mut(s, tx.window_key()).expect("the move's row is open");
    opened.computer.pressed(&req);
    send(s, Call::Agent(req), tx);
}

/// Entorhinal's answer to a start from the choice, for the dialog in the
/// window `which`. An accepted start closes the choice on the move's steps.
pub(super) fn moved(
    s: &mut App,
    which: WindowId,
    result: Result<Started, Failure>,
    prompt: Option<alfonso_core::wire::settings::lifecycle::OperatorPrompt>,
    tx: &mut Tx,
) -> bool {
    let Some(opened) = opened_mut(s, which) else {
        return false;
    };
    if !opened.computer.starting() {
        return false;
    }
    let picker = match &mut opened.page {
        Page::Computer(picker) => Some(picker),
        _ => None,
    };
    if opened.computer.started_with_prompt(picker, result, prompt) && picking(opened) {
        opened.change_page(Page::Rows);
        super::rest_focus(opened, tx);
    }
    true
}

/// How a paired change pressed on this row ended, for the dialog in the
/// window `which`, which the press was made in.
pub(super) fn changed(s: &mut App, which: WindowId, changed: Changed, tx: &mut Tx) -> bool {
    match changed.action {
        Paired::ConfirmMove => started_there(s, which, changed, tx),
        Paired::Stop | Paired::TryAgain => stopped_there(s, which, changed),
        _ => false,
    }
}

/// The paired holder's answer to a start. One that started the move has
/// the move followed on that holder, over the link it was sent on. One
/// never sent says so only on the choice it was pressed on.
fn started_there(s: &mut App, which: WindowId, changed: Changed, tx: &mut Tx) -> bool {
    let start = crate::shown::Shown::peek(&s.data.details_actions)
        .move_start(&changed.review.agent)
        .filter(|start| start.request_key == changed.attempt)
        .cloned();
    let holder = match &changed.review.source {
        ShownSource::Paired(holder) => holder.name.clone(),
        ShownSource::Local | ShownSource::Unavailable(_) => None,
    };
    let unreachable = paired_holder(s, &changed.review.agent).is_none();
    let Some(opened) = opened_mut(s, which) else {
        return false;
    };
    if !opened.computer.starting() || opened.computer.resumed_start() {
        return false;
    }
    let picking = picking(opened);
    let picker = match &mut opened.page {
        Page::Computer(picker) if opened.phase == changed.review.phase => Some(picker),
        _ => None,
    };
    match changed.outcome {
        Outcome::Done(Done::Moved(started)) => {
            let Some(start) = start else {
                // Without where it started, the move can't be followed
                // anywhere safely; what is known is that it may have started.
                alfonso_core::log_line!("details: a move started with no start kept for it");
                opened.computer.started(picker, Err(Failure::Unanswered));
                return true;
            };
            opened.computer.adopt(Origin {
                link: start.origin,
                name: start.name,
            });
            if opened.computer.started(picker, Ok(started)) && picking {
                opened.change_page(Page::Rows);
                super::rest_focus(opened, tx);
            }
        }
        Outcome::Refused(refusal) => {
            let failure = Failure::Refused {
                code: refusal.code,
                detail: refusal.detail,
            };
            opened.computer.started(picker, Err(failure));
        }
        // An answer lost or unreadable keeps its request key for an
        // explicit try of the same start; nothing is sent again by itself.
        // The computer it was sent to is asked for its own record of it.
        Outcome::Uncertain | Outcome::Done(_) => {
            opened.computer.started(picker, Err(Failure::Unanswered));
            if let Some(start) = start {
                opened.computer.lost_start(Origin {
                    link: start.origin,
                    name: start.name,
                });
            }
        }
        Outcome::Unsent(_) => {
            let holder = holder.as_deref().unwrap_or(ANOTHER_COMPUTER);
            let notice = if unreachable {
                approval_key::watch_closed(holder)
            } else {
                NOT_STARTED.into()
            };
            opened.computer.start_unsent(picker, Some(notice));
        }
    }
    true
}

/// The starting computer's answer to Stop the move or Try again.
fn stopped_there(s: &mut App, which: WindowId, changed: Changed) -> bool {
    let Some(opened) = opened_mut(s, which) else {
        return false;
    };
    if !opened.computer.presses.sending {
        return false;
    }
    match changed.outcome {
        Outcome::Done(Done::Stopped(record)) => opened.computer.stopped(Ok(record)),
        Outcome::Refused(refusal) => opened.computer.stopped(Err(Failure::Refused {
            code: refusal.code,
            detail: refusal.detail,
        })),
        Outcome::Uncertain | Outcome::Done(_) => {
            opened.computer.stopped(Err(Failure::Unanswered));
        }
        // Never sent: nothing changed, and the control is as it was.
        Outcome::Unsent(_) => opened.computer.presses.sending = false,
    }
    let ended = ended(opened);
    let agent = changed.review.agent;
    keep_settled(s, &agent, None, Settled::Nothing, ended);
    true
}

/// Entorhinal's list of computers. One that says the Alfonso lives on
/// another computer closes the choice: the row then names that computer.
pub(super) fn listed(opened: &mut Opened, result: Result<Targets, Failure>, tx: &mut Tx) -> bool {
    opened.computer.listed(result);
    if opened.computer.held_elsewhere() && picking(opened) {
        opened.change_page(Page::Rows);
        super::rest_focus(opened, tx);
    }
    true
}

/* ------------------------------------------------------------- drawing */

/// The control that opens the choice of computer: this computer's own for
/// an Alfonso here, the shared rule's for one a paired computer holds,
/// which reads "Move…" or says where the move is made instead.
fn move_control(s: &App, opened: &Opened, movable: bool, tab: i32) -> Option<El> {
    let sending = opened.computer.presses.sending;
    match open_control(s, opened) {
        None => movable.then(|| {
            // Beside the computer's name the short words are enough.
            button(s, MOVE, rules::MOVE_THERE, Weight::Plain, !sending, open)
                .control
                .label(rules::MOVE)
                .tab_index(tab)
        }),
        Some(Control::Button { enabled }) => Some(
            button(
                s,
                MOVE,
                rules::MOVE_THERE,
                Weight::Plain,
                enabled && !sending,
                open_there,
            )
            .control
            .tab_index(tab),
        ),
        Some(Control::There(words)) => {
            Some(super::elsewhere::there(s, "details-computer-there", words))
        }
        Some(Control::Nothing) => None,
    }
}

pub(super) fn section(s: &InWindow, opened: &Opened, agent: &Agent, tab: i32) -> El {
    let p = &s.palette;
    let sending = opened.computer.presses.sending;
    // What a press on Stop or Try again of a paired computer's move is
    // checked against: the dialog as drawn now.
    let drawn = opened
        .computer
        .origin()
        .and_then(|_| remote::review(s, s.id()));
    let title_key = "details-computer-title";
    match row_rules(s, opened, agent).shown_with_prompt(s.data.operator_prompt()) {
        Shown::Rest {
            title,
            line: _,
            movable,
        } => {
            let here = super::elsewhere::away(s, opened.agent()).is_none();
            fact_of(
                ROW,
                glyph(
                    s,
                    if here {
                        &icons::LAPTOP
                    } else {
                        &icons::MONITOR
                    },
                ),
                computer_name(s, &title, |part| card_title(s, part)),
                [under(s, window::computer_line(here))],
                move_control(s, opened, movable, tab),
            )
        }
        Shown::Unsure {
            title,
            note,
            movable,
        } => fact_of(
            ROW,
            glyph(s, &icons::LAPTOP),
            computer_name(s, &title, |part| card_title(s, part)),
            [wrap(note, UNDER_SIZE, p.ink_3).key("details-computer-unsure")],
            move_control(s, opened, movable, tab).filter(|_| movable),
        ),
        Shown::Moving {
            title,
            alert,
            steps,
            action,
            note,
        } => {
            framed(
                ROW,
                col()
                    .w_full()
                    .min_w(0.)
                    .gap(S8)
                    .child(heading(s, title_key, title))
                    .children(alert.map(|alert| stuck(s, "details-computer-held", alert)))
                    .children(steps.iter().enumerate().map(|(at, step)| {
                        step_line(s, format!("details-computer-step-{at}"), step)
                    }))
                    .children(note.map(|note| {
                        crate::ui::refusal_text(
                            &note,
                            !s.windows.get(s.id()).gate.looks_only(),
                            |words| wrap(words, 12., p.danger),
                        )
                        .key("details-computer-notice")
                    }))
                    .children(action.map(|action| controls(s, opened, action, tab, drawn))),
            )
        }
        Shown::Stuck {
            title,
            first,
            second,
            note,
        } => framed(
            ROW,
            col()
                .w_full()
                .min_w(0.)
                .gap(S10)
                .child(heading(s, title_key, title))
                .child(note_banner(
                    s,
                    "details-computer-stuck",
                    (&icons::CIRCLE_ALERT, p.danger, p.danger.alpha(0.08)),
                    first,
                    Some(second),
                ))
                .children(note.map(|note| {
                    crate::ui::refusal_text(
                        &note,
                        !s.windows.get(s.id()).gate.looks_only(),
                        |words| wrap(words, 12., p.danger),
                    )
                    .key("details-computer-notice")
                }))
                .child(control_row(
                    button(
                        s,
                        TRY_AGAIN,
                        alfonso_core::panes::details_dialog::TRY_AGAIN,
                        Weight::Primary,
                        !sending && stop_enabled(s, opened, Paired::TryAgain),
                        move |s, tx| try_again(s, tx, drawn.as_ref()),
                    )
                    .control
                    .tab_index(tab),
                )),
        ),
        Shown::Done {
            title,
            banner,
            notices,
        } => framed(
            ROW,
            col()
                .w_full()
                .min_w(0.)
                .gap(S10)
                .child(heading(s, title_key, title))
                .child(done_banner(s, "details-computer-done", banner))
                .children(notices.into_iter().map(|notice| {
                    note_banner(
                        s,
                        notice.key,
                        (&icons::CIRCLE_ALERT, p.warn, p.warn.alpha(0.10)),
                        notice.first,
                        Some(notice.second),
                    )
                })),
        ),
        Shown::Stopped {
            title,
            first,
            second,
        } => framed(
            ROW,
            col()
                .w_full()
                .min_w(0.)
                .gap(S10)
                .child(heading(s, title_key, title))
                .child(note_banner(
                    s,
                    "details-computer-stopped",
                    (&icons::CIRCLE_ALERT, p.ink, p.neutral_wash),
                    first,
                    Some(second),
                ))
                .children(refusal_details(s, opened, tab))
                .child(
                    row()
                        .w_full()
                        .justify_end()
                        .children(move_control(s, opened, true, tab)),
                ),
        ),
    }
}

fn refusal_details(s: &App, held: &Opened, tab: i32) -> Option<El> {
    let message = held.computer.refusal_message()?;
    let cut = held.computer.cut_id()?.to_owned();
    let expanded = held.disclosed_move.as_ref() == Some(&cut);
    let glyph = if expanded {
        &icons::CHEVRON_DOWN
    } else {
        &icons::CHEVRON_RIGHT
    };
    let toggle = crate::ui::kit::disclosure(s, "Details", glyph, expanded, move |s, tx| {
        if let Some(held) = opened_mut(s, tx.window_key())
            && held.computer.cut_id() == Some(cut.as_str())
        {
            held.disclosed_move = (!expanded).then(|| cut.clone());
            tx.instant();
        }
    })
    .key(REFUSAL)
    .tab_index(tab)
    .press_on_return();
    Some(
        col()
            .w_full()
            .min_w(0.)
            .gap(S6)
            .items_start()
            .child(toggle)
            .children(
                expanded.then(|| wrap(message, UNDER_SIZE, s.palette.ink_2).selectable(true)),
            ),
    )
}

fn controls(
    s: &App,
    opened: &Opened,
    action: Action,
    tab: i32,
    drawn: Option<Review<WindowId>>,
) -> El {
    let p = &s.palette;
    let sending = opened.computer.presses.sending;
    match action {
        Action::Stop => control_row(
            button(
                s,
                STOP,
                alfonso_core::panes::details_dialog::harness::STOP,
                Weight::Plain,
                !sending && stop_enabled(s, opened, Paired::Stop),
                move |s, tx| stop(s, tx, drawn.as_ref()),
            )
            .control
            .tab_index(tab),
        ),
        Action::Late(words) => wrap(words, 12., p.ink_3).key("details-computer-not-stoppable"),
        Action::Stopping => wrap(rules::STOPPING, 12., p.ink_3).key("details-computer-stopping"),
        Action::Paused(words) => wrap(words, 12., p.ink_3).key("details-computer-paused"),
    }
}

/// The computers the Alfonso may move to, with the buttons that go back or
/// start the move.
pub(super) fn choice(
    s: &InWindow,
    opened: &Opened,
    picker: &Picker,
    name: &str,
) -> (El, Vec<FootAction>) {
    let p = &s.palette;
    let here = Here::this();
    let names = &s.data.module_names;
    let tiles = tiles(s, opened);
    let picked = picker.picked(&tiles);
    // A paired holder's choice names both computers and is confirmed on
    // this one; this computer's own names the check it asks for.
    let holder = paired_holder(s, opened.agent());
    let from = holder
        .as_ref()
        .map(|holder| holder.name.as_deref().unwrap_or(ANOTHER_COMPUTER));
    let (sentence, note) = match from {
        Some(from) => (
            picked.map(|(_, tile)| rules::sentence_from(name, from, &tile.name)),
            picker.note_at(name, from, names),
        ),
        None => (
            picked.map(|(_, tile)| rules::sentence(name, &tile.name)),
            picker.note(name, here, names),
        ),
    };
    let away = picker.away_line(name, &tiles);
    let waits = picker.waits_line(name, &tiles);
    let has_heard_line = picker.has_heard_line(&tiles);
    let notice = rules::listing_notice(opened.computer.listing(), name);
    let read_again_offered = notice.as_ref().is_some_and(|(_, failed)| *failed);
    let list: El = match notice {
        Some((notice, failed)) => wrap(notice, 12.5, if failed { p.danger } else { p.ink_3 })
            .key("details-computer-list-notice"),
        None if tiles.is_empty() => {
            wrap(rules::NONE_ELSE, 12.5, p.ink_3).key("details-computer-list-notice")
        }
        None => row()
            .key(TILES)
            .role("radiogroup")
            .label(rules::COMPUTER)
            .w_full()
            .min_w(0.)
            .gap(S6)
            .children(tiles.iter().enumerate().map(|(at, tile)| {
                let shown = computer_tile(
                    s,
                    tile_key(at),
                    (tile.name.clone(), tile.line.clone()),
                    picked.is_some_and(|(now, _)| now == at),
                    tile.enabled,
                )
                .label(tile.spoken(&crate::ui::computer_spoken(s, &tile.name)))
                .children(has_heard_line.then(|| {
                    let heard = tile.heard.as_deref().unwrap_or(EMPTY_LINE);
                    line(heard.to_owned(), UNDER_SIZE, p.ink_3)
                }));
                if tile.enabled {
                    shown.on_press(move |s: &mut App, tx: &mut Tx| pick(s, at, tx))
                } else {
                    shown
                }
            })),
    };
    let cancel = button(
        s,
        CANCEL,
        super::rules::CANCEL,
        Weight::Plain,
        true,
        |s, tx| {
            super::back(s, tx);
        },
    );
    // What a press on the start is checked against: the dialog as drawn now.
    let drawn = from.and_then(|_| remote::review(s, s.id()));
    let start_button = |s: &App| match from {
        Some(_) => {
            let enabled = picker.can_start(&tiles)
                && confirm_control(s, opened).and_then(|control| control.button()) == Some(true);
            let member = picked.map(|(_, tile)| tile.member.clone());
            let drawn = drawn.clone();
            button(
                s,
                START,
                &picker.button(&tiles),
                Weight::Primary,
                enabled,
                move |s, tx| {
                    if let (Some(drawn), Some(member)) = (&drawn, &member) {
                        start_there(s, tx, drawn, member);
                    }
                },
            )
        }
        None => button(
            s,
            START,
            &picker.button(&tiles),
            Weight::Primary,
            picker.can_start(&tiles),
            start,
        ),
    };
    let body = col()
        .w_full()
        .min_w(0.)
        .gap(S10)
        .child(list)
        .children(
            sentence.map(|sentence| wrap(sentence, 12.5, p.ink_2).key("details-computer-sentence")),
        )
        .children(
            [(waits, WAITS), (away, AWAY)]
                .into_iter()
                .filter_map(|(line, key)| {
                    let (words, said) = line?;
                    let line = wrap(words, 12.5, p.warn).key(key);
                    Some(if said {
                        line
                    } else {
                        line.opacity(0.).a11y_hidden()
                    })
                }),
        )
        .children(note.map(|note| {
            let draw = |words: &str| {
                crate::ui::refusal_text(words, !s.windows.get(s.id()).gate.looks_only(), |words| {
                    wrap(words, 12.5, p.danger)
                })
                .key("details-computer-start-notice")
            };
            if from.is_none() && picker.cannot_ask() {
                let first = picker
                    .cannot_ask_first(name, here, names)
                    .unwrap_or_default();
                let line = crate::ui::setup_offer::cannot_ask(s, &first, &note);
                crate::ui::setup_offer::element(
                    s,
                    "details-computer-move-setup-operator-prompt",
                    &line,
                    draw,
                )
            } else {
                draw(&note)
            }
        }));
    let mut actions = vec![cancel];
    actions.extend(read_again_offered.then(|| {
        button(
            s,
            READ_AGAIN,
            alfonso_core::panes::details_dialog::TRY_AGAIN,
            Weight::Primary,
            true,
            read_again,
        )
    }));
    actions.extend((!tiles.is_empty()).then(|| start_button(s)));
    (body, actions)
}
