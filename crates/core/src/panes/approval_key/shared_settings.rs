//! What the step says that follows a new approval key: the shared settings
//! that the earlier key signed, each with its value, to be confirmed with the
//! new one; and the quiet line on Computers while some still wait for that.
//! Its rules are `crate::setting_renewal`.

use subc_client_rs::{AppConfirmAction, AppConfirmTargets};

use crate::panes::settings::signed_names::Named;
use crate::setting_renewal::{AT_ONCE, Note, Step};

use super::System;

pub const TITLE: &str = "Confirm your shared settings with the new key?";
pub const ABOUT: &str = "They work on your computers as before. A computer that you add later \
                         needs them confirmed.";
/// Under a setting the person took out.
pub const LEFT_ALONE: &str = "It stays as it is on your computers. Change it in Settings if you \
                              didn\u{2019}t set it.";
pub const LATER: &str = "Later";
pub const CONFIRM: &str = "Confirm";
pub const CLOSE: &str = "Close";
pub const TRY_AGAIN: &str = "Try again";
/// The button beside the line on Computers.
pub const REVIEW: &str = "Review\u{2026}";
pub const READING: &str = "Reading your shared settings\u{2026}";
/// Only after Confirm can the app check whether every computer accepts
/// one signature for the whole list.
pub const EACH: &str = "Windows may ask you to confirm each setting separately.";
const WAITING: &str = "Waiting for confirmation\u{2026}";
const SENDING: &str = "Sending\u{2026}";
const NOT_READ: &str = "Couldn\u{2019}t read your shared settings.";
const NOT_SIGNED: &str = "This couldn\u{2019}t be signed. Nothing was sent.";
const CHANGED: &str = "Something changed while you were asked. Nothing was sent.";
/// Every setting the earlier key signed is confirmed by now.
pub const NOTHING_LEFT: &str = "Your shared settings are confirmed.";

fn settings(count: usize) -> String {
    match count {
        1 => "1 shared setting".into(),
        count => format!("{count} shared settings"),
    }
}

/// The line on Computers while `waiting` settings need the person.
pub fn row(waiting: usize) -> String {
    let needs = if waiting == 1 { "needs" } else { "need" };
    format!("{} still {needs} your confirmation.", settings(waiting))
}

/// That there are more than one confirmation takes.
fn later(count: usize) -> String {
    let come = if count == 1 { "comes" } else { "come" };
    format!("Up to {AT_ONCE} in one confirmation. {count} more {come} after these.")
}

/// That some can't be put in words, and so aren't among those to confirm.
fn unshown(count: usize) -> String {
    let (they, stay) = match count {
        1 => ("it isn\u{2019}t", "It stays as it is"),
        _ => ("they aren\u{2019}t", "They stay as they are"),
    };
    format!(
        "{count} more can\u{2019}t be shown, so {they} confirmed here. {stay} on your computers."
    )
}

fn note(note: Note) -> String {
    match note {
        Note::NotRead => NOT_READ.into(),
        Note::Declined => super::DECLINED_APPROVAL.into(),
        Note::NotSigned => NOT_SIGNED.into(),
        Note::Changed => CHANGED.into(),
        Note::Left(count) => row(count),
    }
}

/// What this computer's check asks before `count` settings are signed.
pub fn check(count: usize) -> AppConfirmAction {
    AppConfirmAction::ApproveGrant {
        targets: AppConfirmTargets::EveryComputer,
        summary: format!("Confirm {}", settings(count)),
    }
}

/// One setting's row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub title: String,
    /// The service it belongs to; none where the title names that already.
    pub service: Option<String>,
    pub values: Vec<String>,
    pub ticked: bool,
}

impl Line {
    /// The row as a screen reader says it.
    pub fn spoken(&self) -> String {
        let mut spoken = self.title.clone();
        if !self.values.is_empty() {
            spoken = format!("{spoken}: {}", self.values.join(", "));
        }
        if let Some(service) = &self.service {
            spoken = format!("{spoken}. {service}");
        }
        if !self.ticked {
            spoken = format!("{spoken}. {LEFT_ALONE}");
        }
        spoken
    }
}

/// The main button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Main {
    /// It signs the ticked settings after this computer's check; it can't be
    /// pressed while that isn't `ready`.
    Confirm {
        ready: bool,
    },
    /// The person is asked, or the settings are on their way.
    Busy(&'static str),
    TryAgain,
    None,
}

/// The dialog, as it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    pub about: Option<&'static str>,
    pub lines: Vec<Line>,
    pub later: Option<String>,
    /// Under the settings: how many aren't among them.
    pub unshown: Option<String>,
    pub each: Option<&'static str>,
    /// A line on how things stand, and whether it warns.
    pub note: Option<(String, bool)>,
    pub main: Main,
    /// What the button that closes the dialog says.
    pub leave: &'static str,
}

/// `step` as the dialog shows it, `lines` being its settings in words and
/// `can` whether a press could sign now.
pub fn view(step: &Step, named: Vec<Named>, system: System, can: bool) -> View {
    let lines: Vec<Line> = named
        .into_iter()
        .enumerate()
        .map(|(at, named)| Line {
            title: named.title(),
            service: named.name.is_some().then_some(named.service),
            values: named.lines,
            ticked: step.is_ticked(at),
        })
        .collect();
    let shown = !lines.is_empty();
    let main = if step.signing() {
        Main::Busy(WAITING)
    } else if step.sending() {
        Main::Busy(SENDING)
    } else if step.stopped() {
        Main::TryAgain
    } else if step.ready() {
        Main::Confirm {
            ready: can && step.ticked_count() > 0,
        }
    } else {
        Main::None
    };
    let told = step.note().map(|said| (note(said), true));
    View {
        about: shown.then_some(ABOUT),
        each: (shown && system == System::Windows && step.ticked_count() > 1).then_some(EACH),
        later: step
            .round()
            .map(|round| round.later())
            .filter(|count| *count > 0)
            .map(later),
        unshown: step
            .round()
            .map(|round| round.unshown())
            .filter(|count| shown && *count > 0)
            .map(unshown),
        note: told
            .or_else(|| step.reading().then(|| (READING.into(), false)))
            .or_else(|| step.over().then(|| (NOTHING_LEFT.into(), false))),
        leave: if step.over() || step.sending() {
            CLOSE
        } else {
            LATER
        },
        lines,
        main,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::setting_renewal::sample;

    fn view_of(count: usize, unticked: &[usize], system: System, can: bool) -> View {
        let values = (0..count).map(|at| ("a", format!("/limit-{at:03}"), json!(at)));
        let step = sample::step(values, unticked, None, &|_, pointer, _| {
            pointer != "/limit-100"
        });
        let named = step.round().unwrap().settings().iter();
        let named = named.map(|one| Named {
            service: "Spending Tracker".into(),
            name: Some(one.pointer.clone()),
            lines: vec![one.value.to_string()],
        });
        view(&step, named.collect(), system, can)
    }

    #[test]
    fn all_are_ticked_and_confirm_needs_one() {
        let shown = view_of(2, &[], System::Mac, true);
        assert!(shown.lines.iter().all(|line| line.ticked));
        assert_eq!(shown.main, Main::Confirm { ready: true });
        assert_eq!(shown.leave, LATER);
        assert_eq!((shown.each, &shown.later), (None, &None));
        let none = view_of(2, &[0, 1], System::Mac, true);
        assert_eq!(none.main, Main::Confirm { ready: false });
        assert!(none.lines[0].spoken().ends_with(LEFT_ALONE));
        let waits = view_of(2, &[], System::Mac, false);
        assert_eq!(waits.main, Main::Confirm { ready: false });
    }

    #[test]
    fn windows_warns_of_possible_separate_checks_only_for_several_settings() {
        let each = |count, unticked: &[usize]| view_of(count, unticked, System::Windows, true).each;
        assert_eq!(each(2, &[]), Some(EACH));
        assert_eq!(each(2, &[1]), None);
        assert_eq!(view_of(2, &[], System::Linux, true).each, None);
    }

    #[test]
    fn more_than_one_confirmation_takes_are_counted() {
        let shown = view_of(70, &[], System::Mac, true);
        assert_eq!(shown.lines.len(), AT_ONCE);
        assert_eq!(
            shown.later.as_deref(),
            Some("Up to 64 in one confirmation. 6 more come after these.")
        );
    }

    #[test]
    fn what_cant_be_shown_is_counted_under_the_rest() {
        assert_eq!(view_of(2, &[], System::Mac, true).unshown, None);
        assert_eq!(
            view_of(101, &[], System::Mac, true).unshown.as_deref(),
            Some(
                "1 more can\u{2019}t be shown, so it isn\u{2019}t confirmed here. It stays as it \
                 is on your computers."
            )
        );
        assert_eq!(
            unshown(3),
            "3 more can\u{2019}t be shown, so they aren\u{2019}t confirmed here. They stay as \
             they are on your computers."
        );
    }

    #[test]
    fn the_row_counts_what_waits() {
        assert_eq!(row(1), "1 shared setting still needs your confirmation.");
        assert_eq!(row(2), "2 shared settings still need your confirmation.");
    }
}
