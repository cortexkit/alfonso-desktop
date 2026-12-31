//! Shared account-driver facts for the desktop device.

use std::sync::Arc;

use cortexkit_fed_client::AppVersion;
use unicode_normalization::UnicodeNormalization;

use crate::login::{LoginError, LoginStatus};
use crate::{
    EnrollmentEnd, FedRuntime, FedStore, JoinPlatform, KeyListCall, PairingStatus, PublicKey,
    RuntimeError,
};

/// Both desktop front ends enroll and pair against the same control service.
/// `key_list` asks the CortexKit service on this computer for the list that
/// proves an account's signing key.
pub fn runtime(
    store: FedStore,
    key_list: KeyListCall,
    version: &str,
    build: &str,
) -> Arc<FedRuntime> {
    let app_version = match AppVersion::new(version, build) {
        Ok(version) => Some(version),
        Err(error) => {
            tracing::warn!(%error, "App version will not be sent to paired computers");
            None
        }
    };
    Arc::new(FedRuntime::new(
        "https://rdv.cortexkit.io".into(),
        Arc::new(store),
        key_list,
        app_version,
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
    const PREFIX: &str = "Alfonso on ";
    const MAX_BYTES: usize = 256;
    let Some(computer) = computer else {
        return "Alfonso Desktop".into();
    };
    let name: String = computer
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .nfc()
        .collect();
    let name = name.trim();
    if name.is_empty() {
        return "Alfonso Desktop".into();
    }
    // The limit counts UTF-8 bytes after composing the name, including the prefix.
    let end = name.floor_char_boundary(MAX_BYTES - PREFIX.len());
    format!("{PREFIX}{}", name[..end].trim_end())
}

/// A name from the operating system when Connected Devices hasn't given one.
pub fn system_computer_name() -> Option<String> {
    let name = gethostname::gethostname().to_string_lossy().into_owned();
    (!name.trim().is_empty()).then_some(name)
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
        // An earlier mail to this address came back.
        LoginError::Refused { code, .. } if code.as_deref() == Some("email_undeliverable") => {
            "We can\u{2019}t send email to this address. Check the spelling, or sign in another way."
                .into()
        }
        LoginError::Refused { .. } => "The account service refused the sign-in.".into(),
        LoginError::NotAnAddress => "That doesn’t look like an email address.".into(),
        LoginError::AddressHasAccount { .. } => {
            "This address already has a CortexKit account.".into()
        }
    }
}

pub fn refusal_words(error: &RuntimeError) -> String {
    match error {
        RuntimeError::SignInExpired => {
            "The sign-in ran out of time before the request went out. Sign in again.".into()
        }
        RuntimeError::EnrollmentRefused | RuntimeError::EnrollmentRefusedRetry(_) => {
            "Your account refused this desktop’s request.".into()
        }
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
        RuntimeError::AccountBeingDeleted => {
            "This account is being deleted, so nothing can join it. Cancel the deletion on one \
             of its devices or with the link in its email, or sign in with another address."
                .into()
        }
        RuntimeError::AccountDeleted => {
            "This account was deleted, so nothing can join it any more.".into()
        }
        RuntimeError::UnknownOutcome => {
            "No answer came back, so it isn’t known whether it went through. This card \
             shows what the account says next."
                .into()
        }
        RuntimeError::AccountKeyUnproven => crate::runtime::ACCOUNT_KEY_UNPROVEN_WORDS.into(),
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

/// Why the proxy set on this computer is keeping the app from the account.
pub fn proxy_fault_words(fault: crate::AccountProxyFault) -> &'static str {
    use crate::AccountProxyFault as F;
    match fault {
        F::Unreachable => "Alfonso can’t reach the proxy that’s set on this computer.",
        F::Refused => {
            "The proxy that’s set on this computer doesn’t let Alfonso reach your account."
        }
        F::WantsSignIn => {
            "The proxy that’s set on this computer wants a sign-in that Alfonso doesn’t have."
        }
        F::Unusable => {
            "The proxy that’s set on this computer can’t be used. Check it in this computer’s network settings."
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_computer_name_with_a_line_break_fits_the_service_limit() {
        let computer = format!("Lab\n{}", "é".repeat(196));
        let name = device_name(Some(&computer));
        assert_eq!(name, format!("Alfonso on Lab {}", "é".repeat(120)));
        assert_eq!(name.len(), 255);
        assert_eq!(device_name(Some("Cafe\u{301}")), "Alfonso on Café");
        assert_eq!(device_name(Some("\r\n\t")), "Alfonso Desktop");
    }
}
