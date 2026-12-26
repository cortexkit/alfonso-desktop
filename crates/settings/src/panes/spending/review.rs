//! What Budgets' Review dialog and the bar pinned under its list say about
//! the draft: each value it changes, with what this computer's settings
//! hold now and what they would hold. Values come from the accepted
//! settings and the draft alone, never from the Spending Tracker's status,
//! so a limit in force that differs from the saved one is never shown as
//! the Current side.

use super::draft::{self, Changes};
use super::editors::Editors;
use super::foot::Saving;
use super::{DAILY_LIMIT, MONTHLY_LIMIT, Scope, Span, money, settings};
use crate::panes::settings::state::SettingsState;
use crate::wire::settings::EditAction;

pub mod named;

/// The control that opens the review of the draft.
pub const REVIEW: &str = "Review\u{2026}";
/// The control that drops every change in the draft.
pub const DISCARD: &str = "Discard";
/// The review's control that saves the reviewed changes.
pub const APPLY: &str = "Apply";
/// The review's control that goes back to editing.
pub const BACK: &str = "Back";
/// A review with a media rule whose plan the daemon says saves without
/// this computer's check.
pub const NO_CONFIRMATION: &str = "These changes don\u{2019}t need you to verify it\u{2019}s you.";
/// A row's control that opens its editor.
pub const EDIT_BUDGET: &str = "Edit budget";
/// The control that opens the dialog of the two rules.
pub const BUDGET_RULES: &str = "Budget rules\u{2026}";
/// That dialog's title.
pub const RULES_TITLE: &str = "Budget rules";
/// The rules dialog's control that leaves the draft as it was.
pub const CANCEL: &str = "Cancel";
/// Where every change Budgets makes is saved.
pub const THIS_COMPUTER_ONLY: &str = "This computer only";
/// The review while the daemon makes its plan.
pub const CHECKING: &str = "Checking\u{2026}";
/// Why a window that may only look can't edit, review or save.
pub const LOOK_ONLY: &str = "This window is read-only.";
/// Why Review waits while another window reviews.
pub const REVIEW_ELSEWHERE: &str = "Finish the review in the other window first.";
/// The line under an open row's fields, on every row but an Alfonso's,
/// whose empty field takes the limit for every Alfonso instead.
pub const EMPTY_REMOVES: &str = "Leave a field empty to remove that limit.";
/// The two fields of an open row.
pub const DAILY_FIELD: &str = "Daily limit ($)";
pub const MONTHLY_FIELD: &str = "Monthly limit ($)";
/// A limit taken out with nothing to inherit.
pub const NO_LIMIT: &str = "No limit";
/// The two sides of each change in the review.
pub const CURRENT: &str = "Current";
pub const NEW: &str = "New";
/// A rule's saved word this app doesn't know.
pub const UNRECOGNIZED: &str = "Unrecognized choice";
/// An Alfonso's period going back to the limit for every Alfonso, when that
/// limit isn't known.
pub const USE_DEFAULT: &str = "Use the default";

/// The rules dialog's sections and choices, as its drawing words them.
pub const AT_A_LIMIT: &str = "At a limit";
pub const REFUSE: &str = "Refuse";
pub const REFUSE_ABOUT: &str = "Pause running jobs that need more money than the limit allows.";
pub const ASK_FIRST: &str = "Ask me first";
pub const ASK_FIRST_ABOUT: &str = "Review the extra spend before it goes ahead.";
pub const WHEN_UNREACHABLE: &str = "When this computer can\u{2019}t reach the others";
pub const KEEP_GOING: &str = "Keep going";
pub const KEEP_GOING_ABOUT: &str = "Check limits using the last totals this computer received.";
pub const STOP_PAID_WORK: &str = "Stop paid work";
pub const STOP_PAID_WORK_ABOUT: &str = "After 60 seconds without a sync, stop work covered by a \
    regular spending limit. Media allowances alone use the last known totals.";
pub const RULES_NOTE: &str =
    "A call or dictation that cannot wait for approval stops at its limit.";

/// The title of a rule's choice, as the dialog and the review word it; none
/// for a word this app doesn't offer.
pub fn choice_title(word: &str) -> Option<&'static str> {
    match word {
        "refuse" => Some(REFUSE),
        "card" => Some(ASK_FIRST),
        "keep_going" => Some(KEEP_GOING),
        "stop" => Some(STOP_PAID_WORK),
        _ => None,
    }
}

/// What a choice does, under its title in the dialog.
pub fn choice_about(word: &str) -> &'static str {
    match word {
        "refuse" => REFUSE_ABOUT,
        "card" => ASK_FIRST_ABOUT,
        "keep_going" => KEEP_GOING_ABOUT,
        _ => STOP_PAID_WORK_ABOUT,
    }
}

/// Which value a change is to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Period(Span),
    AtLimit,
    WhenUnreachable,
}

impl Field {
    /// The value's name, as Review heads it.
    pub fn label(self) -> &'static str {
        match self {
            Self::Period(Span::Day) => DAILY_LIMIT,
            Self::Period(Span::Month) => MONTHLY_LIMIT,
            Self::AtLimit => AT_A_LIMIT,
            Self::WhenUnreachable => WHEN_UNREACHABLE,
        }
    }
}

/// One value the draft changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// The row a limit belongs to; none for a rule.
    pub scope: Option<Scope>,
    pub field: Field,
    /// What this computer's settings hold now, and what the draft would
    /// make them hold, in words.
    pub current: String,
    pub new: String,
}

impl Change {
    /// The change on one line, as the bar under the list says it when it
    /// is the only one: the row's name, the value, and from and to.
    pub fn line(&self, name: &str) -> String {
        let field = format!(
            "{}: {} \u{2192} {}",
            self.field.label(),
            self.current,
            self.new
        );
        match self.scope {
            Some(_) => format!("{name} \u{b7} {field}"),
            None => field,
        }
    }
}

/// A period's limit in words: the amount, or for an Alfonso the limit for
/// every Alfonso it takes when it has none of its own, said only when that
/// is known.
fn amount(scope: &Scope, cents: Option<u64>, default: Option<Option<u64>>) -> String {
    match (cents, scope) {
        (Some(cents), _) => money::dollars(cents),
        (None, Scope::Alfonso(_)) => match default {
            Some(Some(cents)) => format!("{USE_DEFAULT} \u{b7} {}", money::dollars(cents)),
            Some(None) => format!("{USE_DEFAULT} \u{b7} {NO_LIMIT}"),
            None => USE_DEFAULT.into(),
        },
        (None, _) => NO_LIMIT.into(),
    }
}

/// A rule's word as Review shows it: its choice's title, or that it is a
/// word this app doesn't offer; a dash for none in effect.
fn rule(word: Option<&str>) -> String {
    match word {
        Some(word) => choice_title(word).unwrap_or(UNRECOGNIZED).into(),
        None => "\u{2014}".into(),
    }
}

/// The limits a row's entry in the draft leaves it with.
fn entry_limits(action: &EditAction) -> (Option<u64>, Option<u64>) {
    match action {
        EditAction::Set(value) => settings::limits_of(value),
        EditAction::Remove => (None, None),
    }
}

/// Every value the draft changes, in the order it holds them: each period
/// of a row on its own, a period emptied or going back to the default
/// included, and each rule. A row written by an editor counts only the
/// periods the person changed that still differ from the saved settings.
/// The Current side is the accepted settings'; nothing comes from the
/// status.
pub fn changes<W: Copy + Eq>(state: &SettingsState, editors: &Editors<W>) -> Vec<Change> {
    let Some(draft) = state.drafts.get(&settings::key()) else {
        return Vec::new();
    };
    let saved_default = draft::saved_limits(state, &Scope::EveryAlfonso);
    let new_default = match draft::entry(state, &settings::object(&Scope::EveryAlfonso)) {
        Some(action) => Some(entry_limits(&action)),
        None => saved_default,
    };
    let mut list = Vec::new();
    for edit in draft.held() {
        let path = edit.path.as_str();
        let field = match path {
            settings::AT_LIMIT => Some(Field::AtLimit),
            settings::WHEN_UNREACHABLE => Some(Field::WhenUnreachable),
            _ => None,
        };
        if let Some(field) = field {
            let saved = draft::saved_word(state, path).flatten();
            let new = match &edit.action {
                EditAction::Set(value) => value.as_str().map(str::to_owned),
                EditAction::Remove => None,
            };
            list.push(Change {
                scope: None,
                field,
                current: rule(saved.as_deref()),
                new: rule(new.as_deref()),
            });
            continue;
        }
        if let Some((scope, span)) =
            draft::period_of(path).filter(|(scope, _)| draft::split_row(state, scope))
        {
            // A period shared one by one is its own edit: its limit now beside
            // the one the edit leaves, the shared amount for a local amount
            // taken out.
            let saved = draft::saved_limits(state, &scope).unwrap_or_default();
            let after = draft::period_changes(state, &scope).unwrap_or_default();
            let (was, now) = match span {
                Span::Day => (saved.0, after.day),
                Span::Month => (saved.1, after.month),
            };
            if let Some(now) = now {
                list.push(Change {
                    scope: Some(scope.clone()),
                    field: Field::Period(span),
                    current: amount(&scope, was, None),
                    new: amount(&scope, now, None),
                });
            }
            continue;
        }
        let Some(scope) = settings::scope_of(path).filter(|scope| settings::object(scope) == path)
        else {
            continue;
        };
        let new = entry_limits(&edit.action);
        let saved = draft::saved_limits(state, &scope).unwrap_or_default();
        let wanted = editors
            .changes(state, &scope)
            .unwrap_or_else(|| Changes::between(saved, new));
        let changed = Changes::between(saved, wanted.over(saved));
        for (span, was, now, then_default, now_default) in [
            (
                Span::Day,
                saved.0,
                changed.day,
                saved_default.map(|d| d.0),
                new_default.map(|d| d.0),
            ),
            (
                Span::Month,
                saved.1,
                changed.month,
                saved_default.map(|d| d.1),
                new_default.map(|d| d.1),
            ),
        ] {
            let Some(now) = now else { continue };
            list.push(Change {
                scope: Some(scope.clone()),
                field: Field::Period(span),
                current: amount(&scope, was, then_default),
                new: amount(&scope, now, now_default),
            });
        }
    }
    list
}

/// How many values change, as a count the bar leads with.
pub fn unsaved(count: usize) -> String {
    if count == 1 {
        "1 unsaved change".into()
    } else {
        format!("{count} unsaved changes")
    }
}

/// The review's title.
pub fn title(count: usize) -> String {
    if count == 1 {
        "Review 1 change".into()
    } else {
        format!("Review {count} changes")
    }
}

/// What a period's spending counts toward, under a one-limit review.
pub fn counts_toward(span: Span, cents: u64) -> String {
    let period = match span {
        Span::Day => "today\u{2019}s",
        Span::Month => "this month\u{2019}s",
    };
    format!("{} counts toward {period} limit.", money::dollars(cents))
}

/// What the review says of how saving goes, from the daemon's plan, or
/// once Apply is pressed, how it went; none while nothing is known yet.
/// The plan alone decides whether this computer asks for its check.
/// `media` is how many media rules the review changes: the words about a
/// limit being new, raised or only lower are about spending limits alone,
/// so a review with a media rule says only whether saving needs the check.
pub fn note(saving: &Saving, changes: &[Change], media: usize) -> Option<String> {
    let limits = changes.iter().any(|change| change.scope.is_some());
    let only_new = changes.iter().all(|change| {
        change
            .scope
            .as_ref()
            .is_some_and(|scope| !matches!(scope, Scope::Alfonso(_)) && change.current == NO_LIMIT)
    });
    Some(match saving {
        Saving::Unsettled => return None,
        Saving::Checking => CHECKING.into(),
        Saving::Blocked(why) | Saving::Refused(why) | Saving::Failed(why) => why.clone(),
        Saving::Ready {
            tightening_only: true,
            ..
        } if media > 0 => NO_CONFIRMATION.into(),
        Saving::Ready {
            tightening_only: true,
            ..
        } if only_new => "A new limit is saved without asking.".into(),
        Saving::Ready {
            tightening_only: true,
            ..
        } => "It only gets lower, so it is saved without asking.".into(),
        Saving::Ready {
            unstamped: true, ..
        } => "This computer\u{2019}s settings aren\u{2019}t protected yet, so it is saved at once."
            .into(),
        Saving::Ready { .. } if limits && media == 0 => {
            "Raising the limit asks you to verify it\u{2019}s you on this computer.".into()
        }
        Saving::Ready { .. } => format!(
            "Saving it asks you to {}.",
            crate::panes::computer_check::VERIFY_MID
        ),
        Saving::Waiting { asks: true } => crate::panes::computer_check::WAITING.into(),
        Saving::Waiting { asks: false } => "Saving\u{2026}".into(),
        Saving::Declined => super::foot::DECLINED.into(),
    })
}
