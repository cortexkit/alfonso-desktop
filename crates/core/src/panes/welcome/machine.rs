//! The choice comes from the current status, not from how many modules
//! started. Some modules can run before the computer has signed in again.

use crate::stack::machine::{Choice, State, Status};

pub mod run;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Choose(Choice),
    SignIn,
    ReviewUpdates,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Page {
    pub title: &'static str,
    pub reason: &'static str,
    pub button: Option<(&'static str, Action)>,
    pub note: Option<&'static str>,
}

const SIGN_IN: &str = "You’ll need to sign in again on this computer.";

/// Only an explicit vault update refusal for this saved choice calls for
/// an update. Failure to open the keys can have several other causes.
pub fn page(status: &Status, vault_needs_update: bool) -> Option<Page> {
    let choose = |label| {
        status
            .choice()
            .map(|choice| (label, Action::Choose(choice)))
    };
    Some(match status.state() {
        State::Running | State::Notifying => return None,
        State::Copied => Page {
            title: "CortexKit was copied here",
            reason: "Your Fonsos are paused here. If you moved to this computer, it can take the old one’s place. Stop using CortexKit on the old computer before you continue.",
            button: choose("Replace the old computer…"),
            note: Some("To keep using the old computer, close Alfonso here."),
        },
        State::Replaced { same_key } => Page {
            title: "This computer was replaced",
            reason: if same_key {
                "Your Fonsos are paused here. Before switching back, stop using CortexKit on the other computer. Otherwise both computers could run the same Fonsos."
            } else {
                "Your Fonsos are paused here. Switching back won’t stop them on the other computer. First stop CortexKit on that computer and remove it from your account."
            },
            button: None,
            note: same_key.then_some(SIGN_IN),
        },
        State::OpeningVault if vault_needs_update => Page {
            title: "Update CortexKit to continue",
            reason: "This computer needs a newer Credential Vault to open your saved keys. Your choice is saved. Your Fonsos are still paused here.",
            button: Some(("Review updates…", Action::ReviewUpdates)),
            note: Some("After the update, come back to finish switching computers."),
        },
        State::OpeningVault => Page {
            title: "Finish switching computers",
            reason: "You chose to use this computer. CortexKit still needs to open your saved keys before your Fonsos can run here.",
            button: choose("Continue…"),
            note: Some("You may need your recovery key."),
        },
        State::NeedsSignIn => Page {
            title: "Sign in to finish switching computers",
            reason: "Your Fonsos are still paused here. Sign in to the same account to use this computer again.",
            button: status.can_sign_in().then_some(("Sign in…", Action::SignIn)),
            note: Some("Closing Alfonso keeps your choice."),
        },
        State::Unknown => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn a_replacement_with_its_own_key_requires_removal_not_another_sign_in() {
        let mut data: Value =
            serde_json::from_str(fixture!("ck-machine-v1/status-replaced.json")).unwrap();
        for same in [true, false] {
            data["replaced"]["same_key"] = json!(same);
            let status = Status::read(&serde_json::to_vec(&data).unwrap()).unwrap();
            let shown = page(&status, false).unwrap();
            assert_eq!(shown.note == Some(SIGN_IN), same);
            assert_eq!(shown.reason.contains("remove it from your account"), !same);
            assert_eq!(shown.button, None);
        }
    }

    #[test]
    fn a_saved_choice_never_repeats_the_switch_while_waiting_for_sign_in() {
        let waiting =
            Status::read(fixture_bytes!("ck-machine-v1/status-needs-sign-in.json")).unwrap();
        assert_eq!(
            page(&waiting, false).unwrap().button,
            Some(("Sign in…", Action::SignIn))
        );
        let notifying = Status::read(fixture_bytes!("ck-machine-v1/status-counts.json")).unwrap();
        assert_eq!(page(&notifying, false), None);
    }
}
