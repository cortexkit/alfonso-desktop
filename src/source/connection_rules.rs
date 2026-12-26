//! The calls of the dialog for one of Service Connections' connections
//! (`alfonso_core::wire::connection_rules`): its settings and rules, its
//! history a page at a time, what the person would sign for a rule that
//! counts on all of their computers, and the three writes, each sent once at a
//! press the input gate let through and never again by itself. What each
//! call came to waits here for the window whose dialog sent it
//! (`crate::dialog::connection_rules::poll`).

use std::sync::Arc;

use alfonso_core::permission_sign::publish::Publication;
use alfonso_core::permission_sign::rules::{self as signed, Wanted};
use alfonso_core::wire::connection_rules::{
    self as wire, Added, Effect, Listed, NewRule, NotTaken, Page, Refusal,
};
use alfonso_core::wire::{Op, Request, call};
use serde_json::Value;
use subc_client_rs::{CallError, SubcConsumer};

use crate::shown::Shown;
use crate::state::App;

/// What one call came to, for the dialog of `connection`.
pub(crate) enum Event {
    /// The settings and rules.
    Listed(String, Result<Listed, String>),
    /// A page of the history: the newest (`true`), or an older one.
    Page(String, bool, Result<Page, String>),
    /// The setting numbered `id` of `action`.
    Set {
        connection: String,
        action: String,
        id: u64,
        answer: Result<(), Refusal>,
    },
    /// The rule numbered `id`.
    Added {
        connection: String,
        id: u64,
        answer: Result<Added, Refusal>,
    },
    /// What would be signed for the form's rule, by the question numbered
    /// `number`.
    Prepared {
        connection: String,
        number: u64,
        answer: signed::Answer,
    },
    /// The rule numbered `id`, sent with what the person `signed` for it.
    SignedAdded {
        wanted: Box<Wanted>,
        id: u64,
        signed: Arc<Publication>,
        answer: Result<Added, NotTaken>,
    },
    /// The removal numbered `id` of `rule`.
    Revoked {
        connection: String,
        rule: String,
        id: u64,
        answer: Result<(), Refusal>,
    },
}

impl Event {
    /// The connection whose dialog the answer is for.
    pub(crate) fn connection(&self) -> &str {
        match self {
            Self::Listed(connection, _) | Self::Page(connection, _, _) => connection,
            Self::SignedAdded { wanted, .. } => &wanted.connection,
            Self::Set { connection, .. }
            | Self::Prepared { connection, .. }
            | Self::Added { connection, .. }
            | Self::Revoked { connection, .. } => connection,
        }
    }
}

/// The answers on their way to a dialog, shared by every window.
#[derive(Default)]
pub(crate) struct Held {
    /// The number of the last write, so an answer finds the write it
    /// answers.
    pub(crate) writes: u64,
    events: Vec<Event>,
    /// Stands in for Service Connections in a test, answering each request,
    /// or leaving it unanswered with `None`.
    #[cfg(test)]
    pub(crate) calls: Option<Calls>,
}

#[cfg(test)]
pub(crate) type Calls = Arc<dyn Fn(&Request) -> Option<Result<Vec<u8>, CallError>> + Send + Sync>;

fn consumer(s: &App) -> Option<Arc<SubcConsumer>> {
    s.live
        .as_ref()
        .and_then(|live| live.consumer.get().cloned())
}

/// Runs `request` on the app's runtime, or answers it at once in a test,
/// and hands what it came to, as `answer` makes it, to the windows' next
/// poll. False when it can't go: there is no link.
fn send<F>(s: &mut App, request: Request, op: Op, answer: F) -> bool
where
    F: FnOnce(Result<Vec<u8>, CallError>) -> Event + Send + 'static,
{
    #[cfg(test)]
    if let Some(call) = Shown::peek(&s.data.connection_rules).calls.clone() {
        if let Some(reply) = call(&request) {
            let event = answer(reply);
            Shown::quiet(&mut s.data.connection_rules)
                .events
                .push(event);
            s.wake_for_poll();
        }
        return true;
    }
    let (Some(consumer), Some(live)) = (consumer(s), s.live.as_ref()) else {
        return false;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let (target, identity, body) = request;
        let reply = call(&consumer, target, identity, body, wire::options(op)).await;
        let event = answer(reply);
        out.change(move |data| Shown::quiet(&mut data.connection_rules).events.push(event));
    });
    true
}

/// Reads `connection`'s settings and rules.
pub(crate) fn read_policies(s: &mut App, connection: &str) -> bool {
    let named = connection.to_owned();
    send(
        s,
        wire::policies(connection),
        Op::ConnectionPoliciesList,
        move |reply| Event::Listed(named, wire::policies_reply(reply)),
    )
}

/// Reads the page of `connection`'s history `cursor` names, or the newest.
pub(crate) fn read_page(s: &mut App, connection: &str, cursor: Option<Value>) -> bool {
    let named = connection.to_owned();
    let newest = cursor.is_none();
    send(
        s,
        wire::audit(connection, cursor.as_ref()),
        Op::ConnectionAuditList,
        move |reply| Event::Page(named, newest, wire::audit_reply(reply)),
    )
}

/// Takes the number of the next write.
pub(crate) fn next_write(s: &mut App) -> u64 {
    let held = Shown::quiet(&mut s.data.connection_rules);
    held.writes += 1;
    held.writes
}

/// Sends `action`'s setting as the write numbered `id`. The caller has let
/// the person's press through the input gate.
pub(crate) fn send_setting(
    s: &mut App,
    connection: &str,
    action: &str,
    effect: Effect,
    id: u64,
) -> bool {
    let (named, action_named) = (connection.to_owned(), action.to_owned());
    send(
        s,
        wire::set_policy(connection, action, effect),
        Op::ConnectionPolicySet,
        move |reply| Event::Set {
            connection: named,
            action: action_named,
            id,
            answer: wire::set_reply(reply),
        },
    )
}

/// Sends the rule `rule` as the write numbered `id`, after a press the gate
/// let through.
pub(crate) fn send_rule(s: &mut App, connection: &str, rule: &NewRule, id: u64) -> bool {
    let named = connection.to_owned();
    send(
        s,
        wire::add_rule(connection, rule),
        Op::ConnectionRuleAdd,
        move |reply| Event::Added {
            connection: named,
            id,
            answer: wire::add_reply(reply),
        },
    )
}

/// Asks what the person would sign for `wanted`, as the question numbered
/// `number`. What comes back counts only over the connection it went over.
pub(crate) fn prepare_rule(s: &mut App, wanted: Wanted, number: u64) -> bool {
    let live = consumer(s).map(|consumer| consumer.current_epoch());
    let Some(epoch) = live.or(s.data.page_epoch()) else {
        return false;
    };
    let named = wanted.connection.clone();
    send(
        s,
        wire::prepare_rule(&wanted.connection, &wanted.rule),
        Op::ConnectionRulePrepare,
        move |reply| Event::Prepared {
            connection: named,
            number,
            answer: signed::read(&wanted, epoch, reply.as_deref()),
        },
    )
}

/// Sends the rule of `wanted` with what the person `signed` for it as the
/// write numbered `id`, after a press the gate let through. Without a link
/// the answer is there at once: none came.
pub(crate) fn send_signed_rule(s: &mut App, wanted: Wanted, signed: Arc<Publication>, id: u64) {
    let [container] = signed.containers() else {
        return;
    };
    let request = wire::add_signed_rule(&wanted.connection, &wanted.rule, container);
    let event = {
        let (wanted, signed) = (Box::new(wanted), Arc::clone(&signed));
        move |answer| Event::SignedAdded {
            wanted,
            id,
            signed,
            answer,
        }
    };
    let unsent = event.clone();
    let sent = send(s, request, Op::ConnectionRuleAdd, move |reply| {
        event(wire::signed_add_reply(reply))
    });
    if !sent {
        put_back(s, vec![unsent(Err(NotTaken::Unanswered))]);
        s.wake_for_poll();
    }
}

/// Removes the rule `rule` as the write numbered `id`, after a press the
/// gate let through.
pub(crate) fn send_revoke(s: &mut App, connection: &str, rule: &str, id: u64) -> bool {
    let (named, rule_named) = (connection.to_owned(), rule.to_owned());
    send(
        s,
        wire::revoke(rule),
        Op::ConnectionRuleRevoke,
        move |reply| Event::Revoked {
            connection: named,
            rule: rule_named,
            id,
            answer: wire::revoke_reply(reply),
        },
    )
}

/// Takes the answers that arrived, leaving none behind. Looked at first:
/// taking an empty list is still a write.
pub(crate) fn take(s: &mut App) -> Vec<Event> {
    if Shown::peek(&s.data.connection_rules).events.is_empty() {
        return Vec::new();
    }
    std::mem::take(&mut Shown::quiet(&mut s.data.connection_rules).events)
}

/// Puts back the answers another window's dialog waits for.
pub(crate) fn put_back(s: &mut App, events: Vec<Event>) {
    if !events.is_empty() {
        Shown::quiet(&mut s.data.connection_rules)
            .events
            .extend(events);
    }
}
