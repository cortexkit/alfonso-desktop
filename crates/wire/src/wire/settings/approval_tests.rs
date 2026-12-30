use serde_json::json;

use super::*;
use crate::wire::settings::file_change::{decode_status, status_of};
use crate::wire::settings::{decode_plan, decode_show};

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

#[test]
fn settings_card_code_survives_the_typed_status_and_raw_decoders() {
    let rows = read(
        "config-plan-programs-v1-pretag",
        "settings-card-not-sent.json",
    );
    let rows = rows.as_array().unwrap();
    let expected = [
        NoCardCode::NoApprovingDevice,
        NoCardCode::OnlyThisComputer,
        NoCardCode::TooManyChanges,
    ];
    assert_eq!(rows.len(), expected.len());
    let mut reply = read("config-stamp-v1", "status-stamped.json")["reply"].clone();
    for (row, code) in rows.iter().zip(expected) {
        reply["status"]
            .as_object_mut()
            .unwrap()
            .extend(row.as_object().unwrap().clone());
        let body = bytes(&reply);
        let typed: ConfigStatus = serde_json::from_value(reply["status"].clone()).unwrap();
        assert_eq!(
            typed.pending_settings_card_code.as_deref(),
            row["pending_settings_card_code"].as_str()
        );
        for card in [
            decode_status(&body).unwrap(),
            status_of(typed.clone()).unwrap(),
        ] {
            assert_eq!(card.no_card_code, Some(code));
            assert_eq!(
                card.no_card.as_deref(),
                row["pending_settings_card_reason"].as_str()
            );
        }
        for approval in [decode_approval(&body).unwrap(), approval_of(typed).unwrap()] {
            assert_eq!(approval.no_card_code, Some(code));
            assert_eq!(approval.waiting_without_card, Some(1));
        }
    }
}

#[test]
fn settings_card_code_is_evidence_only_when_known_and_no_card_was_sent() {
    let mut reply = json!({"op": "config.status", "status": {
        "state": "stamped", "pending_settings_card_code": "only_this_computer"
    }});
    assert!(decode_status(&bytes(&reply)).unwrap().reports_no_card());
    reply["status"]["pending_settings_card"] = json!("sha256:sent-card");
    assert!(!decode_status(&bytes(&reply)).unwrap().reports_no_card());
    assert_eq!(decode_approval(&bytes(&reply)).unwrap().no_card_code, None);

    reply["status"]
        .as_object_mut()
        .unwrap()
        .remove("pending_settings_card");
    for code in [Some("a_new_code"), None] {
        if let Some(code) = code {
            reply["status"]["pending_settings_card_code"] = json!(code);
        } else {
            reply["status"]
                .as_object_mut()
                .unwrap()
                .remove("pending_settings_card_code");
        }
        assert!(!decode_status(&bytes(&reply)).unwrap().reports_no_card());
        reply["status"]["pending_settings_card_reason"] = json!("A reason from the service");
        reply["status"]["pending_proposals"] = json!(1);
        let card = decode_status(&bytes(&reply)).unwrap();
        assert!(card.reports_no_card());
        assert_eq!(card.no_card_code, None);
        let approval = decode_approval(&bytes(&reply)).unwrap();
        assert_eq!(approval.no_card_code, None);
        assert_eq!(approval.waiting_without_card, Some(1));
        reply["status"]
            .as_object_mut()
            .unwrap()
            .remove("pending_settings_card_reason");
    }
}

fn shown(name: &str) -> Vec<Note> {
    decode_show(&bytes(&read(
        "config-settings-v1",
        &format!("show-update{name}.reply.json"),
    )))
    .unwrap()
    .notes
}

#[test]
fn each_recorded_show_gives_its_notes() {
    let kinds = |name: &str| -> Vec<(NoteKind, String)> {
        shown(name)
            .iter()
            .map(|note| (note.kind(), note.path.clone()))
            .collect()
    };
    let at = |kind, path: &str| (kind, path.to_owned());
    assert_eq!(kinds(".kept"), [at(NoteKind::Kept, "/interval")]);
    assert_eq!(
        kinds(".new"),
        [at(NoteKind::New, "/language"), at(NoteKind::New, "/proxy")]
    );
    assert_eq!(kinds(".replaced"), [at(NoteKind::Replaced, "/threads")]);
    assert_eq!(kinds(".waiting"), [at(NoteKind::Waiting, "/proxy")]);
    assert_eq!(
        kinds(""),
        [
            at(NoteKind::Kept, "/interval"),
            at(NoteKind::New, "/language"),
            at(NoteKind::New, "/proxy"),
            at(NoteKind::Replaced, "/threads"),
            at(NoteKind::Waiting, "/proxy"),
        ]
    );
    let kept = &shown(".kept")[0];
    assert_eq!(kept.message, "Version 1.4.0 suggests 30 instead of 60.");
    assert_eq!(kept.suggested, Some(json!(30)));
    assert_eq!(kept.version.as_deref(), Some("1.4.0"));
    assert_eq!(shown(".waiting")[0].suggested, None);
}

/// A typed reply has no notes yet, and reads as any other show.
#[test]
fn a_show_without_notes_has_none() {
    let mut reply = read("config-settings-v1", "show-update.reply.json");
    let typed: ConfigControlResponse = serde_json::from_value(reply.clone()).unwrap();
    let again = decode_show(&reencoded(&typed)).unwrap();
    assert!(again.notes.is_empty());
    reply.as_object_mut().unwrap().remove("notes");
    assert_eq!(decode_show(&bytes(&reply)).unwrap(), again);
}

#[test]
fn an_unknown_note_is_kept_and_an_unreadable_one_leaves_the_rest() {
    let mut reply = read("config-settings-v1", "show-update.kept.reply.json");
    reply["notes"] = json!([
        {"code": "moved", "message": "It has another place.", "path": "/interval", "later": 1},
        {"code": "kept"},
    ]);
    let show = decode_show(&bytes(&reply)).unwrap();
    assert_eq!(show.notes.len(), 1);
    assert_eq!(show.notes[0].kind(), NoteKind::Other);
    assert_eq!(show.notes[0].message, "It has another place.");
}

#[test]
fn a_status_says_whether_approval_is_on_and_what_waits() {
    let status = decode_approval(&bytes(&read(
        "config-settings-v1",
        "status-update.reply.json",
    )))
    .unwrap();
    assert_eq!(status.on, Some(true));
    let kinds: Vec<_> = status.notes["a"].iter().map(Note::kind).collect();
    assert_eq!(
        kinds,
        [NoteKind::Kept, NoteKind::Replaced, NoteKind::Waiting]
    );
    for (name, on) in [
        ("status-unstamped.json", Some(false)),
        ("status-stamped.json", Some(true)),
        ("status-hand-edited.json", Some(true)),
        ("status-after-unstamp.json", Some(false)),
    ] {
        let reply = read("config-stamp-v1", name)["reply"].clone();
        let status = decode_approval(&bytes(&reply)).unwrap();
        assert_eq!(status.on, on, "{name}");
        assert!(status.notes.is_empty() && status.waiting_programs.is_empty());
        let typed: ConfigStatus = serde_json::from_value(reply["status"].clone()).unwrap();
        assert_eq!(approval_of(typed).unwrap(), status, "{name}");
    }
}

#[test]
fn a_state_this_app_does_not_know_is_not_known() {
    let mut reply = read("config-stamp-v1", "status-stamped.json")["reply"].clone();
    reply["status"]["state"] = json!("half_stamped");
    assert_eq!(decode_approval(&bytes(&reply)).unwrap().on, None);
    reply["status"].as_object_mut().unwrap().remove("state");
    assert!(decode_approval(&bytes(&reply)).is_err());
}

/// Programs that wait come through the published types too. The sentence is
/// the one the recorded check gives for a refused start.
#[test]
fn a_status_names_the_programs_that_wait() {
    let check = read("config-program-check-v1", "needs-approval.json");
    let mut waits = check["reply"]["modules"][0]["stopped"].clone();
    waits["module_id"] = json!("a");
    let mut reply = read("config-stamp-v1", "status-stamped.json")["reply"].clone();
    reply["status"]["waiting_programs"] = json!([waits]);
    reply["status"]["file_errors"] = json!([
        {"module_id": "d", "code": "value_invalid", "message": "/limit isn't a number"}
    ]);
    let typed: ConfigStatus = serde_json::from_value(reply["status"].clone()).unwrap();
    let status = approval_of(typed).unwrap();
    assert_eq!(status, decode_approval(&bytes(&reply)).unwrap());
    let [program] = status.waiting_programs.as_slice() else {
        panic!("one program waits");
    };
    assert_eq!(program.module_id, "a");
    assert!(program.needs_approval());
    assert_eq!(status.unreadable[0].module_id, "d");
    assert_eq!(status.unreadable[0].error.message, "/limit isn't a number");
}

fn plan(name: &str) -> PlanView {
    decode_plan(&bytes(&read("config-stamp-v1", name)["reply"])).unwrap()
}

#[test]
fn a_plan_says_which_way_it_turns_and_what_it_approves() {
    for (name, on, off) in [
        ("stamp.json", true, false),
        ("plan-get-stamp.json", true, false),
        ("unstamp.json", false, true),
        ("plan-get-unstamp.json", false, true),
        ("pending-proposal.json", false, false),
    ] {
        let plan = plan(name);
        assert_eq!(turns(&plan, Turn::On), on, "{name}");
        assert_eq!(turns(&plan, Turn::Off), off, "{name}");
    }
    let stamp = plan("stamp.json");
    let approved = programs(&stamp);
    let ids: Vec<_> = approved.iter().map(|p| p.module_id.as_str()).collect();
    assert_eq!(ids, ["a", "b", "c", "d"]);
    // Nothing recorded says where a program comes from.
    assert!(
        approved
            .iter()
            .all(|p| p.origin == Origin::Other && p.path.is_none())
    );
    let fields = fields_with_hidden(&stamp);
    let hidden: Vec<_> = fields
        .iter()
        .filter(|field| {
            field
                .new
                .as_ref()
                .is_some_and(|new| new.get("redacted").is_some())
        })
        .map(|field| (field.module_id.as_str(), field.path.as_str()))
        .collect();
    assert_eq!(hidden, [("b", "/credential")]);
    assert_eq!(fields[0].new, Some(json!(2)));
}

/// No recorded reply has these members yet; their names are the service's.
#[test]
fn a_status_that_says_since_when_approval_is_on_gives_the_time() {
    let since = |approval: Value| {
        let mut reply = read("config-stamp-v1", "status-stamped.json")["reply"].clone();
        reply["status"]["approval"] = approval;
        let status = decode_approval(&bytes(&reply)).unwrap();
        (status.on, status.since_ms)
    };
    let at = 1_798_121_100_000_i64;
    assert_eq!(
        since(json!({"on": true, "since_ms": at, "channel": "app"})),
        (Some(true), Some(at))
    );
    assert_eq!(
        since(json!({"on": true, "since_ms": null, "channel": null})),
        (Some(true), None)
    );
}

#[test]
fn a_plans_programs_say_where_they_come_from_and_none_is_left_out() {
    let mut reply = read("config-stamp-v1", "stamp.json")["reply"].clone();
    let row = |module: &str, file: &str, origin: &str| {
        json!({"module_id": module, "name": module, "path": format!("/example/{file}"),
            "version": null, "sha256": "a".repeat(64), "origin": origin})
    };
    reply["view"]["programs"] = json!([
        row("a", "a", "release"),
        row("b", "b-helper", "release"),
        row("b", "b", "development"),
        row("c", "c", "a word from later"),
    ]);
    let found: Vec<_> = programs(&decode_plan(&bytes(&reply)).unwrap())
        .into_iter()
        .map(|p| (p.module_id, p.path, p.origin))
        .collect();
    let at = |module: &str| Some(format!("/example/{module}"));
    assert_eq!(
        found,
        [
            ("a".to_owned(), at("a"), Origin::Release),
            ("b".to_owned(), at("b"), Origin::Development),
            ("b".to_owned(), at("b-helper"), Origin::Release),
            ("c".to_owned(), at("c"), Origin::Other),
            // The digest covers it, so it is approved with the others.
            ("d".to_owned(), None, Origin::Other),
        ]
    );
}

/// Turning settings protection off, or going back to earlier settings, is the
/// person's alone. The service says so in a whole sentence, which stands as it
/// came.
#[test]
fn a_change_only_a_person_may_make_is_refused_in_the_services_words() {
    let sample = read("config-settings-v1", "unstamp-person-only.json");
    let message = sample["reply"]["message"].as_str().unwrap();
    assert_eq!(sample["reply"]["code"], "person_only");
    let refused =
        subc_client_rs::CallError::Module(subc_protocol::ErrorBody::new("person_only", message));
    assert_eq!(crate::wire::settings::said(&refused), message);
}

#[test]
fn left_out_and_program_plan_samples_read_through_their_decoders() {
    let shown = read("config-settings-v1", "project-show-left-out.json");
    let show = decode_show(&bytes(&shown["reply"])).unwrap();
    assert_eq!(show.notes.len(), 2);
    assert_eq!(
        show.notes[0].message,
        "This version doesn't know this setting, so it isn't used. A newer version may know it."
    );
    assert_eq!(
        show.notes[1].message,
        "The value doesn't fit this version (it has to be a whole number), so it isn't used. Careful: the project expects a limit here that doesn't count on this computer."
    );

    let status = read("config-settings-v1", "project-status-left-out.json");
    let card = decode_status(&bytes(&status["reply"])).unwrap();
    assert_eq!(card.card, None);
    assert_eq!(card.no_card, None);
    let approval = decode_approval(&bytes(&status["reply"])).unwrap();
    assert_eq!(approval.on, Some(false));
    assert!(approval.unreadable.is_empty());
    let notes = &approval.notes["a"];
    assert_eq!(notes.len(), 2);
    assert!(notes.iter().all(|note| note.kind() == NoteKind::Other));
    assert_eq!(notes[1].message, show.notes[1].message);

    for name in ["plan-waiting-module.json", "plan-nothing-to-approve.json"] {
        let sample = read("config-settings-v1", name);
        let plan = decode_plan(&bytes(&sample["reply"])).unwrap();
        assert_eq!(plan.waiting_modules.len(), 1, "{name}");
    }

    for name in ["plan-program.changed.json", "plan-program.new-file.json"] {
        let sample = read("config-settings-v1", name);
        let plan = decode_plan(&bytes(&sample["reply"])).unwrap();
        assert!(
            plan.fields.is_empty(),
            "{name}: program change has no field rows"
        );
        assert_eq!(
            plan.raw["program_changes"], sample["reply"]["view"]["program_changes"],
            "{name}"
        );
    }
    let refused = read(
        "config-settings-v1",
        "plan-program.nothing-to-approve.error.json",
    );
    assert_eq!(refused["reply"]["code"], "nothing_to_approve");
    assert!(decode_plan(&bytes(&refused["reply"])).is_err());
}
