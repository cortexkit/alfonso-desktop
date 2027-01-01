use super::*;

fn sample(name: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/config-settings-v1")
        .join(name);
    std::fs::read(path).unwrap()
}

fn typed_levels(body: &[u8]) -> ConfigSafetyLevelsResponse {
    match serde_json::from_slice(body).unwrap() {
        ConfigControlResponse::SafetyLevels {
            entries,
            stamped,
            matches,
            nearest,
            differs,
        } => ConfigSafetyLevelsResponse::new(entries, stamped, matches, nearest, differs),
        other => panic!("not a safety levels reply: {other:?}"),
    }
}

#[test]
fn safety_level_all_recordings_survive_the_typed_reader_and_the_result_envelope() {
    for (name, sizes) in [
        ("plan-level-all-stamped.json", &[8][..]),
        ("plan-level-all-unstamped.json", &[6, 1, 1][..]),
        ("plan-level-all-only-written.json", &[7][..]),
    ] {
        let recording: Value = serde_json::from_slice(&sample(name)).unwrap();
        let reply = &recording["reply"];
        let bare = decode_level_plans(&serde_json::to_vec(reply).unwrap()).unwrap();
        let wrapped = serde_json::json!({"result": reply});
        assert_eq!(
            decode_level_plans(&serde_json::to_vec(&wrapped).unwrap()).unwrap(),
            bare
        );
        let typed: Vec<subc_control::config::ConfigPlanView> =
            serde_json::from_value(reply["plans"].clone()).unwrap();
        let live = level_plans_of(typed).unwrap();
        assert_eq!(
            live.iter()
                .map(|plan| plan.fields.len())
                .collect::<Vec<_>>(),
            sizes
        );
        for (live, recorded) in live.iter().zip(bare) {
            assert_eq!(live.digest, recorded.digest);
            assert_eq!(live.fields, recorded.fields);
            assert_eq!(live.raw.get("field_texts"), recorded.raw.get("field_texts"));
            assert_eq!(
                live.raw.get("field_directions"),
                recorded.raw.get("field_directions")
            );
            assert_eq!(
                live.raw.pointer("/plan/changeset/apply_plan/level_plan"),
                recorded
                    .raw
                    .pointer("/plan/changeset/apply_plan/level_plan")
            );
        }
    }
}

#[test]
fn safety_level_all_keeps_refusals_in_the_typed_live_reply() {
    let recordings: [(&[u8], usize); 2] = [
        (
            include_bytes!(
                "../../../../../fixtures/config-level-refusals-pretag/plan-level-all-stamped-partial-refusal.json"
            ),
            2,
        ),
        (
            include_bytes!(
                "../../../../../fixtures/config-level-refusals-pretag/plan-level-all-stamped-only-refusals.json"
            ),
            1,
        ),
    ];
    for (recording, count) in recordings {
        let recording: Value = serde_json::from_slice(recording).unwrap();
        let reply = &recording["reply"];
        let bare = decode_level_plans(&serde_json::to_vec(reply).unwrap()).unwrap();
        let wrapped = serde_json::json!({"result": reply});
        assert_eq!(
            decode_level_plans(&serde_json::to_vec(&wrapped).unwrap()).unwrap(),
            bare
        );

        let typed = serde_json::from_value(reply["plans"].clone()).unwrap();
        let live = level_plans_of(typed).unwrap();
        assert_eq!(live.len(), count);
        for (live, recorded) in live.iter().zip(&bare) {
            assert_eq!(live.digest, recorded.digest);
            assert_eq!(live.refusals, recorded.refusals);
            assert_eq!(live.fields, recorded.fields);
        }
        let refused = live.iter().find(|plan| !plan.can_apply()).unwrap();
        assert!(refused.fields.is_empty());
        assert_eq!(refused.refusals.len(), 1);
        assert_eq!(refused.refusals[0].module_id, "sample-reports");
        assert_eq!(refused.refusals[0].message, "the module refused this field");
        assert_eq!(
            live.iter().filter(|plan| plan.can_apply()).count(),
            count - 1
        );
    }
}

#[test]
fn each_level_says_which_way_it_moves_a_setting() {
    let levels = decode_levels(&sample("safety-levels-directions.reply.json")).unwrap();
    assert_eq!(levels.matches, Some(SafetyLevel::Balanced));
    assert_eq!(levels.nearest, None);
    assert!(levels.stamped);
    assert_eq!(levels.entries.len(), 8);
    let routine = levels
        .entries
        .iter()
        .find(|entry| entry.path == "/routine_actions")
        .unwrap();
    assert_eq!(routine.current, "app_only");
    assert_eq!(
        routine.matched,
        [SafetyLevel::Balanced, SafetyLevel::Careful]
    );
    let open = routine.at(SafetyLevel::Open).unwrap();
    assert_eq!(open.direction, Some(Direction::Loosens));
    assert_eq!(open.line, "Routine actions like renaming a Fonso don't ask");
    assert_eq!(
        routine.at(SafetyLevel::Locked).unwrap().direction,
        Some(Direction::Tightens)
    );
    let reader = levels
        .entries
        .iter()
        .find(|entry| entry.path == "/screen_reader_actions")
        .unwrap();
    assert_eq!(reader.current, "one_check_per_window");
    assert_eq!(
        reader.at(SafetyLevel::Locked).unwrap().direction,
        Some(Direction::Tightens)
    );
    assert_eq!(
        reader.at(SafetyLevel::Balanced).unwrap().direction,
        Some(Direction::Same)
    );
    let reports = levels
        .entries
        .iter()
        .find(|entry| entry.module_id == "sample-reports")
        .unwrap();
    assert_eq!(reports.module_id, "sample-reports");
    assert_eq!(reports.display_name, "sample-reports");
    assert!(reports.at(SafetyLevel::Open).is_none());
    assert!(reports.matched.is_empty());
}

#[test]
fn a_reply_without_directions_reads_as_not_said() {
    let levels = decode_levels(&sample("safety-levels.reply.json")).unwrap();
    assert!(levels.entries.iter().all(|entry| {
        SafetyLevel::ALL
            .into_iter()
            .filter_map(|level| entry.at(level))
            .all(|value| value.direction.is_none())
    }));
}

#[test]
fn the_typed_levels_keep_their_directions() {
    let body = sample("safety-levels-directions.reply.json");
    assert_eq!(
        levels_of(typed_levels(&body)).unwrap(),
        decode_levels(&body).unwrap()
    );
}

#[test]
fn a_word_this_app_doesnt_know_reads_as_unknown() {
    let body = br#"{"op":"config.safety_levels","stamped":false,"matches":null,"nearest":"open","differs":[],
        "entries":[{"module_id":"m","display_name":"M","path":"/a","current":null,"matched_levels":[],
        "levels":{"open":{"value":1,"line":"One","direction":"sideways"},"strict":{"value":2,"line":"Two"}}}]}"#;
    let levels = decode_levels(body).unwrap();
    let entry = &levels.entries[0];
    assert_eq!(
        entry.at(SafetyLevel::Open).unwrap().direction,
        Some(Direction::Unknown)
    );
    assert_eq!(entry.current, Value::Null);
    assert_eq!(levels.nearest, Some(SafetyLevel::Open));
}

#[test]
fn a_reply_wrapped_in_result_reads_as_the_bare_one() {
    let body = sample("safety-levels-directions.reply.json");
    let bare: Value = serde_json::from_slice(&body).unwrap();
    let wrapped = serde_json::json!({ "result": bare }).to_string();
    assert_eq!(
        decode_levels(wrapped.as_bytes()).unwrap(),
        decode_levels(&body).unwrap()
    );
}

#[test]
fn the_question_names_the_default_and_what_never_changes() {
    let question = decode_question(&sample("safety-question-defaults.reply.json")).unwrap();
    assert_eq!(question.default, Some(SafetyLevel::Balanced));
    let never = question.never_changes.unwrap();
    assert_eq!(never.len(), 7);
    assert_eq!(
        never[1],
        "Secrets and keys live only in the vault, never in a file."
    );
    let careful = &question.texts[&SafetyLevel::Careful];
    assert_eq!(careful.sentence, "You approve more of what Fonsos start.");
    assert_eq!(careful.nutshell.len(), 5);
}

#[test]
fn an_older_question_says_neither() {
    let question = decode_question(&sample("safety-question.reply.json")).unwrap();
    assert_eq!(question.default, None);
    assert_eq!(question.never_changes, None);
    assert_eq!(question.texts.len(), 4);
    assert_eq!(
        question.texts[&SafetyLevel::Open].nutshell[3],
        "Dangerous actions still ask you to verify it's you."
    );
}

/// The typed reply keeps each level's words, the default and the lines that
/// never change, as the wire body has them.
#[test]
fn the_typed_question_keeps_each_levels_words() {
    let body = sample("safety-question-defaults.reply.json");
    let typed: ConfigControlResponse = serde_json::from_slice(&body).unwrap();
    let ConfigControlResponse::SafetyQuestion {
        asked,
        texts,
        default,
        never_changes,
        ..
    } = typed
    else {
        panic!("not a safety question reply");
    };
    let read = question_from(asked, texts, default, never_changes).unwrap();
    let wire = decode_question(&body).unwrap();
    assert_eq!(read.texts, wire.texts);
    assert_eq!(read.default, wire.default);
    assert!(read.default.is_some(), "the sample names the default");
    assert_eq!(read.never_changes, wire.never_changes);
    assert_eq!(read.never_changes.as_ref().map(Vec::len), Some(7));
}
