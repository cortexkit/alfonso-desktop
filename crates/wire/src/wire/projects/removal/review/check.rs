//! The rules a review must keep to before the app shows it. Each one refuses
//! a reply that could otherwise read as less to delete than the service meant.

use std::collections::BTreeSet;

use super::{
    Chat, Counts, Error, Facts, Group, GroupId, Held, Object, Owner, Review, Scope, SharedView,
    Sharing, raw,
};

pub(super) fn review(owner: Owner, reply: raw::Reply, expected: &str) -> Result<Review, Error> {
    let facts = match (owner, reply.held, reply.sharing.as_deref()) {
        (Owner::AgentCoordination, Some(Object(held)), None) => Facts::AgentCoordination(Held {
            quick_sessions: held.quick_sessions,
            worker_chats: held.worker_chats,
        }),
        (Owner::MagicContext, None, Some(sharing)) => Facts::MagicContext {
            sharing: match sharing {
                "on" => Sharing::On,
                "off" => Sharing::Off,
                _ => return Err(Error::Invalid),
            },
        },
        _ => return Err(Error::WrongOwner),
    };
    // The computer is an opaque name compared exactly; a blank one names no
    // computer at all.
    if reply.computer.trim().is_empty() || reply.computer != expected {
        return Err(Error::WrongComputer);
    }
    if !lower_hex(&reply.review_id, 32)
        || !lower_hex(&reply.review_digest, 64)
        || reply.expires_at_ms <= reply.created_at_ms
    {
        return Err(Error::Invalid);
    }
    let sharing = match facts {
        Facts::MagicContext { sharing } => Some(sharing),
        Facts::AgentCoordination(_) => None,
    };
    let groups = reply
        .groups
        .into_iter()
        .map(|Object(raw)| group(owner, sharing, raw))
        .collect::<Result<Vec<_>, _>>()?;

    let mut ids = BTreeSet::new();
    let mut identities = BTreeSet::new();
    for group in &groups {
        if !ids.insert(group.id) {
            return Err(Error::Invalid);
        }
        for chat in &group.chats {
            // Agent Coordination tells chats apart by runner as well; Magic
            // Context records one summary per harness and session whatever
            // the runner, so a second runner there is still the same chat.
            let runner = match owner {
                Owner::ChatViews => return Err(Error::WrongOwner),
                Owner::AgentCoordination => chat.runner.as_deref(),
                Owner::MagicContext => None,
            };
            if !identities.insert((runner, &chat.harness, &chat.session_id)) {
                return Err(Error::Invalid);
            }
        }
    }
    // With sharing on, both shared groups are always listed, even when empty,
    // so a missing one means the reply is incomplete. With sharing off there
    // is nothing shared to delete.
    if let Some(sharing) = sharing {
        let on = sharing == Sharing::On;
        if [GroupId::MemoriesShared, GroupId::AnswersShared]
            .iter()
            .any(|shared| ids.contains(shared) != on)
        {
            return Err(Error::Invalid);
        }
    }

    Ok(Review {
        computer: reply.computer,
        review_id: reply.review_id,
        review_digest: reply.review_digest,
        created_at_ms: reply.created_at_ms,
        expires_at_ms: reply.expires_at_ms,
        facts,
        groups,
    })
}

fn group(owner: Owner, sharing: Option<Sharing>, raw: raw::Group) -> Result<Group, Error> {
    use GroupId::*;

    let id = GroupId::parse(&raw.group)
        .filter(|id| id.owner() == owner)
        .ok_or(Error::Invalid)?;
    let scope = match raw.scope.as_str() {
        "all_computers" => Scope::Shared,
        "this_computer" => Scope::Local,
        _ => return Err(Error::Invalid),
    };
    if scope != id.scope() || raw.label.trim().is_empty() {
        return Err(Error::Invalid);
    }

    let Object(mut reported) = raw.counts;
    let counts = {
        let c = &mut reported;
        let unsynced = |n: Option<u64>| waiting(scope, sharing, n);
        match id {
            Display | SendRecords => return Err(Error::WrongOwner),
            QuickSessions | WorkerChats => Counts::Chats {
                chats: need(&mut c.chats)?,
            },
            MemoriesShared | MemoriesLocal => Counts::Memories {
                memories: need(&mut c.memories)?,
                observations: need(&mut c.observations)?,
                not_synced: unsynced(c.not_synced.take())?,
            },
            AnswersShared | AnswersLocal => Counts::Answers {
                answers: need(&mut c.answers)?,
                not_synced: unsynced(c.not_synced.take())?,
            },
            Chats => Counts::ChatSummaries {
                chats: need(&mut c.chats)?,
                notes_in_chats: need(&mut c.notes_in_chats)?,
                summaries: need(&mut c.summaries)?,
            },
            Notes => Counts::Notes {
                notes: need(&mut c.notes)?,
            },
            Records => Counts::Records {
                answer_candidates: need(&mut c.answer_candidates)?,
                docs_proposals: need(&mut c.docs_proposals)?,
                indexed_commits: need(&mut c.indexed_commits)?,
                keeper_rows: need(&mut c.keeper_rows)?,
                task_runs: need(&mut c.task_runs)?,
            },
        }
    };
    // A count that belongs to another kind of group means the reply was not
    // built for this group.
    if reported.leftover() || (scope == Scope::Local && empty_local_group(counts)) {
        return Err(Error::Invalid);
    }

    let shared_view = match (raw.shared_view, counts) {
        (
            Some(Object(view)),
            Counts::Memories {
                memories: items, ..
            }
            | Counts::Answers { answers: items, .. },
        ) if scope == Scope::Shared => {
            if view.count != items || !lower_hex(&view.ids_digest, 64) {
                return Err(Error::Invalid);
            }
            Some(SharedView {
                count: view.count,
                ids_digest: view.ids_digest,
                synced_through: view.synced_through,
            })
        }
        (None, _) if scope == Scope::Local => None,
        _ => return Err(Error::Invalid),
    };

    let listed = match counts {
        Counts::Chats { chats } | Counts::ChatSummaries { chats, .. } => Some(chats),
        _ => None,
    };
    let chats = match (raw.chats, listed) {
        (Some(list), Some(count)) => {
            let chats = list
                .into_iter()
                .map(|Object(c)| chat(owner, c))
                .collect::<Result<Vec<_>, _>>()?;
            if chats.len() as u64 != count {
                return Err(Error::Invalid);
            }
            chats
        }
        (None, None) => Vec::new(),
        _ => return Err(Error::Invalid),
    };

    Ok(Group {
        id,
        label: raw.label,
        scope,
        counts,
        shared_view,
        chats,
    })
}

/// Local groups are omitted when empty. Unsynced items are reported even
/// though they won't be deleted, so this is not a test of what can be removed.
/// Check each count separately to avoid overflowing a total.
fn empty_local_group(counts: Counts) -> bool {
    match counts {
        Counts::Chats { chats } | Counts::ChatSummaries { chats, .. } => chats == 0,
        Counts::Memories {
            memories,
            observations,
            not_synced,
        } => memories == 0 && observations == 0 && not_synced.is_none(),
        Counts::Answers {
            answers,
            not_synced,
        } => answers == 0 && not_synced.is_none(),
        Counts::Notes { notes } => notes == 0,
        Counts::Records {
            answer_candidates,
            docs_proposals,
            indexed_commits,
            keeper_rows,
            task_runs,
        } => [
            answer_candidates,
            docs_proposals,
            indexed_commits,
            keeper_rows,
            task_runs,
        ]
        .iter()
        .all(|&count| count == 0),
    }
}

fn need(count: &mut Option<u64>) -> Result<u64, Error> {
    count.take().ok_or(Error::Invalid)
}

/// Memories and answers not yet sent to the other computers. A shared group
/// always says how many, zero included. A local group says so only while
/// sharing is off and some are waiting.
fn waiting(
    scope: Scope,
    sharing: Option<Sharing>,
    count: Option<u64>,
) -> Result<Option<u64>, Error> {
    let valid = match (scope, count) {
        (Scope::Shared, Some(_)) | (Scope::Local, None) => true,
        (Scope::Local, Some(n)) => n > 0 && sharing == Some(Sharing::Off),
        (Scope::Shared, None) => false,
    };
    valid.then_some(count).ok_or(Error::Invalid)
}

fn chat(owner: Owner, raw: raw::Chat) -> Result<Chat, Error> {
    let blank = |s: &str| s.trim().is_empty();
    if blank(&raw.harness)
        || blank(&raw.session_id)
        || raw.runner.as_deref().is_some_and(blank)
        || (owner == Owner::AgentCoordination && raw.runner.is_none())
    {
        return Err(Error::Invalid);
    }
    Ok(Chat {
        runner: raw.runner,
        harness: raw.harness,
        session_id: raw.session_id,
    })
}

fn lower_hex(text: &str, len: usize) -> bool {
    text.len() == len
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
