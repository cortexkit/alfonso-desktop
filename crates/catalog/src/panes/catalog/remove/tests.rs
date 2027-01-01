use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::wire::projects::catalog_remove::{preview_reply, remove_reply};

fn package(name: &str, kind: &str) -> Package {
    let mut row = json!({
        "name": name,
        "kind": kind,
        "latest_version": "1.0.0",
        "summary": "A package.",
        "first_party": true,
        "published_at": "2026-12-07T09:00:00Z",
    });
    if kind == "memory-profile" {
        row["memory"] = json!({"role": "project", "serves": ["@cortexkit/domain-software"]});
    }
    serde_json::from_value(row).unwrap()
}

/// The reply of the served removal sample `case` in `file`.
fn served(file: &str, case: &str) -> Result<Vec<u8>, CallError> {
    let all: Vec<Value> = serde_json::from_str(file).unwrap();
    let record = all
        .into_iter()
        .find(|record| record["case"] == case)
        .unwrap_or_else(|| panic!("no sample {case}"));
    match &record["error"] {
        Value::Null => Ok(record["reply_bytes"].as_str().unwrap().as_bytes().to_vec()),
        error => Err(CallError::Module(
            serde_json::from_value(error.clone()).unwrap(),
        )),
    }
}

fn fleet(case: &str) -> Result<Vec<u8>, CallError> {
    served(fixture!("catalog-remove-v1/fleet.json"), case)
}

fn resets(case: &str) -> Result<Vec<u8>, CallError> {
    served(fixture!("catalog-remove-v1/project-resets.json"), case)
}

/// Names a user as the scenes' fleet does: the sample Alfonso is Alma, and
/// projects and kinds by their ids.
fn name(user: &User) -> String {
    match user.id.as_str() {
        "agent_0000000000000042" => "Alma".into(),
        "@cortexkit/domain-software" => "Software engineering projects".into(),
        id => id.into(),
    }
}

fn short(name: &str) -> String {
    name.rsplit('/').next().unwrap_or(name).into()
}

/// A removal of `package` whose plan answered `answer`.
fn planned(package: &str, answer: PlanAnswer) -> Removals {
    let mut removals = Removals::default();
    assert!(removals.previewing(package));
    assert!(!removals.previewing(package), "one read at a time");
    assert!(removals.planned(package, answer));
    removals
}

/// A persona an Alfonso runs on goes in one press: Prefrontal moves the
/// Alfonso to the standard persona when Entorhinal detaches the use.
#[test]
fn a_persona_in_use_is_removed_in_one_press() {
    let name_of = "@example/fleet-persona";
    let removals = planned(name_of, preview_reply(fleet("preview_detach")));
    let shown = removal_box(
        &package(name_of, "persona"),
        removals.of(name_of).unwrap(),
        PluginConsequences::default(),
        name,
        short,
    );
    assert_eq!(shown.title, "Remove fleet-persona?");
    assert_eq!(shown.groups.len(), 1);
    assert_eq!(shown.groups[0].label, "Runs on it");
    assert_eq!(
        shown.lines,
        [(
            Tone::Text,
            "A Fonso always runs on a persona. Removing fleet-persona moves Alma to the standard Fonso persona, then uninstalls it from all your computers.".into()
        )]
    );
    assert_eq!(shown.button, Some(("Move Alma and uninstall".into(), true)));
    assert_eq!(shown.close, CANCEL);
}

/// A memory pack's projects are named in the words, with the default
/// pack they go back to.
#[test]
fn a_memory_pack_names_its_projects_and_their_default() {
    let name_of = "@cortexkit/memory-old";
    let removals = planned(name_of, preview_reply(resets("preview_default_reset")));
    let shown = removal_box(
        &package(name_of, "memory-profile"),
        removals.of(name_of).unwrap(),
        PluginConsequences::default(),
        name,
        short,
    );
    assert!(shown.groups.is_empty());
    assert_eq!(
        shown.lines[0].1,
        "Two projects use it: a-project and served-project. It can\u{2019}t be removed while they do."
    );
    assert!(
        shown.lines[1]
            .1
            .starts_with("Removing it from both puts each project back on its kind\u{2019}s default pack (memory-swe)."),
        "{}",
        shown.lines[1].1
    );
    assert_eq!(
        shown.button,
        Some(("Remove from both and uninstall".into(), true))
    );
}

/// The person confirms the whole plan, so the box names what else it
/// uninstalls: the recorded removal of a pack takes the pack it is built on
/// along.
#[test]
fn a_removal_names_the_packages_that_go_along() {
    let name_of = "@cortexkit/memory-old";
    let title = |leaving: &Leaving| match leaving.name.as_str() {
        "@cortexkit/memory-base" => "Memory base".into(),
        other => short(other),
    };
    let mut removals = planned(name_of, preview_reply(resets("preview_null_reset")));
    let line = also_removed(name_of, removals.of(name_of).unwrap(), title);
    assert_eq!(
        line,
        Some(Also::Whole(
            "Also removes Memory base, which nothing else uses.".into()
        ))
    );

    // One that goes alone says nothing, and neither does a plan still unread.
    let alone = planned(name_of, preview_reply(resets("preview_default_reset")));
    assert_eq!(
        also_removed(name_of, alone.of(name_of).unwrap(), title),
        None
    );
    assert_eq!(also_removed(name_of, &Removing::default(), title), None);

    // Three are named; the rest are counted until the person asks for them.
    let Some(PlanAnswer::Plan(plan)) = removals.packages.get_mut(name_of).unwrap().plan.as_mut()
    else {
        panic!("the plan was read");
    };
    let named = |name: &str| Leaving {
        name: format!("@example/{name}"),
        version: "1.0.0".into(),
    };
    plan.leaving.extend(["one", "two"].map(named));
    let line = also_removed(name_of, removals.of(name_of).unwrap(), title);
    let three = "Also removes Memory base, one and two, which nothing else uses.";
    assert_eq!(line, Some(Also::Whole(three.into())));
    let Some(PlanAnswer::Plan(plan)) = removals.packages.get_mut(name_of).unwrap().plan.as_mut()
    else {
        panic!("the plan was read");
    };
    plan.leaving.extend(["three", "four"].map(named));
    let line = also_removed(name_of, removals.of(name_of).unwrap(), title);
    assert_eq!(
        line,
        Some(Also::Cut {
            start: "Also removes Memory base, one, two".into(),
            more: "and 2 more".into(),
            end: "which nothing else uses.",
        })
    );
    removals.show_all_leaving(name_of);
    let line = also_removed(name_of, removals.of(name_of).unwrap(), title);
    let all = "Also removes Memory base, one, two, three and four, which nothing else uses.";
    assert_eq!(line, Some(Also::Whole(all.into())));
}

/// A pack a kind of project uses as its default has no action, only why.
#[test]
fn a_kinds_default_pack_cannot_be_removed() {
    let name_of = "@cortexkit/memory-old";
    let removals = planned(name_of, preview_reply(resets("refusing_uses_only")));
    let shown = removal_box(
        &package(name_of, "memory-profile"),
        removals.of(name_of).unwrap(),
        PluginConsequences::default(),
        name,
        short,
    );
    assert_eq!(shown.title, "memory-old can\u{2019}t be removed");
    assert_eq!(
        shown.lines,
        [(
            Tone::Text,
            "It\u{2019}s the default memory pack for Software engineering projects, so it can\u{2019}t be removed.".into()
        )]
    );
    assert_eq!(shown.button, None);
    assert_eq!(shown.close, CLOSE);
}

/// A plan changed since the person confirmed it is read again and shown
/// with a notice; its confirmation is a new plan, under a new key, and a
/// retry of one plan keeps its key.
#[test]
fn a_stale_plan_is_read_again_and_confirmed_under_a_new_key() {
    let name_of = "@example/fleet-persona";
    let mut removals = planned(name_of, preview_reply(fleet("preview")));
    let first = removals.of(name_of).unwrap().plan().unwrap().digest.clone();
    let key = removals.key(name_of, &first, || "k1".into());
    assert_eq!(removals.key(name_of, &first, || "k2".into()), key);
    removals.removing(name_of, &first, key.clone());
    assert!(removals.out(name_of));
    assert!(
        !removals.previewing(name_of),
        "nothing is read while it is out"
    );
    let answered = removals.answered(&key, remove_reply(fleet("stale_confirmation")));
    assert_eq!(answered.preview.as_deref(), Some(name_of));
    assert!(!removals.out(name_of));
    removals.planned(name_of, preview_reply(fleet("preview_detach")));
    let removing = removals.of(name_of).unwrap();
    assert!(removing.stale);
    let second = removing.plan().unwrap().digest.clone();
    assert_ne!(second, first);
    assert_eq!(removals.key(name_of, &second, || "k2".into()), "k2");
    let removing = removals.of(name_of).unwrap();
    let shown = removal_box(
        &package(name_of, "persona"),
        removing,
        PluginConsequences::default(),
        name,
        short,
    );
    assert_eq!(shown.lines[0], (Tone::Notice, STALE.into()));
}

/// A removed package says so; a refused removal keeps its plan and words,
/// to confirm again.
#[test]
fn a_removal_ends_removed_or_in_words() {
    let name_of = "@example/fleet-persona";
    let mut removals = planned(name_of, preview_reply(fleet("preview_detach")));
    let digest = removals.of(name_of).unwrap().plan().unwrap().digest.clone();
    let idle = removal_box(
        &package(name_of, "persona"),
        removals.of(name_of).unwrap(),
        PluginConsequences::default(),
        name,
        short,
    );
    removals.removing(name_of, &digest, "k1".into());
    let busy = removal_box(
        &package(name_of, "persona"),
        removals.of(name_of).unwrap(),
        PluginConsequences::default(),
        name,
        short,
    );
    assert_eq!(busy.button, idle.button.map(|(label, _)| (label, false)));
    removals.answered("k1", remove_reply(fleet("step_1_peer")));
    let refused = removal_box(
        &package(name_of, "persona"),
        removals.of(name_of).unwrap(),
        PluginConsequences::default(),
        name,
        short,
    );
    assert_eq!(refused.lines.last().unwrap().0, Tone::Notice);
    assert_eq!(
        refused.button,
        Some(("Move Alma and uninstall".into(), true))
    );
    removals.removing(name_of, &digest, "k1".into());
    let answered = removals.answered("k1", remove_reply(fleet("removed")));
    assert_eq!(answered.finished.as_deref(), Some(name_of));
    let removed = removal_box(
        &package(name_of, "persona"),
        removals.of(name_of).unwrap(),
        PluginConsequences::default(),
        name,
        short,
    );
    assert_eq!(removed.title, "fleet-persona is removed");
    assert_eq!(removed.button, None);
}

#[test]
fn an_unconfirmed_removal_needs_a_new_review_but_keeps_the_request_key() {
    let id = "@example/fleet-persona";
    let preview = || preview_reply(fleet("preview_detach"));
    let mut removals = planned(id, preview());
    let digest = removals.of(id).unwrap().plan().unwrap().digest.clone();
    let key = removals.key(id, &digest, || "first".into());
    removals.removing(id, &digest, key.clone());
    let answer = removals.answered(&key, RemoveAnswer::Unconfirmed);
    assert!(answer.changed && answer.finished.is_none() && answer.preview.is_none());
    let removing = removals.of(id).unwrap();
    assert!(removing.plan().is_none());
    let shown = removal_box(
        &package(id, "persona"),
        removing,
        PluginConsequences::default(),
        name,
        short,
    );
    assert_eq!(shown.button, None);
    assert!(shown.groups.is_empty());
    assert_eq!(shown.lines, [(Tone::Notice, UNCONFIRMED.into())]);
    assert!(removals.previewing(id));
    assert!(removals.planned(id, preview()));
    assert_eq!(removals.of(id).unwrap().plan().unwrap().digest, digest);
    assert_eq!(removals.key(id, &digest, || "another".into()), key);
}

#[test]
fn a_plugin_enabled_here_cannot_be_removed_with_an_empty_list_of_uses() {
    let id = "@example/fleet-persona";
    let plugin = package(id, "plugin");
    let facts = PluginConsequences {
        connected: true,
        enabled_here: Some(1),
        signed_in: Some("Example"),
    };
    let preview = |case| {
        let removal = planned(id, preview_reply(fleet(case)));
        removal_box(&plugin, removal.of(id).unwrap(), facts, name, short)
    };
    let held = preview("preview");
    assert_eq!(held.button, None);
    assert_eq!(held.close, CLOSE);
    assert_eq!(
        held.lines,
        [
            (Tone::Text, "Enabled for 1 Fonso on this computer.".into()),
            (Tone::Notice, INCOMPLETE.into())
        ]
    );
    let complete = preview("preview_detach");
    assert!(matches!(complete.button, Some((_, true))));
    assert_eq!(complete.groups[0].users[0].id, "agent_0000000000000042");
}

#[test]
fn the_plugin_removal_names_deleted_permissions_and_only_a_known_sign_in() {
    let package_name = "@example/plugin-notion";
    let plugin = package(package_name, "plugin");
    let plan = planned(package_name, preview_reply(fleet("preview_detach")));
    let removing = plan.of(package_name).unwrap();
    let facts = |signed_in| PluginConsequences {
        connected: true,
        enabled_here: None,
        signed_in,
    };
    let shown = |signed_in| removal_box(&plugin, removing, facts(signed_in), name, short);
    assert!(shown(Some("Notion")).lines.ends_with(&[
        (
            Tone::Quiet,
            "What you allowed or blocked for its tools is deleted, too.".into()
        ),
        (
            Tone::Quiet,
            "You stay signed in to Notion until you remove it in Sign-ins & keys.".into()
        ),
    ]));
    assert!(shown(None).lines.ends_with(&[(
        Tone::Quiet,
        "What you allowed or blocked for its tools is deleted, too.".into()
    )]));
    let unknown = removal_box(
        &plugin,
        removing,
        PluginConsequences::default(),
        name,
        short,
    );
    assert_eq!(unknown.lines.len() + 1, shown(None).lines.len());
    let unread = removal_box(
        &plugin,
        &Removing::default(),
        facts(Some("Notion")),
        name,
        short,
    );
    assert_eq!(unread.lines, [(Tone::Quiet, READING.into())]);
}

/// The press names the plan's digest, so it authorizes that plan only.
#[test]
fn the_gate_names_the_plan() {
    let one = remove_operation("@a/b", "d1", "k1");
    assert_eq!(one.kind, "catalog.remove_from_all");
    assert_ne!(remove_operation("@a/b", "d2", "k1").choice, one.choice);
    assert_ne!(remove_operation("@a/c", "d1", "k1").target, one.target);
}
