//! What the message box and the list of models say of a chat whose model can't
//! be used: the key or sign-in it ran on was removed, or the model itself is
//! gone. Only what is known is said; every doubt leaves the model as it shows
//! otherwise.

use crate::sign_ins::last_entry::Left;
use crate::wire::head_model::{Choices, EmptyReason, Selection};
use crate::wire::transcript::ModelEnd;

/// Why the model a chat is set to can't be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gone {
    /// The vault has nothing left it could run on, or its runner says so.
    NotSignedIn,
    /// Its runner says that the model isn't there any more.
    Retired,
    /// It can't be chosen now, and the app doesn't know why.
    Unlisted,
}

impl Gone {
    /// What stands first in the list of models, and is the hover text and the
    /// spoken name of the model under the message box.
    pub fn sentence(self) -> &'static str {
        match self {
            Self::NotSignedIn => "No key or sign-in is left for this model. Choose another one.",
            Self::Retired => "This model isn\u{2019}t available any more. Choose another one.",
            Self::Unlisted => "This model can\u{2019}t be used right now. Choose another one.",
        }
    }
}

/// Follows the model's name under the message box while it can't be used.
pub const CANT_BE_USED: &str = "can\u{2019}t be used";

/// The list of models a chat's runner offers, as last read over this
/// connection.
#[derive(Clone, Copy)]
pub struct Listed<'a> {
    pub choices: &'a Choices,
    /// It was asked for after the end that [`Seen::end`] tells of.
    pub since_end: bool,
}

/// What the app knows of the model a chat is set to.
#[derive(Clone, Copy)]
pub struct Seen<'a> {
    pub listed: Option<Listed<'a>>,
    /// What the vault of the chat's computer holds for the model's provider;
    /// none while its list isn't held.
    pub vault: Option<Left>,
    /// How the last message or run on exactly this model ended, where its
    /// runner named the model as the reason.
    pub end: Option<ModelEnd>,
}

/// Why `model` can't be used, where that is known.
pub fn gone(model: &Selection, seen: Seen<'_>) -> Option<Gone> {
    // An end alone can be an old message's: without the list nobody knows
    // whether the model has come back since.
    let listed = seen.listed?;
    let said = seen.end.and_then(|end| match (end, seen.vault) {
        (ModelEnd::NotSignedIn, Some(Left::Working | Left::Unsure)) => None,
        (ModelEnd::NotSignedIn, _) => Some(Gone::NotSignedIn),
        (ModelEnd::Unknown, _) => Some(Gone::Retired),
    });
    if !listed.since_end && said.is_some() {
        return said;
    }
    let choices = listed.choices;
    if choices.empty_reason == Some(EmptyReason::ListPending) {
        return None;
    }
    let mut same_provider = choices
        .models
        .iter()
        .filter(|choice| choice.provider == model.provider)
        .peekable();
    if same_provider.peek().is_some() {
        // The provider still serves models, so this one is out for a reason
        // of its own, which only its runner can tell.
        let is_there = same_provider.any(|choice| choice.model == model.model);
        return said.filter(|said| !is_there && *said == Gone::Retired);
    }
    match seen.vault {
        Some(Left::None) => Some(Gone::NotSignedIn),
        Some(Left::Working | Left::Unsure) => said,
        // An empty list without a reason may only mean a runner that routing
        // doesn't know.
        None if choices.models.is_empty() && choices.empty_reason.is_none() => said,
        None => Some(said.unwrap_or(Gone::Unlisted)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::head_model::Choice;

    fn choices(models: &[(&str, &str)], empty: Option<EmptyReason>) -> Choices {
        Choices {
            catalog_version: "41".into(),
            runner_module: "broca".into(),
            models: models
                .iter()
                .map(|(provider, model)| Choice {
                    provider: (*provider).into(),
                    model: (*model).into(),
                    variants: Vec::new(),
                    default_variant: None,
                    service_tiers: vec!["standard".into()],
                    pin_only: false,
                    billing: Default::default(),
                })
                .collect(),
            empty_reason: empty,
        }
    }

    fn says(list: Option<&Choices>, vault: Option<Left>) -> Option<Gone> {
        gone(
            &Selection::plain("deepseek", "deepseek-v4"),
            Seen {
                listed: list.map(|choices| Listed {
                    choices,
                    since_end: true,
                }),
                vault,
                end: None,
            },
        )
    }

    #[test]
    fn a_model_is_gone_only_where_that_is_known() {
        let without = choices(&[("openai", "gpt")], None);
        // The vault's list tells why, and one that still has an entry leaves
        // it open.
        assert_eq!(
            says(Some(&without), Some(Left::None)),
            Some(Gone::NotSignedIn)
        );
        assert_eq!(says(Some(&without), None), Some(Gone::Unlisted));
        assert_eq!(says(Some(&without), Some(Left::Working)), None);
        assert_eq!(says(Some(&without), Some(Left::Unsure)), None);

        let with = choices(&[("deepseek", "deepseek-v4")], None);
        assert_eq!(says(Some(&with), Some(Left::None)), None, "it is offered");
        let other = choices(&[("deepseek", "deepseek-v3")], None);
        assert_eq!(says(Some(&other), None), None, "its provider has others");
        assert_eq!(says(Some(&other), Some(Left::None)), None);

        assert_eq!(says(None, Some(Left::None)), None, "the list isn't read");
        let withheld = || Some(EmptyReason::KeysWithheld(vec!["llm-gateway".into()]));
        for (reason, vault, said) in [
            (Some(EmptyReason::ListPending), Some(Left::None), None),
            (
                Some(EmptyReason::NoLoginFits),
                Some(Left::None),
                Some(Gone::NotSignedIn),
            ),
            (Some(EmptyReason::NoLoginFits), None, Some(Gone::Unlisted)),
            (withheld(), None, Some(Gone::Unlisted)),
            (withheld(), Some(Left::Working), None),
            (withheld(), Some(Left::None), Some(Gone::NotSignedIn)),
            (Some(EmptyReason::SwitchedOff), None, Some(Gone::Unlisted)),
            (Some(EmptyReason::SwitchedOff), Some(Left::Working), None),
            (None, None, None),
        ] {
            let list = choices(&[], reason);
            assert_eq!(says(Some(&list), vault), said, "{:?}", list.empty_reason);
        }
    }

    #[test]
    fn what_the_runner_said_holds_until_a_newer_list_has_the_model() {
        let with = choices(&[("deepseek", "deepseek-v4")], None);
        let without = choices(&[("openai", "gpt")], None);
        let other = choices(&[("deepseek", "deepseek-v3")], None);
        let model = Selection::plain("deepseek", "deepseek-v4");
        let says = |choices, since_end, vault, end| {
            gone(
                &model,
                Seen {
                    listed: Some(Listed { choices, since_end }),
                    vault,
                    end: Some(end),
                },
            )
        };
        use ModelEnd::{NotSignedIn, Unknown};
        assert_eq!(
            says(&with, false, None, NotSignedIn),
            Some(Gone::NotSignedIn)
        );
        assert_eq!(says(&with, false, None, Unknown), Some(Gone::Retired));
        assert_eq!(says(&with, true, None, NotSignedIn), None);
        assert_eq!(says(&with, true, None, Unknown), None);
        assert_eq!(says(&other, true, None, Unknown), Some(Gone::Retired));
        assert_eq!(
            says(&without, true, None, NotSignedIn),
            Some(Gone::NotSignedIn)
        );
        // A key that was added since makes it unsure again.
        assert_eq!(says(&with, false, Some(Left::Working), NotSignedIn), None);
        // Without the list the end may be an old message's.
        let end = Seen {
            listed: None,
            vault: None,
            end: Some(NotSignedIn),
        };
        assert_eq!(gone(&model, end), None);
    }

    #[test]
    fn the_words_say_no_more_than_is_known() {
        for (gone, words) in [
            (
                Gone::NotSignedIn,
                "No key or sign-in is left for this model. Choose another one.",
            ),
            (
                Gone::Retired,
                "This model isn\u{2019}t available any more. Choose another one.",
            ),
            (
                Gone::Unlisted,
                "This model can\u{2019}t be used right now. Choose another one.",
            ),
        ] {
            assert_eq!(gone.sentence(), words);
        }
    }
}
