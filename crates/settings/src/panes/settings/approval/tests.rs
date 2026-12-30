use serde_json::{Value, json};
use subc_protocol::ErrorBody;

use super::*;
use crate::panes::settings::file_change;
use crate::wire::settings::approval::decode_approval;
use crate::wire::settings::{
    DraftKey, Level, decode_modules, decode_plan, decode_schema, decode_show, plan_of,
};

fn read(set: &str, name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(set)
        .join(name);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn status(name: &str) -> ApprovalStatus {
    decode_approval(&bytes(&read("config-stamp-v1", name)["reply"])).unwrap()
}

fn plan(name: &str) -> PlanView {
    decode_plan(&bytes(&read("config-stamp-v1", name)["reply"])).unwrap()
}

/// How a recorded refusal reaches the app.
fn refusal(name: &str) -> CallError {
    let reply = read("config-stamp-v1", name)["reply"].clone();
    CallError::Module(ErrorBody::new(
        reply["code"].as_str().unwrap().to_owned(),
        reply["message"].as_str().unwrap().to_owned(),
    ))
}

fn prompt(state: &str, message: &str) -> OperatorPrompt {
    serde_json::from_value(json!({"state": state, "message": message})).unwrap()
}

fn answers(status: ApprovalStatus) -> Read {
    Read {
        served: Served::Yes,
        status: Ok(status),
        prompt: Some(prompt("ready", "Verify it's you works on this computer.")),
        can_turn_on: true,
    }
}

fn reread(page: &mut Approval, read: Read) {
    page.recheck();
    let Some(Request::Read { serial }) = page.begin_read() else {
        panic!("a read is due");
    };
    assert!(page.read_answered(serial, read));
}

fn page(name: &str) -> Approval {
    let mut page = Approval::default();
    reread(&mut page, answers(status(name)));
    page
}

/// A released app on a computer without a phone can see both surfaces missing.
/// Only an explicit refusal for this copy stops the invitation and the review.
#[test]
fn only_the_refusal_of_this_copy_stops_offering_the_change() {
    for (name, turn) in [
        ("status-unstamped.json", Turn::On),
        ("status-stamped.json", Turn::Off),
    ] {
        let mut page = Approval::default();
        reread(&mut page, answers(status(name)));
        assert_eq!(page.says_instead(), None);
        assert!(page.offer().is_some());

        let mut reply = read("config-stamp-v1", name)["reply"].clone();
        reply["status"]["missing_approval_surfaces"] =
            json!(["phone", "desktop (required for stamp)"]);
        let own = decode_approval(&bytes(&reply)).unwrap();
        reread(&mut page, answers(own.clone()));
        assert_eq!(page.says_instead(), None);
        assert_eq!(page.offer(), Some((turn, true)));

        let mut page = reviewed(turn);
        let digest = pressed(&mut page);
        let message = "Use the released app to change protection.";
        let mut refusal = ErrorBody::new("person_only", message);
        refusal.detail = Some(json!({"reason":"app_not_released"}));
        let answer = apply_answer(Err(&CallError::Module(refusal)));
        assert_eq!(page.answered("another digest", answer.clone()), None);
        assert_eq!(page.says_instead(), None);
        page.answered(&digest, answer);
        assert_eq!(view(&page).trouble.unwrap().words, message);
        assert!(page.operation().is_none());
        page.close();
        reread(&mut page, answers(own));
        assert_eq!(page.says_instead(), Some(NEEDS_RELEASE));
        assert!(page.offer().is_none() && !page.invites());
        assert_eq!(page.open(turn), None);
    }
}

/// Only a service answer of Yes or No settles whether the page is served: an
/// Unknown answer leaves it not known, or keeps what was known before.
#[test]
fn whether_protection_is_served_is_known_only_once_answered_yes_or_no() {
    let mut page = Approval::default();
    assert!(!page.served_known());
    assert!(!page.listed());

    let unknown = Read {
        served: Served::Unknown,
        ..answers(status("status-unstamped.json"))
    };
    reread(&mut page, unknown.clone());
    assert!(!page.served_known(), "an unknown answer settles nothing");

    reread(
        &mut page,
        Read {
            served: Served::No,
            ..unknown.clone()
        },
    );
    assert!(page.served_known());
    assert!(!page.listed());

    reread(&mut page, unknown);
    assert!(page.served_known(), "an unknown answer keeps the known one");
    assert!(!page.listed());

    reread(&mut page, answers(status("status-unstamped.json")));
    assert!(page.served_known());
    assert!(page.listed());
}

/// The page with the review of turning approval `turn` read.
fn reviewed(turn: Turn) -> Approval {
    let (at, name) = match turn {
        Turn::On => ("status-unstamped.json", "stamp.json"),
        Turn::Off => ("status-stamped.json", "unstamp.json"),
    };
    let mut page = page(at);
    let Some(Request::Plan {
        review,
        turn: asked,
    }) = page.open(turn)
    else {
        panic!("the review asks for its plan");
    };
    assert_eq!(asked, turn);
    assert_eq!(page.planned(review, planned(Ok(plan(name)))), None);
    page
}

fn pressed(page: &mut Approval) -> String {
    let operation = page.operation().unwrap();
    let Some(Request::Apply { digest }) = page.send(&operation) else {
        panic!("the press sends the plan");
    };
    assert_eq!(page.send(&operation), None, "never a second time");
    digest
}

fn view(page: &Approval) -> ReviewView {
    page.view(&SettingsState::default(), &ModuleNames::default(), &|_| {
        None
    })
    .unwrap()
}

#[test]
fn the_page_is_listed_only_where_the_service_keeps_updates_working() {
    let mut page = Approval::default();
    assert!(!page.listed(), "not before it is known");
    let not = |served| Read {
        served,
        ..answers(status("status-unstamped.json"))
    };
    reread(&mut page, not(Served::No));
    assert!(!page.listed());
    reread(&mut page, not(Served::Unknown));
    assert!(!page.listed());
    reread(&mut page, not(Served::Yes));
    assert!(page.listed());
    // A question that got no answer takes nothing away.
    reread(&mut page, not(Served::Unknown));
    assert!(page.listed());
}

#[test]
fn every_recorded_status_says_on_or_off_and_offers_the_other() {
    for (name, word, turn) in [
        ("status-unstamped.json", OFF, Turn::On),
        ("status-stamped.json", ON, Turn::Off),
        ("status-hand-edited.json", ON, Turn::Off),
        ("status-after-unstamp.json", OFF, Turn::On),
    ] {
        let page = page(name);
        assert_eq!(
            page.standing_words(Zone::Utc).as_deref(),
            Some(word),
            "{name}"
        );
        assert_eq!(page.offer(), Some((turn, true)), "{name}");
    }
}

#[test]
fn a_status_that_cannot_be_read_is_not_known_and_offers_nothing() {
    let mut page = page("status-unstamped.json");
    reread(
        &mut page,
        Read {
            status: Err("no".into()),
            ..answers(ApprovalStatus::default())
        },
    );
    assert_eq!(page.standing(), Standing::NotKnown);
    assert_eq!((page.standing_words(Zone::Utc), page.offer()), (None, None));
    assert_eq!(page.open(Turn::On), None);
    // So is a state this app doesn't know.
    reread(&mut page, answers(ApprovalStatus::default()));
    assert_eq!(page.standing(), Standing::NotKnown);
}

/// A service that doesn't say that the protection does no harm: where it is
/// off, the page says that it can't go on here, and where it is on, it can go
/// off.
#[test]
fn an_older_service_can_only_turn_the_protection_off() {
    let old = |name| Read {
        can_turn_on: false,
        ..answers(status(name))
    };
    let mut page = Approval::default();
    reread(&mut page, old("status-unstamped.json"));
    assert_eq!(page.standing(), Standing::Off);
    assert!(page.listed() && !page.invites());
    assert_eq!(page.offer(), None);
    assert!(page.says_instead().is_some());
    assert_eq!(page.open(Turn::On), None);
    reread(&mut page, old("status-stamped.json"));
    assert_eq!(page.offer(), Some((Turn::Off, true)));
    assert_eq!(page.says_instead(), None);
}

#[test]
fn turning_on_is_not_offered_where_nobody_can_be_asked() {
    let with = |prompt: Option<OperatorPrompt>| {
        let mut page = Approval::default();
        reread(
            &mut page,
            Read {
                prompt,
                ..answers(status("status-unstamped.json"))
            },
        );
        (page.offer(), page.prompt_says().map(str::to_owned))
    };
    for state in ["setup_required", "password_missing", "not_possible"] {
        let why = "CortexKit can't ask whether it's you yet.";
        assert_eq!(
            with(Some(prompt(state, why))),
            (Some((Turn::On, false)), Some(why.into())),
            "{state}"
        );
    }
    assert_eq!(
        with(Some(prompt("ready", "It works."))),
        (Some((Turn::On, true)), None)
    );
    // An older service doesn't say, and the request itself then answers.
    assert_eq!(with(None), (Some((Turn::On, true)), None));
    // A state from a newer one shows its sentence and stops nothing.
    assert_eq!(
        with(Some(prompt("later", "Something new."))),
        (Some((Turn::On, true)), Some("Something new.".into()))
    );
}

#[test]
fn the_review_of_turning_on_lists_settings_and_programs() {
    let page = reviewed(Turn::On);
    let mut state = SettingsState::default();
    state.schemas.insert(
        "b".into(),
        decode_schema(
            json!({"module_id": "b", "schema_digest": format!("sha256:{}", "a".repeat(64)),
                "schema": {"type": "object", "properties": {
                    "credential": {"type": "object", "title": "API key",
                        "x-ck-kind": "credential_ref"},
                    "limit": {"type": "integer", "title": "Result limit"}}}})
            .to_string()
            .as_bytes(),
        )
        .map_err(|error| error.to_string()),
    );
    let view = page
        .view(&state, &ModuleNames::default(), &|_| None)
        .unwrap();
    let ReviewBody::Approves {
        differences,
        expanded,
        level,
        settings,
        defaults,
        releases,
        programs,
    } = view.body
    else {
        panic!("the list of what counts as approved");
    };
    assert!(
        differences.is_empty(),
        "the older reply has no differences list"
    );
    assert_eq!(expanded, None, "there is no comparison on an older service");
    assert_eq!(level, None);
    assert_eq!(releases, None, "the recorded plan doesn't say");
    assert_eq!(defaults, []);
    let rows: Vec<_> = settings
        .iter()
        .flat_map(|group| {
            group
                .rows
                .iter()
                .map(|row| (&*group.module_id, &*row.label, &*row.value))
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("a", "/limit", "2"),
            ("b", "API key", SAVED_KEY),
            ("b", "Result limit", "3"),
            ("c", "/limit", "4"),
            ("d", "/limit", "5"),
        ]
    );
    let programs: Vec<_> = programs.iter().map(|p| p.module_id.as_str()).collect();
    assert_eq!(programs, ["a", "b", "c", "d"]);
    let digest = plan("stamp.json").digest;
    assert_eq!(
        view.operation,
        Some(Operation {
            kind: "config.apply",
            target: digest,
            choice: "Turn on".into()
        })
    );
}

fn review_reply(turn: Turn, reply: &Value) -> ReviewView {
    let mut page = page(match turn {
        Turn::On => "status-unstamped.json",
        Turn::Off => "status-stamped.json",
    });
    let Some(Request::Plan { review, .. }) = page.open(turn) else {
        panic!("the review asks for its plan");
    };
    let typed = serde_json::from_value(reply["view"].clone()).unwrap();
    assert_eq!(
        page.planned(review, planned(Ok(plan_of(typed).unwrap()))),
        None
    );
    view(&page)
}

#[test]
fn protection_line_needs_the_same_reviewed_value_and_module() {
    let plan = plan("stamp-plan.not-standard.json");
    let mut levels =
        crate::wire::settings::safety::decode_levels(&bytes(&json!({"stamped":false,"entries":[{
            "module_id":"daemon", "display_name":"CortexKit", "path":"/settings_changes",
            "current":"no_prompt", "matched_levels":["open"],
            "levels":{"open":{"value":"no_prompt", "line":"Settings can change without asking."}}
        }]})))
        .unwrap();
    let explain = |levels: &Levels| {
        protection_line(levels, &plan, "daemon", "/settings_changes").map(str::to_owned)
    };
    assert_eq!(
        explain(&levels).as_deref(),
        Some("Settings can change without asking.")
    );
    levels.entries[0].current = json!("prompt_loosening");
    assert_eq!(explain(&levels), None);
    levels.entries[0].current = json!("no_prompt");
    levels.entries[0].module_id = "different".into();
    assert_eq!(explain(&levels), None);
}

#[test]
fn the_stamp_review_shows_the_recorded_setup_differences_in_order() {
    let reply = &read("config-stamp-v1", "stamp-plan.not-standard.json")["reply"];
    let view = review_reply(Turn::On, reply);
    let ReviewBody::Approves { differences, .. } = view.body else {
        panic!("the list of what counts as approved");
    };
    assert_eq!(
        view.operation.unwrap().target,
        reply["view"]["digest"].as_str().unwrap()
    );
    let rows: Vec<_> = differences
        .iter()
        .map(|row| (row.message.as_str(), row.file.as_deref()))
        .collect();
    assert_eq!(
        differences
            .iter()
            .map(|row| row.routine)
            .collect::<Vec<_>>(),
        [true, true, false]
    );
    assert_eq!(
        rows,
        [
            (
                "CortexKit: Port differs from what Setup installs.",
                Some("/home/example/subc.jsonc")
            ),
            (
                "Automations starts with different options than Setup uses.",
                Some("/home/example/subc.jsonc")
            ),
            (
                "CortexKit: Confirmation for settings changes gives less protection than Balanced.",
                Some("/home/example/cortexkit/daemon.jsonc")
            ),
        ]
    );
}

#[test]
fn a_standard_installation_and_the_review_of_turning_off_have_no_setup_block() {
    let mut reply = read("config-stamp-v1", "stamp-plan.standard.json")["reply"].clone();
    let no_rows = |reply: &Value| {
        let ReviewBody::Approves { differences, .. } = review_reply(Turn::On, reply).body else {
            panic!("the list of what counts as approved");
        };
        assert!(differences.is_empty());
    };
    no_rows(&reply);
    let rows = json!([{"code": "arguments", "message": "Automations starts with other options."}]);
    reply["view"]["not_standard"] = rows.clone();
    no_rows(&reply);

    let mut reply = read("config-stamp-v1", "unstamp.json")["reply"].clone();
    reply["view"]["not_standard"] = rows;
    assert!(matches!(
        review_reply(Turn::Off, &reply).body,
        ReviewBody::Changes(_)
    ));
}

#[test]
fn setup_differences_keep_unknown_codes_and_only_drop_settings_already_in_sight() {
    let mut reply = read("config-stamp-v1", "stamp-plan.not-standard.json")["reply"].clone();
    reply["view"]["not_standard"] = json!([
        {"code": "future", "message": "A newer kind of difference."},
        {"code": "setting_changed", "message": "Already listed.", "module_id": "daemon", "setting": "/settings_changes"},
        {"code": "setting_changed", "message": "Another setting.", "module_id": "daemon", "setting": "/proxy"},
        {"code": "setting_changed", "message": "Another module.", "module_id": "basal", "setting": "/settings_changes"},
        {"code": "looser_than_balanced", "message": "Less protection.", "module_id": "daemon", "setting": "/settings_changes"},
    ]);
    let mut page = page("status-unstamped.json");
    let Some(Request::Plan { review, .. }) = page.open(Turn::On) else {
        panic!("expected a plan")
    };
    page.planned(review, planned(Ok(decode_plan(&bytes(&reply)).unwrap())));
    let before = page.operation().unwrap();
    let ReviewBody::Approves {
        differences,
        expanded,
        settings,
        ..
    } = view(&page).body
    else {
        panic!("the list of exceptions");
    };
    assert_eq!(expanded, Some(false));
    assert!(settings.is_empty());
    assert_eq!(differences.len(), 4);
    assert!(
        !differences[0].routine,
        "unknown reasons must remain in sight"
    );
    assert_eq!(
        differences[1].message,
        "CortexKit: Proxy differs from what Setup installs."
    );
    assert!(
        differences
            .iter()
            .all(|row| !row.message.contains("Already listed."))
    );
    assert!(page.toggle_list());
    assert_eq!(page.operation(), Some(before));
    let ReviewBody::Approves {
        differences,
        expanded,
        ..
    } = view(&page).body
    else {
        panic!("the list of what counts as approved");
    };
    assert_eq!(expanded, Some(true));
    let messages: Vec<_> = differences.iter().map(|row| row.message.as_str()).collect();
    assert_eq!(
        messages,
        [
            "CortexKit: check Settings in the full list. This version can’t explain the difference.",
            "CortexKit: Proxy differs from what Setup installs.",
            "Automations: /settings_changes differs from what Setup installs.",
            "CortexKit: Confirmation for settings changes gives less protection than Balanced."
        ]
    );
}

#[test]
fn only_an_explicit_comparison_can_fold_the_settings() {
    let mut reply = read("config-stamp-v1", "stamp-plan.standard.json")["reply"].clone();
    let summary = |reply: &Value| {
        let ReviewBody::Approves {
            level, expanded, ..
        } = review_reply(Turn::On, reply).body
        else {
            panic!("expected a stamp plan")
        };
        (level, expanded)
    };
    assert_eq!(
        summary(&reply),
        (Some("Safety level: Balanced".into()), Some(false))
    );
    reply["view"]["standard"] = json!(false);
    assert_eq!(summary(&reply).1, None, "exceptions missing");
    reply["view"]["not_standard"] = json!([{"code":"other","message":" "}]);
    assert_eq!(summary(&reply).1, None, "no readable reason");
}

#[test]
fn the_full_list_names_the_two_safety_choices_even_before_their_schemas_arrive() {
    let mut reply = read("config-stamp-v1", "stamp.json")["reply"].clone();
    let rows = &mut reply["view"]["plan"]["changeset"]["fields"];
    let mut item = rows[0].clone();
    let mut setting = |id: &str, path: &str, value: &str| {
        item["module_id"] = json!(id);
        item["path"] = json!(path);
        item["new"] = json!({"kind":"value", "value":value});
        item["new_source"] = json!("user");
        item.clone()
    };
    *rows = json!([
        setting("cerebellum", "/computer_use/takeover_approval", "timed"),
        setting("entorhinal", "/agent_requests", "ask_allow_always"),
        setting("another", "/agent_requests", "ask_allow_always"),
    ]);
    let ReviewBody::Approves { settings, .. } = review_reply(Turn::On, &reply).body else {
        panic!("expected the full list")
    };
    let value = |id: &str| {
        settings.iter().find(|g| g.module_id == id).unwrap().rows[0]
            .value
            .as_str()
    };
    assert!(value("cerebellum").contains("30 minutes"));
    assert!(value("entorhinal").contains("Always allow"));
    assert!(!value("another").contains("Always allow"));
}

/// The first review names every setting that has a value (issue #50). Those at
/// their defaults aren't listed as differing from them, but counted as approved
/// all the same.
#[test]
fn the_review_of_turning_on_keeps_the_defaults_apart() {
    let mut page = page("status-unstamped.json");
    let Some(Request::Plan { review, .. }) = page.open(Turn::On) else {
        panic!("the review asks for its plan");
    };
    let mut reply = read("config-stamp-v1", "stamp.json")["reply"].clone();
    let fields = &mut reply["view"]["plan"]["changeset"]["fields"];
    let fields = fields.as_array_mut().unwrap();
    let all = fields.len();
    fields[0]["new_source"] = json!("default");
    let default = fields[0]["path"].clone();
    let plan = decode_plan(&bytes(&reply)).unwrap();
    page.planned(review, planned(Ok(plan)));
    let ReviewBody::Approves {
        settings, defaults, ..
    } = view(&page).body
    else {
        panic!("the list of what counts as approved");
    };
    let paths = |groups: &[ApprovedGroup]| -> Vec<String> {
        let rows = groups.iter().flat_map(|group| &group.rows);
        rows.map(|row| row.path.clone()).collect()
    };
    assert_eq!(paths(&settings).len(), all - 1);
    assert_eq!(paths(&defaults), [default.as_str().unwrap()]);
}

#[test]
fn the_review_of_turning_off_lists_what_then_applies() {
    let view = view(&reviewed(Turn::Off));
    let ReviewBody::Changes(groups) = &view.body else {
        panic!("the list of what changes");
    };
    assert_eq!(groups.len(), 1);
    assert_eq!(
        (&*groups[0].rows[0].old, &*groups[0].rows[0].new),
        ("2", "6")
    );
}

#[test]
fn a_plan_that_does_something_else_is_never_offered() {
    let mut page = page("status-unstamped.json");
    let Some(Request::Plan { review, .. }) = page.open(Turn::On) else {
        panic!("a plan");
    };
    page.planned(review, planned(Ok(plan("unstamp.json"))));
    assert_eq!(page.operation(), None);
    assert!(matches!(view(&page).body, ReviewBody::Says(_)));
}

#[test]
fn an_approved_press_turns_it_on_and_off_and_closes_the_review() {
    for (turn, reply, standing) in [
        (Turn::On, "apply-stamp-approved.json", Standing::On),
        (Turn::Off, "apply-unstamp-approved.json", Standing::Off),
    ] {
        assert!(read("config-stamp-v1", reply)["reply"]["generation"].is_u64());
        let mut page = reviewed(turn);
        let digest = pressed(&mut page);
        assert_eq!(read("config-stamp-v1", reply)["request"]["digest"], digest);
        assert!(page.sending() && page.operation().is_none());
        assert_eq!(page.answered(&digest, apply_answer(Ok(()))), None);
        assert_eq!(page.standing(), standing);
        assert!(!page.review_open());
        assert!(matches!(page.begin_read(), Some(Request::Read { .. })));
    }
}

#[test]
fn a_declined_check_leaves_the_review_open_and_the_press_free() {
    let mut page = reviewed(Turn::On);
    let digest = pressed(&mut page);
    let said = refusal("apply-declined.json");
    assert_eq!(page.answered(&digest, apply_answer(Err(&said))), None);
    let shown = view(&page);
    let trouble = shown.trouble.unwrap();
    assert_eq!((trouble.words.as_str(), trouble.fault), (DECLINED, false));
    assert_eq!(page.operation().unwrap().target, digest);
}

#[test]
fn a_stale_review_is_read_again_and_the_old_press_does_nothing() {
    for name in ["apply-stale.json", "apply-changed-since-review.json"] {
        let mut page = reviewed(Turn::On);
        let old = page.operation().unwrap();
        let digest = pressed(&mut page);
        let answer = apply_answer(Err(&refusal(name)));
        let Some(Request::Plan { review, turn }) = page.answered(&digest, answer) else {
            panic!("{name}: the list is read again");
        };
        assert_eq!(turn, Turn::On);
        assert_eq!(view(&page).notice, Some(CHANGED), "{name}");
        assert_eq!(page.send(&old), None);
        let mut newer = plan("stamp.json");
        newer.digest = format!("sha256:{}", "b".repeat(64));
        page.planned(review, Planned::Plan(Box::new(newer.clone())));
        assert_eq!(page.send(&old), None, "{name}: the old press");
        assert_eq!(view(&page).notice, Some(CHANGED));
        assert_eq!(page.operation().unwrap().target, newer.digest);
    }
    let gone = CallError::Module(ErrorBody::new("plan_expired", "the plan expired"));
    assert_eq!(apply_answer(Err(&gone)), Answer::Expired);
}

#[test]
fn other_refusals_say_why_and_change_nothing() {
    for (name, words) in [
        ("apply-terminal.json", "There is no way to approve"),
        (
            "apply-non-owner.json",
            "Only the user that CortexKit runs as",
        ),
    ] {
        let mut page = reviewed(Turn::On);
        let digest = pressed(&mut page);
        page.answered(&digest, apply_answer(Err(&refusal(name))));
        let trouble = view(&page).trouble.unwrap();
        assert!(trouble.fault && trouble.words.starts_with(words), "{name}");
        assert_eq!(page.standing(), Standing::Off);
    }
}

#[test]
fn a_file_that_cannot_be_read_is_named_and_nothing_can_be_turned_on() {
    let mut page = page("status-unstamped.json");
    let Some(Request::Plan { review, .. }) = page.open(Turn::On) else {
        panic!("a plan");
    };
    page.planned(review, planned(Err(&refusal("stamp-unreadable.json"))));
    let shown = view(&page);
    assert!(shown.again && shown.operation.is_none());
    assert_eq!(
        shown.body,
        ReviewBody::Unreadable(vec![
            "CortexKit refused: configuration input must be a regular non-symlink file".into()
        ])
    );
    // Where the module list says which file, it is named.
    let modules = decode_modules(
        json!({"stamped": false, "modules": [{"module_id": "d", "display_name": "Delta",
            "gated": true, "status": "adopted", "file_error":
                {"code": "path_invalid", "message": "It isn't a regular file.",
                 "path": "/home/example/cortexkit/d.jsonc"}}]})
        .to_string()
        .as_bytes(),
    )
    .unwrap();
    let state = SettingsState {
        modules: Some(Ok(modules)),
        ..SettingsState::default()
    };
    let named = page
        .view(&state, &ModuleNames::default(), &|_| None)
        .unwrap();
    assert_eq!(
        named.body,
        ReviewBody::Unreadable(vec![
            "Delta, /home/example/cortexkit/d.jsonc: It isn't a regular file.".into()
        ])
    );
    let [Request::Plan { review, .. }] = page.again()[..] else {
        panic!("Try again reads the list again");
    };
    // A plan made in spite of an unreadable file names it as a refusal.
    let mut refused = plan("stamp.json");
    refused.refusals = serde_json::from_value(json!([
        {"module_id": "daemon", "path": "", "code": "value_invalid", "message": "not a boolean"}
    ]))
    .unwrap();
    let digest = refused.digest.clone();
    page.planned(review, Planned::Plan(Box::new(refused)));
    assert_eq!(page.operation(), None);
    assert!(matches!(&view(&page).body, ReviewBody::Unreadable(lines)
        if lines == &["Daemon: not a boolean".to_owned()]));
    // Try again stands there, too. It gives that plan back and reads the
    // list anew, which can then be turned on.
    assert!(view(&page).again);
    let requests = page.again();
    let [Request::Discard(given), Request::Plan { review, .. }] = &requests[..] else {
        panic!("Try again gives the refused plan back and reads the list again: {requests:?}");
    };
    assert_eq!(given, &digest);
    page.planned(*review, Planned::Plan(Box::new(plan("stamp.json"))));
    assert!(page.operation().is_some());
}

#[test]
fn a_lost_answer_reads_once_and_shows_what_is_true() {
    // It was turned on after all.
    let mut page = reviewed(Turn::On);
    let digest = pressed(&mut page);
    let lost = CallError::OutcomeUnknown("no answer".into());
    assert_eq!(page.answered(&digest, apply_answer(Err(&lost))), None);
    assert!(page.unsettled() && page.operation().is_none());
    let Some(Request::Read { serial }) = page.begin_read() else {
        panic!("one read of the state");
    };
    assert_eq!(page.begin_read(), None, "and only one");
    page.read_answered(serial, answers(status("status-stamped.json")));
    assert_eq!(page.standing(), Standing::On);
    assert!(!page.review_open());

    // It wasn't: the review says so, and the person may press again.
    let mut page = reviewed(Turn::On);
    let digest = pressed(&mut page);
    page.answered(&digest, Answer::Lost);
    let Some(Request::Read { serial }) = page.begin_read() else {
        panic!("one read of the state");
    };
    page.read_answered(serial, answers(status("status-unstamped.json")));
    let trouble = view(&page).trouble.unwrap();
    assert_eq!(trouble.words, no_reply(Turn::On));
    assert_eq!(page.operation().unwrap().target, digest);

    // Nobody can say: nothing can be pressed until a read has.
    let mut page = reviewed(Turn::On);
    let digest = pressed(&mut page);
    page.answered(&digest, Answer::Lost);
    let Some(Request::Read { serial }) = page.begin_read() else {
        panic!("one read of the state");
    };
    page.read_answered(
        serial,
        Read {
            status: Err("no".into()),
            ..answers(ApprovalStatus::default())
        },
    );
    assert_eq!(view(&page).body, ReviewBody::Says(NOT_KNOWN.into()));
    assert_eq!((page.operation(), page.begin_read()), (None, None));
    assert_eq!(page.again(), []);
    let Some(Request::Read { serial }) = page.begin_read() else {
        panic!("Try again reads the state once more");
    };
    page.read_answered(serial, answers(status("status-unstamped.json")));
    assert!(page.operation().is_some());
}

#[test]
fn a_read_begun_before_the_answer_was_lost_settles_nothing() {
    let mut page = reviewed(Turn::On);
    page.recheck();
    let Some(Request::Read { serial: early }) = page.begin_read() else {
        panic!("a read");
    };
    let digest = pressed(&mut page);
    page.answered(&digest, Answer::Lost);
    page.read_answered(early, answers(status("status-unstamped.json")));
    assert!(page.unsettled() && page.operation().is_none());
    assert!(page.begin_read().is_some());
}

#[test]
fn closing_gives_an_unsent_plan_back_and_leaves_a_sent_one() {
    let mut page = reviewed(Turn::On);
    let digest = page.operation().unwrap().target;
    assert_eq!(page.close(), Some(Request::Discard(digest)));
    assert!(!page.review_open());

    let mut page = reviewed(Turn::On);
    let digest = pressed(&mut page);
    assert_eq!(page.close(), None);
    assert!(!page.review_open());
    // Opened again while the check is out, it shows the same review.
    assert_eq!(page.open(Turn::On), None);
    assert!(view(&page).waiting);
    page.close();
    page.answered(&digest, Answer::Done);
    assert_eq!(page.standing(), Standing::On);
}

#[test]
fn a_plan_for_a_closed_review_is_given_back() {
    let mut page = page("status-unstamped.json");
    let Some(Request::Plan { review, .. }) = page.open(Turn::On) else {
        panic!("a plan");
    };
    assert_eq!(page.close(), None);
    let made = plan("stamp.json");
    assert_eq!(
        page.planned(review, Planned::Plan(Box::new(made.clone()))),
        Some(Request::Discard(made.digest))
    );
}

fn changed_file(name: &str) -> Waiting {
    let mut view = read("config-stamp-v1", name)["reply"]["view"].clone();
    view["settings_file_change"] = json!({"files": [
        {"module_id": "a", "layer": "user", "path": "/home/example/cortexkit/a.jsonc"}
    ]});
    let plan = decode_plan(&bytes(&json!({"view": view}))).unwrap();
    let mut files = Waiting::default();
    files.recheck();
    let serial = files.begin_read().unwrap();
    files.read_answered(serial, file_change::Read::Plan(Box::new(plan)));
    files
}

#[test]
fn a_wait_without_a_card_is_visible_but_only_a_file_capture_can_be_approved() {
    let mut reply = read("config-stamp-v1", "status-stamped.json")["reply"].clone();
    reply["status"]["pending_settings_card_reason"] =
        json!("no approving device to send the card to");
    let mut page = Approval::default();
    let state = SettingsState::default();
    let names = ModuleNames::default();
    let mut files = Waiting::default();
    files.recheck();
    let serial = files.begin_read().unwrap();
    files.read_answered(
        serial,
        file_change::Read::Plan(Box::new(plan("pending-proposal.json"))),
    );
    for (count, title) in [
        (1, "1 change to settings is waiting"),
        (2, "2 changes to settings are waiting"),
    ] {
        reply["status"]["pending_proposals"] = json!(count);
        reread(&mut page, answers(decode_approval(&bytes(&reply)).unwrap()));
        let rows = page.waiting(&files, &state, &names);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, title);
        assert!(!rows[0].review);
        let rows = page.waiting(&changed_file("pending-proposal.json"), &state, &names);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].review);
    }
    reply["status"]["pending_proposals"] = json!(0);
    reread(&mut page, answers(decode_approval(&bytes(&reply)).unwrap()));
    assert!(page.waiting(&files, &state, &names).is_empty());
}

#[test]
fn settings_card_code_explains_a_review_without_changing_the_no_plan_fallback() {
    let mut reply = read("config-stamp-v1", "status-stamped.json")["reply"].clone();
    reply["status"]["pending_settings_card_reason"] = json!("The service's own words");
    let state = SettingsState::default();
    let names = ModuleNames::default();
    let files = changed_file("pending-proposal.json");
    let mut page = Approval::default();
    for (code, sentence) in [
        (
            Some("too_many_changes"),
            Some("Too many changes for a phone. Review them here."),
        ),
        (Some("a_new_code"), None),
        (None, None),
    ] {
        if let Some(code) = code {
            reply["status"]["pending_settings_card_code"] = json!(code);
        } else {
            reply["status"]
                .as_object_mut()
                .unwrap()
                .remove("pending_settings_card_code");
        }
        for count in [1, 0] {
            reply["status"]["pending_proposals"] = json!(count);
            reread(&mut page, answers(decode_approval(&bytes(&reply)).unwrap()));
            let rows = page.waiting(&files, &state, &names);
            assert_eq!(rows.len(), 1);
            assert!(rows[0].review);
            assert_eq!(rows[0].no_card, sentence);

            let fallback = page.waiting(&Waiting::default(), &state, &names);
            if count == 0 {
                assert!(fallback.is_empty());
            } else {
                assert_eq!(fallback.len(), 1);
                assert_eq!(fallback[0].about, NO_CARD);
                assert!(!fallback[0].review);
                assert_eq!(fallback[0].no_card, None);
            }
        }
    }
}

#[test]
fn what_waits_is_one_row_for_all_settings_and_one_for_each_program() {
    let mut on = decode_approval(&bytes(&read(
        "config-settings-v1",
        "status-update.reply.json",
    )))
    .unwrap();
    on.waiting_programs = serde_json::from_value(json!([
        {"module_id": "zeta", "code": "needs_approval", "message": "Approve it."},
        {"module_id": "beta", "code": "withdrawn_version", "message": "It was withdrawn."},
    ]))
    .unwrap();
    let rows = |page: &Approval, files: &Waiting| -> Vec<(String, String, bool)> {
        page.waiting(files, &SettingsState::default(), &ModuleNames::default())
            .into_iter()
            .map(|row| (row.title, row.about, row.review))
            .collect()
    };
    let row = |title: &str, about: &str, review| (title.to_owned(), about.to_owned(), review);
    let mut page = Approval::default();
    reread(&mut page, answers(on.clone()));
    // Without the change itself, the update's note still counts its line.
    assert_eq!(
        rows(&page, &Waiting::default()),
        [
            row("1 setting changed", "A", false),
            row("Beta", "It was withdrawn.", false),
            row(
                "Zeta was replaced",
                "Its program file isn\u{2019}t from a CortexKit release",
                true
            ),
        ]
    );
    // The change touches /limit, the note /proxy.
    assert_eq!(
        rows(&page, &changed_file("pending-proposal.json"))[0],
        row("2 settings changed", "A", true)
    );
    // Nothing waits where approval is off.
    on.on = Some(false);
    reread(&mut page, answers(on));
    assert!(rows(&page, &changed_file("pending-proposal.json")).is_empty());
}

/// The offer stands only where it can be taken and was never answered.
#[test]
fn the_protection_is_offered_until_it_is_answered() {
    let never = |since: Value| {
        let mut reply = read("config-stamp-v1", "status-unstamped.json")["reply"].clone();
        reply["status"]["approval"] = json!({"on": false, "since_ms": since});
        answers(decode_approval(&bytes(&reply)).unwrap())
    };
    let with = |read: Read| {
        let mut page = Approval::default();
        reread(&mut page, read);
        page
    };
    let mut page = with(never(Value::Null));
    assert!(page.invites() && page.undecided());
    assert!(page.decline_invite() && !page.decline_invite());
    assert!(!page.invites() && !page.undecided());
    reread(&mut page, never(Value::Null));
    assert!(!page.invites(), "it isn't asked again");

    // Somebody turned it off, or the service doesn't say whether.
    assert!(!with(never(json!(1_798_121_100_000_i64))).invites());
    assert!(!with(answers(status("status-unstamped.json"))).invites());
    assert!(!with(answers(status("status-stamped.json"))).invites());
    // Nobody can be asked here, or it isn't known whether.
    for cant in [None, Some(prompt("setup_required", "Set it up."))] {
        let read = Read {
            prompt: cant,
            ..never(Value::Null)
        };
        assert!(!with(read).invites());
    }
    // An older service, whose updates would stop with it on.
    let old = Read {
        served: Served::No,
        ..never(Value::Null)
    };
    assert!(!with(old).invites());

    // Turned on and off again here, before the service has said since when.
    let mut page = with(never(Value::Null));
    let Some(Request::Plan { review, .. }) = page.open(Turn::On) else {
        panic!("a plan");
    };
    page.planned(review, planned(Ok(plan("stamp.json"))));
    let digest = pressed(&mut page);
    page.answered(&digest, Answer::Done);
    assert!(!page.invites());
}

fn shown_notes(name: &str) -> Vec<crate::wire::settings::approval::Note> {
    decode_show(&bytes(&read("config-settings-v1", name)))
        .unwrap()
        .notes
}

#[test]
fn an_updates_notes_stand_on_the_rows_they_are_about() {
    let notes = shown_notes("show-update.reply.json");
    let here = DraftKey::new("a", Level::User);
    let line = |message: &str, offers| RowNote {
        message: message.into(),
        offers,
    };
    assert_eq!(
        row_notes(&notes, &here, "/interval"),
        RowNotes {
            tag: None,
            lines: vec![line(
                "Version 1.4.0 suggests 30 instead of 60.",
                Use::Value(json!(30))
            )]
        }
    );
    assert_eq!(
        row_notes(&notes, &here, "/language"),
        RowNotes {
            tag: Some("New in 1.4.0".into()),
            lines: Vec::new()
        }
    );
    let proxy = row_notes(&notes, &here, "/proxy");
    assert_eq!(proxy.tag.as_deref(), Some("New in 1.4.0"));
    assert!(proxy.waits());
    assert_eq!(
        row_notes(&notes, &here, "/threads").lines,
        [line(
            "Version 1.4.0 doesn't accept 32 any more, so 4 applies.",
            Use::Nothing
        )]
    );
    assert!(row_notes(&notes, &here, "/other").is_empty());
    let project = DraftKey::new("a", Level::Project("P".into()));
    assert!(row_notes(&notes, &project, "/interval").is_empty());
}

#[test]
fn a_note_offers_only_what_it_carries() {
    let mut notes = shown_notes("show-update.kept.reply.json");
    let here = DraftKey::new("a", Level::User);
    notes[0].suggested = None;
    assert_eq!(
        row_notes(&notes, &here, "/interval").lines[0].offers,
        Use::Nothing
    );
    notes[0].code = "later".into();
    notes[0].suggested = Some(json!(30));
    let row = row_notes(&notes, &here, "/interval");
    assert_eq!(row.lines[0].offers, Use::Nothing);
    assert_eq!(row.lines[0].message, notes[0].message);
}

#[test]
fn a_button_names_a_word_or_a_number() {
    for (value, label) in [
        (json!(30), "Use 30"),
        (json!(0.5), "Use 0.5"),
        (json!("fast"), "Use fast"),
        (json!("two words"), "Use the suggested value"),
        (json!(""), "Use the suggested value"),
        (json!(true), "Use the suggested value"),
        (json!([1]), "Use the suggested value"),
    ] {
        assert_eq!(use_label(&value), label, "{value}");
    }
}

#[test]
fn the_review_says_a_value_as_its_page_does_and_a_list_whole() {
    let schema = decode_schema(
        json!({"module_id": "a", "schema_digest": format!("sha256:{}", "a".repeat(64)),
            "schema": {"type": "object", "properties": {
                "sync": {"type": "boolean"},
                "level": {"oneOf": [{"const": 1, "title": "Low"}, {"const": 2, "title": "High"}]},
                "keeper": {"oneOf": [{"const": "local-only", "title": "This computer"},
                    {"const": "anywhere"}]},
                "provider": {"type": "string", "enum": ["local_ai", "openai-compatible"]},
                "folders": {"type": "array", "items": {"type": "string"}}}}})
        .to_string()
        .as_bytes(),
    )
    .unwrap();
    let says = |path: &str, value: Value| {
        let known = crate::panes::settings::editing::known_field(&schema, path);
        approved_value(Some(&value), known)
    };
    let plain = |words: &str| (words.to_owned(), false);
    let code = |words: &str| (words.to_owned(), true);
    assert_eq!(says("/sync", json!(true)), plain("On"));
    assert_eq!(says("/sync", json!(false)), plain("Off"));
    assert_eq!(says("/level", json!(2)), plain("High"));
    let (folders, as_code) = says("/folders", json!(["one", "two"]));
    assert!(folders.contains("one") && folders.contains("two") && !as_code);
    assert_eq!(says("/unknown", json!(true)), plain("true"));
    // A choice goes by its title, and without one it keeps its spelling.
    assert_eq!(says("/keeper", json!("local-only")), plain("This computer"));
    assert_eq!(says("/keeper", json!("anywhere")), code("anywhere"));
    assert_eq!(
        says("/provider", json!("openai-compatible")),
        code("openai-compatible")
    );
    assert_eq!(says("/provider", json!("not_listed")), code("not_listed"));
}

/// No recorded reply says since when approval is on, or where a program
/// comes from.
#[test]
fn a_time_and_an_origin_show_once_the_service_gives_them() {
    let mut reply = read("config-stamp-v1", "status-stamped.json")["reply"].clone();
    reply["status"]["approval"] = json!({"on": true, "since_ms": 1_798_121_100_000_i64});
    let mut page = Approval::default();
    reread(&mut page, answers(decode_approval(&bytes(&reply)).unwrap()));
    assert_eq!(
        page.standing_words(Zone::Utc).as_deref(),
        Some("On since 24 December 2026")
    );

    let mut reply = read("config-stamp-v1", "stamp.json")["reply"].clone();
    let row = |module: &str, origin: &str, signer: Value| {
        json!({"module_id": module, "name": module, "path": format!("/example/{module}"),
            "origin": origin, "signer": signer})
    };
    let signed = json!({"state": "signed", "name": "Example Inc", "team": "ABCDE12345"});
    reply["view"]["programs"] = json!([
        row("a", "release", signed.clone()),
        row("b", "release", json!({"state": "invalid"})),
        row("c", "development", signed),
        row("c", "a later word", json!({"state": "invalid"})),
        row("c", "other", json!({"state": "unsigned"})),
        row("c", "other", json!({"state": "not_checked"})),
        row("c", "other", json!({"state": "a later word"})),
        row("c", "other", Value::Null)
    ]);
    let plan = decode_plan(&bytes(&reply)).unwrap();
    let (releases, others) =
        approved_programs(&plan, &SettingsState::default(), &ModuleNames::default());
    assert_eq!(
        releases.as_deref(),
        Some("2 programs from CortexKit releases")
    );
    let others: Vec<_> = others
        .iter()
        .map(|p| {
            let signer = p.signer.as_ref();
            (
                p.module_id.as_str(),
                p.path.as_deref(),
                signer.map(|signer| (signer.words.as_str(), signer.warns)),
            )
        })
        .collect();
    let c = |signer| ("c", Some("/example/c"), signer);
    assert_eq!(
        others,
        [
            c(Some(("Signed by Example Inc", false))),
            c(Some(("The signature doesn\u{2019}t fit this file", true))),
            c(Some(("Not signed", false))),
            c(None),
            c(None),
            c(None),
            ("d", None, None),
        ]
    );
}

fn waiting_files(view: Value) -> Waiting {
    let plan = decode_plan(&bytes(&json!({"op": "config.plan_get", "view": view}))).unwrap();
    let mut files = Waiting::default();
    files.recheck();
    let serial = files.begin_read().unwrap();
    assert!(files.read_answered(serial, file_change::Read::Plan(Box::new(plan))));
    files
}

#[test]
fn the_page_shows_waiting_parts_under_what_can_be_approved_or_alone() {
    let sentence = "Chat Views is off, so its changed settings wait until it runs again.";
    let set = "core-0.25.40-pretag/config-settings-v1";
    let mut page = page("status-stamped.json");
    assert_eq!(page.standing(), Standing::On);
    let names = ModuleNames::default();
    let state = SettingsState::default();

    let mut view: Value = read(set, "plan-waiting-module.json")["reply"]["view"].clone();
    let field = |module: &str, path: &str| {
        json!({
            "apply": "live", "module_id": module, "path": path, "project_id": null,
            "old": {"kind": "value", "value": 1}, "new": {"kind": "value", "value": 2},
            "old_source": "user", "new_source": "user", "reasons": []
        })
    };
    view["plan"]["changeset"]["fields"] = json!([field("a", "/one"), field("b", "/two")]);
    view["settings_file_change"] = json!({"files": [
        {"module_id": "a", "layer": "user", "path": "/home/example/cortexkit/a.jsonc"},
        {"module_id": "b", "layer": "user", "path": "/home/example/cortexkit/b.jsonc"}
    ]});
    let files = waiting_files(view);
    let rows = page.waiting(&files, &state, &names);
    let settings = rows
        .iter()
        .find(|row| row.waits == Waits::Settings)
        .expect("the approvable settings row");
    assert_eq!(settings.title, "2 settings changed");
    assert!(settings.review);
    assert_eq!(page.waiting_parts(&files), [sentence]);

    // Only the off part's file changed: no settings row to review, only the
    // service's sentence, while turning protection off stays on offer.
    let none_view: Value = read(set, "plan-nothing-to-approve.json")["reply"]["view"].clone();
    let files = waiting_files(none_view);
    assert!(page.waiting(&files, &state, &names).is_empty());
    assert_eq!(page.waiting_parts(&files), [sentence]);
    assert_eq!(page.offer(), Some((Turn::Off, true)));

    // A replaced program that waits is unrelated to settings files and keeps
    // its own row.
    let mut on = status("status-stamped.json");
    on.waiting_programs = serde_json::from_value(json!([
        {"module_id": "zeta", "code": "needs_approval", "message": "Approve it."}
    ]))
    .unwrap();
    reread(&mut page, answers(on));
    let rows = page.waiting(&files, &state, &names);
    assert_eq!(rows.len(), 1);
    assert!(matches!(rows[0].waits, Waits::Program(_)) && rows[0].review);
    assert_eq!(page.waiting_parts(&files), [sentence]);
}
