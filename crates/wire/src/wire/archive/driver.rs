use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use subc_client_rs::SubscribeOptions;

use super::{Error, Password, Ticket, archive_ticket, body, call, call_error, operation};
use crate::{
    gate::Operation,
    wire::{
        Op, REOPEN_AFTER,
        bindings::Binding,
        call_options,
        conn::{Conn, DetailsCatalog, Watch},
        retry_wait,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Archive,
    Restore,
}

impl Kind {
    pub fn status_op(self) -> Op {
        match self {
            Self::Archive => Op::AgentArchiveStatus,
            Self::Restore => Op::AgentRestoreStatus,
        }
    }

    pub fn watch_op(self) -> Op {
        match self {
            Self::Archive => Op::AgentArchiveWatch,
            Self::Restore => Op::AgentRestoreWatch,
        }
    }

    pub fn cancel_op(self) -> Op {
        match self {
            Self::Archive => Op::AgentArchiveCancel,
            Self::Restore => Op::AgentRestoreCancel,
        }
    }

    pub fn cancel_operation(self, cut: &str) -> Operation {
        operation(self.cancel_op(), cut, "")
    }
}

/// A password is never part of these requests. No ticket means account keys.
fn protect(mut params: Value, ticket: Option<&Ticket>) -> Value {
    if let Some(ticket) = ticket {
        params["protection"] = json!({"ticket": ticket.as_str()});
    }
    params
}

pub fn archive_params(agent: &str, request_key: &str, ticket: Option<&Ticket>) -> Value {
    protect(
        json!({"agent_id": agent, "request_key": request_key}),
        ticket,
    )
}

pub fn restore_params(
    agent: &str,
    archive: &str,
    request_key: &str,
    ticket: Option<&Ticket>,
) -> Value {
    protect(
        json!({"agent_id": agent, "archive_id": archive, "request_key": request_key}),
        ticket,
    )
}

pub fn archive_operation(agent: &str) -> Operation {
    operation(Op::AgentArchive, agent, "")
}

pub fn restore_operation(agent: &str, archive: &str) -> Operation {
    operation(Op::AgentRestore, agent, archive)
}

pub fn cut_params(cut: &str) -> Value {
    json!({"cut_id": cut})
}

pub fn cancel_params(cut: &str, request_key: &str) -> Value {
    json!({"cut_id": cut, "request_key": request_key})
}

pub fn targets_params(agent: &str) -> Value {
    json!({"agent_id": agent})
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Started {
    pub cut_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Status {
    pub cut_id: String,
    pub agent_id: String,
    pub state: Stage,
    /// Older services omit this member; only its presence is meaningful.
    #[serde(default, deserialize_with = "super::super::agent_move::member_present")]
    pub kept_chat_copy: bool,
}

/// Cancel replies report the same state but do not name an agent.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Cancelled {
    pub cut_id: String,
    pub state: Stage,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Stage {
    WaitingForTurn(Turn),
    Freezing,
    Saving {
        module: String,
    },
    Sealing,
    Writing,
    Written,
    MovingLocation,
    TakingOver,
    Checking {
        missing: Vec<Missing>,
    },
    Importing {
        module: String,
    },
    Claiming,
    Activating {
        module: String,
    },
    Releasing {
        waiting_on: Vec<String>,
    },
    Cancelling,
    Done,
    Failed {
        step: String,
        code: String,
        detail: Option<Value>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Turn {
    pub module: String,
    pub run_id: String,
    pub harness: String,
    pub session: String,
}

impl Turn {
    pub fn chat_key(&self) -> crate::wire::transcript::Key {
        (self.harness.clone(), self.session.clone())
    }

    pub fn stop_operation(&self) -> Operation {
        crate::wire::stop::operation(&self.session, &self.run_id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Missing {
    pub module: String,
    pub optional: bool,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Targets {
    pub agent_id: String,
    /// Only the holder knows the operation to follow. Older holders omit it.
    pub open_archive: Option<super::OpenArchive>,
    pub targets: Vec<Target>,
    #[serde(default, deserialize_with = "TargetProtection::present")]
    pub protection: TargetProtection,
}

/// How the holder says it can protect a new archive, not the protection of
/// an existing archive file. Older holders may omit this from their reply.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TargetProtection {
    AccountKeys,
    PasswordRequired,
    #[default]
    Missing,
    Null,
    Unknown,
}

impl TargetProtection {
    fn present<'de, D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        Ok(match Value::deserialize(de)? {
            Value::Null => Self::Null,
            value => match value.as_str() {
                Some("account_keys") => Self::AccountKeys,
                Some("password_required") => Self::PasswordRequired,
                _ => Self::Unknown,
            },
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Target {
    #[serde(rename = "box")]
    pub box_id: String,
    pub can_take: bool,
    pub name: Option<String>,
    pub record_written_at: Option<i64>,
    pub reasons: Vec<TargetReason>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum TargetReason {
    DifferentRunner {
        module: String,
    },
    VersionPairUntested {
        module: String,
        ref_kind: String,
        writes: String,
        reads: Option<Vec<String>>,
    },
    /// The computer can take the Fonso, but this module doesn't run there:
    /// what it keeps for the Fonso waits until it does.
    WaitsForModule {
        module: String,
    },
    #[serde(other)]
    Unknown,
}

/// The caller has already gated the press. Carry its request key across an
/// unanswered try; neither the ticket nor the start is requested twice here.
pub async fn start_archive(
    conn: &Conn,
    agent: &str,
    request_key: &str,
    ticket: Option<&Ticket>,
) -> Result<Started, Error> {
    call(
        conn,
        Op::AgentArchive,
        &archive_params(agent, request_key, ticket),
    )
    .await
}

#[derive(Debug)]
pub struct PasswordStartError {
    pub error: Error,
    /// If the first start may have landed, an explicit retry carries this
    /// same ticket and request key, without asking for a second ticket.
    pub ticket_to_keep: Option<Ticket>,
}

/// One already-gated Archive press. Taking the password by value lets it
/// be dropped as soon as Engram has answered, before Entorhinal is called.
pub async fn start_archive_with_password(
    conn: &Conn,
    agent: &str,
    request_key: &str,
    password: Password,
) -> Result<Started, PasswordStartError> {
    start_archive_with_password_using(
        agent,
        request_key,
        password,
        |password| archive_ticket(conn, password),
        |op, params| async move { conn.call(op, &params, super::options(op)).await },
    )
    .await
}

/// Runs the same ticket and start sequence with a supplied transport.
pub async fn start_archive_with_password_using<TicketFuture, StartFuture>(
    agent: &str,
    request_key: &str,
    password: Password,
    ticket: impl FnOnce(Password) -> TicketFuture,
    send: impl FnOnce(Op, Value) -> StartFuture,
) -> Result<Started, PasswordStartError>
where
    TicketFuture: Future<Output = Result<super::ArchiveTicket, Error>>,
    StartFuture: Future<Output = Result<Vec<u8>, subc_client_rs::CallError>>,
{
    let ticket = ticket(password)
        .await
        .map_err(|error| PasswordStartError {
            error,
            ticket_to_keep: None,
        })?
        .ticket;
    super::reply(
        send(
            Op::AgentArchive,
            archive_params(agent, request_key, Some(&ticket)),
        )
        .await,
    )
    .map_err(|error| PasswordStartError {
        ticket_to_keep: error.may_have_landed().then_some(ticket),
        error,
    })
}

pub async fn start_restore(
    conn: &Conn,
    agent: &str,
    archive: &str,
    request_key: &str,
    ticket: Option<&Ticket>,
) -> Result<Started, Error> {
    call(
        conn,
        Op::AgentRestore,
        &restore_params(agent, archive, request_key, ticket),
    )
    .await
}

pub async fn status(conn: &Conn, kind: Kind, cut: &str) -> Result<Status, Error> {
    call(conn, kind.status_op(), &cut_params(cut)).await
}

pub async fn cancel(
    conn: &Conn,
    kind: Kind,
    cut: &str,
    request_key: &str,
) -> Result<Cancelled, Error> {
    call(conn, kind.cancel_op(), &cancel_params(cut, request_key)).await
}

pub async fn targets(conn: &Conn, agent: &str) -> Result<Targets, Error> {
    call(conn, Op::AgentArchiveTargets, &targets_params(agent)).await
}

pub struct StatusWatch(Watch);

impl StatusWatch {
    pub async fn next(&mut self) -> Result<Option<Status>, Error> {
        match self.0.next().await {
            Some(bytes) => body(&bytes).map(Some),
            None => self.0.ended().await.map(|()| None).map_err(call_error),
        }
    }
}

/// The frames of one status watch, in order; `None` once it ended cleanly.
pub trait StatusFrames: Send {
    fn frame(&mut self) -> impl Future<Output = Result<Option<Status>, Error>> + Send;
}

impl StatusFrames for StatusWatch {
    fn frame(&mut self) -> impl Future<Output = Result<Option<Status>, Error>> + Send {
        self.next()
    }
}

/// Follows the operation `cut` of `agent` until a status says it ended:
/// one status read, then its watch, opened again after it ends. A clean
/// end opens it again after [`REOPEN_AFTER`]; an error waits longer after
/// each failure in a row ([`retry_wait`]). After the final status the watch
/// is given [`REOPEN_AFTER`] to end as it should. Only statuses of that
/// operation are passed to `emit`.
pub async fn follow<S, W, F>(
    agent: &str,
    cut: &str,
    mut status: impl FnMut() -> S,
    mut watch: impl FnMut() -> W,
    mut emit: impl FnMut(Status),
) where
    S: Future<Output = Result<Status, Error>>,
    W: Future<Output = Result<F, Error>>,
    F: StatusFrames,
{
    let mut failures = 0u32;
    loop {
        let mut terminal = false;
        let mut emit = |status: Status| {
            if status.agent_id == agent && status.cut_id == cut {
                terminal |= matches!(status.state, Stage::Done | Stage::Failed { .. });
                emit(status);
            }
            terminal
        };
        if let Ok(status) = status().await
            && emit(status)
        {
            return;
        }
        let ended = match watch().await {
            Ok(mut watch) => loop {
                match watch.frame().await {
                    Ok(Some(status)) => {
                        failures = 0;
                        if emit(status) {
                            // Deliver the final frame before checking the stream end.
                            let ended = tokio::time::timeout(REOPEN_AFTER, async {
                                while watch.frame().await?.is_some() {}
                                Ok::<(), Error>(())
                            })
                            .await;
                            if !matches!(ended, Ok(Ok(()))) {
                                log_line!("archive: status watch failed at its end");
                            }
                            return;
                        }
                    }
                    Ok(None) => break Ok(()),
                    Err(error) => break Err(error),
                }
            },
            Err(error) => Err(error),
        };
        let delay = match ended {
            Ok(()) => {
                failures = 0;
                REOPEN_AFTER
            }
            Err(_) => {
                if failures == 0 {
                    log_line!("archive: status watch ended with an error");
                }
                failures = failures.saturating_add(1);
                retry_wait(failures)
            }
        };
        tokio::time::sleep(delay).await;
    }
}

/// [`follow`] over a newer link to the computer the operation started on:
/// a status read of the operation `cut` of `agent` must answer before its
/// watch is opened there, and that read is passed to `resumed`. The read
/// is asked at most `tries` times, with a wait that grows after each answer
/// that isn't that operation's ([`retry_wait`]); after the last one nothing
/// more is asked.
pub async fn resume<S, W, F>(
    agent: &str,
    cut: &str,
    tries: u32,
    mut status: impl FnMut() -> S,
    watch: impl FnMut() -> W,
    resumed: impl FnOnce(Status),
    emit: impl FnMut(Status),
) where
    S: Future<Output = Result<Status, Error>>,
    W: Future<Output = Result<F, Error>>,
    F: StatusFrames,
{
    for attempt in 1..=tries {
        match status().await {
            Ok(found) if found.agent_id == agent && found.cut_id == cut => {
                let ended = matches!(found.state, Stage::Done | Stage::Failed { .. });
                resumed(found);
                if !ended {
                    follow(agent, cut, status, watch, emit).await;
                }
                return;
            }
            _ if attempt < tries => tokio::time::sleep(retry_wait(attempt)).await,
            _ => {}
        }
    }
    log_line!("archive: no status of it over the new link");
}

/// One status read of the archive `cut` from a paired computer, over its
/// computer link `binding`, while that link's catalog `catalog` shares it.
pub async fn status_at(
    conn: &Conn,
    binding: &Binding,
    catalog: &DetailsCatalog,
    cut: &str,
) -> Result<Status, Error> {
    super::reply(
        conn.call_details(
            binding,
            catalog,
            Kind::Archive.status_op(),
            &cut_params(cut),
            call_options(),
        )
        .await,
    )
}

/// The status watch of the archive `cut` on a paired computer, as
/// [`status_at`] reads it.
pub async fn watch_at(
    conn: &Conn,
    binding: &Binding,
    catalog: &DetailsCatalog,
    cut: &str,
) -> Result<StatusWatch, Error> {
    conn.watch_details(
        binding,
        catalog,
        Kind::Archive.watch_op(),
        &cut_params(cut),
        SubscribeOptions::default(),
    )
    .await
    .map(StatusWatch)
    .map_err(call_error)
}

pub async fn watch(conn: &Conn, kind: Kind, cut: &str) -> Result<StatusWatch, Error> {
    conn.watch(
        kind.watch_op(),
        &cut_params(cut),
        SubscribeOptions::default(),
    )
    .await
    .map(StatusWatch)
    .map_err(call_error)
}
