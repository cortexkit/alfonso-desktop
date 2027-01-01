use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::*;
use page::{Failure, Text};

fn now(ms: i64) -> Now {
    Now {
        wall: 1_798_740_000_000 + ms,
        steady: u64::try_from(ms).unwrap(),
    }
}

pub(super) fn asking() -> Row {
    recorded_row("asking_in_the_same_network")
}

fn recording() -> Value {
    serde_json::from_str(include_str!(
        "../../../../../../fixtures/computer-add-ops-v1/rows.json"
    ))
    .unwrap()
}

#[test]
fn taking_back_waits_until_the_service_reports_taken_back() {
    let mut row = recorded_row("added_by_another_device");
    row.step = Step::TakingBack;
    assert_eq!(take_back_standing(&row), None);
    row.step = Step::TakenBack;
    assert_eq!(take_back_standing(&row), Some(TakenBack::Done));
}

#[test]
fn taking_back_ends_without_access_when_the_service_reports_over() {
    let mut row = recorded_row("added_by_another_device");
    row.step = Step::Failed;
    row.reason = Some("over".into());
    assert_eq!(take_back_standing(&row), Some(TakenBack::Done));
}

#[test]
fn taking_back_that_returns_to_waiting_for_continue_means_already_joined() {
    let mut row = recorded_row("added_with_every_link");
    assert_eq!(take_back_standing(&row), Some(TakenBack::Joined));
    row.can_take_back = true;
    assert_eq!(take_back_standing(&row), None);
}

pub(super) fn recorded_row(name: &str) -> Row {
    serde_json::from_value(recording()["rows"][name].clone()).unwrap()
}

fn looking() -> Attempt {
    let mut attempt = Attempt::default();
    assert!(matches!(
        attempt
            .submit(now(0), Zeroizing::new("6820 1475 9613".into()))
            .as_slice(),
        [Next::Write(Write::Open(_))]
    ));
    attempt
}

#[test]
fn a_retyped_code_with_a_live_approval_opens_its_exact_computer_without_writing() {
    let mut row = recorded_row("added_with_every_link");
    for step in [
        Step::Deciding,
        Step::Approving,
        Step::Added,
        Step::TakingBack,
    ] {
        row.step = step;
        let mut attempt = looking();
        assert!(
            matches!(attempt.opened(now(300), answer(row.clone())).as_slice(),
            [Next::OpenComputer(request)] if request == &row.request)
        );
        assert_eq!(
            attempt.fingerprint(&row.request),
            row.fingerprint.as_deref()
        );
    }
}

#[test]
fn a_retyped_code_for_an_ended_addition_leaves_the_field_with_the_code_over_sentence() {
    let mut row = recorded_row("added_with_every_link");
    for step in [Step::Failed, Step::TakenBack] {
        row.step = step;
        let mut attempt = looking();
        assert!(attempt.opened(now(300), answer(row.clone())).is_empty());
        assert_eq!(attempt.page().field, Some(Field::Digits));
        assert!(
            attempt
                .page()
                .texts
                .contains(&Text::Failed(Failure::CodeOver))
        );
    }
}

#[test]
fn an_unknown_open_step_gets_one_fresh_read_or_the_remainder_of_the_open_deadline() {
    let mut row = recorded_row("added_with_every_link");
    row.step = Step::InProgress;
    for fresh in [true, false] {
        let mut attempt = looking();
        assert!(matches!(
            attempt.opened(now(300), answer(row.clone())).as_slice(),
            [Next::Read]
        ));
        assert!(read(&mut attempt, row.clone(), 500, false).is_empty());
        let next = if fresh {
            read(&mut attempt, row.clone(), 600, true)
        } else {
            attempt.opening_elapsed(now(40_000))
        };
        assert!(
            matches!(next.as_slice(), [Next::OpenComputer(request)] if request == &row.request)
        );
    }
}

fn answer(row: Row) -> Result<wire::Reply, wire::Refusal> {
    Ok(wire::Reply::Row(Box::new(row)))
}

fn press_main(attempt: &mut Attempt, ms: i64) -> Vec<Next> {
    let key = attempt.key(attempt.page().main.unwrap());
    attempt.press(now(ms), key)
}

fn read(attempt: &mut Attempt, row: Row, ms: i64, fresh: bool) -> Vec<Next> {
    attempt.observe(
        now(ms),
        &wire::Adds {
            offered: true,
            adds: vec![row],
        },
        fresh,
    )
}

fn error(code: &str, detail: Value) -> wire::Refusal {
    let error = ErrorBody::new(code, "The service’s sentence.").with_detail(detail);
    wire::Refusal::of(&CallError::Module(error))
}

#[test]
fn what_is_confirmed_is_what_stood_there() {
    let row = recorded_row("asking_with_three_computers_and_a_replacement");
    let mut attempt = looking();
    assert!(attempt.opened(now(300), answer(row.clone())).is_empty());
    assert!(press_main(&mut attempt, 1000).is_empty());
    let key = attempt.key(attempt.page().main.unwrap());
    let operation = attempt.press_operation(key).unwrap();
    assert_eq!(operation.kind, "callosum.computer_add_confirm");
    assert_eq!(
        serde_json::from_str::<Value>(&operation.target).unwrap(),
        json!({
            "request": row.request, "network": "other",
            "computers": ["0d6ba19b62531ccb0deb8804313eca28", "8a83665f3798727f14f92ad0e6c99fda", "deb0e38ced1e41de6f92e70e80c418d2"],
            "replaces": "ca02a7bbd898b4cdf99e60c923abcf11"
        })
    );
    let calls = attempt.press(now(1800), key);
    assert!(
        matches!(calls.as_slice(), [Next::Write(Write::Confirm(confirmed))] if *confirmed == row.confirmation())
    );
    assert!(attempt.press(now(2000), key).is_empty());

    for changed in ["request", "network", "computers", "replacement"] {
        let mut attempt = Attempt::from_asking(row.clone(), now(300));
        assert!(press_main(&mut attempt, 1000).is_empty());
        let held = attempt.shown.as_mut().unwrap();
        match changed {
            "request" => held.request.push('X'),
            "network" => held.network = asking().network,
            "computers" => {
                held.computers.pop();
            }
            "replacement" => held.replaces = None,
            _ => unreachable!(),
        }
        assert!(press_main(&mut attempt, 1800).is_empty(), "{changed}");
    }
}

#[test]
fn changed_rebuilds_an_unarmed_question_and_rejects_the_earlier_key() {
    let row = asking();
    let mut attempt = Attempt::from_asking(row.clone(), now(100));
    let old = attempt.key(attempt.page().main.unwrap());
    assert!(matches!(
        attempt.press(now(1000), old).as_slice(),
        [Next::Write(Write::Confirm(_))]
    ));
    let replacement = recording()["rows"]["asking_with_three_computers_and_a_replacement"].clone();
    assert!(
        attempt
            .confirmed(
                now(1200),
                Err(error(
                    "fed_computer_add_refused",
                    json!({"reason":"changed", "add":replacement})
                ))
            )
            .is_empty()
    );
    assert!(attempt.press(now(2000), old).is_empty());
    assert_eq!(attempt.page().rows.len(), 4);
    assert_eq!(attempt.page().main.unwrap().press, Press::AddAnyway);
    assert!(press_main(&mut attempt, 2400).is_empty());
    assert_eq!(attempt.page().main.unwrap().press, Press::PressAgainToAdd);
    assert!(
        matches!(press_main(&mut attempt, 3100).as_slice(), [Next::Write(Write::Confirm(scope))]
        if scope.computers.len() == 3 && scope.replaces.as_deref() == Some("ca02a7bbd898b4cdf99e60c923abcf11"))
    );
}

#[test]
fn a_code_goes_out_once_and_is_not_in_the_page_operation_or_debug() {
    let mut attempt = Attempt::default();
    let digits = "6820 1475 9613";
    let actions = attempt.submit(now(0), Zeroizing::new(digits.into()));
    for public in [
        format!("{actions:?}"),
        format!("{:?}", attempt.page()),
        format!("{:?}", attempt.open_operation(5)),
    ] {
        assert!(!public.contains("6820"));
    }
    assert!(matches!(actions.as_slice(), [Next::Write(Write::Open(_))]));
    assert!(attempt.woke(now(40_001)).is_empty());
    assert!(attempt.busy());
    assert!(
        attempt
            .opened(now(45_000), Err(wire::Refusal::unanswered()))
            .is_empty()
    );
    assert!(attempt.woke(now(90_000)).is_empty());
    assert!(!attempt.busy());
}

#[test]
fn no_answer_to_confirm_needs_a_fresh_read_before_a_second_yes_can_count() {
    let mut row = asking();
    let mut attempt = Attempt::from_asking(row.clone(), now(0));
    assert!(matches!(
        press_main(&mut attempt, 1000).as_slice(),
        [Next::Write(Write::Confirm(_))]
    ));
    assert!(matches!(
        attempt
            .confirmed(now(2000), Err(wire::Refusal::unanswered()))
            .as_slice(),
        [Next::Read]
    ));
    assert!(read(&mut attempt, row.clone(), 2500, false).is_empty());
    assert!(attempt.woke(now(60_000)).is_empty());
    assert!(attempt.busy());
    assert!(press_main(&mut attempt, 70_000).is_empty());
    assert!(read(&mut attempt, row.clone(), 80_000, true).is_empty());
    assert!(!attempt.busy());
    assert!(attempt.page().note.is_some());
    assert!(matches!(
        press_main(&mut attempt, 90_000).as_slice(),
        [Next::Write(Write::Confirm(_))]
    ));
    assert!(matches!(
        attempt
            .confirmed(now(90_500), Err(wire::Refusal::unanswered()))
            .as_slice(),
        [Next::Read]
    ));
    row.step = Step::Deciding;
    assert!(read(&mut attempt, row, 91_000, true).is_empty());
    assert_eq!(attempt.page().title, Title::Adding);
}

#[test]
fn confirmation_refused_unarms_and_app_only_uses_the_safety_sentence() {
    for (code, has_note) in [
        ("fed_operator_confirmation_refused", false),
        ("fed_operator_app_only", true),
    ] {
        let mut attempt = Attempt::from_asking(asking(), now(0));
        assert!(matches!(
            press_main(&mut attempt, 1000).as_slice(),
            [Next::Write(Write::Confirm(_))]
        ));
        assert!(
            attempt
                .confirmed(now(2000), Err(error(code, json!({}))))
                .is_empty()
        );
        assert_eq!(attempt.page().title, Title::Add);
        assert_eq!(attempt.latest.as_ref().unwrap().step, Step::Asking);
        assert_eq!(attempt.sentence().is_some(), has_note);
        if has_note {
            assert_eq!(
                attempt.sentence(),
                Some("This computer’s safety level allows this change only from the Alfonso app.")
            );
        }
    }
}

#[test]
fn time_comes_from_the_row_and_a_late_observation_is_not_a_late_receipt() {
    let mut row = asking();
    assert_eq!(row::remaining(Some(now(3000).wall), now(4000).wall), 0);
    assert_eq!(row::remaining(row.ends_at_ms, now(3000).wall), 796_000);
    for terminal in [Step::Added, Step::Failed] {
        let mut attempt = Attempt::from_asking(row.clone(), now(0));
        assert!(matches!(
            press_main(&mut attempt, 1000).as_slice(),
            [Next::Write(Write::Confirm(_))]
        ));
        row.step = Step::Deciding;
        assert!(attempt.confirmed(now(1100), answer(row.clone())).is_empty());
        assert_eq!(attempt.page().title, Title::Adding);
        assert!(attempt.wakes_at().is_none());
        row.step = terminal;
        row.reason = (terminal == Step::Failed).then(|| "not_stored".into());
        row.works_at_ms = Some(now(3_900_000).wall);
        assert!(read(&mut attempt, row.clone(), 3_601_000, true).is_empty());
        match terminal {
            Step::Added => {
                assert_eq!(attempt.page().title, Title::Added);
                assert!(attempt.page().below.iter().any(|text| matches!(
                    text,
                    Text::WorksFrom {
                        can_remove: true,
                        ..
                    }
                )));
            }
            Step::Failed => assert!(attempt.page().texts.contains(&Text::NotAdded)),
            _ => unreachable!(),
        }
        row = asking();
    }
}

#[test]
fn a_failed_service_row_is_terminal_even_if_the_phone_would_retry_the_reason() {
    let mut row = asking();
    let mut attempt = Attempt::from_asking(row.clone(), now(0));
    assert!(matches!(
        press_main(&mut attempt, 1000).as_slice(),
        [Next::Write(Write::Confirm(_))]
    ));
    row.step = Step::Failed;
    row.reason = Some("approval_unavailable".into());
    assert!(attempt.confirmed(now(3000), answer(row)).is_empty());
    assert_eq!(attempt.page().title, Title::AddAComputer);
    assert!(attempt.page().texts.contains(&Text::NotAdded));
    assert!(attempt.page().texts.contains(&Text::Failed(Failure::Busy)));
    assert_eq!(attempt.sentence(), None);
    assert!(attempt.woke(now(1_000_000)).is_empty());
    assert!(press_main(&mut attempt, 1_000_001).is_empty());
}

#[test]
fn a_terminal_reason_only_the_service_knows_still_says_it_was_not_added() {
    let mut row = asking();
    let mut attempt = Attempt::from_asking(row.clone(), now(0));
    assert!(matches!(
        press_main(&mut attempt, 1000).as_slice(),
        [Next::Write(Write::Confirm(_))]
    ));
    row.step = Step::Failed;
    row.reason = Some("new_service_reason".into());
    row.message = Some("The new computer wasn’t reachable.".into());
    assert!(attempt.confirmed(now(3000), answer(row)).is_empty());
    assert_eq!(attempt.page().texts.first(), Some(&Text::NotAdded));
    assert_eq!(
        attempt.sentence(),
        Some("The new computer wasn’t reachable.")
    );
}

#[test]
fn unknown_steps_members_and_reasons_dont_close_the_question() {
    let mut row = asking();
    let mut attempt = Attempt::from_asking(row.clone(), now(0));
    assert!(matches!(
        press_main(&mut attempt, 1000).as_slice(),
        [Next::Write(Write::Confirm(_))]
    ));
    row.step = Step::InProgress;
    row.reason = Some("service_added_a_new_reason".into());
    assert!(matches!(
        attempt.confirmed(now(1200), answer(row.clone())).as_slice(),
        [Next::Read]
    ));
    assert!(read(&mut attempt, row, 5000, true).is_empty());
    assert_eq!(attempt.page().title, Title::Add);
    assert!(attempt.busy());
}

#[test]
fn only_this_computers_connected_devices_is_asked() {
    let mut attempt = Attempt::from_asking(asking(), now(0));
    let calls = press_main(&mut attempt, 1000);
    let [Next::Write(write)] = calls.as_slice() else {
        panic!("expected one local confirmation")
    };
    assert_eq!(write.op().reach(), crate::wire::Reach::ThisComputer);
    assert_eq!(write.op().module(), "callosum");
    assert!(matches!(
        attempt
            .confirmed(now(2000), Err(wire::Refusal::unanswered()))
            .as_slice(),
        [Next::Read]
    ));
    assert_eq!(
        Op::CallosumComputerAddRead.reach(),
        crate::wire::Reach::ThisComputer
    );
    assert_eq!(
        Op::CallosumComputerAddWatch.reach(),
        crate::wire::Reach::ThisComputer
    );
}

#[test]
fn closing_while_open_waits_declines_only_the_old_answer_once() {
    let mut old = looking();
    assert!(old.close(now(300)).is_empty());
    let mut new = looking();
    let mut row = asking();
    row.request.push('X');
    assert!(new.opened(now(400), answer(row)).is_empty());
    let old_row = asking();
    assert!(
        matches!(old.opened(now(500), answer(old_row.clone())).as_slice(), [Next::Write(Write::Decline(request))] if *request == old_row.request)
    );
    assert!(old.opened(now(600), answer(old_row)).is_empty());
    assert_eq!(new.page().title, Title::Add);
    let mut refused = looking();
    refused.close(now(300));
    assert!(
        refused
            .opened(now(500), Err(wire::Refusal::unanswered()))
            .is_empty()
    );
}

#[test]
fn existing_member_isnt_told_it_can_connect_until_added() {
    let mut row = recorded_row("asking_for_a_computer_in_the_account");
    let mut attempt = Attempt::from_asking(row.clone(), now(100));
    press_main(&mut attempt, 1000);
    row.step = Step::Approving;
    assert!(attempt.confirmed(now(1100), answer(row.clone())).is_empty());
    assert_eq!(attempt.page().title, Title::Connecting);
    row.step = Step::Added;
    assert!(read(&mut attempt, row, 2000, true).is_empty());
    assert_eq!(attempt.page().title, Title::CanConnect);
}

#[test]
fn an_unknown_place_is_still_another_network_and_every_recorded_link_translates() {
    let unknown = Attempt::from_asking(recorded_row("asking_from_an_unknown_place"), now(0));
    assert_eq!(unknown.page().ground, page::Ground::Warning);
    assert_eq!(unknown.page().main.unwrap().press, Press::AddAnyway);
    let added = recorded_row("added_with_every_link");
    let links = row::links(&added)
        .into_iter()
        .map(|(_, link)| link)
        .collect::<Vec<_>>();
    assert_eq!(
        links,
        [
            page::Link::Waiting,
            page::Link::Connected,
            page::Link::AsksThere,
            page::Link::NotTaken(page::NotTaken::PairedAlready),
            page::Link::NeedsUpdate
        ]
    );
    assert!(added.waiting_there);
    assert!(!added.can_take_back);
    assert_eq!(row::links_for_page(&added)[1].1, page::Link::Waiting);
    let mut continued = added;
    continued.waiting_there = false;
    assert_eq!(row::links_for_page(&continued)[1].1, page::Link::Connected);
}

#[test]
fn a_link_needs_both_agreement_and_reachability_to_say_connected() {
    let mut row = recorded_row("added_with_every_link");
    row.computers.truncate(1);
    row.waiting_there = false;
    for (link, connected, expected) in [
        ("connected", true, page::Link::Connected),
        ("connected", false, page::Link::ConnectedWhenOn),
        ("waiting", true, page::Link::Waiting),
        ("waiting", false, page::Link::Waiting),
    ] {
        row.computers[0].link = Some(link.into());
        row.computers[0].connected = connected;
        assert_eq!(
            row::links_for_page(&row)[0].1,
            expected,
            "{link} {connected}"
        );
    }
    row.computers[0].link = Some("connected".into());
    for connected in [false, true] {
        row.waiting_there = true;
        row.computers[0].connected = connected;
        assert_eq!(row::links_for_page(&row)[0].1, page::Link::Waiting);
    }
}

fn asks_for_continue(attempt: &Attempt) -> bool {
    let words = words::page(
        sentences::Language::English,
        &attempt.page(),
        &words::Clock {
            now: now(2000).wall,
            zone: &chrono::Utc,
        },
    );
    words
        .texts
        .iter()
        .chain(&words.below)
        .chain(words.note.iter())
        .chain(words.rows.iter().filter_map(|row| row.says.as_ref()))
        .any(|line| sentences::text(line).contains("Continue"))
}

#[test]
fn an_added_offline_link_does_not_ask_for_continue_again() {
    let mut added = recorded_row("added_with_every_link");
    let mut off = added.computers.remove(0);
    off.link = Some("connected".into());
    added.computers = vec![off];
    let mut question = added.clone();
    question.step = Step::Asking;
    question.ends_at_ms = Some(now(600_000).wall);
    question.waiting_there = false;
    question.computers[0].link = None;
    for waiting in [false, true] {
        let mut attempt = Attempt::from_asking(question.clone(), now(0));
        assert!(matches!(
            press_main(&mut attempt, 1000).as_slice(),
            [Next::Write(Write::Confirm(_))]
        ));
        added.waiting_there = waiting;
        assert!(
            attempt
                .confirmed(now(2000), answer(added.clone()))
                .is_empty()
        );
        assert_eq!(attempt.page().title, Title::Added);
        assert_eq!(asks_for_continue(&attempt), waiting);
    }
}

/// An account with this computer alone: no other one can tell by its link that
/// somebody pressed Continue, only the new computer's own row can.
#[test]
fn an_only_computer_sees_that_continue_was_pressed() {
    let mut added = recorded_row("added_with_every_link");
    added.computers.clear();
    let mut question = added.clone();
    question.step = Step::Asking;
    question.ends_at_ms = Some(now(600_000).wall);
    question.waiting_there = false;
    let mut attempt = Attempt::from_asking(question, now(0));
    press_main(&mut attempt, 1000);
    added.waiting_there = false;
    attempt.confirmed(now(2000), answer(added.clone()));
    // It may join, it's in the account, and then it connects.
    for (waiting, asks) in [(false, true), (true, true), (false, false)] {
        added.waiting_there = waiting;
        attempt.update_row(now(2000), added.clone());
        assert_eq!(attempt.page().title, Title::Added);
        assert_eq!(asks_for_continue(&attempt), asks, "waiting: {waiting}");
    }
}

#[test]
fn the_question_uses_account_namesakes_once_even_with_a_third_computer() {
    use crate::computer_labels::Known;
    let sample = recorded_row("asking_with_three_computers_and_a_replacement");
    for count in [2, 3] {
        let mut row = sample.clone();
        row.computers.truncate(count);
        row.name = "Studio".into();
        let replacement = row.replaces.as_ref().unwrap();
        let computers = row
            .computers
            .iter()
            .zip(["Studio", "Studio", "Laptop"])
            .map(|(one, name)| Known {
                id: &one.fingerprint,
                name: Some(name),
                live: true,
            });
        let names = Names::new(
            None,
            computers.chain([Known {
                id: &replacement.fingerprint,
                name: Some("Old Studio"),
                live: false,
            }]),
        );
        let first = &row.computers[0].fingerprint[..8];
        let second = &row.computers[1].fingerprint[..8];
        let expected = [format!("Studio · {first}"), format!("Studio · {second}")];
        let attempt = Attempt::named(names).with_question(row, now(0));
        let words = words::page(
            sentences::Language::English,
            &attempt.page(),
            &words::Clock {
                now: now(0).wall,
                zone: &chrono::Utc,
            },
        );
        let labels: Vec<_> = words
            .rows
            .iter()
            .map(|one| sentences::text(&one.name))
            .collect();
        for label in &expected {
            assert!(labels.contains(label), "{labels:?}");
        }
        assert_eq!(labels.iter().any(|label| label == "Laptop"), count == 3);
        assert!(
            words
                .below
                .iter()
                .any(|line| sentences::text(line).contains("Old Studio"))
        );
        assert!(sentences::text(&words.title).contains("Studio"));
        assert!(!sentences::text(&words.title).contains('·'));
    }
}

#[test]
fn namesakes_not_yet_on_the_computers_page_never_get_a_second_mark() {
    use crate::computer_labels::Known;
    let mut row = recorded_row("asking_with_three_computers_and_a_replacement");
    row.computers.truncate(2);
    row.replaces = None;
    for (one, id) in row
        .computers
        .iter_mut()
        .zip(["aaaaaaaa10ff", "aaaaaaaa20ff"])
    {
        one.fingerprint = id.into();
        one.name = "Studio".into();
    }
    let names = Names::new(
        None,
        [Known {
            id: "bbbbbbbb30ff",
            name: Some("Studio"),
            live: true,
        }],
    );
    let attempt = Attempt::named(names).with_question(row, now(0));
    let words = words::page(
        sentences::Language::English,
        &attempt.page(),
        &words::Clock {
            now: now(0).wall,
            zone: &chrono::Utc,
        },
    );
    let labels: Vec<_> = words
        .rows
        .iter()
        .map(|one| sentences::text(&one.name))
        .collect();
    for label in ["Studio · aaaaaaaa10ff", "Studio · aaaaaaaa20ff"] {
        assert!(labels.iter().any(|name| name == label), "{labels:?}");
    }
}

/// One that is called like the new computer has its mark and the page says so.
/// One that is called like this computer has the mark of the list on Computers.
#[test]
fn a_name_that_this_or_the_new_computer_has_too_is_marked() {
    use crate::computer_labels::Known;
    const HERE: &str = "14ee1122000000000000000000000000";
    let mut row = recorded_row("asking_with_three_computers_and_a_replacement");
    row.computers.truncate(1);
    row.replaces = None;
    row.computers[0].fingerprint = "28dd3344abcdef000000000000000000".into();
    row.computers[0].name = "Studio".into();
    let pages = |new: &str, here: &str| {
        let mut row = row.clone();
        row.name = new.into();
        let names = Names::new(
            Some(HERE),
            [
                (HERE, here),
                (row.computers[0].fingerprint.as_str(), "Studio"),
            ]
            .map(|(id, name)| Known {
                id,
                name: Some(name),
                live: true,
            }),
        );
        let attempt = Attempt::named(names).with_question(row.clone(), now(0));
        let clock = words::Clock {
            now: now(0).wall,
            zone: &chrono::Utc,
        };
        let words = words::page(sentences::Language::English, &attempt.page(), &clock);
        (
            sentences::text(&words.rows[0].name),
            words
                .below
                .iter()
                .any(|line| sentences::text(line).contains("has the same name")),
        )
    };
    let marked = "Studio \u{b7} 28dd3344".to_owned();
    assert_eq!(pages("Laptop", "Desk"), ("Studio".to_owned(), false));
    assert_eq!(pages("Laptop", "Studio"), (marked.clone(), false));
    assert_eq!(pages("Studio", "Desk"), (marked.clone(), true));
    assert_eq!(pages("Studio", "Studio"), (marked, true));
}

#[test]
fn the_question_says_the_recorded_country_and_which_computer_asks_there() {
    let attempt = Attempt::from_asking(
        recorded_row("asking_with_three_computers_and_a_replacement"),
        now(0),
    );
    let words = words::page(
        sentences::Language::English,
        &attempt.page(),
        &words::Clock {
            now: now(0).wall,
            zone: &chrono::Utc,
        },
    );
    assert!(
        words
            .texts
            .iter()
            .map(sentences::text)
            .any(|line| line.contains("Pine Lake, Canada"))
    );
    let kitchen = words
        .rows
        .iter()
        .find(|row| sentences::text(&row.name) == "Kitchen")
        .unwrap();
    assert_eq!(
        kitchen.says.as_ref().map(sentences::text).as_deref(),
        Some("asks somebody there first")
    );
}

#[test]
fn the_page_and_the_recorded_system_question_name_the_same_facts() {
    use sentences::{Language, text};
    let mut row = recorded_row("asking_with_three_computers_and_a_replacement");
    // The system question with a replacement names one other computer. Use
    // the recorded same-network facts and the first recorded computer here.
    row.computers.truncate(1);
    row.network = asking().network;
    let question = &recording()["questions"]["one_other_and_a_replacement"]["words"]["values"];
    let mut attempt = Attempt::from_asking(row, now(0));
    let page = attempt.page();
    let words = words::page(
        Language::English,
        &page,
        &words::Clock {
            now: now(0).wall,
            zone: &chrono::Utc,
        },
    );
    assert!(text(&words.title).contains(question["name"].as_str().unwrap()));
    assert!(
        words
            .below
            .iter()
            .any(|line| text(line).contains(question["replaces"].as_str().unwrap()))
    );
    assert_eq!(
        page.rows.len() as u64,
        question["others"].as_u64().unwrap() + 1
    );
    assert!(
        matches!(press_main(&mut attempt, 1000).as_slice(), [Next::Write(Write::Confirm(scope))]
        if scope.network == wire::AnsweredNetwork::Same && question["network"] == "same")
    );
}

fn open_refused(reason: &str, failure: Failure, retry_after_s: Option<u64>) -> Attempt {
    let mut attempt = looking();
    let refusal = error(
        "fed_computer_add_refused",
        json!({"reason": reason, "retry_after_s": retry_after_s}),
    );
    assert!(attempt.opened(now(300), Err(refusal)).is_empty());
    assert!(
        attempt.page().texts.contains(&Text::Failed(failure)),
        "{reason}"
    );
    assert!(!attempt.busy());
    attempt
}

macro_rules! refusals {
    ($($test:ident: $reason:literal => $failure:ident),* $(,)?) => {$(
        #[test]
        fn $test() { open_refused($reason, Failure::$failure, None); }
    )*};
}

refusals! {
    wrong_code_shows_no_match: "wrong_code" => NoMatch,
    unreadable_code_shows_no_match: "code_unreadable" => NoMatch,
    new_computer_no_answer_is_not_account_service_unreachable: "no_answer" => NoAnswer,
    update_this_computer: "update_here" => UpdateHere,
    update_the_new_computer: "update_there" => UpdateThere,
    this_computer_not_enrolled: "not_enrolled" => SignedOut,
    this_account_not_offered_adds: "not_offered" => SwitchedOff,
    account_service_not_connected: "not_connected" => NotReached,
    another_open_is_busy: "busy" => Busy,
    request_not_found: "add_not_found" => CodeOver,
    enrollment_limit_is_full: "enroll_limit" => Full,
    key_limit_is_full: "key_limit" => Full,
    cannot_add_while_deletion_is_pending: "account_deletion_pending" => Deleting,
    account_approvals_unavailable: "approval_unavailable" => Busy,
    device_approval_required: "device_approval_required" => NoKey,
    expired_account_challenge: "challenge_expired" => TooLong,
    network_differs: "network_differs" => Refused,
    account_auth_failed: "auth_failed" => SignedOut,
    account_method_not_found: "not_found" => SwitchedOff,
    add_conflict: "add_conflict" => Refused,
    signature_invalid: "signature_invalid" => Refused,
    bad_account_request: "bad_request" => Refused,
    companion_not_allowed: "companion_not_allowed" => Refused,
    account_add_busy: "add_busy" => Busy,
    // A code that is refused before its computer has said its name.
    in_another_account: "in_other_account" => Elsewhere,
    enrolled_elsewhere: "enrolled_elsewhere" => Elsewhere,
    conflicting_enrollment: "enroll_conflict" => Here,
    retired_account_key: "key_retired" => KeyRetired,
}

#[test]
fn too_many_wrong_codes_uses_the_service_retry_time() {
    let attempt = open_refused("too_many_codes", Failure::TooManyWrong, Some(3600));
    assert!(
        attempt
            .page()
            .texts
            .contains(&Text::TryAgain(Some(now(3_600_300).wall)))
    );
}

#[test]
fn three_far_adds_uses_the_service_retry_time() {
    let attempt = open_refused("add_limit", Failure::ThreeFar, Some(60));
    assert!(
        attempt
            .page()
            .texts
            .contains(&Text::TryAgain(Some(now(60_300).wall)))
    );
}

#[test]
fn rate_limited_uses_the_service_retry_time() {
    let attempt = open_refused("rate_limited", Failure::TooOften, Some(3));
    assert!(
        attempt
            .page()
            .texts
            .contains(&Text::TryAgain(Some(now(3300).wall)))
    );
}

#[test]
fn challenge_limit_uses_the_service_retry_time() {
    let attempt = open_refused("challenge_limit", Failure::TooOften, Some(1));
    assert!(
        attempt
            .page()
            .texts
            .contains(&Text::TryAgain(Some(now(1300).wall)))
    );
}

#[test]
fn this_computers_code_uses_the_shared_sentence_and_leaves_the_field_ready() {
    let mut attempt = open_refused("this_computer", Failure::ThisComputer, None);
    assert_eq!(attempt.sentence(), None);
    assert_eq!(attempt.page().field, Some(Field::Digits));
    let words = words::page(
        sentences::Language::English,
        &attempt.page(),
        &words::Clock {
            now: now(300).wall,
            zone: &chrono::Utc,
        },
    );
    assert!(
        words
            .texts
            .iter()
            .map(sentences::text)
            .any(|line| line.contains("That code belongs to this computer itself."))
    );
    assert!(matches!(
        attempt
            .submit(now(1300), Zeroizing::new("5847 6842 2537".into()))
            .as_slice(),
        [Next::Write(Write::Open(_))]
    ));
}

#[test]
fn computer_add_clock_pieces_render_in_the_windows_zone() {
    let sentence = sentences::Sentence {
        language: sentences::Language::English,
        pieces: vec![
            sentences::Piece::Words("Works from ".into()),
            sentences::Piece::Time {
                at: 0,
                form: sentences::TimeForm::Clock,
            },
        ],
    };
    let zone = chrono::FixedOffset::east_opt(5 * 3600 + 30 * 60).unwrap();
    assert_eq!(clock_text(&sentence, &zone), "Works from 05:30");
}

#[test]
fn an_unrecognized_refusal_uses_the_services_sentence() {
    assert_eq!(
        open_refused("new_reason", Failure::Refused, None).sentence(),
        Some("The service’s sentence.")
    );
}
