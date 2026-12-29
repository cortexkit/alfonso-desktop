//! Reviewing the loss on a replacement computer is independent of restoring
//! files into a folder. A tick belongs to one opening of one plan, not to the
//! computer's name or even the backup it came from.

use crate::phrases::and_list;

mod report;
pub use report::{Report, Row};

#[derive(Debug, PartialEq, Eq)]
pub struct Review {
    digest: String,
    computer: String,
    removed: Vec<String>,
    agreed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    Incomplete,
    TooManyFonsos,
}

impl Block {
    pub fn words(self) -> &'static str {
        match self {
            Self::Incomplete => {
                "Alfonso can’t show everything this restore would delete. No restore was started."
            }
            Self::TooManyFonsos => {
                "More than 200 Fonsos on this computer would be deleted, too many to show here one by one. Move or delete them first."
            }
        }
    }
}

impl Review {
    /// Above 200 the service sends a count and a digest instead of the full
    /// list. A count cannot replace naming every Fonso that would be deleted.
    pub fn new(
        digest: &str,
        computer: &str,
        total: u64,
        names: Vec<String>,
    ) -> Result<Self, Block> {
        if total > 200 {
            return Err(Block::TooManyFonsos);
        }
        if digest.len() != 64
            || !digest
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            || computer.trim().is_empty()
            || total != names.len() as u64
            || names.iter().any(|name| name.trim().is_empty())
        {
            return Err(Block::Incomplete);
        }
        Ok(Self {
            digest: digest.into(),
            computer: computer.into(),
            removed: names,
            agreed: false,
        })
    }

    pub fn computer(&self) -> &str {
        &self.computer
    }

    pub fn losses(&self) -> Option<String> {
        let names = and_list(&self.removed);
        match self.removed.len() {
            0 => None,
            1 => Some(format!(
                "{names}, the Fonso you made on this computer, will be deleted."
            )),
            _ => Some(format!(
                "These Fonsos on this computer will be deleted: {names}."
            )),
        }
    }

    pub fn agreement(&self) -> String {
        let computer = &self.computer;
        if self.removed.is_empty() {
            format!("I lost {computer}.")
        } else {
            format!(
                "I lost {computer} and agree to delete {}.",
                and_list(&self.removed)
            )
        }
    }

    pub fn plan(&self) -> &str {
        &self.digest
    }

    pub fn agree(&mut self, shown: &str, agreed: bool) {
        if self.digest == shown {
            self.agreed = agreed;
        }
    }

    /// Not permission to start: the service still requires its own check.
    pub fn agreed_plan(&self) -> Option<&str> {
        self.agreed.then_some(&self.digest)
    }
}

/// A stopped download may already have removed the lost computer. A refusal
/// because the destination has spending records doesn't prove what changed.
pub fn account_line(computer: &str, changed: bool, lost_removed: bool) -> Option<String> {
    match (changed, lost_removed) {
        (_, true) => Some(format!("{computer} has already left your account.")),
        (false, false) => Some("Nothing changed.".into()),
        (true, false) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacement_needs_the_names_and_a_new_tick_for_each_plan() {
        let digest = "a".repeat(64);
        let review = |count, names| Review::new(&digest, "Studio", count, names);
        assert_eq!(review(1, vec![]), Err(Block::Incomplete));
        assert_eq!(review(1, vec![" ".into()]), Err(Block::Incomplete));
        assert_eq!(
            review(201, vec!["One".into(); 200]),
            Err(Block::TooManyFonsos)
        );
        assert_eq!(review(0, vec![]).unwrap().agreement(), "I lost Studio.");
        let mut plan = review(2, vec!["Oak".into(), "Ash".into()]).unwrap();
        assert_eq!(
            plan.agreement(),
            "I lost Studio and agree to delete Oak and Ash."
        );
        assert_eq!(plan.agreed_plan(), None);
        plan.agree(&"b".repeat(64), true);
        assert_eq!(plan.agreed_plan(), None);
        plan.agree(&digest, true);
        assert_eq!(plan.agreed_plan(), Some(digest.as_str()));
        plan.agree(&digest, false);
        assert_eq!(plan.agreed_plan(), None);
    }

    #[test]
    fn replacement_never_reports_an_unchanged_account_after_removal() {
        assert_eq!(
            account_line("Lab", false, false).as_deref(),
            Some("Nothing changed.")
        );
        assert_eq!(account_line("Lab", true, false), None);
        for changed in [false, true] {
            assert_eq!(
                account_line("Lab", changed, true).as_deref(),
                Some("Lab has already left your account.")
            );
        }
    }
}
