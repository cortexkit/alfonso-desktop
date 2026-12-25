//! What a project's page shows in the place of a Fonso's model while there is
//! none to pick, and what the person can do about it there: install the
//! program the chat runs in, sign in to a service, or read the list again. It
//! is never the end of the import.
//!
//! Two Fonsos of one program miss their models for the same reason, so only
//! the first on the page says it in full, with the button.

use std::time::Duration;

use super::chats::CANT_YET;
use super::programs::{self, Offer, Stands, program_of};
use super::setup::{Alfonso, Models, Project, READING_MODELS, model};
use super::{ChatRef, TRY_AGAIN, harness_words, runner_of};
use crate::panes::details_dialog::harness::Listing;
use crate::panes::harness_install as install;

pub const OPEN_SIGN_INS: &str = "Open Sign-ins & keys";

/// How long after a program became ready an empty list says nothing yet: its
/// first start takes a minute or two, and routing asks it only now and then.
pub const FRESH: Duration = Duration::from_secs(300);

/// How long to wait before routing's empty list is read again while a page
/// shows it: soon at first, since a program that was just installed or signed
/// in to takes its time. `reads` counts the reads that found it empty while
/// the page was shown, and `stood` is how long that has been.
pub fn look_again(reads: u32, stood: Duration) -> Duration {
    Duration::from_secs(match reads {
        0 | 1 => 5,
        _ if stood < Duration::from_secs(120) => 10,
        _ => 15,
    })
}

/// What the button in the place of a model does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Opens the app's installation of this program.
    Install(&'static str),
    /// Opens Sign-ins & keys.
    SignIns,
    /// Reads routing's list for this harness again.
    ReadAgain(&'static str),
}

/// What stands in the place of one Fonso's model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoModel {
    pub chat: ChatRef,
    pub words: String,
    pub act: Option<(String, Act)>,
    /// A read that failed, which the page draws as an error.
    pub failed: bool,
}

/// Why a Fonso has no model to start on.
enum Why {
    Reading,
    /// This program became ready a moment ago, and offers none before its
    /// first start is over.
    Starting(&'static str),
    /// The program its chat runs in isn't ready.
    Program(&'static str, Offer),
    Failed(String),
    /// Routing answered, and offers none.
    Empty,
}

fn why(harness: &str, models: &Models, stands: Stands) -> Why {
    let Some((_, runs)) = runner_of(harness) else {
        return Why::Empty;
    };
    let list = models.get(runs);
    if !matches!(list, Some(Listing::Failed(_)))
        && stands.fresh.contains(runs)
        && let Some(program) = program_of(harness)
        && programs::offer(program, stands).is_none()
    {
        return Why::Starting(program);
    }
    if !matches!(list, Some(Listing::Read(_) | Listing::Failed(_))) {
        return Why::Reading;
    }
    if let Some(program) = program_of(harness)
        && let Some(offer) = programs::offer(program, stands)
    {
        return match offer {
            Offer::Unread => Why::Reading,
            offer => Why::Program(program, offer),
        };
    }
    match list {
        Some(Listing::Failed(why)) => Why::Failed(why.clone()),
        _ => Why::Empty,
    }
}

fn installed(program: &str) -> &str {
    install::name(program).unwrap_or(program)
}

fn starting(program: &str) -> String {
    format!("{} is still starting.", installed(program))
}

/// The Fonsos of `project` without a model, in the page's order, each with
/// what stands in its place.
pub fn on_page(project: &Project, models: &Models, stands: Stands) -> Vec<NoModel> {
    let mut told: Vec<&str> = Vec::new();
    project
        .ordered()
        .into_iter()
        .filter(|one| model(models, one).is_none())
        .map(|one| {
            let harness = one.chat.harness.as_str();
            let first = !told.contains(&harness);
            told.push(harness);
            let (words, act, failed) = match why(harness, models, stands) {
                Why::Reading => (READING_MODELS.into(), None, false),
                Why::Starting(program) => (
                    format!("{} Its models show in a minute or two.", starting(program)),
                    None,
                    false,
                ),
                Why::Program(program, offer) => {
                    let (words, act) = of_program(program, offer, first);
                    (words, act, false)
                }
                Why::Failed(why) => {
                    let act = runner_of(harness)
                        .map(|(_, runs)| (TRY_AGAIN.to_owned(), Act::ReadAgain(runs)));
                    (why, act.filter(|_| first), true)
                }
                Why::Empty => {
                    let none = format!("No model is offered for {} yet.", harness_words(harness));
                    if first {
                        (
                            format!("{none} Sign in to a service or add a key."),
                            Some((OPEN_SIGN_INS.to_owned(), Act::SignIns)),
                            false,
                        )
                    } else {
                        (none, None, false)
                    }
                }
            };
            NoModel {
                chat: one.chat.clone(),
                words,
                act,
                failed,
            }
        })
        .collect()
}

fn of_program(program: &'static str, offer: Offer, first: bool) -> (String, Option<(String, Act)>) {
    match offer {
        Offer::KeptOut if first => (programs::kept_out_words(program), None),
        Offer::KeptOut => (format!("{CANT_YET}."), None),
        _ if !first => (
            format!("Its models show once {} is installed.", installed(program)),
            None,
        ),
        Offer::Install { words, label } => (words, Some((label, Act::Install(program)))),
        Offer::Installing | Offer::Unread => (install::installing(installed(program), None), None),
    }
}

/// What keeps the page's Next off for want of a model, in words for its foot.
/// A chat whose program can't be installed here doesn't: Review takes it out
/// and says so, and the others go on.
pub fn missing(project: &Project, models: &Models, stands: Stands) -> Option<String> {
    let says = |one: &Alfonso| match why(&one.chat.harness, models, stands) {
        Why::Reading => Some(READING_MODELS.into()),
        Why::Starting(program) => Some(starting(program)),
        Why::Program(_, Offer::KeptOut) => None,
        Why::Program(program, offer) => Some(of_program(program, offer, true).0),
        Why::Failed(_) | Why::Empty => Some(format!("No model for {} yet.", one.name.trim())),
    };
    project
        .ordered()
        .into_iter()
        .filter(|one| model(models, one).is_none())
        .find_map(says)
}

/// The harnesses, as routing lists models for them, whose list was read and
/// leaves a Fonso of `project` without a model: while the page is shown they
/// are read again after a while.
pub fn unmet(project: &Project, models: &Models) -> Vec<&'static str> {
    let mut unmet = Vec::new();
    for one in &project.alfonsos {
        if let Some((_, runs)) = runner_of(&one.chat.harness)
            && matches!(
                models.get(runs),
                Some(Listing::Read(_) | Listing::Failed(_))
            )
            && model(models, one).is_none()
            && !unmet.contains(&runs)
        {
            unmet.push(runs);
        }
    }
    unmet
}
