//! Deleting the CortexKit account from this app: the order of its steps,
//! what each step shows, and its words. The service's contract is its
//! [account-deletion.md](https://github.com/cortexkit/cortexkit-account). The phone app's
//! Delete account screens say the same
//! words, so a change here must be made there too.
//!
//! The order is fixed. First the page that says what deleting means, then a
//! fresh sign-in made for deleting (the service accepts its proof for five
//! minutes), then the hold and this computer's confirmation, which together
//! send the one request. The request starts the waiting period, and only its
//! reply can offer the Apple step: an account that signs in with Apple may
//! also have the service remove CortexKit from the person's Apple ID.

use std::time::{Duration, Instant};

use chrono::Datelike;
use subc_client_rs::{AppConfirmOutcome, CallError};

use super::desktop::{Asks, Joining, Way};
use crate::clock::Zone;
use crate::gate::{EXPIRY, Gate, Operation, Press};

/// The hold control's key in the window's holds.
pub const HOLD_ID: &str = "desktop-delete-hold";
pub use super::actions::HOLD;

/// A waiting deletion, as its card shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    /// The earliest the deletion can start, in UTC milliseconds.
    pub starts_ms: i64,
    /// When it was asked for.
    pub asked_ms: i64,
    /// The service holds the start until a notice is delivered, so the
    /// time can still move later.
    pub held: bool,
    /// The sign-in the deletion was asked with: `github`, `google`,
    /// `apple`, `email` or `passkey`.
    pub method: String,
}

/// What a read of the deletion, or a cancel's reply, says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Known {
    /// No deletion, and none cancelled lately.
    None,
    Pending(Pending),
    /// Cancelled lately. `org_admin`: the service cancelled it when it was
    /// due to start, because the person is an organization's only admin.
    Cancelled {
        org_admin: bool,
    },
    /// Erasure has started: the account is closed.
    Started,
}

/// The request's outcome, as the steps after it need it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Requested {
    /// The deletion waits. `apple_offered`: the reply offers the Apple step.
    Pending {
        pending: Pending,
        apple_offered: bool,
    },
    /// Erasure started at once; the account is closed.
    Started,
    /// The account was already deleted.
    Deleted,
    /// Deleting would leave an organization without its only admin.
    OrgAdmin,
    /// The service has deletion switched off, or not for this account.
    NotAvailable,
    /// The day's requests for this account are used up.
    TooMany,
    /// The service can't decide now.
    Undecided,
    /// The sign-in's proof was refused: too old, or already used.
    SignInRefused,
    /// The service no longer takes calls from an app this old, so it didn't
    /// take this one.
    AppTooOld,
    /// No answer came back: the request may or may not have arrived.
    NoAnswer,
}

/// Where a request that can be tried again with the same sign-in stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retry {
    Undecided,
    NoAnswer,
    ComputerDeclined,
    ComputerBackoff { until_ms: i64, wait_ms: i64 },
    ComputerUnavailable,
}

/// A card that only says why the deletion can't go ahead, with OK.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    OrgAdmin,
    NotAvailable,
    TooMany,
    ComputerUntrusted,
    AppTooOld,
}

/// Something the waiting card adds under its words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    AppleFailed,
    CancelFailed,
    AppTooOld,
}

/// Where deleting the account stands in this app.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Step {
    /// Nothing is known yet: the first read hasn't answered.
    #[default]
    Unknown,
    /// The row offering deletion under the account line; `cancelled` adds
    /// that a deletion was cancelled.
    Offered {
        cancelled: bool,
    },
    /// What deleting means.
    Page,
    /// "Confirm it's you": the deletion sign-in. Its progress is the
    /// sign-in's own state. `expired`: an earlier one ran out unused.
    SignIn {
        expired: bool,
    },
    /// Signed in: the hold asks this computer to confirm. `retry` explains
    /// why the last confirmation or request did not let the deletion proceed.
    Hold {
        retry: Option<Retry>,
    },
    /// A hold passed the gate; this computer's prompt is still open.
    Confirming,
    /// The request is on its way.
    Sending,
    /// The request's reply offered the Apple step. `signing_in` once the
    /// person chose to sign in with Apple.
    Apple {
        pending: Pending,
        signing_in: bool,
    },
    Waiting {
        pending: Pending,
        cancelling: bool,
        notice: Option<Notice>,
    },
    Ended(End),
    Deleted,
}

impl Step {
    /// What to show once a read of the deletion answers.
    pub fn read(known: Known) -> Self {
        match known {
            Known::None => Self::Offered { cancelled: false },
            Known::Pending(pending) => Self::Waiting {
                pending,
                cancelling: false,
                notice: None,
            },
            Known::Cancelled { org_admin: false } => Self::Offered { cancelled: true },
            Known::Cancelled { org_admin: true } => Self::Ended(End::OrgAdmin),
            Known::Started => Self::Deleted,
        }
    }

    /// What follows the request's reply. The Apple step comes only when the
    /// reply offers it; the waiting period has already started either way.
    pub fn requested(outcome: Requested) -> Self {
        match outcome {
            Requested::Pending {
                pending,
                apple_offered: true,
            } => Self::Apple {
                pending,
                signing_in: false,
            },
            Requested::Pending { pending, .. } => Self::Waiting {
                pending,
                cancelling: false,
                notice: None,
            },
            Requested::Started | Requested::Deleted => Self::Deleted,
            Requested::OrgAdmin => Self::Ended(End::OrgAdmin),
            Requested::NotAvailable => Self::Ended(End::NotAvailable),
            Requested::TooMany => Self::Ended(End::TooMany),
            Requested::AppTooOld => Self::Ended(End::AppTooOld),
            Requested::Undecided => Self::Hold {
                retry: Some(Retry::Undecided),
            },
            Requested::NoAnswer => Self::Hold {
                retry: Some(Retry::NoAnswer),
            },
            Requested::SignInRefused => Self::SignIn { expired: true },
        }
    }

    /// Only a positive answer lets the request go; errors and unrecognised
    /// answers cannot stand in for consent.
    pub fn computer_checked(answer: &Result<AppConfirmOutcome, CallError>, now_ms: i64) -> Self {
        let retry = match answer {
            Ok(AppConfirmOutcome::Confirmed) => return Self::Sending,
            Ok(AppConfirmOutcome::Declined { reason, .. }) if reason == "person" => {
                Retry::ComputerDeclined
            }
            Ok(AppConfirmOutcome::Declined {
                reason,
                retry_after_ms: Some(ms),
            }) if reason == "backoff" => {
                let wait_ms = i64::try_from(*ms).unwrap_or(i64::MAX);
                Retry::ComputerBackoff {
                    until_ms: now_ms.saturating_add(wait_ms),
                    wait_ms,
                }
            }
            Err(CallError::Module(error))
                if error.code == subc_protocol::error_codes::OPERATOR_CARRIER_REQUIRED =>
            {
                return Self::Ended(End::ComputerUntrusted);
            }
            _ => Retry::ComputerUnavailable,
        };
        Self::Hold { retry: Some(retry) }
    }

    /// The hold is absent during the daemon's cooldown.
    pub fn hold_offered(&self, now_ms: i64) -> bool {
        match self {
            Self::Hold {
                retry: Some(Retry::ComputerBackoff { until_ms, .. }),
            } => now_ms >= *until_ms,
            Self::Hold { .. } => true,
            _ => false,
        }
    }

    /// Whether a finished hold may ask this computer to confirm now: only
    /// from the hold step, and only while the deletion sign-in's proof is good.
    pub fn may_send(&self, signed_in_until: Option<Instant>, now: Instant) -> bool {
        matches!(self, Self::Hold { .. }) && signed_in_until.is_some_and(|until| now < until)
    }

    /// Whether the step stands in for the account line, rather than sitting
    /// beside it.
    pub fn replaces_account_line(&self) -> bool {
        matches!(
            self,
            Self::Page
                | Self::SignIn { .. }
                | Self::Hold { .. }
                | Self::Confirming
                | Self::Sending
                | Self::Apple { .. }
                | Self::Ended(_)
                | Self::Deleted
        )
    }
}

/// What a person can press in the deletion's cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// "Delete account…" in the row.
    Open,
    Continue,
    /// "Cancel" before the request: back to the row, sending nothing.
    Close,
    SignInAgain,
    /// The hold that sends the request.
    Hold,
    AppleSignIn,
    SkipApple,
    CancelDeletion,
    /// "OK" on a card that only explains.
    Done,
    /// "Join an account" after the account was deleted.
    Join,
}

/// The input gate's operation for a choice that sends something. The others
/// only move between this app's own cards.
pub fn operation(choice: Choice) -> Option<Operation> {
    let (kind, target) = match choice {
        Choice::Hold => ("account.delete", ""),
        Choice::AppleSignIn => ("account.delete_sign_in", Way::Apple.name()),
        Choice::CancelDeletion => ("account.cancel_deletion", ""),
        _ => return None,
    };
    Some(Operation {
        kind,
        target: target.into(),
        choice: kind.into(),
    })
}

/// The input gate's operation for a press in the deletion sign-in. It names
/// the deletion, so a press meant for joining can't start one, nor the
/// other way round.
pub fn sign_in_operation(action: super::desktop::Action) -> Option<Operation> {
    use super::desktop::Action;
    let (kind, target) = match action {
        Action::Way(way) => ("account.delete_sign_in", way.name()),
        Action::Submit(Asks::Address) => ("account.delete_email_code", ""),
        Action::Submit(Asks::Code) => ("account.delete_verify", ""),
        // A deletion's sign-in never opens a second account.
        Action::SecondAccount | Action::SendAgain(_) | Action::ChangeAddress(_) => return None,
        other => return other.operation(""),
    };
    Some(Operation {
        kind,
        target: target.into(),
        choice: kind.into(),
    })
}

/// How a button in a deletion card looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// Filled: the step's way on.
    Primary,
    /// Bordered.
    Plain,
    /// Bordered, with the danger colour.
    Danger,
    /// Words only.
    Quiet,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Control {
    pub id: &'static str,
    pub label: &'static str,
    pub look: Look,
    pub choice: Choice,
}

const fn control(id: &'static str, label: &'static str, look: Look, choice: Choice) -> Control {
    Control {
        id,
        label,
        look,
        choice,
    }
}

pub const OPEN: Control = control(
    "delete-open",
    "Delete account\u{2026}",
    Look::Danger,
    Choice::Open,
);
pub const CONTINUE: Control = control(
    "delete-continue",
    "Continue",
    Look::Primary,
    Choice::Continue,
);
pub const CLOSE: Control = control("delete-close", "Cancel", Look::Quiet, Choice::Close);
pub const SIGN_IN_AGAIN: Control = control(
    "delete-sign-in-again",
    "Sign in again",
    Look::Plain,
    Choice::SignInAgain,
);
pub const HOLD_BUTTON: Control = control(
    "delete-hold",
    "Hold to delete account",
    Look::Danger,
    Choice::Hold,
);
pub const APPLE: Control = control(
    "delete-apple",
    "Sign in with Apple",
    Look::Plain,
    Choice::AppleSignIn,
);
pub const SKIP: Control = control("delete-skip", "Skip", Look::Quiet, Choice::SkipApple);
pub const CANCEL_DELETION: Control = control(
    "delete-cancel-deletion",
    "Cancel deletion",
    Look::Plain,
    Choice::CancelDeletion,
);
pub const DONE: Control = control("delete-done", "OK", Look::Plain, Choice::Done);
pub const JOIN: Control = control(
    "delete-join",
    "Join an account",
    Look::Primary,
    Choice::Join,
);

/// The words the row offering deletion shows beside its button.
pub const ROW: &str = "Deletes your CortexKit account and what CortexKit keeps for it online.";
pub const NEEDS_UPDATE: &str =
    "Deleting your account here needs a CortexKit update on this computer.";
pub const CANCELLED: &str = "Deletion cancelled.";
pub const CONFIRM_TITLE: &str = crate::panes::computer_check::VERIFY;
pub const HOLD_TITLE: &str = "Deletion starts 48 hours from now.";
pub const APPLE_TITLE: &str = "Also remove CortexKit from your Apple ID?";
pub const WAITING_TITLE: &str = "Your account will be deleted";
/// What a ready hold is called to a screen reader in place of its label, so
/// the person hears that a second activation sends the request.
pub const ASSISTIVE_READY: &str = "Activate again to delete your account";
/// The hold's label while it is held.
pub use super::actions::KEEP_HOLDING;
pub const CANCELLING: &str = "Cancelling\u{2026}";

fn retry_words(retry: Retry, now_ms: i64) -> Option<String> {
    let words = match retry {
        Retry::Undecided => "The account service can’t check this now. Try again in a few minutes.",
        Retry::NoAnswer => {
            "No answer came back, so it isn’t known whether deletion started. Try again to check."
        }
        Retry::ComputerDeclined => "Verifying it’s you didn’t complete. Nothing was deleted.",
        Retry::ComputerBackoff { until_ms, wait_ms } => {
            let left = until_ms.saturating_sub(now_ms).min(wait_ms);
            if left <= 0 {
                return None;
            }
            let minutes = (left as u64).div_ceil(60_000);
            return Some(format!(
                "Declined three times. Try again in {minutes} min. Nothing was deleted."
            ));
        }
        Retry::ComputerUnavailable => {
            "This computer couldn’t ask you to verify it’s you right now. Nothing was deleted."
        }
    };
    Some(words.into())
}

/// One piece of a deletion card, in reading order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// Body text.
    Text(String),
    /// Smaller, quieter text.
    Quiet(String),
    /// Something that went wrong.
    Danger(String),
    Buttons(Vec<Control>),
    /// The sign-in's own steps: its code, field and buttons.
    SignIn,
}

/// A deletion card: its title, and what follows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub title: String,
    pub items: Vec<Item>,
}

fn text(words: &str) -> Item {
    Item::Text(words.into())
}

/// The card a step shows, if it shows one. The row (`Offered`) and the
/// waiting card's account line are drawn beside the account's own line.
/// `sign_in` is the deletion sign-in's own state while one runs.
pub fn card(step: &Step, sign_in: Option<&Joining>, now_ms: i64, zone: Zone) -> Option<Card> {
    use Item::{Buttons, Danger, Quiet};
    let (title, items) = match step {
        Step::Unknown | Step::Offered { .. } => return None,
        Step::Page => (
            "Delete your CortexKit account?".to_owned(),
            vec![
                text(
                    "This deletes your account and everything CortexKit keeps for it online: \
                     sign-ins, devices, notifications, GitHub connections, the computers \
                     CortexKit lends you for builds, and cloud backups.",
                ),
                text(
                    "Nothing is deleted on your computers or on this computer. They are signed \
                     out and keep their data.",
                ),
                text(
                    "If you use cloud backup, move or archive long conversations first. Their \
                     older parts are only in the backup, so afterwards that isn\u{2019}t possible \
                     any more.",
                ),
                text(
                    "What stays: usage and billing records, for 13 months. Packages you \
                     published in the catalog stay, and nothing new can be published under \
                     your name.",
                ),
                text(
                    "It starts 48 hours after you confirm. Every device gets a notice, and you \
                     can cancel from any device or from the email. Once it starts, it can\u{2019}t \
                     be undone. Most of it is gone within minutes, and all of it within 30 days. \
                     An email tells you when your account is gone.",
                ),
                Buttons(vec![CONTINUE, CLOSE]),
            ],
        ),
        Step::SignIn { expired } => (
            CONFIRM_TITLE.to_owned(),
            match sign_in {
                // Still choosing: the card's own words, and a button for each
                // way to sign in.
                None | Some(Joining::Choosing) if !*expired => vec![
                    text(
                        "Sign in again with one of your account\u{2019}s sign-ins. Your browser \
                         opens for it.",
                    ),
                    Item::SignIn,
                    Buttons(vec![CLOSE]),
                ],
                None | Some(Joining::Choosing) => vec![
                    Danger("Your sign-in expired. Sign in again to continue.".into()),
                    Buttons(vec![SIGN_IN_AGAIN, CLOSE]),
                ],
                Some(_) => vec![Item::SignIn],
            },
        ),
        Step::Hold { retry } => (
            HOLD_TITLE.to_owned(),
            retry
                .and_then(|retry| retry_words(retry, now_ms))
                .map(Danger)
                .into_iter()
                .chain([Buttons(if step.hold_offered(now_ms) {
                    vec![HOLD_BUTTON, CLOSE]
                } else {
                    vec![CLOSE]
                })])
                .collect(),
        ),
        Step::Confirming => (
            HOLD_TITLE.to_owned(),
            vec![Quiet(crate::vault_view::CONFIRMATION_WAITING.into())],
        ),
        Step::Sending => (
            HOLD_TITLE.to_owned(),
            vec![Quiet("Asking the account service\u{2026}".into())],
        ),
        Step::Apple { signing_in, .. } => (
            APPLE_TITLE.to_owned(),
            match sign_in.filter(|_| *signing_in) {
                Some(_) => vec![Item::SignIn],
                None => vec![
                    Buttons(vec![APPLE, SKIP]),
                    Quiet(
                        "If you skip, the email tells you how to remove it in your Apple ID \
                         settings."
                            .into(),
                    ),
                ],
            },
        ),
        Step::Waiting {
            pending,
            cancelling,
            notice,
        } => (
            WAITING_TITLE.to_owned(),
            waiting(pending, *cancelling, *notice, now_ms, zone),
        ),
        Step::Ended(end) => {
            let (title, body) = match end {
                End::OrgAdmin => (
                    "Your account can\u{2019}t be deleted yet",
                    "You\u{2019}re the admin of an organization that has other members. \
                     Dissolve the organization or remove its other members first.",
                ),
                End::NotAvailable => (
                    "Deleting your account isn\u{2019}t available yet",
                    "The account service doesn\u{2019}t offer it yet. Nothing was deleted.",
                ),
                End::TooMany => (
                    "Your account can\u{2019}t be deleted yet",
                    "You\u{2019}ve asked to delete this account too many times today. Try again \
                     tomorrow.",
                ),
                End::ComputerUntrusted => (
                    "Deleting your account isn’t available yet",
                    "This copy of Alfonso can’t delete your account. Nothing was deleted.",
                ),
                End::AppTooOld => (
                    "Your account can\u{2019}t be deleted yet",
                    super::desktop::APP_TOO_OLD,
                ),
            };
            (title.to_owned(), vec![text(body), Buttons(vec![DONE])])
        }
        Step::Deleted => (
            "This account was deleted.".to_owned(),
            vec![
                text("This computer keeps its data. Join an account to start a new one."),
                Buttons(vec![JOIN]),
            ],
        ),
    };
    Some(Card { title, items })
}

fn waiting(
    pending: &Pending,
    cancelling: bool,
    notice: Option<Notice>,
    now_ms: i64,
    zone: Zone,
) -> Vec<Item> {
    let starts = when(pending.starts_ms, now_ms, zone);
    let starts = if pending.held {
        format!("Deletion starts {starts} at the earliest. Any device can cancel it.")
    } else {
        format!("Deletion starts {starts}. Any device can cancel it.")
    };
    let asked = format!(
        "Asked with {} on {}.",
        method_name(&pending.method),
        when(pending.asked_ms, now_ms, zone)
    );
    let notice = notice.map(|notice| match notice {
        Notice::AppleFailed => Item::Danger(
            "Apple couldn\u{2019}t be added. Deletion still goes ahead; the email tells you how \
             to remove CortexKit in your Apple ID settings."
                .into(),
        ),
        Notice::CancelFailed => {
            Item::Danger("The deletion couldn\u{2019}t be cancelled. Try again.".into())
        }
        Notice::AppTooOld => Item::Danger(super::desktop::APP_TOO_OLD.into()),
    });
    let cancel = if cancelling {
        Control {
            label: CANCELLING,
            ..CANCEL_DELETION
        }
    } else {
        CANCEL_DELETION
    };
    [text(&starts), Item::Quiet(asked)]
        .into_iter()
        .chain(notice)
        .chain([Item::Buttons(vec![cancel])])
        .collect()
}

/// A sign-in method as the person knows it.
fn method_name(method: &str) -> &str {
    match method {
        "github" => Way::GitHub.name(),
        "google" => Way::Google.name(),
        "apple" => Way::Apple.name(),
        "email" => Way::Email.name(),
        "passkey" => Way::Passkey.name(),
        other => other,
    }
}

/// A day and time on this computer's clock: "Wed 9 Dec at 20:40", with the
/// year when it isn't this year's.
pub fn when(ms: i64, now_ms: i64, zone: Zone) -> String {
    let (Some(at), Some(now)) = (zone.at(ms), zone.at(now_ms)) else {
        return String::new();
    };
    if at.year() == now.year() {
        at.format("%a %-d %b at %H:%M").to_string()
    } else {
        at.format("%a %-d %b %Y at %H:%M").to_string()
    }
}

/// A screen reader's activation of the hold. It has no release, so it can't
/// hold: the first activation only readies the control, and a second one in
/// time passes the input gate with the request's operation.
#[derive(Default, Debug)]
pub struct AssistiveHold(Option<Instant>);

/// What one screen-reader activation of the hold does.
#[derive(Debug, PartialEq, Eq)]
pub enum Activation {
    /// Nothing: the gate doesn't count this activation, or the request
    /// can't be sent now.
    Ignored,
    /// The hold is ready and says so; nothing is sent.
    Ready,
    /// The second activation: the gate has taken the request's operation,
    /// and the caller sends it.
    Send,
}

/// How long the hold stays ready after a first activation: as long as the
/// gate keeps an authorization, so a screen reader has time to speak the
/// new label before the person acts on it.
pub const READY_FOR: Duration = EXPIRY;

impl AssistiveHold {
    pub fn ready(&self, now: Instant) -> bool {
        self.0.is_some_and(|until| now < until)
    }

    pub fn clear(&mut self) {
        self.0 = None;
    }

    /// Whether a readiness is held whose time has run out.
    pub fn expired(&self, now: Instant) -> bool {
        self.0.is_some_and(|until| now >= until)
    }

    /// A screen reader activated the hold. `can_send` is whether a finished
    /// hold could send the request now.
    pub fn activate(&mut self, can_send: bool, gate: &mut Gate, now: Instant) -> Activation {
        if !can_send || gate.check_press(Press::Assistive, now).is_err() {
            return Activation::Ignored;
        }
        if !self.ready(now) {
            self.0 = Some(now + READY_FOR);
            return Activation::Ready;
        }
        let operation = operation(Choice::Hold).expect("the hold sends");
        if gate.press(&operation, Press::Assistive, now).is_err() {
            return Activation::Ignored;
        }
        self.clear();
        Activation::Send
    }
}

#[cfg(test)]
mod tests;
