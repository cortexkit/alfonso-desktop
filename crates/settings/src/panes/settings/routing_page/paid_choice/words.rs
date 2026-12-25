//! Every sentence about the question whether Fonsos may use a paid key by
//! themselves, in each of the places that ask it.

use super::super::words as page;
use super::Note;
use crate::analytics::provider_name;
use crate::panes::settings::safety;

pub const TITLE: &str = "May Fonsos use this key by themselves?";
/// Under the title when no task can run by itself without a yes.
pub const NOTHING_RUNS: &str = "You have no subscription yet, so without your yes no worker, \
     lookup, chat summary or nightly memory task can run. Chats work either way: there you pick \
     the model.";
/// The same for a person whose tasks can run on something else.
pub const ONLY_IN_CHATS: &str =
    "Without your yes, a Fonso uses this key only in chats where you pick its model.";
/// The two answers.
pub const NO: &str = "Only when I pick the model";
pub const YES: &str = "Let Fonsos use it";
pub const LATER: &str = "You can change this in Settings, under AI Model Routing.";
/// While the settings are read after an answer that may have been lost.
pub const CHECKING: &str = "The answer may not have arrived. Checking…";

/// The dialog's last page, after a yes.
pub const LIMIT: &str = "A spending limit stops them when a month gets too expensive.";
pub const DONE: &str = "Done";
pub const SET_LIMIT: &str = "Set a spending limit…";

/// Under the key's row on Sign-ins & keys, and the button that opens the
/// dialog.
pub const NOT_YET: &str = "Fonsos don’t use it by themselves yet.";
pub const DECIDE: &str = "Decide…";

/// The notice on the AI Model Routing page and the entry on the CortexKit
/// page.
pub const NO_JOB_RUNS: &str = "No job can run by itself";

/// Whose key it is, as a person calls the company that charges for it. An
/// account that only pays per use is a plan of its own in routing, whose id
/// ends in `-platform`; the key is the company's all the same.
pub fn company(plan: &str) -> String {
    provider_name(plan.strip_suffix("-platform").unwrap_or(plan))
}

pub fn charges(plan: &str) -> String {
    charges_about(&company(plan))
}

/// [`charges`] where the caller already has the name of what charges.
pub fn charges_about(name: &str) -> String {
    format!("{name} charges for each use.")
}

/// What a yes and a no change for the person.
pub fn stakes(jobs_refused: bool) -> &'static str {
    if jobs_refused {
        NOTHING_RUNS
    } else {
        ONLY_IN_CHATS
    }
}

pub fn button(on: bool) -> &'static str {
    if on { YES } else { NO }
}

/// The title of the dialog's last page.
pub fn allowed(plan: &str) -> String {
    allowed_about(&company(plan))
}

/// [`allowed`] for a name the caller already has.
pub fn allowed_about(name: &str) -> String {
    format!("Fonsos may use {name} by themselves")
}

/// The notice under [`NO_JOB_RUNS`] on the AI Model Routing page, naming
/// each undecided plan by `names` (its company's name, or its account's).
pub fn notice(names: &[String]) -> String {
    match names {
        [one] => format!(
            "You have no subscription, and Fonsos may not use your {one} key by themselves yet. \
             Each use costs money."
        ),
        _ => "You have no subscription, and Fonsos may not use these keys by themselves yet. \
              Each use costs money."
            .into(),
    }
}

/// The entry on the CortexKit page after [`NO_JOB_RUNS`].
pub fn entry<'a>(plans: impl IntoIterator<Item = &'a str>) -> String {
    let companies: Vec<_> = plans.into_iter().map(company).collect();
    let keys = match &companies[..] {
        [one] => format!("your {one} key"),
        [first, second] => format!("your {first} and {second} keys"),
        _ => format!("any of your {} paid keys", companies.len()),
    };
    format!("Fonsos may not use {keys} by themselves yet.")
}

/// What the dialog says under its buttons after an answer that wasn't
/// saved.
pub fn note(note: &Note) -> String {
    match note {
        Note::Changed => "The settings changed meanwhile. Try again.".into(),
        Note::NotHere => {
            page::locked(&crate::wire::routing_page::Locked::SetForAllComputers).into()
        }
        Note::PlanDiffers => page::PLAN_DIFFERS.into(),
        Note::Declined => page::CHECK_DECLINED.into(),
        Note::Refused(why) => page::not_saved(why),
        Note::NoAnswer => page::NO_ANSWER.into(),
        Note::LinkChanged => page::LINK_CHANGED.into(),
        Note::CantTell => {
            "It can’t be told whether your answer was saved. You can answer again.".into()
        }
    }
}

/// While this computer's own check is open for the answer.
pub fn check_open() -> &'static str {
    safety::waiting()
}
