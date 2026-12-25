//! The review reply as the services send it, before any rule is checked.
//! Every struct refuses unknown members, and serde's derived decoder refuses
//! a member given twice. Members a service may leave out are read with
//! `omitted_or`, so an explicit null is refused rather than read as absent.

use serde::Deserialize;

use super::Object;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Envelope {
    pub(super) result: Object<Reply>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Reply {
    pub(super) computer: String,
    pub(super) review_id: String,
    pub(super) review_digest: String,
    pub(super) created_at_ms: u64,
    pub(super) expires_at_ms: u64,
    pub(super) groups: Vec<Object<Group>>,
    /// Only Agent Coordination sends this member.
    #[serde(default, deserialize_with = "crate::wire::projects::omitted_or")]
    pub(super) held: Option<Object<Held>>,
    /// Only Magic Context sends this member.
    #[serde(default, deserialize_with = "crate::wire::projects::omitted_or")]
    pub(super) sharing: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Held {
    pub(super) quick_sessions: u64,
    pub(super) worker_chats: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Group {
    pub(super) group: String,
    pub(super) label: String,
    pub(super) scope: String,
    pub(super) counts: Object<Counts>,
    /// Only shared groups send this member, because only items deleted on
    /// every computer need this computer's view of them compared.
    #[serde(default, deserialize_with = "crate::wire::projects::omitted_or")]
    pub(super) shared_view: Option<Object<SharedView>>,
    /// Only groups about chats send this member: Agent Coordination's two
    /// groups and Magic Context's chats group. Other groups hold no chats.
    #[serde(default, deserialize_with = "crate::wire::projects::omitted_or")]
    pub(super) chats: Option<Vec<Object<Chat>>>,
}

/// Every count any group may report. Which of them a group must, may or must
/// not report depends on the group and is checked afterwards.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Counts {
    #[serde(default, deserialize_with = "crate::wire::projects::omitted_or")]
    pub(super) chats: Option<u64>,
    #[serde(default, deserialize_with = "crate::wire::projects::omitted_or")]
    pub(super) memories: Option<u64>,
    #[serde(default, deserialize_with = "crate::wire::projects::omitted_or")]
    pub(super) observations: Option<u64>,
    #[serde(default, deserialize_with = "crate::wire::projects::omitted_or")]
    pub(super) not_synced: Option<u64>,
    #[serde(default, deserialize_with = "crate::wire::projects::omitted_or")]
    pub(super) answers: Option<u64>,
    #[serde(default, deserialize_with = "crate::wire::projects::omitted_or")]
    pub(super) notes_in_chats: Option<u64>,
    #[serde(default, deserialize_with = "crate::wire::projects::omitted_or")]
    pub(super) summaries: Option<u64>,
    #[serde(default, deserialize_with = "crate::wire::projects::omitted_or")]
    pub(super) notes: Option<u64>,
    #[serde(default, deserialize_with = "crate::wire::projects::omitted_or")]
    pub(super) answer_candidates: Option<u64>,
    #[serde(default, deserialize_with = "crate::wire::projects::omitted_or")]
    pub(super) docs_proposals: Option<u64>,
    #[serde(default, deserialize_with = "crate::wire::projects::omitted_or")]
    pub(super) indexed_commits: Option<u64>,
    #[serde(default, deserialize_with = "crate::wire::projects::omitted_or")]
    pub(super) keeper_rows: Option<u64>,
    #[serde(default, deserialize_with = "crate::wire::projects::omitted_or")]
    pub(super) task_runs: Option<u64>,
}

impl Counts {
    /// Whether any count is still unclaimed after a group took its own.
    pub(super) fn leftover(&self) -> bool {
        [
            self.chats,
            self.memories,
            self.observations,
            self.not_synced,
            self.answers,
            self.notes_in_chats,
            self.summaries,
            self.notes,
            self.answer_candidates,
            self.docs_proposals,
            self.indexed_commits,
            self.keeper_rows,
            self.task_runs,
        ]
        .iter()
        .any(Option::is_some)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SharedView {
    pub(super) count: u64,
    pub(super) ids_digest: String,
    pub(super) synced_through: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Chat {
    pub(super) harness: String,
    /// Magic Context leaves this out for chats recorded before runners were
    /// tracked.
    #[serde(default, deserialize_with = "crate::wire::projects::omitted_or")]
    pub(super) runner: Option<String>,
    pub(super) session_id: String,
}
