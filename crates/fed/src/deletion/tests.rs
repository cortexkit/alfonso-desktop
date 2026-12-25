//! Every case in the pinned account-deletion samples, read the way this app
//! reads it, or named as another client's with the reason.

use super::samples::{self, Route};
use super::*;

/// Cases of the pinned set that this desktop never receives, by name prefix
/// or name, with whose they are.
const OTHER_CLIENTS: &[(&str, &str)] = &[
    (
        "computer-",
        "a computer's own deletion routes, used by `ck account`",
    ),
    ("machine-", "a computer's token and account routes"),
    ("relay-permit-", "a computer's relay permit routes"),
    (
        "usage-limits-",
        "the usage route, which this app doesn't call",
    ),
    (
        "link-deletion-pending-",
        "linking accounts, which this app doesn't do",
    ),
    (
        "org-create-",
        "creating an organization, which this app doesn't do",
    ),
];

/// Refusals that fed-client's enrollment, pairing, renewal and control
/// clients read on this app's behalf. A deleted account among them reaches
/// the app as `TerminalReason::AccountDeleted`, which the app treats like
/// any other deleted-account answer; a waiting deletion refuses joining.
const FED_CLIENT_READS: &[&str] = &[
    "enroll-",
    "pair-",
    "control-connect-",
    "renewal-",
    "enrollment-",
];

fn expect_view(view: &DeletionView, state: DeletionState) {
    assert_eq!(view.state, state, "{view:?}");
    assert_eq!(view.validate(), Ok(()));
}

#[test]
fn every_account_deletion_sample_is_read_or_named_as_another_clients() {
    use AppleRevocation::{None as NoApple, Offered, Ready};
    use DeletionError::*;
    use DeletionState::{Cancelled, Erasing, Pending};

    let mut read = 0;
    for text in [samples::ACCOUNT, samples::RENDEZVOUS] {
        for case in samples::file(text).cases {
            let name = case.name.as_str();
            if let Some(request) = &case.request
                && let Some(route) = Route::of(request)
            {
                read += 1;
                match (route, name) {
                    (Route::Request, "request-pending" | "request-repeat-same-attestation") => {
                        let reply = samples::request(name).unwrap();
                        assert_eq!(reply.status, DeletionRequestStatus::Pending);
                        assert_eq!(reply.apple_revocation, Offered, "{name}");
                        expect_view(&reply.deletion, Pending);
                        assert_eq!(
                            reply.deletion.automatic_hold,
                            Some(DeletionHold::CoverageIncomplete)
                        );
                    }
                    (Route::Request, "request-apple-second-call") => {
                        let reply = samples::request(name).unwrap();
                        assert_eq!(reply.apple_revocation, Ready);
                        // Attaching Apple leaves the deletion as it was.
                        assert_eq!(
                            reply.deletion,
                            samples::request("request-pending").unwrap().deletion
                        );
                    }
                    (Route::Request, "computer-deletion-request") => {
                        // Recorded from a computer's account; the reply has the
                        // same shape as this app's.
                        expect_view(&samples::request(name).unwrap().deletion, Pending);
                    }
                    (Route::Request, "request-erasing") => {
                        let reply = samples::request(name).unwrap();
                        assert_eq!(reply.status, DeletionRequestStatus::Erasing);
                        assert_eq!(reply.apple_revocation, NoApple);
                        expect_view(&reply.deletion, Erasing);
                    }
                    (Route::Request, "request-org-admin-required") => assert_eq!(
                        samples::request(name).unwrap_err(),
                        OrgAdminRequired {
                            orgs: vec!["01KDY02188DE1E710000000010".into()]
                        }
                    ),
                    (Route::Request, "request-approval-unavailable") => assert_eq!(
                        samples::request(name).unwrap_err(),
                        ApprovalUnavailable { retry_after_s: 60 }
                    ),
                    (Route::Request, "request-step-up-required") => {
                        assert_eq!(samples::request(name).unwrap_err(), StepUpRequired)
                    }
                    (Route::Request, "request-rate-limited") => assert_eq!(
                        samples::request(name).unwrap_err(),
                        RateLimited {
                            retry_after_s: 75355
                        }
                    ),
                    (Route::Request, "request-account-deleted") => assert_eq!(
                        samples::request(name).unwrap_err(),
                        Terminal(TerminalReason::AccountDeleted)
                    ),
                    (Route::Read, "person-read-pending") => {
                        let reply = samples::read(name).unwrap();
                        expect_view(reply.deletion.as_ref().unwrap(), Pending);
                        assert_eq!(reply.apple_revocation, Ready);
                    }
                    (Route::Read, "person-read-cancelled") => {
                        let reply = samples::read(name).unwrap();
                        let view = reply.deletion.unwrap();
                        expect_view(&view, Cancelled);
                        assert_eq!(view.cancel_reason.as_deref(), Some("requested"));
                        assert_eq!(reply.apple_revocation, NoApple);
                    }
                    (Route::Read, "person-read-null") => {
                        let reply = samples::read(name).unwrap();
                        assert_eq!((reply.deletion, reply.apple_revocation), (None, NoApple));
                    }
                    (Route::Read, "person-read-account-deleted") => assert_eq!(
                        samples::read(name).unwrap_err(),
                        Terminal(TerminalReason::AccountDeleted)
                    ),
                    (
                        Route::Cancel | Route::DeviceCancel,
                        "person-cancel-pending" | "device-cancel-pending",
                    ) => {
                        let view = samples::cancel(name).unwrap();
                        expect_view(&view, Cancelled);
                        assert_eq!(view.cancel_reason.as_deref(), Some("requested"));
                    }
                    (
                        Route::Cancel | Route::DeviceCancel,
                        "person-cancel-cancelled"
                        | "person-cancel-null"
                        | "device-cancel-null"
                        | "device-cancel-cancelled",
                    ) => assert_eq!(samples::cancel(name).unwrap_err(), DeletionNotFound),
                    (Route::DeviceRead, "device-read-null") => {
                        assert_eq!(samples::device_read(name).unwrap(), None)
                    }
                    (Route::DeviceRead, "device-read-pending") => {
                        expect_view(&samples::device_read(name).unwrap().unwrap(), Pending)
                    }
                    (Route::DeviceRead, "device-read-cancelled") => {
                        expect_view(&samples::device_read(name).unwrap().unwrap(), Cancelled)
                    }
                    _ => panic!("{name}: a {route:?} sample this test doesn't know"),
                }
                continue;
            }
            match name {
                "completed-poll" | "completed-verify" => {
                    let sign_in = samples::sign_in(name);
                    assert!(sign_in.deadline() > sign_in.received_at());
                }
                "account_deletion_pending" | "account_deletion_resolved" => {
                    // The signed notices go only to a device that declares the
                    // deletion capability, which this app doesn't yet; they
                    // still decode as the service's own messages.
                    let body = case.body.as_deref().unwrap();
                    fed_core::rdv::parse_server_message(body.as_bytes()).unwrap();
                }
                "account_deletion_ack" => {
                    let body = case.body.as_deref().unwrap();
                    fed_core::rdv::parse_client_message(body.as_bytes()).unwrap();
                }
                _ if FED_CLIENT_READS
                    .iter()
                    .any(|prefix| name.starts_with(prefix)) =>
                {
                    let reply = case.reply.as_ref().unwrap();
                    let code = match reply.status {
                        403 => {
                            assert_eq!(
                                samples::refusal(Route::Read, reply),
                                Terminal(TerminalReason::AccountDeleted),
                                "{name}"
                            );
                            continue;
                        }
                        409 => "account_deletion_pending",
                        status => panic!("{name}: unexpected status {status}"),
                    };
                    assert_eq!(reply.body, format!("{{\"error\":\"{code}\"}}"), "{name}");
                }
                _ => assert!(
                    OTHER_CLIENTS
                        .iter()
                        .any(|(prefix, _)| name.starts_with(prefix)),
                    "{name} is neither read by this app nor named as another client's"
                ),
            }
        }
    }
    assert_eq!(read, 23, "the deletion route samples this app reads");

    // The catalog's claims and the build servers' heartbeats are other
    // services' clients entirely; their files still decode.
    for text in [samples::CATALOG, samples::RUNNERS] {
        let file = samples::file(text);
        assert!(!file.cases.is_empty());
        assert!(file.cases.iter().all(|case| case.reply.is_some()));
    }
}

#[test]
fn the_made_up_switched_off_reply_reads_as_not_available() {
    assert_eq!(
        samples::made_up_switched_off().unwrap_err(),
        DeletionError::Unavailable
    );
}

#[test]
fn a_deletion_sign_in_lasts_five_minutes_from_its_reply() {
    let received = Instant::now();
    let sign_in = samples::sign_in("completed-verify").received(received);
    assert_eq!(sign_in.deadline(), received + Duration::from_secs(300));
}

#[test]
fn a_join_reply_is_not_a_deletion_sign_in() {
    // An ordinary sign-in's completion carries a sign-in context, not the
    // deletion attestation, and must not pass for one.
    let join = br#"{"status":"complete","account_jwt":"a.b.c","signin_context":"d.e.f"}"#;
    assert_eq!(
        DeletionSignIn::parse(join, Instant::now()).unwrap_err(),
        DeletionError::InvalidReply
    );
}
