use std::collections::BTreeSet;

use serde_json::{Value, json};
use subc_protocol::ErrorBody;

use crate::wire::Op;

use super::super::{
    Base, Body, Capability, Delivery, Digest, ExactVersion, Flow, GithubSkill, Need, PackageName,
    Refusal, Requires, Skill, SkillDelivery, SkillSource, Slug, Want,
};
use super::*;

const SAVE_OPS: &str =
    include_str!("../../../../../../fixtures/persona-authoring-v1/save-ops.json");
const PREVIEW: &str = include_str!("../../../../../../fixtures/persona-authoring-v1/preview.json");

const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
const CONTENT: &str = "89abcdef0123456789abcdef0123456789abcdef0123456789abcdef01234567";

fn sample(file: &str, name: &str) -> Value {
    let samples: Value = serde_json::from_str(file).unwrap();
    samples["samples"][name].clone()
}

fn key(key: &str) -> RequestKey {
    RequestKey::new(key).unwrap()
}

fn slug(slug: &str) -> Slug {
    Slug::parse(slug).unwrap()
}

fn digest(digest: &str) -> Digest {
    Digest::parse(digest).unwrap()
}

fn package(name: &str) -> PackageName {
    PackageName::parse(name).unwrap()
}

fn exact(version: &str) -> ExactVersion {
    ExactVersion::parse(version).unwrap()
}

fn installed(name: &str, kind: PackageKind, version: &str) -> Installed {
    Installed {
        name: package(name),
        kind,
        version: version.into(),
    }
}

fn selection(revision: u64, installed: Vec<Installed>) -> InstalledSelection {
    InstalledSelection {
        revision,
        installed,
    }
}

fn decoded<T: serde::de::DeserializeOwned>(value: Value) -> T {
    serde_json::from_value(value).unwrap()
}

/// The version a recorded `persona.read` reply gave, taken member by member
/// from the recording as the read reply's decoder hands it over.
fn loaded(name: &str) -> LoadedBase {
    let read = &sample(SAVE_OPS, name)["reply"]["result"];
    let text = |member: &str| read[member].as_str().unwrap().to_owned();
    LoadedBase {
        slug: Slug::of_local_name(&text("name")).unwrap(),
        digest: digest(&text("digest")),
        version: read["version"].as_u64().unwrap(),
        content: Content {
            body: decoded(read["body"].clone()),
            prompt: text("prompt"),
            requires: decoded(read["requires"].clone()),
            summary: text("summary"),
            title: text("title"),
        },
    }
}

/// The triage drafts the recordings save from nothing.
fn triage(prompt: &str) -> FlatDraft {
    FlatDraft {
        capabilities: vec![],
        extends: None,
        flows: vec![],
        options: vec![],
        prompt: prompt.into(),
        skills: vec![],
        slug: slug("triage"),
        summary: "Triage requests.".into(),
        title: "Triage".into(),
    }
}

fn create(draft: FlatDraft, selection: Option<&InstalledSelection>, request_key: &str) -> Write {
    Write::Create(Create::new(draft, selection, key(request_key)).unwrap())
}

fn edit(
    base: &LoadedBase,
    draft: &EditDraft,
    selection: Option<&InstalledSelection>,
    request_key: &str,
) -> Result<Write, Blocked> {
    Edit::new(base, draft, selection, key(request_key)).map(Write::Edit)
}

/// The write each recorded save or delete is, built from typed values
/// independently of the recording, or `None` for a recording this module
/// can't build because its parameters carry a member no form sends.
fn built(label: &str, name: &str) -> Option<Write> {
    let first = selection(
        1,
        vec![
            installed("@fixture/persona-first", PackageKind::Persona, "1.0.0"),
            installed("@fixture/persona-missing", PackageKind::Persona, "1.0.0"),
            installed("@fixture/persona-third", PackageKind::Persona, "1.0.0"),
        ],
    );
    let triage_digest =
        || digest("d7346c5f239ccb41a668d808e777285b96d76d97b10d6c63b09537c2e71c7b0b");
    let urgency = || {
        let mut draft = EditDraft::of(&loaded("read"));
        draft.prompt = "Triage incoming requests by urgency.\n".into();
        draft
    };
    let with_work = || {
        let mut draft = urgency();
        draft.capabilities = vec![Capability::new("prefrontal:work/v1", Want::Mandatory).unwrap()];
        draft
    };
    let back = || {
        let mut draft = EditDraft::of(&loaded("read-edited"));
        draft.prompt = "Triage incoming requests.\n".into();
        draft
    };
    let write = match (label, name) {
        ("save-ops", "create" | "replay-create") => {
            create(triage("Triage incoming requests.\n"), None, "first")
        }
        ("save-ops", "name-taken") => create(triage("Already taken.\n"), None, "new-key"),
        ("save-ops", "template-invalid") => {
            let mut draft = triage("{{ options.missing }}\n");
            draft.slug = slug("broken");
            create(draft, None, "invalid-template")
        }
        ("save-ops", "message-tool-option") => {
            let mut draft = triage("No reply option.\n");
            draft.slug = slug("broken");
            draft.options = vec![decoded(json!({
                "default": "say",
                "id": "reply",
                "title": "Reply",
                "values": [{"id": "say", "message_tool": "say", "title": "Say"}],
            }))];
            create(draft, None, "message-tool")
        }
        ("save-ops", "chain-too-deep") => {
            let mut draft = triage("Too many bases.\n");
            draft.slug = slug("too-deep");
            draft.extends = Some(Base::Catalog(package("@fixture/persona-third")));
            create(draft, Some(&first), "too-deep")
        }
        ("save-ops", "edit-repoint") => edit(&loaded("read"), &urgency(), None, "change").unwrap(),
        ("save-ops", "agent-moving" | "slot-ineligible") => {
            edit(&loaded("read"), &with_work(), None, "change").unwrap()
        }
        ("save-ops", "unchanged-edit") => edit(
            &loaded("read"),
            &EditDraft::of(&loaded("read")),
            None,
            "same",
        )
        .unwrap(),
        ("save-ops", "stale") => edit(
            &loaded("read"),
            &EditDraft::of(&loaded("read")),
            None,
            "stale",
        )
        .unwrap(),
        ("save-ops", "edit-back" | "version-exists") => {
            edit(&loaded("read-edited"), &back(), None, "back").unwrap()
        }
        ("save-ops", "inherited-option-changed") => {
            let base = loaded("read-catalog-fork");
            let mut draft = EditDraft::of(&base);
            draft.options[0].title = "Message".into();
            edit(&base, &draft, None, "inherited-option").unwrap()
        }
        ("save-ops", "fork-catalog") => Write::Fork(
            Fork::catalog(
                slug("fork-child"),
                package("@fixture/persona-first"),
                exact("1.0.0"),
                &first,
                None,
                key("fork-child"),
            )
            .unwrap(),
        ),
        ("save-ops", "fork-invalid-title") => Write::Fork(
            Fork::catalog(
                slug("bad-title"),
                package("@fixture/persona-first"),
                exact("1.0.0"),
                &first,
                Some(" ".into()),
                key("fork-title"),
            )
            .unwrap(),
        ),
        ("save-ops", "fork-missing-dependency") => Write::Fork(
            Fork::catalog(
                slug("broken"),
                package("@fixture/persona-missing"),
                exact("1.0.0"),
                &first,
                None,
                key("fork-missing"),
            )
            .unwrap(),
        ),
        ("save-ops", "fork-private") => Write::Fork(Fork::private(
            slug("forked"),
            triage_digest(),
            None,
            key("fork"),
        )),
        ("save-ops", "key-conflict-default") => Write::Fork(Fork::private(
            slug("forked"),
            triage_digest(),
            Some("Triage".into()),
            key("fork"),
        )),
        ("save-ops", "delete" | "in-use") => {
            Write::Delete(Delete::new(triage_digest(), key("first")))
        }
        ("preview", "setup-old-closure") => {
            let mut draft = triage("Local prompt.");
            draft.slug = slug("old-closure");
            draft.extends = Some(Base::Builtin);
            create(draft, None, "preview-setup")
        }
        ("preview", "setup-successor") => {
            let base = successor_baseline();
            let mut draft = EditDraft::of(&base);
            draft.prompt = "Saved successor.".into();
            edit(&base, &draft, None, "preview-setup-successor").unwrap()
        }
        _ => return None,
    };
    Some(write)
}

/// A made-up kept version standing in for the one the preview recordings'
/// successor save edits; the recordings hold no read of it. Its prompt
/// text is invented and its integer version is a guess, so nothing checks
/// a reply against it.
fn successor_baseline() -> LoadedBase {
    LoadedBase {
        slug: slug("old-closure"),
        digest: digest("a67135092f17aa7dc2cb240e02f96d29853cd69aa33c5aa5f31fcfde1d7860d1"),
        version: 2,
        content: Content {
            body: decoded(json!({
                "capabilities": [],
                "extends": "base",
                "flows": [],
                "options": [],
                "prompt": "prompt.md",
                "skills": [],
            })),
            prompt: "An earlier local prompt.".into(),
            requires: decoded(json!({"packages": {}})),
            summary: "Triage requests.".into(),
            title: "Triage".into(),
        },
    }
}

/// Recorded writes no form can express: `base-unsupported` adds a body
/// member this editor never adds, and `unstamped-caller` an `operator`.
/// They are replayed only as raw parameters through the refusal mapping.
const UNBUILDABLE: [&str; 2] = ["base-unsupported", "unstamped-caller"];

/// Every recorded write, by file and case name, so a recording that stops
/// being built (or a new one) shows up here instead of going untested.
const WRITES: [(&str, &str); 25] = [
    ("save-ops", "agent-moving"),
    ("save-ops", "base-unsupported"),
    ("save-ops", "chain-too-deep"),
    ("save-ops", "create"),
    ("save-ops", "delete"),
    ("save-ops", "edit-back"),
    ("save-ops", "edit-repoint"),
    ("save-ops", "fork-catalog"),
    ("save-ops", "fork-invalid-title"),
    ("save-ops", "fork-missing-dependency"),
    ("save-ops", "fork-private"),
    ("save-ops", "in-use"),
    ("save-ops", "inherited-option-changed"),
    ("save-ops", "key-conflict-default"),
    ("save-ops", "message-tool-option"),
    ("save-ops", "name-taken"),
    ("save-ops", "replay-create"),
    ("save-ops", "slot-ineligible"),
    ("save-ops", "stale"),
    ("save-ops", "template-invalid"),
    ("save-ops", "unchanged-edit"),
    ("save-ops", "unstamped-caller"),
    ("save-ops", "version-exists"),
    ("preview", "setup-old-closure"),
    ("preview", "setup-successor"),
];

fn file(label: &str) -> &'static str {
    match label {
        "save-ops" => SAVE_OPS,
        "preview" => PREVIEW,
        _ => unreachable!("{label}"),
    }
}

#[test]
fn every_recorded_write_is_listed() {
    let mut recorded = BTreeSet::new();
    for label in ["save-ops", "preview"] {
        let samples: Value = serde_json::from_str(file(label)).unwrap();
        for (name, case) in samples["samples"].as_object().unwrap() {
            let method = case["request"]["method"].as_str().unwrap();
            if method == "persona.save" || method == "persona.delete" {
                recorded.insert((label, name.clone()));
            }
        }
    }
    let listed: BTreeSet<_> = WRITES
        .iter()
        .map(|(label, name)| (*label, (*name).to_owned()))
        .collect();
    assert_eq!(recorded, listed);
}

#[test]
fn every_recorded_write_is_built_byte_for_byte() {
    for (label, name) in WRITES {
        let case = sample(file(label), name);
        let Some(write) = built(label, name) else {
            assert!(UNBUILDABLE.contains(&name), "{name} is not built");
            continue;
        };
        assert_eq!(
            write.op().name(),
            case["request"]["method"].as_str().unwrap(),
            "{name}"
        );
        // The recordings order members by name, as the requests do, so the
        // compact texts are equal only when every member and value is.
        assert_eq!(
            serde_json::to_string(&write.params()).unwrap(),
            serde_json::to_string(&case["request"]["params"]).unwrap(),
            "{name}"
        );
        assert_eq!(
            write.key().as_str(),
            case["request"]["params"]["request_key"].as_str().unwrap()
        );
    }
}

#[test]
fn recordings_no_form_can_express_stay_unbuildable() {
    let params = &sample(SAVE_OPS, "base-unsupported")["request"]["params"];
    let body: Body = serde_json::from_value(params["body"].clone()).unwrap();
    assert_eq!(serde_json::to_value(&body).unwrap(), params["body"]);
    // Only a persona that was read with it can send it back.
    let written = create(triage("Triage incoming requests.\n"), None, "first").params();
    assert!(params["body"].get("delegates_to").is_some());
    assert!(written["body"].get("delegates_to").is_none());
    let params = &sample(SAVE_OPS, "unstamped-caller")["request"]["params"];
    let sent = create(triage("Triage incoming requests.\n"), None, "first").params();
    assert!(params.get("operator").is_some());
    assert!(sent.get("operator").is_none());
}

#[test]
fn a_replayed_create_is_the_same_write_with_the_same_bytes() {
    let first = built("save-ops", "create").unwrap();
    let replay = built("save-ops", "replay-create").unwrap();
    assert_eq!(first, replay);
    assert_eq!(first.body(), replay.body());
}

#[test]
fn a_fork_title_is_sent_only_when_reviewed_and_changes_the_request() {
    let plain = built("save-ops", "fork-private").unwrap();
    let titled = built("save-ops", "key-conflict-default").unwrap();
    assert_eq!(plain.key(), titled.key());
    assert_ne!(plain, titled);
    assert_ne!(plain.params(), titled.params());
    assert!(plain.params().get("title").is_none());
    assert_eq!(titled.params()["title"], "Triage");
    let mut without = titled.params();
    without.as_object_mut().unwrap().remove("title");
    assert_eq!(without, plain.params());
}

// --- The edit round trip ----------------------------------------------------

#[test]
fn a_prompt_only_edit_of_a_catalog_fork_sends_its_body_and_pins_unchanged() {
    let read = sample(SAVE_OPS, "read-catalog-fork")["reply"]["result"].clone();
    let base = loaded("read-catalog-fork");
    let mut draft = EditDraft::of(&base);
    draft.prompt = "Catalog authoring prompt, reworded.\n".into();
    let write = edit(&base, &draft, None, "reword").unwrap();
    let params = write.params();

    let members: Vec<&str> = params
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        members,
        [
            "body",
            "digest",
            "prompt",
            "request_key",
            "requires",
            "summary",
            "title"
        ]
    );
    // The body (the prompt's file name, the base and the option with its
    // message tools) and the pins go back exactly as read.
    assert_eq!(
        serde_json::to_string(&params["body"]).unwrap(),
        serde_json::to_string(&read["body"]).unwrap()
    );
    assert_eq!(params["body"]["prompt"], "PROMPT.md");
    assert_eq!(
        serde_json::to_string(&params["requires"]).unwrap(),
        serde_json::to_string(&read["requires"]).unwrap()
    );
    assert_eq!(params["digest"], read["digest"]);
    assert_eq!(params["prompt"], "Catalog authoring prompt, reworded.\n");
    assert_eq!(params["summary"], read["summary"]);
    assert_eq!(params["title"], read["title"]);
    // What only the read says is never sent: no integer version, no
    // top-level base, no message tool snapshot, no history.
    let Write::Edit(sent) = &write else {
        unreachable!()
    };
    assert_eq!(sent.base_version(), 1);
    assert!(!sent.is_unchanged());
    assert_eq!(sent.base_slot().to_string(), {
        let name = read["name"].as_str().unwrap();
        format!("{name}@{}", read["digest"].as_str().unwrap())
    });
    assert_eq!(write.selection_revision(), None);
}

#[test]
fn an_unchanged_round_trip_is_exact_and_known_unchanged() {
    for name in ["read", "read-edited", "read-catalog-fork"] {
        let read = sample(SAVE_OPS, name)["reply"]["result"].clone();
        let base = loaded(name);
        let write = edit(&base, &EditDraft::of(&base), None, "same").unwrap();
        assert_eq!(
            write.params(),
            json!({
                "body": read["body"],
                "digest": read["digest"],
                "prompt": read["prompt"],
                "request_key": "same",
                "requires": read["requires"],
                "summary": read["summary"],
                "title": read["title"],
            }),
            "{name}"
        );
        let Write::Edit(sent) = write else {
            unreachable!()
        };
        assert!(sent.is_unchanged(), "{name}");
    }
    // A new key or a changed title is a different write but the same
    // content is still what decides whether the edit changed anything.
    let base = loaded("read");
    let mut draft = EditDraft::of(&base);
    draft.title = "Triage desk".into();
    let Write::Edit(sent) = edit(&base, &draft, None, "other").unwrap() else {
        unreachable!()
    };
    assert!(!sent.is_unchanged());
}

/// A made-up kept version with every kind of declaration: a Catalog base, a
/// capability, a Catalog skill and a GitHub skill, a pinned and an unpinned
/// flow, and a pin no declaration accounts for.
fn pinned_base() -> LoadedBase {
    LoadedBase {
        slug: slug("desk"),
        digest: digest(&"1".repeat(64)),
        version: 3,
        content: Content {
            body: decoded(json!({
                "capabilities": [{"capability": "acme:notes/v1", "need": "mandatory"}],
                "extends": "@acme/persona-base",
                "flows": [
                    {"flow": "@acme/flow-a", "need": "mandatory"},
                    {"flow": "@acme/flow-b", "need": "optional"},
                ],
                "options": [],
                "prompt": "PROMPT.md",
                "skills": [
                    {"delivery": "search", "need": "recommended", "skill": "@acme/skill-a"},
                    {
                        "commit": COMMIT,
                        "content_sha256": CONTENT,
                        "need": "mandatory",
                        "skill": "github:acme/tools#lint",
                    },
                ],
            })),
            prompt: "Keep the desk tidy.\n".into(),
            requires: decoded(json!({"packages": {
                "@acme/extra": "0.4.0",
                "@acme/flow-a": "1.0.0",
                "@acme/persona-base": "1.3.0",
                "@acme/skill-a": "2.0.0",
            }})),
            summary: "Tidies the desk.".into(),
            title: "Desk".into(),
        },
    }
}

fn pins(write: &Write) -> Value {
    write.params()["requires"].clone()
}

#[test]
fn local_declarations_are_added_edited_and_removed_exactly() {
    let base = pinned_base();
    let installed = selection(
        9,
        vec![
            installed("@acme/skill-b", PackageKind::Skill, "1.1.0"),
            installed("@acme/flow-c", PackageKind::Flow, "3.0.0"),
        ],
    );

    // Added: a capability, a Catalog skill, a GitHub skill and a flow.
    let mut draft = EditDraft::of(&base);
    draft
        .capabilities
        .push(Capability::new("acme:calendar/v1", Want::Optional(Delivery::Search)).unwrap());
    draft.skills.push(Skill::new(
        SkillSource::Package(package("@acme/skill-b")),
        Want::Mandatory,
    ));
    draft.skills.push(Skill::new(
        SkillSource::Github(GithubSkill::new("github:acme/tools#format", COMMIT, CONTENT).unwrap()),
        Want::Recommended(SkillDelivery::Pinned),
    ));
    draft.flows.push(Flow {
        flow: package("@acme/flow-c"),
        need: Need::Recommended,
    });
    let write = edit(&base, &draft, Some(&installed), "add").unwrap();
    assert_eq!(
        write.params(),
        json!({
            "body": {
                "capabilities": [
                    {"capability": "acme:notes/v1", "need": "mandatory"},
                    {"capability": "acme:calendar/v1", "delivery": "search", "need": "optional"},
                ],
                "extends": "@acme/persona-base",
                "flows": [
                    {"flow": "@acme/flow-a", "need": "mandatory"},
                    {"flow": "@acme/flow-b", "need": "optional"},
                    {"flow": "@acme/flow-c", "need": "recommended"},
                ],
                "options": [],
                "prompt": "PROMPT.md",
                "skills": [
                    {"delivery": "search", "need": "recommended", "skill": "@acme/skill-a"},
                    {
                        "commit": COMMIT,
                        "content_sha256": CONTENT,
                        "need": "mandatory",
                        "skill": "github:acme/tools#lint",
                    },
                    {"need": "mandatory", "skill": "@acme/skill-b"},
                    {
                        "commit": COMMIT,
                        "content_sha256": CONTENT,
                        "delivery": "pinned",
                        "need": "recommended",
                        "skill": "github:acme/tools#format",
                    },
                ],
            },
            "digest": "1".repeat(64),
            "prompt": "Keep the desk tidy.\n",
            "request_key": "add",
            "requires": {"packages": {
                "@acme/extra": "0.4.0",
                "@acme/flow-a": "1.0.0",
                "@acme/flow-c": "3.0.0",
                "@acme/persona-base": "1.3.0",
                "@acme/skill-a": "2.0.0",
                "@acme/skill-b": "1.1.0",
            }},
            "summary": "Tidies the desk.",
            "title": "Desk",
        })
    );
    assert_eq!(write.selection_revision(), Some(9));

    // Edited: needs and deliveries change, names stay, so no pin moves and
    // no selection is needed.
    let mut draft = EditDraft::of(&base);
    draft.capabilities[0] =
        Capability::new("acme:notes/v1", Want::Recommended(Delivery::Pinned)).unwrap();
    draft.skills[0] = Skill::new(
        SkillSource::Package(package("@acme/skill-a")),
        Want::Mandatory,
    );
    draft.skills[1] = Skill::new(
        draft.skills[1].source().clone(),
        Want::Optional(SkillDelivery::Search),
    );
    draft.flows[0].need = Need::Optional;
    let write = edit(&base, &draft, None, "change").unwrap();
    let body = &write.params()["body"];
    assert_eq!(
        body["capabilities"],
        json!([{"capability": "acme:notes/v1", "delivery": "pinned", "need": "recommended"}])
    );
    assert_eq!(
        body["skills"],
        json!([
            {"need": "mandatory", "skill": "@acme/skill-a"},
            {
                "commit": COMMIT,
                "content_sha256": CONTENT,
                "delivery": "search",
                "need": "optional",
                "skill": "github:acme/tools#lint",
            },
        ])
    );
    assert_eq!(
        body["flows"],
        json!([
            {"flow": "@acme/flow-a", "need": "optional"},
            {"flow": "@acme/flow-b", "need": "optional"},
        ])
    );
    assert_eq!(pins(&write), serde_json::to_value(&base.requires).unwrap());
    assert_eq!(write.selection_revision(), None);

    // Removed: every capability, skill and flow. The base's and the extra
    // pin stay; the removed references' pins go.
    let mut draft = EditDraft::of(&base);
    draft.capabilities.clear();
    draft.skills.clear();
    draft.flows.clear();
    let write = edit(&base, &draft, None, "remove").unwrap();
    let params = write.params();
    assert_eq!(params["body"]["capabilities"], json!([]));
    assert_eq!(params["body"]["skills"], json!([]));
    assert_eq!(params["body"]["flows"], json!([]));
    assert_eq!(
        params["requires"],
        json!({"packages": {"@acme/extra": "0.4.0", "@acme/persona-base": "1.3.0"}})
    );
}

// --- Pins on edit -----------------------------------------------------------

#[test]
fn a_changed_removed_or_added_base_builds_no_edit() {
    let catalog = pinned_base();
    let installed = selection(
        2,
        vec![installed(
            "@acme/persona-other",
            PackageKind::Persona,
            "1.0.0",
        )],
    );
    for extends in [
        Some(Base::Catalog(package("@acme/persona-other"))),
        Some(Base::Builtin),
        None,
    ] {
        let mut draft = EditDraft::of(&catalog);
        draft.extends = extends;
        assert_eq!(
            edit(&catalog, &draft, Some(&installed), "rebase"),
            Err(Blocked::BaseChanged)
        );
    }
    let triage = loaded("read");
    for extends in [Base::Builtin, Base::Catalog(package("@acme/persona-other"))] {
        let mut draft = EditDraft::of(&triage);
        draft.extends = Some(extends);
        assert_eq!(
            edit(&triage, &draft, Some(&installed), "rebase"),
            Err(Blocked::BaseChanged)
        );
    }
}

#[test]
fn a_removed_reference_drops_its_pin_only_when_no_reference_still_uses_it() {
    let mut base = pinned_base();
    base.content.body.skills.push(Skill::new(
        SkillSource::Package(package("@acme/flow-a")),
        Want::Optional(SkillDelivery::Pinned),
    ));
    // The flow goes but a skill of the same package stays: the pin stays.
    let mut draft = EditDraft::of(&base);
    draft
        .flows
        .retain(|flow| flow.flow != package("@acme/flow-a"));
    let write = edit(&base, &draft, None, "drop-flow").unwrap();
    assert_eq!(pins(&write)["packages"]["@acme/flow-a"], "1.0.0");
    // Both go: so does the pin.
    draft.skills.retain(|skill| skill.name() != "@acme/flow-a");
    let write = edit(&base, &draft, None, "drop-both").unwrap();
    assert!(pins(&write)["packages"].get("@acme/flow-a").is_none());
    assert_eq!(pins(&write)["packages"]["@acme/extra"], "0.4.0");
}

#[test]
fn removing_the_last_local_skill_keeps_the_base_and_extra_pins() {
    let base = pinned_base();
    let mut draft = EditDraft::of(&base);
    draft.skills.clear();
    let write = edit(&base, &draft, None, "no-skills").unwrap();
    assert_eq!(
        pins(&write),
        json!({"packages": {
            "@acme/extra": "0.4.0",
            "@acme/flow-a": "1.0.0",
            "@acme/persona-base": "1.3.0",
        }})
    );
}

#[test]
fn an_added_reference_must_match_a_kept_extra_pin() {
    let base = pinned_base();
    let mut draft = EditDraft::of(&base);
    draft.skills.push(Skill::new(
        SkillSource::Package(package("@acme/extra")),
        Want::Mandatory,
    ));
    let same = selection(
        4,
        vec![installed("@acme/extra", PackageKind::Skill, "0.4.0")],
    );
    let write = edit(&base, &draft, Some(&same), "extra").unwrap();
    assert_eq!(pins(&write), serde_json::to_value(&base.requires).unwrap());
    assert_eq!(write.selection_revision(), Some(4));

    let other = selection(
        5,
        vec![installed("@acme/extra", PackageKind::Skill, "0.5.0")],
    );
    assert_eq!(
        edit(&base, &draft, Some(&other), "extra"),
        Err(Blocked::PinConflict {
            name: package("@acme/extra")
        })
    );
}

#[test]
fn a_reads_pins_never_stand_in_for_the_installed_selection() {
    let base = pinned_base();
    let mut draft = EditDraft::of(&base);
    draft.flows.push(Flow {
        flow: package("@acme/extra"),
        need: Need::Optional,
    });
    let name = package("@acme/extra");
    assert_eq!(
        edit(&base, &draft, None, "extra"),
        Err(Blocked::NoSelection { name: name.clone() })
    );
    let elsewhere = selection(
        6,
        vec![installed("@acme/flow-c", PackageKind::Flow, "3.0.0")],
    );
    assert_eq!(
        edit(&base, &draft, Some(&elsewhere), "extra"),
        Err(Blocked::NotInstalled { name })
    );
}

#[test]
fn an_unchanged_unpinned_flow_stays_unpinned() {
    let base = pinned_base();
    let write = edit(&base, &EditDraft::of(&base), None, "same").unwrap();
    assert!(pins(&write)["packages"].get("@acme/flow-b").is_none());
    assert_eq!(pins(&write), serde_json::to_value(&base.requires).unwrap());
}

/// A made-up kept version whose only package reference is a flow saved
/// without a pin.
fn unpinned_flow_base() -> LoadedBase {
    LoadedBase {
        slug: slug("relay"),
        digest: digest(&"2".repeat(64)),
        version: 1,
        content: Content {
            body: decoded(json!({
                "capabilities": [],
                "flows": [{"flow": "@acme/flow-b", "need": "optional"}],
                "options": [],
                "prompt": "prompt.md",
                "skills": [],
            })),
            prompt: "Relay requests.\n".into(),
            requires: decoded(json!({"packages": {}})),
            summary: "Relays.".into(),
            title: "Relay".into(),
        },
    }
}

#[test]
fn changing_only_an_unpinned_flows_need_keeps_it_unpinned_without_a_selection() {
    // Every other pin stays as it was.
    let base = pinned_base();
    let mut draft = EditDraft::of(&base);
    draft.flows[1].need = Need::Mandatory;
    let write = edit(&base, &draft, None, "need").unwrap();
    assert_eq!(pins(&write), serde_json::to_value(&base.requires).unwrap());
    assert_eq!(write.selection_revision(), None);
    // The same pins are what a preview of the draft sends.
    let preview = edit_pins(&base, &draft.body(&base), None, None).unwrap();
    assert_eq!(preview.requires, base.requires);
    assert_eq!(preview.selection_revision, None);

    // With no other pin, the whole request, down to the empty map.
    let base = unpinned_flow_base();
    let mut draft = EditDraft::of(&base);
    draft.flows[0].need = Need::Recommended;
    let write = edit(&base, &draft, None, "need").unwrap();
    let params = json!({
        "body": {
            "capabilities": [],
            "flows": [{"flow": "@acme/flow-b", "need": "recommended"}],
            "options": [],
            "prompt": "prompt.md",
            "skills": [],
        },
        "digest": "2".repeat(64),
        "prompt": "Relay requests.\n",
        "request_key": "need",
        "requires": {"packages": {}},
        "summary": "Relays.",
        "title": "Relay",
    });
    assert_eq!(
        serde_json::to_string(&write.params()).unwrap(),
        serde_json::to_string(&params).unwrap()
    );
    let preview = edit_pins(&base, &draft.body(&base), None, None).unwrap();
    assert_eq!(
        serde_json::to_string(&preview.requires).unwrap(),
        r#"{"packages":{}}"#
    );

    // The service may no longer have the flow. Its refusal is kept as data
    // and the same draft builds the same request again: nothing is pinned or
    // chosen in the flow's place.
    let mut refusal = ErrorBody::new("persona_dependency_missing", "prose");
    refusal.detail = Some(json!({"package": "@acme/flow-b", "version": null}));
    assert_eq!(
        Refusal::from_module(&refusal),
        Refusal::DependencyMissing {
            package: "@acme/flow-b".into(),
            version: None,
        }
    );
    let again = edit(&base, &draft, None, "need-again").unwrap();
    assert_eq!(pins(&again), json!({"packages": {}}));
    assert_eq!(again.params()["body"], write.params()["body"]);
}

#[test]
fn a_new_flow_or_catalog_skill_takes_the_exact_selected_version() {
    let base = unpinned_flow_base();
    let installed = selection(
        11,
        vec![
            installed("@acme/flow-c", PackageKind::Flow, "3.0.0"),
            installed("@acme/skill-b", PackageKind::Skill, "1.1.0-rc.1+build.5"),
        ],
    );
    let mut draft = EditDraft::of(&base);
    draft.flows.push(Flow {
        flow: package("@acme/flow-c"),
        need: Need::Optional,
    });
    assert_eq!(
        edit(&base, &draft, None, "flow"),
        Err(Blocked::NoSelection {
            name: package("@acme/flow-c")
        })
    );
    let write = edit(&base, &draft, Some(&installed), "flow").unwrap();
    assert_eq!(pins(&write), json!({"packages": {"@acme/flow-c": "3.0.0"}}));

    draft.skills.push(Skill::new(
        SkillSource::Package(package("@acme/skill-b")),
        Want::Recommended(SkillDelivery::Search),
    ));
    let write = edit(&base, &draft, Some(&installed), "skill").unwrap();
    assert_eq!(
        pins(&write),
        json!({"packages": {"@acme/flow-c": "3.0.0", "@acme/skill-b": "1.1.0-rc.1+build.5"}})
    );
    assert_eq!(write.selection_revision(), Some(11));
}

#[test]
fn a_selection_that_isnt_one_exact_installed_version_builds_nothing() {
    let base = unpinned_flow_base();
    let mut draft = EditDraft::of(&base);
    draft.skills.push(Skill::new(
        SkillSource::Package(package("@acme/skill-b")),
        Want::Mandatory,
    ));
    let name = package("@acme/skill-b");
    let skill = |version: &str| installed("@acme/skill-b", PackageKind::Skill, version);
    let cases = [
        (vec![], Blocked::NotInstalled { name: name.clone() }),
        (
            vec![skill("1.1.0"), skill("1.1.0")],
            Blocked::Duplicate { name: name.clone() },
        ),
        (
            vec![skill("1.1.0"), skill("1.2.0")],
            Blocked::TwoVersions { name: name.clone() },
        ),
        (
            vec![installed("@acme/skill-b", PackageKind::Flow, "1.1.0")],
            Blocked::WrongKind { name: name.clone() },
        ),
        (
            vec![skill("^1.1.0")],
            Blocked::NotExact { name: name.clone() },
        ),
        (
            vec![skill(">=1.0.0")],
            Blocked::NotExact { name: name.clone() },
        ),
        (vec![skill("1.x")], Blocked::NotExact { name: name.clone() }),
        (vec![skill("1")], Blocked::NotExact { name: name.clone() }),
        (
            vec![skill("v1.1.0")],
            Blocked::NotExact { name: name.clone() },
        ),
    ];
    for (entries, blocked) in cases {
        let installed = selection(3, entries);
        assert_eq!(edit(&base, &draft, Some(&installed), "skill"), Err(blocked));
    }
}

#[test]
fn a_loaded_edit_missing_its_base_or_catalog_skill_pin_builds_nothing() {
    let installed = selection(
        1,
        vec![
            installed("@acme/persona-base", PackageKind::Persona, "1.3.0"),
            installed("@acme/skill-a", PackageKind::Skill, "2.0.0"),
        ],
    );
    for missing in ["@acme/persona-base", "@acme/skill-a"] {
        let mut base = pinned_base();
        base.content.requires.packages.0.remove(&package(missing));
        // Even the installed selection can't supply the pin it was saved
        // with.
        assert_eq!(
            edit(&base, &EditDraft::of(&base), Some(&installed), "same"),
            Err(Blocked::Unpinned {
                name: package(missing)
            })
        );
    }
}

#[test]
fn capabilities_github_skills_and_the_builtin_base_take_no_pin() {
    let base = successor_baseline();
    let mut draft = EditDraft::of(&base);
    draft
        .capabilities
        .push(Capability::new("acme:notes/v1", Want::Mandatory).unwrap());
    draft.skills.push(Skill::new(
        SkillSource::Github(GithubSkill::new("github:acme/tools#lint", COMMIT, CONTENT).unwrap()),
        Want::Mandatory,
    ));
    let write = edit(&base, &draft, None, "no-pins").unwrap();
    assert_eq!(pins(&write), json!({"packages": {}}));
    assert_eq!(write.params()["body"]["extends"], "base");
    assert_eq!(write.selection_revision(), None);
}

#[test]
fn when_every_pin_is_gone_the_edit_sends_an_empty_packages_map() {
    let mut base = pinned_base();
    base.content.body.extends = Some(Base::Builtin);
    base.content.requires = decoded(json!({"packages": {
        "@acme/flow-a": "1.0.0",
        "@acme/skill-a": "2.0.0",
    }}));
    let mut draft = EditDraft::of(&base);
    draft.skills.retain(|skill| skill.name() != "@acme/skill-a");
    draft.flows.clear();
    let write = edit(&base, &draft, None, "bare").unwrap();
    assert_eq!(
        serde_json::to_string(&pins(&write)).unwrap(),
        r#"{"packages":{}}"#
    );
}

#[test]
fn an_edit_never_sends_an_integer_version_or_a_range() {
    let base = loaded("read-edited");
    assert_eq!(base.version(), 2);
    let write = edit(&base, &EditDraft::of(&base), None, "same").unwrap();
    let params = write.params();
    assert!(params.get("version").is_none());
    assert!(params.get("extends").is_none());
    let text = String::from_utf8(write.body()).unwrap();
    assert!(!text.contains("\"version\""), "{text}");

    // A pin is one bare exact version: an integer, a range or a prefixed
    // version can't be read into one, so an edit can't send it back.
    for version in [
        json!(1),
        json!("^1.3.0"),
        json!(">=1.0.0"),
        json!("v1.3.0"),
        json!("1.3"),
    ] {
        assert!(
            serde_json::from_value::<Requires>(
                json!({"packages": {"@acme/persona-base": version}})
            )
            .is_err(),
            "{version}"
        );
    }
    let read = decoded::<Requires>(json!({"packages": {"@acme/persona-base": "1.3.0"}}));
    assert_eq!(
        serde_json::to_value(&read).unwrap(),
        json!({"packages": {"@acme/persona-base": "1.3.0"}})
    );
}

// --- Create ---------------------------------------------------------------

#[test]
fn a_create_never_sends_requires_even_with_skills_and_flows() {
    let mut draft = triage("Triage.\n");
    draft.skills.push(Skill::new(
        SkillSource::Package(package("@acme/skill-a")),
        Want::Mandatory,
    ));
    draft.flows.push(Flow {
        flow: package("@acme/flow-a"),
        need: Need::Optional,
    });
    let write = create(draft, None, "with-deps");
    let params = write.params();
    assert!(params.get("requires").is_none());
    assert_eq!(
        params,
        json!({
            "capabilities": [],
            "flows": [{"flow": "@acme/flow-a", "need": "optional"}],
            "options": [],
            "prompt": "Triage.\n",
            "request_key": "with-deps",
            "skills": [{"need": "mandatory", "skill": "@acme/skill-a"}],
            "slug": "triage",
            "summary": "Triage requests.",
            "title": "Triage",
        })
    );
    assert_eq!(write.selection_revision(), None);
}

#[test]
fn a_create_builds_on_nothing_the_builtin_base_or_a_catalog_base_by_name() {
    let expected = |extends: Option<&str>| {
        let mut params = json!({
            "capabilities": [],
            "flows": [],
            "options": [],
            "prompt": "Triage.\n",
            "request_key": "new",
            "skills": [],
            "slug": "triage",
            "summary": "Triage requests.",
            "title": "Triage",
        });
        if let Some(extends) = extends {
            params["extends"] = json!(extends);
        }
        params.sort_all_objects();
        serde_json::to_string(&params).unwrap()
    };
    let sent = |write: &Write| serde_json::to_string(&write.params()).unwrap();

    let write = create(triage("Triage.\n"), None, "new");
    assert_eq!(sent(&write), expected(None));

    let mut draft = triage("Triage.\n");
    draft.extends = Some(Base::Builtin);
    let write = create(draft, None, "new");
    assert_eq!(sent(&write), expected(Some("base")));
    assert_eq!(write.selection_revision(), None);

    // A Catalog base goes out by name with no version and no pins, but only
    // when the selection has it installed at one exact version.
    let mut draft = triage("Triage.\n");
    draft.extends = Some(Base::Catalog(package("@acme/persona-base")));
    let name = package("@acme/persona-base");
    assert_eq!(
        Create::new(draft.clone(), None, key("new")),
        Err(Blocked::NoSelection { name: name.clone() })
    );
    for (entries, blocked) in [
        (vec![], Blocked::NotInstalled { name: name.clone() }),
        (
            vec![installed(
                "@acme/persona-base",
                PackageKind::Persona,
                "^1.3.0",
            )],
            Blocked::NotExact { name: name.clone() },
        ),
        (
            vec![installed("@acme/persona-base", PackageKind::Skill, "1.3.0")],
            Blocked::WrongKind { name: name.clone() },
        ),
    ] {
        assert_eq!(
            Create::new(draft.clone(), Some(&selection(1, entries)), key("new")),
            Err(blocked)
        );
    }
    let installed = selection(
        8,
        vec![installed(
            "@acme/persona-base",
            PackageKind::Persona,
            "1.3.0",
        )],
    );
    let write = create(draft, Some(&installed), "new");
    assert_eq!(sent(&write), expected(Some("@acme/persona-base")));
    assert!(!sent(&write).contains("1.3.0"));
    assert_eq!(write.selection_revision(), Some(8));
}

#[test]
fn a_private_persona_or_a_versioned_name_is_never_a_base() {
    for base in [
        "local:persona-triage",
        "local:persona-triage@d7346c5f239ccb41a668d808e777285b96d76d97b10d6c63b09537c2e71c7b0b",
        "triage",
        "@acme/persona-base@1.3.0",
        "Base",
        "",
    ] {
        assert_eq!(Base::parse(base), None, "{base}");
        assert!(
            serde_json::from_value::<Base>(json!(base)).is_err(),
            "{base}"
        );
    }
    assert_eq!(Base::parse("base"), Some(Base::Builtin));
}

#[test]
fn a_draft_slug_is_one_to_114_bytes_of_hyphen_joined_lowercase_words() {
    let longest = "a".repeat(114);
    let write = create(
        FlatDraft {
            slug: slug(&longest),
            ..triage("Triage.\n")
        },
        None,
        "long",
    );
    assert_eq!(write.params()["slug"], longest);
    for wrong in [
        String::new(),
        "a".repeat(115),
        "-desk".into(),
        "desk-".into(),
        "de--sk".into(),
        "Desk".into(),
        "de_sk".into(),
        "dësk".into(),
        "local:persona-desk".into(),
    ] {
        assert_eq!(Slug::parse(&wrong), None, "{wrong}");
    }
}

#[test]
fn a_request_key_is_the_callers_and_never_empty() {
    assert_eq!(RequestKey::new(""), None);
    assert_eq!(RequestKey::new("first").unwrap().as_str(), "first");
}

// --- Fork and delete ------------------------------------------------------

#[test]
fn a_catalog_fork_needs_exactly_the_chosen_installed_version() {
    let name = package("@fixture/persona-first");
    let fork = |entries: Vec<Installed>| {
        Fork::catalog(
            slug("fork-child"),
            name.clone(),
            exact("1.0.0"),
            &selection(1, entries),
            None,
            key("fork-child"),
        )
    };
    let persona =
        |version: &str| installed("@fixture/persona-first", PackageKind::Persona, version);
    assert_eq!(
        fork(vec![persona("1.1.0")]),
        Err(Blocked::OtherVersion { name: name.clone() })
    );
    assert_eq!(
        fork(vec![]),
        Err(Blocked::NotInstalled { name: name.clone() })
    );
    assert_eq!(
        fork(vec![persona("1.0.0"), persona("1.1.0")]),
        Err(Blocked::TwoVersions { name: name.clone() })
    );
    assert_eq!(
        fork(vec![installed(
            "@fixture/persona-first",
            PackageKind::Skill,
            "1.0.0"
        )]),
        Err(Blocked::WrongKind { name: name.clone() })
    );
    let made = fork(vec![persona("1.0.0")]).unwrap();
    assert_eq!(
        made.source(),
        &ForkSource::Catalog {
            name,
            version: exact("1.0.0")
        }
    );
    assert_eq!(Write::Fork(made).selection_revision(), Some(1));
}

#[test]
fn a_delete_names_only_its_digest_and_key() {
    let write = built("save-ops", "delete").unwrap();
    assert_eq!(write.op(), Op::CorePersonaDelete);
    assert_eq!(
        write.params(),
        json!({
            "digest": "d7346c5f239ccb41a668d808e777285b96d76d97b10d6c63b09537c2e71c7b0b",
            "request_key": "first",
        })
    );
    let body: Value = serde_json::from_slice(&write.body()).unwrap();
    assert_eq!(body["method"], "persona.delete");
    assert_eq!(body["params"], write.params());
}

/// A copy the person didn't change, but for its title, leaves the copying to
/// the service. One they changed sends all of its content, with the installed
/// version of what they added, and may leave its source's base.
#[test]
fn a_copy_sends_its_content_only_when_the_person_changed_it() {
    let read = pinned_base();
    let installed = InstalledSelection {
        revision: 7,
        installed: [
            ("@acme/persona-base", PackageKind::Persona, "1.3.0"),
            ("@acme/persona-other", PackageKind::Persona, "2.1.0"),
            ("@acme/flow-new", PackageKind::Flow, "3.0.0"),
        ]
        .map(|(name, kind, version)| Installed {
            name: PackageName::parse(name).unwrap(),
            kind,
            version: version.into(),
        })
        .to_vec(),
    };
    let copy = |title: Option<&str>, draft: &EditDraft| {
        Fork::private(
            slug("my-desk"),
            read.digest().clone(),
            title.map(str::to_owned),
            key("copy"),
        )
        .changed(&read, draft, Some(&installed))
        .map(|fork| Write::Fork(fork).params())
    };
    let from = json!({"digest": "1".repeat(64)});
    let same = EditDraft::of(&read);
    assert_eq!(
        copy(None, &same).unwrap(),
        json!({"from": from, "request_key": "copy", "slug": "my-desk"})
    );
    assert_eq!(
        copy(Some("My desk"), &same).unwrap(),
        json!({"from": from, "request_key": "copy", "slug": "my-desk", "title": "My desk"})
    );

    let mut changed = same;
    changed.extends = Some(Base::Catalog(
        PackageName::parse("@acme/persona-other").unwrap(),
    ));
    changed.flows.push(decoded(
        json!({"flow": "@acme/flow-new", "need": "optional"}),
    ));
    let params = copy(None, &changed).unwrap();
    let mut members: Vec<&str> = params
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    members.sort_unstable();
    assert_eq!(
        members,
        [
            "body",
            "from",
            "prompt",
            "request_key",
            "requires",
            "slug",
            "summary",
            "title"
        ]
    );
    assert_eq!(params["title"], json!(read.title()));
    assert_eq!(params["body"]["extends"], json!("@acme/persona-other"));
    let pins = &params["requires"]["packages"];
    assert_eq!(pins["@acme/persona-other"], json!("2.1.0"));
    assert_eq!(pins["@acme/flow-new"], json!("3.0.0"));
    assert_eq!(pins.get("@acme/persona-base"), None, "the base it left");
    assert_eq!(
        pins["@acme/extra"],
        json!("0.4.0"),
        "a pin nobody names stays"
    );

    // What isn't installed can't be pinned, so nothing is built.
    changed.flows.push(decoded(
        json!({"flow": "@acme/flow-missing", "need": "optional"}),
    ));
    assert!(matches!(
        copy(None, &changed),
        Err(Blocked::NotInstalled { .. })
    ));
}
