//! `chats.removal_status` reports both groups, even an unchecked one. Only checked
//! groups get result rows. The route of the read identifies the computer;
//! the reply repeats the receipt id, not the computer id.

use serde::Deserialize;

use super::{Error, Outcome, Report, Row, records, status::Object};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecordTotals {
    pub none_removed: bool,
    pub deleted: u64,
    pub already_gone: u64,
    pub changed: u64,
    pub kept: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    result: Object<Reply>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Reply {
    removal_id: String,
    state: String,
    groups: Vec<Object<Group>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Group {
    group: String,
    state: String,
    selected: bool,
    deleted: u64,
    already_gone: u64,
    changed: u64,
    kept: u64,
}

pub(super) fn decode(
    bytes: &[u8],
    removal: &str,
    selected: &[&Row],
    review: &records::Review,
) -> Result<Vec<Report>, Error> {
    let Object(Envelope {
        result: Object(reply),
    }) = serde_json::from_slice(bytes).map_err(|_| Error::Unreadable)?;
    if reply.removal_id != removal {
        return Err(Error::Unreadable);
    }
    match reply.state.as_str() {
        "no_receipt" if reply.groups.is_empty() => {
            return Ok(vec![Report::NoReceipt; selected.len()]);
        }
        "review_expired" if reply.groups.is_empty() => {
            return Ok(vec![Report::Outcome(Outcome::Expired); selected.len()]);
        }
        "waiting" | "done" if reply.groups.len() == records::GROUPS.len() => {}
        _ => return Err(Error::Unreadable),
    }
    let mut reports = Vec::new();
    let mut waiting = false;
    for (id, Object(group)) in records::GROUPS.into_iter().zip(reply.groups) {
        let row = selected.iter().find(|row| row.group == id);
        if group.group != id.as_str() || group.selected != row.is_some() {
            return Err(Error::DifferentGroups);
        }
        let total = group
            .deleted
            .checked_add(group.already_gone)
            .and_then(|n| n.checked_add(group.changed))
            .and_then(|n| n.checked_add(group.kept))
            .ok_or(Error::DifferentTotals)?;
        // The service saves display first. A read between the two commits
        // can already show its final counts while send records still wait.
        if group.state == "waiting" {
            if total != 0 {
                return Err(Error::DifferentTotals);
            }
            waiting = true;
            if group.selected {
                reports.push(Report::Outcome(Outcome::Pending));
            }
            continue;
        }
        if waiting
            || !matches!(group.state.as_str(), "done" | "none_removed")
            || (group.state == "none_removed" && (group.deleted != 0 || group.changed != 0))
            || Some(total) != review.count(id)
        {
            return Err(Error::DifferentTotals);
        }
        if !group.selected {
            if group.state != "none_removed" {
                return Err(Error::DifferentGroups);
            }
            continue;
        }
        reports.push(Report::Records(RecordTotals {
            none_removed: group.state == "none_removed",
            deleted: group.deleted,
            already_gone: group.already_gone,
            changed: group.changed,
            kept: group.kept,
        }));
    }
    if waiting != (reply.state == "waiting") {
        return Err(Error::DifferentGroups);
    }
    Ok(reports)
}
