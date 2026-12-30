use super::{
    super::{AnswerRequest, Card as ConsentCard, card_from_bytes},
    *,
};
use sample::{NARROWEST, PathStyle, WIDER};
use serde_json::json;

fn decode(value: &Value) -> ConsentCard {
    card_from_bytes(&serde_json::to_vec(value).unwrap()).unwrap()
}

#[test]
fn a_shown_name_marks_invisible_characters_without_changing_the_answer_path() {
    let wide = "/home/alice/x\u{202e}";
    let narrow = "/home/alice/x\u{202e}/a\t b";
    let options = [
        OptionWords {
            id: NARROWEST,
            label: "Allow the file's folder",
            folder: Some(narrow),
        },
        OptionWords {
            id: SUGGESTED,
            label: "Allow the project",
            folder: Some(wide),
        },
    ];
    let card = Card {
        operation: "write",
        options: &options,
        home: Some("/home/alice"),
        suggested_is: Some("project"),
        paths: &[],
    };
    let chooser = read(&card, sentences::Language::English).unwrap();
    assert_eq!(chooser.pieces[1].name, r"x\u{202E}");
    assert_eq!(chooser.pieces[1].folder, wide);
    assert_eq!(chooser.pieces[2].name, r"a\u{0009} b");
    assert_eq!(chooser.choices[1].folder, narrow);
    assert_eq!(
        chooser.choices[1].button(chooser.operation),
        r"Always allow changes in ~/x\u{202E}/a\u{0009} b"
    );
    assert!(
        read(
            &Card {
                operation: "exec",
                ..card
            },
            sentences::Language::English
        )
        .is_none()
    );
}

#[test]
fn a_list_and_a_watch_declare_the_folder_choice_once() {
    use super::super::{Features, features_on, watch_params};

    for features in [Features::default(), Features::default().for_route(true)] {
        let asked = features_on(features);
        assert_eq!(asked.iter().filter(|name| **name == FEATURE).count(), 1);
        assert_eq!(watch_params(None, features)["clientFeatures"], json!(asked));
    }
}

/// The answers to all other cards stay as they were recorded.
#[test]
fn only_the_answers_of_a_card_with_folders_declare_the_folder_choice() {
    let declared = |answer: &AnswerRequest| {
        serde_json::from_slice::<Value>(answer.body()).unwrap()["params"]["clientFeatures"].clone()
    };
    let with = decode(&sample::card(true, PathStyle::Mac));
    for choice in ["allow_once", SUGGESTED, WIDER, "deny"] {
        let answer = AnswerRequest::new(&with, choice, Vec::new()).unwrap();
        assert_eq!(
            declared(&answer),
            json!(["option-group", "folder-choice"]),
            "{choice}"
        );
    }
    let without = decode(&sample::card(false, PathStyle::Mac));
    for choice in ["allow_once", SUGGESTED, "deny"] {
        let answer = AnswerRequest::new(&without, choice, Vec::new()).unwrap();
        assert_eq!(declared(&answer), json!(["option-group"]), "{choice}");
    }
}

#[test]
fn a_folder_choice_reads_wrapped_or_bare_and_uses_the_selected_id_and_check() {
    for style in [PathStyle::Mac, PathStyle::Windows] {
        let mut value = sample::card(true, style);
        value["options"][4]["require_presence"] = json!(true);
        let bare = decode(&value);
        assert_eq!(decode(&json!({"result":value})), bare);
        let (_, chooser) = bare.folder_choices().unwrap();
        assert_eq!(chooser.choices.len(), 6);
        assert_eq!(chooser.choices[chooser.suggested].id, SUGGESTED);
        assert_eq!(
            chooser.choices[chooser.suggested].covers,
            "Covers this project (suggested)."
        );
        assert_eq!(
            chooser.choices.last().unwrap().covers,
            "Covers the folder of this file."
        );
        assert_eq!(bare.options.len(), 3, "only one lasting row is listed");
        let wider = AnswerRequest::new(&bare, WIDER, Vec::new()).unwrap();
        assert!(wider.presence);
        assert!(
            !AnswerRequest::new(&bare, NARROWEST, Vec::new())
                .unwrap()
                .presence
        );
        let body: Value = serde_json::from_slice(wider.body()).unwrap();
        assert_eq!(body["params"]["choiceId"], WIDER);
    }
}

#[test]
fn malformed_folders_keep_plain_rows_but_repeated_ids_are_not_answers() {
    let sample = sample::card(true, PathStyle::Mac);
    for (at, field, value) in [
        (1, "folder", Value::Null),
        (1, "folder", json!("/Users/alice/Work/Not this project")),
        (2, "id", json!(NARROWEST)),
        (3, "id", json!("allow_scope_3")),
    ] {
        let mut broken = sample.clone();
        broken["options"][at][field] = value;
        let card = decode(&broken);
        assert!(card.folder_choices().is_none());
        assert_eq!(card.options.len(), 8);
        assert_eq!(
            AnswerRequest::new(&card, NARROWEST, Vec::new()).is_err(),
            at == 2
        );
    }
    let mut broken = sample;
    broken["operation"] = json!("execute");
    assert!(decode(&broken).folder_choices().is_none());
}

#[test]
fn only_the_actual_parent_of_one_file_has_that_coverage_and_home_is_a_whole_prefix() {
    let mut sample = sample::card(true, PathStyle::Mac);
    let home = sample["home"].as_str().unwrap().to_owned();
    sample["home"] = json!(home.strip_suffix("ce").unwrap());
    sample["paths"] = json!(["/Users/alice/Work/one", "/Users/alice/Work/two"]);
    let card = decode(&sample);
    let (_, chooser) = card.folder_choices().unwrap();
    assert_eq!(chooser.pieces[0].name, "/");
    assert_eq!(
        chooser.choices.last().unwrap().covers,
        "Covers this folder of the project."
    );
    sample["home"] = json!(home);
    sample["paths"] = json!(["/Users/alice/Work/something"]);
    let card = decode(&sample);
    let (_, chooser) = card.folder_choices().unwrap();
    assert_eq!(chooser.pieces[0].name, "~");
    assert_eq!(chooser.pieces[0].folder, "/Users/alice");
    assert!(chooser.pieces[0].choice.is_none());
    assert!(!chooser.choices.last().unwrap().covers.contains("this file"));
}

#[test]
fn a_settled_card_keeps_the_chosen_label_not_a_numbered_answer_row() {
    let mut sample = sample::card(true, PathStyle::Mac);
    let chosen = sample["options"][4].take();
    assert_eq!(chosen["id"], WIDER);
    sample["options"] = json!([chosen]);
    sample["state"] = json!("answered");
    sample["answeredChoiceId"] = json!(WIDER);
    let card = decode(&sample);
    assert!(card.options.is_empty());
    assert_eq!(card.folder_answer_label(), chosen["label"].as_str());
}
