//! Where a row's value comes from, when that needs no attention: said by a
//! quiet mark beside the row's control instead of a word tag. The module's
//! default has no mark, a value set at the level shown has a dot, and a
//! value a level above passes down has that level's icon. A tag that needs
//! the person's attention (a change not yet approved, a broken rule, a
//! value missing, unreadable or left from an earlier read) keeps its words.

use super::{Origin, Tag};
use crate::panes::settings::words;
use crate::wire::settings::Level;

/// The mark beside a row's control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// The level shown sets the value.
    Dot,
    /// Everywhere passes the value down.
    Everywhere,
    /// The workspace passes the value down.
    Workspace,
}

/// How a row says where its value comes from without words beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quiet {
    /// None for the module's default: the control stands alone.
    pub mark: Option<Mark>,
    /// The words the mark shows when the pointer rests on its row or the
    /// keyboard reaches the row's control; None where there is no mark.
    pub tip: Option<String>,
    /// What a screen reader says of where the value comes from. Every row
    /// says it, the module's default included, so nothing the eye reads
    /// from the mark, or from its absence, is lost without sight.
    pub spoken: String,
}

impl Tag {
    /// How a row tagged so says where its value comes from on a page of
    /// `level`; None for a tag that keeps its words beside the control.
    pub fn quiet(&self, level: &Level) -> Option<Quiet> {
        let (mark, said) = match self {
            Self::Default => {
                return Some(Quiet {
                    mark: None,
                    tip: None,
                    spoken: words::TAG_DEFAULT.into(),
                });
            }
            Self::SetHere => (Mark::Dot, set_at(level).to_owned()),
            // The mark follows the level the read says passes the value
            // down, never the words that name it.
            Self::Inherited { from, words } => (
                match from {
                    Origin::Everywhere => Mark::Everywhere,
                    Origin::Workspace(_) => Mark::Workspace,
                },
                words.clone(),
            ),
            _ => return None,
        };
        Some(Quiet {
            mark: Some(mark),
            tip: Some(said.clone()),
            spoken: said,
        })
    }
}

/// What a dot says on a page of `level`.
fn set_at(level: &Level) -> &'static str {
    match level {
        Level::User => words::SET_EVERYWHERE,
        Level::Workspace(_) => words::SET_FOR_WORKSPACE,
        Level::Project(_) => words::SET_FOR_PROJECT,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tip(tag: &Tag, level: &Level) -> Option<(Option<Mark>, Option<String>, String)> {
        tag.quiet(level)
            .map(|quiet| (quiet.mark, quiet.tip, quiet.spoken))
    }

    fn levels() -> [Level; 3] {
        [
            Level::User,
            Level::Workspace("w-atlas".into()),
            Level::Project("p-atlas".into()),
        ]
    }

    #[test]
    fn a_value_set_here_shows_a_dot_that_names_the_level_shown() {
        let said = [
            "Set Everywhere",
            "Set for this workspace",
            "Set for this project",
        ];
        for (level, said) in levels().iter().zip(said) {
            assert_eq!(
                tip(&Tag::SetHere, level),
                Some((Some(Mark::Dot), Some(said.into()), said.into())),
                "{level:?}"
            );
        }
    }

    #[test]
    fn an_inherited_value_shows_the_icon_of_the_level_it_comes_from_and_says_from() {
        let project = Level::Project("p-atlas".into());
        let workspace = Level::Workspace("w-atlas".into());
        let named = |name: &str| Origin::Workspace(Some(name.into()));
        let cases = [
            (
                &workspace,
                Origin::Everywhere,
                "From Everywhere",
                Mark::Everywhere,
            ),
            (
                &project,
                Origin::Everywhere,
                "From Everywhere",
                Mark::Everywhere,
            ),
            (
                &project,
                named("Atlas"),
                "From the workspace Atlas",
                Mark::Workspace,
            ),
            (
                &project,
                Origin::Workspace(None),
                "From a workspace",
                Mark::Workspace,
            ),
            // A workspace named Everywhere is still a workspace: its icon
            // follows where the value comes from, not the words.
            (
                &project,
                named("Everywhere"),
                "From the workspace Everywhere",
                Mark::Workspace,
            ),
        ];
        for (level, from, said, mark) in cases {
            let tag = Tag::inherited(from.clone());
            assert_eq!(tag.words(), said, "{from:?}");
            assert_eq!(
                tip(&tag, level),
                Some((Some(mark), Some(said.into()), said.into())),
                "{from:?}"
            );
        }
    }

    #[test]
    fn the_default_has_no_mark_but_is_still_said() {
        for level in levels() {
            assert_eq!(
                tip(&Tag::Default, &level),
                Some((None, None, "Default".into())),
                "{level:?}"
            );
        }
    }

    #[test]
    fn tags_that_need_attention_keep_their_words() {
        for tag in [
            Tag::Edited,
            Tag::Invalid { range: true },
            Tag::Invalid { range: false },
            Tag::NotSet,
            Tag::Unknown,
            Tag::Unreadable,
            Tag::Stale,
        ] {
            for level in levels() {
                assert_eq!(tag.quiet(&level), None, "{tag:?} {level:?}");
            }
        }
        assert_eq!(Tag::Edited.words(), "Edited");
        assert_eq!(Tag::Invalid { range: true }.words(), "Out of range");
    }
}
