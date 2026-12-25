//! Opening Alfonso from Alfonso Setup, the program downloaded first: on the
//! last page of a setup that placed or repaired it, and on the page of a
//! computer that has CortexKit already.

use super::{Act, CLOSE, Foot, TITLE, TRY_AGAIN, Weight, button};
use crate::gate::Operation;
use crate::setup::inputs::Entry;
use crate::setup::open_app::Next;

pub const OPEN: &str = "Open Alfonso";
pub const OPENING: &str = "Opening Alfonso…";
pub const SET_UP_AGAIN: &str = "Set up again";

#[derive(Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Ready,
    Opening,
    NotOpened {
        sentence: String,
        next: Next,
    },
}

impl Page {
    pub fn sentence(&self) -> Option<&str> {
        match self {
            Self::NotOpened { sentence, .. } => Some(sentence),
            _ => None,
        }
    }

    pub fn open_label(&self) -> Option<&'static str> {
        match self {
            Self::Ready => Some(OPEN),
            Self::NotOpened {
                next: Next::TryAgain,
                ..
            } => Some(TRY_AGAIN),
            _ => None,
        }
    }

    /// The main button: its words and what it does. While Alfonso opens it
    /// shows that and takes no press. None where only Close is left.
    pub fn main(&self) -> Option<(&'static str, Act)> {
        match self {
            Self::Ready => Some((OPEN, Act::OpenApp)),
            Self::Opening => Some((OPENING, Act::OpenApp)),
            Self::NotOpened { next, .. } => match next {
                Next::TryAgain => Some((TRY_AGAIN, Act::OpenApp)),
                Next::SetUpAgain => Some((SET_UP_AGAIN, Act::Start(Entry::Alfonso))),
                Next::SetUpCortexKit => Some((TITLE, Act::Start(Entry::RunAgain))),
                Next::Close => None,
            },
        }
    }

    pub fn foot(&self) -> Foot {
        let (buttons, return_label) = match self.main() {
            Some((label, act)) => {
                let opening = *self == Self::Opening;
                let weight = if opening {
                    Weight::Waiting
                } else {
                    Weight::Primary
                };
                (
                    vec![
                        button(CLOSE, Act::Close, Weight::Plain),
                        button(label, act, weight),
                    ],
                    (!opening).then_some(label),
                )
            }
            None => (
                vec![button(CLOSE, Act::Close, Weight::Primary)],
                Some(CLOSE),
            ),
        };
        Foot {
            buttons,
            hints: return_label
                .into_iter()
                .map(|label| (&["Return"][..], label.to_owned()))
                .collect(),
            escape: (CLOSE.into(), Act::Close),
        }
    }
}

const OPEN_APP: &str = "setup.open_app";

/// A press authorizes opening only the Alfonso placed by the shown run.
pub fn operation(run: u64, label: &'static str) -> Operation {
    Operation {
        kind: OPEN_APP,
        target: run.to_string(),
        choice: label.into(),
    }
}

/// Opening the Alfonso of a computer that has CortexKit already, where no
/// setup ran.
pub fn installed_operation(label: &'static str) -> Operation {
    Operation {
        kind: OPEN_APP,
        target: "installed".into(),
        choice: label.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_open_app_foot_and_sentence_follow_the_answer() {
        let close = || button("Close", Act::Close, Weight::Plain);
        let open = |label, weight| button(label, Act::OpenApp, weight);
        let refused = |next| Page::NotOpened {
            sentence: "Alfonso was not opened.".into(),
            next,
        };
        let sentence = Some("Alfonso was not opened.");
        for (page, buttons, return_label, expected_sentence) in [
            (
                Page::Ready,
                vec![close(), open("Open Alfonso", Weight::Primary)],
                Some("Open Alfonso"),
                None,
            ),
            (
                Page::Opening,
                vec![close(), open("Opening Alfonso…", Weight::Waiting)],
                None,
                None,
            ),
            (
                refused(Next::TryAgain),
                vec![close(), open("Try again", Weight::Primary)],
                Some("Try again"),
                sentence,
            ),
            (
                refused(Next::SetUpAgain),
                vec![
                    close(),
                    button("Set up again", Act::Start(Entry::Alfonso), Weight::Primary),
                ],
                Some("Set up again"),
                sentence,
            ),
            (
                refused(Next::SetUpCortexKit),
                vec![
                    close(),
                    button(
                        "Set up CortexKit",
                        Act::Start(Entry::RunAgain),
                        Weight::Primary,
                    ),
                ],
                Some("Set up CortexKit"),
                sentence,
            ),
            (
                refused(Next::Close),
                vec![button("Close", Act::Close, Weight::Primary)],
                Some("Close"),
                sentence,
            ),
        ] {
            let foot = page.foot();
            assert_eq!(foot.buttons, buttons);
            assert_eq!(foot.escape, ("Close".into(), Act::Close));
            assert_eq!(
                foot.hints,
                return_label
                    .into_iter()
                    .map(|label| (&["Return"][..], label.into()))
                    .collect::<Vec<_>>()
            );
            assert_eq!(page.sentence(), expected_sentence);
        }
    }
}
