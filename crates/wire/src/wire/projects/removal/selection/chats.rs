//! Chat Views needs the chats selected on one computer, not every chat
//! mentioned in the review. In particular, selecting summaries does not
//! select the chats they describe.

use std::sync::Arc;

use super::{Owner, Problem, Selection, review::Chat};

/// Identity for the record counts and both record choices. A change and
/// reversal can restore the same list, but must not restore either choice.
pub struct SelectedChats {
    computer: String,
    pick: Arc<()>,
    rows: Vec<Chat>,
}

impl SelectedChats {
    pub fn computer(&self) -> &str {
        &self.computer
    }

    pub fn rows(&self) -> &[Chat] {
        &self.rows
    }

    /// Check when counts arrive and again when applying a choice drawn
    /// from them. A new review of the same project has its own picks.
    pub fn current(&self, selection: &Selection, now_ms: u64) -> bool {
        selection.check_time(now_ms).is_ok()
            && selection
                .chat_picks
                .get(&self.computer)
                .is_some_and(|pick| Arc::ptr_eq(pick, &self.pick))
    }
}

impl Selection {
    /// The count shown beside the record choices must describe the very
    /// same chats as the request, without copying their ids on every draw.
    pub fn selected_chat_count(&self, computer: &str, now_ms: u64) -> Result<usize, Problem> {
        self.picked_chats(computer, now_ms).map(|(count, _)| count)
    }

    fn picked_chats<'a>(
        &'a self,
        computer: &'a str,
        now_ms: u64,
    ) -> Result<(usize, impl Iterator<Item = &'a Chat>), Problem> {
        self.check_time(now_ms)?;
        let review = self
            .reviews
            .iter()
            .find(|r| r.computer() == computer && r.owner() == Owner::AgentCoordination)
            .ok_or(Problem::InvalidRoster)?;
        let groups = review
            .groups()
            .iter()
            .filter(move |g| self.checked(computer, g.id));
        let count = groups.clone().map(|g| g.chats.len()).sum::<usize>();
        if count > 1_000 {
            return Err(Problem::TooLarge);
        }
        Ok((count, groups.flat_map(|g| &g.chats)))
    }

    /// No selected chats means no read and no Chat Views entry on this
    /// computer. Never split the list: the registry accepts only one review
    /// digest per service, scope and computer.
    pub fn selected_chats(
        &self,
        computer: &str,
        now_ms: u64,
    ) -> Result<Option<SelectedChats>, Problem> {
        let (count, chosen) = self.picked_chats(computer, now_ms)?;
        let Some(pick) = self.chat_picks.get(computer) else {
            return Ok(None);
        };
        let mut rows = Vec::with_capacity(count);
        rows.extend(chosen.cloned());
        Ok((!rows.is_empty()).then(|| SelectedChats {
            computer: computer.to_owned(),
            pick: pick.clone(),
            rows,
        }))
    }
}
