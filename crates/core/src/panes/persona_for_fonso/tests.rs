use super::*;

fn sample(name: &str) -> Value {
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/persona-authoring-v1.7/save-for-agent.json"
    ))
    .unwrap();
    vectors["samples"][name].clone()
}

#[test]
fn persona_for_fonso_checks_the_selected_computers_operations() {
    let base = [
        Op::CorePersonaRead,
        Op::CorePersonaList,
        Op::CorePersonaRequestStatus,
    ];
    let all = [
        base.as_slice(),
        &[
            Op::CorePersonaSave,
            Op::CoreAgentSetPersona,
            Op::CorePersonaSaveForAgent,
        ],
    ]
    .concat();
    assert_eq!(
        Method::from_offers(|op| all.contains(&op)),
        Some(Method::Together)
    );
    assert_eq!(
        Method::from_offers(|op| all.contains(&op) && op != Op::CorePersonaSaveForAgent),
        Some(Method::Separate)
    );
    for missing in base {
        assert_eq!(
            Method::from_offers(|op| all.contains(&op) && op != missing),
            None
        );
    }
    assert_eq!(
        Method::from_offers(|op| base.contains(&op) || op == Op::CorePersonaSave),
        None
    );
}

#[test]
fn persona_for_fonso_edits_only_a_confirmed_sole_users_latest_version() {
    let edit = sample("edit-private-persona");
    let p = &edit["request"]["params"];
    let digest = p["digest"].as_str().unwrap();
    let source = Source::Private(
        Slug::parse("my-coach").unwrap(),
        Digest::parse(digest).unwrap(),
    );
    let list = private::list_reply(Ok(sample("list-after-refusal")["reply"]
        .to_string()
        .as_bytes()))
    .unwrap();
    assert_eq!(
        unique_slug("My Coach", &list).unwrap().as_str(),
        "my-coach-2"
    );
    let body = json!({"result": {
        "name": "local:persona-my-coach", "version": 1, "latest": true, "digest": digest,
        "title": "Assistant", "body": p["body"], "requires": p["requires"], "summary": p["summary"],
        "extends": null, "edited_from": null, "prompt": "Before",
    }});
    let mira = json!({"agent_id": "mira", "name": "Mira", "version": 1});
    let kim = json!({"agent_id": "kim", "name": "Kim", "version": 1});
    for (latest, agents, expected) in [
        (true, Some(vec![mira.clone()]), PrivateUse::OnlyThisFonso),
        (true, Some(vec![mira.clone(), kim]), PrivateUse::Shared),
        (true, None, PrivateUse::CopyWithoutReason),
        (false, Some(vec![mira]), PrivateUse::CopyWithoutReason),
    ] {
        let mut reply = body.clone();
        reply["result"]["latest"] = json!(latest);
        if let Some(agents) = agents {
            reply["result"]["used_by"] = json!({"agents": agents, "slots": []});
        }
        let loaded = source
            .loaded("mira", Ok(reply.to_string().as_bytes()))
            .unwrap();
        assert!(matches!(loaded, Loaded::Private { use_kind, .. } if use_kind == expected));
        let save = loaded
            .draft_save("Mira", &list, "After", RequestKey::new("save").unwrap())
            .unwrap();
        assert_eq!(save.params()["prompt"], "After");
        for field in ["body", "requires", "summary"] {
            assert_eq!(save.params()[field], p[field]);
        }
        if expected == PrivateUse::OnlyThisFonso {
            assert!(matches!(save, Write::Edit(_)));
            assert_eq!(save.params()["digest"], digest);
        } else {
            assert!(matches!(save, Write::Fork(_)));
            assert_eq!(save.params()["from"]["digest"], digest);
            assert_eq!(save.params()["slug"], "assistant-for-mira");
            assert_eq!(save.params()["title"], "Assistant for Mira");
        }
    }
}
