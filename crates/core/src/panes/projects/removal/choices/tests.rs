use serde_json::{Value, json};

use super::*;
use crate::wire::projects::removal::selection::Reading;

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const C: &str = "cccccccccccccccccccccccccccccccc";
/// When the recorded reviews expire.
const END: u64 = 1_802_592_000_000;
const NOW: u64 = END - 1;
const DAY: u64 = 86_400_000;

fn recording(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn chat_views(name: &str) -> Value {
    recording(&format!("phone-reader-project-removal-v1/{name}.json"))
}

/// Both computers' reviews of `pj-1`, the project Chat Views' recordings
/// name. On each computer the quick sessions are the recorded `ses-a` and
/// `ses-b`, and the worker chat is `ses-c`.
fn opened() -> Selection {
    let (mut reading, queries) = Reading::start("pj-1", &[A.into(), B.into()]).unwrap();
    for query in queries {
        let module = query.request().op().far_module();
        let mut reply = match module {
            Some("magic-context") => recording("mc-project-removal-v2/review-sharing-on.json"),
            Some("prefrontal") => {
                recording("prefrontal-project-removal-v1.1/review.json")["reply"].take()
            }
            other => panic!("unexpected review from {other:?}"),
        };
        let r = &mut reply["result"];
        r["computer"] = json!(query.computer());
        if module == Some("prefrontal") {
            let rows = |ids: &[&str]| {
                ids.iter()
                    .map(|id| json!({"runner":"broca","harness":"broca","session_id":id}))
                    .collect::<Vec<_>>()
            };
            r["groups"][0]["chats"] = json!(rows(&["ses-a", "ses-b"]));
            r["groups"][0]["counts"]["chats"] = json!(2);
            r["groups"][1]["chats"] = json!(rows(&["ses-c"]));
        }
        reading
            .accept(query, &serde_json::to_vec(&reply).unwrap())
            .unwrap();
    }
    reading.finish(NOW).unwrap()
}

/// Reads Chat Views' counts for the chats checked now on `computer`.
fn counted(s: &mut Selection, computer: &str, mut reply: Value, at: u64) {
    let query = s.begin_records(computer, at).unwrap().unwrap();
    reply["result"]["computer"] = json!(computer);
    s.accept_records(query, &serde_json::to_vec(&reply).unwrap(), at)
        .unwrap();
}

fn all_chats(s: &mut Selection, computer: &str) {
    s.set(computer, GroupId::QuickSessions, true).unwrap();
    s.set(computer, GroupId::WorkerChats, true).unwrap();
}

fn none_selected() -> ChatChoices {
    ChatChoices::NoneSelected {
        hint: "Select chats to see their tool records and delivery records.",
    }
}

#[test]
fn no_checked_chat_shows_the_hint_and_summaries_select_no_chat() {
    let mut s = opened();
    assert_eq!(chat_choices(&s, A, NOW), Ok(none_selected()));
    // Magic Context's chat summaries name chats, but checking them deletes
    // only Magic Context's data, so Chat Views has nothing to count.
    s.set(A, GroupId::Chats, true).unwrap();
    assert_eq!(chat_choices(&s, A, NOW), Ok(none_selected()));
    s.set(A, GroupId::QuickSessions, true).unwrap();
    s.set(A, GroupId::QuickSessions, false).unwrap();
    assert_eq!(chat_choices(&s, A, NOW), Ok(none_selected()));
}

#[test]
fn checked_chats_wait_for_their_counts_on_their_own_computer() {
    let mut s = opened();
    s.set(A, GroupId::QuickSessions, true).unwrap();
    assert_eq!(
        chat_choices(&s, A, NOW),
        Ok(ChatChoices::Checking { chats: 2 })
    );
    s.set(A, GroupId::WorkerChats, true).unwrap();
    let _reading = s.begin_records(A, NOW).unwrap().unwrap();
    assert_eq!(
        chat_choices(&s, A, NOW),
        Ok(ChatChoices::Checking { chats: 3 })
    );
    assert_eq!(chat_choices(&s, B, NOW), Ok(none_selected()));
    assert_eq!(chat_choices(&s, C, NOW), Err(Problem::InvalidRoster));
}

#[test]
fn mixed_counts_offer_both_choices_bound_to_the_review_shown() {
    let mut s = opened();
    all_chats(&mut s, A);
    let request = s.begin_records(A, NOW).unwrap().unwrap().request();
    assert_eq!(
        request.params(),
        &chat_views("01-preview.request")["params"],
        "the recording counts exactly the chats checked"
    );
    counted(&mut s, A, chat_views("01-preview"), NOW);
    let review = s.record_review(A).unwrap().clone();
    let choice = |label: &str, id, checked| {
        Some(Choice {
            label: label.into(),
            checked,
            id,
            review: review.clone(),
        })
    };
    let shown = |display_checked| ChatChoices::Reviewed {
        heading: "For the 3 selected chats".into(),
        display: choice(
            "2 tool cards, 2 saved outputs and 6 notices",
            GroupId::Display,
            display_checked,
        ),
        delivery: choice("3 delivery records", GroupId::SendRecords, false),
        notice: Some(
            "2 messages are still waiting to send. Removing the project doesn’t cancel delivery."
                .into(),
        ),
    };
    let first = chat_choices(&s, A, NOW).unwrap();
    assert_eq!(first, shown(false));
    let ChatChoices::Reviewed {
        display: Some(press),
        ..
    } = first
    else {
        unreachable!()
    };
    s.set_record(&press.review, press.id, true, NOW).unwrap();
    assert_eq!(chat_choices(&s, A, NOW), Ok(shown(true)));
    // The other computer's chats are counted apart from these.
    assert_eq!(chat_choices(&s, B, NOW), Ok(none_selected()));
    s.set(B, GroupId::QuickSessions, true).unwrap();
    assert_eq!(
        chat_choices(&s, B, NOW),
        Ok(ChatChoices::Checking { chats: 2 })
    );
    assert_eq!(chat_choices(&s, A, NOW), Ok(shown(true)));
}

#[test]
fn a_message_still_waiting_alone_offers_no_choice() {
    let mut s = opened();
    s.set(A, GroupId::WorkerChats, true).unwrap();
    let request = s.begin_records(A, NOW).unwrap().unwrap().request();
    assert_eq!(
        request.params(),
        &chat_views("12-preview-held-only.request")["params"]
    );
    counted(&mut s, A, chat_views("12-preview-held-only"), NOW);
    assert_eq!(
        chat_choices(&s, A, NOW),
        Ok(ChatChoices::Reviewed {
            heading: "For the selected chat".into(),
            display: None,
            delivery: None,
            notice: Some(
                "1 message is still waiting to send. Removing the project doesn’t cancel delivery."
                    .into()
            ),
        })
    );
}

#[test]
fn labels_name_only_the_kinds_counted() {
    let mut s = opened();
    all_chats(&mut s, A);
    for (cards, outputs, notices, records, display, delivery) in [
        (
            5,
            3,
            1,
            0,
            Some("5 tool cards, 3 saved outputs and 1 notice"),
            None,
        ),
        (
            1,
            0,
            2,
            1,
            Some("1 tool card and 2 notices"),
            Some("1 delivery record"),
        ),
        (
            0,
            1,
            0,
            2,
            Some("1 saved output"),
            Some("2 delivery records"),
        ),
        (0, 0, 0, 2, None, Some("2 delivery records")),
    ] {
        let mut reply = chat_views("01-preview");
        let groups = &mut reply["result"]["groups"];
        let shown = &mut groups[0];
        shown["cards"] = json!(cards);
        shown["outputs"] = json!(outputs);
        shown["outputBytes"] = json!(if outputs == 0 { 0 } else { 22 });
        shown["notices"] = json!(notices);
        shown["chats"] = json!(u64::from(cards + outputs + notices != 0));
        let sends = &mut groups[1];
        sends["held"] = json!(0);
        sends["records"] = json!(records);
        sends["chats"] = json!(u64::from(records != 0));
        counted(&mut s, A, reply, NOW);
        let Ok(ChatChoices::Reviewed {
            display: d,
            delivery: r,
            notice: None,
            ..
        }) = chat_choices(&s, A, NOW)
        else {
            panic!("expected counted records for {cards} {outputs} {notices} {records}")
        };
        assert_eq!(d.map(|c| c.label).as_deref(), display);
        assert_eq!(r.map(|c| c.label).as_deref(), delivery);
    }
}

#[test]
fn changing_the_checked_chats_never_restores_earlier_choices() {
    let mut s = opened();
    all_chats(&mut s, A);
    counted(&mut s, A, chat_views("01-preview"), NOW);
    let Ok(ChatChoices::Reviewed {
        display: Some(old), ..
    }) = chat_choices(&s, A, NOW)
    else {
        panic!("expected counted records")
    };
    let late = s.begin_records(A, NOW).unwrap().unwrap();
    s.set(A, GroupId::WorkerChats, false).unwrap();
    assert_eq!(
        chat_choices(&s, A, NOW),
        Ok(ChatChoices::Checking { chats: 2 })
    );
    s.set(A, GroupId::WorkerChats, true).unwrap();
    let back = Ok(ChatChoices::Checking { chats: 3 });
    assert_eq!(chat_choices(&s, A, NOW), back);
    let body = serde_json::to_vec(&chat_views("01-preview")).unwrap();
    assert_eq!(
        s.accept_records(late, &body, NOW),
        Err(Problem::DifferentOpening)
    );
    assert_eq!(
        s.set_record(&old.review, old.id, true, NOW),
        Err(Problem::DifferentOpening)
    );
    assert_eq!(chat_choices(&s, A, NOW), back);
}

#[test]
fn expired_reviews_or_counts_are_refused_even_with_nothing_checked() {
    let s = opened();
    assert_eq!(chat_choices(&s, A, END), Err(Problem::Expired));
    // Chat Views keeps its counts for seven days from the request, which
    // can end before the reviews they belong to.
    let start = END - 30 * DAY;
    let mut s = opened();
    all_chats(&mut s, A);
    counted(&mut s, A, chat_views("01-preview"), start);
    assert!(matches!(
        chat_choices(&s, A, start + 7 * DAY - 1),
        Ok(ChatChoices::Reviewed { .. })
    ));
    for computer in [A, B] {
        assert_eq!(
            chat_choices(&s, computer, start + 7 * DAY),
            Err(Problem::Expired)
        );
    }
}
