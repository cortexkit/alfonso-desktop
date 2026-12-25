//! Shared account-driver facts for the desktop device.

use std::sync::Arc;

use crate::login::{LoginError, LoginStatus};
use crate::{
    EnrollmentEnd, FedRuntime, FedStore, JoinPlatform, PairingStatus, PublicKey, RuntimeError,
};

/// Both desktop front ends enroll and pair against the same control service.
pub fn runtime(store: FedStore) -> Arc<FedRuntime> {
    Arc::new(FedRuntime::new(
        "https://rdv.cortexkit.io".into(),
        Arc::new(store),
    ))
}

pub fn platform() -> JoinPlatform {
    if cfg!(target_os = "macos") {
        JoinPlatform::MacOs
    } else if cfg!(target_os = "windows") {
        JoinPlatform::Windows
    } else {
        JoinPlatform::Linux
    }
}

/// How the account lists the app on this computer.
pub fn device_name(computer: Option<&str>) -> String {
    match computer {
        Some(name) => format!("Alfonso on {name}"),
        None => "Alfonso Desktop".into(),
    }
}

/// Recheck the saved attempt with the computer with this key, never recreate
/// or resend it.
pub async fn check_again(
    runtime: &FedRuntime,
    target: PublicKey,
) -> Result<Option<PairingStatus>, RuntimeError> {
    match runtime.receipt(target).await? {
        Some(receipt) => runtime.status(receipt.key, receipt.attempt).await.map(Some),
        None => Ok(None),
    }
}

pub fn expired_words() -> String {
    "The sign-in ran out of time. Start again.".into()
}

pub fn status_words<C>(status: &LoginStatus<C>) -> String {
    match status {
        LoginStatus::Expired => expired_words(),
        LoginStatus::Denied => "The sign-in was turned down.".into(),
        LoginStatus::ProviderError => {
            "The sign-in provider had a problem. Try again, or choose another way.".into()
        }
        LoginStatus::TooManyAttempts => "Too many wrong codes. Start the sign-in again.".into(),
        LoginStatus::Invalid => "That code isn’t right.".into(),
        LoginStatus::Unknown(_) | LoginStatus::Pending | LoginStatus::SlowDown => {
            "The account service gave an answer this app doesn’t know.".into()
        }
        LoginStatus::Complete(_) => String::new(),
    }
}

pub fn login_words(error: &LoginError) -> String {
    match error {
        LoginError::Transport => "The account service can’t be reached right now.".into(),
        LoginError::InvalidReply => {
            "The account service sent an answer this app can’t read.".into()
        }
        LoginError::RateLimited { .. } => {
            "Too many sign-ins were started. Wait a while, then try again.".into()
        }
        LoginError::Refused { .. } => "The account service refused the sign-in.".into(),
    }
}

pub fn refusal_words(error: &RuntimeError) -> String {
    match error {
        RuntimeError::SignInExpired => {
            "The sign-in ran out of time before the request went out. Sign in again.".into()
        }
        RuntimeError::EnrollmentRefused => "Your account refused this desktop’s request.".into(),
        RuntimeError::EnrolledElsewhere => {
            "This computer still belongs to another account. Remove it there first, then sign in \
             here again."
                .into()
        }
        RuntimeError::AccountFull => {
            "Your account has no room for another device. Remove one you don’t use, then sign in \
             again."
                .into()
        }
        RuntimeError::UnknownOutcome => {
            "No answer came back, so it isn’t known whether it went through. This card \
             shows what the account says next."
                .into()
        }
        RuntimeError::IncompleteLeave(_) => {
            "Leaving didn’t finish. Leave again to finish it.".into()
        }
        RuntimeError::LeaveMarkerWriteFailed => {
            "Leaving couldn’t start, so nothing was removed.".into()
        }
        RuntimeError::Unavailable => "This app can’t read its saved account details.".into(),
        RuntimeError::Busy => "Another pairing or account change is under way.".into(),
        RuntimeError::PairingTargetUnavailable => {
            "That computer has no way to be reached for pairing right now.".into()
        }
        other => other.to_string(),
    }
}

pub fn ended_words(end: EnrollmentEnd) -> &'static str {
    match end {
        EnrollmentEnd::Denied => "The last request was turned down.",
        EnrollmentEnd::Withdrawn => "The last request was cancelled.",
        EnrollmentEnd::Unconfirmed => {
            "It isn’t known whether the request was withdrawn. Check the list of devices in \
             Alfonso on your phone or on another computer."
        }
        EnrollmentEnd::KeyLost => {
            "This join can’t be finished, because part of its key is gone from the system’s key \
             store. Start again."
        }
    }
}
