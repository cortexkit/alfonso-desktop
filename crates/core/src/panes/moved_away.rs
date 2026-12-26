//! What the app says of a Fonso that lives on another computer while its chat
//! can't be read there from here: in the chat, in place of its message box,
//! and in the panes about its session that have nothing to show.

use crate::magic_context::panes::{OTHER_COMPUTER, not_connected};

// Keep it out of the shipped app until its wording and layout are approved.
const OFFERED: bool = false;

/// Whether the app shows it. `sample` says the window draws the sample, whose
/// pictures show what isn't offered yet.
pub fn offered(sample: bool) -> bool {
    #[cfg(any(test, feature = "test-support"))]
    if OFF.get() {
        return false;
    }
    OFFERED || sample || cfg!(any(test, feature = "test-support"))
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Has this test see what the shipped app shows while [`OFFERED`] is off.
#[cfg(any(test, feature = "test-support"))]
pub fn off_in_this_test() {
    OFF.set(true);
}

pub const OPEN_COMPUTERS: &str = "Open Computers";

/// Why the chat can't be read there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// The app itself isn't connected to that computer, whether or not this
    /// computer is.
    NotLinked,
    /// The app is connected to it, and it is off or out of reach; with when it
    /// was last heard from, as its row on Computers says it.
    Off { heard: Option<String> },
}

/// Where a Fonso went whose chat can't be read from here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MovedAway {
    /// What the computer is called on every page; none where nothing names it.
    pub computer: Option<String>,
    /// Its row on Computers, by the id Connected Devices has for it.
    pub row: Option<String>,
    pub why: Why,
}

impl MovedAway {
    /// "meadow lives on Birch now."
    pub fn title(&self, fonso: &str) -> String {
        let computer = self.computer.as_deref().unwrap_or("another computer");
        format!("{fonso} lives on {computer} now.")
    }

    /// The quieter line under it: what to do, or why it has to wait.
    pub fn line(&self) -> String {
        match &self.why {
            Why::NotLinked => format!(
                "Connect Alfonso to {} to go on with this chat here.",
                self.computer.as_deref().unwrap_or("that computer")
            ),
            Why::Off { heard } => {
                let words = not_connected(self.computer.as_deref().unwrap_or(OTHER_COMPUTER));
                match heard {
                    Some(heard) => format!("{words} {heard}."),
                    None => words,
                }
            }
        }
    }

    /// Whether the person can do something about it on Computers.
    pub fn offers_computers(&self) -> bool {
        self.why == Why::NotLinked
    }

    /// What a pane says that has nothing of the Fonso's session to show.
    pub fn in_a_pane(&self) -> String {
        format!(
            "On {}",
            self.computer.as_deref().unwrap_or("another computer")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn away(computer: Option<&str>, why: Why) -> MovedAway {
        MovedAway {
            computer: computer.map(str::to_owned),
            row: None,
            why,
        }
    }

    #[test]
    fn the_notice_names_the_computer_and_says_what_to_do() {
        let birch = away(Some("Birch"), Why::NotLinked);
        assert_eq!(birch.title("meadow"), "meadow lives on Birch now.");
        assert_eq!(
            birch.line(),
            "Connect Alfonso to Birch to go on with this chat here."
        );
        assert!(birch.offers_computers());
        assert_eq!(birch.in_a_pane(), "On Birch");
    }

    #[test]
    fn a_computer_that_is_off_offers_nothing_to_press() {
        let off = away(Some("Birch"), Why::Off { heard: None });
        assert_eq!(off.line(), "Birch isn’t connected right now.");
        assert!(!off.offers_computers());
        let heard = Some("Last heard from 14:20".to_owned());
        assert_eq!(
            away(Some("Birch"), Why::Off { heard }).line(),
            "Birch isn’t connected right now. Last heard from 14:20."
        );
    }

    #[test]
    fn a_computer_nothing_names_reads_as_a_sentence_too() {
        let unnamed = away(None, Why::NotLinked);
        assert_eq!(
            unnamed.title("meadow"),
            "meadow lives on another computer now."
        );
        assert_eq!(
            unnamed.line(),
            "Connect Alfonso to that computer to go on with this chat here."
        );
        assert_eq!(unnamed.in_a_pane(), "On another computer");
        assert_eq!(
            away(None, Why::Off { heard: None }).line(),
            "The other computer isn’t connected right now."
        );
    }
}
