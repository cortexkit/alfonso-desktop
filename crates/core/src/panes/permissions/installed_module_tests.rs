use serde_json::{Value, json};

use super::*;
use crate::wire::permissions;

const ALLOW: &str = "key-guard, a module you installed";
const DENY: &str = "Key Guard (key-guard), a module you installed";

fn read(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap()
}

fn all() -> Value {
    read(include_str!(
        "../../../../../fixtures/permissions-installed-module-v1/list-all.json"
    ))
}

#[test]
fn permissions_installed_module_provider_and_approvals_lists_agree() {
    let provider = read(include_str!(
        "../../../../../fixtures/permissions-installed-module-v1/provider-list.json"
    ));
    let list_all = all();
    let filtered = read(include_str!(
        "../../../../../fixtures/permissions-installed-module-v1/list-all-agent-filtered.json"
    ));
    let reply = &list_all["reply"];
    let held = recorded::held(reply);
    let all = held.inventory.as_ref().unwrap();
    assert_eq!(all.grants.len(), 2);
    assert_eq!(provider["calls"][1]["request"], filtered["request"]);
    assert_eq!(provider["calls"][1]["reply"]["grants"], json!([]));
    assert!(recorded::whole(&filtered["reply"]).grants.is_empty());

    let directly: Vec<_> = provider["calls"][0]["reply"]["grants"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| permissions::grant(row).unwrap())
        .collect();
    assert_eq!(all.grants, directly);
    let model = Model::sample(0);
    let groups = ordered(all, None);
    assert_eq!(groups.len(), 1);
    assert_eq!(holder_name(&groups[0].0, &model), DENY);
    assert!(ordered(all, Some("agent-alf")).is_empty());
    assert!(
        groups[0]
            .1
            .iter()
            .all(|row| holder_agent(&row.holder).is_none())
    );
    assert_eq!(
        installed_module_name(&all.grants[0].holder).as_deref(),
        Some(ALLOW)
    );
    assert_eq!(
        installed_module_name(&all.grants[1].holder).as_deref(),
        Some(DENY)
    );
    let names = ModuleNames::default();
    let shown = Shown {
        alfonso: None,
        names: &names,
        computers: None,
        called: &Default::default(),
        connections: Connections::default(),
        computer: None,
        zone: Zone::Utc,
    };
    let View::List(list) = view(&held, &model, shown, Workers::default(), None, 1_000_000) else {
        panic!("a served list should be visible");
    };
    let [group] = &list.given[..] else {
        panic!("the rows share an installed module");
    };
    assert!(matches!(group.holder, Holder::InstalledModule { .. }));
    assert_eq!(group.name, DENY);
    assert_eq!(
        group
            .rows
            .iter()
            .map(|row| row.installed_module.as_deref().unwrap())
            .collect::<Vec<_>>(),
        [ALLOW, DENY]
    );
    assert_eq!(
        group
            .rows
            .iter()
            .map(|row| row.revoke.as_ref().unwrap().label)
            .collect::<Vec<_>>(),
        ["Revoke", "Revoke…"]
    );
}

#[test]
fn permissions_installed_module_allow_and_denial_use_the_recorded_removals() {
    let allow = read(include_str!(
        "../../../../../fixtures/permissions-installed-module-v1/revoke-allow.json"
    ));
    let deny = read(include_str!(
        "../../../../../fixtures/permissions-installed-module-v1/revoke-deny.json"
    ));
    let held = recorded::held(&all()["reply"]);
    for (recording, blocked, other) in [(allow, false, "deny"), (deny, true, "allow")] {
        let id = recording["request"]["id"].as_str().unwrap();
        let target = held
            .inventory
            .as_ref()
            .unwrap()
            .shown()
            .find(|row| row.id == id)
            .unwrap();
        assert_eq!(installed_module_denial(target), blocked);
        assert!(revocable(&held, target));
        assert_eq!(permissions::revoke_params(target), recording["request"]);
        assert_eq!(
            recording["operator_confirm"]["operation"],
            if blocked {
                "permissions.unblock"
            } else {
                "permissions.revoke"
            }
        );
        if blocked {
            assert!(
                recording["operator_confirm"]["summary"]
                    .as_str()
                    .unwrap()
                    .contains("Key Guard (key-guard)")
            );
        }
        assert_eq!(
            permissions::revoke_outcome(Ok(serde_json::to_vec(
                &json!({"result": recording["reply"]})
            )
            .unwrap())),
            Revoke::Revoked
        );
        let after = recorded::whole(&recording["list_after"]);
        assert_eq!(after.grants.len(), 1);
        assert_eq!(after.grants[0].id, format!("chat-key-guard-{other}"));
    }
}

#[test]
fn permissions_installed_module_labels_never_supply_builtin_identity() {
    let model = Model::sample(0);
    let base = all();
    let named = |id: &str, label: &str| {
        let mut row = base["reply"]["modules"][0]["grants"][0].clone();
        row["holder"] = json!({"kind":"installed_module", "module_id":id, "label":label});
        permissions::grant(&row).unwrap().holder
    };
    let plain = named("prefrontal", "\u{2066}Approvals\n\u{200b}");
    assert_eq!(
        holder_name(&plain, &model),
        "Approvals (prefrontal), a module you installed"
    );
    assert_eq!(holder_name(&named("key-guard", "key-guard"), &model), ALLOW);
    assert_eq!(
        holder_name(&named("key-guard", &"é".repeat(90)), &model),
        format!("{} (key-guard), a module you installed", "é".repeat(80))
    );
    assert!(!plain.is(&Holder::Module {
        id: "prefrontal".into(),
        label: Some("Approvals".into())
    }));
}

/// A module that was allowed and runs can still be missing from the chats. Its
/// row says so in the provider's words, and no other row does.
#[test]
fn an_allowed_module_that_does_not_work_says_why() {
    let list = read(include_str!(
        "../../../../../fixtures/module-hooks-permission-v1/permissions-list-problem.json"
    ));
    let rows = &list["reply"]["result"]["grants"];
    let said: Vec<_> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|row| permissions::grant(row).unwrap().problem)
        .collect();
    let words = rows[0]["problem"]["text"].as_str().unwrap();
    assert_eq!(said, [Some(words.to_owned()), None]);
    // A reason this app has no words for is no reason to guess any.
    let mut wordless = rows[0].clone();
    wordless["problem"].as_object_mut().unwrap().remove("text");
    assert_eq!(permissions::grant(&wordless).unwrap().problem, None);
}

/// A "Don't allow" can stop a permission without being in the list itself. The
/// row then says that it has no effect, as it says any other trouble.
#[test]
fn a_permission_stopped_by_a_rule_that_is_not_listed_says_so() {
    let list = read(include_str!(
        "../../../../../fixtures/permissions-sign-v1.5/list.json"
    ));
    let rows = &list["with_the_feature"]["reply"]["modules"][0]["grants"];
    let stopped = permissions::grant(&rows[1]).unwrap();
    assert_eq!(
        stopped.problem.as_deref(),
        Some("Has no effect now: a \"Don't allow\" stops it.")
    );
    assert_eq!(permissions::grant(&rows[0]).unwrap().problem, None);
}
