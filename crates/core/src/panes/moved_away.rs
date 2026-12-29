//! What the app says of a Fonso that lives on another computer while its chat
//! can't be read there from here: in the chat, in place of its message box,
//! and in the panes about its session that have nothing to show.

use crate::magic_context::panes::{OTHER_COMPUTER, not_connected};

/// What a message says that waited for the Fonso's turn to end when the app
/// last read the chat. Whether it still does, nobody here can tell.
pub const WAS_QUEUED: &str = "Queued when Alfonso last read this chat";

/// Why the chat can't be read there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// The Fonso lives elsewhere, but the service hasn't confirmed which
    /// computer holds it. Pairing again need not resolve that claim.
    Unconfirmed,
    /// The app itself isn't connected to that computer, whether or not this
    /// computer is.
    NotLinked,
    /// The app is connected to it, and it is off or out of reach; with when it
    /// was last heard from, as its row on Computers says it.
    Off {
        heard: Option<String>,
    },
    PairingEnded,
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
            Why::Unconfirmed => {
                "Alfonso can’t open this chat until CortexKit confirms which computer holds it."
                    .into()
            }
            Why::NotLinked => format!(
                "Connect Alfonso to {} to go on with this chat.",
                self.computer.as_deref().unwrap_or("that computer")
            ),
            Why::Off { heard } => {
                let words = not_connected(self.computer.as_deref().unwrap_or(OTHER_COMPUTER));
                match heard {
                    Some(heard) => format!("{words} {heard}."),
                    None => words,
                }
            }
            Why::PairingEnded => super::computers::pairing_ended(
                self.computer.as_deref().unwrap_or("The other computer"),
            ),
        }
    }

    /// What the button beside them says, which leads to that computer's row on
    /// Computers.
    pub fn button(&self) -> String {
        if self.why == Why::PairingEnded {
            return super::computers::PAIR_AGAIN.into();
        }
        format!(
            "Connect to {}…",
            self.computer.as_deref().unwrap_or("that computer")
        )
    }

    /// What a message says that the person sent to the Fonso on that computer
    /// and that never got there. The app sends it by itself once it reaches
    /// the computer again.
    pub fn message_waits(&self) -> String {
        match (&self.why, self.computer.as_deref()) {
            (Why::Unconfirmed, _) => "Waiting for the chat’s location".into(),
            (Why::NotLinked | Why::PairingEnded, computer) => format!(
                "Waits until Alfonso is connected to {}",
                computer.unwrap_or("that computer")
            ),
            (Why::Off { .. }, Some(computer)) => format!("Waits until {computer} is connected"),
            (Why::Off { .. }, None) => "Waits until the other computer is connected".into(),
        }
    }

    /// Whether the person can do something about it on Computers.
    pub fn offers_computers(&self) -> bool {
        matches!(self.why, Why::NotLinked | Why::PairingEnded)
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
            "Connect Alfonso to Birch to go on with this chat."
        );
        assert!(birch.offers_computers());
        assert_eq!(birch.button(), "Connect to Birch…");
        assert_eq!(
            birch.message_waits(),
            "Waits until Alfonso is connected to Birch"
        );
        assert_eq!(birch.in_a_pane(), "On Birch");
    }

    /// Its message waits for the same thing, and the button says what to do.
    #[test]
    fn an_ended_pairing_offers_to_pair_again() {
        let ended = away(Some("Birch"), Why::PairingEnded);
        assert_eq!(ended.button(), "Pair again…");
        assert!(ended.offers_computers());
        assert_eq!(
            ended.message_waits(),
            "Waits until Alfonso is connected to Birch"
        );
    }

    #[test]
    fn a_computer_that_is_off_offers_nothing_to_press() {
        let off = away(Some("Birch"), Why::Off { heard: None });
        assert_eq!(off.line(), "Birch isn’t connected right now.");
        assert_eq!(off.message_waits(), "Waits until Birch is connected");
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
            "Connect Alfonso to that computer to go on with this chat."
        );
        assert_eq!(unnamed.button(), "Connect to that computer…");
        assert_eq!(unnamed.in_a_pane(), "On another computer");
        assert_eq!(
            away(None, Why::Off { heard: None }).line(),
            "The other computer isn’t connected right now."
        );
    }
}
