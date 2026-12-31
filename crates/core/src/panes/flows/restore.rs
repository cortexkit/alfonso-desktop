//! Desktop's names, rows and input-gate identity for the shared restore review.

pub use automation_review::{
    Card, Choice, Detail, End, Event, Key, Notice, Offered, Order, Page, Review, Status,
};
pub use restore_words::{
    AutomationWords, ChoiceWords, CountedLink, ReminderWords, RemindersWords, ReviewButtons,
    ReviewCardWords, ReviewDetailWords, ReviewNoticeWords,
};
use sentences::{Language, Of, text};
use serde_json::json;
use subc_client_rs::CallError;

use super::{Flow, NameClock, Scope, Source, flow_title, reach_line, when_words, zone_name};
use crate::{
    gate::Operation,
    model::Model,
    wire::{Op, health::ModuleNames},
};

struct Names<'a>(&'a Model);

impl card_words::ReaderNames for Names<'_> {
    fn name(&self, of: Of, id: &str) -> Option<String> {
        match of {
            Of::Fonso => self.0.agent(id).map(|agent| agent.name.clone()),
            _ => None,
        }
    }
}

pub fn words(page: &Page, computer: Option<&str>, model: &Model) -> AutomationWords {
    restore_words::automations(
        page,
        Language::English,
        computer.unwrap_or(""),
        &Names(model),
    )
}

fn row(flow: &Flow) -> automation_review::Row {
    flow.restore
        .as_ref()
        .map_or_else(Default::default, |restore| {
            // The flow decoder keeps the restore member for the shared row reader.
            automation_review::Row::read(json!({"restore": restore}).to_string().as_bytes())
        })
}

pub(super) fn row_words(
    flow: &Flow,
    computer: Option<&str>,
    model: &Model,
) -> restore_words::AutomationRowWords {
    restore_words::automation_row(
        &row(flow),
        Language::English,
        computer.unwrap_or(""),
        &Names(model),
    )
}

pub fn some_not_listed(listed: usize, count: usize) -> Option<String> {
    restore_words::some_not_listed(Language::English, listed, count)
        .as_ref()
        .map(text)
}

pub struct CanGoOnRow {
    pub title: String,
    pub when_and_reach: String,
}

pub fn can_go_on(
    review: &Review,
    source: Source<'_>,
    scope: &Scope,
    at: NameClock,
    model: &Model,
    modules: &ModuleNames,
) -> Vec<CanGoOnRow> {
    let Some(Ok(list)) = source.held.lists.get(scope) else {
        return Vec::new();
    };
    list.flows
        .iter()
        .filter(|flow| review.can_go_on(&row(flow)))
        .map(|flow| {
            let reach = reach_line(flow, |id| super::agent_name(model, id));
            let when_and_reach = match when_words(flow, at, &zone_name(at.zone), modules) {
                Some(when) => format!("{when} · {reach}"),
                None => reach,
            };
            CanGoOnRow {
                title: flow_title(source.held, flow, at).0.into_owned(),
                when_and_reach,
            }
        })
        .collect()
}

pub fn operation(computer: Option<&str>, link: (u64, u64), key: &Key, choice: Choice) -> Operation {
    Operation {
        kind: Op::BasalFlowRestoreResume.name(),
        target: json!([computer, link, key.run(), key.review_id()]).to_string(),
        choice: match choice {
            Choice::SwitchBackOn => "switch_back_on",
            Choice::KeepAllOff => "keep_all_off",
        }
        .into(),
    }
}

/// Keep the original reply bytes: a decoded value would hide duplicate fields.
pub fn answer(result: Result<Vec<u8>, CallError>) -> End {
    match result {
        Ok(bytes) => End::Answer(bytes),
        Err(CallError::Module(refusal)) => End::Refused {
            code: refusal.code,
            causes: refusal.detail.as_ref().and_then(|detail| {
                automation_review::Causes::of_json(&detail.get("causes")?.to_string())
            }),
        },
        Err(error) if crate::wire::maybe_sent(&error) => End::MayHaveRun,
        Err(_) => End::NotSent(None),
    }
}

#[cfg(test)]
mod tests;
