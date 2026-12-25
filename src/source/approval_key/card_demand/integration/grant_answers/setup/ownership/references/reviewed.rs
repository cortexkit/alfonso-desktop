//! More states of the permission review's footer, beyond the reference states,
//! drawn from the grant driver's own states over the same page as the reference
//! pictures, to be looked at. Each is checked as the reference states are: its
//! words in order, the mark of this computer's check, a footer that stays whole and
//! pinned, the warning that ends a review for two or more computers, and notes that
//! read at 4.5:1 at least. Their pictures, written beside the others when
//! `ALFONSO_PERMISSION_PICTURES` names a folder, are for review only: no picture of
//! them is a baseline.

use alfonso_core::approval_registration::{LocalAction, LocalState};
use alfonso_core::gate::{Gate, Press};
use alfonso_core::panes::approval_key as key;

use super::*;

const KEEP_FIRST: &str =
    "Set up approvals for Portable first. You\u{2019}ll still need to choose Keep.";
const LOST_HERE: &str = "On for other approvals. Set up again to approve permissions on Portable.";
const CHECK_FAILED: &str = "Couldn\u{2019}t check approval setup.";

const REVIEWED: [Drawing; 7] = [
    Drawing {
        name: "keep-first-use",
        drive: keep_first_use,
        end: false,
        footer_only: false,
        words: &[
            "YOUR ANSWER",
            "Set up approvals",
            VERIFY,
            "1",
            "Decline",
            "2",
            KEEP_FIRST,
            LATER,
        ],
    },
    Drawing {
        name: "set-up-again",
        drive: set_up_again,
        end: false,
        footer_only: false,
        words: &[
            "YOUR ANSWER",
            "Set up again",
            VERIFY,
            "1",
            "Decline",
            "2",
            LOST_HERE,
        ],
    },
    Drawing {
        name: "setting-up-again",
        drive: setting_up_again,
        end: false,
        footer_only: false,
        words: &["YOUR ANSWER", "Setting up\u{2026}", "Decline", "2", FINISH],
    },
    Drawing {
        name: "typed-confirmation",
        drive: typed_confirmation,
        end: false,
        footer_only: false,
        words: &[
            "YOUR ANSWER",
            CHALLENGE,
            "Confirm",
            "1",
            "Cancel",
            "Decline",
            "2",
        ],
    },
    Drawing {
        name: "local-unconfirmed",
        drive: local_unconfirmed,
        end: false,
        footer_only: false,
        words: &[
            "YOUR ANSWER",
            "Check again",
            "1",
            "Decline",
            "2",
            key::HERE_UNCONFIRMED,
        ],
    },
    Drawing {
        name: "check-failed",
        drive: check_failed,
        end: false,
        footer_only: false,
        words: &[
            "YOUR ANSWER",
            "Check again",
            "1",
            "Decline",
            "2",
            CHECK_FAILED,
        ],
    },
    Drawing {
        name: "key-unavailable",
        drive: key_unavailable,
        end: false,
        footer_only: false,
        words: &["YOUR ANSWER", "Decline", "2", key::KEY_UNAVAILABLE],
    },
];

/// A typed confirmation too long to show whole beside the answers in a
/// window this short.
const TYPED_CANNOT_FIT: Drawing = Drawing {
    name: "typed-cannot-fit",
    drive: typed_confirmation_cut,
    end: false,
    footer_only: false,
    words: &["YOUR ANSWER", "Cancel", "Decline", "2", CANNOT_FIT],
};
const SHORT: (u32, u32) = (980, 360);

fn keep_first_use(w: &mut Window, runtime: &tokio::runtime::Runtime) -> Kept {
    let daemon = Daemon::install(w, runtime);
    let there = paired_review(w, &daemon, off(), &served_case("keep-existing-37-rows"));
    waits(w, &daemon, "Set up approvals", |s| {
        offer(s) == Some((GrantSetupAction::Paired, A.into()))
    });
    kept(daemon, Some(there))
}

fn set_up_again(w: &mut Window, runtime: &tokio::runtime::Runtime) -> Kept {
    let daemon = Daemon::install(w, runtime);
    let lost = lost(&w.approval);
    let there = paired_review(w, &daemon, lost, &card(ID));
    waits(w, &daemon, "Set up again", |s| {
        offer(s) == Some((GrantSetupAction::Again, A.into()))
    });
    kept(daemon, Some(there))
}

/// Set up again pressed from the number key, waiting on Connected Devices.
fn setting_up_again(w: &mut Window, runtime: &tokio::runtime::Runtime) -> Kept {
    let kept = set_up_again(w, runtime);
    let daemon = kept[0].downcast_ref::<Daemon>().expect("the daemon");
    settle_gate(w);
    keyboard::physical_number(w, '1');
    waits(w, daemon, "Set up again under way", |s| {
        setup(s) == Some(Setup::SettingUp)
    });
    kept
}

/// Local setup waiting for its typed confirmation, in a window where it
/// fits whole.
fn typed_confirmation(w: &mut Window, runtime: &tokio::runtime::Runtime) -> Kept {
    let mut daemon = Daemon::install(w, runtime);
    local_review(w, &daemon);
    settle_gate(w);
    keyboard::physical_number(w, '1');
    waits(w, &daemon, "the first local registration", |_| {
        daemon.calls().contains(&REGISTER.into())
    });
    daemon.release();
    waits(w, &daemon, "Confirm painted", input::confirm_painted);
    kept(daemon, None)
}

/// The same typed confirmation in a window too short to show it whole.
fn typed_confirmation_cut(w: &mut Window, runtime: &tokio::runtime::Runtime) -> Kept {
    let mut daemon = Daemon::install(w, runtime);
    local_review(w, &daemon);
    settle_gate(w);
    keyboard::physical_number(w, '1');
    waits(w, &daemon, "the first local registration", |_| {
        daemon.calls().contains(&REGISTER.into())
    });
    daemon.release();
    waits(w, &daemon, "Cancel without Confirm", |s| {
        waiting(s)
            && input::button_key(s, None).is_some()
            && input::button_key(s, Some(RowAction::Confirm)).is_none()
    });
    kept(daemon, None)
}

/// A change this computer made earlier whose reply and the read after it
/// were both lost, as a Computers removal leaves it.
fn local_unconfirmed(w: &mut Window, runtime: &tokio::runtime::Runtime) -> Kept {
    let daemon = local_daemon(runtime, &w.approval);
    w.rt.update(|s, _| {
        install_local(s, &daemon);
        report(s, daemon.consumer.current_epoch());
    });
    w.await_proof(None);
    w.rt.update(|s, _| {
        let registration = &mut s.data.approval_keys.registration;
        let prepared = registration.prepare_local_turn_off().unwrap();
        let now = Instant::now();
        let mut gate = Gate::settled(now);
        gate.authorize(prepared.operation(), Press::Direct, now)
            .unwrap();
        let LocalAction::Remove(ticket, _) =
            registration.start_local(prepared, &mut gate, now).unwrap()
        else {
            panic!("a Computers removal");
        };
        let Some(LocalAction::Status(read, _)) =
            registration.local_remove_finished(&ticket, Err(Failure::Malformed))
        else {
            panic!("the read after the lost removal reply");
        };
        registration.local_status_finished(&read, Err(Failure::Unreachable));
        assert_eq!(registration.local_state(), Some(LocalState::Unconfirmed));
    });
    w.list(None, &[ID]);
    open_itself(w);
    w.until("local recheck after a lost change", |s| {
        setup(s)
            == Some(Setup::CheckAgain(StatusNote::Local(
                LocalState::Unconfirmed,
            )))
    });
    vec![Box::new(daemon)]
}

/// The filing computer's status read refused.
fn check_failed(w: &mut Window, runtime: &tokio::runtime::Runtime) -> Kept {
    let daemon = Daemon::install(w, runtime);
    name_filing_computer(w);
    let there = paired(&w.approval);
    w.rt.update(|s, _| links(s, &there, None));
    waits(w, &daemon, "ordinary paired status", |s| settled(s, A));
    there.replace_with_refusal(PAIRED, json!({}), REFUSAL);
    w.list(Some(A), &[ID]);
    open_itself(w);
    waits(w, &daemon, "Check again", |s| {
        matches!(setup(s), Some(Setup::CheckAgain(_)))
    });
    kept(daemon, Some(there))
}

/// This computer's approval key only partly made.
fn key_unavailable(w: &mut Window, runtime: &tokio::runtime::Runtime) -> Kept {
    let daemon = Daemon::install(w, runtime);
    w.rt.update(|s, _| {
        s.data.approval_keys.looked_at(
            Keys {
                approval: Slot::HalfMade(None),
                deposit: Slot::Missing,
            },
            None,
        );
    });
    let there = paired_review(w, &daemon, off(), &card(ID));
    waits(w, &daemon, "a partial key", |s| {
        setup(s) == Some(Setup::KeyUnavailable)
    });
    kept(daemon, Some(there))
}

#[test]
fn the_other_states_draw_whole_over_the_page_for_review() {
    let pictures = pictures();
    for drawing in &REVIEWED {
        for size in SIZES {
            for warm in [false, true] {
                let checked = check(drawing, size, warm, None, pictures.as_deref());
                println!("{}", checked.found);
            }
        }
    }
    let checked = check(&TYPED_CANNOT_FIT, SHORT, false, None, pictures.as_deref());
    println!("{}", checked.found);
}
