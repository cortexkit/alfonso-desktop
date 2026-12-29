//! What a settings card says of its changes in words: Approvals' own samples,
//! as a phone, a paired desktop and the desktop on the same computer are
//! served them, and the lists Approvals refuses, which must not put words
//! beside another change here.

use super::*;
use crate::wire::settings::safety::Direction;

const BOTH: &str = fixture!("config-plan-texts-v1/both-lists.json");
const PROJECT: &str = fixture!("config-plan-texts-v1/project-setting.json");
const DIRECTIONS: &str = fixture!("config-plan-texts-v1/directions-only.json");
const IN_PLACE: &str = fixture!("config-plan-texts-v1/changed-in-place.json");
const REFUSED: &str = fixture!("config-plan-texts-v1/refusals.json");

#[test]
fn a_new_file_author_changes_the_card_but_not_what_it_signs() {
    let rows = json_of(fixture!("config-plan-authors-v1/two-changes.json"));
    let mut body = rows["operator_reads"][0]["reply"]["result"]["records"][0].clone();
    let with = read(&body);
    body.as_object_mut().unwrap().remove("changedBy").unwrap();
    let without = read(&body);
    assert_eq!(with.id, without.id);
    assert_eq!(with.round, without.round);
    assert_eq!(with.plan, without.plan);
    assert!(with != without, "the author update was discarded");
}

type Line<'a> = (Option<[&'a str; 3]>, Option<Direction>);

#[test]
fn file_writers_follow_the_exact_change_on_each_route() {
    use crate::wire::settings::authors::By;
    for card in cards(fixture!("config-plan-authors-v1/two-changes.json")) {
        let first = card.setting_words[0].writers.as_ref().unwrap();
        assert_eq!(first.authors[0].by, By::Tool);
        assert!(!first.others);
        let second = card.setting_words[1].writers.as_ref().unwrap();
        let writer = &second.authors[0];
        assert!(second.others && writer.worker);
        assert_eq!(writer.by, By::Command);
        assert_eq!(
            writer.description.as_deref(),
            Some("Raise the wait for the long build")
        );
    }
    let sample = json_of(fixture!("config-plan-authors-v1/two-changes.json"));
    let mut body = sample["operator_reads"][0]["reply"]["result"]["records"][0].clone();
    body["changedBy"].as_array_mut().unwrap().reverse();
    assert!(
        read(&body).setting_words[1]
            .writers
            .as_ref()
            .unwrap()
            .others
    );
    body["changedBy"][0]["project_id"] = json!("another");
    let card = read(&body);
    assert!(card.setting_words[1].writers.is_none());
    assert!(card.setting_words[0].writers.is_some());
    body["changedBy"][0] = body["changedBy"][1].clone();
    assert!(
        read(&body)
            .setting_words
            .iter()
            .all(|row| row.writers.is_none())
    );
}

#[test]
fn an_unrecognized_source_never_becomes_a_tool_edit() {
    use crate::wire::settings::authors::{By, Writers};
    for author in [json!({"by":"new_source"}), json!({})] {
        let writers = Writers::from_card(&json!({"authors":[author]})).unwrap();
        assert_eq!(writers.authors[0].by, By::Unknown);
        assert!(writers.authors[0].agent_id.is_none());
    }
    let other = Writers::from_card(&json!({"others":true})).unwrap();
    assert!(other.others && other.authors.is_empty());
    for invalid in [
        json!({}),
        json!({"authors":[{"agent_id":" ","by":"tool"}]}),
        json!({"authors":vec![json!({"by":"tool"}); 5]}),
    ] {
        assert!(Writers::from_card(&invalid).is_none());
    }
}

const ASKS: [&str; 3] = ["Ask before sending", "On", "Off"];
const WAITS: [&str; 3] = ["Waiting time", "30 min", "2 h 15 min"];

fn json_of(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

/// The title and values, and the direction, the card has for each change.
fn lines(card: &Card) -> Vec<Line<'_>> {
    card.setting_words
        .iter()
        .map(|said| {
            let words = said.words.as_ref().map(|words| {
                assert_eq!(words.module_name, "Example Tools");
                [&*words.title, &*words.from, &*words.to]
            });
            (words, said.direction)
        })
        .collect()
}

/// The card in every read of a sample: the list, the get and the watch, on
/// each of the three routes.
fn cards(sample: &str) -> Vec<Card> {
    let sample = json_of(sample);
    let reads = sample["operator_reads"].as_array().unwrap();
    assert_eq!(reads.len(), 9);
    reads
        .iter()
        .map(|sample| {
            let card = ["/reply/result/records/0", "/item/card", "/reply/result"]
                .iter()
                .find_map(|at| sample.pointer(at))
                .unwrap();
            read(card)
        })
        .collect()
}

#[test]
fn every_reply_says_each_change_in_words_or_not_at_all() {
    let (loosens, unknown) = (Some(Direction::Loosens), Some(Direction::Unknown));
    for card in cards(BOTH).iter().chain(&cards(PROJECT)) {
        assert_eq!(lines(card), [(Some(ASKS), loosens), (Some(WAITS), unknown)]);
    }
    for card in cards(DIRECTIONS) {
        assert_eq!(lines(&card), [(None, loosens), (None, unknown)]);
    }
    // A card from before Approvals took words has none.
    assert!(read(&served()).setting_words.is_empty());
}

/// Other words for one plan make another card to answer and the same plan to
/// sign.
#[test]
fn other_words_for_the_same_plan_are_another_card_with_the_same_plan() {
    let sample = json_of(IN_PLACE);
    let items = sample["open_page"]["items"].as_array().unwrap();
    let [before, after] = [&items[0]["card"], &items[1]["card"]].map(read);
    assert_eq!(lines(&before)[1], (Some(WAITS), Some(Direction::Unknown)));
    let later = (
        Some(["How long to wait", "30 min", "2 hours 15 minutes"]),
        Some(Direction::Tightens),
    );
    assert_eq!(lines(&after)[1], later);
    assert_eq!(before.id, after.id);
    assert_eq!(before.plan, after.plan);
    assert!(before != after);

    let listed = read(&sample["list_now"]["reply"]["result"]["records"][0]);
    assert!(listed == after);
    let answered = read(&sample["answer"]["reply"]["result"]["elicitation"]);
    assert_eq!(lines(&answered), lines(&after));
}

/// Approvals never serves these lists. If one came all the same, every word
/// still stands beside the change it names, and the rest are left out.
#[test]
fn words_never_stand_beside_a_change_they_dont_name() {
    let (loosens, unknown) = (Some(Direction::Loosens), Some(Direction::Unknown));
    let (asks, waits) = (Some(ASKS), Some(WAITS));
    let cases = json_of(REFUSED);
    let cases = cases.as_array().unwrap();
    let expected: [(&str, &[Line<'_>]); 12] = [
        (
            "rows_in_another_order",
            &[(asks, loosens), (waits, unknown)],
        ),
        ("a_row_missing", &[(asks, loosens), (waits, None)]),
        ("a_row_too_many", &[(asks, loosens), (None, unknown)]),
        (
            "a_row_without_its_project",
            &[(asks, loosens), (None, unknown)],
        ),
        ("an_unknown_member", &[(asks, loosens), (waits, unknown)]),
        ("a_null_list", &[(None, loosens), (None, unknown)]),
        ("a_blank_title", &[(None, loosens), (waits, unknown)]),
        ("a_text_of_two_lines", &[(asks, loosens), (None, unknown)]),
        ("a_text_that_is_too_long", &[]),
        (
            "a_direction_of_two_words",
            &[(asks, unknown), (waits, unknown)],
        ),
        (
            "a_list_inside_the_plan",
            &[(None, loosens), (None, unknown)],
        ),
        ("another_kind_of_card", &[]),
    ];
    assert_eq!(cases.len(), expected.len());
    for (case, (name, expected)) in cases.iter().zip(expected) {
        assert_eq!(case["case"], name);
        assert_eq!(
            case["reply"]["error"]["code"],
            "elicitation_invalid_request"
        );
        let filed = &case["params"];
        let mut card = served();
        for (served, filed_as) in [
            ("configPlan", "config_plan"),
            ("fieldTexts", "field_texts"),
            ("fieldDirections", "field_directions"),
        ] {
            card[served] = filed[filed_as].clone();
        }
        let card = read(&card);
        if name == "a_text_that_is_too_long" {
            // Too long for Approvals, and still a line a person can read.
            assert_eq!(lines(&card)[1].0.unwrap()[1].len(), 121);
        } else {
            assert_eq!(lines(&card), expected, "{name}");
        }
    }
}

/// Two changes of one name can't be told apart, and words with a letter that
/// turns or hides the ones around it aren't what they look like.
#[test]
fn words_that_could_mislead_are_left_out() {
    let mut twice = served();
    let change = twice["configPlan"]["changes"][0].clone();
    twice["configPlan"]["changes"] = json!([change, change]);
    let mut row = json!({"module_id": change["module_id"], "path": change["path"],
        "module_name": "Example Tools", "title": "A title", "from": "On", "to": "Off"});
    if let Some(project) = change.get("project_id") {
        row["project_id"] = project.clone();
    }
    twice["fieldTexts"] = json!([row]);
    assert_eq!(lines(&read(&twice)), [(None, None), (None, None)]);

    let mut turned = twice;
    turned["configPlan"]["changes"] = json!([change]);
    assert!(lines(&read(&turned))[0].0.is_some());
    for (member, text) in [
        ("to", "O\u{202e}ff"),
        ("title", "A\u{200b}title"),
        ("from", ""),
    ] {
        let mut card = turned.clone();
        card["fieldTexts"][0][member] = text.into();
        assert_eq!(lines(&read(&card)), [(None, None)], "{member}");
    }
}
