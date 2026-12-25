//! Which Macs can offer a passkey, and what to do with each sheet's reply.

use alfonso_core::sign_ins::passkey_file::Made;
use alfonso_core::wire::recovery::passkey::PrfOutput;

const RECOVERY_DOMAIN: &str = "webcredentials:recovery.cortexkit.io";

pub(super) fn can_offer(os_major: isize, associated_domains: &[&str]) -> bool {
    os_major >= 15 && associated_domains.contains(&RECOVERY_DOMAIN)
}

pub(super) struct Credential {
    pub id: Vec<u8>,
    pub first: Option<PrfOutput>,
}

pub(super) enum Failure {
    Cancelled,
    Failed(String),
}

impl From<Failure> for Made {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Cancelled => Self::Cancelled,
            Failure::Failed(reason) => Self::Failed(reason),
        }
    }
}

pub(super) enum Registration {
    Assert(Vec<u8>),
    Finish(Made),
}

pub(super) fn registered(reply: Result<Credential, Failure>) -> Registration {
    match reply {
        Ok(Credential { id, first: None }) => Registration::Assert(id),
        Ok(Credential {
            id,
            first: Some(prf_output),
        }) => Registration::Finish(Made::Made {
            credential_id: id,
            prf_output,
        }),
        Err(failure) => Registration::Finish(failure.into()),
    }
}

pub(super) fn asserted(expected: &[u8], reply: Result<Credential, Failure>) -> Made {
    match reply {
        Ok(credential) if credential.id != expected => {
            Made::Failed("Assertion returned a different passkey than the one just made".into())
        }
        Ok(Credential { first: None, .. }) => Made::NoPrf,
        Ok(Credential {
            id,
            first: Some(prf_output),
        }) => Made::Made {
            credential_id: id,
            prf_output,
        },
        Err(failure) => failure.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &[u8] = &[1, 2, 3];

    fn credential(has_prf: bool) -> Result<Credential, Failure> {
        Ok(Credential {
            id: ID.to_vec(),
            first: has_prf.then(|| PrfOutput::new(vec![42; 32]).unwrap()),
        })
    }

    #[test]
    fn requires_the_signed_recovery_domain() {
        assert!(can_offer(15, &["applinks:example.net", RECOVERY_DOMAIN]));
        assert!(
            !can_offer(15, &[]),
            "an app without the signed entitlement must not offer a passkey"
        );
        assert!(!can_offer(
            15,
            &[
                "applinks:recovery.cortexkit.io",
                "webcredentials:*.cortexkit.io"
            ]
        ));
    }

    #[test]
    fn offered_starting_with_macos_15() {
        assert!(!can_offer(14, &[RECOVERY_DOMAIN]));
        assert!(can_offer(15, &[RECOVERY_DOMAIN]));
        assert!(can_offer(26, &[RECOVERY_DOMAIN]));
    }

    #[test]
    fn registration_with_prf_finishes_without_asserting() {
        assert!(matches!(
            registered(credential(true)),
            Registration::Finish(Made::Made { credential_id, .. }) if credential_id == ID
        ));
    }

    #[test]
    fn registration_without_prf_asserts_only_the_new_passkey() {
        assert!(matches!(registered(credential(false)), Registration::Assert(id) if id == ID));
    }

    #[test]
    fn cancelling_registration_never_asserts() {
        assert!(matches!(
            registered(Err(Failure::Cancelled)),
            Registration::Finish(Made::Cancelled)
        ));
    }

    #[test]
    fn registration_error_never_asserts() {
        assert!(matches!(
            registered(Err(Failure::Failed("register error".into()))),
            Registration::Finish(Made::Failed(reason)) if reason == "register error"
        ));
    }

    #[test]
    fn assertion_finishes_with_prf_or_reports_unsupported() {
        assert!(
            matches!(asserted(ID, credential(true)), Made::Made { credential_id, .. } if credential_id == ID)
        );
        assert!(matches!(asserted(ID, credential(false)), Made::NoPrf));
        assert!(matches!(asserted(&[7], credential(true)), Made::Failed(_)));
    }

    #[test]
    fn assertion_cancel_and_error_are_distinct() {
        assert!(matches!(
            asserted(ID, Err(Failure::Cancelled)),
            Made::Cancelled
        ));
        assert!(matches!(
            asserted(ID, Err(Failure::Failed("assert error".into()))),
            Made::Failed(reason) if reason == "assert error"
        ));
    }
}
