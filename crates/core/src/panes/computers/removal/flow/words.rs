use crate::clock::{Zone, clock};
use crate::wire::device_removal::{
    Browser, Entries, Kind, Phase, Reason, RefusedReason, Roster, Scope,
};

use super::super::Device;
use super::{Flow, StartFailure, Step};
use crate::account_login::Secret;

pub const ROW_NOTE: &str =
    "Did you lose it, sell it or give it away? Then remove it from your account, too.";
pub const BROWSER_TITLE: &str = "Sign in in your browser";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Notice {
    pub to: String,
    pub words: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Question {
    pub title: String,
    pub lead: &'static str,
    pub stays: Vec<String>,
    pub loses: Vec<&'static str>,
    pub lost: Vec<String>,
}

pub const LOSES: [&str; 2] = [
    "Its place in your account",
    "Its connection to your other computers and phones",
];

pub fn question(
    device: &Device,
    has_check: bool,
    messages: &[Notice],
    leaves_backup: bool,
) -> Question {
    let tail = if has_check {
        "You see afterwards which ones to change."
    } else {
        "Change those afterwards."
    };
    let mut stays = vec![format!(
        "Its files, and the keys and passwords that were synced to it. {tail}"
    )];
    let computer = device.kind == super::super::Kind::Computer;
    if computer {
        if !leaves_backup {
            stays.push(
                "If it used your cloud backup, it may still be able to read your backups.".into(),
            );
        }
        stays.extend(super::super::fonsos(&device.fonsos));
    }
    let mut lost: Vec<_> = messages
        .iter()
        .take(2)
        .map(|notice| format!("To {}: {}", notice.to, notice.words))
        .collect();
    if messages.len() > 2 {
        lost.push(format!("and {} more", messages.len() - 2));
    }
    Question {
        title: format!("Remove {} from your account?", device.name),
        lead: if computer {
            "For a computer that you lost, sold or gave away."
        } else {
            "For a phone that you lost, sold or gave away."
        },
        stays,
        loses: LOSES
            .into_iter()
            .chain((computer && leaves_backup).then_some("Its place in your cloud backup"))
            .collect(),
        lost,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Cancel,
    Confirm,
    Keep,
    StartAgain,
    RetryStart,
    RetryBrowser,
    Close,
    Done,
}

impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Self::Cancel => "Cancel",
            Self::Confirm => "Remove it",
            Self::Keep => "Keep it",
            Self::StartAgain | Self::RetryBrowser => "Start again",
            Self::RetryStart => "Try again",
            Self::Close => "Close",
            Self::Done => "Done",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Line {
    Text(String),
    Quiet(String),
    Warning(String),
    Point(String),
    Comparison(Secret),
    Keys,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Page {
    pub title: String,
    pub lines: Vec<Line>,
    pub actions: Vec<Action>,
}

impl Page {
    fn new(title: impl Into<String>, lines: Vec<Line>, actions: &[Action]) -> Self {
        Self {
            title: title.into(),
            lines,
            actions: actions.to_vec(),
        }
    }
}

fn text(words: &str) -> Line {
    Line::Text(words.into())
}

fn until(at: i64, zone: Zone) -> Line {
    Line::Quiet(format!("Good until {}.", clock(at, zone)))
}

pub fn page(flow: &Flow, zone: Zone) -> Option<Page> {
    use Action::*;
    let name = &flow.saved.name;
    let unknown = || {
        Page::new(
            format!("It isn’t known whether {name} was removed"),
            vec![text(
                "Your account didn’t answer. Look at the list of your devices: if it still stands there, start again. It can’t be removed twice.",
            )],
            &[Close, StartAgain],
        )
    };
    let starting = || Page::new(BROWSER_TITLE, vec![text("Asking your account…")], &[Cancel]);
    Some(match &flow.step {
        Step::Starting => starting(),
        Step::Restoring => Page::new(BROWSER_TITLE, vec![text("Asking your account…")], &[Close]),
        Step::StartUnanswered => Page::new(BROWSER_TITLE, vec![text("Your account didn’t answer.")], &[Close, RetryStart]),
        Step::StartRefused { .. } => return None,
        Step::NotFound => unknown(),
        Step::State { phase, update_required } => match phase {
            Phase::Starting => starting(),
            Phase::Browser { expires_at_ms, browser, .. } => match browser {
                Browser::Checking => Page::new("Checking your sign-in…", vec![], &[Cancel]),
                Browser::Waiting { .. } if flow.browser_failed => Page::new(BROWSER_TITLE,
                    vec![text("Your browser couldn’t be opened.")], &[Cancel, RetryBrowser]),
                Browser::Waiting { comparison_phrase } => Page::new(BROWSER_TITLE,
                    vec![text("The page must show these words:"), Line::Comparison(comparison_phrase.clone()),
                        text("If it shows others, close it and press Cancel."),
                        Line::Quiet(format!("Nothing is removed before you confirm it here. Good until {}.", clock(*expires_at_ms, zone)))],
                    &[Cancel]),
            },
            Phase::Review { review, expires_at_ms } => {
                let mut lines = Vec::new();
                if flow.review_changed {
                    lines.push(text("Something changed on your account. Read it again."));
                }
                let names = review.as_ref().and_then(|r| linked_names(&r.reviewed, &flow.saved.target_fingerprint));
                let actions = if let (Some(review), Some(names)) = (review, names) {
                    lines.extend([text("This goes from your account:"), Line::Point(name.clone())]);
                    if let Some(connections) = connections(&names) {
                        lines.push(Line::Point(connections));
                    }
                    if review.reviewed.last_approver_warning {
                        lines.push(Line::Warning("After this, none of your devices can approve a new one.".into()));
                    }
                    lines.push(until(*expires_at_ms, zone));
                    &[Keep, Confirm][..]
                } else {
                    lines.push(text("Your account prepares this again…"));
                    &[Cancel][..]
                };
                Page::new(format!("Remove {name}?"), lines, actions)
            }
            Phase::Confirming { .. } | Phase::Removing(_) => Page::new(
                format!("Removing {name}…"), (*update_required).then(|| text("Your account needs a newer CortexKit on this computer to finish this. Update it, then it goes on by itself.")).into_iter().collect(), &[Close]),
            Phase::Removed { reviewed, .. } | Phase::Retiring { reviewed, .. } => {
                let (title, mut lines) = match reviewed.scope {
                    Scope::Account => (format!("{name} is removed from your account"), vec![text("It has lost its connection to your other devices.")]),
                    Scope::Entry => (format!("{name}’s connection was removed"), vec![text("Its other entry may still be in your account. Check with `ck account` on a computer.")]),
                };
                if reviewed.scope == Scope::Account && matches!(phase, Phase::Retiring { .. }) {
                    lines.push(text("Devices that are switched off hear of it when they connect again."));
                }
                lines.push(Line::Keys);
                Page::new(title, lines, &[Done])
            }
            Phase::Unconfirmed { .. } => unknown(),
            Phase::Expired => ended(name,
                if flow.before_review && !flow.after_review { "Nobody signed in in time." } else { "Nobody confirmed it in time." }.into(), true),
            Phase::Cancelled => return None,
            Phase::Refused { reason, .. } => {
                let (words, retry) = match reason {
                    RefusedReason::RestartRequired => ("Your account wants a new sign-in for this.".into(), true),
                    RefusedReason::TargetChanged => ("Something changed about it on your account meanwhile.".into(), true),
                    RefusedReason::AccountChanged => ("This computer is in another account now.".into(), false),
                    RefusedReason::RateLimited => {
                        let wait = flow.retry_at_ms.map(|at| format!("You can try again at {}.", clock(at, zone)))
                            .unwrap_or_else(|| "Try again later.".into());
                        (format!("There were too many tries. {wait}"), false)
                    }
                    RefusedReason::ServiceRefused | RefusedReason::Other => ("Your account refused this.".into(), false),
                };
                ended(name, words, retry)
            }
        },
    })
}

fn ended(name: &str, words: String, retry: bool) -> Page {
    Page::new(
        format!("{name} wasn’t removed"),
        vec![Line::Text(words)],
        if retry {
            &[Action::Close, Action::StartAgain]
        } else {
            &[Action::Close]
        },
    )
}

fn try_at(at: Option<i64>, zone: Zone) -> Option<String> {
    Some(format!("Try again at {}.", clock(at?, zone)))
}

pub fn start_error(flow: &Flow, provider: &str, open_command: &str, zone: Zone) -> Option<String> {
    let Step::StartRefused {
        failure,
        retry_at_ms,
    } = &flow.step
    else {
        return None;
    };
    let name = &flow.saved.name;
    let generic = "Something went wrong, and nothing was removed. Start again.";
    Some(match failure {
        StartFailure::NotAuthorized => format!(
            "CortexKit doesn’t recognise this copy of Alfonso, so it can’t remove devices. Open Alfonso with `{open_command}`, or do it on your phone or another computer."
        ),
        StartFailure::BadRequest => generic.into(),
        StartFailure::Refused(reason, update) => match reason {
            Reason::Unavailable if *update => "Update CortexKit on this computer first.".into(),
            Reason::Unavailable => {
                let mut words = "The account service can’t be reached right now.".to_owned();
                if let Some(time) = try_at(*retry_at_ms, zone) {
                    words.extend([' ']);
                    words.push_str(&time);
                }
                words
            }
            Reason::NotEnrolled => "This computer isn’t in your account any more.".into(),
            Reason::UnsupportedMethod => {
                format!("Your account can’t use {provider} for this. Choose another way.")
            }
            Reason::AccountListUnavailable => {
                "The list of your devices couldn’t be read. Try again.".into()
            }
            Reason::NotInAccount if flow.saved.kind == Kind::Phone => format!(
                "{name} isn’t in your account. Unpair it to end its access to this computer."
            ),
            Reason::NotInAccount => format!("{name} is no longer in your account."),
            Reason::TargetUncertain => {
                "It isn’t certain which entry of your account this is, so nothing was removed."
                    .into()
            }
            Reason::IdConflict
            | Reason::TargetIsSelf
            | Reason::Other
            | Reason::RemovalInProgress
            | Reason::NotFound
            | Reason::ReviewChanged => generic.into(),
        },
    })
}

pub fn row_words(flow: &Flow) -> Option<&'static str> {
    if !flow.unfinished() {
        return None;
    }
    Some(match &flow.step {
        Step::Starting
        | Step::StartUnanswered
        | Step::State {
            phase: Phase::Starting | Phase::Browser { .. },
            ..
        } => "Being removed: sign in in your browser",
        Step::State {
            phase: Phase::Review { .. },
            ..
        } => "Being removed: waits for your yes",
        _ => "Being removed",
    })
}

/// A machine entry is the computer, not another connection. The rendezvous
/// entry for the device is identified by its key's fingerprint, not its place
/// in the list. An unreadable target can't be confirmed.
pub(super) fn linked_names(entries: &Entries, target: &str) -> Option<Vec<String>> {
    let mut names = Vec::new();
    let mut found = false;
    for entry in &entries.entries {
        if entry.roster == Roster::Machine {
            continue;
        }
        let mut key = [0; 32];
        hex::decode_to_slice(&entry.device_id, &mut key).ok()?;
        if hex::encode(&crate::approval_registration::fingerprint(&key)[..16]) == target {
            if found {
                return None;
            }
            found = true;
        } else {
            names.push(
                entry
                    .name
                    .as_deref()
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or("one without a name")
                    .into(),
            );
        }
    }
    found.then_some(names)
}

fn connections(names: &[String]) -> Option<String> {
    match names {
        [] => None,
        [one] => Some(format!("Its other connection: {one}")),
        [earlier @ .., last] => Some(format!(
            "Its {} other connections: {}, and {last}",
            names.len(),
            earlier.join(", ")
        )),
    }
}
