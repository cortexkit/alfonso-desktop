//! Which sign-ins and keys a provider's AI models run on, and what the question
//! before a removal says of the Fonsos that lose theirs.

use super::rows::shown_condition;
use super::uses::{Section, sections};
use crate::wire::connectors::{ConditionReason, Connector, Kind, State};

/// What goes on after a removal: work that is already running has read its
/// sign-in or key at its start, and doesn't look again.
pub const RUNNING: &str = "Work that is running now can still use it until it ends.";
/// What stands in the question while no Fonso is known to lose its model.
/// [`RUNNING`] is part of it.
pub const EVERYTHING: &str =
    "Nothing new can use it. Work that is running now can still use it until it ends.";

/// Whose models an entry of the vault can run.
#[derive(Debug, PartialEq, Eq)]
enum Runs {
    /// The provider's, by the id AI Model Routing lists its models under.
    Provider(String),
    /// Nobody's: it is for something else than AI models.
    Nothing,
    /// It is for AI models, and the vault doesn't say whose.
    Unsaid,
}

/// Routing lists what a plan covers and what a key pays for apart: the models
/// of an OpenAI or Anthropic key stand under a provider of their own, and a
/// ChatGPT or Claude sign-in can't run them. A company's AI gateway is listed
/// under the name in its entry's id (`apikey:openai-gw-acme`).
fn runs(row: &Connector) -> Runs {
    if row.gateway.is_some() {
        let id = row.id.strip_prefix("apikey:").unwrap_or_default();
        return match id.split(':').next().filter(|id| !id.is_empty()) {
            Some(id) => Runs::Provider(id.to_owned()),
            None => Runs::Unsaid,
        };
    }
    let sections = sections(row);
    let models = sections.contains(&Section::AiModels);
    // An entry in no section may still be for models: the vault names its
    // provider then, though none of its uses.
    if !models && !sections.contains(&Section::Other) {
        return Runs::Nothing;
    }
    match (row.fusiform_provider_id.as_deref(), row.kind) {
        (Some(id @ ("openai" | "anthropic")), Kind::ApiKey) => {
            Runs::Provider(format!("{id}-platform"))
        }
        (Some(id), Kind::ApiKey | Kind::Account) => Runs::Provider(id.to_owned()),
        (None, _) if !models => Runs::Nothing,
        _ => Runs::Unsaid,
    }
}

/// Whether an entry works now; none where the vault says something this
/// version doesn't know.
fn works(row: &Connector) -> Option<bool> {
    let condition = shown_condition(row).map(|condition| condition.reason);
    match (row.status.state, condition) {
        (State::Unknown, _) | (_, Some(ConditionReason::Unknown)) => None,
        (State::Ok, None) => Some(true),
        _ => Some(false),
    }
}

/// What is left in the vault for a provider's models.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Left {
    /// A sign-in or key that works.
    Working,
    /// None that works.
    None,
    /// The vault says too little to tell.
    Unsure,
}

fn left_of<'a>(rows: impl Iterator<Item = &'a Connector>, provider: &str) -> Left {
    let mut left = Left::None;
    for row in rows {
        let for_it = match runs(row) {
            Runs::Provider(id) => id == provider,
            Runs::Nothing => false,
            Runs::Unsaid => {
                if works(row) != Some(false) {
                    left = Left::Unsure;
                }
                continue;
            }
        };
        match works(row) {
            Some(true) if for_it => return Left::Working,
            None if for_it => left = Left::Unsure,
            _ => {}
        }
    }
    left
}

/// What the vault holds for the models AI Model Routing lists under
/// `provider`.
pub fn left(rows: &[Connector], provider: &str) -> Left {
    left_of(rows.iter(), provider)
}

/// The provider whose models nothing can run any more once the entry `id` is
/// gone. None while something else works for it, and where that can't be told.
pub fn last_for(rows: &[Connector], id: &str) -> Option<String> {
    let row = rows.iter().find(|row| row.id == id)?;
    let Runs::Provider(provider) = runs(row) else {
        return None;
    };
    let others = rows.iter().filter(|row| row.id != id);
    (left_of(others, &provider) == Left::None).then_some(provider)
}

/// How many Fonsos the question names before it counts the rest.
const NAMED: usize = 3;

/// What the question says when these Fonsos lose their model with the entry:
/// `account` for a sign-in, else a key. None for no Fonso.
pub fn losers(names: &[&str], account: bool) -> Option<String> {
    let this = if account { "this sign-in" } else { "this key" };
    let who = match names {
        [] => return None,
        [one] => {
            return Some(format!(
                "{one} uses a model that needs {this}. It takes no messages until you choose \
                 another model for it."
            ));
        }
        [rest @ .., last] if names.len() <= NAMED => format!("{} and {last}", rest.join(", ")),
        [first, second, more @ ..] => format!("{first}, {second} and {} more", more.len()),
    };
    Some(format!(
        "{who} use models that need {this}. They take no messages until you choose other models \
         for them."
    ))
}

/// The sentences the question may come to show while it is open, for the
/// Fonsos `names`: the widest names in each form. The room of the tallest is
/// kept from the start, so that the button under them stays where it is.
pub fn widest(names: &[&str], account: bool, width: impl Fn(&str) -> f32) -> Vec<String> {
    let mut names = names.to_vec();
    names.sort_by(|a, b| width(b).total_cmp(&width(a)));
    let forms = (1..=names.len().min(NAMED)).chain((names.len() > NAMED).then_some(names.len()));
    forms
        .filter_map(|count| losers(&names[..count], account))
        .chain([EVERYTHING.to_owned()])
        .collect()
}

#[cfg(test)]
mod tests;
