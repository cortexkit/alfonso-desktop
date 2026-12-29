//! The question a dialog asks before it closes and what the person typed,
//! picked or changed in it goes. Its words name what they were making, or say
//! that nothing else changes. A persona's own words are in
//! [`super::persona_editor::discard`].

pub const KEEP: &str = "Keep editing";
pub const DISCARD: &str = "Discard";

/// The question before setup goes on without the recovery words the person
/// typed. The button that goes on is called as the one they pressed.
pub const SKIP_WORDS: (&str, &str) = (
    "Skip your recovery words?",
    "The words you typed are lost. You can add them later.",
);

/// What the person was making or changing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lost {
    Fonso,
    Room,
    Server,
    /// Changes to something that stays as it was without them.
    Changes,
    /// What was filled in for a step that then isn't taken.
    Entry,
}

impl Lost {
    /// The question, and the sentence under it.
    pub fn words(self) -> (&'static str, &'static str) {
        const TYPED: &str = "What you typed is lost.";
        match self {
            Self::Fonso => ("Discard this Fonso?", TYPED),
            Self::Room => ("Discard this room?", TYPED),
            Self::Server => ("Discard this server?", TYPED),
            Self::Changes => ("Discard your changes?", "Everything stays as it was."),
            Self::Entry => ("Discard what you entered?", "Nothing is sent or saved."),
        }
    }
}
