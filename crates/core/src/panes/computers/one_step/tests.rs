use super::*;

const HERE: &str = "mac-garden";
const PHONE: Who<'static> = Who::Device {
    name: "Ada’s iPhone",
    class: Class::Phone,
};

fn computer(name: &str, short_fp: &str, standing: Standing) -> Computer {
    Computer {
        name: Some(name.into()),
        short_fp: short_fp.into(),
        standing,
    }
}

fn three(standings: [Standing; 3]) -> Vec<Computer> {
    let [a, b, c] = standings;
    vec![
        computer("Test VM", "1a2b3c4d", a),
        computer("office-linux", "5e6f7a8b", b),
        computer("studio-pc", "9c0d1e2f", c),
    ]
}

fn labels(card: &Card) -> Vec<(&str, &str)> {
    card.buttons
        .iter()
        .map(|b| (b.label, b.action.key()))
        .collect()
}

#[test]
fn the_same_computer_case_ships_off_and_linux_offers_neither() {
    // Off by its constant: only phones and apps get the card.
    assert_eq!(
        Offered::here(false),
        Offered {
            this_app: false,
            devices: true
        }
    );
    assert_eq!(Offered::here(true), Offered::default());
}

#[test]
fn this_app_at_rest_and_confirming() {
    let rest = card(
        HERE,
        Who::ThisApp,
        &Step::Rest {
            others: 3,
            name: None,
        },
        &[],
        &[],
        false,
        None,
    );
    assert_eq!(
        rest.title,
        "This app can’t open the chats on your other computers yet."
    );
    assert_eq!(
        rest.words.as_deref(),
        Some(
            "Pair it with your 3 other computers to see theirs too. mac-garden confirms them \
             all at once."
        )
    );
    assert_eq!(labels(&rest), [("Pair with your computers", "p")]);
    assert!(rest.buttons[0].chip);

    let one = card(
        HERE,
        Who::ThisApp,
        &Step::Rest {
            others: 1,
            name: Some("Garden shed".into()),
        },
        &[],
        &[],
        false,
        None,
    );
    assert_eq!(
        one.title,
        "This app can’t open the chats on Garden shed yet."
    );
    assert_eq!(
        one.words.as_deref(),
        Some(
            "Pair it with your other computer to see its chats, permissions and settings too. \
             mac-garden confirms it for you."
        )
    );

    let waiting = three([Standing::Waiting, Standing::Waiting, Standing::Waiting]);
    let asking = card(
        HERE,
        Who::ThisApp,
        &Step::Confirming,
        &waiting,
        &[],
        false,
        None,
    );
    assert_eq!(asking.title, "Verify it\u{2019}s you on mac-garden");
    assert_eq!(
        asking.words.as_deref(),
        Some(
            "mac-garden asks you to verify it\u{2019}s you once, for all 3 computers. Nothing \
             is sent to them before that."
        )
    );
    assert_eq!(
        asking.note.as_deref(),
        Some(
            "Each gives this app what a desktop app may do there. A desktop app never uses the vault."
        )
    );
    assert!(asking.buttons.is_empty());
    let first = &asking.rows[0];
    assert_eq!(
        (
            first.mark,
            first.name.as_str(),
            first.fingerprint.as_str(),
            first.state
        ),
        (Mark::Clock, "Test VM", "1a2b 3c4d", "Waiting")
    );
    // No code to compare shows anywhere on the card.
    assert!(asking.rows.iter().all(|row| row.detail.is_none()));
}

#[test]
fn this_app_pairing_done_and_declined() {
    let pairing = card(
        HERE,
        Who::ThisApp,
        &Step::Pairing,
        &three([Standing::Paired, Standing::Pairing, Standing::Waiting]),
        &[],
        false,
        None,
    );
    assert_eq!(pairing.title, "Pairing with your computers");
    assert_eq!(
        pairing.words.as_deref(),
        Some("mac-garden checks each connection for you.")
    );
    assert_eq!(
        pairing
            .rows
            .iter()
            .map(|r| (r.mark, r.state, r.tone))
            .collect::<Vec<_>>(),
        [
            (Mark::Check, "Paired", Tone::Good),
            (Mark::Spinner, "Pairing…", Tone::Soft),
            (Mark::Clock, "Waiting", Tone::Soft)
        ]
    );
    assert_eq!(labels(&pairing), [("Cancel", "c")]);
    assert_eq!(
        card(HERE, Who::ThisApp, &Step::Pairing, &[], &[], true, None).buttons[0].label,
        "Cancelling…"
    );

    let done = card(
        HERE,
        Who::ThisApp,
        &Step::Ended,
        &three([Standing::Paired, Standing::Paired, Standing::Paired]),
        &[],
        false,
        None,
    );
    assert_eq!(done.title, "Paired with your 3 computers");
    assert_eq!(
        done.words.as_deref(),
        Some("Their Fonsos now show in this app.")
    );
    assert_eq!(labels(&done), [("Done", "enter")]);

    let declined = card(
        HERE,
        Who::ThisApp,
        &Step::Again(Again::NotConfirmed),
        &[],
        &[],
        false,
        None,
    );
    assert_eq!(declined.title, "Nothing was paired.");
    assert_eq!(
        declined.words.as_deref(),
        Some("Verifying it’s you didn’t complete, so nothing went to your computers.")
    );
    assert_eq!(labels(&declined), [("Pair with your computers", "p")]);
}

/// Why the person's confirmation is missing shows in Callosum's own sentence;
/// an older Callosum's code reads as it did.
#[test]
fn a_missing_confirmation_shows_callosums_sentence() {
    let words = |refusal| {
        let again = Again::Refused(Failure::Refused(refusal));
        let step = Step::Again(again);
        card(HERE, Who::ThisApp, &step, &[], &[], false, None)
            .words
            .unwrap()
    };
    let said = "Nobody answered the question on this computer in time. Nothing was paired.";
    assert_eq!(words(Refusal::Unconfirmed(said.into())), said);
    assert_eq!(
        words(Refusal::Other("fed_operator_confirmation_refused".into())),
        "Connected Devices refused it (operator confirmation refused)."
    );
}

#[test]
fn some_werent_paired_each_says_why() {
    let some = card(
        HERE,
        Who::ThisApp,
        &Step::Ended,
        &three([
            Standing::Paired,
            Standing::NotAllowed,
            Standing::NoAnswer {
                check: Some(Action::Check("k".into())),
            },
        ]),
        &[],
        false,
        None,
    );
    assert_eq!(some.title, "Paired with 1 of 3 computers");
    assert_eq!(some.words, None);
    assert_eq!(
        some.rows[1].detail,
        Some((
            "office-linux doesn’t let mac-garden add apps for it. On office-linux, turn on \
             “Add desktop apps” for mac-garden in Computers, then try again."
                .into(),
            Tone::Soft
        ))
    );
    assert_eq!(some.rows[1].state, "Not paired");
    assert_eq!(some.rows[2].state, "No answer");
    assert_eq!(
        some.rows[2].detail.as_ref().map(|d| d.0.as_str()),
        Some("studio-pc’s answer didn’t arrive.")
    );
    // A lost answer is asked again, never paired again.
    assert_eq!(some.rows[2].check, Some(Action::Check("k".into())));
    assert!(some.buttons.iter().all(|b| b.action != Action::PairAll));
}

#[test]
fn a_connection_that_didnt_check_out_raises_the_alarm() {
    let mut computers = three([
        Standing::Paired,
        Standing::Intercepted,
        Standing::LeftOut {
            offered: Some("studio-pc".into()),
        },
    ]);
    computers[2].name = None;
    let alarm = card(
        HERE,
        Who::ThisApp,
        &Step::Ended,
        &computers,
        &[],
        false,
        None,
    );
    assert_eq!(alarm.title, "Paired with 1 of 3 computers");
    assert_eq!(
        alarm.alarms,
        [
            "The connection to office-linux may have been intercepted. It wasn’t paired. Don’t \
          pair with it until you know why."
        ]
    );
    assert_eq!(alarm.rows[1].mark, Mark::Alarm);
    assert_eq!(
        alarm.rows[1].detail,
        Some((
            "Its connection didn’t match what this app saw.".into(),
            Tone::Danger
        ))
    );
    let left_out = &alarm.rows[2];
    assert_eq!(
        (left_out.mark, left_out.name.as_str(), left_out.state),
        (Mark::Warning, "Unknown computer", "Left out")
    );
    assert_eq!(
        left_out.detail,
        Some((
            "mac-garden offered “studio-pc” (key 9c0d 1e2f), but your account’s list doesn’t \
             show that key, so it was left out."
                .into(),
            Tone::Warning
        ))
    );
    computers[2].standing = Standing::LeftOut { offered: None };
    let unnamed = card(
        HERE,
        Who::ThisApp,
        &Step::Ended,
        &computers,
        &[],
        false,
        None,
    );
    assert_eq!(
        unnamed.rows[2].detail.as_ref().unwrap().0,
        "mac-garden offered a computer (key 9c0d 1e2f), but your account’s list doesn’t show \
         that key, so it was left out."
    );
}

#[test]
fn a_phones_row_card_through_its_steps() {
    let rest = card(
        HERE,
        PHONE,
        &Step::Rest {
            others: 2,
            name: None,
        },
        &[],
        &[],
        false,
        None,
    );
    assert_eq!(rest.title, "Ada’s iPhone works only with mac-garden.");
    assert_eq!(
        rest.words.as_deref(),
        Some(
            "Pair it with your 2 other computers too. mac-garden confirms them all at once, \
             and your phone shows the list for you to accept."
        )
    );
    assert_eq!(labels(&rest), [("Pair with your other computers", "p")]);

    let two = |a, b| {
        vec![
            computer("Test VM", "1a2b3c4d", a),
            computer("office-linux", "5e6f7a8b", b),
        ]
    };
    let asking = card(
        HERE,
        PHONE,
        &Step::Confirming,
        &two(Standing::Waiting, Standing::Waiting),
        &[],
        false,
        None,
    );
    assert_eq!(
        asking.words.as_deref(),
        Some(
            "mac-garden asks you to verify it\u{2019}s you once, for both computers. Nothing \
             is sent to them before that."
        )
    );
    assert_eq!(
        asking.note.as_deref(),
        Some(
            "Each computer gives Ada’s iPhone its standard phone access. Using the vault there \
             still waits until you verify it\u{2019}s you on that computer."
        )
    );

    let accept = card(
        HERE,
        PHONE,
        &Step::Accepting,
        &two(Standing::Waiting, Standing::Waiting),
        &[],
        false,
        None,
    );
    assert_eq!(accept.title, "Accept on Ada’s iPhone");
    assert_eq!(
        accept.words.as_deref(),
        Some("Your phone lists both computers. Tap Accept there to go on.")
    );
    assert_eq!(labels(&accept), [("Cancel", "c")]);

    let some = card(
        HERE,
        PHONE,
        &Step::Ended,
        &two(Standing::Paired, Standing::NotAllowed),
        &[],
        false,
        None,
    );
    assert_eq!(some.title, "Ada’s iPhone is paired with 1 of 2 computers");
    assert_eq!(
        some.rows[1].detail.as_ref().unwrap().0,
        "office-linux doesn’t let mac-garden add phones for it. On office-linux, turn on “Add \
         phones” for mac-garden in Computers, then try again."
    );

    let done = card(
        HERE,
        PHONE,
        &Step::Ended,
        &two(Standing::Paired, Standing::Paired),
        &[],
        false,
        None,
    );
    assert_eq!(
        done.title,
        "Ada’s iPhone is paired with your 2 other computers"
    );
    assert_eq!(
        done.words.as_deref(),
        Some("Its Fonsos on those computers now show on the phone.")
    );
}

#[test]
fn a_typed_confirmation_reads_as_nothing_paired() {
    let refused = card(
        HERE,
        PHONE,
        &Step::Again(Again::Refused(Failure::Refused(
            Refusal::TypedConfirmationRequired,
        ))),
        &[],
        &[],
        false,
        None,
    );
    assert_eq!(refused.title, "Nothing was paired.");
    assert_eq!(
        refused.words.as_deref(),
        Some(
            "mac-garden can’t ask you to verify it\u{2019}s you, so nothing went to your computers."
        )
    );
    assert_eq!(labels(&refused), [("Pair with your other computers", "p")]);
}

#[test]
fn this_computers_report_maps_to_the_cards_steps() {
    use crate::wire::remote_pairing_batch::{Device, Snapshot, Target};
    let target = |state| Target {
        fingerprint: "1a2b3c4d".repeat(4),
        name: "Test VM".into(),
        target_key: "10".repeat(32),
        state,
    };
    let snapshot = |state, targets| Snapshot {
        batch_id: "42".repeat(16),
        state,
        device: Device {
            fingerprint: "bd".repeat(16),
            name: "Ada’s iPhone".into(),
            class: Class::Phone,
        },
        targets,
    };
    let declined = snapshot(
        State::Ended(Outcome::Declined),
        vec![target(TargetState::Skipped(Code::Declined))],
    );
    assert_eq!(step_of(&declined), Step::Again(Again::NotConfirmed));
    let turned_down = snapshot(
        State::Ended(Outcome::Declined),
        vec![target(TargetState::Declined)],
    );
    assert_eq!(step_of(&turned_down), Step::Again(Again::NotAccepted));
    assert_eq!(
        step_of(&snapshot(
            State::Offered,
            vec![target(TargetState::Waiting)]
        )),
        Step::Accepting
    );
    assert_eq!(
        step_of(&snapshot(
            State::Ended(Outcome::Completed),
            vec![target(TargetState::Granted)]
        )),
        Step::Ended
    );
    assert_eq!(standing(TargetState::Matched, false), Standing::Pairing);
    assert_eq!(standing(TargetState::Waiting, true), Standing::Cancelled);
    assert_eq!(
        standing(TargetState::Skipped(Code::ClassNotAllowed), false),
        Standing::NotAllowed
    );
    assert_eq!(
        standing(TargetState::Mismatch, false),
        Standing::Intercepted
    );
    assert_eq!(
        standing(TargetState::ResultUnknown, true),
        Standing::NoAnswer {
            check: Some(Action::Recheck)
        }
    );
}

/// Connected Devices' recorded reply, with Studio's row saying that it is
/// left out, and two more computers beside it.
fn leaving_out() -> Computers {
    use crate::wire::computers::{Device, DeviceEvent, inventory};
    let cases: serde_json::Value =
        serde_json::from_str(fixture!("devices-batch-left-out-v1/cases.json")).unwrap();
    let bytes = serde_json::to_vec(&cases["cases"][0]["reply"]).unwrap();
    let mut read = inventory(&bytes).unwrap().0;
    let more = |id: &str, name: &str, why: Option<&str>| Device {
        fingerprint: id.into(),
        name: Some(name.into()),
        class: "computer".into(),
        batch_left_out: why.map(str::to_owned),
        ..Device::default()
    };
    read.devices
        .insert(0, more("server", "Server", Some("too_many")));
    read.devices.push(more("office", "Office", None));
    read.devices.push(more("attic", "Attic", Some("asleep")));
    let mut held = Computers::default();
    held.apply_devices(DeviceEvent::Snapshot(read));
    held
}

#[test]
fn a_computer_that_is_left_out_stands_below_with_its_reason() {
    let held = leaving_out();
    assert_eq!(others(&held, "phone"), 1, "only Office takes part");
    let out = left_out(&held, Some("phone"));
    let said: Vec<_> = out.iter().map(|out| out.words.as_str()).collect();
    assert_eq!(
        said,
        [
            "Attic is left out.",
            "One question covers 16 computers. Pair Server afterwards.",
            "Studio computer needs a newer CortexKit first",
        ]
    );
    let rest = card(
        HERE,
        PHONE,
        &Step::Rest {
            others: 1,
            name: None,
        },
        &[],
        &out,
        false,
        None,
    );
    assert_eq!(rest.left_out, said);
    assert_eq!(rest.buttons.len(), 1);

    // Studio was let in after all by the time of the press.
    let studio = Computer {
        name: Some("Studio computer".into()),
        short_fp: "425ed4e4".into(),
        standing: Standing::Waiting,
    };
    let asking = card(HERE, PHONE, &Step::Confirming, &[studio], &out, false, None);
    assert_eq!(asking.left_out, said[..2]);

    // With nothing that takes part, there is nothing to press.
    let none = card(
        HERE,
        PHONE,
        &Step::Rest {
            others: 0,
            name: None,
        },
        &[],
        &out,
        false,
        None,
    );
    assert!(none.buttons.is_empty());
    assert_eq!(none.words, None);
}

/// An older version of Connected Devices sends no such member, and a computer
/// that has the phone already isn't missing anywhere.
#[test]
fn without_the_member_every_computer_counts() {
    let mut held = leaving_out();
    let inventory = held.inventory.as_mut().unwrap();
    for device in &mut inventory.devices {
        device.batch_left_out = None;
    }
    assert_eq!(others(&held, "phone"), 4);
    assert!(left_out(&held, Some("phone")).is_empty());
    let mut held = leaving_out();
    let studio = &mut held.inventory.as_mut().unwrap().devices[1];
    assert!(studio.batch_left_out.is_some());
    studio.remote_pairing = Some(crate::wire::computers::RemotePairing {
        confirm_classes: Vec::new(),
        confirmed_devices: vec!["phone".into()],
        one_app: false,
    });
    assert_eq!(left_out(&held, Some("phone")).len(), 2);
}
