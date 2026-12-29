//! What the page says about a login that another of the person's computers
//! keeps, and about a change made there from here. Every sentence names that
//! computer, and none calls it "this computer". The rules are in
//! [`State`](super::state::State), in `state/at_home.rs`.

use crate::vault_view::{confirmation_check_words, confirmation_words};
use crate::wire::vault_cards::ConfirmationRefusal;

/// What became of the last press on a copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    Changed,
    /// The answer was lost, and the login hasn't been read since.
    Unknown,
    NotSent,
    /// The login wasn't as the press had it any more.
    Look {
        removing: bool,
    },
    NotPaired,
    /// The person wasn't asked, or didn't confirm. `message` is the other
    /// vault's own sentence for it.
    Check {
        refusal: ConfirmationRefusal,
        message: Option<String>,
        removing: bool,
    },
    /// Sync is off there, or hasn't started, with that vault's sentence.
    Sync(Option<String>),
    Refused,
}

pub mod words {
    use super::*;

    pub const TRY_AGAIN: &str = "Try again";

    /// The computer inside a sentence.
    fn there(computer: Option<&str>) -> &str {
        computer.unwrap_or("the computer that keeps it")
    }

    /// The computer at the start of a sentence.
    fn there_first(computer: Option<&str>) -> &str {
        computer.unwrap_or("The computer that keeps it")
    }

    pub fn sign_in_again(computer: Option<&str>) -> String {
        format!("Sign in again on {}.", there(computer))
    }

    pub fn away(computer: Option<&str>) -> String {
        format!("{} isn’t connected right now.", there_first(computer))
    }

    pub fn no_answer(computer: Option<&str>) -> String {
        format!("{} didn’t answer.", there_first(computer))
    }

    pub const SIGN_OUT: &str = "This signs you out on all your computers.";

    /// The question before a login is removed where it is kept. `who` tells
    /// it from another sign-in to the same service.
    pub fn remove(name: &str, who: Option<&str>, computer: Option<&str>) -> String {
        let there = there(computer);
        match who {
            Some(who) => format!("Remove {name}, {who}, from {there} and all your computers?"),
            None => format!("Remove {name} from {there} and all your computers?"),
        }
    }

    /// What removing it does, for a key (`key`) or a sign-in.
    pub fn remove_note(key: bool, computer: Option<&str>) -> String {
        let there = there(computer);
        if key {
            format!("This deletes the key from the vault on {there}.")
        } else {
            format!("This deletes the sign-in from the vault on {there}.")
        }
    }

    pub fn said(said: &Said, computer: Option<&str>) -> String {
        let (there, first) = (there(computer), there_first(computer));
        match said {
            Said::Changed => format!("Changed on {there}."),
            Said::Unknown => "It isn’t known whether it worked.".into(),
            Said::NotSent => format!("Couldn’t reach {there}. Nothing was sent."),
            Said::Look { .. } => {
                format!("It changed on {there} meanwhile. Look at it once more, then press again.")
            }
            Said::NotPaired => format!("This app isn’t paired with {there} any more."),
            // Here "this computer" is right: the question stands on this one.
            Said::Check {
                message: Some(message),
                ..
            } => message.clone(),
            Said::Check {
                refusal,
                removing: true,
                ..
            } => confirmation_words(refusal, true, computer),
            Said::Check { refusal, .. } => confirmation_check_words(refusal).unwrap_or_default(),
            // The vault means its own computer.
            Said::Sync(Some(message)) => message
                .replace("this computer", there)
                .replace("This computer", first),
            Said::Sync(None) => {
                format!("{first} hasn’t started to sync yet. Try again in a moment.")
            }
            Said::Refused => format!("{first} refused it."),
        }
    }
}
