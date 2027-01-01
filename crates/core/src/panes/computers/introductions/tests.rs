use serde_json::{Value, json};

use super::*;
use crate::wire::computers::introductions::{Follow, IntroducedBy};
use crate::wire::computers::{Device, inventory, list_reply};
use crate::wire::pairing::{self as wire_pairing, Pairing};

const LAPTOP: &str = "563178cd0442e9e27edfc5837991a6b7";
const SERVER: &str = "80b46baa117fd1cda07a7a0f1e07e5a5";
const STUDIO: &str = "53478650902321eca613e5b638a18b2e";

fn cases() -> Vec<Value> {
    let suite: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/introduce-v1/operations.json"
    ))
    .unwrap();
    suite["cases"].as_array().unwrap().clone()
}

fn case(id: &str) -> Value {
    cases().into_iter().find(|case| case["name"] == id).unwrap()
}

fn with_inventory(reply: &Value) -> Computers {
    let (inventory, unreadable) = inventory(&serde_json::to_vec(reply).unwrap()).unwrap();
    assert!(unreadable.is_empty(), "{unreadable:?}");
    let mut held = Computers::default();
    held.inventory = Some(inventory);
    held.introduction_epoch = Some(2);
    held
}

fn read(id: &str) -> Computers {
    with_inventory(&case(id)["reply"])
}

fn only_row(held: &Computers) -> Row {
    let Rows::Listed(mut listed) = rows(held, false) else {
        panic!("one pair is not folded")
    };
    assert_eq!(listed.len(), 1);
    listed.pop().unwrap()
}

#[test]
fn recorded_missing_pairs_give_their_lines_and_controls() {
    for (id, sentence, can_pair) in [
        ("not_paired", "laptop isn’t paired with server.", true),
        (
            "waiting_for_connection",
            "laptop and server are paired as soon as laptop is connected.",
            false,
        ),
        (
            "waiting_for_person",
            "server asks you whether it may pair with laptop. Answer it on your phone or in Alfonso.",
            false,
        ),
        (
            "waiting_for_person_without_a_way_to_ask",
            "server asks you whether it may pair with laptop. Answer it on your phone or in Alfonso.",
            false,
        ),
        (
            "waiting_for_account",
            "laptop and server are being paired…",
            false,
        ),
        (
            "waiting_for_update",
            "Update server to pair it with laptop.",
            false,
        ),
        (
            "refused_declined",
            "You said no on server, so it isn’t paired with laptop.",
            true,
        ),
        (
            "refused_no_answer",
            "server asked whether it may pair with laptop, and got no answer.",
            true,
        ),
        (
            "refused_machine_already_paired",
            "server already has a paired computer with the same identity as laptop. If that’s laptop from before it was set up again, unpair the old one on server and try again. If one is a copy of the other, CortexKit can’t use the copy as a computer of its own: install it on a system that never had CortexKit.",
            true,
        ),
        (
            "refused_removed",
            "laptop and server couldn’t be paired.",
            true,
        ),
        (
            "refused_changed",
            "laptop and server couldn’t be paired.",
            true,
        ),
        (
            "refused_ended",
            "laptop and server couldn’t be paired.",
            true,
        ),
        (
            "refused_unknown",
            "laptop and server couldn’t be paired.",
            true,
        ),
        (
            "refused_too_many",
            "server is paired with too many computers.",
            false,
        ),
    ] {
        let row = only_row(&read(&format!("missing_link_{id}")));
        assert_eq!(row.words, sentence, "{id}");
        assert_eq!(row.review.is_some(), can_pair, "{id}");
        assert_eq!(
            row.way_out.is_some(),
            id.starts_with("waiting_for_person"),
            "{id}"
        );
    }
    // The command names the computer that introduces them, and keeps what
    // the server allowed before.
    let held = read("missing_link_waiting_for_person");
    let here = held
        .inventory
        .as_ref()
        .unwrap()
        .fingerprint
        .clone()
        .unwrap();
    assert_eq!(
        only_row(&held).way_out,
        Some(format!(
            "If server has no screen and nothing asks you, run `ck callosum remote-pair allow {here} --add-classes computer` there."
        ))
    );
    let mut old = read("no_missing_link");
    assert!(old.inventory.as_ref().unwrap().missing_links.is_none());
    assert_eq!(rows(&old, false), Rows::Listed(Vec::new()));
    old.introduction_epoch = None;
    assert_eq!(rows(&old, false), Rows::Listed(Vec::new()));
    assert!(computer_switch(&old, SERVER, false, "studio").is_none());
}

#[test]
fn companion_connection_wait_takes_precedence_until_the_addition_ends() {
    let mut held = read("missing_link_not_paired");
    let pair = only_row(&held).pair;
    let old_review = review(&held, &pair).expect("ordinary unpaired row");
    let mut waiting =
        case("missing_link_waiting_for_connection")["reply"]["missing_links"][0].clone();
    // Either ordering identifies the same pair.
    waiting["left"] = pair.right.clone().into();
    waiting["right"] = pair.left.clone().into();
    let mut inventory = case("missing_link_not_paired")["reply"].clone();
    inventory["missing_links"]
        .as_array_mut()
        .unwrap()
        .push(waiting.clone());
    let pending = with_inventory(&inventory);
    let row = only_row(&pending);
    assert_eq!(
        row.words,
        "laptop and server are paired as soon as laptop is connected."
    );
    assert!(row.button.is_none() && row.review.is_none());
    assert_eq!(press(&pending, &old_review), None);

    let over = only_row(&held);
    assert_eq!(over.words, "laptop isn’t paired with server.");
    assert_eq!(over.button.unwrap().label, PAIR_THEM);

    held = read("missing_link_refused_removed");
    let taken_back = only_row(&held);
    assert_eq!(taken_back.words, "laptop and server couldn’t be paired.");
    assert_eq!(taken_back.button.unwrap().label, PAIR_THEM);
}

#[test]
fn unfamiliar_reasons_never_turn_into_a_connection_wait() {
    for (id, key, can_pair) in [
        ("missing_link_refused_declined", "reason", true),
        ("missing_link_waiting_for_connection", "waiting_for", false),
        ("missing_link_not_paired", "state", false),
    ] {
        let mut reply = case(id)["reply"].clone();
        reply["missing_links"][0][key] = "unknown-to-this-app".into();
        let row = only_row(&with_inventory(&reply));
        assert_eq!(
            row.words,
            "laptop and server aren’t paired with each other."
        );
        assert_eq!(row.review.is_some(), can_pair);
    }
}

#[test]
fn the_recorded_refusals_never_put_the_service_code_or_fingerprint_on_the_page() {
    for (id, line) in [
        ("introduce_declined", "You declined, so nothing changed."),
        (
            "introduce_not_paired",
            "One of the two is no longer paired with this computer.",
        ),
        (
            "introduce_bad_request",
            "laptop and server couldn’t be paired.",
        ),
    ] {
        let reply = case(id)["reply"].clone();
        let mut body = subc_protocol::ErrorBody::new(
            reply["code"].as_str().unwrap(),
            reply["message"].as_str().unwrap(),
        );
        body.detail = reply.get("detail").cloned();
        let error = subc_client_rs::CallError::Module(body);
        let failure = crate::wire::computers::introductions::refusal(&error);
        assert_eq!(failure_words(&failure, "laptop", "server"), line);
    }
}

#[test]
fn four_pairs_fold_and_a_changed_pair_needs_a_new_press() {
    let mut held = read("missing_link_not_paired");
    let drawn = only_row(&held).review.unwrap();
    assert_eq!(drawn.operation().kind, "callosum.introduce");
    assert_eq!(drawn.operation().target, format!("{LAPTOP}/{SERVER}"));
    assert_eq!(drawn.operation().choice, r#"["laptop","server"]"#);
    assert_eq!(press(&held, &drawn), Some(Pair::new(LAPTOP, SERVER)));
    held.inventory.as_mut().unwrap().devices[0].name = Some("renamed".into());
    assert_eq!(press(&held, &drawn), None);
    held.inventory.as_mut().unwrap().devices[0].name = Some("laptop".into());
    held.inventory
        .as_mut()
        .unwrap()
        .missing_links
        .as_mut()
        .unwrap()[0]
        .state = LinkState::Refused;
    assert_eq!(
        press(&held, &drawn),
        None,
        "a different retryable line still needs a press"
    );

    let inventory = held.inventory.as_mut().unwrap();
    for (id, name) in [("mini", "mini"), ("shed", "shed"), ("loft", "loft")] {
        inventory.devices.push(Device {
            class: "computer".into(),
            fingerprint: id.into(),
            name: Some(name.into()),
            trust: Some("verified".into()),
            ..Device::default()
        });
        inventory.missing_links.as_mut().unwrap().push(MissingLink {
            left: LAPTOP.into(),
            right: id.into(),
            state: LinkState::NotPaired,
            waiting_for: None,
            on: None,
            reason: None,
        });
    }
    assert_eq!(
        rows(&held, false),
        Rows::Folded("4 pairs of your computers aren’t paired with each other.".into())
    );
    let Rows::Listed(rows) = rows(&held, true) else {
        panic!("Show opens the list")
    };
    assert_eq!(rows.len(), 4);
}

fn candidates(names: &[(&str, &str, &str)]) -> crate::wire::computers::Candidates {
    let devices: Vec<_> = names
        .iter()
        .map(|(fingerprint, name, state)| {
            json!({
                "fingerprint": fingerprint, "name": name, "platform": "macos", "state": state
            })
        })
        .collect();
    list_reply(&serde_json::to_vec(&json!({"registry": "ready", "devices": devices})).unwrap())
        .unwrap()
        .0
}

#[test]
fn recorded_code_notices_name_the_group_and_bind_it_to_the_press() {
    let mut held = read("missing_link_not_paired");
    held.read = Some(Ok(candidates(&[
        (LAPTOP, "laptop", "available"),
        (SERVER, "server", "paired"),
    ])));
    let mut pairing = Pairing::default();
    let generation = pairing.begin(LAPTOP, "laptop");
    pairing.change(generation, |session| session.window = Some(7));
    for id in [
        "pairing_watch_code_also_pairs",
        "pairing_watch_peer_confirmed_also_pairs",
    ] {
        let notice = wire_pairing::notice(&serde_json::to_vec(&case(id)["notice"]).unwrap())
            .unwrap()
            .unwrap();
        assert!(pairing.apply_notice(generation, Ok(notice)));
        let session = pairing.session.as_ref().unwrap();
        let shown = confirmation(&held, session).unwrap();
        assert_eq!(shown.words, "laptop is then also paired with server.");
        let computer = &held.read.as_ref().unwrap().as_ref().unwrap().devices[0];
        use super::super::pairing::{Action::Match, Press, UnderCode, press_reviewed};
        let shown = UnderCode {
            also: Some(shown),
            computers: None,
            replacement: None,
        };
        let Press::Send(write) = press_reviewed(Match, computer, &pairing, None, &held, &shown)
        else {
            panic!("the drawn group is still current")
        };
        assert!(write.operation().choice.contains(SERVER));
        pairing.change(generation, |session| {
            session.also_pairs.as_mut().unwrap().push(AlsoPair {
                fingerprint: "mini-fingerprint".into(),
                name: Some("mini".into()),
            })
        });
        assert_eq!(
            press_reviewed(Match, computer, &pairing, None, &held, &shown),
            Press::Ignore
        );
    }
    pairing.change(generation, |session| {
        for id in ["loft", "shed", "box"] {
            session.also_pairs.as_mut().unwrap().push(AlsoPair {
                fingerprint: id.into(),
                name: Some(id.into()),
            });
        }
    });
    assert_eq!(
        confirmation(&held, pairing.session.as_ref().unwrap())
            .unwrap()
            .words,
        "laptop is then also paired with server, mini and 3 more."
    );
}

/// The box beside the code needs the service's word that one answer takes both
/// the app and this, over a connection that lists introductions.
#[test]
fn adding_computers_is_offered_beside_the_code_only_where_one_answer_takes_both() {
    let mut held = read("no_missing_link");
    let mut pairing = Pairing::default();
    let generation = pairing.begin(LAPTOP, "laptop");
    let ask = |held: &Computers, pairing: &Pairing, ticked| {
        offered(held, pairing.session.as_ref().unwrap(), ticked)
    };
    assert_eq!(ask(&held, &pairing, true), None);
    pairing.change(generation, |session| {
        session.app_may_allow_introductions = true;
    });
    assert_eq!(ask(&held, &pairing, false), Some(false));
    assert_eq!(ask(&held, &pairing, true), Some(true));
    held.introduction_epoch = None;
    assert_eq!(ask(&held, &pairing, true), None);
}

#[test]
fn the_other_side_promises_nothing_without_a_read_and_tells_only_what_arrives() {
    let mut held = read("no_missing_link");
    let mut pairing = Pairing::default();
    let generation = pairing.begin(STUDIO, "studio");
    let mut notice = case("pairing_watch_code_also_pairs")["notice"].clone();
    notice.as_object_mut().unwrap().remove("also_pairs");
    let notice = wire_pairing::notice(&serde_json::to_vec(&notice).unwrap())
        .unwrap()
        .unwrap();
    pairing.apply_notice(generation, Ok(notice));
    let session = pairing.session.as_ref().unwrap();
    assert!(confirmation(&held, session).is_none());
    held.read = Some(Ok(candidates(&[
        (STUDIO, "studio", "available"),
        (SERVER, "server", "available"),
    ])));
    assert_eq!(
        confirmation(&held, session).unwrap().words,
        "studio may then pair this computer with your other computers, too."
    );
    held.introduction_epoch = None;
    assert!(confirmation(&held, session).is_none());
    held.introduction_epoch = Some(2);
    held.introduced_after_pairing.insert(
        STUDIO.into(),
        Follow {
            generation,
            peer_name: "studio".into(),
            promised: vec![],
            inventory_fresh: false,
            inventory_requested: false,
        },
    );
    assert!(after_pairing(&held, STUDIO).is_none());
    held.inventory = read("introduced_by").inventory.take();
    let laptop = &held.inventory.as_ref().unwrap().devices[1];
    assert_eq!(
        paired_through(&held, laptop).as_deref(),
        Some("Paired through studio")
    );
    assert_eq!(
        after_pairing(&held, STUDIO).unwrap().words,
        "This computer is paired with laptop, too."
    );
    assert!(close_progress(&mut held, STUDIO));
    assert!(after_pairing(&held, STUDIO).is_none());
}

#[test]
fn the_strip_uses_a_fresh_complete_roster_and_only_calls_the_completed_pairs_paired() {
    let mut held = read("missing_link_waiting_for_connection");
    held.introduced_after_pairing.insert(
        LAPTOP.into(),
        Follow {
            generation: 1,
            peer_name: "laptop".into(),
            promised: vec![AlsoPair {
                fingerprint: SERVER.into(),
                name: Some("server".into()),
            }],
            inventory_fresh: false,
            inventory_requested: false,
        },
    );
    assert_eq!(
        after_pairing(&held, LAPTOP).unwrap(),
        Progress {
            words: "Pairing laptop with server, too…".into(),
            offline: vec![],
        }
    );
    held.introduced_after_pairing
        .get_mut(LAPTOP)
        .unwrap()
        .inventory_fresh = true;
    assert_eq!(
        after_pairing(&held, LAPTOP).unwrap().offline,
        ["laptop isn’t connected. It follows when it’s back, within 30 days."]
    );
    held.inventory = read("missing_link_refused_declined").inventory.take();
    assert!(after_pairing(&held, LAPTOP).is_none());
    held.inventory = read("no_missing_link").inventory.take();
    assert_eq!(
        after_pairing(&held, LAPTOP).unwrap().words,
        "laptop is paired with server, too."
    );
    held.inventory
        .as_mut()
        .unwrap()
        .introduction_rows_incomplete = true;
    assert_eq!(
        after_pairing(&held, LAPTOP).unwrap().words,
        "Pairing laptop with server, too…"
    );
}

#[tokio::test]
async fn recorded_permissions_leave_computers_out_until_the_person_changes_that_switch() {
    use crate::wire::remote_pairing::{self, Class};
    let mut held = read("computer_that_may_add_computers");
    let state = RemotePairing::default();
    let mut device = paired(held.inventory.as_ref().unwrap(), SERVER)
        .unwrap()
        .clone();
    device
        .remote_pairing
        .as_mut()
        .unwrap()
        .confirm_classes
        .retain(|class| class != "phone");
    let old = super::super::actions::permission_change(&state, SERVER, Some(&device), Class::Phone)
        .unwrap();
    let switch = computer_switch(&held, SERVER, false, "studio").unwrap();
    assert_eq!(
        (switch.label.as_str(), switch.status),
        ("Add computers", "On")
    );
    let no_change = case("permission_set_leaves_computers_unchanged");
    remote_pairing::send_using(&old.write, async |op, actual, _| {
        assert_eq!(op.name(), no_change["request"]["method"]);
        assert_eq!(actual, no_change["request"]["params"]);
        Ok(serde_json::to_vec(&no_change["reply"]).unwrap())
    })
    .await
    .unwrap();

    let row = held
        .inventory
        .as_mut()
        .unwrap()
        .devices
        .iter_mut()
        .find(|row| row.fingerprint == SERVER)
        .unwrap();
    row.remote_pairing
        .as_mut()
        .unwrap()
        .confirm_classes
        .retain(|class| class != "computer");
    assert_eq!(
        computer_switch(&held, SERVER, false, "studio")
            .unwrap()
            .status,
        "Off"
    );
    let change = computer_permission_change(&held, &state, SERVER).unwrap();
    let enabled = case("permission_set_with_computers");
    remote_pairing::send_using(&change.write, async |op, actual, _| {
        assert_eq!(op.name(), enabled["request"]["method"]);
        assert_eq!(actual, enabled["request"]["params"]);
        Ok(serde_json::to_vec(&enabled["reply"]).unwrap())
    })
    .await
    .unwrap();
    held.introduction_epoch = None;
    assert!(computer_permission_change(&held, &state, SERVER).is_none());
}

#[test]
fn unpair_lists_direct_introductions_between_the_phones_and_apps_with_no_ticks() {
    let mut held = read("introduced_by");
    held.read = Some(Ok(candidates(&[
        (STUDIO, "studio", "paired"),
        (LAPTOP, "laptop", "paired"),
    ])));
    let devices = &mut held.inventory.as_mut().unwrap().devices;
    devices[0]
        .remote_pairing
        .as_mut()
        .unwrap()
        .confirmed_devices = vec!["phone".into(), "app".into()];
    for (id, class, by) in [
        ("app", "app", None),
        ("phone", "phone", None),
        ("other", "computer", Some(LAPTOP)),
    ] {
        devices.push(Device {
            class: class.into(),
            fingerprint: id.into(),
            name: Some(id.into()),
            trust: Some("verified".into()),
            introduced_by: by.map(|fingerprint| IntroducedBy {
                fingerprint: fingerprint.into(),
                name: None,
            }),
            ..Device::default()
        });
    }
    let question = super::super::unpair::question(&held, STUDIO, None, &[], None).unwrap();
    assert_eq!(
        question
            .rows
            .iter()
            .map(|(row, _)| row.fingerprint.as_str())
            .collect::<Vec<_>>(),
        ["phone", LAPTOP, "app"]
    );
    assert!(question.ticked().is_empty());
    assert_eq!(question.rows[1].0.kind, "a computer");
    assert_eq!(
        question.words(),
        "Added through studio. They stay paired unless you tick them."
    );
}

fn with_links(links: &[(&str, &str, LinkState)], names: &[(&str, Option<&str>)]) -> Computers {
    let mut held = Computers::default();
    held.introduction_epoch = Some(2);
    held.inventory = Some(Inventory {
        devices: names
            .iter()
            .map(|(id, name)| Device {
                class: "computer".into(),
                fingerprint: (*id).into(),
                name: name.map(Into::into),
                trust: Some("verified".into()),
                ..Device::default()
            })
            .collect(),
        missing_links: Some(
            links
                .iter()
                .map(|(left, right, state)| MissingLink {
                    left: (*left).into(),
                    right: (*right).into(),
                    state: state.clone(),
                    waiting_for: None,
                    on: None,
                    reason: None,
                })
                .collect(),
        ),
        ..Inventory::default()
    });
    held
}

fn listed_rows(held: &Computers) -> Vec<Row> {
    match rows(held, false) {
        Rows::Listed(rows) => rows,
        Rows::Folded(words) => panic!("folded: {words}"),
    }
}

/// Equal names get the first group of the pairing id, a host name is as short
/// as in the list, and a computer without a name begins its line with a
/// capital letter.
#[test]
fn a_line_tells_computers_apart_as_the_list_names_them() {
    let not_paired = LinkState::NotPaired;
    let held = with_links(
        &[
            (LAPTOP, SERVER, not_paired.clone()),
            (SERVER, STUDIO, not_paired.clone()),
            ("aaaa0000", STUDIO, not_paired),
        ],
        &[
            (LAPTOP, Some("laptop")),
            (SERVER, Some("laptop")),
            (STUDIO, Some("studio.zone-a.example.internal")),
            ("aaaa0000", None),
        ],
    );
    let rows = listed_rows(&held);
    let words: Vec<_> = rows.iter().map(|row| row.words.as_str()).collect();
    assert_eq!(
        words,
        [
            "laptop \u{b7} 563178cd isn’t paired with laptop \u{b7} 80b46baa.",
            "studio isn’t paired with laptop \u{b7} 80b46baa.",
            "studio isn’t paired with an unnamed computer.",
        ]
    );
    let nameless = with_links(
        &[("aaaa0000", "bbbb0000", LinkState::NotPaired)],
        &[("aaaa0000", None), ("bbbb0000", None)],
    );
    assert_eq!(
        only_row(&nameless).words,
        "An unnamed computer \u{b7} aaaa0000 isn’t paired with an unnamed computer \u{b7} bbbb0000."
    );
}

/// While one pair is on its way its button says so, the other lines keep
/// theirs, and none of them takes a press. A failure stands on its own line
/// only, and no longer than that line offers the button.
#[test]
fn a_request_on_its_way_and_a_failure_stay_on_their_own_line() {
    let mut held = with_links(
        &[
            (LAPTOP, SERVER, LinkState::NotPaired),
            (STUDIO, SERVER, LinkState::NotPaired),
        ],
        &[
            (LAPTOP, Some("laptop")),
            (SERVER, Some("server")),
            (STUDIO, Some("studio")),
        ],
    );
    let pair = Pair::new(LAPTOP, SERVER);
    held.introduction.sending = Some(pair.clone());
    let rows = listed_rows(&held);
    let labels: Vec<_> = rows
        .iter()
        .map(|row| row.button.as_ref().unwrap().label)
        .collect();
    assert_eq!(labels, [PAIRING, PAIR_THEM]);
    assert!(rows.iter().all(|row| row.review.is_none()));
    held.introduction.sending = None;
    held.introduction.failed = Some((pair, ["laptop".into(), "server".into()], Failure::Refused));
    let rows = listed_rows(&held);
    assert_eq!(
        rows.iter()
            .map(|row| (row.review.is_some(), row.failure.as_deref()))
            .collect::<Vec<_>>(),
        [
            (true, Some("laptop and server couldn’t be paired.")),
            (true, None)
        ]
    );
    let links = held.inventory.as_mut().unwrap().missing_links.as_mut();
    links.unwrap()[0].state = LinkState::Waiting;
    let rows = listed_rows(&held);
    assert_eq!((&rows[0].button, &rows[0].failure), (&None, &None));
}

/// On a service that doesn't list the operation no connection is held for
/// introductions, and then every rule stays silent.
#[test]
fn without_a_connection_for_them_nothing_is_said_of_introductions() {
    let mut held = read("missing_link_not_paired");
    held.inventory.as_mut().unwrap().devices[0].introduced_by = Some(IntroducedBy {
        fingerprint: STUDIO.into(),
        name: Some("studio".into()),
    });
    let shows = |held: &Computers| {
        let device = &held.inventory.as_ref().unwrap().devices[0];
        [
            rows(held, true) != Rows::Listed(Vec::new()),
            paired_through(held, device).is_some(),
            computer_switch(held, LAPTOP, false, "studio").is_some(),
        ]
    };
    assert_eq!(shows(&held), [true; 3]);
    held.introduction_epoch = None;
    assert_eq!(shows(&held), [false; 3]);
}

/// A computer that left the account is named with the ones it introduced here.
#[test]
fn what_a_removed_computer_introduced_is_named_as_still_paired() {
    let mut held = read("introduced_by");
    let line = "Paired here through studio, and still paired: laptop.";
    assert_eq!(still_paired(&held, STUDIO, "studio").as_deref(), Some(line));
    assert!(still_paired(&held, LAPTOP, "laptop").is_none());
    // The removed computer's own row can be gone by then.
    held.inventory.as_mut().unwrap().devices.remove(0);
    assert_eq!(still_paired(&held, STUDIO, "studio").as_deref(), Some(line));
    held.introduction_epoch = None;
    assert!(still_paired(&held, STUDIO, "studio").is_none());
}
