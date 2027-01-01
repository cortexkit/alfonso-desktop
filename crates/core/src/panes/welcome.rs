//! The welcome: the whole window on a computer where CortexKit isn't set
//! up, with no title bar, rail or status bar, since none of them can work
//! before CortexKit runs. Its Set up CortexKit runs the same setup as
//! Settings' Run setup again, drawn as the whole window too: the setup
//! sheet's parts and steps, in another frame. Which computers get the
//! welcome is [`welcome`]; the rest of the window's notices are
//! [`crate::stack`]'s.

use super::setup::{self, Act, Foot, Step};
use crate::stack::Here;
use crate::wire::reconnect::Unlinked;

pub mod machine;

#[cfg(test)]
mod tests;

pub const TITLE: &str = "Welcome to Alfonso";
pub const REASON: &str = "Your Fonsos run in CortexKit, on this computer. Setup installs it, or adds this computer to the ones you already have.";
/// The button: setup's own title.
pub const SET_UP: &str = setup::TITLE;
/// Under the button when setup can run.
pub const PLAN_FIRST: &str = "It shows its plan, with sizes, before it changes anything.";
/// Under the disabled button when this computer has no `ck` to run setup
/// with, and no Alfonso Setup exists for its kind of system.
pub const CANT_SET_UP: &str = "This copy of Alfonso can’t set up CortexKit yet. Install CortexKit first, then open Alfonso again.";
/// The button in its place where there is one. Only the update was
/// downloaded then, which brings no CortexKit.
pub const DOWNLOAD: &str = "Download Alfonso Setup";
pub const UPDATE_ONLY: &str =
    "This download only updates Alfonso. Alfonso Setup installs it together with CortexKit.";

/// The newest public Alfonso Setup for the system this app was built for.
pub fn setup_download() -> Option<String> {
    let system = match std::env::consts::OS {
        "macos" => "darwin",
        system @ ("linux" | "windows") => system,
        _ => return None,
    };
    let kind = match (system, std::env::consts::ARCH) {
        (_, "aarch64") => "arm64",
        ("linux" | "windows", "x86_64") => "x64",
        _ => return None,
    };
    Some(format!(
        "https://github.com/cortexkit/alfonso-desktop/releases/latest/download/alfonso-setup-{system}-{kind}.zip"
    ))
}

/// What the welcome offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Welcome {
    /// `ck` is installed with nothing set up: Set up CortexKit runs its
    /// setup.
    SetUp,
    /// No `ck` at the fixed places setup installs it, so nothing can run
    /// setup. The app offers Alfonso Setup's download ([`DOWNLOAD`]), or Set
    /// up CortexKit, disabled, with [`CANT_SET_UP`] under it.
    CantSetUp,
}

impl Welcome {
    pub fn can_set_up(self) -> bool {
        self == Self::SetUp
    }

    /// The muted line under the button.
    pub fn note(self) -> &'static str {
        match self {
            Self::SetUp => PLAN_FIRST,
            Self::CantSetUp => CANT_SET_UP,
        }
    }
}

/// Whether the whole window is the welcome. Only a computer where CortexKit
/// isn't set up gets it; one where CortexKit runs, may run, or is installed
/// but stopped keeps the usual frame and its notices.
///
/// - `link` is why the window has no link to CortexKit, or none once it
///   has one (or never tried for one): a link that connects always wins.
/// - `hint` is what two file checks said at startup ([`crate::stack::hint`]),
///   so a computer without CortexKit opens on the welcome from its first
///   frame, even while the first try to connect is out.
/// - `read` is what `ck stack status` said after a try failed
///   ([`Here::of_status`]). Once it has said something it replaces the
///   hint. No read runs before the first try has failed, so until then the
///   hint alone decides. (The app drops the hint when the read answers, so
///   an answer that says nothing replaces it too.)
pub fn welcome(link: Option<Unlinked<'_>>, hint: Here, read: Here) -> Option<Welcome> {
    let here = match link? {
        Unlinked::Connecting => hint,
        Unlinked::Unavailable(_) if read == Here::Unknown => hint,
        Unlinked::Unavailable(_) => read,
    };
    match here {
        Here::NotInstalled => Some(Welcome::CantSetUp),
        Here::NotSetUp => Some(Welcome::SetUp),
        Here::Unknown | Here::NotRunning | Here::StoppedByPerson | Here::Running => None,
    }
}

/// The full window's foot: the sheet's ([`setup::foot`]), with Done's
/// Close as Continue, since closing the full window opens Alfonso's usual
/// frame. Escape that would only close the sheet does nothing in the full
/// window, which has nothing behind it to go back to: see
/// [`escape_shown`].
pub fn full_foot(step: &Step<'_>, words_ready: bool, log: bool) -> Foot {
    let mut foot = setup::foot(step, words_ready, log);
    if *step == Step::Done {
        for button in &mut foot.buttons {
            if button.act == Act::Close {
                button.label = setup::CONTINUE.into();
            }
        }
        foot.hints = vec![(&["Return"], setup::CONTINUE.into())];
    }
    foot
}

/// Whether the full window's foot shows Escape's hint: only when Escape
/// does something there, which closing never is.
pub fn escape_shown(foot: &Foot) -> bool {
    foot.escape.1 != Act::Close
}
