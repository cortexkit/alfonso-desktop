use alfonso_wire::wire::model_change::Target;
use model_change::{
    About, Around, Choosing, CostsAnswer, Does, Facts, Language, Model, Of, Pays, Selection, Shown,
    Turn, Where,
};
use sentences::{Piece, text};
use serde_json::{Value, json};

fn named(raw: &Value) -> Model {
    let field = |key: &str| raw[key].as_str().map(str::to_owned);
    let selection = Selection {
        provider: field("provider").unwrap(),
        model: field("model").unwrap(),
        service_tier: field("service_tier"),
        variant: field("variant"),
    };
    let name = selection.model.clone();
    Model {
        selection,
        name: name.clone(),
        full: Shown {
            language: Language::English,
            pieces: vec![Piece::Name {
                text: name,
                of: Of::Model,
                id: None,
            }],
        },
    }
}

#[test]
fn both_choosers_take_the_question_from_the_runner_not_from_the_number_of_lines() {
    let around = Around {
        on: Where::Here,
        names: &(),
    };
    for case in [
        "a-cost-without-a-number",
        "a-smaller-model",
        "costs-unknown",
        "not-offered",
        "turn-with-its-own-model",
        "no-turn-runs",
        "another-model",
        "effort-costs-the-cache",
        "effort-costs-nothing",
    ] {
        let path = format!(
            "{}/../../fixtures/thalamus-model-change-costs-v1-pretag-2/{case}.reply.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let raw: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        for (target, key, about) in [
            (
                Target::Fonso("example"),
                "agent_id",
                About::Fonso("Fern".into()),
            ),
            (Target::QuickSession("example"), "id", About::ThisChat),
        ] {
            let mut answer = raw.clone();
            answer[key] = json!("example");
            let envelope = serde_json::to_vec(&json!({"result":answer})).unwrap();
            let bytes = target.result(&envelope).unwrap();
            // The chat was active when the person picked. It may have finished
            // by the time the runner calculates what a change would cost.
            let facts = Facts {
                language: Language::English,
                about,
                pays: Pays::Unknown,
                turn: Turn::Running {
                    run_id: Some("run_000000000000000000000001".into()),
                },
                current: named(&raw["current"]),
                picked: named(&raw["model"]),
            };
            let (mut chooser, first) = Choosing::pick(facts.clone());
            let Does::Read(id) = first else {
                panic!("{case}: expected a read")
            };
            let action = chooser.costs(id, CostsAnswer::Answer(bytes));
            let sheet = chooser.sheet(&around);
            let ask = raw["ask"].as_bool().unwrap();
            assert_eq!(sheet.is_some(), ask, "{case}: {key}");
            if !ask {
                assert!(matches!(action, Some(Does::Send { .. })), "{case}");
                continue;
            }
            assert!(action.is_none());
            let sheet = sheet.unwrap();
            let lines: Vec<_> = sheet.lines.iter().map(|l| text(&l.says)).collect();
            let buttons: Vec<_> = sheet
                .buttons
                .iter()
                .map(|b| {
                    (
                        format!("{:?}", b.id),
                        b.below.iter().map(text).collect::<Vec<_>>(),
                    )
                })
                .collect();
            eprintln!("{key} {case}: {lines:?} {buttons:?}");
            assert!(!sheet.buttons.is_empty());
            if case == "a-cost-without-a-number" {
                // Both choices have the same cost. It belongs above them,
                // without a guessed amount or a duplicate under either one.
                assert_eq!(lines, ["The conversation is read again once."]);
                assert!(
                    buttons
                        .iter()
                        .flat_map(|(_, lines)| lines)
                        .all(|s| !s.contains("read again"))
                );
            }
            if case == "a-smaller-model" {
                for id in ["Now", "AfterTurn"] {
                    let (_, below) = buttons.iter().find(|(b, _)| b == id).unwrap();
                    let positions =
                        ["read again", "shortened", "picture", "instead"].map(|needle| {
                            lines
                                .iter()
                                .chain(below)
                                .position(|s| s.contains(needle))
                                .unwrap()
                        });
                    assert!(positions.windows(2).all(|p| p[0] < p[1]));
                }
            }
            if case == "another-model" {
                for button in &sheet.buttons {
                    let (mut fresh, Does::Read(request)) = Choosing::pick(facts.clone()) else {
                        panic!("expected a second independent choice")
                    };
                    assert_eq!(fresh.costs(request, CostsAnswer::Answer(bytes)), None);
                    let selected = fresh.press(button.id);
                    eprintln!("{key} {:?} -> {selected:?}", button.id);
                    match format!("{:?}", button.id).as_str() {
                        "Now" => assert!(
                            matches!(selected,Some(Does::Send{model_basis:Some(ref basis),..}) if *basis==raw["basis"])
                        ),
                        "AfterTurn" => assert!(matches!(
                            selected,
                            Some(Does::Send {
                                model_basis: None,
                                ..
                            })
                        )),
                        "Cancel" => assert!(!matches!(selected, Some(Does::Send { .. }))),
                        _ => panic!("unexpected choice"),
                    }
                }
            }
        }
    }
}
