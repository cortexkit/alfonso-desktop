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
use super::setup::{Alfonso, Listing, Models, Project, READING_MODELS, has_to_choose, model};
use super::{ChatRef, TRY_AGAIN, continues_in, runner_of};
use crate::panes::keys_withheld::ALLOW;
use crate::panes::{empty_models, harness_install as install};
use crate::wire::head_model::EmptyReason;

/// How long after a program became ready routing may still be waiting for
/// its first model list.
pub const FRESH: Duration = crate::wire::harness_programs::NOT_LOOKED_AT;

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
    /// Opens the page that can make models available.
    Open(empty_models::Open),
    /// Reads routing's list for this harness again.
    ReadAgain(&'static str),
    /// Asks the vault to let routing see these groups of keys. What the button
    /// says and does follows the request ([`crate::panes::keys_withheld`]).
    Allow(Vec<String>),
}

/// What stands in the place of one Fonso's model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoModel {
    pub chat: ChatRef,
    pub words: String,
    pub act: Option<(String, Act)>,
    /// The list is still read, so there may be a model in a moment.
    pub reading: bool,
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
    Empty(EmptyReason),
}

fn why(harness: &str, models: &Models, stands: Stands) -> Why {
    let Some((_, runs)) = runner_of(harness) else {
        return Why::Empty(EmptyReason::NoLoginFits);
    };
    let list = models.get(runs);
    if let Some(Listing::Read(list)) = list {
        // Routing knows the sign-ins and not whether the program is there. Without
        // it no sign-in could help, so the program comes first.
        let program = program_of(harness);
        return match program.map(|program| (program, programs::offer(program, stands))) {
            Some((_, Some(Offer::Unread))) => Why::Reading,
            Some((program, Some(offer))) => Why::Program(program, offer),
            _ => Why::Empty(EmptyReason::for_program(
                list.empty_reason(),
                stands.fresh.contains(runs),
                stands.routing,
            )),
        };
    }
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
        _ => Why::Empty(EmptyReason::NoLoginFits),
    }
}

fn installed(program: &str) -> &str {
    install::name(program).unwrap_or(program)
}

/// The Fonsos of `project` without a model, in the page's order, each with
/// what stands in its place. One whose list the person has to choose from keeps
/// its Model field.
pub fn on_page(project: &Project, models: &Models, stands: Stands) -> Vec<NoModel> {
    let mut told: Vec<&str> = Vec::new();
    project
        .ordered()
        .into_iter()
        .filter(|one| model(models, one).is_none() && !has_to_choose(models, one))
        .map(|one| {
            let harness = one.chat.harness.as_str();
            let first = !told.contains(&harness);
            told.push(harness);
            let why = why(harness, models, stands);
            let reading = matches!(why, Why::Reading);
            let (words, act, failed) = match why {
                Why::Reading => (READING_MODELS.into(), None, false),
                Why::Starting(program) => {
                    model_notice(installed(program), EmptyReason::ListPending, first)
                }
                Why::Program(program, offer) => {
                    let (words, act) = of_program(program, offer, first);
                    (words, act, false)
                }
                Why::Failed(why) => {
                    let act = runner_of(harness)
                        .map(|(_, runs)| (TRY_AGAIN.to_owned(), Act::ReadAgain(runs)));
                    (why, act.filter(|_| first), true)
                }
                Why::Empty(reason) => model_notice(&continues_in(harness), reason, first),
            };
            NoModel {
                chat: one.chat.clone(),
                words,
                act,
                reading,
                failed,
            }
        })
        .collect()
}

fn model_notice(
    program: &str,
    reason: EmptyReason,
    first: bool,
) -> (String, Option<(String, Act)>, bool) {
    let notice = empty_models::notice(program, reason, None);
    let words = if notice.open.is_some() && first {
        notice.words.clone()
    } else {
        notice.in_full()
    };
    let open = notice
        .open
        .map(|open| (open.label().into(), Act::Open(open)));
    let act = open.or_else(|| {
        (!notice.withheld.is_empty()).then(|| (ALLOW.into(), Act::Allow(notice.withheld)))
    });
    (words, act.filter(|_| first), false)
}

fn of_program(program: &'static str, offer: Offer, first: bool) -> (String, Option<(String, Act)>) {
    match offer {
        Offer::KeptOut if first => (programs::kept_out_words(program), None),
        Offer::SwitchedOff if first => (programs::switched_off_words(program), None),
        Offer::KeptOut | Offer::SwitchedOff => (format!("{CANT_YET}."), None),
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
        _ if has_to_choose(models, one) => Some(format!("Pick a model for {}.", one.name.trim())),
        Why::Reading => Some(READING_MODELS.into()),
        Why::Starting(program) => Some(empty_models::starting(installed(program))),
        Why::Empty(EmptyReason::ListPending) => {
            Some(empty_models::starting(&continues_in(&one.chat.harness)))
        }
        Why::Program(_, Offer::KeptOut | Offer::SwitchedOff) => None,
        Why::Program(program, offer) => Some(of_program(program, offer, true).0),
        Why::Failed(_) | Why::Empty(_) => Some(format!("No model for {} yet.", one.name.trim())),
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
            // A pick that is gone is the person's to replace. Without one, a
            // sign-in may still bring a model to start on.
            && (one.model.is_none() || !has_to_choose(models, one))
            && !unmet.contains(&runs)
        {
            unmet.push(runs);
        }
    }
    unmet
}
