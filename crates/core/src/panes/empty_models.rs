//! What to say when routing answers with an empty model list.

use crate::wire::head_model::Choices;
use crate::wire::head_model::EmptyReason;

pub const RETRY: std::time::Duration = std::time::Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Open {
    SignIns,
    Routing,
}

impl Open {
    pub fn label(self) -> &'static str {
        match self {
            Self::SignIns => "Open Sign-ins & keys",
            Self::Routing => "Open AI Model Routing",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Notice {
    pub words: String,
    pub open: Option<Open>,
}

pub fn starting(program: &str) -> String {
    format!("{program} is still starting.")
}

/// No answer, a failed read, or a filter that hides all the rows isn't an
/// empty list from routing. Only a successful empty reply gets these words.
pub fn for_list(list: &Choices, harness: &str, computer: Option<&str>) -> Option<Notice> {
    list.models.is_empty().then(|| {
        notice(
            &crate::model::harness_name(harness),
            list.empty_reason.unwrap_or(EmptyReason::NoLoginFits),
            computer,
        )
    })
}

/// `computer` names the paired computer that supplied the list. Only a list
/// from this computer can be fixed in this app's settings.
pub fn notice(program: &str, reason: EmptyReason, computer: Option<&str>) -> Notice {
    use EmptyReason::*;
    let (words, open) = match (reason, computer) {
        (ListPending, _) => (
            format!("{} Its models show in a minute or two.", starting(program)),
            None,
        ),
        (NoLoginFits, None) => (
            format!("No sign-in or key here works with {program}. Add one, or sign in again."),
            Some(Open::SignIns),
        ),
        (NoLoginFits, Some(computer)) => (
            format!(
                "No sign-in or key on {computer} works with {program}. Add one there, or sign in again."
            ),
            None,
        ),
        (SwitchedOff, None) => (
            format!("Your model settings leave no model for {program}."),
            Some(Open::Routing),
        ),
        (SwitchedOff, Some(computer)) => (
            format!(
                "The model settings on {computer} leave no model for {program}. Change them there."
            ),
            None,
        ),
    };
    Notice { words, open }
}

#[cfg(test)]
pub(super) fn examples() -> [(Choices, Option<Open>); 4] {
    [
        (Some(EmptyReason::ListPending), None),
        (Some(EmptyReason::NoLoginFits), Some(Open::SignIns)),
        (Some(EmptyReason::SwitchedOff), Some(Open::Routing)),
        (None, Some(Open::SignIns)),
    ]
    .map(|(empty_reason, open)| {
        (
            Choices {
                catalog_version: "41".into(),
                runner_module: "example-picker".into(),
                models: Vec::new(),
                empty_reason,
            },
            open,
        )
    })
}

#[cfg(test)]
#[test]
fn empty_model_words_distinguish_the_reason_and_the_computer() {
    use EmptyReason::*;
    for (reason, local, paired) in [
        (
            ListPending,
            "Pi is still starting. Its models show in a minute or two.",
            "Pi is still starting. Its models show in a minute or two.",
        ),
        (
            NoLoginFits,
            "No sign-in or key here works with Pi. Add one, or sign in again.",
            "No sign-in or key on Birch works with Pi. Add one there, or sign in again.",
        ),
        (
            SwitchedOff,
            "Your model settings leave no model for Pi.",
            "The model settings on Birch leave no model for Pi. Change them there.",
        ),
    ] {
        assert_eq!(notice("Pi", reason, None).words, local);
        let there = notice("Pi", reason, Some("Birch"));
        assert_eq!(there.words, paired);
        assert_eq!(there.open, None);
    }
}
