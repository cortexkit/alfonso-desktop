use std::cell::RefCell;

use alfonso_core::wire::Op;
use serde_json::json;

use super::{
    Cancelled, Error, Kind, Protection, Rejected, StartRequest, Status, password_rejected, places,
    rejected, wire,
};
use crate::source::agent_dialogs::{Calls, ready};

pub(super) fn start(
    calls: &mut Calls,
    agent: &str,
    request: &str,
    start: StartRequest,
) -> Result<wire::Started, Rejected> {
    match start {
        StartRequest::Protection {
            protection,
            was_uncertain,
        } => {
            let ticket = match &protection {
                Protection::AccountKeys => None,
                Protection::Ticket(ticket) => Some(ticket),
            };
            wire::reply(calls(
                Op::AgentArchive,
                wire::archive_params(agent, request, ticket),
            ))
            .map_err(|error| rejected(error, protection, was_uncertain))
        }
        StartRequest::Password(password) => {
            let calls = RefCell::new(calls);
            ready(wire::start_archive_with_password_using(
                agent,
                request,
                password,
                async |password| {
                    wire::recorded_archive_ticket(password, |op, params| {
                        (calls.borrow_mut())(op, params)
                    })
                },
                async |op, params| (calls.borrow_mut())(op, params),
            ))
            .map_err(password_rejected)
        }
    }
}

pub(super) fn status(calls: &mut Calls, cut: &str) -> Result<Status, Error> {
    wire::reply(calls(Kind::Archive.status_op(), wire::cut_params(cut)))
}

pub(super) fn cancel(calls: &mut Calls, cut: &str, key: &str) -> Result<Cancelled, Error> {
    wire::reply(calls(
        Kind::Archive.cancel_op(),
        wire::cancel_params(cut, key),
    ))
}

pub(super) fn file(calls: &mut Calls, agent: &str) -> Option<String> {
    places::archive_at_reply(
        agent,
        &calls(Op::AgentWhereMany, json!({"agentIds": [agent]})).ok()?,
    )
}

pub(super) fn save(calls: &mut Calls, file: &str) -> Result<Vec<u8>, Error> {
    let calls = RefCell::new(calls);
    ready(wire::save_copy_using(
        file,
        async |op, params| (calls.borrow_mut())(op, params).map_err(|_| super::disconnected()),
        |_, _| {},
    ))
}
