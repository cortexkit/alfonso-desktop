use std::time::{Duration, Instant};

use alfonso_core::panes::computers::desktop::Joining;

use super::{
    Driver, Event, NAME_WAIT, OlderSide, RuntimeError, RuntimeState, StoppedJoin, join_name,
};
use crate::screen_tests::{labelled, top_of, window_of};

mod pairings;

#[test]
fn email_code_rate_limit_keeps_the_first_handle_until_a_replacement_arrives() {
    use super::{Started, Way, deletion::Answer};
    let mut driver = Driver::for_test(RuntimeState::NotJoined { reason: None });
    let mut replies = ["first", "", "second"].into_iter();
    driver.deletion_calls(move |_| {
        Answer::Started(Ok(match replies.next().unwrap() {
            "" => Started::RateLimited,
            handle => Started::Browser {
                handle: handle.into(),
                page: None,
            },
        }))
    });
    let address = "sample@example.test";
    let deliver = |driver: &mut Driver| {
        let answer = driver.queued.get_mut().pop_front().unwrap();
        driver.apply(answer, None);
    };
    driver.sign_in(Way::Email, Some(address.into()));
    deliver(&mut driver);
    let first = driver.email_attempt().unwrap();
    driver.send_again(address.into());
    assert_eq!(driver.email_attempt(), None);
    deliver(&mut driver);
    assert_eq!(driver.handle.as_deref(), Some("first"));
    assert!(driver.card_refusal().unwrap().contains("previous code"));
    assert_ne!(driver.email_attempt().unwrap(), first);
    driver.send_again(address.into());
    deliver(&mut driver);
    assert_eq!(driver.handle.as_deref(), Some("second"));
    assert!(driver.card_refusal().is_none());
    driver.change_address();
    assert_eq!(driver.handle, None);
    driver.apply(Event::Invalid(first, Way::Email), None);
    assert_eq!(driver.sign_in, Some(Joining::EmailAddress));
}

#[test]
fn computers_account_area_draws_join_or_unreadable_details_from_startup_state() {
    for (state, join) in [
        (RuntimeState::NotJoined { reason: None }, true),
        (RuntimeState::Unavailable, false),
    ] {
        let mut rt = window_of((1200., 1100.));
        rt.update(|s, _| {
            crate::live_computers_scene(s);
            s.panes.computers.account = Driver::for_test(state);
        });
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            rt.frame(0.);
            let join_shown = labelled(&rt, "Join your account").is_some();
            let unreadable_shown = top_of(&rt, "Account details can’t be read").is_some();
            if join_shown == join && unreadable_shown != join {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "wrong account card at startup (expected Join: {join})"
            );
        }
    }
}

/// Every reason the account library gives for an attempt ending unpaired
/// maps to words, and only a computer turning the app away reads as a
/// refusal: time running out, a broken connection and a failure on this
/// computer each say so instead.
#[test]
fn every_reason_an_attempt_ended_unpaired_has_its_own_words() {
    use alfonso_core::panes::computers::desktop::Unpaired;
    use alfonso_fed::{
        NotGrantedReason, PairingFailure as F, PairingStartError as S, ProviderError,
    };

    use super::unpaired;

    let ended = |failure| unpaired(NotGrantedReason::Ended(failure));
    for failure in [
        F::ClassNotAllowed,
        F::Declined,
        F::PeerRefused,
        F::NotAdmitted,
    ] {
        assert_eq!(ended(failure), Unpaired::Refused, "{failure:?}");
    }
    assert_eq!(ended(F::Expired), Unpaired::Expired);
    assert_eq!(ended(F::Transport), Unpaired::Unreachable);
    assert_eq!(ended(F::WrongTarget), Unpaired::WrongComputer);
    for failure in [
        F::Store,
        F::Provider(ProviderError::Unavailable),
        F::Protocol,
        F::Entropy,
    ] {
        assert_eq!(ended(failure), Unpaired::Failed, "{failure:?}");
    }
    // A start that failed never reached the target, so it never reads as
    // the target's answer.
    for start in [S::Busy, S::OwnKey, S::Entropy, S::Stopped, S::Store] {
        assert_eq!(
            unpaired(NotGrantedReason::NotStarted(start)),
            Unpaired::Failed,
            "{start:?}"
        );
    }
}

/// Coming back to the app after a pause has the connections checked once. Going
/// from one of its windows to another isn't a pause, however long the first
/// one was used.
#[test]
fn only_a_pause_in_the_background_has_the_connections_checked() {
    let start = Instant::now();
    let at = |seconds| start + Duration::from_secs(seconds);
    let mut account = Driver::for_test(RuntimeState::NotJoined { reason: None });
    for (front, seconds, checks) in [
        (true, 0, 0),
        (false, 100, 0),
        (true, 101, 0),
        (false, 200, 0),
        (false, 205, 0),
        (true, 210, 1),
        (true, 900, 1),
    ] {
        account.front(front, at(seconds));
        assert_eq!(account.checks.get(), checks, "{seconds}");
    }
}

#[test]
fn the_account_is_told_when_the_last_window_leaves_the_front_and_one_returns() {
    let mut rt = window_of((1200., 900.));
    rt.window_focus(true);
    rt.frame(0.);
    let checks =
        |rt: &rune::Runtime<crate::state::App>| rt.state.panes.computers.account.checks.get();
    for (away, expected) in [(1., 0), (11., 1)] {
        rt.window_focus(false);
        rt.frame(0.);
        rt.update(|s, _| s.gate_clock += away);
        rt.window_focus(true);
        rt.frame(0.);
        assert_eq!(checks(&rt), expected, "after {away} seconds");
    }
}

const TOO_OLD: &str = "This Alfonso is too old for your CortexKit account. Update Alfonso.";

fn joined() -> RuntimeState {
    RuntimeState::Joined {
        device_list_revision: 1,
        pairing: None,
    }
}

#[test]
fn the_local_watch_restores_option_grants_after_the_paired_setup_is_read_back() {
    use alfonso_core::approval_registration::{
        Action, ApprovalKey, Keys, Pairing, Permission, Slot,
    };
    use alfonso_core::wire::computers::{Device, Inventory};
    use alfonso_core::wire::consent::Features;
    use alfonso_core::wire::paired_approval::PairingFacts;
    use alfonso_core::wire::paired_approval::registration::{
        ApprovalPublicKey, Eligibility, RegisteredFacts, StatusObservation, StatusReply,
    };
    use sha2::{Digest, Sha256};

    let mut rt = window_of((1200., 800.));
    let (watch, requested) = tokio::sync::watch::channel(Features::default());
    rt.update(|s, _| {
        s.data.settings_cards_follow(watch);
        let observe = |s: &mut crate::state::App| {
            super::observe_shared_permissions(s);
            (
                requested.borrow().option_grants,
                requested.borrow().revision,
            )
        };
        s.data.computers.inventory = Some(Inventory {
            devices: vec![Device {
                fingerprint: "studio".into(),
                class: "computer".into(),
                ..Device::default()
            }],
            ..Inventory::default()
        });
        assert_eq!(observe(s), (false, 0), "enrollment is not known");
        s.panes.computers.account = Driver::for_test(joined());
        assert_eq!(observe(s), (false, 0), "joined but not paired");

        let device_key = [7; 32];
        let pairing = Pairing {
            computer: "studio".into(),
            remote_static_key: "studio-key".into(),
            pairing_id: "pair".into(),
            device_key,
        };
        let identity = PairingFacts {
            computer: pairing.remote_static_key.clone(),
            pairing_id: pairing.pairing_id.clone(),
            device_fingerprint: hex::encode(&Sha256::digest(device_key)[..16]),
        };
        let registration = &mut s.data.approval_keys.registration;
        registration.pair(pairing);
        registration.observe_links([("studio", 1)]);
        registration.observe_fresh_status(
            "studio",
            1,
            &Ok(StatusObservation {
                reply: StatusReply::None(identity.clone()),
                eligibility: Eligibility::Unverified,
            }),
        );
        s.panes
            .computers
            .account
            .paired_for_test(vec!["studio".into()]);
        assert_eq!(
            observe(s),
            (false, 0),
            "paired, but no key registered there"
        );

        let registration = &mut s.data.approval_keys.registration;
        let Some(Action::ReadStatus(ticket, _)) = registration.check_again("studio") else {
            panic!("a status read")
        };
        assert_eq!(registration.permission("studio"), Some(Permission::Reading));
        assert_eq!(
            observe(s),
            (false, 0),
            "a read in flight does not erase the last answer"
        );

        // Only the recorded key identity is used here; nothing is signed.
        let mut public = [0; 65];
        public[0] = 4;
        let key = ApprovalKey::from_public(ApprovalPublicKey::P256(&public)).unwrap();
        let fingerprint = hex::encode(key.fingerprint());
        let registration = &mut s.data.approval_keys.registration;
        registration.observe_keys(Keys {
            approval: Slot::Found(key),
            deposit: Slot::Missing,
        });
        let _ = registration.status_finished(
            &ticket,
            Ok(StatusObservation {
                reply: StatusReply::Registered(RegisteredFacts {
                    pairing: identity,
                    approval_key_fingerprint: fingerprint,
                }),
                eligibility: Eligibility::Eligible { since_ms: 100 },
            }),
        );
        assert_eq!(
            observe(s),
            (true, 1),
            "the setup read confirmed the key counts"
        );
        s.panes.computers.account = Driver::for_test(RuntimeState::NotJoined { reason: None });
        assert_eq!(observe(s), (false, 2), "Alfonso left the account");
    });
}

fn pending() -> RuntimeState {
    RuntimeState::Pending(alfonso_fed::PendingApproval {
        account_id: "01K00000000000000000000AA1".into(),
        enrollment_id: "01ARZ3NDEKTSV4RRFFQ69G5FAW".into(),
        fingerprint: "ab".repeat(32),
        code: Some("877037854794".into()),
        activate_after_ms: None,
        expires_at: None,
        next_poll_at: None,
    })
}

#[tokio::test]
async fn desktop_account_uses_the_computer_name_read_before_sending() {
    let mut account = Driver::default();
    let name = account.wait_for_name(Some("Birch"));
    let until = tokio::time::Instant::now() + NAME_WAIT;
    assert_eq!(
        join_name(name, until, async { panic!("no system name needed") }).await,
        "Alfonso on Birch"
    );
}

#[tokio::test]
async fn desktop_account_uses_the_computer_name_read_during_the_wait() {
    let mut account = Driver::default();
    let name = account.wait_for_name(None);
    let until = tokio::time::Instant::now() + NAME_WAIT;
    let waiting = join_name(name, until, async { panic!("no system name needed") });
    tokio::pin!(waiting);
    assert!(
        std::future::poll_fn(|cx| std::task::Poll::Ready(waiting.as_mut().poll(cx).is_pending()))
            .await
    );
    account.offer_name(Some("Alder"));
    assert_eq!(waiting.await, "Alfonso on Alder");
}

#[tokio::test]
async fn desktop_account_times_out_to_the_system_name_then_the_generic_name() {
    for (system, expected) in [(Some("pine"), "Alfonso on pine"), (None, "Alfonso Desktop")] {
        let mut account = Driver::default();
        let name = account.wait_for_name(None);
        assert_eq!(
            join_name(name, tokio::time::Instant::now(), async {
                system.map(str::to_owned)
            })
            .await,
            expected
        );
        assert!(!account.needs_name());
    }
}

fn state(state: RuntimeState) -> Event {
    Event::State(state, None, Vec::new(), Vec::new())
}

/// Applies `events` as the window's poll does.
fn hear(account: &mut Driver, events: impl IntoIterator<Item = Event>) {
    account.queued.get_mut().extend(events);
    while let Some(event) = account.next_event() {
        account.apply(event, None);
    }
}

/// While there is no common version, the joined card says who needs the
/// update in the place of the account's computers. The app stays joined.
#[test]
fn desktop_account_too_old_is_said_on_the_card_and_never_signs_out() {
    let mut account = Driver::for_test(joined());
    let list = account.joining(None);
    for (older, words) in [
        (OlderSide::Us, TOO_OLD),
        (
            OlderSide::Them,
            "The account service is being updated. Alfonso tries again by itself.",
        ),
    ] {
        hear(&mut account, [Event::TooOld(Some(older))]);
        assert_eq!(
            account.joining(None),
            Some(Joining::Joined {
                computers: Some(Err(words.into()))
            })
        );
        assert_eq!(account.refusal, None);
    }
    hear(&mut account, [Event::TooOld(None)]);
    assert_eq!(account.joining(None), list);

    let mut waiting = Driver::for_test(pending());
    hear(&mut waiting, [Event::TooOld(Some(OlderSide::Us))]);
    assert_eq!(waiting.refusal.as_deref(), Some(TOO_OLD));
    assert!(matches!(
        waiting.joining(None),
        Some(Joining::Approving { .. })
    ));
    hear(&mut waiting, [Event::TooOld(None)]);
    assert_eq!(waiting.refusal, None);

    assert_eq!(super::refusal_words(&RuntimeError::AppTooOld), TOO_OLD);
}

/// While the proxy set on this computer keeps the account's connection down,
/// the account card says so and stays joined or waiting; once an attempt ends
/// another way, the line goes.
#[test]
fn desktop_account_proxy_fault_is_said_on_the_card_and_clears() {
    use alfonso_fed::AccountProxyFault as P;

    let cases = [
        (
            P::Unreachable,
            "Alfonso can’t reach the proxy that’s set on this computer.",
        ),
        (
            P::Refused,
            "The proxy that’s set on this computer doesn’t let Alfonso reach your account.",
        ),
        (
            P::WantsSignIn,
            "The proxy that’s set on this computer wants a sign-in that Alfonso doesn’t have.",
        ),
        (
            P::Unusable,
            "The proxy that’s set on this computer can’t be used. Check it in this computer’s network settings.",
        ),
    ];
    let mut account = Driver::for_test(joined());
    let list = account.joining(None);
    for (fault, words) in cases {
        hear(&mut account, [Event::ProxyFault(Some(fault))]);
        assert_eq!(
            account.joining(None),
            Some(Joining::Joined {
                computers: Some(Err(words.into()))
            })
        );
        assert_eq!(account.card_refusal(), None);
        assert!(matches!(account.state, Some(RuntimeState::Joined { .. })));
        // An update needed outranks the proxy line; clearing the proxy keeps it.
        hear(&mut account, [Event::TooOld(Some(OlderSide::Us))]);
        assert_eq!(
            account.joining(None),
            Some(Joining::Joined {
                computers: Some(Err(TOO_OLD.into()))
            })
        );
        hear(&mut account, [Event::ProxyFault(None)]);
        assert_eq!(
            account.joining(None),
            Some(Joining::Joined {
                computers: Some(Err(TOO_OLD.into()))
            })
        );
        hear(&mut account, [Event::TooOld(None)]);
        assert_eq!(account.joining(None), list);
    }

    let mut waiting = Driver::for_test(pending());
    for (fault, words) in cases {
        hear(&mut waiting, [Event::ProxyFault(Some(fault))]);
        assert_eq!(waiting.card_refusal(), Some(words));
        assert!(matches!(
            waiting.joining(None),
            Some(Joining::Approving { .. })
        ));
        // Going on to joined never leaves the line in `refusal`.
        assert_eq!(waiting.refusal, None);
        hear(&mut waiting, [Event::ProxyFault(None)]);
        assert_eq!(waiting.card_refusal(), None);
    }

    // Drawn on a real account card: shown while reported, gone once cleared.
    let sentence = alfonso_fed::desktop::proxy_fault_words(P::WantsSignIn);
    let mut account = Driver::for_test(joined());
    hear(&mut account, [Event::ProxyFault(Some(P::WantsSignIn))]);
    let mut rt = window_of((1200., 1100.));
    rt.update(|s, _| {
        crate::live_computers_scene(s);
        s.panes.computers.account = account;
    });
    let deadline = Instant::now() + Duration::from_secs(3);
    while top_of(&rt, sentence).is_none() {
        rt.frame(0.);
        assert!(
            Instant::now() < deadline,
            "proxy line was never drawn on the account card"
        );
    }
    rt.update(|s, _| {
        s.panes
            .computers
            .account
            .apply(Event::ProxyFault(None), None);
    });
    while top_of(&rt, sentence).is_some() {
        rt.frame(0.);
        assert!(Instant::now() < deadline, "cleared proxy line stayed drawn");
    }
}

/// A join stopped because this computer couldn't prove CortexKit's key shows
/// that nothing was saved and to try another network, never "no answer came back".
#[test]
fn an_unproven_account_key_is_drawn_with_its_own_sentence() {
    let words = super::refusal_words(&RuntimeError::AccountKeyUnproven);
    assert_eq!(
        words,
        alfonso_fed::desktop::refusal_words(&RuntimeError::AccountKeyUnproven)
    );
    let unknown = alfonso_fed::desktop::refusal_words(&RuntimeError::UnknownOutcome);

    let mut account = Driver::for_test(RuntimeState::NotJoined { reason: None });
    let attempt = account.attempt;
    hear(&mut account, [Event::JoinFailed(attempt, words.clone())]);
    assert_eq!(account.joining(None), Some(Joining::Failed(words.clone())));

    let mut rt = window_of((1200., 1100.));
    rt.update(|s, _| {
        crate::live_computers_scene(s);
        s.panes.computers.account = account;
    });
    let deadline = Instant::now() + Duration::from_secs(3);
    while top_of(&rt, &words).is_none() || top_of(&rt, "Try again").is_none() {
        rt.frame(0.);
        assert!(
            Instant::now() < deadline,
            "unproven-key sentence and Try again were never drawn on the account card"
        );
    }
    assert_eq!(top_of(&rt, &unknown), None);
}

/// A driver whose request to join has had no answer for a while.
fn still_sending() -> Driver {
    let mut account = Driver::for_test(RuntimeState::NotJoined { reason: None });
    account.sign_in = Some(Joining::Sending);
    let attempt = account.attempt;
    hear(&mut account, [state(RuntimeState::Starting)]);
    assert_eq!(account.joining(None), Some(Joining::Sending));
    account.stop();
    assert_eq!(
        account.joining(None),
        Some(Joining::Sending),
        "an ordinary join has no Cancel"
    );
    hear(
        &mut account,
        [
            Event::StillSending(attempt + 1),
            state(RuntimeState::Starting),
        ],
    );
    assert_eq!(account.joining(None), Some(Joining::Sending));
    hear(&mut account, [Event::StillSending(attempt)]);
    assert_eq!(account.joining(None), Some(Joining::StillSending));
    account
}

const OFFER: Option<Joining> = Some(Joining::NotJoined { ended: None });

/// The card offers to join again at once. What happens to the cancelled
/// request behind it never shows, whatever states it passes through.
#[test]
fn desktop_account_cancelled_join_offers_to_join_again_at_once() {
    let mut account = still_sending();
    account.stop();
    assert_eq!(account.joining(None), OFFER);
    hear(&mut account, [state(pending()), state(joined())]);
    assert_eq!(account.joining(None), OFFER);

    // A new join shows its ordinary step while it waits for the old one.
    account.sign_in = Some(Joining::Sending);
    hear(
        &mut account,
        [
            Event::JoinStopped(
                StoppedJoin::Gone,
                RuntimeState::NotJoined {
                    reason: Some(alfonso_fed::EnrollmentEnd::Withdrawn),
                },
            ),
            state(RuntimeState::NotJoined {
                reason: Some(alfonso_fed::EnrollmentEnd::Withdrawn),
            }),
            state(RuntimeState::Starting),
        ],
    );
    assert_eq!(account.joining(None), Some(Joining::Sending));
    hear(&mut account, [state(pending())]);
    assert!(matches!(
        account.joining(None),
        Some(Joining::Approving { .. })
    ));
}

/// Without an answer nobody knows whether the account has the request, and
/// the card says so until the person leaves the page or joins again.
#[test]
fn desktop_account_cancelled_join_without_an_answer_says_where_to_look() {
    let not_joined = || RuntimeState::NotJoined { reason: None };
    let mut account = still_sending();
    account.stop();
    hear(
        &mut account,
        [Event::JoinStopped(StoppedJoin::MayBeListed, not_joined())],
    );
    let note = Some(Joining::NotJoined {
        ended: Some(
            "Your request may still be in your account's list of devices. You can remove it there.",
        ),
    });
    assert_eq!(account.joining(None), note);
    assert!(!account.may_be_listed(), "the app didn't leave an account");
    for shown in [true, false] {
        assert_eq!(account.joining(None), note);
        let listed = account.listed_after_page(shown).unwrap();
        account.set_may_be_listed(listed);
    }
    assert_eq!(account.joining(None), OFFER);

    // The join goes on where the app is too old to withdraw its request.
    let mut account = still_sending();
    account.stop();
    hear(
        &mut account,
        [
            state(pending()),
            Event::JoinStopped(StoppedJoin::Failed(RuntimeError::AppTooOld), pending()),
        ],
    );
    assert!(matches!(
        account.joining(None),
        Some(Joining::Approving { .. })
    ));
    assert_eq!(account.refusal.as_deref(), Some(TOO_OLD));
}

/// The card about the deleted account stands until the key store answered:
/// the offer to join never shows in between.
#[test]
fn desktop_account_joining_after_a_deletion_goes_from_its_card_to_the_next_step() {
    use alfonso_core::panes::computers::deletion::Step;
    use alfonso_fed::{JoinPlatform, KeyStoreFailure};

    for answer in [Some(Ok(())), Some(Err(KeyStoreFailure::Refused)), None] {
        let mut account = Driver::for_test(RuntimeState::NotJoined { reason: None });
        account.key_store_waits(JoinPlatform::Linux);
        account.deletion.step = Step::Deleted;
        account.join_after_deletion();
        assert_eq!(account.deletion.step, Step::Deleted);
        account.record_key_store(account.key_store_check(), answer);
        hear(&mut account, []);
        assert_eq!(account.deletion.step, Step::Unknown, "{answer:?}");
        assert_ne!(account.joining(None), OFFER, "{answer:?}");
    }
}

/// A join that found the store locked had left its own refusal on the step
/// below. Once the account could be read, the card offers to join.
#[test]
fn desktop_account_read_again_offers_to_join_without_an_old_refusal() {
    let mut account = Driver::for_test(RuntimeState::NotJoined { reason: None });
    account.sign_in = Some(Joining::Sending);
    let attempt = account.attempt;
    hear(
        &mut account,
        [
            state(RuntimeState::Unavailable),
            Event::JoinFailed(
                attempt,
                "This app can’t read its saved account details.".into(),
            ),
            state(RuntimeState::NotJoined { reason: None }),
        ],
    );
    assert_eq!(account.joining(None), OFFER);
}

/// Deleting the account signs in as well, but keeps nothing on this computer.
#[test]
fn desktop_account_deletion_sign_in_asks_no_key_store() {
    let mut account = Driver::for_test(joined());
    account.key_store_waits(alfonso_fed::JoinPlatform::Linux);
    account.purpose = super::Purpose::Delete;
    account.sign_in = Some(Joining::Failed("The sign-in was turned down.".into()));
    account.choose();
    assert_eq!(account.sign_in, Some(Joining::Choosing));
    account.sign_in(super::Way::GitHub, None);
    assert_eq!(account.requests, [super::Action::Way(super::Way::GitHub)]);
    assert_eq!(account.key_store_asked(), [0; 3]);
}

mod polls {
    use std::time::Duration;

    use alfonso_fed::login::{LoginOutcome, LoginStatus};

    use super::super::{Polled, Polls, rules};

    fn take(polls: &mut Polls, status: LoginStatus<()>) -> Polled<()> {
        polls.take(LoginOutcome {
            status,
            retry_after: None,
        })
    }

    /// The sign-in stays open when the provider doesn't answer the account
    /// service once, so the next question can still bring its result.
    #[test]
    fn a_providers_hiccup_asks_again_and_a_no_ends_it() {
        let every = Duration::from_secs(5);
        let mut polls = Polls::every(every);
        for status in [
            LoginStatus::Pending,
            LoginStatus::ProviderError,
            LoginStatus::Pending,
        ] {
            assert!(matches!(take(&mut polls, status), Polled::Again));
            assert_eq!(polls.wait, every);
        }
        assert_eq!(
            polls.out_of_time(),
            "The sign-in ran out of time. Start again."
        );
        assert!(matches!(
            take(&mut polls, LoginStatus::ProviderError),
            Polled::Again
        ));
        assert!(
            polls
                .out_of_time()
                .starts_with("The sign-in provider had a problem.")
        );
        // A second failure in a row goes on counting from the first.
        let since = polls.failing.unwrap();
        take(&mut polls, LoginStatus::ProviderError);
        assert_eq!(polls.failing, Some(since));
        assert!(!polls.silent(since + rules::SILENT_AFTER / 2));
        assert!(polls.silent(since + rules::SILENT_AFTER));
        take(&mut polls, LoginStatus::Pending);
        assert!(!polls.silent(since + rules::SILENT_AFTER));
        assert!(matches!(
            take(&mut polls, LoginStatus::Complete(())),
            Polled::Done(())
        ));
        for status in [LoginStatus::Denied, LoginStatus::Expired] {
            assert!(matches!(take(&mut polls, status), Polled::Ended(_)));
        }
    }
}
