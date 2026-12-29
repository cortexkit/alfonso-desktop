//! What the cost dialog shows for one opening, in the words the person
//! reads. The editor keeps the choice, the units and the saved setting the
//! dialog started from; this only reads them, so the window draws one copy.

use super::super::words::amount;
use super::{Choice, Coordinator, EditRefusal, OpeningToken, Owner, Proposal};
use crate::sign_ins::names::plain_name;
use crate::sign_ins::uses::{Section, sections};
use crate::wire::connectors::cost::{Allowance, Refusal, Unit};

use super::super::DispatchOutcome;

/// The button beside a key's cost that opens the dialog.
pub const CHANGE_COST: &str = "Change cost\u{2026}";
pub const DEFAULT: &str = "Use the default";
const DEFAULT_WORDS: &str = "Let the vault use the plan or the type of key.";
/// What "Use the default" does while Model Catalog has withdrawn its list,
/// from which the vault would work the default out.
const REMOVE_WORDS: &str = "Remove the cost setting for this key.";
/// The notices while the list is withdrawn, by whether "Use the default" is
/// picked.
const WITHDRAWN_DEFAULT: &str = "If you remove this setting, the cost will be unknown until CortexKit has a verified model list.";
const WITHDRAWN: &str = "CortexKit no longer trusts its list of AI models and prices. You can still set the cost and enter an allowance in US dollars.";
pub const PAY_PER_USE: &str = "Pay per use";
pub const PAY_PER_USE_WORDS: &str = "Spending limits apply to usage beyond any free allowance.";
pub const COVERED: &str = "Covered by a plan";
pub const COVERED_WORDS: &str = "Use this for a subscription or an always-free key. Spending limits won\u{2019}t apply to this key.";
/// The question about a key that was just saved, when the vault doesn't know
/// how it is paid: its title, what each choice means, and the button that
/// leaves it open.
pub const ASKED_TITLE: &str = "How is this key paid?";
pub const ASKED_PAY_PER_USE: &str = "Spending limits apply.";
pub const ASKED_COVERED: &str = "Calls cost nothing extra and don\u{2019}t count.";
pub const NOT_NOW: &str = "Not now";
pub const ALLOWANCE: &str = "Monthly free allowance";
pub const ALLOWANCE_WORDS: &str = "One allowance across all computers, reset each calendar month.";
pub const COUNTS_ONLY: &str =
    "CortexKit counts only usage it records. Your provider may count other usage.";
pub const BOTH_USES: &str = "This setting applies to both AI models and Search.";
/// Beside a key that the vault keeps in step across the person's computers.
pub const EVERYWHERE: &str = "This also changes it on your other computers.";
pub const PLAN_UNCHANGED: &str = "It doesn\u{2019}t change your plan with the provider.";
pub const CANCEL: &str = "Cancel";
pub const CLOSE: &str = "Close";
pub const SAVE: &str = "Save";
pub const SAVING: &str = "Saving\u{2026}";
/// The question the system's own confirmation asks before a screen
/// reader's press on Save may send the edit.
pub const SAVE_CHECK: &str = "Save the cost setting for this key?";
/// Spoken names of the amount field and the unit menu.
pub const AMOUNT: &str = "Allowance amount";
pub const UNIT: &str = "Allowance unit";
/// The key the dialog opened for no longer matches the inventory.
pub const CHANGED: &str = "This key changed. Close this window and review the current key.";
/// The vault refused a save because the key had changed on another computer,
/// and its cost is still the one the person saw.
pub const PRESS_AGAIN: &str = "This key has just changed. Press Save once more.";
/// The same, when its cost is another one now, which the dialog then shows.
pub const COST_ELSEWHERE: &str = "This key\u{2019}s cost was changed on another computer.";

const INVALID_DOLLARS: &str = "Enter a positive amount with at most two decimal places.";
const INVALID_COUNT: &str = "Enter a positive whole number.";
const UNCONFIRMED: &str = "The vault didn\u{2019}t confirm the change. Check the key\u{2019}s current cost before trying again.";
pub const GONE: &str = "This key is no longer available. Close this window and check the list.";
pub const VERSIONS_CHANGED: &str =
    "The saved versions changed. Close this window and review the current key.";
const CONFLICTED: &str = "This key\u{2019}s copies differ between your computers. Close this window and choose which copy to keep first.";
const NOT_SAVED: &str = "The vault couldn\u{2019}t save this cost setting.";
const DECLINED: &str = "The change was declined. Nothing changed.";
const UNCONFIRMABLE: &str =
    "This computer couldn\u{2019}t ask you to verify it\u{2019}s you. Nothing changed.";

/// What the question about a key that was just saved is about.
pub fn asked(company: &str) -> String {
    format!("CortexKit doesn\u{2019}t know whether {company} charges this key for each use.")
}

/// One unit the allowance may be counted in, with its name in the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitChoice {
    pub unit: Unit,
    pub name: &'static str,
}

/// The line under the allowance's amount.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AmountNote {
    /// How the allowance is counted.
    Quiet(&'static str),
    /// The typed amount can't be an allowance in its unit.
    Invalid(&'static str),
}

/// Everything the dialog words for one opening.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Face {
    pub title: String,
    pub choice: Choice,
    /// The units the menu offers, US dollars first.
    pub units: Vec<UnitChoice>,
    /// The chosen unit's name, which the menu button shows even while the
    /// unit isn't among the ones the provider is priced in, as the catalog's
    /// read of the provider reports them.
    pub unit_name: Option<&'static str>,
    pub amount_note: Option<AmountNote>,
    /// Saving would drop the allowance the key has now.
    pub removal: Option<String>,
    /// The choice keeps an allowance, so the dialog says that only usage
    /// the app's own records hold counts against it.
    pub counts_only: bool,
    pub applies: String,
    /// The key is synced, so the setting travels with it.
    pub everywhere: Option<&'static str>,
    /// The notice while Model Catalog has withdrawn its list. The dialog's
    /// own notices come before it. The unit can't be changed while it holds.
    pub withdrawn: Option<&'static str>,
    /// Save would send the choice: it differs from the saved setting and is
    /// a setting the vault takes.
    pub can_save: bool,
    /// How many times a newer row of the key took the place of the one the
    /// dialog opened for. Save names the versions of the row it was drawn
    /// for, so a dialog that took over a newer one is another dialog to it.
    pub takeovers: u64,
}

impl Face {
    /// The words under "Use the default".
    pub fn default_words(&self) -> &'static str {
        if self.withdrawn.is_some() {
            REMOVE_WORDS
        } else {
            DEFAULT_WORDS
        }
    }
}

/// What the dialog says after the vault answered a save, and whether that
/// answer ended the opening, leaving only Close.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Notice {
    pub words: &'static str,
    pub ended: bool,
}

/// The menu's name for `unit`.
pub fn unit_choice_name(unit: Unit) -> &'static str {
    match unit {
        Unit::Usd => "US dollars",
        Unit::Token => "Tokens",
        Unit::Second => "Seconds",
        Unit::Character => "Characters",
        Unit::Image => "Images",
        Unit::Request => "Requests",
        Unit::Result => "Results",
        Unit::Video => "Videos",
        Unit::Utf8Byte => "UTF-8 bytes",
        Unit::Utf16Unit => "UTF-16 units",
    }
}

/// What the dialog says once a save's answer is in. An acknowledged save
/// says nothing: its dialog closes.
pub fn dispatch_notice(outcome: DispatchOutcome) -> Option<Notice> {
    let (words, ended) = match outcome {
        DispatchOutcome::Acknowledged => return None,
        DispatchOutcome::UnknownOutcome | DispatchOutcome::MalformedOrMismatched => {
            (UNCONFIRMED, true)
        }
        DispatchOutcome::StaleName => (GONE, true),
        DispatchOutcome::Refused(Refusal::SyncConflictUnresolved) => (CONFLICTED, true),
        DispatchOutcome::Refused(Refusal::StatementOutdated | Refusal::Conflict) => {
            (VERSIONS_CHANGED, true)
        }
        DispatchOutcome::Refused(Refusal::ApprovalDeclined) => (DECLINED, false),
        DispatchOutcome::Refused(Refusal::ApprovalUnavailable) => (UNCONFIRMABLE, false),
        DispatchOutcome::Refused(_) => (NOT_SAVED, true),
    };
    Some(Notice { words, ended })
}

impl Coordinator {
    /// The dialog's words for the live opening `token` of `owner`.
    pub fn editor_face(&self, owner: Owner, token: &OpeningToken) -> Result<Face, EditRefusal> {
        let view = self.editor(owner, token)?;
        let opening = self.editor.opening(owner, token)?;
        let row = &opening.shown;
        let name = plain_name(row);
        let title = match row.label.as_deref().map(str::trim) {
            Some(label) if !label.is_empty() => format!("Cost of {name} \u{b7} {label}"),
            _ => format!("Cost of {name}"),
        };
        let input = match view.choice {
            Choice::PayPerUse(Some(input)) => Some(input),
            _ => None,
        };
        let units = view
            .offered_units
            .iter()
            .map(|&unit| UnitChoice {
                unit,
                name: unit_choice_name(unit),
            })
            .collect();
        let amount_note = input.map(|input| {
            let typed = !input.amount.is_empty();
            match Allowance::new(&input.amount, input.unit) {
                Err(_) if typed && input.unit == Unit::Usd => AmountNote::Invalid(INVALID_DOLLARS),
                Err(_) if typed => AmountNote::Invalid(INVALID_COUNT),
                _ => AmountNote::Quiet(ALLOWANCE_WORDS),
            }
        });
        let removal = match (view.proposal, &opening.seed) {
            (
                Proposal::Changed {
                    removes_previous_allowance: true,
                },
                Choice::PayPerUse(Some(saved)),
            ) => Some(removal(&saved.amount, saved.unit)),
            _ => None,
        };
        let uses = sections(row);
        let applies = if uses.contains(&Section::AiModels) && uses.contains(&Section::Search) {
            format!("{BOTH_USES} {PLAN_UNCHANGED}")
        } else {
            PLAN_UNCHANGED.to_owned()
        };
        Ok(Face {
            title,
            choice: view.choice.clone(),
            units,
            unit_name: input.map(|input| unit_choice_name(input.unit)),
            amount_note,
            removal,
            counts_only: input.is_some(),
            applies,
            everywhere: row.sync.is_some().then_some(EVERYWHERE),
            withdrawn: self.editor.withdrawn.then_some(match view.choice {
                Choice::Default => WITHDRAWN_DEFAULT,
                Choice::PayPerUse(_) | Choice::CoveredByPlan => WITHDRAWN,
            }),
            can_save: matches!(view.proposal, Proposal::Changed { .. }),
            takeovers: opening.takeovers,
        })
    }
}

/// The warning that saving drops the allowance the key has, with the amount
/// written as the key's Cost line writes it.
fn removal(saved: &str, unit: Unit) -> String {
    let shown = amount(saved, unit);
    if unit == Unit::Usd {
        format!("Saving removes the {shown} monthly allowance.")
    } else {
        format!("Saving removes the monthly allowance of {shown}.")
    }
}

#[cfg(test)]
mod tests;
