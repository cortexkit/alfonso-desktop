use super::*;

fn facts(system: System) -> Facts<'static> {
    Facts {
        other: "Test VM",
        here: "mac-garden",
        app: None,
        system,
        key: KeyState::Missing,
        remote: Remote::None,
        devices: Some(ConnectedDevices::NotRegistered),
        vault: None,
        busy: None,
        setup_failure: None,
        turn_off_failure: None,
        typed: None,
        typed_expired: false,
    }
}

fn on(system: System, password_only: bool) -> Facts<'static> {
    Facts {
        key: KeyState::Found { password_only },
        remote: Remote::Registered { ours: true },
        devices: Some(ConnectedDevices::Registered),
        ..facts(system)
    }
}

fn permit(permission: Permission) -> Permit<'static> {
    Permit {
        permission,
        note: None,
        typed: None,
    }
}

fn here(state: LocalState) -> Here<'static> {
    Here {
        system: System::Mac,
        key: KeyState::Found {
            password_only: false,
        },
        state,
        note: None,
        typed: None,
        registered: false,
        vault: false,
    }
}

fn paired(f: &Facts, permission: Permission) -> Row {
    paired_row(f, &permit(permission))
}

/// The row's buttons in the order they are drawn, and whether the last one
/// can be pressed.
fn controls(row: &Row) -> (Vec<&str>, bool) {
    let mut shown = Vec::new();
    if row.cancel {
        shown.push(CANCEL);
    }
    if row.turn_off {
        shown.push(TURN_OFF);
    }
    if !row.button.is_empty() {
        shown.push(row.button.as_str());
    }
    (shown, row.action != RowAction::Busy)
}

/// Says what the setup is being checked for, with nothing to press and
/// nothing under it.
fn assert_reading(row: &Row) {
    assert_eq!(row.status, "Checking approval setup\u{2026}");
    assert_eq!(row.tone, Tone::Off);
    assert_eq!(controls(row), (vec![], false));
    assert!(row.refusal.is_none() && row.note.is_none());
}

const EVERY_PERMISSION: [Permission; 12] = [
    Permission::Reading,
    Permission::Off,
    Permission::Eligible,
    Permission::Lost,
    Permission::Unverified,
    Permission::RegisteredElsewhere,
    Permission::KeyUnavailable,
    Permission::CheckFailed,
    Permission::SetupUnconfirmed,
    Permission::TurnOffUnconfirmed,
    Permission::SettingUpAgain,
    Permission::ConfirmingAgain,
];

const EVERY_LOCAL_STATE: [LocalState; 13] = [
    LocalState::Reading,
    LocalState::SettingUp,
    LocalState::TurningOff,
    LocalState::Confirming,
    LocalState::Off,
    LocalState::On,
    LocalState::DifferentKey,
    LocalState::KeyGone,
    LocalState::KeyUnavailable,
    LocalState::CheckUnavailable,
    LocalState::NotServed,
    LocalState::CheckFailed,
    LocalState::Unconfirmed,
];

#[test]
fn a_computer_other_than_a_mac_never_speaks_of_touch_id_or_fingerprints() {
    for system in [System::Windows, System::Linux] {
        for (f, permission) in [
            (on(system, false), Permission::Eligible),
            (on(system, true), Permission::Eligible),
            (facts(system), Permission::Off),
        ] {
            let row = paired(&f, permission);
            assert!(!row.status.contains("Touch ID"), "{}", row.status);
            assert!(!row.status.contains("fingerprints"), "{}", row.status);
        }
        for password_only in [false, true] {
            for state in [LocalState::On, LocalState::Off] {
                let row = here_row(&Here {
                    system,
                    key: KeyState::Found { password_only },
                    ..here(state)
                });
                assert!(!row.status.contains("Touch ID"), "{}", row.status);
                assert!(!row.status.contains("fingerprints"), "{}", row.status);
            }
        }
    }
}

/// The rows for this computer when Off, and for a paired computer when Off,
/// on for other approvals only, ready, waiting for setup to be confirmed and
/// on with a password alone: words, tone, and buttons in their order.
#[test]
fn the_main_rows_have_their_words_tone_and_buttons() {
    let portable = |f: Facts<'static>| Facts {
        other: "Portable",
        ..f
    };
    let check = |row: Row, status: &str, tone, shown: &[&str], action| {
        assert_eq!(row.status, status);
        assert_eq!(row.tone, tone, "{status}");
        assert_eq!(controls(&row), (shown.to_vec(), true), "{status}");
        assert_eq!(row.action, action, "{status}");
        assert!(row.refusal.is_none() && row.note.is_none(), "{status}");
    };
    check(
        here_row(&here(LocalState::Off)),
        "Off. Only requests that count on all your computers, and changes to settings, need it.",
        Tone::Off,
        &["Set up\u{2026}"],
        RowAction::SetUp,
    );
    check(
        paired(&portable(facts(System::Mac)), Permission::Off),
        "Off. Set up this desktop to answer approvals on Portable.",
        Tone::Off,
        &["Set up\u{2026}"],
        RowAction::SetUp,
    );
    check(
        paired(&portable(on(System::Mac, false)), Permission::Lost),
        "On for other approvals. Set up again to approve permissions on Portable.",
        Tone::Warn,
        &["Turn off", "Set up again\u{2026}"],
        RowAction::SetUpAgain,
    );
    check(
        paired(&portable(on(System::Mac, false)), Permission::Eligible),
        "On. This computer asks you to verify it\u{2019}s you when you approve.",
        Tone::On,
        &["Turn off"],
        RowAction::TurnOff,
    );
    check(
        paired(
            &portable(Facts {
                devices: Some(ConnectedDevices::ConfirmOutcomeUnknown),
                ..facts(System::Mac)
            }),
            Permission::SetupUnconfirmed,
        ),
        "Portable hasn\u{2019}t confirmed setup yet.",
        Tone::Off,
        &["Check again"],
        RowAction::CheckAgain,
    );
    // A key guarded by a password alone says so on every system, here and
    // on a paired computer alike.
    for system in [System::Mac, System::Windows, System::Linux] {
        check(
            paired(&portable(on(system, true)), Permission::Eligible),
            "On with your password. This is weaker than a fingerprint or face check.",
            Tone::Warn,
            &["Turn off"],
            RowAction::TurnOff,
        );
        check(
            here_row(&Here {
                system,
                key: KeyState::Found {
                    password_only: true,
                },
                ..here(LocalState::On)
            }),
            "On with your password. This is weaker than a fingerprint or face check.",
            Tone::Warn,
            &["Turn off"],
            RowAction::TurnOff,
        );
    }
    // A matching registration on this computer reads as ready, as a paired
    // one does.
    check(
        here_row(&here(LocalState::On)),
        "On. This computer asks you to verify it\u{2019}s you when you approve.",
        Tone::On,
        &["Turn off"],
        RowAction::TurnOff,
    );
}

/// A paired registration that names another key, or none this computer can
/// still use, keeps the set-up recovery it had before permission approvals:
/// its button says Set up again, and makes and registers a new key as the
/// first set-up did. It never vouches again for the old one.
#[test]
fn a_mismatched_paired_registration_keeps_its_set_up_recovery() {
    let again = paired(
        &Facts {
            remote: Remote::Registered { ours: false },
            ..facts(System::Mac)
        },
        Permission::RegisteredElsewhere,
    );
    assert_eq!(
        (again.status.as_str(), again.tone, controls(&again)),
        (
            "Needs setting up again: this computer\u{2019}s saved key is gone.",
            Tone::Warn,
            (vec![SET_UP_AGAIN], true)
        )
    );
    assert_eq!(again.action, RowAction::SetUp);
    let stays = Some(
        "What you allowed before stays allowed. A computer that was off then may ask you again.",
    );
    assert_eq!(again.scope, stays);
    let elsewhere = paired(
        &Facts {
            key: KeyState::Found {
                password_only: false,
            },
            devices: Some(ConnectedDevices::RegisteredElsewhere("aa".into())),
            remote: Remote::Registered { ours: false },
            ..facts(System::Windows)
        },
        Permission::RegisteredElsewhere,
    );
    assert_eq!(
        elsewhere.status,
        "Needs setting up again: this computer has a different approval key."
    );
    assert_eq!(elsewhere.action, RowAction::SetUp);
    assert_eq!(controls(&elsewhere), (vec![SET_UP_AGAIN], true));
    assert_eq!(elsewhere.scope, stays);
    // Before the key store has been looked at, nothing says which.
    assert_reading(&paired(
        &Facts {
            key: KeyState::Unknown,
            remote: Remote::Registered { ours: false },
            ..facts(System::Mac)
        },
        Permission::RegisteredElsewhere,
    ));
}

/// Absent is not off: until the first read over the current link or
/// connection answers, the row is shown saying the setup is being checked,
/// with nothing to press, rather than left out or guessed.
#[test]
fn the_row_says_checking_before_connected_devices_answers() {
    let unread = Facts {
        remote: Remote::Unknown,
        devices: None,
        ..facts(System::Mac)
    };
    assert_reading(&paired(&unread, Permission::Reading));
    // Even what an earlier link or pairing said doesn't stand in for it.
    assert_reading(&paired(&on(System::Mac, false), Permission::Reading));
    assert_reading(&here_row(&here(LocalState::Reading)));
    assert_reading(&here_row(&Here {
        key: KeyState::Unknown,
        note: Some(LocalNote::NotConfirmed),
        ..here(LocalState::Reading)
    }));
}

/// A state that isn't settled reads as being checked, with nothing to
/// press, never as Off or as setting up. Cards keep their own words.
#[test]
fn an_unsettled_state_reads_as_checking_not_off() {
    let checking = |f: Facts, permission| {
        assert_reading(&paired(&f, permission));
        assert_eq!(CardStage::of(&f, false), CardStage::Checking);
        assert_eq!(
            card(&f, CardStage::Checking, true).notice,
            Some(("Checking with Test VM\u{2026}".into(), Line::Guidance))
        );
    };
    checking(
        Facts {
            devices: Some(ConnectedDevices::Unknown),
            ..on(System::Mac, false)
        },
        Permission::Reading,
    );
    // A press's own read, such as after a Turn off whose answer was lost,
    // hides whatever the last answer said until it lands.
    for permission in [Permission::Eligible, Permission::TurnOffUnconfirmed] {
        checking(
            Facts {
                busy: Some(Busy::Checking),
                ..on(System::Mac, false)
            },
            permission,
        );
    }
    checking(
        Facts {
            key: KeyState::Unknown,
            remote: Remote::Registered { ours: false },
            devices: Some(ConnectedDevices::NotRegistered),
            ..facts(System::Mac)
        },
        Permission::RegisteredElsewhere,
    );
    // Set-up's confirmation whose answer was lost: its own read decides.
    let lost = Facts {
        busy: Some(Busy::SettingUp),
        devices: Some(ConnectedDevices::ConfirmOutcomeUnknown),
        ..facts(System::Mac)
    };
    assert_reading(&paired(&lost, Permission::SetupUnconfirmed));
    assert_eq!(CardStage::of(&lost, false), CardStage::SettingUp);
    // With no key there, Off is known whatever this computer holds.
    let off = Facts {
        key: KeyState::Unknown,
        ..facts(System::Mac)
    };
    assert!(paired(&off, Permission::Off).status.starts_with("Off."));
}

/// Only a read that hasn't answered yet, or a press's own read, reads as
/// being checked; anything a read in the background might be doing shows
/// as the state it last settled on, with its controls.
#[test]
fn only_an_unanswered_or_pressed_read_reads_as_checking() {
    let settled = on(System::Mac, false);
    for permission in EVERY_PERMISSION {
        let f = match permission {
            // What a read naming another key leaves.
            Permission::RegisteredElsewhere => Facts {
                devices: Some(ConnectedDevices::RegisteredElsewhere("aa".into())),
                remote: Remote::Registered { ours: false },
                ..on(System::Mac, false)
            },
            _ => on(System::Mac, false),
        };
        let row = paired(&f, permission);
        assert_eq!(
            row.status == READING,
            permission == Permission::Reading,
            "{permission:?}"
        );
    }
    for state in EVERY_LOCAL_STATE {
        let row = here_row(&here(state));
        assert_eq!(
            row.status == READING,
            state == LocalState::Reading,
            "{state:?}"
        );
    }
    // Ready stays ready, Turn off live, whatever is read meanwhile.
    let ready = paired(&settled, Permission::Eligible);
    assert_eq!(controls(&ready), (vec![TURN_OFF], true));
    let ready = here_row(&here(LocalState::On));
    assert_eq!(controls(&ready), (vec![TURN_OFF], true));
}

/// Facts that haven't caught up with a read that found this desktop's key
/// offer nothing that relies on them.
#[test]
fn incomplete_facts_offer_nothing_to_press() {
    // The registration Turn off and Set up again rely on isn't confirmed.
    for permission in [Permission::Eligible, Permission::Lost] {
        assert_reading(&paired(
            &Facts {
                devices: Some(ConnectedDevices::Unknown),
                ..on(System::Mac, false)
            },
            permission,
        ));
        assert_reading(&paired(
            &Facts {
                key: KeyState::Unknown,
                ..on(System::Mac, false)
            },
            permission,
        ));
    }
    // Which check guards the key isn't known yet.
    assert_reading(&here_row(&Here {
        key: KeyState::Unknown,
        ..here(LocalState::On)
    }));
    // A typed confirmation with no words to show, or none given, can't be
    // confirmed.
    for typed in [None, Some(""), Some(" \n ")] {
        let row = here_row(&Here {
            typed,
            ..here(LocalState::Confirming)
        });
        assert_eq!(
            (row.status.as_str(), controls(&row)),
            (FINISH_SETUP, (vec![SETTING_UP], false))
        );
        let row = paired_row(
            &on(System::Mac, false),
            &Permit {
                typed,
                ..permit(Permission::ConfirmingAgain)
            },
        );
        assert_eq!(
            (row.status.as_str(), controls(&row)),
            (SETTING_UP_AGAIN, (vec![SETTING_UP], false))
        );
        let row = paired(
            &Facts {
                typed,
                devices: Some(ConnectedDevices::TypedConfirmationNeeded),
                ..facts(System::Mac)
            },
            Permission::Off,
        );
        assert_ne!(row.action, RowAction::Confirm);
        assert!(!row.cancel);
    }
}

#[test]
fn set_up_refusals_say_what_the_person_can_do() {
    let refused = |reason| {
        refusal(&Facts {
            devices: Some(ConnectedDevices::Failed(DeviceFailure::Confirm(
                Failure::Refused(reason),
            ))),
            ..facts(System::Mac)
        })
        .unwrap()
    };
    assert_eq!(
        refused(ConfirmReason::VouchRefused(VouchRefusal::NotAllowed)).words,
        "Test VM doesn\u{2019}t let this computer add approval keys yet. On Test VM, open Alfonso \u{2192} Computers and allow \u{201c}mac-garden\u{201d} to add desktop apps, or run `ck callosum remote-pair allow mac-garden --add-classes app` there."
    );
    // A name that is more than one word is one argument of the command.
    assert!(
        not_allowed("Test VM", "Study computer")
            .contains("`ck callosum remote-pair allow \"Study computer\" --add-classes app`")
    );
    assert_eq!(
        refused(ConfirmReason::PeerUnreachable {
            retryable: Some(true)
        }),
        Refusal::plain("Test VM can\u{2019}t be reached right now. Nothing changed.")
    );
    assert_eq!(
        refused(ConfirmReason::ConfirmationRefused),
        Refusal::plain("Not set up. Verifying it\u{2019}s you didn\u{2019}t complete.")
    );
    // Connected Devices' own sentence for it needs no code in Details.
    let said = "Another question is open on this computer. Answer that one first, then try \
                again. No change was made.";
    assert_eq!(
        refused(ConfirmReason::Unconfirmed {
            code: "fed_operator_confirmation_refused".into(),
            sentence: said.into(),
        }),
        Refusal::plain(said)
    );
    assert_eq!(
        refused(ConfirmReason::NotPaired).words,
        "Test VM no longer lists this computer as paired. Pair them again, then set up."
    );
    assert_eq!(
        refused(ConfirmReason::Busy),
        Refusal::coded(
            "Couldn\u{2019}t set up approvals on Test VM. Nothing changed.",
            "fed_busy"
        )
    );
    let vault = |vault: Vault| {
        refusal(&Facts {
            vault: Some(Box::leak(Box::new(vault))),
            ..on(System::Windows, false)
        })
        .unwrap()
        .words
    };
    // A vault that can't take a Windows Hello key is worded as any other
    // refusal of the keys, with its code in Details.
    assert_eq!(
        refusal(&Facts {
            vault: Some(&Vault::Failed(Failure::Refused(
                PhoneKeysRefusal::InvalidParams
            ))),
            ..on(System::Windows, false)
        }),
        Some(Refusal::coded(
            "Couldn\u{2019}t set up approvals on Test VM. Nothing changed.",
            "invalid_params"
        ))
    );
    assert_eq!(
        vault(Vault::Held),
        "Alfonso on this computer may not use Test VM\u{2019}s sign-ins and keys yet. Allow it on Test VM, then set up again here."
    );
    assert_eq!(
        refusal(&Facts {
            app: Some("777abd1a"),
            vault: Some(&Vault::Held),
            devices: Some(ConnectedDevices::Registered),
            ..facts(System::Linux)
        })
        .unwrap()
        .words,
        "Alfonso on this computer may not use Test VM\u{2019}s sign-ins and keys yet. On Test VM, run `ck callosum vault-hold clear 777abd1a`, then set up again here."
    );
    assert_eq!(
        refusal(&Facts {
            typed_expired: true,
            ..facts(System::Linux)
        })
        .unwrap()
        .words,
        TYPED_EXPIRED
    );
    let failure = Failure::Refused(RemoveRefusal("fed_peer_unreachable".into()));
    assert_eq!(
        refusal(&Facts {
            turn_off_failure: Some(&failure),
            ..on(System::Mac, false)
        })
        .unwrap()
        .words,
        "Couldn\u{2019}t turn off: Test VM can\u{2019}t be reached right now. Nothing changed."
    );
}

#[test]
fn a_card_offers_set_up_then_approve_then_waits() {
    let f = facts(System::Mac);
    let not_set_up = card(&f, CardStage::NotSetUp, true);
    assert_eq!(not_set_up.button.as_deref(), Some(SET_UP_APPROVALS));
    assert_eq!(
        not_set_up.notice,
        Some((
            "This computer isn\u{2019}t set up to approve on Test VM.".into(),
            Line::Guidance
        ))
    );
    assert_eq!(
        card(&f, CardStage::SettingUp, true).notice,
        Some((
            "Verify it\u{2019}s you on this computer to let it approve on Test VM.".into(),
            Line::Guidance
        ))
    );
    let ready = on(System::Mac, false);
    assert_eq!(
        card(&ready, CardStage::Ready, true).button.as_deref(),
        Some("Approve"),
        "the check's name is the badge's, not the button's"
    );
    assert!(card(&ready, CardStage::Ready, true).check_badge);
    assert!(!card(&f, CardStage::NotSetUp, true).check_badge);
    assert_eq!(
        card(&ready, CardStage::Ready, false).button,
        None,
        "a vault card keeps Allow"
    );
    let waiting = card(&ready, CardStage::Waiting, true);
    assert_eq!(waiting.button.as_deref(), Some(WAITING));
    assert_eq!(
        waiting.notice,
        Some((
            "Verify it\u{2019}s you to approve this on Test VM.".into(),
            Line::Guidance
        ))
    );
}

/// Connected Devices' words are what Confirm confirms, so they are a
/// summary the card always shows, never advice another line may replace.
#[test]
fn a_typed_confirmation_shows_its_summary_beside_confirm() {
    let typed = Facts {
        typed: Some("Let Alfonso Desktop on this computer answer approvals from \"Test VM\"?"),
        devices: Some(ConnectedDevices::TypedConfirmationNeeded),
        ..facts(System::Mac)
    };
    assert_eq!(CardStage::of(&typed, false), CardStage::Typed);
    let face = card(&typed, CardStage::Typed, true);
    assert_eq!(face.button.as_deref(), Some(CONFIRM));
    assert_eq!(
        face.notice,
        Some((
            "Let Alfonso Desktop on this computer answer approvals from \"Test VM\"?".into(),
            Line::Summary
        ))
    );
}

#[test]
fn only_the_owner_shows_the_question_or_offers_confirmation() {
    let typed = Facts {
        typed: Some("Confirm setup on this computer?"),
        devices: Some(ConnectedDevices::TypedConfirmationNeeded),
        ..facts(System::Mac)
    };
    for (observer, words) in [
        (Observer::SameWindow, "Finish setup where you started it."),
        (Observer::OtherWindow, "Finish setup in the other window."),
    ] {
        let row = observer.row();
        assert_eq!(row.status, words);
        assert_eq!(row.action, RowAction::Busy);
        assert!(row.button.is_empty() && !row.cancel);
        assert!(row.refusal.is_none());
        assert!(!row.turn_off && row.note.is_none());
        for presence in [false, true] {
            let face = card(&typed, CardStage::Observer(observer), presence);
            assert_eq!(face.notice, Some((words.to_owned(), Line::Observer)));
            assert!(face.button.is_none() && !face.check_badge);
            let own = card(&typed, CardStage::of(&typed, false), presence);
            assert_eq!(own.button.as_deref(), Some(CONFIRM));
            assert_eq!(
                own.notice,
                Some((typed.typed.unwrap().to_owned(), Line::Summary))
            );
        }
    }
}

#[test]
fn the_countdown_rounds_up_and_stops_at_zero() {
    assert_eq!(expires_in(120_000, 6_000), "Expires in 1:54.");
    assert_eq!(expires_in(120_000, 119_001), "Expires in 0:01.");
    assert_eq!(expires_in(120_000, 130_000), "Expires in 0:00.");
}

/// A press under way shows what it waits for, with its button shown but not
/// pressable. A typed confirmation shows its whole summary in place of the
/// status, in the neutral tone, with Cancel then Confirm.
#[test]
fn presses_under_way_and_typed_confirmations() {
    let setting_up = |row: Row| {
        assert_eq!(
            (row.status.as_str(), row.tone),
            ("Verify it\u{2019}s you to finish setup.", Tone::Off)
        );
        assert_eq!(controls(&row), (vec!["Setting up\u{2026}"], false));
        assert!(row.refusal.is_none() && row.note.is_none());
    };
    setting_up(paired(
        &Facts {
            busy: Some(Busy::SettingUp),
            ..facts(System::Mac)
        },
        Permission::Off,
    ));
    setting_up(here_row(&here(LocalState::SettingUp)));
    let turning_off = |row: Row| {
        assert_eq!(
            (row.status.as_str(), row.tone),
            ("Turning off approvals\u{2026}", Tone::Off)
        );
        assert_eq!(controls(&row), (vec!["Turning off\u{2026}"], false));
        assert!(row.refusal.is_none() && row.note.is_none());
    };
    turning_off(paired(
        &Facts {
            busy: Some(Busy::TurningOff),
            ..on(System::Mac, false)
        },
        Permission::Eligible,
    ));
    turning_off(here_row(&here(LocalState::TurningOff)));
    let again = paired(&on(System::Mac, false), Permission::SettingUpAgain);
    assert_eq!(
        (again.status.as_str(), again.tone),
        (
            "On for other approvals. Verify it\u{2019}s you to finish setup.",
            Tone::Off
        )
    );
    assert_eq!(controls(&again), (vec!["Setting up\u{2026}"], false));

    let summary = "Let Alfonso Desktop on this computer answer approvals from \u{201c}Test VM\u{201d}?\nIt can then approve requests there.";
    let typed = |row: Row| {
        assert_eq!(
            (row.status.as_str(), row.tone, row.action),
            (summary, Tone::Off, RowAction::Confirm)
        );
        assert_eq!(controls(&row), (vec!["Cancel", "Confirm"], true));
        assert!(!row.turn_off && row.refusal.is_none() && row.note.is_none());
    };
    typed(paired(
        &Facts {
            typed: Some(summary),
            devices: Some(ConnectedDevices::TypedConfirmationNeeded),
            ..facts(System::Mac)
        },
        Permission::Off,
    ));
    typed(paired_row(
        &on(System::Mac, false),
        &Permit {
            typed: Some(summary),
            ..permit(Permission::ConfirmingAgain)
        },
    ));
    typed(here_row(&Here {
        typed: Some(summary),
        ..here(LocalState::Confirming)
    }));
}

/// After a change whose answer was lost and a read that didn't answer, the
/// row says the change isn't confirmed and offers only Check again. After
/// any other failed read it says the check failed. Neither claims
/// readiness, and a confirmed registration of this desktop's key keeps Turn
/// off, before Check again.
#[test]
fn lost_changes_and_failed_reads_offer_check_again() {
    let here_lost = here_row(&here(LocalState::Unconfirmed));
    assert_eq!(
        (here_lost.status.as_str(), here_lost.tone),
        (
            "This computer hasn\u{2019}t confirmed the change yet.",
            Tone::Off
        )
    );
    assert_eq!(controls(&here_lost), (vec![CHECK_AGAIN], true));
    assert_eq!(here_lost.action, RowAction::CheckAgain);
    // The read after a set-up whose answer was lost failed: nothing beneath
    // says that nothing changed.
    let read_failed = Facts {
        devices: Some(ConnectedDevices::Failed(DeviceFailure::ReadStatus(
            Failure::Unreachable,
        ))),
        ..facts(System::Mac)
    };
    let pending = paired(&read_failed, Permission::SetupUnconfirmed);
    assert_eq!(pending.status, "Test VM hasn\u{2019}t confirmed setup yet.");
    assert_eq!(controls(&pending), (vec![CHECK_AGAIN], true));
    assert_eq!(pending.refusal, None);
    // A removal that may have applied: Turn off isn't offered again.
    let removal = paired(&on(System::Mac, false), Permission::TurnOffUnconfirmed);
    assert_eq!(
        (removal.status.as_str(), removal.tone),
        ("Test VM hasn\u{2019}t confirmed the change yet.", Tone::Off)
    );
    assert_eq!(controls(&removal), (vec![CHECK_AGAIN], true));
    // A Set up again that may have applied, over a registration that stands.
    let revouch = paired(&on(System::Mac, false), Permission::Unverified);
    assert_eq!(controls(&revouch), (vec![TURN_OFF, CHECK_AGAIN], true));

    for (registered, shown) in [
        (true, vec![TURN_OFF, CHECK_AGAIN]),
        (false, vec![CHECK_AGAIN]),
    ] {
        let f = if registered {
            on(System::Mac, false)
        } else {
            facts(System::Mac)
        };
        let failed = paired(&f, Permission::CheckFailed);
        assert_eq!(
            (failed.status.as_str(), failed.tone),
            ("Couldn\u{2019}t check approval setup.", Tone::Warn)
        );
        assert_eq!(controls(&failed), (shown.clone(), true));
        assert_eq!(failed.action, RowAction::CheckAgain);
        for (state, status) in [
            (
                LocalState::CheckFailed,
                "Couldn\u{2019}t check approval setup.",
            ),
            (
                LocalState::CheckUnavailable,
                "This computer can\u{2019}t ask you to verify it\u{2019}s you right now.",
            ),
        ] {
            let row = here_row(&Here {
                registered,
                ..here(state)
            });
            assert_eq!((row.status.as_str(), row.tone), (status, Tone::Warn));
            assert_eq!(controls(&row), (shown.clone(), true));
            assert_eq!(row.action, RowAction::CheckAgain);
        }
    }
    for row in [here_lost, pending, removal] {
        assert_ne!(row.tone, Tone::On, "{}", row.status);
        assert!(!row.turn_off, "{}", row.status);
    }
}

/// A registration that counts for other approvals but can't be shown to
/// count for permissions offers Turn off then Check again. Only a paired
/// computer saying the eligibility was lost offers Set up again.
#[test]
fn only_lost_eligibility_offers_set_up_again() {
    let unverified = paired(&on(System::Mac, false), Permission::Unverified);
    assert_eq!(
        (unverified.status.as_str(), unverified.tone),
        (
            "On for other approvals. Couldn\u{2019}t verify permission approvals on Test VM.",
            Tone::Warn
        )
    );
    assert_eq!(controls(&unverified), (vec![TURN_OFF, CHECK_AGAIN], true));
    // The same with no confirmed registration to turn off.
    let unregistered = paired(
        &Facts {
            devices: Some(ConnectedDevices::Unknown),
            ..on(System::Mac, false)
        },
        Permission::Unverified,
    );
    assert_eq!(controls(&unregistered), (vec![CHECK_AGAIN], true));
    // A read naming no key for another device than this desktop's proves
    // nothing, so it offers no Set up.
    let other_device = paired(&facts(System::Mac), Permission::CheckFailed);
    assert_eq!(other_device.status, "Couldn\u{2019}t check approval setup.");
    assert_eq!(controls(&other_device), (vec![CHECK_AGAIN], true));
    for permission in EVERY_PERMISSION {
        for f in [
            on(System::Mac, false),
            facts(System::Mac),
            Facts {
                devices: Some(ConnectedDevices::Unknown),
                ..on(System::Mac, false)
            },
        ] {
            let row = paired(&f, permission);
            assert_eq!(
                row.action == RowAction::SetUpAgain,
                permission == Permission::Lost && f.set_up(),
                "{permission:?}"
            );
            assert_eq!(
                row.button == SET_UP_AGAIN,
                row.action == RowAction::SetUpAgain
                    || (permission == Permission::RegisteredElsewhere
                        && row.action == RowAction::SetUp)
            );
        }
    }
}

/// This computer's registration naming a key that is gone, or another one
/// than this desktop's, offers Set up again and says what becomes of what was
/// allowed. No sentence names a cause: the app doesn't know it.
#[test]
fn this_computers_lost_or_other_key_offers_set_up_again() {
    for system in [System::Mac, System::Windows, System::Linux] {
        for (state, status) in [
            (
                LocalState::KeyGone,
                "Needs setting up again: this computer\u{2019}s saved key is gone.",
            ),
            (
                LocalState::DifferentKey,
                "Needs setting up again: this computer has a different approval key.",
            ),
        ] {
            let row = here_row(&Here {
                system,
                ..here(state)
            });
            assert_eq!((row.status.as_str(), row.tone), (status, Tone::Warn));
            assert_eq!(controls(&row), (vec!["Set up again\u{2026}"], true));
            assert_eq!(row.action, RowAction::SetUpAgain);
            assert_eq!(
                row.scope,
                Some(
                    "What you allowed before stays allowed. A computer that was off then may \
                     ask you again."
                )
            );
        }
    }
}

/// A key this desktop can't use offers only Check again, even where a
/// registration was found. Set up needs a confirmed absence, Set up again a
/// store that doesn't hold the key, and Turn off this desktop's own
/// registration.
#[test]
fn this_computers_unavailable_key_offers_only_check_again() {
    for registered in [false, true] {
        let row = here_row(&Here {
            registered,
            ..here(LocalState::KeyUnavailable)
        });
        let status = "This computer\u{2019}s approval key is unavailable.";
        assert_eq!((row.status.as_str(), row.tone), (status, Tone::Warn));
        assert_eq!(controls(&row), (vec![CHECK_AGAIN], true));
        assert_eq!(row.action, RowAction::CheckAgain);
    }
    // A paired computer relies on a key that is locked or half-made here.
    let row = paired(
        &Facts {
            key: KeyState::Unknown,
            devices: Some(ConnectedDevices::Unknown),
            ..on(System::Mac, false)
        },
        Permission::KeyUnavailable,
    );
    assert_eq!(row.status, KEY_UNAVAILABLE);
    assert_eq!(controls(&row), (vec![CHECK_AGAIN], true));
    for state in EVERY_LOCAL_STATE {
        let row = here_row(&Here {
            registered: true,
            vault: false,
            ..here(state)
        });
        assert_eq!(
            row.action == RowAction::SetUp,
            state == LocalState::Off,
            "{state:?}"
        );
        assert_eq!(
            row.action == RowAction::TurnOff || row.turn_off,
            matches!(
                state,
                LocalState::On | LocalState::CheckFailed | LocalState::CheckUnavailable
            ),
            "{state:?}"
        );
    }
}

/// Why a press ended without a change shows on its own line beneath the row
/// that still stands, never in its place.
#[test]
fn refusal_notes_sit_under_the_row_that_stands() {
    let lost = on(System::Mac, false);
    for (note, words) in [
        (
            PermissionNote::Expired,
            "The confirmation expired. Nothing changed.",
        ),
        (PermissionNote::Wait, "Wait before trying again."),
        (
            PermissionNote::VoucherRefused,
            "This computer can\u{2019}t confirm desktops on Test VM.",
        ),
        (
            PermissionNote::NotConfirmed,
            "Approval setup wasn\u{2019}t confirmed.",
        ),
        (
            PermissionNote::Unconfirmed("You declined. No change was made.".into()),
            "You declined. No change was made.",
        ),
    ] {
        let row = paired_row(
            &lost,
            &Permit {
                note: Some(note),
                ..permit(Permission::Lost)
            },
        );
        assert_eq!(row.note.as_deref(), Some(words));
        assert_eq!(Row { note: None, ..row }, paired(&lost, Permission::Lost));
    }
    for (note, words) in [
        (
            LocalNote::Expired,
            "The confirmation expired. Nothing changed.",
        ),
        (LocalNote::Wait, "Wait before trying again."),
        (
            LocalNote::TurnOffFailed,
            "Couldn\u{2019}t turn off approvals.",
        ),
        (
            LocalNote::NotConfirmed,
            "Approval setup wasn\u{2019}t confirmed.",
        ),
        (
            LocalNote::Unconfirmed("You declined. No change was made.".into()),
            "You declined. No change was made.",
        ),
    ] {
        for state in [LocalState::Off, LocalState::On] {
            let row = here_row(&Here {
                note: Some(note.clone()),
                ..here(state)
            });
            assert_eq!(row.note.as_deref(), Some(words));
            assert_eq!(Row { note: None, ..row }, here_row(&here(state)));
        }
    }
    // Initial set-up and Turn off keep the words they had.
    let refused = paired(
        &Facts {
            devices: Some(ConnectedDevices::Failed(DeviceFailure::Confirm(
                Failure::Refused(ConfirmReason::VouchRefused(VouchRefusal::NotAllowed)),
            ))),
            ..facts(System::Mac)
        },
        Permission::Off,
    );
    assert_eq!(
        refused.refusal,
        Some(Refusal::plain(not_allowed("Test VM", "mac-garden")))
    );
    assert_eq!(refused.note, None);
    let failure = Failure::Refused(RemoveRefusal("fed_peer_unreachable".into()));
    let turn_off = paired(
        &Facts {
            turn_off_failure: Some(&failure),
            ..on(System::Mac, false)
        },
        Permission::Eligible,
    );
    assert_eq!(turn_off.action, RowAction::TurnOff);
    assert_eq!(
        turn_off.refusal.map(|refusal| refusal.words).as_deref(),
        Some(
            "Couldn\u{2019}t turn off: Test VM can\u{2019}t be reached right now. Nothing changed."
        )
    );
}

/// No row's words carry a fingerprint or a service's code: those are for
/// Details alone.
#[test]
fn no_row_text_carries_a_fingerprint_or_code() {
    let fingerprint = "ab".repeat(32);
    let removal = Failure::Refused(RemoveRefusal("fed_not_exposed".into()));
    let elsewhere = Facts {
        key: KeyState::Found {
            password_only: false,
        },
        devices: Some(ConnectedDevices::RegisteredElsewhere(fingerprint.clone())),
        remote: Remote::Registered { ours: false },
        turn_off_failure: Some(&removal),
        ..facts(System::Mac)
    };
    let read_refused = Facts {
        devices: Some(ConnectedDevices::Failed(DeviceFailure::ReadStatus(
            Failure::Refused(StatusRefusal::Unknown("fed_internal".into())),
        ))),
        setup_failure: Some(KeyFailure::Backend),
        ..on(System::Mac, false)
    };
    let mut rows = Vec::new();
    for permission in EVERY_PERMISSION {
        for note in [
            None,
            Some(PermissionNote::Expired),
            Some(PermissionNote::Wait),
            Some(PermissionNote::VoucherRefused),
            Some(PermissionNote::NotConfirmed),
        ] {
            for f in [&elsewhere, &read_refused] {
                rows.push(paired_row(
                    f,
                    &Permit {
                        note: note.clone(),
                        ..permit(permission)
                    },
                ));
            }
        }
    }
    for state in EVERY_LOCAL_STATE {
        for note in [
            None,
            Some(LocalNote::Expired),
            Some(LocalNote::Wait),
            Some(LocalNote::TurnOffFailed),
            Some(LocalNote::NotConfirmed),
        ] {
            rows.push(here_row(&Here {
                note,
                ..here(state)
            }));
        }
    }
    for row in rows {
        let refusal = row.refusal.as_ref().map(|refusal| &refusal.words);
        for text in [Some(&row.status), row.note.as_ref(), refusal]
            .into_iter()
            .flatten()
        {
            assert!(!text.contains(&fingerprint[..8]), "{text}");
            assert!(!text.contains("fed_"), "{text}");
            let hex = text
                .split(|c: char| !c.is_ascii_hexdigit())
                .map(str::len)
                .max();
            assert!(hex < Some(16), "{text}");
        }
    }
}

fn kept(state: LocalState) -> Here<'static> {
    Here {
        system: System::Linux,
        key: KeyState::NoStore,
        vault: true,
        ..here(state)
    }
}

/// This computer has no key store and the Credential Vault keeps its key.
#[test]
fn a_key_the_vault_keeps_has_its_own_words_and_controls() {
    let row = here_row(&kept(LocalState::On));
    assert_eq!(
        row.status,
        "On with your password. This is weaker than a fingerprint or face check."
    );
    assert_eq!(controls(&row), (vec![TURN_OFF], true));
    assert_eq!(
        row.scope,
        Some(
            "Approves permissions and secrets here. Settings and other computers need your phone."
        )
    );
    // Nobody is asked anything while the key is made.
    let row = here_row(&kept(LocalState::SettingUp));
    assert_eq!(row.status, "One moment\u{2026}");
    assert_eq!(controls(&row), (vec![SETTING_UP], false));
    let row = here_row(&kept(LocalState::Off));
    assert_eq!(row.status, HERE_OFF);
    assert_eq!(controls(&row), (vec![SET_UP], true));
    let row = here_row(&kept(LocalState::DifferentKey));
    assert_eq!(
        row.status,
        "Another key is registered on this computer. Set up again removes it, and this computer \
         then approves with a new one."
    );
    assert_eq!(controls(&row), (vec![SET_UP_AGAIN], true));
    assert_eq!(row.action, RowAction::SetUpAgain);
    let row = here_row(&Here {
        note: Some(LocalNote::AnotherSince),
        ..kept(LocalState::DifferentKey)
    });
    assert_eq!(
        row.note.as_deref(),
        Some("Another key was registered here meanwhile, so nothing was removed.")
    );
    let row = here_row(&kept(LocalState::NotServed));
    assert_eq!(
        row.status,
        "This computer can\u{2019}t ask you to verify it\u{2019}s you yet."
    );
    assert_eq!(controls(&row), (vec![CHECK_AGAIN], true));
    let row = here_row(&kept(LocalState::CheckFailed));
    assert_eq!(row.status, "Couldn\u{2019}t check approval setup.");
    assert_eq!(controls(&row), (vec![CHECK_AGAIN], true));
}

/// Only the row of a key the vault keeps says what it can't answer. The quiet
/// line under a key of the system's store is about what was allowed before,
/// where that key would take the place of another.
#[test]
fn a_key_in_the_systems_store_names_no_limits() {
    for state in EVERY_LOCAL_STATE {
        let replaces = matches!(state, LocalState::KeyGone | LocalState::DifferentKey);
        assert_eq!(
            here_row(&here(state)).scope,
            replaces.then_some(STAYS_ALLOWED),
            "{state:?}"
        );
    }
}

/// Without a key store nothing here can answer a paired computer, so its row
/// and its cards offer no set-up and say where to answer.
#[test]
fn a_computer_without_a_store_leaves_paired_requests_to_the_phone() {
    for permission in EVERY_PERMISSION {
        let f = Facts {
            key: KeyState::NoStore,
            ..on(System::Linux, true)
        };
        let row = paired(&f, permission);
        assert_eq!(
            row.status, "Answer Test VM\u{2019}s requests on your phone.",
            "{permission:?}"
        );
        assert_eq!(controls(&row), (vec![], false));
        assert_eq!(CardStage::of(&f, false), CardStage::Phone);
        for presence in [true, false] {
            let face = card(&f, CardStage::Phone, presence);
            assert_eq!(face.button, None);
            assert!(!face.check_badge);
            assert_eq!(
                face.notice,
                Some(("Answer this on your phone.".into(), Line::Guidance))
            );
        }
    }
}
