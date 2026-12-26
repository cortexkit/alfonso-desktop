//! Window tests for a bot permission review in the approval dialog: what
//! it shows and says, how one opening ends when the card it shows is
//! replaced, and that nothing on it answers the card. The cards are the
//! producer's served examples in fixtures/grant-card-v2.3, read through the
//! same decoder as a live list.

use super::*;

use std::cell::Cell;

use alfonso_core::gate::Press;
use alfonso_core::grant_review::GrantReview;
use alfonso_core::panes::approval_key::System;
use alfonso_core::panes::ask_dialog::approval::permission as words;
use alfonso_core::panes::ask_dialog::approval::permission::footer;
use alfonso_core::panes::computer_check;
use alfonso_core::wire::Op;
use alfonso_core::wire::consent::{self, Card, Update};
use alfonso_core::wire::paired_approval::PairingFacts;
use rune::ElementInfo;
use serde_json::json;

use crate::dialog::one_holder::By;
use crate::source::approval_key::TEST_DEVICE_FINGERPRINT;
use approval_view::permission as view;
use view::Answer::{Decline, Grant};

const ID: &str = "grant-review";
const PAIRED: &str = "test-review-computer";
const MIXED: &str = "use-mixed";
const ONE: &str = "use-one-repository";
const KEEP: &str = "keep-existing-37-rows";
const NOT_HERE: &str = "Alfonso can’t check this request right now. Open it again in a moment, or answer it on your phone.";
const ON_PHONE: &str = "Answer this on your phone.";
const EXPIRED: &str = "This request has expired.";

/// What the review of `record` says while it offers no answer: where to
/// answer it, when a row names single actions rather than only groups of them.
fn unanswered(record: &Value) -> &'static str {
    let rows = record["grant"]["card"]["expert"]["rows"].as_array();
    let grouped = rows.into_iter().flatten().all(|row| {
        let actions = row["actions"].as_array().unwrap();
        actions.is_empty()
    });
    if grouped { NOT_HERE } else { ON_PHONE }
}

/// The card a served get reply carries for `case`, under this test's id.
fn served(case: &str) -> Value {
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/grant-card-v2.3/cases.json"
    ))
    .unwrap();
    let mut record = vectors["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|served| served["case"] == case)
        .unwrap_or_else(|| panic!("no served case {case}"))["get"]["reply"]["result"]
        .clone();
    record["elicitationId"] = json!(ID);
    record
}

fn decode(record: &Value) -> Card {
    consent::card_from_bytes(&serde_json::to_vec(record).unwrap()).unwrap()
}

#[test]
fn automation_facts_are_visible_and_spoken_before_opening_details() {
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/grant-card-secrets-v1.2/cases.json"
    ))
    .unwrap();
    let mut record = vectors["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["case"] == "flow-api-key")
        .unwrap()["get"]["reply"]["result"]
        .clone();
    record["elicitationId"] = json!(ID);
    // The host and the only recipient have the same name and the first
    // eight digits in common. The host isn't itself receiving this grant.
    alfonso_core::grant_review::edit_fixture(&mut record, |payload, card, signed| {
        let recipient = "10000000100000000000000000000000";
        payload["computers"] = json!([recipient]);
        signed["computers"] = json!([recipient]);
        card["computers"] = json!([{"machine_id":recipient,"name":"Studio","name_source":"paired","clash":false,"short_id":"100000001"}]);
        card["rows"][0]["holder"]["flow"]["computer"] =
            json!({"name":"Studio","name_source":"paired"});
    });
    let (mut rt, _, wire) = review_window(&record);
    open_in_dialog(&mut rt, ID);
    for size in [SMALLEST, (1280., 800.), (1440., 1050.)] {
        rt.set_viewport(size, 1.);
        settle(&mut rt, 4);
        assert_eq!(keyed(&rt, view::DETAILS).expanded, Some(false));
        let row = in_sight(&rt, &view::row_key(0));
        let spoken = row.label.unwrap();
        for (label, value) in [
            ("Version", "7 · install-A"),
            ("Runs on", "Studio ‹100000000›"),
            ("Methods", "GET · POST"),
            ("Applies on", "Studio ‹100000001›"),
        ] {
            assert!(spoken.contains(&format!("{label}: {value}")), "{spoken}");
            for text in [label, value] {
                assert!(
                    rt.elements().iter().any(|e| !e.exiting
                        && e.text.as_deref() == Some(text)
                        && !e.text_cut
                        && e.visible[2] >= e.rect[2] - 0.5
                        && e.visible[3] >= e.rect[3] - 0.5),
                    "{size:?}: {text}"
                );
            }
        }
        assert!(rect_of(&rt, view::COMPUTERS).is_none());
        assert!(wire.borrow().is_empty());
    }
}

/// The first row's holder and subject, as the served card names them.
fn first_heading(record: &Value) -> String {
    let row = &record["grant"]["card"]["rows"][0];
    format!(
        "{} · {}",
        row["holder"]["name"].as_str().unwrap(),
        row["subject"]["name"].as_str().unwrap()
    )
}

fn apply(s: &mut App, computer: Option<&str>, update: Update) {
    if let Some(computer) = computer {
        s.data.approvals.apply_there(computer, update);
    } else {
        s.data.approvals.apply(update);
    }
    s.model.asks = crate::source::model(&s.data, s.model.now).asks;
}

/// A 1280×800 window whose list holds the sample's ordinary card and the
/// permission card `record`, with a wire that records any answer sent.
/// Gives the ordinary card's id.
fn review_window(record: &Value) -> (Runtime<App>, String, Wire) {
    let mut rt = window_of((1280., 800.));
    let wire = Wire::default();
    let read = wire.clone();
    let card = decode(record);
    rt.update(move |s, _| {
        approval_sample(s, ApprovalScene::Ordinary);
        s.model.source = Source::Live;
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.panes.ask_dialog.approval_wire = Some(Box::new(move |request| {
            read.borrow_mut().push(request.clone());
            None
        }));
        apply(s, None, Update::Changed(Box::new(card)));
    });
    settle(&mut rt, 3);
    let ordinary = rt
        .state
        .data
        .approvals
        .cards
        .keys()
        .find(|id| *id != ID)
        .unwrap()
        .clone();
    (rt, ordinary, wire)
}

fn keyed(rt: &Runtime<App>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|element| !element.exiting && element.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is not drawn"))
}

/// The element `key`, which must be in sight: not scrolled out of the
/// dialog or covered by its pinned parts' clip.
fn in_sight(rt: &Runtime<App>, key: &str) -> ElementInfo {
    let element = keyed(rt, key);
    assert!(
        element.visible[2] > 0. && element.visible[3] > 0.,
        "{key} is out of sight"
    );
    element
}

fn scrolled(rt: &Runtime<App>) -> f64 {
    rt.scroll_offset_f64(approval_view::CARD)
        .expect("the review's body scrolls")
        .1
}

fn wheel(rt: &mut Runtime<App>, down: f32) {
    let [x, y, w, h] = rect_of(rt, approval_view::CARD).expect("the review's body is drawn");
    rt.wheel(x + w / 2., y + h / 2., -down);
    settle(rt, 3);
}

/// Opens the review, unfolds its Details and leaves its body scrolled
/// partway down, as a person reading the exact IDs would. Gives how far
/// down it is.
fn open_scrolled(rt: &mut Runtime<App>) -> f64 {
    open_in_dialog(rt, ID);
    wheel(rt, 4000.);
    hit(rt, view::DETAILS, 0.);
    assert_eq!(keyed(rt, view::DETAILS).expanded, Some(true));
    wheel(rt, 120.);
    let down = scrolled(rt);
    assert!(down > 0., "the review did not scroll");
    down
}

fn held_review(rt: &Runtime<App>) -> Arc<GrantReview> {
    opened(rt)
        .approval_card
        .borrow()
        .as_ref()
        .and_then(Card::grant_review)
        .expect("the dialog holds a checked review")
        .clone()
}

/// What an open review must show and say.
struct Expect<'a> {
    title: &'a str,
    intro: Option<&'a str>,
    /// The refusal's one sentence, for a card that has no review.
    refusal: Option<&'a str>,
    first_row: Option<String>,
    /// Whether Details is open; none where there is no review to detail.
    details: Option<bool>,
    status: &'a str,
}

impl Expect<'_> {
    fn reviewed<'a>(record: &Value, title: &'a str, intro: &'a str) -> Expect<'a> {
        Expect {
            title,
            intro: Some(intro),
            refusal: None,
            first_row: Some(first_heading(record)),
            details: Some(false),
            status: unanswered(record),
        }
    }

    fn refused() -> Expect<'static> {
        let refusal = words::project(None, &alfonso_core::clock::Zone::Utc)
            .err()
            .expect("nothing to review");
        Expect {
            title: refusal.title,
            intro: None,
            refusal: Some(refusal.body),
            first_row: None,
            details: None,
            status: NOT_HERE,
        }
    }
}

/// Checks the open review's header, body, Details and footer together:
/// each part is in sight, shows its words and says them.
fn assert_review(rt: &Runtime<App>, want: &Expect<'_>) {
    let approval = in_sight(rt, view::APPROVAL_LABEL);
    assert_eq!(
        (
            approval.role,
            approval.text.as_deref(),
            approval.label.as_deref()
        ),
        ("heading", Some("Approval"), Some("Approval"))
    );
    let title = in_sight(rt, view::TITLE);
    assert_eq!(
        (title.role, title.text.as_deref(), title.label.as_deref()),
        ("heading", Some(want.title), Some(want.title))
    );
    match want.intro {
        Some(intro) => assert_eq!(in_sight(rt, view::INTRO).text.as_deref(), Some(intro)),
        None => assert!(
            rect_of(rt, view::INTRO).is_none(),
            "an intro without a review"
        ),
    }
    match want.refusal {
        Some(refusal) => assert_eq!(
            in_sight(rt, view::UNREVIEWABLE).text.as_deref(),
            Some(refusal)
        ),
        None => assert!(rect_of(rt, view::UNREVIEWABLE).is_none()),
    }
    match &want.first_row {
        Some(heading) => {
            let row = in_sight(rt, &view::row_key(0));
            assert_eq!(row.role, "listitem");
            let spoken = row.label.unwrap_or_default();
            assert!(
                spoken.starts_with(heading.as_str()),
                "the first row says {spoken:?}"
            );
            assert!(top_of(rt, heading).is_some(), "{heading} is not shown");
        }
        None => assert!(
            rect_of(rt, &view::row_key(0)).is_none(),
            "a refused card showed a permission row"
        ),
    }
    match want.details {
        Some(open) => {
            let details = in_sight(rt, view::DETAILS);
            let spoken = if open {
                "Details, open"
            } else {
                "Details, folded"
            };
            assert_eq!(
                (details.role, details.label.as_deref(), details.expanded),
                ("button", Some(spoken), Some(open))
            );
            assert_eq!(rect_of(rt, view::GRANT_ID).is_some(), open);
        }
        None => assert!(rect_of(rt, view::DETAILS).is_none()),
    }
    let status = in_sight(rt, view::STATUS);
    assert_eq!(
        (status.role, status.text.as_deref(), status.label.as_deref()),
        ("status", Some(want.status), Some(want.status))
    );
}

#[test]
fn a_permission_card_shows_its_checked_review_in_the_approval_dialog() {
    let record = served(ONE);
    let (mut rt, _, wire) = review_window(&record);
    open_in_dialog(&mut rt, ID);
    assert_review(
        &rt,
        &Expect::reviewed(&record, "Allow this access?", "Credential Vault"),
    );
    // Each fact of the one row, then the computer and the delivery note,
    // all from the served card and its record.
    let row = keyed(&rt, &view::row_key(0));
    assert_eq!(
        row.label.as_deref(),
        Some(
            "agent-example · github_app:20418, Repository: example-org/repo-00, \
             Action groups: Read · Change · Send, Duration: Until you revoke it"
        )
    );
    assert_eq!(
        keyed(&rt, view::CAPTION).label.as_deref(),
        Some("Permission")
    );
    assert!(top_of(&rt, "ON 1 COMPUTER").is_some());
    assert!(top_of(&rt, "Unknown computer ‹10000000›").is_some());
    assert!(
        top_of(
            &rt,
            "Each computer must receive this approval by 15 January 2027 at 08:10."
        )
        .is_some(),
        "the record's delivery deadline is missing"
    );
    // The card's answer deadline stays in the header, apart from the
    // delivery deadline and the permission's lifetime.
    assert!(rect_of(&rt, "approval-deadline").is_some());

    hit(&mut rt, view::DETAILS, 0.);
    assert_review(
        &rt,
        &Expect {
            details: Some(true),
            ..Expect::reviewed(&record, "Allow this access?", "Credential Vault")
        },
    );
    let issued = keyed(&rt, view::ISSUED_BY);
    assert_eq!(
        (issued.text.as_deref(), issued.description.as_deref()),
        (Some("Issued by Credential Vault"), Some("claustrum"))
    );
    let expert = &record["grant"]["card"]["expert"];
    assert_eq!(
        keyed(&rt, view::GRANT_ID).text.as_deref(),
        expert["grant_id"].as_str()
    );
    for entry in expert["rows"][0]["groups"].as_array().unwrap() {
        for member in ["id", "digest"] {
            let words = entry[member].as_str().unwrap();
            assert!(top_of(&rt, words).is_some(), "Details lacks {words}");
        }
    }
    assert!(
        top_of(&rt, expert["rows"][0]["row_key"].as_str().unwrap()).is_some(),
        "Details lacks the row key"
    );
    // Nothing on the review answers it.
    number(&mut rt, "1");
    number(&mut rt, "1");
    assert!(wire.borrow().is_empty());
}

#[test]
fn a_card_without_a_review_shows_only_the_refusal_and_the_footer() {
    let mut record = served(MIXED);
    record["grant"] = Value::Null;
    let card = decode(&record);
    assert!(card.is_grant() && card.grant_review().is_none());
    let (mut rt, _, wire) = review_window(&record);
    open_in_dialog(&mut rt, ID);
    assert_review(&rt, &Expect::refused());
    assert!(wire.borrow().is_empty());
}

#[test]
fn the_footer_says_the_request_has_expired_once_its_answer_deadline_passes() {
    let record = served(MIXED);
    let (mut rt, _, _) = review_window(&record);
    open_in_dialog(&mut rt, ID);
    let deadline = record["expiresAtMs"].as_i64().unwrap();
    rt.update(move |s, _| s.model.now = deadline);
    settle(&mut rt, 2);
    assert_review(
        &rt,
        &Expect {
            status: EXPIRED,
            ..Expect::reviewed(&record, "Allow this access?", "Service Connections")
        },
    );
}

#[test]
fn long_names_wrap_whole_and_markup_like_names_stay_plain_words() {
    let mut record = served(ONE);
    let long = format!(
        "<b>Orchard</b>[bot](https://example.com/{})",
        "x".repeat(160)
    );
    let subject = &mut record["grant"]["card"]["rows"][0]["subject"];
    subject["name"] = json!(long);
    subject["name_source"] = json!("catalog");
    assert!(
        decode(&record).grant_review().is_some(),
        "a catalog name is a checked name"
    );
    let (mut rt, _, _) = review_window(&record);
    open_in_dialog(&mut rt, ID);
    hit(&mut rt, view::DETAILS, 0.);
    let heading = format!("agent-example · {long}");
    let dialog = rect_of(&rt, "approval-dialog").unwrap();
    let elements = rt.elements();
    let drawn = |words: &str| {
        elements
            .iter()
            .find(|element| !element.exiting && element.text.as_deref() == Some(words))
            .unwrap_or_else(|| panic!("{words} is not drawn whole"))
    };
    let row_key = record["grant"]["card"]["expert"]["rows"][0]["row_key"]
        .as_str()
        .unwrap();
    for words in [heading.as_str(), row_key] {
        let element = drawn(words);
        assert!(
            element.wrap && !element.truncate && !element.text_cut,
            "{words} is cut"
        );
        let [x, _, w, h] = element.rect;
        assert!(
            x >= dialog[0] && x + w <= dialog[0] + dialog[2],
            "{words} runs out of the dialog"
        );
        // Two lines of the smallest type the review uses.
        assert!(h > 24., "{words} did not wrap");
    }
    assert!(
        !elements.iter().any(|element| {
            !element.exiting
                && element.role == "link"
                && element
                    .path
                    .split('/')
                    .any(|part| part == "approval-dialog")
        }),
        "markup in a name became a link"
    );
}

#[test]
fn each_change_to_the_reviewed_card_closes_the_dialog_and_reopening_shows_the_replacement() {
    let base = served(MIXED);
    let with = |change: &dyn Fn(&mut Value)| {
        let mut record = base.clone();
        change(&mut record);
        record
    };
    let mixed =
        |record: &Value| Expect::reviewed(record, "Allow this access?", "Service Connections");
    let payload = with(&|record: &mut Value| {
        record["grant"]["payload_b64url"] = json!("not the payload");
    });
    let names = with(&|record: &mut Value| {
        for row in record["grant"]["card"]["rows"].as_array_mut().unwrap() {
            row["subject"]["name"] = json!("Orchard bot");
            row["subject"]["name_source"] = json!("catalog");
        }
    });
    let computers = with(&|record: &mut Value| {
        let computer = &mut record["grant"]["card"]["computers"][0];
        computer["name"] = json!("Studio");
        computer["name_source"] = json!("paired");
    });
    let deadline = with(&|record: &mut Value| {
        let earlier = record["expiresAtMs"].as_i64().unwrap() - 60_000;
        record["expiresAtMs"] = json!(earlier);
    });
    let round = with(&|record: &mut Value| record["round"] = json!(1));
    let unreadable = with(&|record: &mut Value| record["grant"] = Value::Null);
    let cases = [
        ("another payload", &payload, Expect::refused()),
        ("the served names", &names, mixed(&names)),
        ("the computers", &computers, mixed(&computers)),
        ("the answer deadline", &deadline, mixed(&deadline)),
        ("a higher round", &round, mixed(&round)),
        (
            "a review that can't be read",
            &unreadable,
            Expect::refused(),
        ),
    ];
    for (what, record, want) in cases {
        let (mut rt, _, wire) = review_window(&base);
        open_scrolled(&mut rt);
        let replacement = decode(record);
        let expected = replacement.clone();
        rt.update(move |s, _| apply(s, None, Update::Changed(Box::new(replacement))));
        assert!(
            view::replaced(&rt.state, opened(&rt)),
            "{what}: not a replacement"
        );
        settle(&mut rt, 2);
        assert!(
            rt.state.windows.first().dialog.is_none(),
            "{what}: the review stayed open"
        );
        open_in_dialog(&mut rt, ID);
        assert_review(&rt, &want);
        assert_eq!(scrolled(&rt), 0., "{what}: the scroll carried over");
        assert_eq!(
            opened(&rt).approval_card.borrow().as_ref(),
            Some(&expected),
            "{what}: the reopened dialog shows another card"
        );
        assert!(wire.borrow().is_empty(), "{what}: an answer was sent");
    }
}

#[test]
fn computers_and_names_the_card_changed_show_after_reopening() {
    let mut record = served(MIXED);
    record["grant"]["card"]["computers"][0]["name"] = json!("Studio");
    record["grant"]["card"]["computers"][0]["name_source"] = json!("paired");
    for row in record["grant"]["card"]["rows"].as_array_mut().unwrap() {
        row["subject"]["name"] = json!("Orchard bot");
        row["subject"]["name_source"] = json!("catalog");
    }
    let (mut rt, _, _) = review_window(&served(MIXED));
    open_in_dialog(&mut rt, ID);
    let card = decode(&record);
    rt.update(move |s, _| apply(s, None, Update::Changed(Box::new(card))));
    settle(&mut rt, 2);
    open_in_dialog(&mut rt, ID);
    assert!(top_of(&rt, "Studio").is_some());
    assert!(top_of(&rt, "agent-example · Orchard bot").is_some());
    assert!(top_of(&rt, "agent-example · github_app:20418").is_none());
}

#[test]
fn a_removed_card_closes_its_review_and_cannot_be_opened_again() {
    let (mut rt, _, _) = review_window(&served(MIXED));
    open_scrolled(&mut rt);
    rt.update(|s, _| apply(s, None, Update::Removed(ID.into())));
    assert!(view::replaced(&rt.state, opened(&rt)));
    settle(&mut rt, 2);
    assert!(rt.state.windows.first().dialog.is_none());
    rt.update(|s, _| {
        assert!(!open(s, By::Itself(s.windows.first_id()), ID));
    });
}

#[test]
fn an_ordinary_card_and_a_permission_card_never_share_one_opening() {
    // A permission card takes the place of the ordinary card being read.
    let (mut rt, ordinary, wire) = review_window(&served(MIXED));
    open_in_dialog(&mut rt, &ordinary);
    let listed = rt.state.data.approvals.cards[&ordinary].clone();
    let mut record = served(MIXED);
    record["elicitationId"] = json!(ordinary);
    record["round"] = json!(listed.round);
    let grant = decode(&record);
    rt.update(move |s, _| apply(s, None, Update::Changed(Box::new(grant))));
    assert!(view::replaced(&rt.state, opened(&rt)));
    settle(&mut rt, 2);
    assert!(rt.state.windows.first().dialog.is_none());
    open_in_dialog(&mut rt, &ordinary);
    assert_review(
        &rt,
        &Expect::reviewed(&record, "Allow this access?", "Service Connections"),
    );
    assert!(
        rect_of(&rt, "option-1").is_none(),
        "an ordinary choice stayed"
    );

    // An ordinary card takes the place of the permission being reviewed.
    let (mut rt, ordinary, _) = review_window(&served(MIXED));
    open_scrolled(&mut rt);
    let mut plain = rt.state.data.approvals.cards[&ordinary].clone();
    plain.id = ID.into();
    plain.round = 0;
    rt.update(move |s, _| apply(s, None, Update::Changed(Box::new(plain))));
    assert!(view::replaced(&rt.state, opened(&rt)));
    settle(&mut rt, 2);
    assert!(rt.state.windows.first().dialog.is_none());
    open_in_dialog(&mut rt, ID);
    assert!(
        rect_of(&rt, view::TITLE).is_none(),
        "the review stayed drawn"
    );
    assert!(
        rect_of(&rt, "option-1").is_some(),
        "the ordinary card is not shown"
    );
    assert!(wire.borrow().is_empty());
}

#[test]
fn a_review_that_becomes_readable_closes_and_reopens_with_its_rows() {
    let mut unreadable = served(MIXED);
    unreadable["grant"] = Value::Null;
    let (mut rt, _, _) = review_window(&unreadable);
    open_in_dialog(&mut rt, ID);
    assert_review(&rt, &Expect::refused());
    let readable = served(MIXED);
    let card = decode(&readable);
    rt.update(move |s, _| apply(s, None, Update::Changed(Box::new(card))));
    assert!(view::replaced(&rt.state, opened(&rt)));
    settle(&mut rt, 2);
    assert!(rt.state.windows.first().dialog.is_none());
    open_in_dialog(&mut rt, ID);
    assert_review(
        &rt,
        &Expect::reviewed(&readable, "Allow this access?", "Service Connections"),
    );
}

#[test]
fn a_card_now_read_through_another_link_closes_and_reopens_from_there() {
    let record = served(MIXED);
    let (mut rt, _, _) = review_window(&record);
    open_scrolled(&mut rt);
    assert_eq!(
        opened(&rt).write_at.as_ref().unwrap().place.fingerprint(),
        None
    );
    // The same served bytes, now listed by a paired computer.
    let card = decode(&record);
    rt.update(move |s, _| {
        s.data.scene_paired(PAIRED);
        apply(s, None, Update::Removed(ID.into()));
        apply(s, Some(PAIRED), Update::Changed(Box::new(card)));
    });
    assert_eq!(
        opened(&rt).approval_card.borrow().as_ref(),
        rt.state.data.approvals.cards.get(ID),
        "the card itself did not change"
    );
    assert!(view::replaced(&rt.state, opened(&rt)));
    settle(&mut rt, 2);
    assert!(rt.state.windows.first().dialog.is_none());
    open_in_dialog(&mut rt, ID);
    assert_eq!(
        opened(&rt).write_at.as_ref().unwrap().place.fingerprint(),
        Some(PAIRED)
    );
    assert_review(
        &rt,
        &Expect::reviewed(&record, "Allow this access?", "Service Connections"),
    );
}

/// A change to the list that names what it is.
type Reread = (&'static str, Box<dyn Fn(&mut App)>);

#[test]
fn an_identical_reread_or_an_unrelated_update_keeps_the_open_review_where_it_was() {
    let record = served(MIXED);
    let (mut rt, ordinary, wire) = review_window(&record);
    let down = open_scrolled(&mut rt);
    let review = held_review(&rt);
    let listed = rt.state.data.approvals.cards[&ordinary].clone();
    let rereads: [Reread; 4] = [
        (
            "a reread of the whole list",
            Box::new({
                let (record, listed) = (record.clone(), listed.clone());
                move |s| apply(s, None, Update::All(vec![decode(&record), listed.clone()]))
            }),
        ),
        (
            "a reread of the card",
            Box::new({
                let record = record.clone();
                move |s| apply(s, None, Update::Changed(Box::new(decode(&record))))
            }),
        ),
        (
            "a change to another card",
            Box::new({
                let listed = listed.clone();
                move |s| {
                    let mut other = listed.clone();
                    other.round += 1;
                    apply(s, None, Update::Changed(Box::new(other)));
                }
            }),
        ),
        (
            "another card leaving",
            Box::new({
                let ordinary = ordinary.clone();
                move |s| apply(s, None, Update::Removed(ordinary.clone()))
            }),
        ),
    ];
    for (what, update) in rereads {
        rt.update(move |s, _| update(s));
        assert!(!view::replaced(&rt.state, opened(&rt)), "{what}");
        settle(&mut rt, 3);
        assert!(
            matches!(&*rt.state.windows.first().dialog, Some(Dialog::Ask(open)) if open.id == ID),
            "{what} closed the review"
        );
        assert_eq!(scrolled(&rt), down, "{what} moved the review");
        assert_review(
            &rt,
            &Expect {
                details: Some(true),
                ..Expect::reviewed(&record, "Allow this access?", "Service Connections")
            },
        );
        // The list, the model and the dialog keep sharing the one review.
        let now = rt.state.data.approvals.cards[ID].grant_review().unwrap();
        assert!(Arc::ptr_eq(now, &review), "{what} decoded the review again");
        assert!(Arc::ptr_eq(&held_review(&rt), &review), "{what}");
    }
    assert!(wire.borrow().is_empty());
}

#[test]
fn a_replacement_closes_the_review_open_in_another_window() {
    let record = served(MIXED);
    let (mut rt, _, _) = review_window(&record);
    rt.update(|s, _| {
        s.open_test_window("second");
        let second = s.windows.id_of(Some("second"));
        *s.windows.get_mut(second).gate = Gate::settled(crate::gate::now(s));
        assert!(open(s, By::Itself(second), ID));
    });
    settle(&mut rt, 2);
    let second = rt.state.windows.id_of(Some("second"));
    let open_there = |rt: &Runtime<App>| matches!(&*rt.state.windows.get(second).dialog, Some(Dialog::Ask(open)) if open.id == ID);
    assert!(open_there(&rt));
    // An identical reread leaves it open there.
    let same = decode(&record);
    rt.update(move |s, _| apply(s, None, Update::Changed(Box::new(same))));
    settle(&mut rt, 2);
    assert!(open_there(&rt), "an identical reread closed it");
    let mut next = record.clone();
    next["round"] = json!(1);
    let card = decode(&next);
    rt.update(move |s, _| apply(s, None, Update::Changed(Box::new(card))));
    settle(&mut rt, 2);
    assert!(
        rt.state.windows.get(second).dialog.is_none(),
        "the other window kept the replaced review"
    );
}

fn cover_with_ordinary_card(s: &mut App, id: &str) {
    let ask = s.model.asks.iter().find(|ask| ask.id == id).unwrap();
    assert!(ask.hire.is_none());
    let key = waiting_key(s, ask).expect("the ordinary card's issuer");
    let over = waiting_dialog(s, id, Some(key), false).unwrap();
    s.cover_with_reader(s.windows.first_id(), over, None);
}

#[test]
fn a_covered_review_keeps_its_card_and_a_removed_one_does_not_return() {
    let record = served(MIXED);
    let (mut rt, ordinary, _) = review_window(&record);
    open_in_dialog(&mut rt, ID);
    let review = held_review(&rt);
    let cover = |rt: &mut Runtime<App>, ordinary: &str| {
        let ordinary = ordinary.to_owned();
        rt.update(move |s, _| cover_with_ordinary_card(s, &ordinary));
        settle(rt, 2);
        assert_eq!(rt.state.windows.first().covered_dialogs.len(), 1);
    };

    // An unrelated update while covered leaves the review as it opened.
    cover(&mut rt, &ordinary);
    let same = decode(&record);
    rt.update(move |s, _| apply(s, None, Update::All(vec![same])));
    settle(&mut rt, 2);
    assert_eq!(rt.state.windows.first().covered_dialogs.len(), 1);
    press(&mut rt, Key::Escape);
    assert_eq!(opened(&rt).id, ID, "the covered review did not come back");
    assert!(Arc::ptr_eq(&held_review(&rt), &review));
    assert_review(
        &rt,
        &Expect::reviewed(&record, "Allow this access?", "Service Connections"),
    );

    // A removed card leaves from under the dialog over it.
    let (mut rt, ordinary, _) = review_window(&record);
    open_in_dialog(&mut rt, ID);
    cover(&mut rt, &ordinary);
    rt.update(|s, _| apply(s, None, Update::Removed(ID.into())));
    settle(&mut rt, 2);
    assert!(
        rt.state.windows.first().covered_dialogs.is_empty(),
        "the removed review stayed under the dialog"
    );
    press(&mut rt, Key::Escape);
    assert!(
        rt.state.windows.first().dialog.is_none(),
        "closing the dialog over it uncovered a removed review"
    );
}

#[test]
fn a_reread_of_a_long_review_shares_the_review_the_dialog_holds() {
    let record = served(KEEP);
    let (mut rt, _, _) = review_window(&record);
    open_in_dialog(&mut rt, ID);
    let review = held_review(&rt);
    assert_eq!(review.rows().count(), 37);
    assert_eq!(
        in_sight(&rt, view::TITLE).text.as_deref(),
        Some("Keep what your bots can do today?")
    );
    assert_eq!(
        in_sight(&rt, view::CAPTION).label.as_deref(),
        Some("37 permissions · Until you revoke them")
    );
    assert_eq!(in_sight(&rt, view::STATUS).label.as_deref(), Some(NOT_HERE));
    let again = decode(&record);
    assert!(!Arc::ptr_eq(again.grant_review().unwrap(), &review));
    rt.update(move |s, _| apply(s, None, Update::All(vec![again])));
    settle(&mut rt, 2);
    let listed = rt.state.data.approvals.cards[ID].grant_review().unwrap();
    assert!(
        Arc::ptr_eq(listed, &review),
        "the reread replaced the review"
    );
    assert!(Arc::ptr_eq(&held_review(&rt), &review));
}

/// The key of the approval dialog's footer, under its pinned divider.
const FOOT: &str = "approval-foot";

/// Kinds of work for a paired computer that would set this computer up
/// there, confirm, sign, answer or remove something.
const PAIRED_WRITES: [&str; 13] = [
    "key",
    "confirm",
    "vault",
    "remove",
    "local key",
    "local register",
    "local remove",
    "sign",
    "answer",
    "delete keys",
    "vault sign",
    "vault send",
    "choice",
];

/// Everything that could leave the app from an open review, each recorded
/// and none answered, as live replies still on their way would be.
struct Outbound {
    /// Answers to Cingulate.
    answers: Wire,
    /// Requests to the vault.
    vault: Rc<RefCell<Vec<Op>>>,
    /// Answers to an ask, to Prefrontal.
    asks: Rc<Cell<usize>>,
    /// Reads of an approval card again after an answer whose fate is unknown.
    rereads: Rc<Cell<usize>>,
}

impl Outbound {
    /// Nothing left the app and the input gate was asked about nothing, so
    /// no press was ever spent there.
    fn assert_silent(&self, rt: &Runtime<App>, what: &str) {
        assert_eq!(
            gate_log(),
            (vec![], vec![]),
            "{what}: a press reached the gate"
        );
        assert!(
            self.answers.borrow().is_empty(),
            "{what}: an answer was sent"
        );
        assert!(
            self.vault.borrow().is_empty(),
            "{what}: the vault was asked"
        );
        assert_eq!(self.asks.get(), 0, "{what}: an ask was answered");
        assert_eq!(self.rereads.get(), 0, "{what}: a card was read again");
        let planned = rt.state.data.approval_keys.test_planned();
        assert!(
            !planned.iter().any(|kind| PAIRED_WRITES.contains(kind)),
            "{what}: {planned:?} was planned"
        );
    }
}

/// What the input gate was asked about and what it let through since the
/// last call.
fn gate_log() -> (Vec<Operation>, Vec<Operation>) {
    (
        crate::gate::take_attempted(),
        crate::gate::take_authorized(),
    )
}

/// A review window as [`review_window`] makes it, with the card listed by
/// the paired computer `computer` when one is named, and every way out
/// replaced by a recorder that never answers. Its gate lets any press
/// through, so only the dialog itself can keep a press from acting.
fn inert_window(
    record: &Value,
    computer: Option<&'static str>,
) -> (Runtime<App>, String, Outbound) {
    let (mut rt, ordinary, answers) = review_window(record);
    let out = Outbound {
        answers,
        vault: Rc::default(),
        asks: Rc::default(),
        rereads: Rc::default(),
    };
    let (vault, asks, rereads) = (out.vault.clone(), out.asks.clone(), out.rereads.clone());
    let card = decode(record);
    rt.update(move |s, _| {
        let dialog = &mut s.panes.ask_dialog;
        // The senders stay held, so each reply stays on its way.
        let waiting = RefCell::new(Vec::new());
        dialog.vault_wire = Some(Rc::new(move |op, _| {
            vault.borrow_mut().push(op);
            let (reply, pending) = tokio::sync::oneshot::channel();
            waiting.borrow_mut().push(reply);
            pending
        }));
        dialog.wire = Some(Box::new(move |_, _| {
            asks.set(asks.get() + 1);
            None
        }));
        dialog.approval_read = Some(Box::new(move |_, _| rereads.set(rereads.get() + 1)));
        if let Some(computer) = computer {
            s.data.scene_paired(computer);
            s.data.approval_keys.system = System::Mac;
            s.data.approval_keys.test_bind(
                computer,
                &PairingFacts {
                    computer: "01".repeat(32),
                    device_fingerprint: TEST_DEVICE_FINGERPRINT.into(),
                    pairing_id: "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:0".into(),
                },
                false,
            );
            apply(s, None, Update::Removed(ID.into()));
            apply(s, Some(computer), Update::Changed(Box::new(card)));
        }
    });
    settle(&mut rt, 3);
    let _ = gate_log();
    (rt, ordinary, out)
}

/// Every element drawn inside the element keyed `key`.
fn inside(rt: &Runtime<App>, key: &str) -> Vec<ElementInfo> {
    rt.elements()
        .into_iter()
        .filter(|element| !element.exiting && element.path.split('/').any(|part| part == key))
        .collect()
}

/// `words`, then the warning that ends the footer of a review whose
/// checked list in `record` names two or more computers.
fn with_later(record: &Value, words: &[&str]) -> Vec<String> {
    let computers = record["grant"]["card"]["computers"]
        .as_array()
        .map_or(0, Vec::len);
    words
        .iter()
        .copied()
        .chain((computers >= 2).then_some(footer::LATER))
        .map(str::to_owned)
        .collect()
}

/// The words the footer shows, in drawn order.
fn footer_words(rt: &Runtime<App>) -> Vec<String> {
    inside(rt, FOOT)
        .into_iter()
        .filter_map(|element| element.text)
        .collect()
}

#[test]
fn the_read_only_footer_offers_nothing_that_a_permissive_gate_would_let_through() {
    let mut unreadable = served(MIXED);
    unreadable["grant"] = Value::Null;
    let cases = [
        ("a keep decision", served(KEEP), None, false),
        ("an allow decision", served(ONE), None, false),
        ("a card without a review", unreadable, None, false),
        ("an expired card", served(MIXED), None, true),
        (
            "a paired computer's card",
            served(MIXED),
            Some(PAIRED),
            false,
        ),
    ];
    for (what, record, computer, expired) in cases {
        let (mut rt, _, out) = inert_window(&record, computer);
        open_in_dialog(&mut rt, ID);
        if expired {
            let deadline = record["expiresAtMs"].as_i64().unwrap();
            rt.update(move |s, _| s.model.now = deadline);
            settle(&mut rt, 2);
        }
        let status = if expired {
            EXPIRED
        } else {
            unanswered(&record)
        };
        // The footer is one status, said as it is shown, with no button,
        // number key or dimmed action beside it.
        // A review for two or more computers keeps its warning that one
        // may apply the approval later, with no action beside it.
        assert_eq!(footer_words(&rt), with_later(&record, &[status]), "{what}");
        let said = in_sight(&rt, view::STATUS);
        assert_eq!(
            (said.role, said.label.as_deref()),
            ("status", Some(status)),
            "{what}"
        );
        assert!(
            inside(&rt, FOOT).iter().all(|element| {
                !element.focusable
                    && !element.disabled
                    && element.role != "button"
                    && element.opacity >= 1.
            }),
            "{what}: the footer offers an action"
        );

        // Every number key, and a press where an answer would stand, does
        // nothing at all.
        for digit in ["1", "2", "1", "2", "3"] {
            number(&mut rt, digit);
        }
        hit(&mut rt, view::STATUS, 0.);
        rt.update(|s, tx| {
            for index in 0..2 {
                send::option_pressed(s, index, Press::Direct, tx);
            }
        });
        let open = opened(&rt);
        assert!(open.armed.is_none(), "{what}: a choice was readied");
        assert!(
            !open.exchange.sending && open.approval_sending.is_none(),
            "{what}: an answer is on its way"
        );
        out.assert_silent(&rt, what);

        // Details and the close button still work.
        if record["grant"].is_object() {
            wheel(&mut rt, 40_000.);
            let [_, y, _, h] = keyed(&rt, view::DETAILS).rect;
            let [_, top, _, height] = keyed(&rt, approval_view::CARD).rect;
            assert!(
                y >= top - 0.5 && y + h <= top + height + 0.5,
                "{what}: Details at {y}+{h} fell outside the scrolled body at {top}+{height} (scroll {})",
                scrolled(&rt)
            );
            hit(&mut rt, view::DETAILS, 0.);
            assert_eq!(keyed(&rt, view::DETAILS).expanded, Some(true), "{what}");
            hit(&mut rt, view::DETAILS, 0.);
            assert_eq!(keyed(&rt, view::DETAILS).expanded, Some(false), "{what}");
        }
        hit(&mut rt, crate::dialog::CLOSE_BUTTON, 0.);
        assert!(
            rt.state.windows.first().dialog.is_none(),
            "{what}: the review did not close"
        );
        out.assert_silent(&rt, what);
    }
}

/// Puts the open review in the study, in a window that is in front, and
/// gives the record of what its presses chose.
fn studied(rt: &mut Runtime<App>) -> view::Chosen {
    let chosen = view::Chosen::default();
    let record = chosen.clone();
    rt.window_focus(true);
    rt.update(move |s, _| {
        *s.windows.first_mut().window_active = true;
        let Some(Dialog::Ask(opened)) = &mut *s.windows.first_mut().dialog else {
            panic!("no dialog to study")
        };
        view::begin_study(opened, record);
    });
    settle(rt, 2);
    chosen
}

#[test]
fn permission_captions_and_the_answer_deadline_are_readable_on_the_dialog() {
    use crate::palette::{Palette, Theme};

    let mut faint = Vec::new();
    for (name, theme) in [("light", Theme::DEFAULT_LIGHT), ("warm", Theme::WARM_LIGHT)] {
        let record = served(ONE);
        let deadline = record["expiresAtMs"].as_i64().unwrap();
        let (mut rt, _, out) = inert_window(&record, None);
        rt.update(move |s, _| {
            *s.palette = Palette::of(&theme);
            s.model.now = deadline - 600_000;
        });
        open_in_dialog(&mut rt, ID);
        let _chosen = studied(&mut rt);
        let p = &rt.state.palette;
        let check = |element: ElementInfo, ground: rune::Color, faint: &mut Vec<String>| {
            let text = element.text.as_deref().unwrap();
            assert!(element.visible[3] > 0., "{text} not in view");
            let a = element.text_color.unwrap().luminance();
            let b = ground.luminance();
            let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
            if ratio < 4.5 {
                faint.push(format!("{name} {text}: {ratio:.2}:1"));
            }
        };
        for (area, text, ground) in [
            (approval_view::CARD, "PERMISSION", p.paper),
            (approval_view::CARD, "ON 1 COMPUTER", p.paper),
            (FOOT, "YOUR ANSWER", p.paper),
            (FOOT, "1", p.sheet_3),
            (FOOT, "2", p.sheet_3),
            (FOOT, computer_check::badge(), p.sheet),
        ] {
            let drawn = inside(&rt, area)
                .into_iter()
                .find(|e| e.text.as_deref() == Some(text))
                .unwrap_or_else(|| panic!("missing {text}"));
            check(drawn, ground, &mut faint);
        }
        check(in_sight(&rt, "approval-deadline"), p.info_wash, &mut faint);
        let urgent = p.danger;
        rt.update(move |s, _| s.model.now = deadline - 1);
        settle(&mut rt, 3);
        assert_eq!(in_sight(&rt, "approval-deadline").text_color, Some(urgent));
        out.assert_silent(&rt, name);
    }
    assert!(faint.is_empty(), "{}", faint.join(", "));
}

#[test]
fn in_the_study_each_press_and_number_key_records_exactly_its_answer() {
    for (case, grant) in [(KEEP, "Keep all 37 permissions"), (ONE, "Allow")] {
        let (mut rt, _, out) = inert_window(&served(case), None);
        open_in_dialog(&mut rt, ID);
        let chosen = studied(&mut rt);
        // The study's answers stand where the status was, each with its number key, and
        // say what they show.
        assert!(
            rect_of(&rt, view::STATUS).is_none(),
            "{case}: the status stayed"
        );
        // Keep or Allow carries the mark of this computer's check, and a
        // review for two computers ends with the warning that one may
        // apply the approval later.
        let later = (case == KEEP).then_some(footer::LATER);
        assert_eq!(
            footer_words(&rt),
            [
                "YOUR ANSWER",
                grant,
                computer_check::badge(),
                "1",
                words::DECLINE,
                "2"
            ]
            .into_iter()
            .chain(later)
            .collect::<Vec<_>>(),
            "{case}"
        );
        let confirm = format!(
            "{grant}, {}, 1",
            computer_check::badge_spoken(computer_check::badge())
        );
        for (index, spoken) in [(0, confirm.as_str()), (1, "Decline, 2")] {
            let choice = in_sight(&rt, &view::choice_key(index));
            assert_eq!(
                (
                    choice.role,
                    choice.label.as_deref(),
                    choice.focusable,
                    choice.disabled
                ),
                ("button", Some(spoken), true, false),
                "{case}"
            );
        }
        number(&mut rt, "1");
        assert_eq!(*chosen.borrow(), [Grant], "{case}");
        number(&mut rt, "2");
        hit(&mut rt, &view::choice_key(0), 0.);
        hit(&mut rt, &view::choice_key(1), 0.);
        assert_eq!(*chosen.borrow(), [Grant, Decline, Grant, Decline], "{case}");
        // A recorded answer answers nothing: the review stays open as it
        // was, and nothing left the app.
        assert_eq!(opened(&rt).id, ID);
        assert!(opened(&rt).armed.is_none());
        out.assert_silent(&rt, case);
    }
}

#[test]
fn the_study_records_nothing_from_a_stale_covered_cancelled_or_hidden_review() {
    let record = served(MIXED);

    // Stale: the card is replaced or removed while its answers are drawn.
    let mut next = record.clone();
    next["round"] = json!(1);
    let changes = [
        ("a replacement", Update::Changed(Box::new(decode(&next)))),
        ("a removal", Update::Removed(ID.into())),
    ];
    for (what, change) in changes {
        let (mut rt, _, out) = inert_window(&record, None);
        open_in_dialog(&mut rt, ID);
        let chosen = studied(&mut rt);
        let at = rt.state.windows.first_id();
        // The same presses count while the card is current.
        rt.update(move |s, tx| {
            send::option_pressed(s, 0, Press::Direct, tx);
            view::study_pressed(s, at, Decline, tx);
        });
        assert_eq!(*chosen.borrow(), [Grant, Decline], "{what}");
        rt.update(move |s, tx| {
            apply(s, None, change);
            send::option_pressed(s, 0, Press::Direct, tx);
            view::study_pressed(s, at, Decline, tx);
        });
        settle(&mut rt, 2);
        assert!(
            rt.state.windows.first().dialog.is_none(),
            "{what}: the review stayed open"
        );
        assert_eq!(
            *chosen.borrow(),
            [Grant, Decline],
            "{what}: a stale press was recorded"
        );
        out.assert_silent(&rt, what);
    }

    // Covered by another dialog, then uncovered again.
    let (mut rt, ordinary, out) = inert_window(&record, None);
    open_in_dialog(&mut rt, ID);
    let chosen = studied(&mut rt);
    let at = rt.state.windows.first_id();
    rt.update(move |s, _| cover_with_ordinary_card(s, &ordinary));
    settle(&mut rt, 2);
    assert_eq!(rt.state.windows.first().covered_dialogs.len(), 1);
    rt.update(move |s, tx| view::study_pressed(s, at, Grant, tx));
    assert!(
        chosen.borrow().is_empty(),
        "a covered review recorded a press"
    );
    press(&mut rt, Key::Escape);
    assert_eq!(opened(&rt).id, ID, "the covered review did not come back");
    number(&mut rt, "2");
    assert_eq!(*chosen.borrow(), [Decline]);

    // Cancelled: once the dialog is closed nothing it drew records, and the
    // reopened card is back to the read-only footer, because the study
    // belonged to the opening that ended.
    press(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
    rt.update(move |s, tx| view::study_pressed(s, at, Grant, tx));
    open_in_dialog(&mut rt, ID);
    assert_eq!(
        footer_words(&rt),
        with_later(&record, &[unanswered(&record)])
    );
    number(&mut rt, "1");
    rt.update(move |s, tx| view::study_pressed(s, at, Grant, tx));
    assert_eq!(
        *chosen.borrow(),
        [Decline],
        "a cancelled opening recorded a press"
    );
    out.assert_silent(&rt, "a covered or cancelled review");

    // Hidden, or in the background, then in front again.
    let (mut rt, _, out) = inert_window(&record, None);
    open_in_dialog(&mut rt, ID);
    let chosen = studied(&mut rt);
    let at = rt.state.windows.first_id();
    rt.set_live_visible(false);
    number(&mut rt, "1");
    rt.update(move |s, tx| view::study_pressed(s, at, Grant, tx));
    assert!(
        chosen.borrow().is_empty(),
        "a hidden window recorded a press"
    );
    rt.set_live_visible(true);
    rt.update(|s, _| *s.windows.first_mut().window_active = false);
    number(&mut rt, "1");
    rt.update(move |s, tx| view::study_pressed(s, at, Grant, tx));
    assert!(
        chosen.borrow().is_empty(),
        "a window in the background recorded a press"
    );
    rt.update(|s, _| *s.windows.first_mut().window_active = true);
    number(&mut rt, "2");
    assert_eq!(*chosen.borrow(), [Decline]);
    out.assert_silent(&rt, "a hidden review");
}

#[test]
fn a_menu_over_the_review_blocks_the_study_until_it_closes() {
    let (mut rt, _, out) = inert_window(&served(ONE), None);
    open_in_dialog(&mut rt, ID);
    let chosen = studied(&mut rt);
    rt.update(|s, tx| {
        let owner = s.windows.first_id();
        *s.windows.first_mut().menu = Some(crate::menu::Opened::new(
            view::DETAILS.into(),
            "Options",
            Vec::new(),
        ));
        view::study_pressed(s, owner, Grant, tx);
        send::option_pressed(s, 1, Press::Direct, tx);
        *s.windows.first_mut().menu = None;
    });
    assert!(
        chosen.borrow().is_empty(),
        "a covered study recorded an answer"
    );
    number(&mut rt, "2");
    assert_eq!(*chosen.borrow(), [Decline]);
    out.assert_silent(&rt, "menu above the review");
}

#[test]
fn a_held_study_click_cannot_choose_an_answer_on_a_new_opening() {
    let (mut rt, _, out) = inert_window(&served(ONE), None);
    rt.window_focus(true);
    let open_study = |rt: &mut Runtime<App>| {
        let chosen = view::Chosen::default();
        let record = chosen.clone();
        rt.update(move |s, _| {
            let which = s.windows.first_id();
            if s.windows.get(which).dialog.is_some() {
                s.close_dialog(which);
            }
            assert!(open(s, By::Itself(which), ID));
            let window = s.windows.first_mut();
            *window.window_active = true;
            let Some(Dialog::Ask(opened)) = &mut *window.dialog else {
                panic!("no dialog to study")
            };
            // Both sheets begin with the same footer, so the first painted
            // frame places them at the same height.
            view::begin_study(opened, record);
        });
        settle(rt, 3);
        chosen
    };
    let old = open_study(&mut rt);
    let key = view::choice_key(0);
    let [x, y, w, h] = in_sight(&rt, &key).rect;
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    let new = open_study(&mut rt);
    let [left, top, width, height] = in_sight(&rt, &key).rect;
    assert!((left..left + width).contains(&x) && (top..top + height).contains(&y));
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert!(
        old.borrow().is_empty(),
        "the closed review heard the release"
    );
    assert!(
        new.borrow().is_empty(),
        "the reopened review inherited the press"
    );
    hit(&mut rt, &key, 0.);
    assert_eq!(*new.borrow(), [Grant]);
    out.assert_silent(&rt, "reopened study");
}

#[test]
fn the_study_ignores_bare_keys_unavailable_answers_and_a_retained_ordinary_card() {
    let record = served(MIXED);

    // Bare keys: numbers no answer shows, and a held key's repeat.
    let (mut rt, _, out) = inert_window(&record, None);
    open_in_dialog(&mut rt, ID);
    let chosen = studied(&mut rt);
    number(&mut rt, "3");
    number(&mut rt, "9");
    rt.update(|s, tx| send::option_pressed(s, 0, Press::Refused, tx));
    assert!(chosen.borrow().is_empty(), "a bare key recorded an answer");
    number(&mut rt, "1");
    assert_eq!(*chosen.borrow(), [Grant]);

    // Unavailable: the answer deadline passes with the answers still drawn,
    // and the footer then says so instead.
    let at = rt.state.windows.first_id();
    let deadline = record["expiresAtMs"].as_i64().unwrap();
    rt.update(move |s, tx| {
        s.model.now = deadline;
        send::option_pressed(s, 1, Press::Direct, tx);
        view::study_pressed(s, at, Decline, tx);
    });
    settle(&mut rt, 2);
    assert_eq!(footer_words(&rt), with_later(&record, &[EXPIRED]));
    number(&mut rt, "2");
    assert_eq!(
        *chosen.borrow(),
        [Grant],
        "an expired card recorded an answer"
    );
    out.assert_silent(&rt, "bare keys and an expired card");

    // A card without a review offers no answer at all.
    let mut unreadable = served(MIXED);
    unreadable["grant"] = Value::Null;
    let (mut rt, _, out) = inert_window(&unreadable, None);
    open_in_dialog(&mut rt, ID);
    let chosen = studied(&mut rt);
    let at = rt.state.windows.first_id();
    assert_eq!(footer_words(&rt), [NOT_HERE]);
    number(&mut rt, "1");
    number(&mut rt, "2");
    rt.update(move |s, tx| view::study_pressed(s, at, Decline, tx));
    assert!(
        chosen.borrow().is_empty(),
        "a card without a review recorded an answer"
    );
    out.assert_silent(&rt, "a card without a review");

    // An ordinary card the dialog holds takes no study answer, nor once a
    // permission card takes its place in the list before the dialog closes.
    let (mut rt, ordinary, out) = inert_window(&record, None);
    open_in_dialog(&mut rt, &ordinary);
    let chosen = studied(&mut rt);
    let at = rt.state.windows.first_id();
    assert!(rect_of(&rt, &view::choice_key(0)).is_none());
    assert!(rect_of(&rt, "option-1").is_some());
    rt.update(move |s, tx| view::study_pressed(s, at, Grant, tx));
    let listed = rt.state.data.approvals.cards[&ordinary].clone();
    let mut grant = record.clone();
    grant["elicitationId"] = json!(ordinary);
    grant["round"] = json!(listed.round);
    let grant = decode(&grant);
    rt.update(move |s, tx| {
        apply(s, None, Update::Changed(Box::new(grant)));
        send::option_pressed(s, 0, Press::Direct, tx);
        view::study_pressed(s, at, Grant, tx);
    });
    settle(&mut rt, 2);
    assert!(rt.state.windows.first().dialog.is_none());
    assert!(
        chosen.borrow().is_empty(),
        "the ordinary card recorded a study answer"
    );
    out.assert_silent(&rt, "a retained ordinary card");
}

// The long list: what it builds, how the keyboard moves through it and
// what a screen reader hears of it.

/// The most a grant payload may weigh, which the 64-row card stays within.
const PAYLOAD_CAP: usize = 64 * 1024;
/// The ask dialog's budget of mounted elements, which the screen tests hold
/// a long ask to (`screen_tests::mounted_budget`).
const ASK_BUDGET: usize = 1_000;
/// The smallest window and the two larger sizes the dialog's reference
/// pictures are drawn at.
const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];
const SMALLEST: (f32, f32) = SIZES[0];
/// The longest action ID of the 64-row card, long enough to wrap in Details.
const LONG_ACTION: &str =
    "github.repository.contents.read_every_file_and_folder_on_the_default_branch";

/// The served 37-row card grown to 64 rows, the most a grant holds. Each
/// row has the three groups and two actions, one with an ID long enough to
/// wrap, and every row key wraps too. The payload, its record and the
/// renderer's card are rebuilt together as the producer builds them, and
/// the payload stays within its cap.
fn sixty_four() -> Value {
    let mut outer = served(KEEP);
    let bytes = alfonso_core::grant_review::edit_fixture(&mut outer, |payload, card, _| {
        let groups = payload["rows"][0]["groups"].as_array().unwrap().clone();
        let (mut rows, mut card_rows, mut expert_rows) = (Vec::new(), Vec::new(), Vec::new());
        for index in 0..64 {
            let name = format!("example-org/repository-{index:02}");
            let key = format!("github:{name}");
            let row_key = format!("agent:agent-example|bot:github_app:20418|repository:{key}");
            // In the order of their IDs, as a payload lists them.
            let actions = [
                (
                    format!("github.pulls.comment_{index:02}"),
                    "change",
                    "Comment",
                ),
                (format!("{LONG_ACTION}_{index:02}"), "read", "Read files"),
            ]
            .into_iter()
            .enumerate()
            .map(|(at, (id, effect, label))| {
                (id, effect, label, format!("{:064x}", 2 * index + at))
            })
            .collect::<Vec<_>>();
            rows.push(json!({
                "actions": actions.iter().map(|(id, effect, label, digest)| json!({
                    "definition_digest": digest, "effect": effect, "id": id, "label": label
                })).collect::<Vec<_>>(),
                "groups": groups,
                "holder": {"agent_id": "agent-example", "kind": "agent"},
                "resource": {"key": key, "kind": "repository", "label": name},
                "subject": {"id": "github_app:20418", "kind": "bot"},
            }));
            // The renderer lists each effect's group labels, then its actions'.
            card_rows.push(json!({
            "changes": ["Change", "Comment"],
            "groups": groups.iter().map(|group| json!({
                "effect": group["effect"], "label": group["label"]
            })).collect::<Vec<_>>(),
            "holder": {"id": "agent-example", "name": "agent-example", "name_source": "unknown"},
            "reads": ["Read", "Read files"],
            "resource": {"key": key, "label": name},
            "row_key": row_key,
            "sends": ["Send"],
            "subject": {"id": "github_app:20418", "name": "github_app:20418", "name_source": "unknown"},
        }));
            expert_rows.push(json!({
                "actions": actions.iter().map(|(id, _, _, digest)| json!({
                    "definition_digest": digest, "id": id
                })).collect::<Vec<_>>(),
                "groups": groups.iter().map(|group| json!({
                    "digest": group["digest"], "id": group["id"]
                })).collect::<Vec<_>>(),
                "row_key": row_key,
            }));
        }
        payload["rows"] = json!(rows);
        card["rows"] = json!(card_rows);
        card["expert"]["rows"] = json!(expert_rows);
    });
    assert!(bytes <= PAYLOAD_CAP, "the payload weighs {bytes} bytes");
    let checked = decode(&outer);
    let review = checked
        .grant_review()
        .expect("the 64-row card is a checked review");
    assert_eq!(review.rows().count(), 64);
    outer
}

/// What a screen reader hears of row `index` of the 64-row card: its drawn
/// words in drawn order.
fn spoken_of_64(index: usize) -> String {
    format!(
        "agent-example · github_app:20418, Repository: example-org/repository-{index:02}, \
         Action groups: Read · Change · Send, Can read: Read files, Can change: Comment"
    )
}

/// What a screen reader hears of row `index` of the served card `record`,
/// whose every row holds the three groups and no other action, read from
/// the card as served.
fn spoken_of_served(record: &Value, index: usize) -> String {
    let row = &record["grant"]["card"]["rows"][index];
    assert_eq!(
        (&row["reads"], &row["changes"], &row["sends"]),
        (&json!(["Read"]), &json!(["Change"]), &json!(["Send"])),
        "row {index} holds more than its groups"
    );
    format!(
        "{} · {}, Repository: {}, Action groups: Read · Change · Send",
        row["holder"]["name"].as_str().unwrap(),
        row["subject"]["name"].as_str().unwrap(),
        row["resource"]["label"].as_str().unwrap()
    )
}
/// The two computers every long card names, as shown and as said.
const COMPUTER_NAMES: [&str; 2] = ["Unknown computer ‹10000000›", "Unknown computer ‹20000000›"];

/// The long cards these tests read: the served 37 rows and the 64-row card.
fn long_cases() -> [(&'static str, Value); 2] {
    [("37 rows", served(KEEP)), ("64 rows", sixty_four())]
}

#[test]
fn the_accessibility_tree_counts_every_permission_and_computer_in_the_same_list() {
    use rune::accesskit::Role;

    for (case, record) in long_cases() {
        let rows = record["grant"]["card"]["rows"].as_array().unwrap().len();
        let items = rows + COMPUTER_NAMES.len();
        let mut rt = long_window(&record, SMALLEST);
        rt.window_focus(true);
        tab(&mut rt, false);
        for (key, index) in [
            (Key::Home, 0),
            (Key::End, items - 1),
            (Key::Up, rows),
            (Key::Up, rows - 1),
            (Key::Home, 0),
        ] {
            let target = match index.checked_sub(rows) {
                Some(i) => view::computer_key(i),
                None => view::row_key(index),
            };
            let element = list_key(&mut rt, key, &target);
            let tree = rt.accessibility_tree();
            let (_, item) = tree
                .nodes
                .iter()
                .find(|(id, _)| *id == tree.focus)
                .expect("focus in the accessibility tree");
            assert_eq!(item.role(), Role::ListItem, "{case}: {target}");
            assert_eq!(item.label(), element.label.as_deref(), "{case}: {target}");
            assert_eq!(item.position_in_set(), Some(index), "{case}: {target}");
            // A decorative panel between either set of items and the list
            // would leave only the other set reporting its count to the list.
            let (_, list) = tree
                .nodes
                .iter()
                .find(|(_, n)| n.children().contains(&tree.focus))
                .expect("the item belongs to a list");
            assert_eq!(list.role(), Role::List, "{case}: {target}");
            assert_eq!(list.size_of_set(), Some(items), "{case}: {target}");
        }
    }
}

#[test]
fn a_single_end_reaches_the_last_detail_even_if_the_intermediate_rows_were_never_built() {
    for (case, record) in long_cases() {
        let last = record["grant"]["card"]["rows"].as_array().unwrap().len() - 1;
        for size in SIZES {
            let mut rt = long_window(&record, size);
            unfold_details(&mut rt);
            press(&mut rt, Key::End);
            let body = keyed(&rt, approval_view::CARD).rect;
            let key = view::detail_key(last);
            let ends_in_body = |rt: &Runtime<App>| {
                rect_of(rt, &key).is_some_and(|r| r[1] + r[3] <= body[1] + body[3] + 0.5)
                    && shown(rt, &key)
            };
            until(
                &mut rt,
                &format!("{case} {size:?}: one End bringing {key} whole into the body"),
                ends_in_body,
            );
            let rect = rect_of(&rt, &key);
            assert!(
                rect.is_some_and(|r| r[1] + r[3] <= body[1] + body[3] + 0.5) && shown(&rt, &key),
                "{case} {size:?}: after one End the last row is {rect:?}, body {body:?}, scroll {}",
                scrolled(&rt)
            );
            assert_eq!(
                focused_key(&rt).as_deref(),
                Some(view::DETAILS),
                "{case} {size:?}: End took the keyboard off Details"
            );
        }
    }
}

/// A window of `size` with the review of `record` open in its dialog.
fn long_window(record: &Value, size: (f32, f32)) -> Runtime<App> {
    let (mut rt, _, _) = review_window(record);
    rt.set_viewport(size, 1.);
    settle(&mut rt, 3);
    open_in_dialog(&mut rt, ID);
    rt
}

/// Runs frames until `done` holds, for a second of them at most.
fn until(rt: &mut Runtime<App>, what: &str, done: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..60 {
        if done(rt) {
            return;
        }
        rt.frame(1. / 60.);
    }
    assert!(done(rt), "{what} never happened");
}

/// The element that has the keyboard.
fn focused(rt: &Runtime<App>) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|element| !element.exiting && element.focused)
}

pub(super) fn focused_key(rt: &Runtime<App>) -> Option<String> {
    focused(rt).and_then(|element| element.key)
}

/// Whether the element `key` is drawn and some of it is in sight.
fn shown(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements().into_iter().any(|element| {
        !element.exiting
            && element.key.as_deref() == Some(key)
            && element.visible[2] > 0.
            && element.visible[3] > 0.
    })
}

fn tab(rt: &mut Runtime<App>, back: bool) {
    rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods {
            shift: back,
            ..Mods::default()
        },
    });
    settle(rt, 3);
}

/// Presses Tab until the element `key` has the keyboard.
fn tab_to(rt: &mut Runtime<App>, key: &str) {
    for _ in 0..12 {
        if focused_key(rt).as_deref() == Some(key) {
            return;
        }
        tab(rt, false);
    }
    panic!("Tab never reached {key}");
}

/// The stops one round of Tab visits, starting from the stop after the one
/// that has the keyboard. Each is the key of the control Tab reached, or
/// [`view::LIST`] for an item of the list: Tab enters the list at the item
/// in sight, which moves as Tab scrolls the body.
fn tab_round(rt: &mut Runtime<App>) -> Vec<String> {
    let mut stops = Vec::new();
    for _ in 0..16 {
        tab(rt, false);
        let element = focused(rt).expect("Tab left nothing with the keyboard");
        let key = element.key.clone().unwrap_or_default();
        let stop = if key.starts_with("permission-row-") || key.starts_with("permission-computer-")
        {
            assert!(
                element.role == "listitem" && shown(rt, &key),
                "Tab reached {key} out of sight"
            );
            view::LIST.to_owned()
        } else {
            key
        };
        if stops.first() == Some(&stop) {
            return stops;
        }
        stops.push(stop);
    }
    panic!("Tab never came round: {stops:?}");
}

/// Presses `key` on the list and waits until item `want` has the keyboard
/// and is in sight. Gives that item.
fn list_key(rt: &mut Runtime<App>, key: Key, want: &str) -> ElementInfo {
    rt.key(KeyEvent {
        key: key.clone(),
        mods: Mods::default(),
    });
    let reached = |rt: &Runtime<App>| focused_key(rt).as_deref() == Some(want) && shown(rt, want);
    for _ in 0..60 {
        if reached(rt) {
            break;
        }
        rt.frame(1. / 60.);
    }
    assert!(
        reached(rt),
        "{key:?} never reached {want}: the keyboard is on {:?}, {want} is at {:?}, the body at {}",
        focused_key(rt),
        rect_of(rt, want),
        scrolled(rt)
    );
    focused(rt).unwrap()
}

/// Unfolds Details from the keyboard, as Return on it does, and leaves the
/// keyboard there.
fn unfold_details(rt: &mut Runtime<App>) {
    tab_to(rt, view::DETAILS);
    press(rt, Key::Enter);
    assert_eq!(keyed(rt, view::DETAILS).expanded, Some(true));
}

fn scroll_to(rt: &mut Runtime<App>, y: f32) {
    rt.update(move |_, tx| tx.scroll_to_y(approval_view::CARD, y));
    settle(rt, 3);
}

/// Scrolls the review's body to its end and waits there: rows measured
/// on the way can lengthen the body, so it goes again until it stays.
fn to_end(rt: &mut Runtime<App>) {
    for _ in 0..20 {
        let before = scrolled(rt);
        rt.update(|_, tx| tx.scroll_to_bottom_instant(approval_view::CARD));
        settle(rt, 3);
        if (scrolled(rt) - before).abs() < 0.5 {
            return;
        }
    }
    panic!("the review's body never came to rest at its end");
}

/// How many elements the open dialog mounts, counted as the screen tests
/// count the ask dialog's.
fn mounted(rt: &Runtime<App>) -> usize {
    let elements = rt.elements();
    let surface = elements
        .iter()
        .find(|element| !element.exiting && element.key.as_deref() == Some(crate::dialog::SURFACE))
        .expect("the dialog is open");
    let inside = format!("{}/", surface.path);
    elements
        .iter()
        .filter(|element| {
            !element.exiting && (element.path == surface.path || element.path.starts_with(&inside))
        })
        .count()
}

#[test]
fn a_long_review_builds_only_what_is_near_sight_and_stays_within_the_ask_budget() {
    for (case, record) in long_cases() {
        let rows = decode(&record).grant_review().unwrap().rows().count();
        let last = rows - 1;
        for size in SIZES {
            let at = format!("{case} at {size:?}");
            let mut rt = long_window(&record, size);
            // Folded, at the top: the first rows only, and no expert entry.
            in_sight(&rt, &view::row_key(0));
            assert!(
                rect_of(&rt, &view::row_key(last)).is_none(),
                "{at}: the last row was built out of sight"
            );
            assert!(
                rect_of(&rt, view::GRANT_ID).is_none()
                    && rect_of(&rt, &view::detail_key(0)).is_none(),
                "{at}: folded Details built its entries"
            );
            let count = mounted(&rt);
            assert!(
                (1..=ASK_BUDGET).contains(&count),
                "{at}, folded: the dialog mounts {count} elements (budget {ASK_BUDGET})"
            );

            unfold_details(&mut rt);
            let foot = in_sight(&rt, view::STATUS).rect;
            for (place, y) in [
                ("the top", Some(0.)),
                ("the middle", Some(4_000.)),
                ("the end", None),
            ] {
                match y {
                    Some(y) => scroll_to(&mut rt, y),
                    None => to_end(&mut rt),
                }
                let count = mounted(&rt);
                println!("{at}, {place}: the dialog mounts {count} elements");
                assert!(
                    (1..=ASK_BUDGET).contains(&count),
                    "{at}, {place}: the dialog mounts {count} elements (budget {ASK_BUDGET})"
                );
                // The head and the answer bar stay where they are.
                in_sight(&rt, view::TITLE);
                assert_eq!(
                    in_sight(&rt, view::STATUS).rect,
                    foot,
                    "{at}, {place}: the answer bar moved"
                );
            }
            // At the end the last expert entry is built and in sight, and
            // the rows far above it are not built.
            in_sight(&rt, &view::detail_key(last));
            assert!(
                rect_of(&rt, &view::row_key(0)).is_none(),
                "{at}: the first row stayed built at the end"
            );
        }
    }
}

#[test]
fn the_rows_and_computers_are_one_tab_stop_that_the_list_keys_move_within() {
    for (case, record) in long_cases() {
        let mut rt = long_window(&record, SMALLEST);
        let rows = decode(&record).grant_review().unwrap().rows().count();
        let items: Vec<String> = (0..rows)
            .map(view::row_key)
            .chain((0..COMPUTER_NAMES.len()).map(view::computer_key))
            .collect();
        let list = keyed(&rt, view::LIST);
        assert_eq!((list.role, list.focusable), ("list", false), "{case}");

        // The first Tab reaches the list on its first row. One round of Tab
        // then visits Details, the button that reads on while more of the
        // review follows, the close button and the list once each, Details
        // straight after the list.
        tab(&mut rt, false);
        assert_eq!(focused_key(&rt).as_ref(), Some(&items[0]), "{case}");
        let stops = tab_round(&mut rt);
        assert_eq!(
            stops,
            [
                view::DETAILS,
                crate::panes::ask_dialog::sight::MORE,
                crate::dialog::CLOSE_BUTTON,
                view::LIST
            ],
            "{case}"
        );

        // Shift-Tab from Details comes back to the list at an item the
        // person can see.
        assert_eq!(focused_key(&rt).as_deref(), Some(view::DETAILS), "{case}");
        tab(&mut rt, true);
        let back = focused(&rt).expect("Shift-Tab left nothing with the keyboard");
        let key = back.key.clone().unwrap_or_default();
        assert!(
            back.role == "listitem" && items.contains(&key) && shown(&rt, &key),
            "{case}: Shift-Tab from Details reached {key}"
        );

        // Each item says what it shows, and Down reaches every one of them,
        // built and brought into sight before it takes the keyboard.
        list_key(&mut rt, Key::Home, &items[0]);
        let spoken = |index: usize| match index.checked_sub(rows) {
            Some(computer) => COMPUTER_NAMES[computer].to_owned(),
            None if rows == 64 => spoken_of_64(index),
            None => spoken_of_served(&record, index),
        };
        for (index, key) in items.iter().enumerate() {
            let item = if index == 0 {
                in_sight(&rt, key)
            } else {
                list_key(&mut rt, Key::Down, key)
            };
            assert_eq!(
                (
                    item.role,
                    item.label.clone(),
                    item.focused,
                    item.focusable,
                    item.disabled
                ),
                ("listitem", Some(spoken(index)), true, true, false),
                "{case}: {key}"
            );
        }
        assert!(
            rect_of(&rt, &items[0]).is_none(),
            "{case}: the first row stayed built far out of sight"
        );

        // Home and End go to the ends, building what they reach, and Up
        // goes from the computers back to the rows.
        let first = list_key(&mut rt, Key::Home, &items[0]);
        assert_eq!(first.label, Some(spoken(0)), "{case}");
        list_key(&mut rt, Key::End, &items[items.len() - 1]);
        list_key(&mut rt, Key::Up, &items[rows]);
        list_key(&mut rt, Key::Up, &items[rows - 1]);

        // Page Up goes a page up, further than a row and no more than the
        // body's height, and Page Down comes back down by a page.
        // Where each row starts in the body, wherever it has scrolled.
        let start = |rt: &Runtime<App>, key: &str| f64::from(keyed(rt, key).rect[1]) + scrolled(rt);
        let from = start(&rt, &items[rows - 1]);
        rt.key(KeyEvent {
            key: Key::PageUp,
            mods: Mods::default(),
        });
        until(&mut rt, "Page Up moving more than one row", |rt| {
            focused_key(rt).is_some_and(|key| items[..rows - 2].contains(&key) && shown(rt, &key))
        });
        let landed = focused(&rt).unwrap();
        let page = f64::from(rect_of(&rt, approval_view::CARD).unwrap()[3]);
        let moved = from - start(&rt, landed.key.as_deref().unwrap());
        assert!(
            moved > 0. && moved <= page * 1.25,
            "{case}: Page Up moved {moved} in a body {page} high"
        );
        let up = items
            .iter()
            .position(|key| Some(key) == landed.key.as_ref())
            .unwrap();
        rt.key(KeyEvent {
            key: Key::PageDown,
            mods: Mods::default(),
        });
        until(&mut rt, "Page Down moving more than one row", |rt| {
            focused_key(rt).is_some_and(|key| {
                items
                    .iter()
                    .position(|item| *item == key)
                    .is_some_and(|at| at > up + 1)
                    && shown(rt, &key)
            })
        });

        // Tab leaves the list for Details, and Shift-Tab comes back to an
        // item in sight.
        tab(&mut rt, false);
        assert_eq!(focused_key(&rt).as_deref(), Some(view::DETAILS), "{case}");
        tab(&mut rt, true);
        let back = focused(&rt).expect("Shift-Tab left nothing with the keyboard");
        let key = back.key.clone().unwrap_or_default();
        assert!(
            items.contains(&key) && shown(&rt, &key),
            "{case}: Shift-Tab reached {key}"
        );
        assert_eq!(back.role, "listitem", "{case}");
    }
}

#[test]
fn return_and_space_fold_details_and_its_last_entry_is_reached_by_keys() {
    let record = sixty_four();
    let mut rt = long_window(&record, SMALLEST);
    tab_to(&mut rt, view::DETAILS);
    let details = |rt: &Runtime<App>| {
        let details = in_sight(rt, view::DETAILS);
        (
            details.role,
            details.label,
            details.expanded,
            details.focused,
            details.disabled,
        )
    };
    let state = |open: bool| {
        (
            "button",
            Some(format!("Details, {}", if open { "open" } else { "folded" })),
            Some(open),
            true,
            false,
        )
    };
    assert_eq!(details(&rt), state(false));
    for (key, open) in [
        (Key::Enter, true),
        (Key::Text(" ".into()), false),
        (Key::Text(" ".into()), true),
        (Key::Enter, false),
        (Key::Enter, true),
    ] {
        press(&mut rt, key.clone());
        assert_eq!(details(&rt), state(open), "after {key:?}");
        assert_eq!(
            rect_of(&rt, view::GRANT_ID).is_some(),
            open,
            "after {key:?}: the expert entries are built only while open"
        );
    }

    // One End, with the keyboard on Details, brings the last expert entry
    // whole into the body, built, its long IDs wrapped.
    press(&mut rt, Key::End);
    let body = rect_of(&rt, approval_view::CARD).unwrap();
    until(
        &mut rt,
        "one End bringing the last expert entry whole into the body",
        |rt| {
            rect_of(rt, &view::detail_key(63))
                .is_some_and(|last| last[1] + last[3] <= body[1] + body[3] + 0.5)
                && shown(rt, &view::detail_key(63))
        },
    );
    assert_eq!(focused_key(&rt).as_deref(), Some(view::DETAILS));
    let last = in_sight(&rt, &view::detail_key(63));
    assert!(
        last.rect[1] + last.rect[3] <= body[1] + body[3] + 0.5,
        "the last expert entry runs past the body's end"
    );
    let entry = &record["grant"]["card"]["expert"]["rows"][63];
    let long_id = format!("{LONG_ACTION}_63");
    for words in [
        entry["row_key"].as_str().unwrap(),
        long_id.as_str(),
        entry["actions"][1]["definition_digest"].as_str().unwrap(),
    ] {
        let element = rt
            .elements()
            .into_iter()
            .find(|element| !element.exiting && element.text.as_deref() == Some(words))
            .unwrap_or_else(|| panic!("{words} is not drawn"));
        assert!(
            element.visible[3] > 0. && element.wrap && !element.truncate && !element.text_cut,
            "{words} is cut or out of sight"
        );
    }
    let wrapped = |words: &str| {
        rt.elements()
            .into_iter()
            .find(|element| !element.exiting && element.text.as_deref() == Some(words))
            .is_some_and(|element| element.rect[3] > 24.)
    };
    assert!(
        wrapped(entry["row_key"].as_str().unwrap()) && wrapped(&long_id),
        "the long identifiers did not wrap"
    );
    in_sight(&rt, view::STATUS);
    in_sight(&rt, view::TITLE);

    // From there, with no row built, Shift-Tab still comes back to the list
    // at an item it brings into sight.
    assert!(rect_of(&rt, &view::row_key(0)).is_none());
    tab(&mut rt, true);
    let back = focused(&rt).expect("Shift-Tab left nothing with the keyboard");
    let key = back.key.clone().unwrap_or_default();
    assert!(
        back.role == "listitem" && shown(&rt, &key),
        "Shift-Tab from Details reached {key}"
    );
}

#[test]
fn every_row_and_the_last_expert_entry_are_reached_by_scrolling() {
    for (case, record) in long_cases() {
        let rows = decode(&record).grant_review().unwrap().rows().count();
        let mut rt = long_window(&record, SMALLEST);
        unfold_details(&mut rt);
        scroll_to(&mut rt, 0.);
        let foot = in_sight(&rt, view::STATUS).rect;
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..400 {
            seen.extend(rt.elements().into_iter().filter_map(|element| {
                let key = element.key?;
                (!element.exiting
                    && element.visible[3] > 0.
                    && (key.starts_with("permission-row-")
                        || key.starts_with("permission-detail-")))
                .then_some(key)
            }));
            // The head and the answer bar stay put all the way down.
            in_sight(&rt, view::TITLE);
            assert_eq!(in_sight(&rt, view::STATUS).rect, foot, "{case}");
            if shown(&rt, &view::detail_key(rows - 1)) {
                break;
            }
            wheel(&mut rt, 240.);
        }
        let missed: Vec<String> = (0..rows)
            .flat_map(|index| [view::row_key(index), view::detail_key(index)])
            .filter(|key| !seen.contains(key))
            .collect();
        assert!(
            missed.is_empty(),
            "{case}: scrolling never showed {missed:?}"
        );
    }
}

#[test]
fn after_folding_details_and_resizing_home_brings_back_the_first_row() {
    let record = sixty_four();
    let mut rt = long_window(&record, SIZES[1]);
    unfold_details(&mut rt);
    to_end(&mut rt);
    in_sight(&rt, &view::detail_key(63));
    // The keyboard is still on Details, far above: Space folds it, and the
    // body ends at Details again.
    press(&mut rt, Key::Text(" ".into()));
    let details = keyed(&rt, view::DETAILS);
    assert_eq!((details.expanded, details.focused), (Some(false), true));
    assert!(
        shown(&rt, view::DETAILS),
        "folding at the end left Details out of sight, the body at {}",
        scrolled(&rt)
    );
    assert!(rect_of(&rt, &view::detail_key(63)).is_none());
    rt.set_viewport(SMALLEST, 1.);
    settle(&mut rt, 3);
    assert_eq!(focused_key(&rt).as_deref(), Some(view::DETAILS));

    // Shift-Tab goes back into the list, and Home to its first row, which
    // stands whole under the pinned head.
    tab(&mut rt, true);
    let back = focused(&rt).expect("Shift-Tab left nothing with the keyboard");
    assert_eq!(back.role, "listitem");
    let first = list_key(&mut rt, Key::Home, &view::row_key(0));
    assert_eq!(first.label, Some(spoken_of_64(0)));
    assert!(
        first.visible[3] >= first.rect[3] - 0.5,
        "the first row is partly hidden"
    );
    let head = in_sight(&rt, view::PERMISSION_HEAD).rect;
    assert!(first.rect[1] >= head[1] + head[3] - 0.5);
    let foot = in_sight(&rt, view::STATUS).rect;
    let dialog = rect_of(&rt, "approval-dialog").unwrap();
    assert!(
        foot[1] + foot[3] <= dialog[1] + dialog[3] + 0.5,
        "the answer bar left the dialog"
    );
}

#[test]
fn at_the_smallest_window_the_head_body_and_answer_bar_are_whole() {
    for (case, record) in long_cases() {
        for open in [false, true] {
            let at = format!("{case}, Details {}", if open { "open" } else { "folded" });
            let mut rt = long_window(&record, SMALLEST);
            if open {
                unfold_details(&mut rt);
                scroll_to(&mut rt, 0.);
            }
            let whole = |rt: &Runtime<App>, key: &str| {
                let element = in_sight(rt, key);
                let [x, y, w, h] = element.rect;
                assert!(
                    element.visible[2] >= w - 0.5
                        && element.visible[3] >= h - 0.5
                        && x >= 0.
                        && y >= 0.
                        && x + w <= SMALLEST.0
                        && y + h <= SMALLEST.1
                        && !element.text_cut
                        && !element.truncate,
                    "{at}: {key} is cut"
                );
            };
            for key in [
                view::APPROVAL_LABEL,
                view::TITLE,
                view::INTRO,
                crate::dialog::CLOSE_BUTTON,
                view::CAPTION,
                view::STATUS,
            ] {
                whole(&rt, key);
            }
            let body = rect_of(&rt, approval_view::CARD).unwrap();
            assert!(body[3] > 100., "{at}: the body is {} high", body[3]);
            in_sight(&rt, &view::row_key(0));

            // The study's two answers fit as well, the last one included, and
            // Tab reaches them both.
            studied(&mut rt);
            for index in 0..2 {
                whole(&rt, &view::choice_key(index));
            }
            let stops = tab_round(&mut rt);
            for key in [
                view::choice_key(0),
                view::choice_key(1),
                view::LIST.to_owned(),
                view::DETAILS.to_owned(),
                crate::dialog::CLOSE_BUTTON.to_owned(),
            ] {
                assert!(stops.contains(&key), "{at}: Tab visits {stops:?}");
            }
        }
    }
}
