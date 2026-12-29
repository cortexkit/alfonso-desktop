//! What to say when routing answers with an empty model list.

use super::keys_withheld;
use crate::wire::head_model::{Choices, EmptyReason};

pub const RETRY: std::time::Duration = std::time::Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Open {
    SignIns,
    Routing,
}

impl Open {
    pub const fn label(self) -> &'static str {
        match self {
            Self::SignIns => "Open Sign-ins & keys",
            Self::Routing => "Open AI Model Routing",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Notice {
    /// Why there is no model.
    pub words: String,
    /// What the person can do about it. A button beside the words says the
    /// same, so only a place without one needs it ([`Self::in_full`]).
    pub advice: Option<&'static str>,
    pub open: Option<Open>,
    /// The groups of keys the vault of this computer keeps from routing, for
    /// the button that asks to allow them ([`keys_withheld`]).
    pub withheld: Vec<String>,
}

impl Notice {
    /// One that says `words` and leads nowhere. It also stands in for
    /// routing's reason where the program itself isn't there, since nothing
    /// routing names would help then.
    pub fn said(words: String) -> Self {
        Self {
            words,
            advice: None,
            open: None,
            withheld: Vec::new(),
        }
    }

    /// All of it, for a place that shows no button.
    pub fn in_full(&self) -> String {
        match self.advice {
            Some(advice) => format!("{} {advice}", self.words),
            None => self.words.clone(),
        }
    }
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
            list.empty_reason
                .clone()
                .unwrap_or(EmptyReason::NoLoginFits),
            computer,
        )
    })
}

/// `computer` names the paired computer that supplied the list. Only a list
/// from this computer can be fixed in this app's settings.
pub fn notice(program: &str, reason: EmptyReason, computer: Option<&str>) -> Notice {
    use EmptyReason::*;
    let advice = match (&reason, computer) {
        (NoLoginFits, None) => Some("Add one, or sign in again."),
        _ => None,
    };
    let (words, open) = match (reason, computer) {
        (KeysWithheld(groups), None) => {
            return Notice {
                words: keys_withheld::here(&groups),
                advice: None,
                open: None,
                withheld: groups,
            };
        }
        (KeysWithheld(groups), Some(computer)) => (keys_withheld::there(&groups, computer), None),
        (ListPending, computer) => (
            format!("{} Its models show in a few minutes.", starting(program)),
            computer.is_none().then_some(Open::SignIns),
        ),
        (NoLoginFits, None) => (
            format!("No sign-in or key here works with {program}."),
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
    Notice {
        words,
        advice,
        open,
        withheld: Vec::new(),
    }
}

#[cfg(test)]
pub(super) fn examples() -> [(Choices, Option<Open>); 5] {
    [
        (Some(EmptyReason::ListPending), Some(Open::SignIns)),
        (Some(EmptyReason::NoLoginFits), Some(Open::SignIns)),
        (Some(EmptyReason::SwitchedOff), Some(Open::Routing)),
        (None, Some(Open::SignIns)),
        (
            Some(EmptyReason::KeysWithheld(vec!["llm-gateway".into()])),
            None,
        ),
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
            "Pi is still starting. Its models show in a few minutes.",
            "Pi is still starting. Its models show in a few minutes.",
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
        (
            KeysWithheld(vec!["llm-gateway".into()]),
            "AI Model Routing isn’t allowed to see your company gateway keys, so it can’t offer their models.",
            "AI Model Routing on Birch isn’t allowed to see your company gateway keys. Allow it there.",
        ),
    ] {
        let here = notice("Pi", reason.clone(), None);
        assert_eq!(here.in_full(), local);
        // Only the vault of this computer can be asked from here.
        let withheld = matches!(reason, KeysWithheld(_));
        assert_eq!(here.withheld.is_empty(), !withheld);
        let there = notice("Pi", reason, Some("Birch"));
        assert_eq!(there.in_full(), paired);
        assert_eq!(there.open, None);
        assert!(there.withheld.is_empty());
    }
    // Beside the button that opens the sign-ins, the sentence doesn't tell
    // the person to open them.
    let beside = notice("Pi", NoLoginFits, None);
    assert_eq!(beside.words, "No sign-in or key here works with Pi.");
    assert_eq!(beside.open, Some(Open::SignIns));
}
