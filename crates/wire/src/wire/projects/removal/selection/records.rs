//! `chats.removal_preview` supplies one review per computer with selected chats. Counts
//! and the two checkboxes expire together when the selected chats change.

use std::sync::Arc;

use serde::Deserialize;
use serde_json::json;

use super::{GroupId, Op, Problem, Request, SelectedChats, Selection, review};
use crate::wire::projects::removal::status::Object;

pub(super) const GROUPS: [GroupId; 2] = [GroupId::Display, GroupId::SendRecords];

pub struct Query {
    chats: SelectedChats,
    project: Arc<str>,
    started_ms: u64,
}

impl Query {
    pub fn computer(&self) -> &str {
        self.chats.computer()
    }

    pub fn request(&self) -> Request {
        let chats: Vec<_> = self
            .chats
            .rows()
            .iter()
            .map(|chat| {
                json!({
                    "runner":chat.runner, "harness":chat.harness, "sessionId":chat.session_id
                })
            })
            .collect();
        Request::new(
            Op::OccipitalRemovalPreview,
            json!({"projectId":&*self.project,"chats":chats}),
        )
    }
}

/// A row press carries this exact review, not just the group and computer.
pub struct Review {
    computer: String,
    pub(super) digest: String,
    pub(super) expires_at_ms: u64,
    pub display: Display,
    pub sends: Sends,
}

impl Review {
    pub fn computer(&self) -> &str {
        &self.computer
    }

    pub fn count(&self, group: GroupId) -> Option<u64> {
        match group {
            GroupId::Display => self.display.total(),
            // A message still being resent is not a delivery record.
            GroupId::SendRecords => Some(self.sends.records),
            _ => None,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    result: Object<Reply>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Reply {
    project_id: String,
    computer: String,
    review_digest: String,
    groups: (Object<Display>, Object<Sends>),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Display {
    group: String,
    pub chats: u64,
    pub cards: u64,
    pub outputs: u64,
    pub output_bytes: u64,
    pub notices: u64,
}

impl Display {
    fn total(&self) -> Option<u64> {
        self.cards
            .checked_add(self.outputs)?
            .checked_add(self.notices)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sends {
    group: String,
    pub chats: u64,
    pub held: u64,
    pub records: u64,
}

impl Selection {
    pub(super) fn clear_records(&mut self, computer: &str) {
        self.records.remove(computer);
        for id in GROUPS {
            self.selected.remove(&(computer.to_owned(), id));
        }
    }

    /// Begin a fresh read. Even a second request for the same chats can
    /// return a different set of records, so retire the first request now.
    pub fn begin_records(&mut self, computer: &str, now_ms: u64) -> Result<Option<Query>, Problem> {
        self.check_time(now_ms)?;
        if let Some(pick) = self.chat_picks.get_mut(computer) {
            *pick = Arc::new(());
            self.clear_records(computer);
        }
        Ok(self.selected_chats(computer, now_ms)?.map(|chats| Query {
            chats,
            project: self.project.clone(),
            started_ms: now_ms,
        }))
    }

    pub fn accept_records(
        &mut self,
        query: Query,
        bytes: &[u8],
        now_ms: u64,
    ) -> Result<(), Problem> {
        self.check_time(now_ms)?;
        if !query.chats.current(self, now_ms) {
            return Err(Problem::DifferentOpening);
        }
        // The service keeps the review for seven days. Count from the
        // request, not the reply, so a slow answer cannot extend that time.
        let expires_at_ms = query
            .started_ms
            .checked_add(7 * 86_400_000)
            .ok_or(Problem::Expired)?;
        if now_ms < query.started_ms || now_ms >= expires_at_ms {
            return Err(Problem::Expired);
        }
        let Object(Envelope {
            result: Object(reply),
        }) = serde_json::from_slice(bytes)
            .map_err(|_| Problem::Unreadable(review::Error::Unreadable))?;
        if reply.computer != query.computer() {
            return Err(Problem::Unreadable(review::Error::WrongComputer));
        }
        let (Object(display), Object(sends)) = reply.groups;
        let valid_count = |chats: u64, total: Option<u64>| {
            chats <= query.chats.rows().len() as u64
                && total.is_some_and(|n| n >= chats && (n == 0) == (chats == 0))
        };
        if reply.project_id != *self.project
            || reply.review_digest.len() != 64
            || !reply
                .review_digest
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
            || display.group != GroupId::Display.as_str()
            || sends.group != GroupId::SendRecords.as_str()
            || !valid_count(display.chats, display.total())
            || (display.outputs == 0 && display.output_bytes != 0)
            || !valid_count(sends.chats, sends.records.checked_add(sends.held))
        {
            return Err(Problem::Unreadable(review::Error::Invalid));
        }
        self.records.insert(
            reply.computer.clone(),
            Arc::new(Review {
                computer: reply.computer,
                digest: reply.review_digest,
                expires_at_ms,
                display,
                sends,
            }),
        );
        Ok(())
    }

    pub fn record_review(&self, computer: &str) -> Option<&Arc<Review>> {
        self.records.get(computer)
    }

    pub fn set_record(
        &mut self,
        shown: &Arc<Review>,
        id: GroupId,
        checked: bool,
        now_ms: u64,
    ) -> Result<(), Problem> {
        self.check_time(now_ms)?;
        if !self
            .record_review(shown.computer())
            .is_some_and(|current| Arc::ptr_eq(current, shown))
        {
            return Err(Problem::DifferentOpening);
        }
        if shown.count(id).ok_or(Problem::UnknownGroup)? == 0 {
            return Err(Problem::NoItems);
        }
        let key = (shown.computer.clone(), id);
        if checked {
            self.selected.insert(key);
        } else {
            self.selected.remove(&key);
        }
        Ok(())
    }
}
