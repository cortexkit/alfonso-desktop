//! The question on the AI Model Routing page itself, above every other
//! notice. An answer here is a change of the page's draft like any other,
//! and Save saves it.

use super::super::draft::{Control, PageDraft};
use super::super::words::{self as page, Names};
use super::words;
use crate::wire::routing_page::{AskedChange, Change};

/// The notice, while no task can run by itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub text: String,
    pub lines: Vec<Line>,
}

/// One undecided plan with its two answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub plan: String,
    pub company: String,
    pub locked: Option<&'static str>,
    /// The answer the draft holds, which isn't saved yet.
    pub picked: Option<bool>,
}

impl Line {
    pub fn change(&self, on: bool) -> Change {
        Change::PaidChoice {
            plan: self.plan.clone(),
            on,
        }
    }
}

/// None while tasks can run by themselves, and everywhere else than on a
/// page whose saved settings leave the question open. A draft that answers
/// it keeps the notice, so that the other answer can still be picked.
pub fn notice(draft: &PageDraft, names: &Names) -> Option<Notice> {
    let choice = draft.open_question().filter(|choice| choice.jobs_refused)?;
    // A plan id that is itself an account's id names that account; any other
    // names the company that charges.
    let named: Vec<String> = choice
        .plans
        .iter()
        .map(|plan| {
            names
                .account_plan(&plan.id)
                .unwrap_or_else(|| words::company(&plan.id))
        })
        .collect();
    let lines = choice
        .plans
        .iter()
        .zip(&named)
        .map(|(plan, name)| Line {
            plan: plan.id.clone(),
            company: name.clone(),
            locked: plan.locked.as_ref().map(page::locked),
            picked: picked(draft, &plan.id),
        })
        .collect();
    Some(Notice {
        text: words::notice(&named),
        lines,
    })
}

/// The answer last asked for, and otherwise the one routing says the draft
/// holds.
fn picked(draft: &PageDraft, plan: &str) -> Option<bool> {
    let pending = draft.pending(&Control::PaidAutomatic(plan.to_owned()));
    if let Some(AskedChange::Own(
        Change::PaidChoice { on, .. } | Change::PaidAutomatic { on, .. },
    )) = pending
    {
        return Some(*on);
    }
    let changes = draft.page()?.changes.as_ref()?;
    changes
        .settings
        .iter()
        .filter(|change| matches!(change.kind(), Some("paid_choice" | "paid_automatic")))
        .find(|change| change.plan() == Some(plan))?
        .after()?
        .as_bool()
}
