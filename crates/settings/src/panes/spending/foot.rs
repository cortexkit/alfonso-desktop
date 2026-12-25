//! The bar at the foot of the Spending page while changes wait: what
//! changed, and whether saving asks for this computer's own check, as the
//! daemon's plan for the change says.

use std::collections::BTreeSet;

use super::{Scope, Shown};
use crate::panes::computer_check::{self, VERIFY_MID};
use crate::wire::settings::Edit;

/// What the bar and the review say once the person cancelled verifying it's
/// them: the changes stay.
pub const DECLINED: &str = concat!(
    "Nothing changed. ",
    computer_check::verify_its_you!(did_not_complete),
    "."
);
/// Where saving is: what the plan for the held changes says, or that it
/// went to be approved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Saving {
    /// The person is still changing an open row: no plan is asked for yet.
    Unsettled,
    /// The plan is on its way.
    Checking,
    /// No plan can be made now, for this reason.
    Blocked(String),
    /// The plan was refused, in its words.
    Refused(String),
    /// A plan that can be saved: whether every change only tightens a
    /// limit, and whether this computer's settings aren't protected yet,
    /// so saving applies at once.
    Ready {
        tightening_only: bool,
        unstamped: bool,
    },
    /// Saving was pressed, and this computer's check is showing.
    Waiting { asks: bool },
    /// The person didn't confirm the check; the changes stay.
    Declined,
    /// Saving failed, in the daemon's words; the changes stay.
    Failed(String),
}

/// What the bar shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Foot {
    pub words: String,
    pub button: String,
    pub can_save: bool,
}

/// The rows and choices the held changes touch.
fn touched(held: &[Edit]) -> (BTreeSet<Scope>, bool) {
    let mut rows = BTreeSet::new();
    let mut at_limit = false;
    for edit in held {
        if edit.module_id != super::settings::MODULE {
            continue;
        }
        if edit.path == super::settings::AT_LIMIT {
            at_limit = true;
        } else if let Some(scope) = super::settings::scope_of(&edit.path) {
            rows.insert(scope);
        }
    }
    (rows, at_limit)
}

fn row<'a>(shown: &'a Shown, scope: &Scope) -> Option<&'a super::Row> {
    shown.rows().find(|row| row.scope == *scope)
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// What changed, in one sentence.
fn what_changed(shown: &Shown, rows: &BTreeSet<Scope>, at_limit: bool) -> String {
    if rows.is_empty() {
        return "What happens at a limit changed.".into();
    }
    if at_limit || rows.len() > 1 && !same_kind(rows) {
        return format!("{} changes.", rows.len() + usize::from(at_limit));
    }
    let first = rows.first().expect("a row changed");
    if rows.len() == 1
        && let Some(row) = row(shown, first)
        && !matches!(first, Scope::Alfonso(_))
        && row.saved == (None, None)
    {
        let target = match first {
            Scope::Overall => "all paid usage".to_owned(),
            Scope::EveryAlfonso => "every Fonso".to_owned(),
            _ => row.name.clone(),
        };
        match row.limits() {
            (Some(_), None) => return format!("A daily limit for {target}."),
            (None, Some(_)) => return format!("A monthly limit for {target}."),
            (Some(_), Some(_)) => return format!("Daily and monthly limits for {target}."),
            (None, None) => {}
        }
    }
    let n = rows.len();
    match first {
        Scope::Overall => "The limit for all paid usage changed.".into(),
        Scope::EveryAlfonso => "The limit for every Fonso changed.".into(),
        Scope::Alfonso(_) => format!(
            "{} limits changed.",
            plural(n, "Fonso\u{2019}s", "Fonsos\u{2019}")
        ),
        Scope::Project(_) => format!(
            "{} limits changed.",
            plural(n, "project\u{2019}s", "projects\u{2019}")
        ),
        Scope::SignIn(_) => format!(
            "{} limits changed.",
            plural(n, "sign-in\u{2019}s", "sign-ins\u{2019}")
        ),
    }
}

fn same_kind(rows: &BTreeSet<Scope>) -> bool {
    let kind = |scope: &Scope| std::mem::discriminant(scope);
    let first = rows.first().map(kind);
    rows.iter().all(|scope| Some(kind(scope)) == first)
}

/// Whether the changes only add limits. An Alfonso's first override can
/// raise an inherited limit, so it never qualifies.
fn only_new(shown: &Shown, rows: &BTreeSet<Scope>, at_limit: bool) -> bool {
    !at_limit
        && rows.iter().all(|scope| {
            !matches!(scope, Scope::Alfonso(_))
                && row(shown, scope).is_some_and(|row| row.saved == (None, None))
        })
}

/// The bar for the held changes, or none when nothing is held.
pub fn foot(shown: &Shown, held: &[Edit], saving: Saving) -> Option<Foot> {
    let (rows, at_limit) = touched(held);
    if rows.is_empty() && !at_limit {
        return None;
    }
    let what = what_changed(shown, &rows, at_limit);
    let asks_words = if rows.is_empty() {
        format!("Saving it asks you to {VERIFY_MID}.")
    } else {
        format!("Raising a limit asks you to {VERIFY_MID}.")
    };
    let with_check = computer_check::verify_to("Save");
    let (words, button, can_save) = match saving {
        Saving::Unsettled => (what, "Save".to_owned(), false),
        Saving::Checking => ("Checking\u{2026}".to_owned(), "Save".to_owned(), false),
        Saving::Blocked(why) | Saving::Refused(why) => (why, "Save".to_owned(), false),
        Saving::Ready {
            tightening_only: true,
            ..
        } => {
            let how = if only_new(shown, &rows, at_limit) {
                "A new limit is saved without asking."
            } else {
                "It only gets lower, so it is saved without asking."
            };
            (format!("{what} {how}"), "Save".to_owned(), true)
        }
        Saving::Ready {
            unstamped: true, ..
        } => (
            format!(
                "{what} This computer\u{2019}s settings aren\u{2019}t protected yet, so it is \
                 saved at once."
            ),
            "Save".to_owned(),
            true,
        ),
        Saving::Ready { .. } => (format!("{what} {asks_words}"), with_check, true),
        Saving::Waiting { asks: true } => (computer_check::WAITING.to_owned(), with_check, false),
        Saving::Waiting { asks: false } => ("Saving\u{2026}".to_owned(), "Save".to_owned(), false),
        Saving::Declined => (DECLINED.to_owned(), with_check, true),
        Saving::Failed(why) => (why, "Save".to_owned(), true),
    };
    Some(Foot {
        words,
        button,
        can_save,
    })
}
