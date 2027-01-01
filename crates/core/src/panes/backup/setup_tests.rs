use super::*;

/// The person was asked to confirm, and no computer was found to disagree.
const ASKED: Known = Known {
    local_key: super::super::recovery::LocalKey::NoAccountKey,
    asked_person: true,
    disagreed: &[],
    asking: None,
    prompt: None,
    decline_paused: false,
};
const DECEMBER_3: i64 = 1_827_792_000_000;
const NOW: i64 = DECEMBER_3 + 15 * 3_600_000;
const DAY: i64 = 24 * 3_600_000;
const AT_09_12: i64 = DECEMBER_3 + (9 * 60 + 12) * 60_000;

fn show(setup: &Setup, here: bool) -> Card {
    card(setup, ASKED, here, "Test VM", NOW, Zone::Utc).unwrap()
}

fn paired(
    id: &str,
    name: Option<&str>,
    state: ComputerState,
    last_seen_ms: Option<i64>,
) -> PairedComputer {
    PairedComputer {
        id: id.into(),
        name: name.map(str::to_owned),
        state,
        last_seen_ms,
    }
}

fn existing(computers: Vec<PairedComputer>) -> Setup {
    Setup {
        state: State::NeedsApproval,
        first_computer: Some(First {
            name: Some("Studio".into()),
            fingerprint: None,
            since_ms: Some(DECEMBER_3),
        }),
        computers: Some(computers),
        ..Setup::default()
    }
}

fn recorded_computers() -> Vec<PairedComputer> {
    // Values from engram-backup-join/v1's `overview_computers` management sample.
    vec![
        paired(
            "11111111111111111111111111111111",
            Some("Home Desk"),
            ComputerState::Ready,
            None,
        ),
        paired(
            "33333333333333333333333333333333",
            Some("Work Desk"),
            ComputerState::Away,
            Some(1_790_000_000_000),
        ),
        paired(
            "44444444444444444444444444444444",
            Some("Study"),
            ComputerState::Unavailable,
            None,
        ),
    ]
}

fn looking(first: &str) -> Body {
    Body::Looking {
        first: first.into(),
        failure: None,
    }
}

fn approval(face: Card) -> Approval {
    match face.body {
        Body::Approval(approval) => approval,
        body => panic!("expected approval, got {body:?}"),
    }
}

#[test]
fn backup_setup_offers_decimal_limits_and_names_no_price() {
    let mut setup = Setup {
        offer: Some(Offer {
            currency: "USD".into(),
            storage_per_gb_month_nanos: 15_000_000,
            credit_nanos: Some(5_000_000_000),
        }),
        ..Setup::default()
    };
    assert_eq!(Limit::default(), Limit::Fifty);
    for (limit, gb) in [
        (Limit::Ten, 10),
        (Limit::TwentyFive, 25),
        (Limit::Fifty, 50),
    ] {
        assert_eq!(limit.bytes(), gb * 1_000_000_000);
    }
    for (here, title) in [(true, "Back up this computer"), (false, "Back up Test VM")] {
        assert_eq!(
            show(&setup, here),
            Card {
                title: title.into(),
                buttons: &[Button::TurnOn],
                body: Body::Storage { note: None },
                waiting: None,
            }
        );
        setup.offer = None;
    }
}

#[test]
fn backup_setup_off_reasons_leave_the_button_available() {
    for (reason, note, tone) in [
        (
            Reason::Declined,
            "You declined, so nothing changed.",
            Tone::Quiet,
        ),
        (
            Reason::TimedOut,
            "Verifying it\u{2019}s you took too long, so nothing changed.",
            Tone::Quiet,
        ),
        (
            Reason::NobodyCanConfirm,
            "Nothing here can check that it’s you. Set up a password or fingerprint check on the computer, or open Alfonso on your phone.",
            Tone::Danger,
        ),
        (
            Reason::Cancelled,
            "Cancelled. Nothing changed.",
            Tone::Quiet,
        ),
        (
            Reason::Interrupted,
            "The computer restarted before it was done. Nothing changed.",
            Tone::Quiet,
        ),
    ] {
        let face = show(
            &Setup {
                reason: Some(reason),
                ..Setup::default()
            },
            true,
        );
        assert_eq!(
            face.body,
            Body::Storage {
                note: Some((note, tone))
            }
        );
        assert_eq!(face.buttons, [Button::TurnOn]);
    }
}

#[test]
fn backup_setup_says_what_is_needed_before_turning_on() {
    for (state, here, words, buttons) in [
        (
            State::NeedsAccount,
            true,
            "Sign in to CortexKit on this computer first.",
            &[Button::SignIn][..],
        ),
        (
            State::NeedsAccount,
            false,
            "Sign in to CortexKit on Test VM first.",
            &[],
        ),
        (
            State::NeedsCredit,
            true,
            "Your account needs credit before you can turn on backup.",
            &[],
        ),
        (
            State::NeedsRecoveryKey,
            true,
            "Create your recovery key first. With a later version of CortexKit, it can bring your backups back even if you lose every computer.",
            &[Button::CreateRecoveryKey][..],
        ),
        (
            State::NeedsRecoveryKey,
            false,
            "Create your recovery key on Test VM first. With a later version of CortexKit, it can bring your backups back even if you lose every computer.",
            &[],
        ),
        (
            State::Unknown,
            true,
            "Update Alfonso to see how this computer’s backup stands.",
            &[],
        ),
    ] {
        let face = show(
            &Setup {
                state,
                ..Setup::default()
            },
            here,
        );
        assert_eq!(face.body, Body::Message(words.into(), Tone::Quiet));
        assert_eq!(face.buttons, buttons);
    }
}

#[test]
fn backup_setup_waiting_running_and_first_backup_have_their_own_faces() {
    let mut setup = Setup {
        state: State::WaitingForPerson,
        confirm_by_ms: Some(DECEMBER_3 + (14 * 60 + 32) * 60_000),
        first_computer: Some(First {
            name: Some("Studio".into()),
            fingerprint: None,
            since_ms: None,
        }),
        ..Setup::default()
    };
    let face = show(&setup, true);
    assert_eq!(face.buttons, [Button::Cancel]);
    assert_eq!(
        face.body,
        Body::Waiting {
            heading: "Verify it’s you",
            line: "Verify it\u{2019}s you on Studio, or in Alfonso on your phone.".into(),
            until: Some("Open until 14:32.".into()),
        }
    );
    setup.confirm_by_ms = None;
    setup.first_computer = None;
    assert_eq!(
        show(&setup, true).body,
        Body::Waiting {
            heading: "Verify it’s you",
            line: "Verify it\u{2019}s you on this computer.".into(),
            until: None,
        }
    );
    let there = show(&setup, false);
    assert!(
        matches!(&there.body, Body::Waiting { line, .. } if line == "Verify it\u{2019}s you on Test VM."),
        "{:?}",
        there.body
    );
    assert_eq!(status(setup.state), ("Turning on backup", Tone::Quiet));
    setup.state = State::SettingUp;
    let face = show(&setup, true);
    assert!(face.buttons.is_empty());
    assert_eq!(
        face.body,
        Body::Running {
            heading: "Setting up…".into(),
            line: "This takes less than a minute.".into()
        }
    );
    assert_eq!(status(setup.state), ("Turning on backup", Tone::Quiet));
    setup.state = State::On;
    assert!(card(&setup, ASKED, true, "", NOW, Zone::Utc).is_none());
    assert_eq!(
        status(setup.state),
        ("Backup is on. The first backup is running.", Tone::Ok)
    );
    assert_eq!(status(State::Off), ("Backup is off", Tone::Quiet));
}

#[test]
fn backup_setup_can_be_cancelled_before_asking_the_person() {
    let setup = Setup {
        state: State::SettingUp,
        ..Setup::default()
    };
    let face = card(&setup, Known::default(), true, "", NOW, Zone::Utc).unwrap();
    assert_eq!(face.buttons, [Button::Cancel]);
}

#[test]
fn backup_setup_a_ready_computer_offers_the_existing_backups() {
    let mut setup = existing(vec![
        paired("mini", Some("Mini"), ComputerState::Away, None),
        paired("studio", Some("Studio"), ComputerState::Ready, None),
        paired("study", Some("Study"), ComputerState::Unavailable, None),
    ]);
    let face = show(&setup, true);
    assert_eq!(face.buttons, [Button::UseBackups]);
    assert_eq!(
        approval(face),
        Approval {
            paragraphs: vec![
                "Your account already has backups from Studio, since 3 December.".into(),
                "Use them here too, and this computer is backed up with them. Every computer in your backup can read everything in it.".into(),
            ],
            detail: Some(
                "The storage limit stays as it is and counts for all computers in your backup.".into(),
            ),
            failure: None,
            command: None,
            helper: Some("Studio hands over the backup keys.".into()),
            recovery_note: None,
        }
    );
    assert_eq!(Button::UseBackups.label(), "Use these backups");

    setup.reason = Some(Reason::Declined);
    assert_eq!(
        approval(show(&setup, true)).failure,
        Some("You declined, so nothing changed.".into())
    );
    // A computer going away during a failed try does not displace a ready one.
    setup.reason = Some(Reason::ComputerAway);
    assert_eq!(approval(show(&setup, true)).failure, None);

    setup.reason = None;
    let face = show(&setup, false);
    assert_eq!(face.title, "Back up Test VM");
    assert_eq!(
        approval(face).paragraphs[1],
        "Use them on Test VM too, and Test VM is backed up with them. Every computer in your backup can read everything in it."
    );
}

#[test]
fn backup_setup_only_qualifies_the_local_computers_backup() {
    use super::super::recovery::LocalKey;
    let setup = existing(vec![paired(
        "studio",
        Some("Studio"),
        ComputerState::Ready,
        None,
    )]);
    for local_key in [
        LocalKey::Checking,
        LocalKey::NeedsSetup,
        LocalKey::CouldNotCheck,
    ] {
        let known = Known { local_key, ..ASKED };
        let here = card(&setup, known, true, "", NOW, Zone::Utc).unwrap();
        assert_eq!(
            approval(here).paragraphs[1],
            "Use them here too, and this computer is backed up with them."
        );
        let there = card(&setup, known, false, "Test VM", NOW, Zone::Utc).unwrap();
        assert_eq!(there, show(&setup, false));
    }
}

#[test]
fn backup_setup_b_asks_for_one_away_computer_without_offering_to_join() {
    let mut setup = existing(vec![paired(
        "studio",
        Some("Studio"),
        ComputerState::Away,
        Some(AT_09_12),
    )]);
    let face = show(&setup, true);
    assert!(face.buttons.is_empty());
    assert!(!face.buttons.contains(&Button::UseBackups));
    assert_eq!(
        approval(face),
        Approval {
            paragraphs: vec![
                "Your account already has backups from Studio, since 3 December.".into(),
                "Turn on Studio to use them here. This page goes on by itself when it’s back.".into(),
            ],
            detail: Some("Last seen today at 09:12.".into()),
            failure: None,
            command: None,
            helper: None,
            recovery_note: Some(
                "Is Studio gone for good? Alfonso can’t open its backups with your recovery key yet."
                    .into(),
            ),
        }
    );
    setup.computers.as_mut().unwrap()[0].last_seen_ms = None;
    assert_eq!(approval(show(&setup, true)).detail, None);
}

#[test]
fn backup_setup_b_names_two_computers_and_generalizes_three() {
    let studio = paired(
        "studio",
        Some("Studio"),
        ComputerState::Away,
        Some(AT_09_12),
    );
    let mini = paired(
        "mini",
        Some("Mini"),
        ComputerState::Away,
        Some(AT_09_12 - DAY),
    );
    let mut setup = existing(vec![studio.clone(), mini]);
    let face = show(&setup, true);
    assert!(!face.buttons.contains(&Button::UseBackups));
    let body = approval(face);
    assert_eq!(
        body.paragraphs[1],
        "Turn on Studio or Mini to use them here."
    );
    assert_eq!(
        body.detail,
        Some("Studio was last seen today at 09:12.".into())
    );

    setup
        .computers
        .as_mut()
        .unwrap()
        .push(paired("desk", Some("Desk"), ComputerState::Away, None));
    let face = show(&setup, true);
    assert!(!face.buttons.contains(&Button::UseBackups));
    let body = approval(face);
    assert_eq!(
        body.paragraphs[1],
        "Turn on one of your other computers to use them here."
    );
    assert_eq!(
        body.detail,
        Some("Studio was last seen today at 09:12.".into())
    );
}

#[test]
fn backup_setup_last_seen_uses_full_dates_after_yesterday() {
    for (last_seen_ms, expected) in [
        (AT_09_12 - DAY, "Last seen yesterday at 09:12."),
        (DECEMBER_3 - 2 * DAY, "Last seen on 1 December."),
        (DECEMBER_3 - 365 * DAY, "Last seen on 3 December 2026."),
    ] {
        let setup = existing(vec![paired(
            "studio",
            Some("Studio"),
            ComputerState::Away,
            Some(last_seen_ms),
        )]);
        assert_eq!(approval(show(&setup, true)).detail, Some(expected.into()));
    }
}

#[test]
fn backup_setup_b2_updates_an_unavailable_computer_without_pairing() {
    let setup = existing(vec![paired(
        "mini",
        Some("Mini"),
        ComputerState::Unavailable,
        Some(AT_09_12),
    )]);
    let face = show(&setup, true);
    assert!(face.buttons.is_empty());
    assert_eq!(
        approval(face),
        Approval {
            paragraphs: vec![
                "Your account already has backups from Studio, since 3 December.".into(),
                "Mini is on, but it can’t share its backups yet. Update CortexKit on Mini, then this page goes on by itself.".into(),
            ],
            detail: None,
            failure: None,
            command: None,
            helper: None,
            recovery_note: Some(
                "Is Studio gone for good? Alfonso can’t open its backups with your recovery key yet."
                    .into(),
            ),
        }
    );
}

#[test]
fn backup_setup_b2_generalizes_several_unavailable_computers() {
    let setup = existing(vec![
        paired("mini", Some("Mini"), ComputerState::Unavailable, None),
        paired("study", Some("Study"), ComputerState::Unavailable, None),
    ]);
    let face = show(&setup, true);
    assert!(face.buttons.is_empty());
    assert_eq!(
        approval(face).paragraphs[1],
        "Your other computers are on, but they can’t share their backups yet. Update CortexKit on one of them, then this page goes on by itself."
    );
}

#[test]
fn backup_setup_recorded_computers_keep_away_and_unavailable_apart() {
    let face = show(&existing(recorded_computers()), true);
    assert_eq!(face.buttons, [Button::UseBackups]);
    assert_eq!(
        approval(face).detail,
        Some(
            "The storage limit stays as it is and counts for all computers in your backup.".into()
        )
    );

    let computers = recorded_computers()
        .into_iter()
        .filter(|computer| computer.state != ComputerState::Ready)
        .collect();
    let face = show(&existing(computers), true);
    assert!(face.buttons.is_empty());
    let body = approval(face);
    assert_eq!(
        body.paragraphs,
        [
            "Your account already has backups from Studio, since 3 December.",
            "Turn on Work Desk to use them here. This page goes on by itself when it’s back.",
            "Study is on, but it can’t share its backups yet. Update CortexKit on Study, then this page goes on by itself.",
        ]
    );
    let last_seen = body.detail.expect("the away computer has a recorded time");
    assert!(last_seen.starts_with("Last seen on "), "{last_seen}");
    assert!(!last_seen.contains("Study"), "{last_seen}");
}

#[test]
fn backup_setup_c_pairs_with_the_named_backup_computer() {
    let setup = existing(Vec::new());
    let face = show(&setup, true);
    assert_eq!(face.buttons, [Button::Pair, Button::UnknownComputer]);
    assert_eq!(Button::Pair.label(), "Pair with another computer…");
    assert_eq!(
        approval(face),
        Approval {
            paragraphs: vec![
                "Your account already has backups from Studio, since 3 December.".into(),
                "Pair this computer with one of your computers that backs up first. Both screens show a six-digit code; check that they match. Then you can use the backups here.".into(),
            ],
            detail: None,
            failure: None,
            command: None,
            helper: None,
            recovery_note: Some(
                "Are all computers of this backup gone for good? Alfonso can’t open the backups with your recovery key yet."
                    .into(),
            ),
        }
    );
}

#[test]
fn backup_setup_c_handles_a_missing_name() {
    let setup = Setup {
        first_computer: Some(First {
            name: None,
            fingerprint: None,
            since_ms: Some(DECEMBER_3),
        }),
        ..existing(Vec::new())
    };
    assert_eq!(
        approval(show(&setup, true)),
        Approval {
            paragraphs: vec![
                "Your account already has backups from another computer, since 3 December.".into(),
                "Pair this computer with one of your computers that backs up first. Both screens show a six-digit code; check that they match. Then you can use the backups here.".into(),
            ],
            detail: None,
            failure: None,
            command: None,
            helper: None,
            recovery_note: Some(
                "Are all computers of this backup gone for good? Alfonso can’t open the backups with your recovery key yet."
                    .into(),
            ),
        }
    );
}

#[test]
fn backup_setup_failed_join_tries_leave_a_quiet_line_where_they_can_retry() {
    for (reason, expected) in [
        (Reason::Declined, Some("You declined, so nothing changed.")),
        (
            Reason::TimedOut,
            Some("Verifying it\u{2019}s you took too long, so nothing changed."),
        ),
        (Reason::Cancelled, Some("Cancelled. Nothing changed.")),
        (
            Reason::ComputerAway,
            Some("Studio isn’t answering right now. Nothing changed."),
        ),
        (
            Reason::Interrupted,
            Some("The computer restarted before it was done. Nothing changed."),
        ),
        (
            Reason::CloudUnavailable,
            Some("CortexKit’s servers don’t answer. Try again in a minute."),
        ),
        // The version that is too old is the one of the computer asked.
        (
            Reason::UpdateRequired,
            Some("Update CortexKit on the other computer first."),
        ),
        (
            Reason::NotPaired,
            Some("The other computer is no longer paired with this computer. Nothing changed."),
        ),
        (
            Reason::VaultUnavailable,
            Some("The Credential Vault doesn’t answer. Try again in a minute."),
        ),
        (Reason::Internal, Some("Backup couldn’t be turned on.")),
    ] {
        let mut setup = existing(vec![paired(
            "studio",
            Some("Studio"),
            ComputerState::Away,
            None,
        )]);
        setup.reason = Some(reason);
        assert_eq!(
            approval(show(&setup, true)).failure,
            expected.map(str::to_owned)
        );
    }
    let mut setup = existing(Vec::new());
    setup.reason = Some(Reason::ComputerAway);
    assert_eq!(
        approval(show(&setup, true)).failure,
        Some("Studio isn’t answering right now. Nothing changed.".into())
    );
    setup.reason = Some(Reason::NotPaired);
    let face = show(&setup, true);
    assert_eq!(face.buttons, [Button::Pair, Button::UnknownComputer]);
    assert_eq!(approval(face).failure, None);
}

#[test]
fn backup_setup_join_waiting_has_a_calendar_deadline() {
    let mut setup = Setup {
        state: State::WaitingForPerson,
        confirm_by_ms: Some(NOW + DAY - 28 * 60_000),
        first_computer: Some(First {
            name: Some("Studio".into()),
            fingerprint: None,
            since_ms: None,
        }),
        computers: Some(vec![paired(
            "studio",
            Some("Studio"),
            ComputerState::Ready,
            None,
        )]),
        waiting_for: Some("Studio".into()),
        ..Setup::default()
    };
    assert_eq!(
        show(&setup, true).body,
        Body::Waiting {
            heading: "Verify it’s you",
            line: "Verify it\u{2019}s you on Studio, or in Alfonso on your phone.".into(),
            until: Some("You can answer until tomorrow at 14:32.".into()),
        }
    );
    setup.confirm_by_ms = Some(DECEMBER_3 + (14 * 60 + 32) * 60_000);
    for reason in [
        Reason::Interrupted,
        Reason::CloudUnavailable,
        Reason::Internal,
    ] {
        setup.reason = Some(reason);
        assert_eq!(
            show(&setup, true).body,
            Body::Waiting {
                heading: "Verify it’s you",
                line: "Verify it\u{2019}s you on Studio, or in Alfonso on your phone.".into(),
                until: Some("You can answer until today at 14:32.".into()),
            }
        );
    }
}

#[test]
fn backup_setup_interrupted_join_waits_and_can_always_be_cancelled() {
    let mut setup = Setup {
        state: State::SettingUp,
        reason: Some(Reason::ComputerAway),
        waiting_for: Some("Studio".into()),
        ..Setup::default()
    };
    let face = card(&setup, ASKED, true, "", NOW, Zone::Utc).unwrap();
    assert_eq!(face.buttons, [Button::Cancel]);
    assert_eq!(
        face.body,
        Body::Running {
            heading: "Waiting for Studio…".into(),
            line: "Turn it on again, and this goes on by itself.".into(),
        }
    );
    setup.waiting_for = None;
    assert_eq!(
        show(&setup, true).body,
        Body::Running {
            heading: "Waiting for the other computer…".into(),
            line: "Turn it on again, and this goes on by itself.".into(),
        }
    );
    setup.reason = Some(Reason::Interrupted);
    assert_eq!(
        show(&setup, true).body,
        Body::Running {
            heading: "Setting up…".into(),
            line: "This takes less than a minute.".into(),
        }
    );
}

#[test]
fn backup_setup_failure_words_and_retry_are_distinct_from_an_unchanged_computer() {
    for (reason, words) in [
        (
            Reason::UpdateRequired,
            "Update CortexKit on this computer first.",
        ),
        (
            Reason::AccountNotActive,
            "Your account isn’t active, so backup can’t be turned on.",
        ),
        (
            Reason::VaultUnavailable,
            "The Credential Vault doesn’t answer. Try again in a minute.",
        ),
        (
            Reason::CloudUnavailable,
            "CortexKit’s servers don’t answer. Try again in a minute.",
        ),
        (
            Reason::CloudProxyUnreachable,
            "Backup and Restore can’t reach the proxy that’s set on this computer.",
        ),
        (
            Reason::CloudProxyRefused,
            "The proxy that’s set on this computer doesn’t let Backup and Restore reach the backup service.",
        ),
        (
            Reason::CloudProxySignIn,
            "The proxy that’s set on this computer wants a sign-in that Backup and Restore doesn’t have.",
        ),
        (Reason::Internal, "Backup couldn’t be turned on."),
    ] {
        let face = show(
            &Setup {
                state: State::Failed,
                reason: Some(reason),
                ..Setup::default()
            },
            true,
        );
        assert_eq!(face.buttons, [Button::TryAgain]);
        assert_eq!(face.body, Body::Message(words.into(), Tone::Danger));
    }
}

/// A proxy, or an old version, is the one of the computer whose backup is
/// turned on, also in its dialog on another one.
#[test]
fn backup_setup_a_failure_names_the_computer_it_is_about() {
    for (reason, words) in [
        (
            Reason::CloudProxyUnreachable,
            "Backup and Restore can’t reach the proxy that’s set on Test VM.",
        ),
        (Reason::UpdateRequired, "Update CortexKit on Test VM first."),
    ] {
        let failed = Setup {
            state: State::Failed,
            reason: Some(reason),
            ..Setup::default()
        };
        let face = show(&failed, false);
        assert_eq!(face.body, Body::Message(words.into(), Tone::Danger));
    }
}

#[test]
fn backup_setup_says_when_it_asks_again_after_asking_too_often() {
    let mut setup = Setup {
        state: State::SettingUp,
        reason: Some(Reason::AskedTooOften),
        request_key: Some("request".into()),
        retry_at_ms: Some(DECEMBER_3 + (14 * 60 + 20) * 60_000),
        ..Setup::default()
    };
    let now = DECEMBER_3 + 14 * 60 * 60_000;
    let line = |setup: &Setup, here, now| {
        let face = card(setup, ASKED, here, "Studio", now, Zone::Utc).unwrap();
        assert_eq!(face.buttons, [Button::Cancel]);
        let Body::Running { line, .. } = face.body else {
            panic!("it waits");
        };
        line
    };
    assert_eq!(
        line(&setup, true, now),
        "The last requests weren’t allowed. This computer asks again by itself after 14:20 today."
    );
    assert_eq!(
        line(&setup, false, now),
        "The last requests weren’t allowed. Studio asks again by itself after 14:20 today."
    );
    // The time has come, or the other side named none.
    let soon = "The last requests weren’t allowed. This computer asks again by itself.";
    assert_eq!(line(&setup, true, now + 60 * 60_000), soon);
    setup.retry_at_ms = None;
    assert_eq!(line(&setup, true, now), soon);
}

#[test]
fn backup_setup_waits_for_a_proxy_by_itself_while_a_computer_joins() {
    for (reason, here, expected) in [
        (
            Reason::CloudProxyUnreachable,
            true,
            "Backup and Restore can’t reach the proxy that’s set on this computer. This goes on by itself once that changes.",
        ),
        (
            Reason::CloudProxyRefused,
            false,
            "The proxy that’s set on Studio doesn’t let Backup and Restore reach the backup service. This goes on by itself once that changes.",
        ),
        (
            Reason::CloudProxySignIn,
            true,
            "The proxy that’s set on this computer wants a sign-in that Backup and Restore doesn’t have. This goes on by itself once that changes.",
        ),
    ] {
        let setup = Setup {
            state: State::SettingUp,
            reason: Some(reason),
            request_key: Some("request".into()),
            ..Setup::default()
        };
        let face = card(&setup, ASKED, here, "Studio", 0, Zone::Utc).unwrap();
        assert_eq!(face.buttons, [Button::Cancel]);
        let Body::Running { heading, line } = face.body else {
            panic!("nothing failed: it waits");
        };
        assert_eq!(heading, "Waiting for the proxy…");
        assert_eq!(line, expected);
    }
}

#[test]
fn backup_setup_waits_for_a_locked_vault_by_itself() {
    let mut setup = Setup {
        state: State::SettingUp,
        reason: Some(Reason::VaultUnavailable),
        request_key: Some("request".into()),
        ..Setup::default()
    };
    for (here, heading) in [
        (true, "Waiting for the Credential Vault…"),
        (false, "Waiting for the Credential Vault on Studio…"),
    ] {
        let face = card(&setup, ASKED, here, "Studio", NOW, Zone::Utc).unwrap();
        assert_eq!(face.buttons, [Button::Cancel]);
        assert_eq!(
            face.body,
            Body::Running {
                heading: heading.into(),
                line: "It’s locked or still starting. This goes on by itself once it answers."
                    .into(),
            }
        );
    }
    // Nobody started this one, so there is nothing to cancel.
    let started = show(&setup, true).body;
    setup.request_key = None;
    let face = show(&setup, true);
    assert_eq!(face.body, started);
    assert!(face.buttons.is_empty());
}

#[test]
fn backup_setup_after_a_deleted_backup_names_when_it_can_start_again() {
    let hour = 3_600_000;
    let face = |cleanup_until_ms| {
        let setup = Setup {
            state: State::Failed,
            reason: Some(Reason::OldBackupCleanup),
            cleanup_until_ms,
            ..Setup::default()
        };
        show(&setup, true)
    };
    let at = Zone::Utc.at(NOW + 72 * hour).unwrap();
    let later = format!(
        "Your old backup is still being removed. You can turn on backup again after {}.",
        at.format("%-d %B at %H:%M")
    );
    let shown = face(Some(NOW + 72 * hour));
    assert_eq!(shown.body, Body::Message(later, Tone::Quiet));
    assert!(shown.buttons.is_empty(), "it would only fail again");
    // Without a time, and once the time has passed.
    for until in [None, Some(NOW - hour)] {
        let shown = face(until);
        let words = "Your old backup is still being removed. Please try again later.";
        assert_eq!(shown.body, Body::Message(words.into(), Tone::Quiet));
        assert_eq!(shown.buttons, [Button::TryAgain]);
    }
}

#[test]
fn backup_setup_a_reason_this_app_does_not_know_offers_nothing_to_press() {
    let with = |state| {
        show(
            &Setup {
                state,
                reason: Some(Reason::Unknown),
                ..existing(Vec::new())
            },
            true,
        )
    };
    let failed = with(State::Failed);
    assert!(failed.buttons.is_empty());
    assert_eq!(
        failed.body,
        Body::Message("Backup couldn’t be turned on.".into(), Tone::Danger)
    );
    for state in [State::Off, State::NeedsApproval, State::SettingUp] {
        let face = with(state);
        assert!(face.buttons.is_empty());
        assert_eq!(
            face.body,
            Body::Message(
                "Update Alfonso to see how this computer’s backup stands.".into(),
                Tone::Quiet
            )
        );
    }
}

#[test]
fn backup_setup_enrollment_depends_on_sign_in_invitation_and_backup_history() {
    let mut setup = Setup {
        state: State::NeedsAccount,
        ..Setup::default()
    };
    assert_eq!(
        enrollment(&setup, false).unwrap().buttons,
        &[Button::SignIn]
    );
    assert!(enrollment(&setup, true).is_none());
    setup.state = State::Off;
    assert!(enrollment(&setup, false).is_none());
    setup.invitation = Invitation::NotInvited;
    assert_eq!(
        enrollment(&setup, false).unwrap().title,
        "Cloud backup is by invitation for now"
    );
    assert!(enrollment(&setup, true).is_none());
    setup.invitation = Invitation::Invited;
    assert!(enrollment(&setup, false).is_none());
    setup.state = State::NeedsAccount;
    setup.reason = Some(Reason::UpdateRequired);
    assert!(enrollment(&setup, false).is_none());
}

#[test]
fn backup_setup_a_list_not_known_yet_offers_no_pairing() {
    let setup = Setup {
        computers: None,
        ..existing(Vec::new())
    };
    let face = show(&setup, true);
    assert!(
        face.buttons.is_empty(),
        "a list that isn’t known was taken as an empty one: {:?}",
        face.buttons
    );
    assert_eq!(
        face.body,
        looking("Your account already has backups from Studio, since 3 December.")
    );
}

/// A computer whose account has backups says "off" for a moment after a
/// start. Turning on a first backup must not be offered in that moment.
#[test]
fn backup_setup_offers_nothing_until_the_account_has_answered() {
    let looking = |state, checking| Setup {
        state,
        checking,
        reason: Some(Reason::Cancelled),
        ..Setup::default()
    };
    let face = show(&looking(State::Off, true), true);
    assert_eq!(
        face.body,
        Body::Message("Looking for your backups…".into(), Tone::Quiet)
    );
    assert!(face.buttons.is_empty());
    assert_eq!(
        row_words(&looking(State::Off, true)),
        ("Looking for your backups…", false)
    );
    let face = show(&looking(State::Off, false), true);
    assert_eq!(face.buttons, [Button::TurnOn]);
}

#[test]
fn backup_setup_another_computer_is_paired_and_signed_in_there() {
    let face = show(&existing(Vec::new()), false);
    assert_eq!(face.buttons, [Button::UnknownComputer]);
}

#[test]
fn backup_setup_another_computers_row_says_how_it_stands() {
    let words = |state| {
        row_words(&Setup {
            state,
            ..Setup::default()
        })
    };
    for state in [
        State::Off,
        State::NeedsAccount,
        State::NeedsCredit,
        State::NeedsRecoveryKey,
        State::NeedsApproval,
    ] {
        assert_eq!(words(state), ("Backup is off", true));
    }
    assert_eq!(words(State::WaitingForPerson), ("Waiting for you…", false));
    assert_eq!(words(State::SettingUp), ("Setting up…", false));
    assert_eq!(words(State::Failed), ("Couldn’t turn on backup", false));
    assert_eq!(words(State::Copied), ("Backups are paused", false));
    assert_eq!(finished("Laptop").buttons, [Button::Done]);
    assert_eq!(
        unreachable("Laptop").body,
        Body::Message("Laptop can’t be reached right now.".into(), Tone::Quiet)
    );
}

/// A computer the person removed, or one that lost its keys, that comes back
/// the way another computer joins.
fn returning(state: State, computers: Vec<PairedComputer>) -> Setup {
    Setup {
        state,
        computers: Some(computers),
        ..Setup::default()
    }
}

#[test]
fn backup_setup_a_removed_computer_says_so_and_comes_back_with_the_join() {
    let ready = vec![paired("studio", Some("Studio"), ComputerState::Ready, None)];
    let mut setup = returning(State::Removed, ready.clone());
    let face = show(&setup, true);
    assert_eq!(face.title, "Back up this computer");
    assert_eq!(face.buttons, [Button::UseBackups]);
    assert_eq!(
        approval(face).paragraphs,
        [
            "This computer was removed from your backups.",
            "Use your backups here again, and this computer is backed up with them as before. Every computer in your backup can read everything in it.",
        ]
    );
    let face = show(&setup, false);
    assert_eq!(face.buttons, [Button::UseBackups]);
    assert_eq!(
        approval(face).paragraphs[0],
        "Test VM was removed from your backups."
    );
    // An attempt that ends without success comes back to where it began.
    setup.reason = Some(Reason::Declined);
    let face = show(&setup, true);
    assert_eq!(face.buttons, [Button::UseBackups]);
    assert_eq!(
        approval(face).failure,
        Some("You declined, so nothing changed.".into())
    );

    let setup = returning(State::KeysLost, ready);
    assert_eq!(
        approval(show(&setup, true)).paragraphs[0],
        "This computer lost its backup keys."
    );
}

#[test]
fn backup_setup_a_returning_computer_waits_for_one_that_is_in_the_backup() {
    let away = paired(
        "studio",
        Some("Studio"),
        ComputerState::Away,
        Some(AT_09_12),
    );
    let face = show(&returning(State::Removed, vec![away]), true);
    assert!(face.buttons.is_empty());
    assert_eq!(
        approval(face).paragraphs[1],
        "Turn on Studio to use your backups here. This page goes on by itself when it’s back."
    );
    // The backups are the person's own: nothing asks about an unknown
    // computer, and there is nothing to press from another one.
    let nobody = returning(State::Removed, Vec::new());
    let face = show(&nobody, true);
    assert_eq!(face.buttons, [Button::Pair]);
    assert!(show(&nobody, false).buttons.is_empty());
    // Which computers could let it in isn't known yet.
    let unread = Setup {
        state: State::Removed,
        ..Setup::default()
    };
    let face = show(&unread, true);
    assert_eq!(
        face.body,
        looking("This computer was removed from your backups.")
    );
    assert!(face.buttons.is_empty());
}

#[test]
fn backup_setup_keys_that_no_computer_has_offer_no_pairing() {
    let mut setup = returning(State::KeysLost, Vec::new());
    assert_eq!(show(&setup, true).buttons, [Button::Pair]);
    assert_eq!(row_words(&setup), ("Lost its backup keys", true));
    setup.alone = true;
    let face = show(&setup, true);
    assert_eq!(
        face.body,
        Body::Message(
            "This computer lost its backup keys. No other computer has them. Your recovery key can bring your backups back with a later version of CortexKit.".into(),
            Tone::Danger
        )
    );
    assert!(face.buttons.is_empty());
    assert_eq!(row_words(&setup), ("Lost its backup keys", false));
}

// ---- The recorded way back ----

/// The setup of the recorded overview `name` of a computer that fell out of
/// the backup.
fn way_back(name: &str) -> Setup {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/engram-backup-join-v1/way-back.json");
    let all: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let reply = serde_json::to_vec(&all[name]["reply"]).unwrap();
    let overview: crate::wire::backup::Overview = crate::wire::backup::body(&reply, name).unwrap();
    overview.setup.unwrap()
}

const DISAGREE: &str =
    "These two computers know different histories of your account, so nothing was changed.";

#[test]
fn backup_setup_recorded_ways_back_name_the_computer_that_helps() {
    for (name, cause) in [
        (
            "overview_removed_computers",
            "This computer was removed from your backups.",
        ),
        ("overview_keys_lost", "This computer lost its backup keys."),
    ] {
        let face = show(&way_back(name), true);
        assert_eq!(face.buttons, [Button::UseBackups], "{name}");
        let said = approval(face);
        assert_eq!(said.paragraphs[0], cause);
        assert_eq!(
            said.helper.as_deref(),
            Some("Home Desk hands over the backup keys."),
            "{name}"
        );
        assert_eq!((said.failure, said.command), (None, None), "{name}");
    }
    let alone = show(&way_back("overview_keys_lost_alone"), true);
    assert!(alone.buttons.is_empty());
    assert!(matches!(alone.body, Body::Message(_, Tone::Danger)));
    let nobody = show(&way_back("overview_removed_no_computer"), true);
    assert_eq!(nobody.buttons, [Button::Pair]);
    let replacing = show(&way_back("overview_replacing"), true);
    assert!(replacing.buttons.is_empty());
}

/// An attempt that ended leaves the list of computers out for a moment, and
/// the page says why it ended all the same.
#[test]
fn backup_setup_recorded_ends_say_why_before_the_computers_are_known() {
    assert_eq!(
        show(&way_back("overview_removed"), true).body,
        looking("This computer was removed from your backups.")
    );
    for (reason, words) in [
        ("cancelled", "Cancelled. Nothing changed."),
        ("declined", "You declined, so nothing changed."),
        (
            "timed_out",
            "Verifying it\u{2019}s you took too long, so nothing changed.",
        ),
        ("computers_disagree", DISAGREE),
        (
            "not_paired",
            "The other computer is no longer paired with this computer. Nothing changed.",
        ),
        (
            "update_required",
            "Update CortexKit on the other computer first.",
        ),
        (
            "cloud_unavailable",
            "CortexKit’s servers don’t answer. Try again in a minute.",
        ),
        (
            "vault_refused",
            "The Credential Vault doesn’t answer. Try again in a minute.",
        ),
        (
            "interrupted",
            "The computer restarted before it was done. Nothing changed.",
        ),
        ("internal", "Backup couldn’t be turned on."),
    ] {
        let face = show(&way_back(&format!("overview_removed_{reason}")), true);
        assert!(face.buttons.is_empty(), "{reason}");
        assert_eq!(
            face.body,
            Body::Looking {
                first: "This computer was removed from your backups.".into(),
                failure: Some(words.into()),
            },
            "{reason}"
        );
    }
}

#[test]
fn backup_setup_computers_that_disagree_lead_to_another_one_or_to_a_report() {
    let home = paired("home", Some("Home Desk"), ComputerState::Ready, None);
    let work = paired("work", Some("Work Desk"), ComputerState::Ready, None);
    let face = |computers: &[PairedComputer], disagreed: &[&str]| {
        let mut setup = returning(State::Removed, computers.to_vec());
        setup.reason = Some(Reason::ComputersDisagree);
        let disagreed: Vec<String> = disagreed.iter().map(|&id| id.into()).collect();
        let known = Known {
            disagreed: &disagreed,
            ..Known::default()
        };
        card(&setup, known, true, "", NOW, Zone::Utc).unwrap()
    };
    let another = face(&[home.clone(), work.clone()], &["home"]);
    assert_eq!(another.buttons, [Button::UseBackups]);
    let said = approval(another);
    assert_eq!(
        said.failure,
        Some(format!("{DISAGREE} Try another computer."))
    );
    assert_eq!(said.command, None);
    assert_eq!(
        said.helper.as_deref(),
        Some("Work Desk hands over the backup keys.")
    );
    // None that is ready is left. The one asked longest ago is asked again. An
    // app that didn't see the attempt takes the only ready computer for it.
    let away = paired("study", Some("Study"), ComputerState::Away, None);
    for (computers, disagreed, name) in [
        (
            vec![home.clone(), work.clone()],
            &["work", "home"][..],
            "Work Desk",
        ),
        (vec![home.clone(), away.clone()], &["home"], "Home Desk"),
        (vec![home.clone(), away.clone()], &[], "Home Desk"),
    ] {
        let none = face(&computers, disagreed);
        assert_eq!(none.buttons, [Button::AskAgain]);
        assert_eq!(none.buttons[0].label(), "Try again");
        let said = approval(none);
        assert_eq!(
            said.failure,
            Some(format!("{DISAGREE} Run ck doctor --issue to report it."))
        );
        assert_eq!(said.command, Some("ck doctor --issue"));
        assert_eq!(
            said.helper,
            Some(format!("{name} hands over the backup keys."))
        );
    }
    // Without a ready one, the page says which to turn on, as ever.
    let nobody = face(&[away], &["home"]);
    assert!(nobody.buttons.is_empty());
    let said = approval(nobody);
    assert_eq!(said.failure.as_deref(), Some(DISAGREE));
    assert_eq!((said.command, said.helper), (None, None));
}

fn copied_body(face: &Card) -> &Copied {
    match &face.body {
        Body::Copied(body) => body,
        other => panic!("expected the copied body, got {other:?}"),
    }
}

fn pinned_copied_setup(name: &str) -> Setup {
    let all: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../../../fixtures/engram-backup-join-v1/copied.json"
    ))
    .unwrap();
    let overview: crate::wire::backup::Overview =
        crate::wire::backup::answer(Ok(serde_json::to_vec(&all[name]["reply"]).unwrap()), name)
            .unwrap();
    overview.setup.unwrap()
}

#[test]
fn backup_copied_this_computers_card_says_the_design_words_and_offers_its_own_button() {
    let setup = pinned_copied_setup("overview_copied");
    let face = show(&setup, true);
    assert_eq!(face.title, "This computer looks like a copy of another one");
    assert_eq!(face.buttons, [Button::OwnBackup]);
    assert_eq!(
        Button::OwnBackup.label(),
        "Give this computer its own backup"
    );
    let body = copied_body(&face);
    assert_eq!(body.heading, None);
    assert_eq!(body.paragraph, COPIED_PARAGRAPH_HERE);
    assert_eq!(body.note, None);
    assert_eq!(body.in_button_place, None);

    assert_eq!(status(State::Copied), ("Paused", Tone::Warn));
    assert_eq!(head_status(&setup), ("Paused", Tone::Warn));
}

#[test]
fn backup_copied_a_paired_computers_card_offers_no_button_and_says_where_to_go() {
    for reason in [
        None,
        Some(Reason::Declined),
        Some(Reason::NobodyCanConfirm),
        Some(Reason::Interrupted),
    ] {
        let setup = Setup {
            state: State::Copied,
            reason,
            ..Setup::default()
        };
        let known = Known {
            decline_paused: true,
            ..ASKED
        };
        let face = card(&setup, known, false, "studio", NOW, Zone::Utc).unwrap();
        assert_eq!(face.title, "studio looks like a copy of another one");
        assert!(face.buttons.is_empty(), "{reason:?}: no button from here");
        let body = copied_body(&face);
        assert_eq!(
            body.paragraph,
            "The other one already uses this backup, so backups are paused on studio. Give studio a backup of its own there; the other one keeps what it has."
        );
        assert_eq!(body.heading, None);
        assert_eq!(body.note, None);
        assert_eq!(
            body.in_button_place.as_deref(),
            Some("Open Alfonso on studio to go on.")
        );
    }
}

#[test]
fn backup_copied_while_asking_has_no_countdown_and_nothing_about_a_phone() {
    let question = pinned_copied_setup("overview_copied_question");
    assert_eq!(question.state, State::WaitingForPerson);
    assert!(question.only_here);

    let here = card(&question, ASKED, true, "", NOW, Zone::Utc).unwrap();
    assert_eq!(here.title, "This computer looks like a copy of another one");
    assert_eq!(here.buttons, [Button::Cancel]);
    let body = copied_body(&here);
    assert_eq!(body.heading, Some("Verify it’s you"));
    assert_eq!(body.paragraph, "Answer the question on this computer.");
    assert_eq!(body.note, None);
    assert_eq!(body.in_button_place, None);
    assert_eq!(head_status(&question), ("Paused", Tone::Warn));

    let there = card(&question, ASKED, false, "studio", NOW, Zone::Utc).unwrap();
    assert_eq!(there.title, "studio looks like a copy of another one");
    assert!(
        there.buttons.is_empty(),
        "Cancel is not offered on a paired computer's card"
    );
    let body = copied_body(&there);
    assert_eq!(body.heading, Some("Verify it’s you"));
    assert_eq!(body.paragraph, "Answer the question on studio.");
    assert_eq!(body.note, None);
    assert_eq!(body.in_button_place, None);
}

#[test]
fn backup_copied_each_reason_has_its_words_and_only_a_no_pauses_the_button() {
    for (reason, note) in [
        (None, None),
        (Some(Reason::Interrupted), None),
        (Some(Reason::Declined), Some(COPIED_SAID_NO.to_owned())),
        (
            Some(Reason::TimedOut),
            Some("Verifying it\u{2019}s you took too long, so nothing changed.".to_owned()),
        ),
        (
            Some(Reason::Cancelled),
            Some("Cancelled. Nothing changed.".to_owned()),
        ),
        (
            Some(Reason::Internal),
            Some("It didn’t work. Try again in a minute.".to_owned()),
        ),
    ] {
        let setup = Setup {
            state: State::Copied,
            reason,
            ..Setup::default()
        };
        let face = card(&setup, ASKED, true, "", NOW, Zone::Utc).unwrap();
        assert_eq!(face.buttons, [Button::OwnBackup], "{reason:?}");
        assert_eq!(copied_body(&face).note, note, "{reason:?}");
    }

    let declined = Setup {
        state: State::Copied,
        reason: Some(Reason::Declined),
        ..Setup::default()
    };
    let paused = Known {
        decline_paused: true,
        ..ASKED
    };
    let face = card(&declined, paused, true, "", NOW, Zone::Utc).unwrap();
    assert_eq!(face.buttons, [Button::OwnBackup]);
    assert_eq!(
        copied_body(&face).note.as_deref(),
        Some(COPIED_TRY_AGAIN_IN_A_MOMENT)
    );

    // A computer that can't check who is there says the one sentence the app
    // uses for that, with the service's own remedy after it when there is one.
    let nobody = Setup {
        state: State::Copied,
        reason: Some(Reason::NobodyCanConfirm),
        ..Setup::default()
    };
    let face = card(&nobody, ASKED, true, "", NOW, Zone::Utc).unwrap();
    assert_eq!(face.buttons, [Button::OwnBackup]);
    let plain =
        crate::wire::projects::presence_words(crate::wire::projects::PRESENCE_UNAVAILABLE).unwrap();
    assert_eq!(copied_body(&face).note.as_deref(), Some(plain));

    let prompt: crate::wire::settings::lifecycle::OperatorPrompt = serde_json::from_value(
        serde_json::json!({
            "state": "password_missing",
            "message": "This account has no password, so CortexKit can't check whether it's you. Set one first."
        }),
    )
    .unwrap();
    let with_prompt = Known {
        prompt: Some(&prompt),
        ..ASKED
    };
    let face = card(&nobody, with_prompt, true, "", NOW, Zone::Utc).unwrap();
    assert_eq!(
        copied_body(&face).note,
        Some(format!("{plain} {}", prompt.message))
    );

    // A reason this app doesn't know still offers nothing to press.
    let unknown = Setup {
        state: State::Copied,
        reason: Some(Reason::Unknown),
        ..Setup::default()
    };
    let face = card(&unknown, ASKED, true, "", NOW, Zone::Utc).unwrap();
    assert!(face.buttons.is_empty());
}

#[test]
fn backup_copied_when_both_computers_are_copied_each_card_stands_by_its_own_state() {
    let mine = Setup {
        state: State::Copied,
        ..Setup::default()
    };
    let peer = Setup {
        state: State::Copied,
        ..Setup::default()
    };
    let first = card(&mine, ASKED, true, "", NOW, Zone::Utc).unwrap();
    assert_eq!(first.buttons, [Button::OwnBackup]);
    let peer_first = card(&peer, ASKED, false, "studio", NOW, Zone::Utc).unwrap();
    assert!(peer_first.buttons.is_empty());

    // Even a list naming the other computer leaves this computer's card as
    // it is: nothing the other one is does takes this card away.
    for computers in [
        vec![paired("studio", Some("studio"), ComputerState::Ready, None)],
        vec![paired("studio", Some("studio"), ComputerState::Away, None)],
        vec![],
    ] {
        let listed = Setup {
            computers: Some(computers),
            ..mine.clone()
        };
        let still = card(&listed, ASKED, true, "", NOW, Zone::Utc).unwrap();
        assert_eq!(still, first);
    }
}

#[test]
fn backup_setup_says_what_becomes_of_backups_that_still_wait() {
    let samples: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../../../fixtures/engram-backup-join-v1/way-back.json"
    ))
    .unwrap();
    let reply = serde_json::to_vec(&samples["overview_removed_backup_waits"]["reply"]).unwrap();
    let recorded: crate::wire::backup::Overview =
        crate::wire::backup::body(&reply, "overview").unwrap();
    let recorded = recorded.setup.unwrap();
    let expected = show(&recorded, true).waiting.unwrap();
    assert!(expected.starts_with("A backup from "));
    assert!(expected.ends_with("that wasn’t uploaded yet is replaced by a new one."));
    let ready = vec![paired("studio", Some("Studio"), ComputerState::Ready, None)];
    let at = |ms: i64, count: u64| {
        Some(WaitingBackups {
            count,
            newest_at_ms: Some(ms),
        })
    };
    let said = |state: State, waiting: Option<WaitingBackups>| {
        let setup = Setup {
            state,
            computers: Some(ready.clone()),
            waiting_backups: waiting,
            ..recorded.clone()
        };
        show(&setup, true).waiting
    };
    let one = "A backup from 09:12 that wasn’t uploaded yet is replaced by a new one.";
    for state in [State::Removed, State::KeysLost, State::Copied] {
        assert_eq!(
            said(state, at(AT_09_12, 1)).as_deref(),
            Some(one),
            "{state:?}"
        );
        assert_eq!(said(state, None), None, "{state:?}");
        assert_eq!(said(state, at(AT_09_12, 0)), None, "{state:?}");
    }
    assert_eq!(
        said(State::KeysLost, at(AT_09_12, 3)).as_deref(),
        Some(
            "3 backups that weren’t uploaded yet, the newest from 09:12, are replaced by a new one."
        )
    );
    // An older one has its day, as a restore point has.
    assert_eq!(
        said(State::KeysLost, at(AT_09_12 - DAY, 1)).as_deref(),
        Some("A backup from yesterday at 09:12 that wasn’t uploaded yet is replaced by a new one.")
    );
    let untimed = WaitingBackups {
        count: 2,
        newest_at_ms: None,
    };
    assert_eq!(
        said(State::Removed, Some(untimed)).as_deref(),
        Some("2 backups that weren’t uploaded yet are replaced by a new one.")
    );
    // Without a computer that is ready there is no button to say it beside.
    let away = paired("studio", Some("Studio"), ComputerState::Away, None);
    let setup = Setup {
        computers: Some(vec![away]),
        waiting_backups: at(AT_09_12, 1),
        ..recorded
    };
    assert_eq!(show(&setup, true).waiting, None);
}

#[test]
fn only_an_invited_account_is_offered_its_first_backup() {
    let in_state = |state, invitation| {
        let setup = Setup {
            state,
            invitation,
            ..Setup::default()
        };
        shown(Some(setup)).is_some()
    };
    for state in [
        State::Off,
        State::NeedsAccount,
        State::NeedsCredit,
        State::NeedsRecoveryKey,
    ] {
        assert!(in_state(state, Invitation::Invited), "{state:?}");
        assert!(!in_state(state, Invitation::NotInvited), "{state:?}");
        assert!(!in_state(state, Invitation::Unknown), "{state:?}");
    }
    // What the account has already, or what runs, stays whatever is said.
    for state in [
        State::On,
        State::NeedsApproval,
        State::SettingUp,
        State::WaitingForPerson,
        State::Removed,
        State::KeysLost,
        State::Copied,
        State::Failed,
    ] {
        assert!(in_state(state, Invitation::Unknown), "{state:?}");
    }
}

#[test]
fn an_account_that_was_turned_down_reads_why_and_isnt_offered_another_try() {
    let refused = Setup {
        state: State::Failed,
        reason: Some(Reason::NotInvited),
        ..Setup::default()
    };
    let card = show(&refused, true);
    let words = "Cloud backup isn\u{2019}t open to your account yet.".to_owned();
    assert_eq!(card.body, Body::Message(words, Tone::Danger));
    assert!(card.buttons.is_empty());
}

/// engram 0.1.10 says which computer it means. Two that are called "Studio" read
/// apart then, and one that isn't paired here is never taken for the paired one.
#[test]
fn backup_setup_tells_two_computers_with_one_name_apart() {
    use crate::computer_labels::{Known, Machines, Names};
    const PAIRED: &str = "66be3652000000000000000000000000";
    const OTHER: &str = "28dd3344abcdef000000000000000000";
    let names = Names::new(
        None,
        [Known {
            id: PAIRED,
            name: Some("Studio"),
            live: true,
        }],
    );
    let called = Machines::new(&names, []);
    let says = |id: Option<&str>| {
        let setup = Setup {
            waiting_for: Some("Studio".into()),
            waiting_for_id: id.map(Into::into),
            first_computer: Some(First {
                name: Some("Studio".into()),
                fingerprint: id.map(Into::into),
                since_ms: None,
            }),
            ..Setup::default()
        };
        let setup = labelled(&setup, &called);
        let first = setup.first_computer.and_then(|first| first.name);
        assert_eq!(first, setup.waiting_for);
        first.unwrap()
    };
    assert_eq!(says(Some(OTHER)), "Studio \u{b7} 28dd3344");
    assert_eq!(says(Some(PAIRED)), "Studio");
    assert_eq!(says(None), "Studio");
}
