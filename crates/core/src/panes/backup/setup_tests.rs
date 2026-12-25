use super::*;

/// The person was asked to confirm, and no computer was found to disagree.
const ASKED: Known = Known {
    asked_person: true,
    disagreed: &[],
    asking: None,
};
const DECEMBER_3: i64 = 1_827_792_000_000;
const NOW: i64 = DECEMBER_3 + 15 * 3_600_000;
const DAY: i64 = 24 * 3_600_000;
const AT_09_12: i64 = DECEMBER_3 + (9 * 60 + 12) * 60_000;

fn show(setup: &Setup, here: bool, limit: Limit) -> Card {
    card(setup, ASKED, here, "Test VM", limit, NOW, Zone::Utc).unwrap()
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
fn backup_setup_prices_follow_the_selected_decimal_limit() {
    let mut setup = Setup {
        offer: Some(Offer {
            currency: "USD".into(),
            storage_per_gb_month_nanos: 15_000_000,
            credit_nanos: Some(5_000_000_000),
        }),
        ..Setup::default()
    };
    let without_credit = |gb, cost| {
        format!(
            "Storing a full {gb} GB costs about {cost} a month. Backing up and restoring also use some credit."
        )
    };
    for (limit, gb, cost) in [
        (Limit::Ten, 10, "$0.15"),
        (Limit::TwentyFive, 25, "$0.38"),
        (Limit::Fifty, 50, "$0.75"),
    ] {
        assert_eq!(limit.bytes(), gb * 1_000_000_000);
        assert_eq!(
            show(&setup, true, limit),
            Card {
                title: "Back up this computer".into(),
                buttons: &[Button::TurnOn],
                body: Body::Storage {
                    price: Some(format!("{} You have $5.00.", without_credit(gb, cost))),
                    note: None
                },
            }
        );
    }
    assert_eq!(Limit::default(), Limit::Fifty);
    setup.offer.as_mut().unwrap().credit_nanos = None;
    assert_eq!(
        show(&setup, true, Limit::Fifty).body,
        Body::Storage {
            price: Some(without_credit(50, "$0.75")),
            note: None
        }
    );
    setup.offer.as_mut().unwrap().currency = "EUR".into();
    assert_eq!(
        show(&setup, true, Limit::Ten).body,
        Body::Storage {
            price: Some(without_credit(10, "EUR 0.15")),
            note: None
        }
    );
    setup.offer = None;
    assert_eq!(
        show(&setup, false, Limit::Fifty),
        Card {
            title: "Back up Test VM".into(),
            buttons: &[Button::TurnOn],
            body: Body::Storage {
                price: None,
                note: None
            },
        }
    );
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
            "Nobody confirmed in time, so nothing changed.",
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
            Limit::Fifty,
        );
        assert_eq!(
            face.body,
            Body::Storage {
                price: None,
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
            "Create your recovery key first. It will open your backups on a new computer, even if you lose every other one. Alfonso can’t do that yet.",
            &[Button::CreateRecoveryKey][..],
        ),
        (
            State::NeedsRecoveryKey,
            false,
            "Create your recovery key on Test VM first. It will open your backups on a new computer, even if you lose every other one. Alfonso can’t do that yet.",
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
            Limit::Fifty,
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
            since_ms: None,
        }),
        ..Setup::default()
    };
    let face = show(&setup, true, Limit::Fifty);
    assert_eq!(face.buttons, [Button::Cancel]);
    assert_eq!(
        face.body,
        Body::Waiting {
            heading: "Verify it’s you",
            line: "Confirm on Studio, or in Alfonso on your phone.".into(),
            until: Some("Open until 14:32.".into()),
        }
    );
    setup.confirm_by_ms = None;
    setup.first_computer = None;
    assert_eq!(
        show(&setup, true, Limit::Fifty).body,
        Body::Waiting {
            heading: "Verify it’s you",
            line: "Confirm on this computer.".into(),
            until: None,
        }
    );
    let there = show(&setup, false, Limit::Fifty);
    assert!(
        matches!(&there.body, Body::Waiting { line, .. } if line == "Confirm on Test VM."),
        "{:?}",
        there.body
    );
    assert_eq!(status(setup.state), ("Turning on backup", Tone::Quiet));
    setup.state = State::SettingUp;
    let face = show(&setup, true, Limit::Fifty);
    assert!(face.buttons.is_empty());
    assert_eq!(
        face.body,
        Body::Running {
            heading: "Setting up…".into(),
            line: "This takes less than a minute."
        }
    );
    assert_eq!(status(setup.state), ("Turning on backup", Tone::Quiet));
    setup.state = State::On;
    assert!(card(&setup, ASKED, true, "", Limit::Fifty, NOW, Zone::Utc).is_none());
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
    let face = card(
        &setup,
        Known::default(),
        true,
        "",
        Limit::Fifty,
        NOW,
        Zone::Utc,
    )
    .unwrap();
    assert_eq!(face.buttons, [Button::Cancel]);
}

#[test]
fn backup_setup_a_ready_computer_offers_the_existing_backups() {
    let mut setup = existing(vec![
        paired("mini", Some("Mini"), ComputerState::Away, None),
        paired("studio", Some("Studio"), ComputerState::Ready, None),
        paired("study", Some("Study"), ComputerState::Unavailable, None),
    ]);
    let face = show(&setup, true, Limit::Fifty);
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
    assert_eq!(Button::UseBackups.label(None), "Use these backups");

    setup.reason = Some(Reason::Declined);
    assert_eq!(
        approval(show(&setup, true, Limit::Fifty)).failure,
        Some("You declined, so nothing changed.".into())
    );
    // A computer going away during a failed try does not displace a ready one.
    setup.reason = Some(Reason::ComputerAway);
    assert_eq!(approval(show(&setup, true, Limit::Fifty)).failure, None);

    setup.reason = None;
    let face = show(&setup, false, Limit::Fifty);
    assert_eq!(face.title, "Back up Test VM");
    assert_eq!(
        approval(face).paragraphs[1],
        "Use them on Test VM too, and Test VM is backed up with them. Every computer in your backup can read everything in it."
    );
}

#[test]
fn backup_setup_b_asks_for_one_away_computer_without_offering_to_join() {
    let mut setup = existing(vec![paired(
        "studio",
        Some("Studio"),
        ComputerState::Away,
        Some(AT_09_12),
    )]);
    let face = show(&setup, true, Limit::Fifty);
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
    assert_eq!(approval(show(&setup, true, Limit::Fifty)).detail, None);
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
    let face = show(&setup, true, Limit::Fifty);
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
    let face = show(&setup, true, Limit::Fifty);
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
        assert_eq!(
            approval(show(&setup, true, Limit::Fifty)).detail,
            Some(expected.into())
        );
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
    let face = show(&setup, true, Limit::Fifty);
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
    let face = show(&setup, true, Limit::Fifty);
    assert!(face.buttons.is_empty());
    assert_eq!(
        approval(face).paragraphs[1],
        "Your other computers are on, but they can’t share their backups yet. Update CortexKit on one of them, then this page goes on by itself."
    );
}

#[test]
fn backup_setup_recorded_computers_keep_away_and_unavailable_apart() {
    let face = show(&existing(recorded_computers()), true, Limit::Fifty);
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
    let face = show(&existing(computers), true, Limit::Fifty);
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
    let face = show(&setup, true, Limit::Fifty);
    assert_eq!(face.buttons, [Button::Pair, Button::UnknownComputer]);
    assert_eq!(Button::Pair.label(Some("Studio")), "Pair with Studio…");
    assert_eq!(
        approval(face),
        Approval {
            paragraphs: vec![
                "Your account already has backups from Studio, since 3 December.".into(),
                "Pair this computer with Studio first. Both screens show a six-digit code; check that they match. Then you can use its backups here.".into(),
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
fn backup_setup_c_handles_a_missing_name() {
    let setup = Setup {
        first_computer: Some(First {
            name: None,
            since_ms: Some(DECEMBER_3),
        }),
        ..existing(Vec::new())
    };
    assert_eq!(Button::Pair.label(None), "Pair with your other computer…");
    assert_eq!(
        approval(show(&setup, true, Limit::Fifty)),
        Approval {
            paragraphs: vec![
                "Your account already has backups from another computer, since 3 December.".into(),
                "Pair this computer with another computer first. Both screens show a six-digit code; check that they match. Then you can use its backups here.".into(),
            ],
            detail: None,
            failure: None,
            command: None,
            helper: None,
            recovery_note: Some(
                "Is that computer gone for good? Alfonso can’t open its backups with your recovery key yet."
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
            Some("Nobody confirmed in time, so nothing changed."),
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
            approval(show(&setup, true, Limit::Fifty)).failure,
            expected.map(str::to_owned)
        );
    }
    let mut setup = existing(Vec::new());
    setup.reason = Some(Reason::ComputerAway);
    assert_eq!(
        approval(show(&setup, true, Limit::Fifty)).failure,
        Some("Studio isn’t answering right now. Nothing changed.".into())
    );
    setup.reason = Some(Reason::NotPaired);
    let face = show(&setup, true, Limit::Fifty);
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
        show(&setup, true, Limit::Fifty).body,
        Body::Waiting {
            heading: "Verify it’s you",
            line: "Confirm on Studio, or in Alfonso on your phone.".into(),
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
            show(&setup, true, Limit::Fifty).body,
            Body::Waiting {
                heading: "Verify it’s you",
                line: "Confirm on Studio, or in Alfonso on your phone.".into(),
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
    let face = card(&setup, ASKED, true, "", Limit::Fifty, NOW, Zone::Utc).unwrap();
    assert_eq!(face.buttons, [Button::Cancel]);
    assert_eq!(
        face.body,
        Body::Running {
            heading: "Waiting for Studio…".into(),
            line: "Turn it on again, and this goes on by itself.",
        }
    );
    setup.waiting_for = None;
    assert_eq!(
        show(&setup, true, Limit::Fifty).body,
        Body::Running {
            heading: "Waiting for the other computer…".into(),
            line: "Turn it on again, and this goes on by itself.",
        }
    );
    setup.reason = Some(Reason::Interrupted);
    assert_eq!(
        show(&setup, true, Limit::Fifty).body,
        Body::Running {
            heading: "Setting up…".into(),
            line: "This takes less than a minute.",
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
        (Reason::Internal, "Backup couldn’t be turned on."),
    ] {
        let face = show(
            &Setup {
                state: State::Failed,
                reason: Some(reason),
                ..Setup::default()
            },
            true,
            Limit::Fifty,
        );
        assert_eq!(face.buttons, [Button::TryAgain]);
        assert_eq!(face.body, Body::Message(words.into(), Tone::Danger));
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
        let face = card(&setup, ASKED, here, "Studio", Limit::Fifty, NOW, Zone::Utc).unwrap();
        assert_eq!(face.buttons, [Button::Cancel]);
        assert_eq!(
            face.body,
            Body::Running {
                heading: heading.into(),
                line: "It’s locked or still starting. This goes on by itself once it answers.",
            }
        );
    }
    // Nobody started this one, so there is nothing to cancel.
    let started = show(&setup, true, Limit::Fifty).body;
    setup.request_key = None;
    let face = show(&setup, true, Limit::Fifty);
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
        show(&setup, true, Limit::Fifty)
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
            Limit::Fifty,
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
fn backup_setup_the_page_with_the_limit_says_what_the_recovery_key_will_open() {
    assert_eq!(
        recovery_key_line(),
        "Your recovery key will open your backups on a new computer, even if you lose every other one. Alfonso can’t do that yet."
    );
}

#[test]
fn backup_setup_a_list_not_known_yet_offers_no_pairing() {
    let setup = Setup {
        computers: None,
        ..existing(Vec::new())
    };
    let face = show(&setup, true, Limit::Fifty);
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
    let face = show(&looking(State::Off, true), true, Limit::Fifty);
    assert_eq!(
        face.body,
        Body::Message("Looking for your backups…".into(), Tone::Quiet)
    );
    assert!(face.buttons.is_empty());
    assert_eq!(
        row_words(&looking(State::Off, true)),
        ("Looking for your backups…", false)
    );
    let face = show(&looking(State::Off, false), true, Limit::Fifty);
    assert_eq!(face.buttons, [Button::TurnOn]);
}

#[test]
fn backup_setup_another_computer_is_paired_and_signed_in_there() {
    let face = show(&existing(Vec::new()), false, Limit::Fifty);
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
    let face = show(&setup, true, Limit::Fifty);
    assert_eq!(face.title, "Back up this computer");
    assert_eq!(face.buttons, [Button::UseBackups]);
    assert_eq!(
        approval(face).paragraphs,
        [
            "This computer was removed from your backups.",
            "Use your backups here again, and this computer is backed up with them as before. Every computer in your backup can read everything in it.",
        ]
    );
    let face = show(&setup, false, Limit::Fifty);
    assert_eq!(face.buttons, [Button::UseBackups]);
    assert_eq!(
        approval(face).paragraphs[0],
        "Test VM was removed from your backups."
    );
    // An attempt that ends without success comes back to where it began.
    setup.reason = Some(Reason::Declined);
    let face = show(&setup, true, Limit::Fifty);
    assert_eq!(face.buttons, [Button::UseBackups]);
    assert_eq!(
        approval(face).failure,
        Some("You declined, so nothing changed.".into())
    );

    let setup = returning(State::KeysLost, ready);
    assert_eq!(
        approval(show(&setup, true, Limit::Fifty)).paragraphs[0],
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
    let face = show(&returning(State::Removed, vec![away]), true, Limit::Fifty);
    assert!(face.buttons.is_empty());
    assert_eq!(
        approval(face).paragraphs[1],
        "Turn on Studio to use your backups here. This page goes on by itself when it’s back."
    );
    // The backups are the person's own: nothing asks about an unknown
    // computer, and there is nothing to press from another one.
    let nobody = returning(State::Removed, Vec::new());
    let face = show(&nobody, true, Limit::Fifty);
    assert_eq!(face.buttons, [Button::Pair]);
    assert!(show(&nobody, false, Limit::Fifty).buttons.is_empty());
    // Which computers could let it in isn't known yet.
    let unread = Setup {
        state: State::Removed,
        ..Setup::default()
    };
    let face = show(&unread, true, Limit::Fifty);
    assert_eq!(
        face.body,
        looking("This computer was removed from your backups.")
    );
    assert!(face.buttons.is_empty());
}

#[test]
fn backup_setup_keys_that_no_computer_has_offer_no_pairing() {
    let mut setup = returning(State::KeysLost, Vec::new());
    assert_eq!(show(&setup, true, Limit::Fifty).buttons, [Button::Pair]);
    assert_eq!(row_words(&setup), ("Lost its backup keys", true));
    setup.alone = true;
    let face = show(&setup, true, Limit::Fifty);
    assert_eq!(
        face.body,
        Body::Message(
            "This computer lost its backup keys. No other computer has them. Your recovery key will open your backups. Alfonso can’t do that yet.".into(),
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
        let face = show(&way_back(name), true, Limit::Fifty);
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
    let alone = show(&way_back("overview_keys_lost_alone"), true, Limit::Fifty);
    assert!(alone.buttons.is_empty());
    assert!(matches!(alone.body, Body::Message(_, Tone::Danger)));
    let nobody = show(
        &way_back("overview_removed_no_computer"),
        true,
        Limit::Fifty,
    );
    assert_eq!(nobody.buttons, [Button::Pair]);
    let replacing = show(&way_back("overview_replacing"), true, Limit::Fifty);
    assert!(replacing.buttons.is_empty());
}

/// An attempt that ended leaves the list of computers out for a moment, and
/// the page says why it ended all the same.
#[test]
fn backup_setup_recorded_ends_say_why_before_the_computers_are_known() {
    assert_eq!(
        show(&way_back("overview_removed"), true, Limit::Fifty).body,
        looking("This computer was removed from your backups.")
    );
    for (reason, words) in [
        ("cancelled", "Cancelled. Nothing changed."),
        ("declined", "You declined, so nothing changed."),
        ("timed_out", "Nobody confirmed in time, so nothing changed."),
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
        let face = show(
            &way_back(&format!("overview_removed_{reason}")),
            true,
            Limit::Fifty,
        );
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
        card(&setup, known, true, "", Limit::Fifty, NOW, Zone::Utc).unwrap()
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
        assert_eq!(none.buttons[0].label(None), "Try again");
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
