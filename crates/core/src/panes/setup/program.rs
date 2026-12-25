//! What Alfonso Setup's pages say when the `ck` a setup needs can't run.
//! The regular app's setup sheet names the program and a terminal command
//! there ([`super::TOO_OLD_NOTE`]); a person who just downloaded an app has
//! no terminal, so these pages name neither.

use super::{Act, CLOSE, Foot, Step, TITLE, Weight, button};
use crate::setup::inputs::{Ck, Entry, command};
use crate::setup::program::{INCOMPLETE, NOT_COMPLETE};

/// The `ck` a setup needed and couldn't run, or none when `step` is another
/// one or this is the regular app.
pub fn lacking(setup_program: bool, entry: Entry, step: &Step<'_>) -> Option<Lacking> {
    (setup_program && matches!(step, Step::CantRun(_) | Step::TooOld))
        .then(|| Lacking(command(setup_program, entry, None).0))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lacking(Ck);

impl Lacking {
    /// Alfonso Setup carries its own `ck`, so without that one it is the
    /// download that isn't whole.
    pub fn sentence(self) -> &'static str {
        match self.0 {
            Ck::Packed => INCOMPLETE,
            Ck::Installed => NOT_COMPLETE,
        }
    }

    pub fn foot(self) -> Foot {
        let main = match self.0 {
            Ck::Packed => button(CLOSE, Act::Close, Weight::Primary),
            Ck::Installed => button(TITLE, Act::Start(Entry::RunAgain), Weight::Primary),
        };
        let hint = main.label.clone();
        let close = (self.0 == Ck::Installed).then(|| button(CLOSE, Act::Close, Weight::Plain));
        Foot {
            buttons: close.into_iter().chain([main]).collect(),
            hints: vec![(&["Return"], hint)],
            escape: (CLOSE.into(), Act::Close),
        }
    }
}
