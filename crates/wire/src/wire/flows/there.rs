//! The flows of one paired computer, read and changed over its own link.
//!
//! Each paired computer has a store of its own, [`There`], because a flow's
//! id is only its own on its computer: two computers can hold flows of one
//! id. So its overviews, details, readied Uninstall, pending Pause and last
//! failure can never be another computer's.
//!
//! What a computer didn't give is never taken for nothing. [`Standing`] says
//! why a list isn't there, or isn't what the computer would say now: it
//! didn't answer, it doesn't share its flows with this app, or it is too old
//! to give them.

use std::collections::HashMap;

use serde_json::json;
use subc_client_rs::CallError;

use super::super::conn::{Conn, DetailsUnavailable, ReadNotShared, TooOld, Write};
use super::super::{maybe_sent, not_offered, transient_refusal};
use super::{
    Details, Flows, Op, Overview, ReadFrom, Refused, Scope, SnapshotEvent, Template, Toggle, body,
    call_options, details, overview_params, overview_reply, removed_page, templates_reply,
};

/// Why a paired computer didn't give its flows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// It can't be reached, or couldn't answer this time.
    NoAnswer,
    /// It doesn't let this app see its flows. A computer whose list of
    /// operations doesn't name these counts as one, since that list leaves
    /// out both what an older version lacks and what isn't allowed.
    NotShared,
    /// Its CortexKit or its Automations is older than this app needs.
    TooOld,
    /// This app is older than that computer needs.
    AppTooOld,
}

impl Trouble {
    pub fn of(error: &CallError) -> Self {
        if let Some(old) = TooOld::from_call(error) {
            return if old.app_is_older() {
                Self::AppTooOld
            } else {
                Self::TooOld
            };
        }
        if ReadNotShared::from_call(error).is_some() {
            return Self::NotShared;
        }
        match error {
            CallError::NotSent(source) if source.is::<DetailsUnavailable>() => Self::NotShared,
            CallError::Module(refusal) if not_offered(&refusal.code) => Self::TooOld,
            CallError::Module(refusal) if keeps_out(&refusal.code) => Self::NotShared,
            _ => Self::NoAnswer,
        }
    }

    /// Whether what was read before must go, too: the computer doesn't give
    /// its flows to this app any more.
    fn withdraws(self) -> bool {
        self != Self::NoAnswer
    }
}

/// Whether a refusal says that this app isn't let in, rather than that
/// something about the request is wrong.
fn keeps_out(code: &str) -> bool {
    matches!(
        code,
        "not_permitted"
            | "forbidden"
            | "not_admitted"
            | "permission_denied"
            | "unauthorized"
            | "fed_not_exposed"
            | "operator_attestation_required"
            | "operator_carrier_required"
    ) || code.ends_with("_not_admitted")
}

/// How one overview of a paired computer stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// Its first answer is still to come.
    Reading,
    /// Read over the link the computer is reached by now.
    Current,
    /// It didn't answer. `since` is when what the app holds was last known
    /// to be so, in milliseconds since the Unix epoch on this computer's
    /// clock, and none when nothing was ever read.
    NoAnswer {
        since: Option<i64>,
    },
    NotShared,
    TooOld,
    AppTooOld,
}

/// How the reads of one overview went.
#[derive(Default)]
struct Read {
    trouble: Option<Trouble>,
    /// When the overview held was last known to be so.
    known_at: Option<i64>,
}

/// An Uninstall whose answer was lost: the next overview settles it.
struct Unsettled {
    id: String,
    scope: Scope,
    /// What is said if the flow is still there.
    still_there: String,
}

/// One paired computer's flows, as the app holds them.
#[derive(Default)]
pub struct There {
    pub flows: Flows,
    /// Which store this is. A computer paired again gets a new one, and an
    /// answer meant for the earlier one is dropped.
    pub serial: u64,
    link: Option<u64>,
    reads: HashMap<Scope, Read>,
    unsettled: Option<Unsettled>,
}

impl There {
    pub fn new(serial: u64) -> Self {
        Self {
            serial,
            ..Self::default()
        }
    }

    /// The number of the link the computer is read over now.
    pub fn link(&self) -> Option<u64> {
        self.link
    }

    fn holds(&self, scope: &Scope) -> bool {
        matches!(self.flows.lists.get(scope), Some(Ok(_)))
    }

    pub fn standing(&self, scope: &Scope) -> Standing {
        let read = self.reads.get(scope);
        match read.and_then(|read| read.trouble) {
            Some(Trouble::NotShared) => Standing::NotShared,
            Some(Trouble::TooOld) => Standing::TooOld,
            Some(Trouble::AppTooOld) => Standing::AppTooOld,
            Some(Trouble::NoAnswer) => Standing::NoAnswer {
                since: read
                    .and_then(|read| read.known_at)
                    .filter(|_| self.holds(scope)),
            },
            None if self.link.is_some() && self.flows.is_in_force(scope) => Standing::Current,
            None => Standing::Reading,
        }
    }

    /// Records the link the computer is read over from `now` on, or that
    /// there is none. Says whether that changed anything.
    pub fn over_link(&mut self, link: Option<u64>, now: i64) -> bool {
        if self.link == link {
            return false;
        }
        for (scope, read) in &mut self.reads {
            // An overview its watch kept up to date was right until now.
            if self.flows.watches.get(scope).is_some_and(|w| w.live()) {
                read.known_at = Some(now);
            }
            read.trouble.get_or_insert(Trouble::NoAnswer);
        }
        self.link = link;
        self.flows.over_link(ReadFrom {
            link: link.unwrap_or_default(),
            source: 0,
        });
        true
    }

    /// Records that the computer can't be reached, for the overview of
    /// `scope`. Says whether that changed anything.
    pub fn unreached(&mut self, scope: &Scope) -> bool {
        let read = self.reads.entry(scope.clone()).or_default();
        let news = read.trouble.is_none();
        read.trouble.get_or_insert(Trouble::NoAnswer);
        news
    }

    /// Takes what the watch or a read of `scope`'s overview brought at
    /// `now`; `trouble` says why a read failed. Says whether anything shown
    /// changed, and gives the digest when a read is to start for it.
    pub fn take(
        &mut self,
        scope: &Scope,
        event: super::OverviewEvent,
        trouble: Option<Trouble>,
        now: i64,
    ) -> (bool, Option<String>) {
        let before = self.standing(scope);
        let counts = match &event {
            SnapshotEvent::Read(_) => !self.flows.worthless(scope, false),
            SnapshotEvent::HintRead(..) => !self.flows.worthless(scope, true),
            SnapshotEvent::Notice(..) | SnapshotEvent::Versioned(..) => true,
            _ => false,
        };
        let failed = matches!(
            &event,
            SnapshotEvent::Read(Err(_)) | SnapshotEvent::HintRead(_, _, Err(_))
        );
        let down = matches!(
            &event,
            SnapshotEvent::Down(_) | SnapshotEvent::WatchDown(..)
        );
        let was_live = self.flows.watches.get(scope).is_some_and(|w| w.live());
        let mut changed = self.flows.snapshot_changes(scope, &event);
        let digest = self.flows.apply_event(scope.clone(), event);
        let read = self.reads.entry(scope.clone()).or_default();
        if counts && !failed {
            read.trouble = None;
            read.known_at = Some(now);
        } else if counts {
            let trouble = trouble.unwrap_or(Trouble::NoAnswer);
            read.trouble = Some(trouble);
            if trouble.withdraws() {
                self.flows.lists.remove(scope);
                self.flows.removed.remove(scope);
            }
        } else if down && was_live && read.trouble.is_none() {
            read.known_at = Some(now);
        }
        if counts {
            changed |= self.settle(scope, failed);
        }
        changed |= before != self.standing(scope);
        (changed, digest)
    }

    /// Ends the wait for an Uninstall whose answer was lost, by what the
    /// overview of `scope` says now, or because it couldn't be read.
    fn settle(&mut self, scope: &Scope, failed: bool) -> bool {
        let Some(lost) = self.unsettled.take_if(|lost| lost.scope == *scope) else {
            return false;
        };
        self.flows.uninstalling.take_if(|id| *id == lost.id);
        let listed = |id: &str| {
            matches!(self.flows.lists.get(scope), Some(Ok(overview))
                if overview.flows.iter().any(|flow| flow.id == id && flow.state != "removed"))
        };
        if failed {
            self.flows.failed = Some((lost.id, super::toggle::UNCHECKED.into()));
        } else if listed(&lost.id) {
            self.flows.failed = Some((lost.id, lost.still_there));
        }
        true
    }

    /// Takes how the Uninstall of `id`, pressed in the list of `scope`, went.
    /// `words` puts a refusal into words, and what is said if a lost answer
    /// turns out to have changed nothing.
    pub fn uninstalled(
        &mut self,
        id: &str,
        scope: &Scope,
        changed: Changed,
        words: impl FnOnce(&Changed) -> String,
    ) {
        let said = words(&changed);
        match changed {
            Changed::Done { .. } => {
                self.flows.apply_uninstall(id, Ok(()));
                self.flows.read_again(scope);
            }
            Changed::Unanswered => {
                self.unsettled = Some(Unsettled {
                    id: id.to_owned(),
                    scope: scope.clone(),
                    still_there: said,
                });
                self.flows.read_again(scope);
            }
            Changed::Refused { .. } | Changed::NotSent(_) => {
                self.flows.apply_uninstall(id, Err(said));
            }
        }
    }
}

/// How a change sent to a paired computer went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Changed {
    /// It took it. `changed` is false when the flow stood that way already.
    Done { changed: bool },
    /// Automations there answered no.
    Refused {
        code: String,
        /// Its service was starting or busy, so another press may do.
        busy: bool,
    },
    /// Nothing left this computer.
    NotSent(Trouble),
    /// It may have arrived: only a read says what became of it.
    Unanswered,
}

/// Sends the change `op` of the flow `id` once over `write`, which stays on
/// the link the person pressed for.
async fn change(write: &Write, op: Op, id: &str) -> Changed {
    let params = json!({ "flow_id": id });
    match write.call(op, &params, call_options()).await {
        Ok(bytes) => match body(&bytes) {
            Ok(reply) => Changed::Done {
                changed: reply.get("changed").and_then(serde_json::Value::as_bool) != Some(false),
            },
            Err(error) => {
                log_line!("flows: {} on another computer: {error}", op.name());
                Changed::Unanswered
            }
        },
        Err(CallError::Module(refusal)) => {
            super::super::log_write_refusal("basal", op.name(), &refusal);
            Changed::Refused {
                busy: transient_refusal(refusal.detail.as_ref()),
                code: refusal.code,
            }
        }
        Err(error) => {
            log_line!("flows: {} on another computer: {error}", op.name());
            if maybe_sent(&error) {
                Changed::Unanswered
            } else {
                Changed::NotSent(Trouble::of(&error))
            }
        }
    }
}

/// Uninstalls the flow `id` on the computer `write` goes to.
pub async fn uninstall_there(write: &Write, id: &str) -> Changed {
    change(write, Op::BasalFlowUninstall, id).await
}

/// Pauses or resumes the flow `id` on the computer `write` goes to.
pub async fn toggle_there(write: &Write, action: Toggle, id: &str) -> Changed {
    change(write, action.op(), id).await
}

async fn call(conn: &Conn, op: Op, params: serde_json::Value) -> Result<Vec<u8>, Trouble> {
    conn.call(op, &params, call_options())
        .await
        .map_err(|error| failed(op, &error))
}

fn failed(op: Op, error: &CallError) -> Trouble {
    // A read that goes on failing the same way is logged once.
    let who = format!("flows: {} on another computer", op.name());
    super::super::log_link_detail(&who, error.to_string());
    Trouble::of(error)
}

fn unreadable(error: String) -> Trouble {
    log_line!("flows: another computer: {error}");
    Trouble::NoAnswer
}

/// Reads the list for `scope` from the paired computer behind `conn`.
pub async fn fetch_list_there(
    conn: &Conn,
    scope: &Scope,
) -> Result<(Overview, Vec<String>), Trouble> {
    let bytes = call(conn, Op::BasalFlowOverview, overview_params(scope)).await?;
    overview_reply(&bytes).map_err(unreadable)
}

/// Keeps the refusal for the page's overview, separate from a post-write
/// read that only checks whether a change took effect.
pub async fn fetch_overview_there(
    conn: &Conn,
    scope: &Scope,
) -> Result<(Overview, Vec<String>), OverviewTrouble> {
    let op = Op::BasalFlowOverview;
    let bytes = conn
        .call(op, &overview_params(scope), call_options())
        .await
        .map_err(
            |error| match super::super::DamagedRead::from_call("basal", &error) {
                Some(damage) => OverviewTrouble::Damaged(damage),
                None => OverviewTrouble::Other(failed(op, &error)),
            },
        )?;
    overview_reply(&bytes).map_err(|error| OverviewTrouble::Other(unreadable(error)))
}

pub enum OverviewTrouble {
    Damaged(super::super::DamagedRead),
    Other(Trouble),
}

/// Reads the page of removed flows after `cursor`, or the first, from the
/// paired computer behind `conn`, over the link numbered `link`.
pub async fn fetch_removed_there(
    conn: &Conn,
    link: u64,
    refused: &Refused,
    scope: &Scope,
    cursor: Option<&str>,
) -> Result<(Overview, Vec<String>), Trouble> {
    let op = Op::BasalFlowOverview;
    let answer = removed_page(refused, link, scope, cursor, |params| async move {
        conn.call(op, &params, call_options()).await
    })
    .await;
    let bytes = answer.map_err(|error| failed(op, &error))?;
    overview_reply(&bytes).map_err(unreadable)
}

/// Why a paired computer's flow couldn't be read in full.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unread {
    /// That computer no longer has it.
    Gone,
    Trouble(Trouble),
}

/// Reads the flow `id` in full from the paired computer behind `conn`.
pub async fn fetch_details_there(conn: &Conn, id: &str) -> Result<(Details, Vec<String>), Unread> {
    let op = Op::BasalFlowDetails;
    let bytes = conn
        .call(op, &json!({ "flow_id": id }), call_options())
        .await
        .map_err(|error| match &error {
            CallError::Module(refusal) if refusal.code == "not_found" => Unread::Gone,
            _ => Unread::Trouble(failed(op, &error)),
        })?;
    body(&bytes)
        .and_then(|reply| details(&reply))
        .map_err(|error| Unread::Trouble(unreadable(error)))
}

/// Reads the flow templates of the paired computer behind `conn`, which name
/// the flows made from one there.
pub async fn fetch_templates_there(conn: &Conn) -> Result<Vec<Template>, Trouble> {
    let bytes = call(conn, Op::BasalFlowTemplates, json!({})).await?;
    templates_reply(&bytes).map_err(unreadable)
}

#[cfg(test)]
mod tests;
