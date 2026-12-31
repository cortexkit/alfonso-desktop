use super::*;

const BOX: &str = "9d4177b0e2c51a0844f6b3d9c07e5a12";
const HERE: &str = "51c309aa7e42d1b86f03c4d72a90e6f5";
const WAITING: Step = Step::Waiting {
    peer_still_paired: false,
};
const CONNECTING: Step = Step::Connecting {
    peer_still_paired: false,
};

/// The strip and the presses where only the two computers pair.
fn strip(
    computer: &Candidate,
    names: Names<'_>,
    pairing: &Pairing,
    automatic: Option<&[AutomaticShare]>,
    now: i64,
) -> Vec<Part> {
    super::strip(computer, names, pairing, automatic, None, None, now)
}

fn press(action: Action, computer: &Candidate, pairing: &Pairing) -> Press {
    super::press(action, computer, pairing, None)
}

fn computer(state: &str) -> Candidate {
    Candidate {
        fingerprint: BOX.into(),
        name: "Build box".into(),
        platform: "linux".into(),
        state: state.into(),
        online: None,
        last_seen_ms: None,
    }
}

fn names() -> Names<'static> {
    Names {
        name: "Build box",
        here: "mac-garden",
        here_id: Some(HERE),
        listed: &[],
        again: false,
    }
}

fn shares() -> Vec<AutomaticShare> {
    vec![
        AutomaticShare {
            module: "ckbus".into(),
            share: "hub".into(),
            label: "Join this message hub".into(),
            description: Some("Read its status".into()),
        },
        AutomaticShare {
            module: "claustrum".into(),
            share: "vault".into(),
            label: "Use sign-ins and secrets saved here".into(),
            description: None,
        },
        AutomaticShare {
            module: "entorhinal".into(),
            share: "hub-move".into(),
            label: "Check this computer during a hub move".into(),
            description: None,
        },
    ]
}

/// A pairing with Build box at `step`, its window open since `now`.
fn at(step: Step) -> Pairing {
    let mut pairing = Pairing::default();
    let generation = pairing.begin(BOX, "Build box");
    pairing.change(generation, |session| {
        session.window = Some(7);
        session.expires_at = Some(1_000_000 + 292_000);
        session.step = step;
    });
    pairing
}

fn code(peer_confirmed: bool) -> Step {
    Step::Code {
        code: "482 913".into(),
        confirm_by: 1_000_000 + 118_000,
        peer_confirmed,
        takes_place_of: None,
    }
}

fn parts(pairing: &Pairing, automatic: Option<&[AutomaticShare]>) -> Vec<Part> {
    strip(
        &computer("available"),
        names(),
        pairing,
        automatic,
        1_000_000,
    )
}

fn words(parts: &[Part]) -> Vec<String> {
    parts
        .iter()
        .map(|part| match part {
            Part::Title(words) => format!("# {words}"),
            Part::Code(words) => format!("code {words}"),
            Part::Line(words) | Part::PeerStillPaired(words) => words.clone(),
            Part::Replacement { title, advice } => format!("# {title}\n{advice}"),
            Part::Tick { label, ticked } => {
                format!("[{}] {label}", if *ticked { "x" } else { " " })
            }
            Part::List(listed) => {
                let line = |one: &Listed| match &one.more {
                    Some(more) => format!("- {}: {more}", one.words),
                    None => format!("- {}", one.words),
                };
                listed.iter().map(line).collect::<Vec<_>>().join("\n")
            }
            Part::Refusal(words) => format!("! {words}"),
            Part::Command(words) => format!("$ {words}"),
            Part::Buttons(buttons) => buttons
                .iter()
                .map(|button| {
                    let key = button
                        .action
                        .key()
                        .map(|key| format!(" ({key})"))
                        .unwrap_or_default();
                    format!(
                        "[{}{key}{}]",
                        button.label,
                        if button.strong { " strong" } else { "" }
                    )
                })
                .collect::<Vec<_>>()
                .join(" "),
        })
        .collect()
}

#[test]
fn the_waiting_title_follows_online_without_taking_away_cancel() {
    for online in [Some(false), Some(true), None] {
        let mut candidate = computer("available");
        candidate.online = online;
        for step in [Step::Opening, WAITING, CONNECTING] {
            let pairing = at(step.clone());
            let parts = strip(&candidate, names(), &pairing, None, 1_000_000);
            let title = match step {
                Step::Connecting { .. } => "# Connecting to Build box\u{2026}".to_string(),
                _ if online == Some(false) => "# Waiting for Build box to come online".into(),
                _ => "# Waiting for Build box".into(),
            };
            assert_eq!(words(&parts)[0], title, "{step:?} / {online:?}");
            // Nothing below the title changes with `online`.
            let baseline = strip(&computer("available"), names(), &pairing, None, 1_000_000);
            assert_eq!(parts[1..], baseline[1..]);
        }
    }
}

#[test]
fn pairing_places_the_peer_still_paired_explanation_after_the_heading() {
    let note = Part::PeerStillPaired(
        "Build box still has this computer as paired. Unpair this computer there, then pair again there."
            .into(),
    );
    for (without, with) in [
        (
            WAITING,
            Step::Waiting {
                peer_still_paired: true,
            },
        ),
        (
            CONNECTING,
            Step::Connecting {
                peer_still_paired: true,
            },
        ),
    ] {
        let mut expected = parts(&at(without), None);
        expected.insert(1, note.clone());
        assert_eq!(parts(&at(with), None), expected);
    }
    for step in [Step::Opening, code(false), Step::Expired { here: true }] {
        assert!(!parts(&at(step), None).contains(&note));
    }
}

#[test]
fn an_idle_offline_computer_offers_only_a_note_until_reachable() {
    let mut candidate = computer("available");
    let pairing = Pairing::default();
    candidate.online = Some(false);
    let now = 1_800_000_000_000;
    let note = |row: &Candidate| offline_note(row, &pairing, now, Zone::Utc);
    assert_eq!(
        note(&candidate).as_deref(),
        Some(
            "This computer isn’t connected. Turn it on and check that CortexKit runs there, then pair it here."
        )
    );
    candidate.last_seen_ms = Some(now - 3_600_000);
    assert_eq!(
        note(&candidate).as_deref(),
        Some(
            "This computer isn’t connected, last seen 1 h ago. Turn it on and check that CortexKit runs there, then pair it here."
        )
    );
    assert!(strip(&candidate, names(), &pairing, None, now).is_empty());
    assert!(offers(&candidate, &pairing).is_empty());
    assert_eq!(press(Action::Pair, &candidate, &pairing), Press::Ignore);
    for online in [Some(true), None] {
        candidate.online = online;
        assert_eq!(note(&candidate), None);
        assert_eq!(offers(&candidate, &pairing), [Action::Pair]);
    }
}

/// Before a pairing, the row says what pairing turns on by itself in the
/// modules' words from Callosum's list, how pairing goes, and offers Pair.
#[test]
fn an_unpaired_computer_says_what_pairing_turns_on_and_offers_pair() {
    let shares = shares();
    assert_eq!(
        words(&parts(&Pairing::default(), Some(&shares))),
        [
            "# Build box isn\u{2019}t paired with mac-garden.",
            "Once paired, each of the two computers can do this on the other:",
            "- Join this message hub: Read its status\n- Use sign-ins and secrets saved here\n\
             - Check this computer during a hub move",
            "You can turn any of them off afterwards. Everything else stays off until you turn it \
             on.",
            HOW,
            "[Pair with Build box (p) strong]",
        ]
    );
}

/// The sentence points back at what it named in the right number, an
/// empty list says nothing is turned on, and no list (an older Callosum, or
/// a list this app couldn't read whole) leaves the sentence out.
#[test]
fn the_sentence_about_what_pairing_turns_on_follows_the_list() {
    let shares = shares();
    let last = |shares| words(&turns_on(shares)).pop().unwrap();
    assert_eq!(
        last(&shares[1..]),
        "You can turn either off afterwards. Everything else stays off until you turn it on."
    );
    assert_eq!(
        last(&shares[1..2]),
        "You can turn it off afterwards. Everything else stays off until you turn it on."
    );
    assert_eq!(
        words(&parts(&Pairing::default(), Some(&[])))[1],
        "Pairing turns nothing on by itself: everything stays off until you turn it on."
    );
    assert_eq!(
        words(&parts(&Pairing::default(), None)),
        [
            "# Build box isn\u{2019}t paired with mac-garden.",
            HOW,
            "[Pair with Build box (p) strong]",
        ]
    );
}

/// A pairing ended by an account removal says why it needs to be done again,
/// without claiming to know which computer left the account.
#[test]
fn a_computer_that_is_back_in_the_account_says_why_it_has_to_be_paired_again() {
    let again = Names {
        again: true,
        ..names()
    };
    let shown = strip(
        &computer("available"),
        again,
        &Pairing::default(),
        None,
        1_000_000,
    );
    assert_eq!(
        words(&shown),
        [
            "# Build box has to be paired with mac-garden again.",
            "One of the two was removed from your account and has joined it again. That ended the pairing.",
            HOW,
            "[Pair with Build box (p) strong]",
        ]
    );
}

/// Pair is offered only for a computer the account lists as available, and
/// only while no other pairing is under way; an ended one doesn't count.
#[test]
fn pair_waits_for_an_available_computer_and_no_other_pairing() {
    let other = |step: Step| {
        let mut pairing = Pairing::default();
        let generation = pairing.begin("ffffffffffffffffffffffffffffffff", "Studio PC");
        pairing.change(generation, |session| session.step = step);
        pairing
    };
    assert_eq!(
        offers(&computer("available"), &Pairing::default()),
        [Action::Pair]
    );
    assert!(offers(&computer("unavailable"), &Pairing::default()).is_empty());
    assert!(offers(&computer("available"), &other(WAITING)).is_empty());
    assert_eq!(
        offers(&computer("available"), &other(Step::Expired { here: true })),
        [Action::Pair]
    );
    assert_eq!(
        press(Action::Pair, &computer("available"), &other(WAITING)),
        Press::Ignore
    );
    assert!(shows(&computer("available"), &Pairing::default()));
    assert!(!shows(&computer("paired"), &Pairing::default()));
    assert!(shows(
        &computer("paired"),
        &at(Step::Paired {
            name: "Build box".into(),
            typed: false,
            took_place_of: None,
        })
    ));
}

/// While waiting, the row says what to do on the other computer, gives the
/// command with this computer's pairing id, the time left, and Cancel once
/// the window is known.
#[test]
fn waiting_says_what_to_do_there_with_the_command_and_the_time_left() {
    let waiting = words(&parts(&at(WAITING), None));
    assert_eq!(
        waiting,
        [
            "# Waiting for Build box",
            "On Build box, open Computers in Alfonso and press \u{201c}Pair with mac-garden\u{201d}. \
             With no app there, run this in a terminal on Build box:",
            "$ ck callosum pair --computer 51c309aa7e42d1b86f03c4d72a90e6f5",
            "This closes by itself in 4:52.",
            "[Cancel (c)]",
        ]
    );
    let connecting = words(&parts(&at(CONNECTING), None));
    assert_eq!(connecting[0], "# Connecting to Build box\u{2026}");
    assert_eq!(connecting[1..], waiting[1..]);
    // Before Callosum names the window there is nothing to cancel yet, and
    // no time to give.
    let mut opening = Pairing::default();
    opening.begin(BOX, "Build box");
    assert_eq!(words(&parts(&opening, None)), waiting[..3].to_vec());
    // Without this computer's pairing id there is no command to give.
    let without = strip(
        &computer("available"),
        Names {
            here_id: None,
            ..names()
        },
        &at(WAITING),
        None,
        1_000_000,
    );
    assert_eq!(
        words(&without)[1],
        "On Build box, open Computers in Alfonso and press \u{201c}Pair with mac-garden\u{201d}."
    );
    assert!(!without.iter().any(|part| matches!(part, Part::Command(_))));
}

/// The code comes with the time left to answer and the three answers; when
/// the other person already said they match, the row says so.
#[test]
fn the_code_asks_whether_both_computers_show_it() {
    assert_eq!(
        words(&parts(&at(code(false)), None)),
        [
            "# Do both computers show this code?",
            "code 482 913",
            "Compare it with the code on Build box.",
            "Answer within 1:58.",
            "[They match (m) strong] [They don\u{2019}t match (n)] [Cancel (c)]",
        ]
    );
    assert_eq!(
        words(&parts(&at(code(true)), None))[2..4],
        ["Build box says they match.", "Answer within 1:58."]
    );
}

fn next_events(id: &str) -> Vec<serde_json::Value> {
    let vectors: serde_json::Value =
        serde_json::from_str(fixture!("computer-pairing-ops-v13/cases.json")).unwrap();
    vectors["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["id"] == id)
        .unwrap()["events"]
        .as_array()
        .unwrap()
        .clone()
}

#[test]
fn callosum_recordings_the_second_person_gets_the_new_pairing_deadline() {
    let mut pairing = at(WAITING);
    let events = next_events("watch_live_to_paired");
    // At the instant the other person says yes, the first deadline has only
    // 75 seconds left, while the person here gets another full two minutes.
    let now = 4_000_000_045_000;
    let shown =
        |pairing: &Pairing| words(&strip(&computer("available"), names(), pairing, None, now));
    for event in &events[..3] {
        let notice = crate::wire::pairing::notice(&serde_json::to_vec(event).unwrap())
            .unwrap()
            .unwrap();
        pairing.apply_notice(pairing.generation(), Ok(notice));
    }
    assert_eq!(
        shown(&pairing)[2..4],
        [
            "Compare it with the code on Build box.",
            "Answer within 1:15."
        ]
    );
    let peer = crate::wire::pairing::notice(&serde_json::to_vec(&events[3]).unwrap())
        .unwrap()
        .unwrap();
    assert!(pairing.apply_notice(pairing.generation(), Ok(peer)));
    assert_eq!(
        shown(&pairing)[2..4],
        ["Build box says they match.", "Answer within 2:00."]
    );
}

#[test]
fn callosum_recordings_a_copy_has_no_old_computer_to_unpair() {
    let events = next_events("watch_failed_copy_of_this_computer");
    let event = crate::wire::pairing::step(&serde_json::to_vec(&events[0]).unwrap())
        .unwrap()
        .unwrap();
    let pairing = at(event);
    assert_eq!(
        words(&parts(&pairing, None)),
        [
            "# Nothing was paired.",
            "Build box has the same computer ID as this computer, as a copy of it would. CortexKit can’t use the copy as a computer of its own: install it on a system that never had CortexKit.",
            "[Close]",
        ]
    );
}

/// Where the app goes along, one more line under the code says what the
/// press adds, and only what will be sent: without the approval key it
/// doesn't speak of answering. The press names the same at the gate, and
/// saying that the codes differ takes nothing along.
#[test]
fn the_line_under_the_code_and_the_gate_name_what_goes_along() {
    use super::super::together::KeyAlong;
    let line = |answers: &str| {
        format!(
            "This also adds Alfonso on mac-garden to Build box: you see its Fonsos here{answers}."
        )
    };
    let device = "ab".repeat(32);
    for (approval, answers, key) in [
        (
            Some(KeyAlong::ToMake),
            " and can answer for it",
            "approval key new key",
        ),
        (None, "", "approval key none"),
    ] {
        let along = Along {
            device_key: device.clone(),
            approval,
            computers: None,
        };
        let pairing = at(code(false));
        let candidate = computer("available");
        let shown = super::strip(
            &candidate,
            names(),
            &pairing,
            None,
            Some(&along),
            None,
            1_000_000,
        );
        let mut expected = words(&parts(&pairing, None));
        expected.insert(expected.len() - 1, line(answers));
        assert_eq!(words(&shown), expected);
        let Press::Send(write) =
            super::press(Action::Match, &candidate, &pairing, Some(along.clone()))
        else {
            panic!("They match sends");
        };
        let operation = write.operation();
        assert_eq!(operation.kind, "callosum.pairing_computer_confirm");
        assert_eq!(operation.target, "7");
        assert_eq!(operation.choice, format!("match; app {device}; {key}"));
        assert_eq!(
            super::press(Action::Mismatch, &candidate, &pairing, Some(along)),
            Press::Send(Write::Answer {
                window: 7,
                matches: false,
                along: None,
                also_pairs: Vec::new(),
                take_place_of: None,
            })
        );
    }
}

/// The box says what the other computer may do here, the operation names it
/// once it is ticked, and a press drawn beside another state of it does
/// nothing.
#[test]
fn the_box_about_adding_computers_is_part_of_they_match() {
    let pairing = at(code(false));
    let candidate = computer("available");
    let held = crate::wire::computers::Computers::default();
    let along = |computers| Along {
        device_key: "ab".repeat(32),
        approval: None,
        computers,
    };
    let under = |computers| UnderCode {
        also: None,
        computers,
        replacement: None,
    };
    for (computers, line, named) in [
        (None, None, false),
        (
            Some(false),
            Some("[ ] Build box may also add computers to mac-garden"),
            false,
        ),
        (
            Some(true),
            Some("[x] Build box may also add computers to mac-garden"),
            true,
        ),
    ] {
        let along = along(computers);
        let shown = super::strip(
            &candidate,
            names(),
            &pairing,
            None,
            Some(&along),
            None,
            1_000_000,
        );
        let shown = words(&shown);
        // It stands last before the buttons.
        let last = shown[shown.len() - 2].as_str();
        assert_eq!(last.starts_with('[').then_some(last), line);
        let press = |drawn| {
            let along = Some(along.clone());
            press_reviewed(Action::Match, &candidate, &pairing, along, &held, &drawn)
        };
        let Press::Send(write) = press(under(computers)) else {
            panic!("They match sends");
        };
        let choice = write.operation().choice;
        assert_eq!(choice.ends_with("; may add computers here"), named);
        for other in [None, Some(false), Some(true)] {
            if other != computers {
                assert_eq!(press(under(other)), Press::Ignore);
            }
        }
    }
}

/// "They match" takes one press: it sends the answer at once, and the row
/// then waits on the system's prompt with no buttons.
#[test]
fn they_match_sends_on_one_press_and_the_row_waits_for_the_prompt() {
    let mut pairing = at(code(true));
    assert_eq!(
        press(Action::Match, &computer("available"), &pairing),
        Press::Send(Write::Answer {
            window: 7,
            matches: true,
            along: None,
            also_pairs: Vec::new(),
            take_place_of: None,
        })
    );
    let generation = pairing.generation();
    pairing.change(generation, |session| session.confirming = true);
    assert_eq!(
        words(&parts(&pairing, None)),
        [
            "# Verify it\u{2019}s you on mac-garden",
            "code 482 913",
            "mac-garden is asking. Answer its prompt to finish pairing.",
        ]
    );
    assert_eq!(
        press(Action::Mismatch, &computer("available"), &pairing),
        Press::Ignore
    );
}

/// Once this computer's answer went through, the row says whose turn it is and
/// never asks here again, also when the code comes once more with a later end.
#[test]
fn after_its_own_yes_the_row_waits_for_the_other_computer() {
    let mut pairing = at(code(false));
    let generation = pairing.generation();
    pairing.change(generation, |session| session.confirmed = true);
    assert_eq!(
        words(&parts(&pairing, None)),
        [
            "# Now answer on Build box",
            "code 482 913",
            "mac-garden says they match. Build box has 1:58 to answer.",
            "[Cancel (c)]",
        ]
    );
    for action in [Action::Match, Action::Mismatch] {
        let press = press(action, &computer("available"), &pairing);
        assert_eq!(press, Press::Ignore);
    }
    pairing.change(generation, |session| {
        session.step = Step::Code {
            code: "482 913".into(),
            confirm_by: 1_000_000 + 120_000,
            peer_confirmed: false,
            takes_place_of: None,
        };
    });
    assert_eq!(
        words(&parts(&pairing, None))[2],
        "mac-garden says they match. Build box has 2:00 to answer."
    );
    pairing.change(generation, |session| session.step = code(true));
    assert_eq!(
        words(&parts(&pairing, None))[..3],
        [
            "# Pairing with Build box\u{2026}",
            "code 482 913",
            "Both computers say they match.",
        ]
    );
}

/// Each press asks the gate for exactly the write it sends, and an answer
/// or a cancel already on its way is not sent again.
#[test]
fn each_press_names_its_one_operation() {
    let pairing = at(code(false));
    let sent = |action| match press(action, &computer("available"), &pairing) {
        Press::Send(write) => write.operation(),
        other => panic!("{action:?} gave {other:?}"),
    };
    let operation = |kind: &'static str, target: &str, choice: &str| Operation {
        kind,
        target: target.into(),
        choice: choice.into(),
    };
    assert_eq!(
        sent(Action::Match),
        operation("callosum.pairing_computer_confirm", "7", "match")
    );
    assert_eq!(
        sent(Action::Mismatch),
        operation("callosum.pairing_computer_confirm", "7", "mismatch")
    );
    assert_eq!(
        sent(Action::Cancel),
        operation("callosum.pairing_cancel", "7", "cancel")
    );
    match press(Action::Pair, &computer("available"), &Pairing::default()) {
        Press::Send(write) => assert_eq!(
            write.operation(),
            operation("callosum.pairing_computer_open", BOX, "pair")
        ),
        other => panic!("Pair gave {other:?}"),
    }
    assert_eq!(
        press(Action::Pair, &computer("available"), &pairing),
        Press::Ignore
    );
    let mut sending = pairing;
    let generation = sending.generation();
    sending.change(generation, |session| session.sending = true);
    for action in [Action::Match, Action::Mismatch, Action::Cancel] {
        assert_eq!(
            press(action, &computer("available"), &sending),
            Press::Ignore
        );
    }
    for (key, action) in [
        ("p", Action::Pair),
        ("m", Action::Match),
        ("n", Action::Mismatch),
        ("c", Action::Cancel),
    ] {
        assert_eq!(Action::of_key(key), Some(action));
    }
    assert_eq!(Action::of_key("u"), None);
}

/// Once the two are paired the row shows what follows in this strip's place,
/// so this one offers and says nothing more.
#[test]
fn a_finished_pairing_leaves_its_place_to_what_follows() {
    let pairing = at(Step::Paired {
        name: "Build box".into(),
        typed: false,
        took_place_of: None,
    });
    assert!(offers(&computer("paired"), &pairing).is_empty());
    assert!(parts(&pairing, None).is_empty());
}

/// An end without pairing says why in one sentence, warns when the codes
/// were found to differ elsewhere, and offers a new start beside Close.
#[test]
fn an_end_without_pairing_says_why_and_offers_a_new_start() {
    let ended = |step: Step, cancelled: bool| {
        let mut pairing = at(step);
        let generation = pairing.generation();
        pairing.change(generation, |session| session.cancelled = cancelled);
        words(&parts(&pairing, None))
    };
    let failed = |reason: &str| Step::Failed {
        reason: reason.into(),
        old_device: None,
    };
    assert_eq!(
        ended(Step::Declined { here: false }, false),
        [
            "# Nothing was paired.",
            "Build box said the codes don\u{2019}t match. If you didn\u{2019}t expect that, \
             don\u{2019}t pair: something may sit between the two computers.",
            "[Pair with Build box (p)] [Close]",
        ]
    );
    for (step, cancelled, why) in [
        (
            Step::Declined { here: true },
            false,
            "You said the codes don\u{2019}t match.",
        ),
        (Step::Expired { here: true }, true, "Pairing was cancelled."),
        (
            Step::Expired { here: true },
            false,
            "The time to pair ran out.",
        ),
        (
            Step::Expired { here: false },
            false,
            "Build box cancelled it, or its time ran out.",
        ),
        (
            failed("commit_mismatch"),
            false,
            "The two computers didn\u{2019}t arrive at the same code. If you didn\u{2019}t expect \
             that, don\u{2019}t pair: something may sit between the two computers.",
        ),
        (
            failed("confirm_failed"),
            false,
            "Verifying it\u{2019}s you didn\u{2019}t complete on mac-garden.",
        ),
        (failed("peer_failed"), false, "Pairing failed on Build box."),
        (
            failed("device_changed"),
            false,
            "Build box changed on the account during pairing.",
        ),
        (
            failed("interrupted"),
            false,
            "The connection to Build box broke off.",
        ),
        (
            failed("protocol"),
            false,
            "The computers couldn\u{2019}t connect.",
        ),
        (
            Step::Refused("There is no link to CortexKit.".into()),
            false,
            "There is no link to CortexKit.",
        ),
    ] {
        assert_eq!(ended(step.clone(), cancelled)[1], why, "{step:?}");
    }
    let mut pairing = at(Step::Expired { here: true });
    assert_eq!(
        press(Action::Close, &computer("available"), &pairing),
        Press::PutAway
    );
    assert!(matches!(
        press(Action::Pair, &computer("available"), &pairing),
        Press::Send(Write::Open { .. })
    ));
    pairing.put_away();
    assert!(pairing.session.is_none());
}

/// An answer or cancel that didn't go through says why while the pairing
/// goes on, and only then.
#[test]
fn a_refused_answer_says_why_while_the_pairing_goes_on() {
    let mut pairing = at(code(false));
    let generation = pairing.generation();
    pairing.change(generation, |session| {
        session.refusal = Some("The code is no longer waiting for an answer.".into())
    });
    let shown = parts(&pairing, None);
    assert_eq!(
        shown[shown.len() - 2],
        Part::Refusal("The code is no longer waiting for an answer.".into())
    );
    pairing.change(generation, |session| {
        session.step = Step::Expired { here: true }
    });
    assert!(
        !parts(&pairing, None)
            .iter()
            .any(|part| matches!(part, Part::Refusal(_)))
    );
}

/// The row's summary says a pairing is under way until it ends.
#[test]
fn the_summary_says_pairing_while_under_way() {
    assert_eq!(summary(&computer("available")), "Linux · Pairing\u{2026}");
    assert!(under_way(&at(WAITING), BOX));
    assert!(!under_way(&at(Step::Expired { here: false }), BOX));
    assert!(!under_way(&at(WAITING), HERE));
}

/// A computer with the ID of one that is paired here, because it was set up
/// again or is a copy: the end names the paired one, and leads to its row
/// while the list has one. Once that is unpaired it says to pair again.
#[test]
fn a_computer_with_the_id_of_a_paired_one_leads_to_that_one() {
    use crate::wire::pairing::fixtures::case;
    let ended = |id: &str| {
        let event = serde_json::to_vec(&case(id)["events"][0]).unwrap();
        at(crate::wire::pairing::step(&event).unwrap().unwrap())
    };
    let strip_with = |pairing: &Pairing, listed: &[Candidate]| {
        let names = Names { listed, ..names() };
        words(&strip(
            &computer("available"),
            names,
            pairing,
            None,
            1_000_000,
        ))
    };
    let old = |name: &str| Candidate {
        fingerprint: "9f72ea0cf49536e3c66c787f705186df".into(),
        name: name.into(),
        ..computer("paired")
    };
    let sentence = |other: &str| {
        format!(
            "Build box has the same computer ID as {other}, which is paired here. If you set \
             Build box up again, unpair the old entry first. If it\u{2019}s a copy of that \
             computer, CortexKit can\u{2019}t use the copy as a computer of its own: install it \
             on a system that never had CortexKit."
        )
    };
    let blocked = ended("watch_failed_machine_already_paired");
    for (name, other) in [
        ("Studio", "Studio"),
        ("Build box 2", "Build box 2"),
        (" build BOX ", "another entry called build BOX"),
        ("9f72ea0cf49536e3c66c787f705186df", "another entry"),
    ] {
        assert_eq!(
            strip_with(&blocked, &[old(name)]),
            [
                "# Nothing was paired.",
                sentence(other).as_str(),
                "[Show the old one strong] [Pair with Build box (p)] [Close]",
            ]
        );
    }
    assert_eq!(
        strip_with(&blocked, &[computer("available")]),
        [
            "# Nothing was paired.",
            sentence("another entry called Build box").as_str(),
            "[Pair with Build box (p)] [Close]",
        ],
        "a button with no row to go to"
    );
    assert_eq!(
        strip_with(
            &ended("watch_failed_machine_unpaired_since"),
            &[old("Studio")]
        ),
        [
            "# Nothing was paired.",
            "This computer was paired here under an old key. Pair again.",
            "[Pair with Build box (p)] [Close]",
        ]
    );
}
