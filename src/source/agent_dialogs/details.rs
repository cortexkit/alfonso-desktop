use std::{future::Future, sync::Arc};

use alfonso_core::panes::details_dialog::computer::At;
use alfonso_core::panes::details_dialog::elsewhere::{self, Route};
use alfonso_core::panes::details_dialog::shown_source::ShownSource;
use alfonso_core::wire::agent_move;
use alfonso_core::wire::harness_switch::{self as moves, StartFailure, Started, Switch};
use alfonso_core::wire::head_model::Choices;
use alfonso_core::wire::{
    Op, agent_details as wire, archive, call_options, call_routing, conn::Conn, folder_browse,
    no_link, no_paired_link, projects, withheld,
};
use subc_client_rs::{CallError, CallOptions};

use crate::shown::Shown;
use crate::state::{App, Which};

pub(crate) mod change;
mod identity;
pub(crate) use identity::SavedIdentity;
pub(crate) mod offers;
pub(crate) mod questions;

use alfonso_core::panes::details_dialog::remote_actions::Unsent;

pub(crate) enum Call {
    Agent(wire::Request),
    ApplyPending(wire::Request, u64),
    Identity(Box<alfonso_core::panes::details_dialog::IdentityWrite>),
    Refresh(wire::Request),
    CheckPersona(wire::Request),
    Check(wire::Request),
    Pack(projects::Request),
    Folders(projects::Request),
    FolderWrite(projects::Write),
    ArchiveList,
    /// Like the paired holder’s targets, but on the local connection only.
    ArchiveHere(wire::Request),
    /// Routing's models on the harness a move would go to, by the harness
    /// and the runner Prefrontal's list of targets names for it.
    Models(String, String),
    /// A read about a move to another computer, sent where its purpose
    /// says: this computer, the computer that holds the Alfonso, or the
    /// computer the followed move started on. It may carry what its answer
    /// must show to settle an attempt whose answer was lost.
    MoveRead(wire::Request, At, Option<Box<change::Proof>>),
    /// Ask the paired computer that hosts the Fonso about its open work,
    /// any archive in progress and how it would protect a new archive file.
    /// The Retire page reads that protection too, for Archive instead.
    ArchiveRead(wire::Request),
    /// The Retire page's read of an Alfonso's open work on a paired
    /// computer, over that computer's own link: the holder's preview before
    /// the hold, or the cleanup at the computer it was retired from.
    RetireRead(wire::Request, At),
    /// A read the Folders row makes of a paired computer over that
    /// computer's own link: the holder's list of the project's folders, or
    /// its resolution of the Alfonso's starting path; or, after a removal,
    /// the list again at the computer the removal went to. What it carries
    /// comes back with its answer.
    FolderRead(projects::Request, At, FolderAsk),
    /// The folder picker's read of the paired computer that holds the
    /// Alfonso, over that computer's own link: its first page or a page of
    /// a folder, by the number its answer must bring back.
    Browse(folder_browse::Request, u64),
    /// A confirmed change to an Alfonso on a paired computer, which goes
    /// through the last checks in [`change`] before it leaves.
    Change(Box<change::Change>),
}

/// What a read of the Folders row carries, to come back with its answer.
pub(crate) enum FolderAsk {
    /// A list of folders, with what its answer must show to settle each
    /// removal whose answer was lost.
    List(Vec<change::Proof>),
    /// A resolution of the starting path, by the number of its request:
    /// only the answer to the request still on its way lands.
    Resolve(u64),
}
pub(crate) enum Answer {
    Identity(Box<SavedIdentity>),
    Retired(wire::Request, Result<wire::Disposed, wire::Failure>),
    Applied(Result<wire::PersonaChanged, wire::PersonaFailure>),
    PendingApplied(u64, Result<wire::PersonaChanged, wire::PersonaFailure>),
    /// What Prefrontal stored as the Alfonso's purpose.
    Purpose(
        wire::Request,
        Result<alfonso_core::wire::hire::PurposeSet, wire::Failure>,
    ),
    Refreshed(Result<wire::PersonaChoices, wire::Failure>),
    PersonaSaved(Result<wire::PersonaChoices, wire::Failure>),
    Work(Result<wire::OpenWork, wire::Failure>),
    Checked(Result<wire::OpenWork, wire::Failure>),
    Pack(Result<projects::PackRead, ()>),
    Folders(Result<projects::Listing, ()>),
    FolderWritten(Result<Option<projects::Listing>, projects::Failure>),
    ArchiveList(Result<archive::Listing, archive::Error>),
    Models(String, Result<Choices, String>),
    /// Prefrontal's list of where a move to another harness may go.
    Targets(Result<Vec<moves::Target>, moves::TargetsFailure>),
    /// A move's start, from the choice or from Try again.
    Moved(Result<Started, StartFailure>),
    Stopped(Result<Option<Switch>, wire::Failure>),
    Status(Result<Option<Switch>, wire::Failure>),
    /// A start of a move to another computer, from the choice.
    ComputerMoved(Result<agent_move::Started, agent_move::Failure>),
    /// The answer to Stop the move or Try again under a move to another
    /// computer.
    ComputerStopped(Result<agent_move::Move, agent_move::Failure>),
    /// One read of the move to another computer the dialog follows.
    ComputerStatus(Result<agent_move::Move, agent_move::Failure>),
    /// The moves this computer holds, read to find one already under way.
    ComputerMoves(Result<Vec<agent_move::Move>, agent_move::Failure>),
    /// The computers the Alfonso may move to.
    ComputerTargets(Result<alfonso_core::wire::archive::Targets, agent_move::Failure>),
    /// A list of moves read from where a move read's purpose sent it, with
    /// the rows it couldn't read counted.
    ComputerMoveList(Result<agent_move::Listing, agent_move::Failure>),
    /// The answer to a move read, with where it was sent.
    MoveRead(At, Option<Box<change::Proof>>, Box<Answer>),
    /// How the paired computer that holds the Alfonso would protect an
    /// archive file, from its list of computers.
    ArchiveTargets(Result<alfonso_core::wire::archive::Targets, agent_move::Failure>),
    /// A paired computer's open work, with where it was read: the holder's
    /// preview, or the cleanup at the computer it was retired from.
    RetireRead(At, Result<wire::OpenWork, wire::Failure>),
    /// A paired computer's list of folders, with where it was read and the
    /// removals whose lost answers it may settle.
    FoldersThere(At, Vec<change::Proof>, Result<projects::Listing, ()>),
    /// The holder's resolution of the Alfonso's starting path, with the
    /// number of the request it answers.
    Resolved(u64, Result<projects::Resolution, ()>),
    /// The holder's answer to the folder picker's read, with the number of
    /// the read it answers.
    Browsed(u64, Browsed),
    /// Prefrontal's answer to a change of whom a head reports to.
    Supervisor(
        wire::Request,
        Result<alfonso_core::wire::reporting::SupervisorSet, wire::Failure>,
    ),
    /// How a confirmed change to an Alfonso on a paired computer ended.
    Changed(Box<change::Changed>),
    /// How one attempt of the Questions row's change ended.
    Questions(Box<questions::Saved>),
}

pub(crate) struct Reply {
    pub opening: String,
    pub phase: usize,
    pub answer: Answer,
}

/// What the holder answered to one of the folder picker's reads.
pub(crate) enum Browsed {
    /// Its first page: home and drives.
    Places(Result<Vec<folder_browse::Place>, folder_browse::Failure>),
    /// A page of a folder.
    Page(Result<folder_browse::Page, folder_browse::Failure>),
}

impl Call {
    /// The operation the call makes, for where it may go.
    fn op(&self) -> Op {
        match self {
            Self::Agent(req)
            | Self::ApplyPending(req, _)
            | Self::Refresh(req)
            | Self::CheckPersona(req)
            | Self::Check(req) => req.op(),
            Self::Pack(req) | Self::Folders(req) | Self::FolderRead(req, ..) => req.op(),
            Self::FolderWrite(write) => write.request().op(),
            Self::ArchiveList => Op::ArchiveList,
            Self::ArchiveHere(req) => req.op(),
            Self::Models(..) => Op::RoutingHeadChoices,
            Self::MoveRead(req, ..) | Self::ArchiveRead(req) | Self::RetireRead(req, _) => req.op(),
            Self::Browse(req, _) => req.op(),
            Self::Change(change) => change.op,
            Self::Identity(_) => unreachable!("identity writes go to this computer's hub"),
        }
    }

    /// Reads may still run in a window that a script drives.
    fn writes(&self) -> bool {
        matches!(
            self,
            Self::FolderWrite(_) | Self::Change(_) | Self::Identity(_) | Self::ApplyPending(..)
        ) || matches!(self, Self::Agent(req) if matches!(
            req.op(),
            Op::AgentRename | Op::AgentSetAvatar | Op::AgentDispose
                | Op::CoreAgentSetPersona
                | Op::CoreAgentSetPurpose
                | Op::CoreAgentSetSupervisor
                | Op::CoreAgentSwitchHarness
                | Op::CoreAgentSwitchHarnessCancel
                | Op::AgentMove
                | Op::AgentMoveAbort
        ))
    }

    /// The answer to a reply's bytes.
    fn answer(self, reply: Result<Vec<u8>, CallError>) -> Answer {
        match self {
            Self::ArchiveList => Answer::ArchiveList(archive::reply(reply)),
            Self::Models(harness, _) => Answer::Models(harness, moves::choices_reply(reply)),
            Self::Refresh(_) => Answer::Refreshed(wire::persona_choices_reply(reply)),
            Self::CheckPersona(_) => Answer::PersonaSaved(wire::persona_choices_reply(reply)),
            Self::ApplyPending(_, serial) => {
                Answer::PendingApplied(serial, wire::set_persona_reply(reply))
            }
            Self::Check(_) => Answer::Checked(wire::open_work_reply(reply)),
            Self::Folders(_) => Answer::Folders(folder_list(reply)),
            Self::FolderWrite(_) => Answer::FolderWritten(Err(projects::Failure::Unanswered)),
            Self::Change(change) => Answer::Changed(Box::new(change.unsent(Unsent::NoLink))),
            Self::Identity(_) => unreachable!("identity writes decode both stages at the hub"),
            Self::ArchiveRead(req) | Self::ArchiveHere(req) => match req.op() {
                Op::AgentArchiveTargets => Answer::ArchiveTargets(agent_move::targets_reply(reply)),
                Op::CoreAgentOpenWork => Answer::Work(wire::open_work_reply(reply)),
                _ => unreachable!("not a read the archive form makes"),
            },
            Self::RetireRead(_, at) => Answer::RetireRead(at, wire::open_work_reply(reply)),
            Self::Browse(req, request) => Answer::Browsed(
                request,
                match req.path() {
                    None => Browsed::Places(folder_browse::places_reply(reply)),
                    Some(_) => Browsed::Page(folder_browse::page_reply(reply)),
                },
            ),
            Self::FolderRead(req, at, ask) => match (req.op(), ask) {
                (Op::ProjectsEnumerate, FolderAsk::List(proofs)) => {
                    Answer::FoldersThere(at, proofs, folder_list(reply))
                }
                (Op::ProjectResolve, FolderAsk::Resolve(request)) => {
                    Answer::Resolved(request, resolution(reply))
                }
                _ => unreachable!("not a read the Folders row makes"),
            },
            Self::MoveRead(req, at, proof) => {
                let answer = match req.op() {
                    Op::AgentMoveStatus => Answer::ComputerStatus(agent_move::status_reply(reply)),
                    Op::AgentMoves => Answer::ComputerMoveList(agent_move::moves_listing(reply)),
                    Op::AgentArchiveTargets => {
                        Answer::ComputerTargets(agent_move::targets_reply(reply))
                    }
                    _ => unreachable!("not a read about a move"),
                };
                Answer::MoveRead(at, proof, Box::new(answer))
            }
            Self::Agent(req) => match req.op() {
                Op::AgentDispose => Answer::Retired(req, wire::dispose_reply(reply)),
                Op::CoreAgentSetPersona => Answer::Applied(wire::set_persona_reply(reply)),
                Op::CoreAgentSetPurpose => {
                    let stored = alfonso_core::wire::hire::set_purpose_reply(reply);
                    Answer::Purpose(req, stored)
                }
                Op::CoreAgentSetSupervisor => {
                    let set = alfonso_core::wire::reporting::set_supervisor_reply(reply);
                    Answer::Supervisor(req, set)
                }
                Op::CoreAgentOpenWork => Answer::Work(wire::open_work_reply(reply)),
                Op::CoreAgentSwitchHarness => Answer::Moved(moves::start_reply(reply)),
                Op::CoreAgentSwitchHarnessCancel => Answer::Stopped(moves::cancel_reply(reply)),
                Op::CoreAgentSwitchStatus => Answer::Status(moves::status_reply(reply)),
                Op::CoreAgentSwitchTargets => Answer::Targets(moves::targets_reply(reply)),
                Op::AgentMove => Answer::ComputerMoved(agent_move::start_reply(reply)),
                Op::AgentMoveAbort => Answer::ComputerStopped(agent_move::abort_reply(reply)),
                Op::AgentMoveStatus => Answer::ComputerStatus(agent_move::status_reply(reply)),
                Op::AgentMoves => Answer::ComputerMoves(agent_move::moves_reply(reply)),
                Op::AgentArchiveTargets => {
                    Answer::ComputerTargets(agent_move::targets_reply(reply))
                }
                _ => unreachable!("not a Fonso details request"),
            },
            Self::Pack(_) => Answer::Pack(match reply {
                Ok(bytes) => projects::pack(&bytes).map_err(|error| {
                    alfonso_core::log_line!("project.get_pack reply: {error}");
                }),
                Err(error) => {
                    alfonso_core::log_line!("project.get_pack: {error}");
                    Err(())
                }
            }),
        }
    }

    #[cfg(test)]
    fn recorded(&self, calls: &mut super::Calls) -> Result<Vec<u8>, CallError> {
        let (op, body) = match self {
            Self::ArchiveList => return calls(Op::ArchiveList, archive::list_params()),
            Self::Models(harness, runner) => {
                let params = moves::choices_params_under(runner, harness);
                return calls(Op::RoutingHeadChoices, params);
            }
            Self::Agent(req)
            | Self::ApplyPending(req, _)
            | Self::Refresh(req)
            | Self::CheckPersona(req)
            | Self::Check(req)
            | Self::MoveRead(req, ..)
            | Self::ArchiveRead(req)
            | Self::ArchiveHere(req)
            | Self::RetireRead(req, _) => (req.op(), req.body()),
            Self::Pack(req) | Self::Folders(req) | Self::FolderRead(req, ..) => {
                (req.op(), req.body())
            }
            Self::Browse(req, _) => (req.op(), req.body()),
            Self::FolderWrite(_) => unreachable!("folder writes read again after acceptance"),
            Self::Change(_) => unreachable!("a paired change never goes to the recorded calls"),
            Self::Identity(_) => unreachable!("the recorded hub answers identity writes in order"),
        };
        let body: serde_json::Value = serde_json::from_slice(&body).expect("request JSON");
        calls(op, body["params"].clone())
    }
}

/// Whether the dialog's calls have somewhere to go: a link to the daemon, or
/// in a test the recorded calls or the recorder that stand in for one.
pub(crate) fn connected(s: &App) -> bool {
    #[cfg(test)]
    if s.data.agent_dialogs.calls.is_some() {
        return true;
    }
    s.live
        .as_ref()
        .is_some_and(|live| live.here_conn().is_some())
}

/// Sends `call`, made from the details of `agent`, and queues its answer
/// for the dialog that opened as `opening`.
pub(crate) fn send(
    s: &mut App,
    which: impl Which,
    agent: &str,
    call: Call,
    opening: String,
    phase: usize,
) {
    // A window driven by a script, or drawn for a picture, never changes anything. It
    // does read when it has a link, so it shows the values the computer really has.
    // With no link it is a scene whose state was set by hand, and a failed read must
    // not replace that.
    if s.windows.get(which).gate.looks_only() && (call.writes() || !connected(s)) {
        return;
    }
    let reply = move |answer| {
        super::Reply::Details(Box::new(Reply {
            opening,
            phase,
            answer,
        }))
    };
    // A paired change takes its destination from what was reviewed, never
    // from the operation alone, and no recorded stand-in answers it.
    if let Call::Change(change) = call {
        change::send(s, *change, reply);
        return;
    }
    if let Call::Identity(write) = call {
        identity::send(s, *write, reply);
        return;
    }
    // So does a read about a move: one for the holder or for the computer a
    // followed move started on goes over that computer's own link. The
    // Retire page's and the Folders row's reads of a paired computer go the
    // same way.
    if let Call::MoveRead(_, At::Holder | At::Origin(_), _)
    | Call::RetireRead(..)
    | Call::FolderRead(..) = &call
    {
        move_read(s, agent, call, reply);
        return;
    }
    // And the archive form's reads of a paired holder, and the folder
    // picker's.
    if let Call::ArchiveRead(_) | Call::Browse(..) = &call {
        holder_read(s, agent, call, reply);
        return;
    }
    // For an Alfonso on another computer, what is that computer's goes
    // there over the pairing, and nothing that would be this computer's
    // own is asked here. A move read for this computer is this computer's.
    // Its purpose and persona, and the personas it may take, go where the
    // details show it from, which may be no computer at all: one whose
    // place is another computer's is never read or changed here, even
    // while no link to that computer matches it.
    let route = match &call {
        Call::MoveRead(_, At::Here, _) => None,
        _ if matches!(
            call.op(),
            Op::CoreAgentSetPurpose | Op::CoreAgentSetPersona | Op::CoreAgentPersonaChoices
        ) =>
        {
            match s.data.shown_source(agent) {
                ShownSource::Local => None,
                ShownSource::Paired(_) => Some(elsewhere::route(call.op())),
                ShownSource::Unavailable(_) => Some(Route::Nowhere),
            }
        }
        _ => s.data.elsewhere(agent).then(|| elsewhere::route(call.op())),
    };
    if route == Some(Route::Nowhere) {
        alfonso_core::log_line!(
            "details of {agent}: {} isn't asked of this computer for a Fonso on another",
            call.op().name()
        );
        let answer = call.answer(Err(withheld("held on another computer")));
        s.data.agent_dialogs.replies.push(reply(answer));
        return;
    }
    #[cfg(test)]
    if let Some(calls) = &mut s.data.agent_dialogs.calls {
        let answer = match call {
            Call::FolderWrite(write) => super::ready(change_folder(write, |req| {
                let body: serde_json::Value =
                    serde_json::from_slice(&req.body()).expect("request JSON");
                std::future::ready(calls(req.op(), body["params"].clone()))
            })),
            call => {
                let result = call.recorded(calls);
                call.answer(result)
            }
        };
        let state = &mut *s.data.agent_dialogs;
        state
            .held_details_replies
            .as_mut()
            .unwrap_or(&mut state.replies)
            .push(reply(if route == Some(Route::Holder) {
                from_holder(answer)
            } else {
                answer
            }));
        return;
    }
    if route == Some(Route::Holder) {
        to_holder(s, agent, call, reply);
        return;
    }
    if let Some(live) = &*s.live
        && let Some(consumer) = live.consumer.get().map(Arc::clone)
    {
        // A read about the Alfonso lands only while it is read through the
        // binding it was asked under, and a change of binding closes it.
        let guard = if !call.writes() && elsewhere::bound_read(call.op()) {
            let Some(reached) = live.reach(&mut s.data, agent) else {
                let answer = call.answer(Err(no_paired_link()));
                s.data.agent_dialogs.replies.push(reply(answer));
                return;
            };
            Some(reached)
        } else {
            None
        };
        let (out, held) = (live.out.clone(), guard.clone());
        let land = move |reply: super::Reply| {
            out.change(move |data| {
                if held.as_ref().is_none_or(|held| held.current(data)) {
                    data.agent_dialogs.replies.push(reply);
                }
            });
        };
        let task = live.runtime.spawn(async move {
            let result = match &call {
                Call::ArchiveList => {
                    Conn::Here(consumer.clone())
                        .call(Op::ArchiveList, &archive::list_params(), call_options())
                        .await
                }
                Call::Agent(req)
                | Call::ApplyPending(req, _)
                | Call::Refresh(req)
                | Call::CheckPersona(req)
                | Call::Check(req)
                | Call::MoveRead(req, ..)
                | Call::ArchiveRead(req)
                | Call::ArchiveHere(req)
                | Call::RetireRead(req, _) => req.call(&consumer).await,
                Call::Pack(req) | Call::Folders(req) => req.call(&consumer).await,
                Call::Models(harness, runner) => {
                    let params = moves::choices_params_under(runner, harness);
                    call_routing(&consumer, Op::RoutingHeadChoices, &params, call_options()).await
                }
                Call::Change(_) => unreachable!("a paired change is sent above"),
                Call::Identity(_) => unreachable!("an identity change is sent above"),
                Call::FolderRead(..) => unreachable!("a paired folder read is sent above"),
                Call::Browse(..) => unreachable!("the folder picker's read is sent above"),
                Call::FolderWrite(_) => {
                    let Call::FolderWrite(write) = call else {
                        unreachable!()
                    };
                    let consumer = &*consumer;
                    let answer =
                        change_folder(write, |req| async move { req.call(consumer).await }).await;
                    land(reply(answer));
                    return;
                }
            };
            land(reply(call.answer(result)));
        });
        if let Some(guard) = &guard {
            live.close_with(&mut s.data, guard, task.abort_handle());
        }
    } else {
        // A test's stand-in for this computer answers a move's reads and
        // changes, so a test sees which computer each one reached.
        #[cfg(test)]
        if let Some(conn) = s.live.as_ref().and_then(|live| live.here_conn())
            && let Call::Agent(req) | Call::MoveRead(req, At::Here, _) = &call
            && matches!(
                req.op(),
                Op::AgentMove
                    | Op::AgentMoveAbort
                    | Op::AgentMoveStatus
                    | Op::AgentMoves
                    | Op::AgentArchiveTargets
            )
        {
            let live = s.live.as_ref().expect("the stand-in's connection");
            let out = live.out.clone();
            live.runtime.spawn(async move {
                let result = match &call {
                    // A change goes as the stand-in's change, a read as its
                    // read, as this computer's daemon tells them apart.
                    Call::Agent(req) if matches!(req.op(), Op::AgentMove | Op::AgentMoveAbort) => {
                        alfonso_core::wire::conn::Write::new(conn, Arc::default())
                            .call(req.op(), req.params(), req.options())
                            .await
                    }
                    Call::Agent(req) | Call::MoveRead(req, ..) => {
                        conn.call(req.op(), req.params(), req.options()).await
                    }
                    _ => unreachable!("a move's call"),
                };
                let reply = reply(call.answer(result));
                out.change(move |data| data.agent_dialogs.replies.push(reply));
            });
            return;
        }
        s.data
            .agent_dialogs
            .replies
            .push(reply(call.answer(Err(no_link()))));
    }
}

/// A paired refusal must never suggest setting up this computer, even if
/// the agent is back on this computer when the answer arrives.
fn from_holder(answer: Answer) -> Answer {
    let refused = || wire::Failure::Refused(projects::PRESENCE_UNAVAILABLE.into());
    match answer {
        Answer::Moved(Err(StartFailure::Other(wire::Failure::CannotAsk))) => {
            Answer::Moved(Err(StartFailure::Other(refused())))
        }
        Answer::Stopped(Err(wire::Failure::CannotAsk)) => Answer::Stopped(Err(refused())),
        answer => answer,
    }
}

/// Sends a call about `agent`, which lives on another computer, over the
/// pairing to that computer. A read is made through the binding it is read
/// through now, and its answer is dropped when it lands after that binding
/// was replaced; a change goes once, on the binding the press was made
/// for, and a new binding stops one not yet sent.
fn to_holder(
    s: &mut App,
    agent: &str,
    call: Call,
    reply: impl FnOnce(Answer) -> super::Reply + Send + 'static,
) {
    let Some(live) = s.live.as_ref() else {
        let answer = call.answer(Err(no_link()));
        s.data.agent_dialogs.replies.push(reply(answer));
        return;
    };
    let out = live.out.clone();
    if call.writes() {
        let Some(write) = live.write_to(&mut s.data, agent) else {
            let answer = call.answer(Err(no_paired_link()));
            s.data.agent_dialogs.replies.push(reply(answer));
            return;
        };
        live.runtime.spawn(async move {
            let result = match &call {
                Call::Agent(req) | Call::ApplyPending(req, _) => {
                    write.call(req.op(), req.params(), req.options()).await
                }
                _ => Err(withheld("not a change the other computer takes")),
            };
            let reply = reply(from_holder(call.answer(result)));
            out.change(move |data| data.agent_dialogs.replies.push(reply));
        });
        return;
    }
    let Some(reached) = live.reach(&mut s.data, agent) else {
        let answer = call.answer(Err(no_paired_link()));
        s.data.agent_dialogs.replies.push(reply(answer));
        return;
    };
    let held = reached.clone();
    let task = async move {
        let conn = &held.conn;
        let result = match &call {
            Call::Agent(req) | Call::Refresh(req) | Call::CheckPersona(req) | Call::Check(req) => {
                conn.call(req.op(), req.params(), req.options()).await
            }
            Call::Models(harness, runner) => {
                let params = moves::choices_params_under(runner, harness);
                conn.call(Op::RoutingHeadChoices, &params, call_options())
                    .await
            }
            _ => Err(withheld("not read from the other computer")),
        };
        let reply = reply(call.answer(result));
        out.change(move |data| {
            if held.current(data) {
                data.agent_dialogs.replies.push(reply);
            }
        });
    };
    live.spawn_reached(&mut s.data, &reached, task);
}

/// The offers the paired computer `computer` shares with the details over
/// its link `link`, once known.
fn offers_at(
    data: &crate::source::Data,
    computer: &str,
    link: &alfonso_core::wire::bindings::Binding,
) -> Option<alfonso_core::wire::conn::DetailsCatalog> {
    Shown::peek(&data.details_actions)
        .offers
        .catalog(computer, link)
        .cloned()
}

/// Sends a read of the paired computer that holds `agent` over that
/// computer's own link, as its offers allow it now, through the binding
/// the Alfonso is read through: its answer lands only while it still is.
fn holder_read(
    s: &mut App,
    agent: &str,
    call: Call,
    reply: impl FnOnce(Answer) -> super::Reply + Send + 'static,
) {
    let holder = match s.data.shown_source(agent) {
        ShownSource::Paired(holder) => Some(holder.fingerprint),
        ShownSource::Local | ShownSource::Unavailable(_) => None,
    };
    let link = holder.and_then(|holder| {
        let link = s.data.computer_bindings.get(&holder)?.clone();
        let offers = offers_at(&s.data, &holder, &link)?;
        Some((link, offers))
    });
    let Some(live) = s.live.as_ref() else {
        let answer = call.answer(Err(no_link()));
        s.data.agent_dialogs.replies.push(reply(answer));
        return;
    };
    let out = live.out.clone();
    let reached = link.as_ref().and_then(|_| live.reach(&mut s.data, agent));
    let (Some((link, offers)), Some(reached)) = (link, reached) else {
        let answer = call.answer(Err(no_paired_link()));
        s.data.agent_dialogs.replies.push(reply(answer));
        return;
    };
    let held = reached.clone();
    let task = async move {
        let result = match &call {
            Call::MoveRead(req, ..) | Call::ArchiveRead(req) | Call::RetireRead(req, _) => {
                held.conn
                    .call_details(&link, &offers, req.op(), req.params(), req.options())
                    .await
            }
            Call::FolderRead(req, ..) => {
                held.conn
                    .call_details(&link, &offers, req.op(), req.params(), folder_options(req))
                    .await
            }
            Call::Browse(req, _) => {
                held.conn
                    .call_details(&link, &offers, req.op(), &req.params(), call_options())
                    .await
            }
            _ => unreachable!("a read of the holder"),
        };
        let reply = reply(call.answer(result));
        out.change(move |data| {
            if held.current(data) {
                data.agent_dialogs.replies.push(reply);
            }
        });
    };
    live.spawn_reached(&mut s.data, &reached, task);
}

/// Sends a read about a move, or the Retire page's read of a paired
/// computer's open work, to the computer its purpose names, over that
/// computer's own link, as its offers allow it now: the holder through the
/// link the Alfonso is read through, whose answer lands only while it still
/// is; or the computer a followed move started on, or an Alfonso was
/// retired from, over its link of the generation the read names, whose
/// answer lands only while that link is still the computer's.
fn move_read(
    s: &mut App,
    agent: &str,
    call: Call,
    reply: impl FnOnce(Answer) -> super::Reply + Send + 'static,
) {
    let (Call::MoveRead(_, at, _) | Call::RetireRead(_, at) | Call::FolderRead(_, at, _)) = &call
    else {
        unreachable!("a move read")
    };
    let at = at.clone();
    let Some(live) = s.live.as_ref() else {
        let answer = call.answer(Err(no_link()));
        s.data.agent_dialogs.replies.push(reply(answer));
        return;
    };
    let out = live.out.clone();
    match at {
        At::Holder => holder_read(s, agent, call, reply),
        At::Origin(origin) => {
            let computer = origin.pair.fingerprint.clone();
            let found = s
                .data
                .computer_bindings
                .get(&computer)
                .filter(|link| link.number == origin.generation)
                .cloned()
                .and_then(|link| {
                    let conn = crate::source::computer_lists::paired_conn(&s.data, &link)?;
                    let offers = offers_at(&s.data, &computer, &link)?;
                    Some((link, conn, offers))
                });
            let Some((link, conn, offers)) = found else {
                let answer = call.answer(Err(no_paired_link()));
                s.data.agent_dialogs.replies.push(reply(answer));
                return;
            };
            live.runtime.spawn(async move {
                let result = match &call {
                    Call::MoveRead(req, ..) | Call::RetireRead(req, _) => {
                        conn.call_details(&link, &offers, req.op(), req.params(), req.options())
                            .await
                    }
                    Call::FolderRead(req, ..) => {
                        conn.call_details(
                            &link,
                            &offers,
                            req.op(),
                            req.params(),
                            folder_options(req),
                        )
                        .await
                    }
                    _ => unreachable!("a move read"),
                };
                let reply = reply(call.answer(result));
                out.change(move |data| {
                    // A frame over a link since replaced is never the
                    // move's: it is dropped, and the move read again.
                    if Shown::peek(&data.computer_bindings).is_current(&computer, link.number) {
                        data.agent_dialogs.replies.push(reply);
                    }
                });
            });
        }
        At::Here => unreachable!("a read here goes the way this computer's reads go"),
    }
}

fn folder_list(result: Result<Vec<u8>, CallError>) -> Result<projects::Listing, ()> {
    match result {
        Ok(bytes) => projects::listing(&bytes).map_err(|error| {
            alfonso_core::log_line!("project folders reply: {error}");
        }),
        Err(error) => {
            alfonso_core::log_line!("project folders: {error}");
            Err(())
        }
    }
}

/// The holder's resolution of a starting path. A refusal, or an answer that
/// can't be read, establishes nothing.
fn resolution(result: Result<Vec<u8>, CallError>) -> Result<projects::Resolution, ()> {
    match result {
        Ok(bytes) => projects::resolution(&bytes).map_err(|error| {
            alfonso_core::log_line!("project resolve reply: {error}");
        }),
        Err(error) => {
            alfonso_core::log_line!("project resolve: {error}");
            Err(())
        }
    }
}

/// How long a read of the Folders row may take over the pairing: a list of
/// every project as long as this computer's own list may take.
fn folder_options(req: &projects::Request) -> CallOptions {
    if req.op() == Op::ProjectsEnumerate {
        alfonso_core::wire::full_read_options()
    } else {
        alfonso_core::wire::operation_options(req.op(), call_options(), None)
    }
}

async fn change_folder<F, Fut>(write: projects::Write, mut call: F) -> Answer
where
    F: FnMut(projects::Request) -> Fut,
    Fut: Future<Output = Result<Vec<u8>, CallError>>,
{
    let result = match write.accept(call(write.request().clone()).await) {
        Ok(_) => Ok(folder_list(call(projects::enumerate()).await).ok()),
        Err(error) => Err(error),
    };
    Answer::FolderWritten(result)
}
