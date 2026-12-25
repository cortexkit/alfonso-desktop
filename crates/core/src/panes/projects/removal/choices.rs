//! The two Chat Views checkboxes shown under the chats the person picked
//! for removal on one computer. Chat Views counts the tool records and
//! delivery records of exactly those chats, so the choices exist only once
//! its count for the current pick has arrived.

use std::{fmt, sync::Arc};

use super::{delivery, number};
use crate::wire::projects::removal::{
    review::GroupId,
    selection::{
        Problem, Selection,
        records::{Display, Review},
    },
};

pub const NONE_SELECTED: &str = "Select chats to see their tool records and delivery records.";

#[derive(Debug, PartialEq)]
pub enum ChatChoices {
    /// No quick session or worker chat is checked on this computer.
    NoneSelected { hint: &'static str },
    /// Chats are checked, but Chat Views hasn't counted their records yet.
    Checking { chats: usize },
    Reviewed {
        heading: String,
        display: Option<Choice>,
        delivery: Option<Choice>,
        /// Messages still waiting to send are never a choice: removing the
        /// project leaves them in the outbox.
        notice: Option<String>,
    },
}

/// A press passes `review` and `id` back to `Selection::set_record`, which
/// refuses it once the chat pick has changed since the counts were drawn.
pub struct Choice {
    pub label: String,
    pub checked: bool,
    pub id: GroupId,
    pub review: Arc<Review>,
}

// Two choices are the same only when drawn from the same record review.
impl PartialEq for Choice {
    fn eq(&self, other: &Self) -> bool {
        self.label == other.label
            && self.checked == other.checked
            && self.id == other.id
            && Arc::ptr_eq(&self.review, &other.review)
    }
}

// The review holds the service's digest, which is not for logs.
impl fmt::Debug for Choice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Choice")
            .field("label", &self.label)
            .field("checked", &self.checked)
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// Only this computer's checked quick sessions and worker chats count:
/// checking Magic Context's chat summaries selects no chat. The selection
/// checks expiry first, even when nothing is checked.
pub fn chat_choices(
    selection: &Selection,
    issuer: &str,
    now_ms: u64,
) -> Result<ChatChoices, Problem> {
    let chats = selection.selected_chat_count(issuer, now_ms)?;
    if chats == 0 {
        return Ok(ChatChoices::NoneSelected {
            hint: NONE_SELECTED,
        });
    }
    // Changing the checked chats drops the record review, so one present
    // here always counts the chats checked now.
    let Some(review) = selection.record_review(issuer) else {
        return Ok(ChatChoices::Checking { chats });
    };
    let choice = |id: GroupId, label: String| Choice {
        label,
        checked: selection.checked(issuer, id),
        id,
        review: review.clone(),
    };
    let display = (review.count(GroupId::Display).is_some_and(|n| n != 0))
        .then(|| choice(GroupId::Display, display_label(&review.display)));
    let sends = delivery(&review.sends);
    Ok(ChatChoices::Reviewed {
        heading: if chats == 1 {
            "For the selected chat".to_owned()
        } else {
            format!("For the {chats} selected chats")
        },
        display,
        delivery: sends
            .checkbox
            .map(|label| choice(GroupId::SendRecords, label)),
        notice: sends.notice,
    })
}

/// Names only the kinds present, in a fixed order, as an English list.
fn display_label(display: &Display) -> String {
    let parts = [
        (display.cards, "tool card", "tool cards"),
        (display.outputs, "saved output", "saved outputs"),
        (display.notices, "notice", "notices"),
    ];
    let mut present = parts.iter().filter(|(n, ..)| *n != 0).peekable();
    let mut label = String::new();
    while let Some(&(n, one, many)) = present.next() {
        if !label.is_empty() {
            label.push_str(if present.peek().is_some() {
                ", "
            } else {
                " and "
            });
        }
        label.push_str(&number(n, one, many));
    }
    label
}

#[cfg(test)]
mod tests;
