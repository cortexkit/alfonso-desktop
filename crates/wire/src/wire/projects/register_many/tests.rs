use serde_json::Value;

use super::*;
use crate::wire::projects::PRESENCE_UNAVAILABLE;

struct Case {
    batch: Batch,
    request: Value,
    reply: Result<Vec<u8>, CallError>,
}

/// The recorded calls of one file, each with the batch the app would build
/// for the same entries.
fn cases(recorded: &str) -> Vec<(String, Case)> {
    let recorded: Vec<Value> = serde_json::from_str(recorded).unwrap();
    let text = |value: &Value| value.as_str().map(str::to_owned);
    recorded
        .into_iter()
        .map(|record| {
            assert_eq!(record["method"], Op::ProjectRegisterMany.name());
            let request = &record["request"];
            let workspaces: Vec<_> = (request["newWorkspaces"].as_array().unwrap().iter())
                .map(|one| Workspace {
                    id: one["workspaceId"].as_str().unwrap(),
                    name: one["name"].as_str().unwrap(),
                })
                .collect();
            let projects: Vec<_> = (request["projects"].as_array().unwrap().iter())
                .map(|one| Project {
                    id: one["projectId"].as_str().unwrap(),
                    name: one["name"].as_str().unwrap(),
                    folder: one["roots"]
                        .as_array()
                        .map(|roots| roots[0].as_str().unwrap()),
                    workspace: one["workspaceId"].as_str(),
                })
                .collect();
            let key = request["requestKey"].as_str().unwrap();
            let batch = Batch::new(&workspaces, &projects, key).unwrap();
            let reply = &record["reply"];
            let reply = match reply.get("code") {
                Some(code) => {
                    let mut refusal =
                        ErrorBody::new(text(code).unwrap(), text(&reply["message"]).unwrap());
                    refusal.detail = Some(reply["detail"].clone()).filter(|d| !d.is_null());
                    Err(CallError::Module(refusal))
                }
                None => Ok(serde_json::to_vec(reply).unwrap()),
            };
            let case = Case {
                batch,
                request: request.clone(),
                reply,
            };
            (text(&record["case"]).unwrap(), case)
        })
        .collect()
}

fn answers(recorded: &str) -> Vec<(String, Result<Made, Failure>)> {
    cases(recorded)
        .into_iter()
        .map(|(name, case)| (name, case.batch.accept(case.reply)))
        .collect()
}

#[test]
fn the_app_asks_for_what_the_recordings_asked_for() {
    for recorded in [
        fixture!("project-register-many-v1/mixed-batch.json"),
        fixture!("project-register-many-v1/declined.json"),
    ] {
        for (name, case) in cases(recorded) {
            let sent = case.batch.request().params();
            let mut asked = case.request;
            assert_eq!(sent["newWorkspaces"], asked["newWorkspaces"], "{name}");
            assert_eq!(sent["requestKey"], asked["requestKey"], "{name}");
            for project in asked["projects"].as_array_mut().unwrap() {
                // The app says that a project has no folder, where the
                // recordings leave it out, and sends no kind.
                let project = project.as_object_mut().unwrap();
                project.entry("roots").or_insert_with(|| json!([]));
                project.remove("domain");
            }
            assert_eq!(sent["projects"], asked["projects"], "{name}");
        }
    }
}

#[test]
fn each_entry_has_its_own_outcome_and_the_same_batch_answers_again() {
    let answers = answers(fixture!("project-register-many-v1/mixed-batch.json"));
    assert_eq!(answers.len(), 2);
    assert_eq!(answers[0].1, answers[1].1, "the same batch sent again");
    let made = answers[0].1.as_ref().unwrap();

    assert_eq!(made.workspaces[0], Ok(()));
    let taken = made.workspaces[1].as_ref().unwrap_err();
    assert_eq!(taken.words(), "This workspace already exists.");

    let ids: Vec<_> = (made.projects.iter())
        .map(|one| one.as_ref().ok().map(|one| one.project_id.as_str()))
        .collect();
    assert_eq!(ids, [Some("pj-alpha"), None, None, None, Some("pj-last")]);
    assert_eq!(
        made.projects[2],
        Err(Failure::RootConflict(Some("pj-owner".into())))
    );
    let words: Vec<_> = (made.projects.iter())
        .filter_map(|one| one.as_ref().err().map(Failure::words))
        .collect();
    assert_eq!(
        words,
        [
            "This folder couldn't be found.",
            "This folder already belongs to another project.",
            "Its new workspace couldn't be made, so the project wasn't added.",
        ]
    );
}

#[test]
fn a_check_that_was_declined_or_ran_out_made_nothing_and_the_batch_can_go_again() {
    for (recorded, words) in [
        (
            fixture!("project-register-many-v1/declined.json"),
            "Verifying it\u{2019}s you didn\u{2019}t complete, so nothing was changed.",
        ),
        (
            fixture!("project-register-many-v1/timed-out.json"),
            "Not changed. Verifying it\u{2019}s you didn\u{2019}t complete.",
        ),
    ] {
        let cases = cases(recorded);
        assert_eq!(cases[0].1.batch, cases[1].1.batch, "the same request again");
        let answers = answers(recorded);
        let refused = answers[0].1.as_ref().unwrap_err();
        assert_eq!(refused.words(), words);
        assert!(!refused.cannot_ask(), "this computer could ask");
        let made = answers[1].1.as_ref().unwrap();
        assert!(made.projects.iter().all(Result::is_ok));
        assert_eq!(made.workspaces, [Ok(())]);
    }
}

#[test]
fn other_refusals_of_the_whole_batch_read_as_words() {
    let reused = answers(fixture!("project-register-many-v1/request-key-reused.json"));
    assert_eq!(
        reused[1].1.as_ref().unwrap_err().words(),
        "The earlier attempt had different details. Check the list."
    );
    let paired = answers(fixture!("project-register-many-v1/paired-desktop.json"));
    assert_eq!(paired[0].1.as_ref().unwrap().projects.len(), 2);
    assert_eq!(
        paired[1].1.as_ref().unwrap_err().words(),
        "This change isn't allowed from here."
    );
}

#[test]
fn a_reply_about_other_entries_does_not_say_what_was_made() {
    let fresh = || {
        cases(fixture!("project-register-many-v1/mixed-batch.json"))
            .remove(0)
            .1
    };
    let changed = |change: &dyn Fn(&mut Value)| {
        let case = fresh();
        let mut reply: Value = serde_json::from_slice(&case.reply.unwrap()).unwrap();
        change(&mut reply["result"]);
        case.batch.accept(Ok(serde_json::to_vec(&reply).unwrap()))
    };
    assert!(changed(&|_| {}).is_ok());
    for (what, change) in [
        (
            "another project",
            (&|r: &mut Value| {
                r["projects"][0]["project"]["projectId"] = "pj-other".into();
            }) as &dyn Fn(&mut Value),
        ),
        ("another name refused", &|r| {
            r["projects"][1]["name"] = "other".into()
        }),
        ("one missing", &|r| {
            r["projects"].as_array_mut().unwrap().pop();
        }),
        ("another workspace", &|r| {
            r["workspaces"][0]["workspaceId"] = "wk-other".into();
        }),
        ("a status of later", &|r| {
            r["projects"][0]["status"] = "queued".into()
        }),
    ] {
        assert_eq!(changed(change), Err(Failure::Unanswered), "{what}");
    }
}

#[test]
fn a_batch_holds_something_and_not_too_much() {
    let one = |id| Project {
        id,
        name: "Alpha",
        folder: None,
        workspace: None,
    };
    assert_eq!(Batch::new(&[], &[], "key"), None);
    let most: Vec<_> = (0..MOST).map(|_| one("pj")).collect();
    assert!(Batch::new(&[], &most, "key").is_some());
    let more: Vec<_> = (0..=MOST).map(|_| one("pj")).collect();
    assert_eq!(Batch::new(&[], &more, "key"), None);
}

/// A single registration reads the same refusal the same way.
#[test]
fn a_computer_that_cannot_ask_is_told_from_a_check_that_ran_out() {
    let refused = |reason: Option<&str>| {
        let mut refusal = ErrorBody::new(PRESENCE_UNAVAILABLE, "x");
        refusal.detail = reason.map(|reason| json!({ "reason": reason }));
        super::super::write_reply(Op::ProjectRegister, Err(CallError::Module(refusal))).unwrap_err()
    };
    assert_eq!(refused(Some("timeout")), Failure::NotVerified);
    for reason in [None, Some("no_session"), Some("of_next_year")] {
        assert!(refused(reason).cannot_ask(), "{reason:?}");
    }
}
