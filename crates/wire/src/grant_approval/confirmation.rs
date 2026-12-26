use crate::{
    permission_words::Permission, signable::Signable, wire::vault_cards::flow_review::FlowKeyReview,
};

/// Checked facts for the one confirmation that precedes signing, for the
/// whole card, however many records it carries. Display labels identify the
/// list to the person; they do not authorize any computer.
#[derive(PartialEq, Eq)]
pub struct ConfirmationFacts {
    title: String,
    /// What the question covers, as "6 permissions" or "2 keys, 1 connection".
    covers: String,
    automation: bool,
    row_count: usize,
    computers: Vec<String>,
    /// The record names every computer of the person's, not `computers`.
    every_computer: bool,
    signed_things: usize,
}

/// The computers a confirmation names: a fixed set, either named in the
/// confirmation or shown as a count with the full list still available in
/// the review, or every one the person has.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ConfirmationTargets<'a> {
    Names(&'a [String]),
    Count(usize),
    Every,
}

impl ConfirmationFacts {
    /// None when the confirmation can't show the card's whole question and
    /// every computer it names.
    pub(super) fn permission(permission: &Permission<'_>) -> Option<Self> {
        let computers = permission.computers();
        if !(1..=64).contains(&computers.len())
            || permission.rows.is_empty()
            || !fits(permission.title, 200)
        {
            return None;
        }
        let computers = computers
            .map(|name| fits(&name, 64).then(|| name.into_owned()))
            .collect::<Option<_>>()?;
        let row_count = permission.rows.len();
        let facts = Self {
            title: permission.title.to_owned(),
            covers: counted(row_count, "permission"),
            automation: false,
            row_count,
            computers,
            every_computer: false,
            signed_things: permission.review().records().len(),
        };
        // The system limit applies to the whole summary, not just its title.
        fits(&facts.summary(), 200).then_some(facts)
    }

    /// The question of an automation's card, whose name is the ID in what is
    /// signed, never the card's title.
    pub(super) fn automation(review: &Signable, automation: &FlowKeyReview) -> Option<Self> {
        let (keys, connections) = automation.counts();
        let covers: Vec<_> = [(keys, "key"), (connections, "connection")]
            .into_iter()
            .filter(|(count, _)| *count > 0)
            .map(|(count, noun)| counted(count, noun))
            .collect();
        let facts = Self {
            title: format!("Approve the automation {}?", automation.flow.flow_id),
            covers: covers.join(", "),
            automation: true,
            row_count: keys + connections,
            computers: Vec::new(),
            every_computer: false,
            signed_things: review.signed_things(),
        };
        fits(&facts.summary(), 200).then_some(facts)
    }

    /// The question the Permissions page's dialog asks as `title`, for
    /// `computers`, or for every one the person has when none is given. The
    /// title says all of it, so the summary counts nothing. A computer's name
    /// too long for the question is cut: the dialog has it whole. None when
    /// the question can't be put at all.
    pub(crate) fn page(
        title: &str,
        row_count: usize,
        computers: Option<Vec<String>>,
        signed_things: usize,
    ) -> Option<Self> {
        let every_computer = computers.is_none();
        let computers: Vec<String> = computers
            .unwrap_or_default()
            .into_iter()
            .map(|name| match name.char_indices().nth(64) {
                Some(_) => name.chars().take(63).chain(['\u{2026}']).collect(),
                None => name,
            })
            .collect();
        let named = every_computer
            || (1..=64).contains(&computers.len()) && computers.iter().all(|name| fits(name, 64));
        (named && fits(title, 200)).then(|| Self {
            title: title.to_owned(),
            covers: String::new(),
            automation: false,
            row_count,
            computers,
            every_computer,
            signed_things,
        })
    }

    /// Whether the question is an automation's. It then concerns the one
    /// computer that filed the card.
    pub fn is_automation(&self) -> bool {
        self.automation
    }

    /// The checked title, not the requester's prompt.
    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn row_count(&self) -> usize {
        self.row_count
    }

    /// How many things the card's one signature covers.
    pub fn signed_things(&self) -> usize {
        self.signed_things
    }

    /// Use the same question and number of permissions as the review. The
    /// number of computers is separate and may be different.
    pub fn summary(&self) -> String {
        if self.covers.is_empty() {
            return self.title.clone();
        }
        format!("{} ({})", self.title(), self.covers)
    }

    /// All projected labels, in order, even when confirmation uses a count.
    pub fn computers(&self) -> &[String] {
        &self.computers
    }

    pub fn targets(&self) -> ConfirmationTargets<'_> {
        match self.computers.len() {
            _ if self.every_computer => ConfirmationTargets::Every,
            1..=6 => ConfirmationTargets::Names(&self.computers),
            count => ConfirmationTargets::Count(count),
        }
    }
}

/// "1 key", "2 keys".
fn counted(count: usize, noun: &str) -> String {
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {noun}{plural}")
}

fn fits(text: &str, max: usize) -> bool {
    !text.is_empty() && text.chars().count() <= max && !text.chars().any(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::fits;

    #[test]
    fn confirmation_text_counts_scalars_and_rejects_empty_or_control_text() {
        assert!(fits(&"é".repeat(200), 200));
        assert!(!fits(&"é".repeat(201), 200));
        assert!(!fits("", 200));
        assert!(!fits("Approval\nrequest", 200));
        assert!(!fits("Computer\0", 64));
    }
}
