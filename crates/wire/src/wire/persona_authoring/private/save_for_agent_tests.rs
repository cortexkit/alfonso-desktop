use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::super::{Digest, ExactVersion, Failure, PackageName, Slug};
use super::*;
use crate::wire::{Op, agent_configuration, agent_details::Apply};

fn samples() -> Value {
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/persona-authoring-v1.6/save-for-agent.json"
    ))
    .unwrap();
    vectors["samples"].clone()
}

fn reply(case: &Value) -> Result<Vec<u8>, CallError> {
    let reply = &case["reply"];
    if reply.get("code").is_some() {
        Err(CallError::Module(
            serde_json::from_value(reply.clone()).unwrap(),
        ))
    } else {
        Ok(serde_json::to_vec(reply).unwrap())
    }
}

fn write(case: &Value) -> SaveForAgent {
    let p = &case["request"]["params"];
    let field = |key| p[key].as_str().unwrap();
    let key = RequestKey::new(field("request_key")).unwrap();
    let write = if let Some(from) = p.get("from") {
        let name = PackageName::parse(from["name"].as_str().unwrap()).unwrap();
        let version = ExactVersion::parse(from["version"].as_str().unwrap()).unwrap();
        let installed = InstalledSelection {
            revision: 1,
            installed: vec![Installed {
                name: name.clone(),
                kind: PackageKind::Persona,
                version: version.as_str().into(),
            }],
        };
        let before = json!({"result": {
            "name": from["name"], "version": from["version"], "title": "Coach",
            "body": p["body"], "requires": p["requires"], "summary": p["summary"],
            "prompt": "Help to plan the day.\n",
        }});
        let read = read_original_reply(&name, &version, Ok(before.to_string().as_bytes())).unwrap();
        let mut draft = EditDraft::of(&read);
        draft.prompt = field("prompt").into();
        draft.title = field("title").into();
        let fork = Fork::catalog(
            Slug::parse(field("slug")).unwrap(),
            name,
            version,
            &installed,
            None,
            key,
        )
        .unwrap();
        Write::Fork(fork.changed(&read, &draft, None).unwrap())
    } else {
        let before = json!({"result": {
            "name": "local:persona-my-coach", "version": 1, "latest": true,
            "digest": field("digest"), "title": "My coach", "body": p["body"],
            "requires": p["requires"], "summary": p["summary"], "extends": null,
            "edited_from": null, "prompt": "Help to plan the day, and be brief.\n",
        }});
        let digest = Digest::parse(field("digest")).unwrap();
        let read = read_reply(&digest, Ok(before.to_string().as_bytes())).unwrap();
        let mut draft = EditDraft::of(read.base());
        draft.prompt = field("prompt").into();
        draft.title = field("title").into();
        Write::Edit(Edit::new(read.base(), &draft, None, key).unwrap())
    };
    let apply = p.get("apply").map(|one| {
        assert_eq!(one, "now");
        Apply::Now
    });
    let write = SaveForAgent::new(write, field("agent_id"), apply).unwrap();
    assert_eq!(write.params(), *p);
    assert_eq!(
        case["request"]["method"],
        Op::CorePersonaSaveForAgent.name()
    );
    write
}

#[test]
fn save_for_agent_replays_every_recorded_case() {
    let cases = samples();
    let copy_write = write(&cases["copy-catalog-persona"]);
    let copy = save_for_agent_reply(
        &copy_write,
        reply(&cases["copy-catalog-persona"]).as_deref(),
    )
    .unwrap();
    assert_eq!(copy.receipt.slot().slug.as_str(), "my-coach");
    assert_eq!(copy.receipt.version(), 1);
    assert!(!copy.plan_sent);
    assert_eq!(copy.chat_notice, None);

    for (name, version, notice) in [
        ("edit-private-persona", 2, None),
        ("chat-not-reached", 1, Some("flow_caller_no_scope")),
    ] {
        let answer =
            save_for_agent_reply(&write(&cases[name]), reply(&cases[name]).as_deref()).unwrap();
        assert_eq!(answer.receipt.version(), version);
        assert_eq!(answer.chat_notice.as_deref(), notice);
    }
    for name in ["refused-assignment", "unstamped-caller"] {
        let case = &cases[name];
        assert!(matches!(
            save_for_agent_reply(&write(case), reply(case).as_deref()),
            Err(Failure::Refused(_))
        ));
    }
    let list = list_reply(reply(&cases["list-after-refusal"]).as_deref()).unwrap();
    assert!(list.is_complete());
    assert!(
        !list
            .rows()
            .iter()
            .any(|row| row.slot().slug.as_str() == "not-saved")
    );
    for name in ["page-before", "page-after"] {
        agent_configuration::agent_configuration_reply(reply(&cases[name])).unwrap();
    }
    let repeat = &cases["repeat"];
    assert_eq!(write(repeat), copy_write);
    assert_eq!(
        save_for_agent_reply(&copy_write, reply(repeat).as_deref()),
        Ok(copy.clone())
    );
    let check = &cases["request-status"];
    assert_eq!(copy_write.status_params(), check["request"]["params"]);
    assert_eq!(
        save_for_agent_status_reply(&copy_write, reply(check).as_deref()),
        Ok(Some(copy))
    );
}

#[test]
fn save_for_agent_does_not_confirm_a_different_assignment() {
    let case = &samples()["copy-catalog-persona"];
    let write = write(case);
    let before = case["reply"].clone();
    for field in ["agent_id", "persona"] {
        let mut changed = before.clone();
        changed["result"]["agent"][field] = json!("somebody else");
        assert_eq!(
            save_for_agent_reply(&write, Ok(changed.to_string().as_bytes())),
            Err(Failure::Malformed)
        );
    }
    let absent = br#"{"result":{"state":"not_recorded"}}"#;
    assert_eq!(save_for_agent_status_reply(&write, Ok(absent)), Ok(None));
}
