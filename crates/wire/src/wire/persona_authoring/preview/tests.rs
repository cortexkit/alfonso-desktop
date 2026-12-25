//! Made-up requests and replies, with fictional names, for the shapes the
//! recordings don't hold. The recorded cases themselves are replayed in
//! `replay_tests`, whose helpers these tests share.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use crate::wire::Op;

use super::super::private::{
    Blocked, EditDraft, FlatDraft, Installed, InstalledSelection, LoadedBase, PackageKind,
    read_reply,
};
use super::super::{
    Base, Capability, ExactVersion, Failure, Flow, Need, OptionDef, Refusal, Skill, SkillSource,
    Want,
};
use super::replay_tests::{
    ALPHA, PREVIEW, agent, built, context_keys_json, digest, flat_preview, package, persona,
    reply_of, slug, values, vocabulary_json,
};
use super::*;

// --- Made-up requests -------------------------------------------------------------

fn sorter() -> FlatDraft {
    FlatDraft {
        capabilities: vec![],
        extends: None,
        flows: vec![],
        options: vec![],
        prompt: "Sort by {{ options.tone }}.".into(),
        skills: vec![],
        slug: slug("sorter"),
        summary: "Sorts the mail.".into(),
        title: "Sorter".into(),
    }
}

fn desk_context() -> SampleContext {
    SampleContext::new(json!({"model": {"id": "desk-model"}, "tools": {"lookup": true}})).unwrap()
}

fn sample_source(target: Target) -> Source {
    Source::choose(Some(desk_context()), None, target).unwrap()
}

fn sorter_request(
    source: Source,
    option_values: Option<BTreeMap<String, String>>,
) -> PreviewRequest {
    PreviewRequest::new(flat_preview(sorter(), None), source, option_values)
}

fn members(params: &Value) -> BTreeSet<&str> {
    params
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect()
}

#[test]
fn a_source_is_exactly_one_of_a_sample_and_a_head() {
    let agent = || AgentId::new("desk-agent");
    for target in [Target::Head, Target::QuickSession] {
        assert_eq!(
            Source::choose(None, None, target),
            Err(SourceRejected::Neither)
        );
        assert_eq!(
            Source::choose(Some(desk_context()), agent(), target),
            Err(SourceRejected::Both)
        );
    }
    assert_eq!(
        Source::choose(None, agent(), Target::QuickSession),
        Err(SourceRejected::AgentForQuickSession)
    );
    assert_eq!(
        Source::choose(None, agent(), Target::Head),
        Ok(Source::Agent(AgentId::new("desk-agent").unwrap()))
    );
    assert!(AgentId::new("").is_none());
    for not_an_object in [json!(false), json!(null), json!([]), json!("tools")] {
        assert!(SampleContext::new(not_an_object).is_none());
    }
}

#[test]
fn only_a_quick_session_target_is_sent() {
    let head = sorter_request(sample_source(Target::Head), None).params();
    assert!(head.get("target").is_none());
    assert_eq!(
        head["context"],
        json!({"model": {"id": "desk-model"}, "tools": {"lookup": true}})
    );
    let quick = sorter_request(sample_source(Target::QuickSession), None).params();
    assert_eq!(quick["target"], json!("quick_session"));
    let named = sorter_request(agent("desk-agent"), None).params();
    assert_eq!(named["agent_id"], json!("desk-agent"));
    assert!(named.get("target").is_none());
    assert!(named.get("context").is_none());
}

#[test]
fn picked_option_values_are_sent_as_given() {
    let none = sorter_request(sample_source(Target::Head), None).params();
    assert!(none.get("option_values").is_none());
    // The draft declares no options; a base may, so ids aren't checked
    // against the draft's own. A value equal to a default is still sent.
    let picked = sorter_request(
        sample_source(Target::Head),
        values(&[("tone", "plain"), ("length", "short")]),
    )
    .params();
    assert_eq!(
        picked["option_values"],
        json!({"length": "short", "tone": "plain"})
    );
}

#[test]
fn a_flat_preview_sends_a_save_from_nothing_without_key_or_pins() {
    let params = sorter_request(sample_source(Target::Head), None).params();
    assert_eq!(
        members(&params),
        BTreeSet::from([
            "capabilities",
            "context",
            "flows",
            "options",
            "prompt",
            "skills",
            "slug",
            "summary",
            "title",
        ])
    );
    assert_eq!(params["prompt"], json!("Sort by {{ options.tone }}."));
}

#[test]
fn a_flat_preview_on_a_catalog_base_needs_it_installed() {
    let desk = package("@acme/persona-desk");
    let mut draft = sorter();
    draft.extends = Some(Base::Catalog(desk.clone()));
    assert_eq!(
        FlatPreview::new(draft.clone(), None),
        Err(Blocked::NoSelection { name: desk.clone() })
    );
    let as_skill = InstalledSelection {
        revision: 3,
        installed: vec![Installed {
            name: desk.clone(),
            kind: PackageKind::Skill,
            version: "1.0.0".into(),
        }],
    };
    assert_eq!(
        FlatPreview::new(draft.clone(), Some(&as_skill)),
        Err(Blocked::WrongKind { name: desk.clone() })
    );
    let ranged = InstalledSelection {
        revision: 3,
        installed: vec![persona("@acme/persona-desk", "^1.0.0")],
    };
    assert_eq!(
        FlatPreview::new(draft.clone(), Some(&ranged)),
        Err(Blocked::NotExact { name: desk.clone() })
    );
    let installed = InstalledSelection {
        revision: 4,
        installed: vec![persona("@acme/persona-desk", "1.2.0")],
    };
    let preview = PreviewDraft::Flat(FlatPreview::new(draft, Some(&installed)).unwrap());
    assert_eq!(preview.selection_revision(), Some(4));
    let params = PreviewRequest::new(preview, sample_source(Target::Head), None).params();
    // Named without a version, and with no pins: the service resolves it.
    assert_eq!(params["extends"], json!("@acme/persona-desk"));
    assert!(params.get("requires").is_none());

    let mut builtin = sorter();
    builtin.extends = Some(Base::Builtin);
    let preview = FlatPreview::new(builtin, None).unwrap();
    assert_eq!(PreviewDraft::Flat(preview).selection_revision(), None);
}

/// A fictional kept version to preview edits of: it builds on a Catalog
/// persona, declares a pinned skill, a pinned flow and a flow saved without
/// a pin, and keeps one pin no declaration accounts for.
fn sorter_kept() -> LoadedBase {
    sorter_read(kept_pins())
}

/// The fictional kept version of [`sorter_kept`] with other pins.
fn sorter_read(requires: Value) -> LoadedBase {
    let read = json!({"result": {
        "body": {
            "capabilities": [],
            "extends": "@acme/persona-desk",
            "flows": [
                {"flow": "@acme/flow-sort", "need": "optional"},
                {"flow": "@acme/flow-loose", "need": "recommended"},
            ],
            "options": [],
            "prompt": "prompt.md",
            "skills": [{"need": "mandatory", "skill": "@acme/skill-file"}],
        },
        "digest": ALPHA,
        "edited_from": null,
        "extends": "@acme/persona-desk",
        "latest": true,
        "name": "local:persona-sorter",
        "prompt": "Sort the mail.",
        "requires": requires,
        "summary": "Sorts the mail.",
        "title": "Sorter",
        "version": 2,
    }});
    read_reply(&digest(ALPHA), Ok(&serde_json::to_vec(&read).unwrap()))
        .unwrap()
        .into_base()
}

fn kept_pins() -> Value {
    json!({"packages": {
        "@acme/extra": "0.3.0",
        "@acme/flow-sort": "2.0.0",
        "@acme/persona-desk": "1.0.0",
        "@acme/skill-file": "1.1.0",
    }})
}

fn stored_request(stored: StoredPreview) -> Value {
    PreviewRequest::new(
        PreviewDraft::Stored(stored),
        sample_source(Target::Head),
        None,
    )
    .params()
}

#[test]
fn a_stored_preview_sends_only_the_members_replaced() {
    let digest_only = stored_request(StoredPreview::of(digest(ALPHA)));
    assert_eq!(members(&digest_only), BTreeSet::from(["context", "digest"]));
    assert_eq!(digest_only["digest"], json!(ALPHA));

    // Words unrelated to any package need no installed selection.
    let worded = stored_request(
        StoredPreview::of(digest(ALPHA))
            .with_prompt(String::new())
            .with_title("Mail sorter".into()),
    );
    assert_eq!(
        members(&worded),
        BTreeSet::from(["context", "digest", "prompt", "title"])
    );
    assert_eq!(worded["prompt"], json!(""));
    let summary = stored_request(StoredPreview::of(digest(ALPHA)).with_summary("Sorts.".into()));
    assert_eq!(
        members(&summary),
        BTreeSet::from(["context", "digest", "summary"])
    );
}

#[test]
fn a_stored_preview_of_an_edit_pins_as_the_save_would() {
    let kept = sorter_kept();
    let unchanged = StoredPreview::edit(&kept, &EditDraft::of(&kept), None).unwrap();
    let params = stored_request(unchanged);
    assert_eq!(
        members(&params),
        BTreeSet::from([
            "body", "context", "digest", "prompt", "requires", "summary", "title"
        ])
    );
    assert_eq!(params["requires"], kept_pins());
    assert_eq!(params["body"]["prompt"], json!("prompt.md"));
    assert_eq!(params["prompt"], json!("Sort the mail."));
    assert!(params.get("extends").is_none());

    // Only the need of the flow saved without a pin changes: it stays
    // unpinned and needs no selection, and every other pin is kept.
    let mut need_only = EditDraft::of(&kept);
    need_only.flows[1] = Flow {
        flow: package("@acme/flow-loose"),
        need: Need::Optional,
    };
    let preview = StoredPreview::edit(&kept, &need_only, None).unwrap();
    let params = stored_request(preview);
    assert_eq!(params["requires"], kept_pins());
    assert_eq!(params["body"]["flows"][1]["need"], json!("optional"));

    // A new Catalog skill takes the installed version, and only from the
    // caller's selection.
    let mut added = EditDraft::of(&kept);
    added.skills.push(Skill::new(
        SkillSource::Package(package("@acme/skill-stamp")),
        Want::Mandatory,
    ));
    assert_eq!(
        StoredPreview::edit(&kept, &added, None),
        Err(Blocked::NoSelection {
            name: package("@acme/skill-stamp")
        })
    );
    let installed = InstalledSelection {
        revision: 9,
        installed: vec![Installed {
            name: package("@acme/skill-stamp"),
            kind: PackageKind::Skill,
            version: "3.0.0".into(),
        }],
    };
    let preview = StoredPreview::edit(&kept, &added, Some(&installed)).unwrap();
    let draft = PreviewDraft::Stored(preview.clone());
    assert_eq!(draft.selection_revision(), Some(9));
    let params = stored_request(preview);
    let mut pins = kept_pins();
    pins["packages"]["@acme/skill-stamp"] = json!("3.0.0");
    pins.sort_all_objects();
    assert_eq!(params["requires"], pins);

    // An edit never moves the persona to another base.
    let mut rebased = EditDraft::of(&kept);
    rebased.extends = Some(Base::Builtin);
    assert_eq!(
        StoredPreview::edit(&kept, &rebased, None),
        Err(Blocked::BaseChanged)
    );
}

fn sent(members: &[&str]) -> Overrides {
    let mut sent = Overrides::default();
    for member in members {
        match *member {
            "body" => sent.body = true,
            "prompt" => sent.prompt = true,
            "requires" => sent.requires = true,
            "summary" => sent.summary = true,
            "title" => sent.title = true,
            _ => unreachable!("{member}"),
        }
    }
    sent
}

/// A draft of [`sorter_kept`] with every member changed that refers to no
/// package, and a new skill that does.
fn sorter_draft_with_skill(kept: &LoadedBase) -> EditDraft {
    let mut draft = EditDraft::of(kept);
    draft.prompt = "Sort the post.".into();
    draft.summary = "Sorts the post.".into();
    draft.title = "Post sorter".into();
    draft.skills.push(Skill::new(
        SkillSource::Package(package("@acme/skill-stamp")),
        Want::Mandatory,
    ));
    draft
}

fn stamp_installed(version: &str) -> InstalledSelection {
    InstalledSelection {
        revision: 11,
        installed: vec![Installed {
            name: package("@acme/skill-stamp"),
            kind: PackageKind::Skill,
            version: version.into(),
        }],
    }
}

#[test]
fn a_stored_preview_sends_exactly_the_members_chosen() {
    let kept = sorter_kept();
    let draft = sorter_draft_with_skill(&kept);
    let installed = stamp_installed("3.0.0");
    let subset = |members: &[&str]| {
        StoredPreview::subset(&kept, &draft, Some(&installed), sent(members)).map(stored_request)
    };
    assert_eq!(
        members(&subset(&[]).unwrap()),
        BTreeSet::from(["context", "digest"])
    );
    let words = subset(&["prompt", "title"]).unwrap();
    assert_eq!(
        members(&words),
        BTreeSet::from(["context", "digest", "prompt", "title"])
    );
    assert_eq!(words["prompt"], json!("Sort the post."));
    assert_eq!(words["title"], json!("Post sorter"));
    let summary = subset(&["summary"]).unwrap();
    assert_eq!(summary["summary"], json!("Sorts the post."));
    // All five is the edit's own preview.
    assert_eq!(
        StoredPreview::subset(
            &kept,
            &draft,
            Some(&installed),
            sent(&["body", "prompt", "requires", "summary", "title"]),
        ),
        Ok(StoredPreview::edit(&kept, &draft, Some(&installed)).unwrap())
    );
}

/// A preview of an edit that took the newer version of its base shows that
/// version, as the save would send it.
#[test]
fn a_stored_preview_names_the_newer_base_an_edit_took() {
    let kept = sorter_kept();
    let mut taken = EditDraft::of(&kept);
    taken.base_version = Some(ExactVersion::parse("2.0.0").unwrap());
    let mut pins = kept_pins();
    pins["packages"]["@acme/persona-desk"] = json!("2.0.0");
    let whole = StoredPreview::edit(&kept, &taken, None).unwrap();
    assert_eq!(stored_request(whole)["requires"], pins);
    let alone = StoredPreview::subset(&kept, &taken, None, sent(&["requires"])).unwrap();
    assert_eq!(stored_request(alone)["requires"], pins);
    assert_eq!(
        StoredPreview::subset(&kept, &taken, None, sent(&["body"])),
        Err(SubsetBlocked::PinsNotSent)
    );
}

#[test]
fn pins_sent_alone_are_the_kept_versions_own() {
    let kept = sorter_kept();
    // The draft adds a skill, but its body isn't sent: the pins are worked
    // out from the kept body, so they are the kept pins and need no
    // selection.
    let draft = sorter_draft_with_skill(&kept);
    let preview = StoredPreview::subset(&kept, &draft, None, sent(&["requires"])).unwrap();
    assert_eq!(
        PreviewDraft::Stored(preview.clone()).selection_revision(),
        None
    );
    let params = stored_request(preview);
    assert_eq!(
        members(&params),
        BTreeSet::from(["context", "digest", "requires"])
    );
    assert_eq!(params["requires"], kept_pins());
    // A base change in the unsent body is not checked either.
    let mut rebased = EditDraft::of(&kept);
    rebased.extends = Some(Base::Builtin);
    assert!(StoredPreview::subset(&kept, &rebased, None, sent(&["requires"])).is_ok());
    assert_eq!(
        StoredPreview::subset(&kept, &rebased, None, sent(&["body"])),
        Err(SubsetBlocked::Pins(Blocked::BaseChanged))
    );
}

#[test]
fn a_body_sent_alone_must_need_no_other_pins() {
    let kept = sorter_kept();

    // A need-only change to the flow saved without a pin and a new
    // capability change no pin.
    let mut neutral = EditDraft::of(&kept);
    neutral.flows[1] = Flow {
        flow: package("@acme/flow-loose"),
        need: Need::Optional,
    };
    neutral
        .capabilities
        .push(Capability::new("acme:lookup/v1", Want::Mandatory).unwrap());
    let params =
        stored_request(StoredPreview::subset(&kept, &neutral, None, sent(&["body"])).unwrap());
    assert_eq!(
        members(&params),
        BTreeSet::from(["body", "context", "digest"])
    );
    assert_eq!(params["body"]["flows"][1]["need"], json!("optional"));
    assert_eq!(
        params["body"]["capabilities"],
        json!([{"capability": "acme:lookup/v1", "need": "mandatory"}])
    );

    // A new skill needs a pin the kept version lacks: not without the
    // pins, and not without a selection either way.
    let added = sorter_draft_with_skill(&kept);
    let installed = stamp_installed("3.0.0");
    assert_eq!(
        StoredPreview::subset(&kept, &added, Some(&installed), sent(&["body"])),
        Err(SubsetBlocked::PinsNotSent)
    );
    assert_eq!(
        StoredPreview::subset(&kept, &added, None, sent(&["body", "requires"])),
        Err(SubsetBlocked::Pins(Blocked::NoSelection {
            name: package("@acme/skill-stamp")
        }))
    );
    let preview =
        StoredPreview::subset(&kept, &added, Some(&installed), sent(&["body", "requires"]))
            .unwrap();
    assert_eq!(
        PreviewDraft::Stored(preview.clone()).selection_revision(),
        Some(11)
    );
    let params = stored_request(preview);
    assert_eq!(
        members(&params),
        BTreeSet::from(["body", "context", "digest", "requires"])
    );
    let mut pins = kept_pins();
    pins["packages"]["@acme/skill-stamp"] = json!("3.0.0");
    pins.sort_all_objects();
    assert_eq!(params["requires"], pins);

    // Removing the skill drops its pin, which the kept pins still hold.
    let mut removed = EditDraft::of(&kept);
    removed.skills.clear();
    assert_eq!(
        StoredPreview::subset(&kept, &removed, None, sent(&["body"])),
        Err(SubsetBlocked::PinsNotSent)
    );
    let params = stored_request(
        StoredPreview::subset(&kept, &removed, None, sent(&["body", "requires"])).unwrap(),
    );
    let mut pins = kept_pins();
    pins["packages"]
        .as_object_mut()
        .unwrap()
        .remove("@acme/skill-file");
    assert_eq!(params["requires"], pins);
}

#[test]
fn a_body_sent_alone_meets_kept_extra_pins_exactly() {
    let kept = sorter_kept();
    let mut extra_flow = EditDraft::of(&kept);
    extra_flow.flows.push(Flow {
        flow: package("@acme/extra"),
        need: Need::Mandatory,
    });
    let installed = |version: &str| InstalledSelection {
        revision: 12,
        installed: vec![Installed {
            name: package("@acme/extra"),
            kind: PackageKind::Flow,
            version: version.into(),
        }],
    };
    // The kept extra pin is 0.3.0: the same installed version changes no
    // pin, another one conflicts with it.
    let same = StoredPreview::subset(
        &kept,
        &extra_flow,
        Some(&installed("0.3.0")),
        sent(&["body"]),
    )
    .unwrap();
    assert_eq!(
        PreviewDraft::Stored(same.clone()).selection_revision(),
        Some(12)
    );
    assert!(stored_request(same).get("requires").is_none());
    for members in [&["body"][..], &["body", "requires"]] {
        assert_eq!(
            StoredPreview::subset(&kept, &extra_flow, Some(&installed("0.4.0")), sent(members)),
            Err(SubsetBlocked::Pins(Blocked::PinConflict {
                name: package("@acme/extra")
            }))
        );
    }
}

#[test]
fn a_kept_version_missing_a_pin_previews_no_body_or_pins() {
    // The kept skill has no pin.
    let unpinned = sorter_read(json!({"packages": {
        "@acme/extra": "0.3.0",
        "@acme/flow-sort": "2.0.0",
        "@acme/persona-desk": "1.0.0",
    }}));
    let draft = EditDraft::of(&unpinned);
    let blocked = Err(SubsetBlocked::Pins(Blocked::Unpinned {
        name: package("@acme/skill-file"),
    }));
    for members in [
        &["body"][..],
        &["requires"],
        &["body", "requires", "prompt"],
    ] {
        assert_eq!(
            StoredPreview::subset(&unpinned, &draft, None, sent(members)),
            blocked,
            "{members:?}"
        );
    }
    // Words alone touch no package, so they still go out.
    let params = stored_request(
        StoredPreview::subset(&unpinned, &draft, None, sent(&["prompt", "summary"])).unwrap(),
    );
    assert_eq!(
        members(&params),
        BTreeSet::from(["context", "digest", "prompt", "summary"])
    );
}

// --- Made-up replies --------------------------------------------------------------

/// A fictional rendered reply to a sample preview for a head.
fn sorter_result() -> Value {
    json!({
        "context_keys": {
            "mcp": {},
            "tools": {"lookup": "boolean"},
        },
        "context_source": {"kind": "sample"},
        "errors": [],
        "instructions": "Sort by plain.",
        "referenced": ["tone"],
        "target": "head",
        "unreferenced": [],
        "vocabulary": {
            "entries": [
                {
                    "can_be_undefined": false,
                    "kinds": ["head", "quick_session"],
                    "nullable": false,
                    "pattern": "tools",
                    "type": "map",
                },
                {
                    "availability": "Quick sessions have no desk.",
                    "can_be_undefined": true,
                    "kinds": ["head"],
                    "nullable": true,
                    "pattern": "desk.name",
                    "type": "string",
                },
            ],
            "key_rules": {"option_id": "is_option_id"},
            "undefined_rule": "A missing tool reads as false.",
        },
    })
}

fn diagnosed_result() -> Value {
    let mut result = sorter_result();
    result["errors"] = json!([{
        "code": "persona_render_undefined",
        "column": null,
        "kind": "render",
        "line": null,
        "message": "undefined value",
    }]);
    result["instructions"] = Value::Null;
    result
}

fn body(result: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({"result": result})).unwrap()
}

fn read_sample(bytes: &[u8]) -> Result<Preview, Failure> {
    preview_reply(
        &sorter_request(sample_source(Target::Head), None),
        Ok(bytes),
    )
}

fn with(member: &str, value: Value) -> Vec<u8> {
    let mut result = sorter_result();
    result[member] = value;
    body(result)
}

fn without(mut result: Value, member: &str) -> Vec<u8> {
    result.as_object_mut().unwrap().remove(member);
    body(result)
}

#[test]
fn empty_instructions_are_instructions() {
    let preview = read_sample(&with("instructions", json!(""))).unwrap();
    assert_eq!(preview.instructions(), Some(""));
    assert!(preview.diagnostics().is_empty());
    let preview = read_sample(&body(sorter_result())).unwrap();
    assert_eq!(
        preview.outcome(),
        &Outcome::Rendered {
            instructions: "Sort by plain.".into(),
            referenced: vec!["tone".into()],
            unreferenced: vec![],
        }
    );
    assert_eq!(
        vocabulary_json(preview.vocabulary()),
        sorter_result()["vocabulary"]
    );
    assert_eq!(
        context_keys_json(preview.context_keys()),
        sorter_result()["context_keys"]
    );
}

#[test]
fn diagnostics_keep_null_apart_from_left_out() {
    let preview = read_sample(&body(diagnosed_result())).unwrap();
    assert_eq!(preview.instructions(), None);
    assert_eq!(preview.diagnostics()[0].line, None);
    assert!(matches!(
        preview.outcome(),
        Outcome::Diagnosed {
            referenced: Some(_),
            unreferenced: Some(_),
            ..
        }
    ));
    let mut unparsed = diagnosed_result();
    unparsed["referenced"] = Value::Null;
    unparsed["unreferenced"] = Value::Null;
    assert!(matches!(
        read_sample(&body(unparsed)).unwrap().outcome(),
        Outcome::Diagnosed {
            referenced: None,
            unreferenced: None,
            ..
        }
    ));
    for member in ["line", "column"] {
        let mut placeless = diagnosed_result();
        placeless["errors"][0]
            .as_object_mut()
            .unwrap()
            .remove(member);
        assert_eq!(
            read_sample(&body(placeless)),
            Err(Failure::Malformed),
            "{member}"
        );
    }
    for member in ["instructions", "referenced", "unreferenced", "errors"] {
        assert_eq!(
            read_sample(&without(diagnosed_result(), member)),
            Err(Failure::Malformed),
            "{member}"
        );
    }
}

#[test]
fn neither_instructions_nor_diagnostics_is_malformed() {
    let mut cases = vec![
        (
            "instructions left out",
            without(sorter_result(), "instructions"),
        ),
        (
            "null instructions, no errors",
            with("instructions", Value::Null),
        ),
        (
            "referenced null beside instructions",
            with("referenced", Value::Null),
        ),
        (
            "unreferenced null beside instructions",
            with("unreferenced", Value::Null),
        ),
        ("errors left out", without(sorter_result(), "errors")),
        ("errors null", with("errors", Value::Null)),
        ("instructions not text", with("instructions", json!(7))),
    ];
    let mut both = diagnosed_result();
    both["instructions"] = json!("Sort by plain.");
    cases.push(("instructions beside errors", body(both)));
    let mut empty_beside = diagnosed_result();
    empty_beside["instructions"] = json!("");
    cases.push(("empty instructions beside errors", body(empty_beside)));
    for member in [
        "context_keys",
        "context_source",
        "referenced",
        "target",
        "unreferenced",
        "vocabulary",
    ] {
        cases.push((member, without(sorter_result(), member)));
    }
    for (what, bytes) in cases {
        assert_eq!(read_sample(&bytes), Err(Failure::Malformed), "{what}");
    }
}

#[test]
fn a_reply_of_another_shape_is_malformed() {
    let raw = |text: &str| text.as_bytes().to_vec();
    let mut vocabulary_ref = sorter_result();
    vocabulary_ref["vocabulary"] = json!({"$ref": "#/vocabularies/head"});
    let mut extra_entry_member = sorter_result();
    extra_entry_member["vocabulary"]["entries"][0]["since"] = json!("later");
    let mut positional_entry = sorter_result();
    positional_entry["vocabulary"]["entries"][0] = json!([false, ["head"], false, "tools", "map"]);
    let mut null_availability = sorter_result();
    null_availability["vocabulary"]["entries"][1]["availability"] = Value::Null;
    let mut nested_key_not_text = sorter_result();
    nested_key_not_text["context_keys"]["tools"]["lookup"] = json!(true);
    let result_text = serde_json::to_string(&sorter_result()).unwrap();
    let repeated = result_text.replacen("\"errors\":[]", "\"errors\":[],\"errors\":[]", 1);
    assert_ne!(repeated, result_text);
    let repeated_key = result_text.replacen(
        "\"lookup\":\"boolean\"",
        "\"lookup\":\"boolean\",\"lookup\":\"map\"",
        1,
    );
    assert_ne!(repeated_key, result_text);
    let cases = [
        ("a vocabulary reference", body(vocabulary_ref)),
        (
            "an unknown vocabulary entry member",
            body(extra_entry_member),
        ),
        ("a positional vocabulary entry", body(positional_entry)),
        ("a null availability", body(null_availability)),
        (
            "a context key type that isn't text",
            body(nested_key_not_text),
        ),
        ("another target", with("target", json!("worker"))),
        (
            "an unknown source kind",
            with("context_source", json!({"kind": "live"})),
        ),
        (
            "a sample source naming an agent",
            with(
                "context_source",
                json!({"agent_id": "desk-agent", "kind": "sample"}),
            ),
        ),
        (
            "a positional result",
            raw(&format!("{{\"result\":[{result_text}]}}")),
        ),
        (
            "a bare reply",
            serde_json::to_vec(&sorter_result()).unwrap(),
        ),
        (
            "a refusal beside the result",
            raw(&format!(
                "{{\"code\":\"store_error\",\"result\":{result_text}}}"
            )),
        ),
        (
            "a sequence",
            raw(&format!("[{{\"result\":{result_text}}}]")),
        ),
        (
            "a repeated member",
            raw(&format!("{{\"result\":{repeated}}}")),
        ),
        (
            "a repeated context key",
            raw(&format!("{{\"result\":{repeated_key}}}")),
        ),
        ("not JSON", raw("{\"result\":")),
    ];
    for (what, bytes) in cases {
        assert_eq!(read_sample(&bytes), Err(Failure::Malformed), "{what}");
    }
}

#[test]
fn members_a_later_service_adds_are_passed_over() {
    let mut result = sorter_result();
    result["later"] = json!({"anything": 1});
    let with_more = read_sample(&body(result)).unwrap();
    assert_eq!(with_more, read_sample(&body(sorter_result())).unwrap());
}

#[test]
fn only_the_head_default_returns_an_editable_sample() {
    for target in [Target::Head, Target::QuickSession] {
        let request = sorter_request(Source::Default(target), None);
        let params = request.params();
        assert!(params.get("context").is_none());
        assert!(params.get("agent_id").is_none());
        match target {
            Target::Head => assert!(params.get("target").is_none()),
            Target::QuickSession => assert_eq!(params["target"], "quick_session"),
        }
        let mut result = sorter_result();
        result["target"] = json!(target.as_str());
        result["context_source"] = json!({"kind":"default"});
        let context = json!({"model":{"id":"example"}});
        result["context"] = context.clone();
        let bytes = body(result.clone());
        let answer = preview_reply(&request, Ok(&bytes)).unwrap();
        assert_eq!(answer.context_source(), &ContextSource::Default);
        match target {
            Target::Head => assert_eq!(
                answer.default_context(),
                SampleContext::new(context).as_ref()
            ),
            Target::QuickSession => assert!(answer.default_context().is_none()),
        }
        let explicit = sorter_request(sample_source(target), None);
        assert_eq!(
            preview_reply(&explicit, Ok(&bytes)),
            Err(Failure::Malformed)
        );
        assert_eq!(
            preview_reply(&request, Ok(&without(result.clone(), "context"))),
            Err(Failure::Malformed)
        );
        for invalid in [Value::Null, json!([]), json!({"options":{}})] {
            result["context"] = invalid;
            assert_eq!(
                preview_reply(&request, Ok(&body(result.clone()))),
                Err(Failure::Malformed)
            );
        }
    }
}

#[test]
fn an_explicit_source_never_seeds_the_editable_sample() {
    for source in [sample_source(Target::Head), agent("mira")] {
        let mut result = sorter_result();
        if matches!(source, Source::Agent(_)) {
            result["context_source"] = json!({"kind":"agent","agent_id":"mira"});
        }
        let request = sorter_request(source, None);
        let earlier = preview_reply(&request, Ok(&body(result.clone()))).unwrap();
        result["context"] = json!({"model":{"id":"other"}});
        let bytes = body(result);
        assert_eq!(preview_reply(&request, Ok(&bytes)).unwrap(), earlier);
        assert!(earlier.default_context().is_none());
        let default = sorter_request(Source::Default(Target::Head), None);
        assert_eq!(preview_reply(&default, Ok(&bytes)), Err(Failure::Malformed));
    }
}

#[test]
fn an_echo_of_another_target_or_source_is_malformed() {
    let quick_reply = with("target", json!("quick_session"));
    assert_eq!(read_sample(&quick_reply), Err(Failure::Malformed));
    let quick = sorter_request(sample_source(Target::QuickSession), None);
    assert!(preview_reply(&quick, Ok(&quick_reply)).is_ok());
    assert_eq!(
        preview_reply(&quick, Ok(&body(sorter_result()))),
        Err(Failure::Malformed)
    );

    let named = sorter_request(agent("desk-agent"), None);
    let agent_reply = |id: &str| with("context_source", json!({"agent_id": id, "kind": "agent"}));
    let read = preview_reply(&named, Ok(&agent_reply("desk-agent"))).unwrap();
    assert_eq!(
        read.context_source(),
        &ContextSource::Agent {
            agent_id: "desk-agent".into()
        }
    );
    assert_eq!(
        preview_reply(&named, Ok(&agent_reply("other-agent"))),
        Err(Failure::Malformed)
    );
    assert_eq!(
        preview_reply(&named, Ok(&body(sorter_result()))),
        Err(Failure::Malformed)
    );
    assert_eq!(
        read_sample(&agent_reply("desk-agent")),
        Err(Failure::Malformed)
    );
    assert_eq!(
        read_sample(&with("context_source", json!({"kind": "agent"}))),
        Err(Failure::Malformed)
    );
}

#[test]
fn refusals_and_lost_answers_are_neither_preview() {
    let request = sorter_request(sample_source(Target::Head), None);
    let mut options_field = ErrorBody::new("invalid_params", "prose");
    options_field.detail = Some(json!({"field": "body.options"}));
    assert_eq!(
        preview_reply(&request, Err(&CallError::Module(options_field))),
        Err(Failure::Refused(Refusal::InvalidField {
            field: "body.options".into()
        }))
    );
    let template = ErrorBody::new("persona_template_invalid", "prose");
    assert_eq!(
        preview_reply(&request, Err(&CallError::Module(template))),
        Err(Failure::Refused(Refusal::Malformed {
            code: "persona_template_invalid".into()
        }))
    );
    assert_eq!(
        preview_reply(&request, Err(&CallError::OutcomeUnknown("lost".into()))),
        Err(Failure::Unanswered { maybe_sent: true })
    );
}

// --- The compiled options a reply lists ----------------------------------------------

/// A fictional compiled option for the sorter's replies.
fn compiled(id: &str, declared_by: &str, default_from: &str, local: bool) -> Value {
    json!({
        "declared_by": declared_by,
        "default": "plain",
        "default_from": default_from,
        "id": id,
        "local": local,
        "title": format!("{id} title"),
        "values": [{"id": "warm", "title": "Warm"}, {"id": "plain", "title": "Plain"}],
    })
}

/// A base's option, an option whose default the sorter changes, and one
/// the sorter declares, in that compiled order.
fn sorter_options() -> Value {
    json!([
        compiled("reply", "@acme/persona-desk", "@acme/persona-desk", false),
        compiled("tone", "@acme/persona-desk", "local:persona-sorter", true),
        compiled(
            "length",
            "local:persona-sorter",
            "local:persona-sorter",
            true
        ),
    ])
}

fn option_ids(options: &CompiledOptions) -> Vec<&str> {
    options
        .entries()
        .iter()
        .map(|entry| entry.id.as_str())
        .collect()
}

#[test]
fn options_left_out_are_unknown_and_the_rest_is_kept() {
    let rendered = read_sample(&body(sorter_result())).unwrap();
    assert_eq!(rendered.options(), None);
    assert_eq!(rendered.instructions(), Some("Sort by plain."));
    let diagnosed = read_sample(&body(diagnosed_result())).unwrap();
    assert_eq!(diagnosed.options(), None);
    assert_eq!(diagnosed.diagnostics().len(), 1);

    // An empty list is known: the persona has no options.
    let none = read_sample(&with("options", json!([]))).unwrap();
    assert_eq!(none.options().map(CompiledOptions::entries), Some(&[][..]));
    assert_eq!(none.outcome(), rendered.outcome());

    // A list beside diagnostics is kept with them.
    let mut listed = diagnosed_result();
    listed["options"] = sorter_options();
    let listed = read_sample(&body(listed)).unwrap();
    assert_eq!(listed.diagnostics(), diagnosed.diagnostics());
    assert_eq!(
        option_ids(listed.options().unwrap()),
        ["reply", "tone", "length"]
    );
}

#[test]
fn listed_options_keep_compiled_order_origins_and_labels() {
    let preview = read_sample(&with("options", sorter_options())).unwrap();
    assert_eq!(preview.instructions(), Some("Sort by plain."));
    let options = preview.options().unwrap();
    assert_eq!(option_ids(options), ["reply", "tone", "length"]);
    let tone = options.get("tone").unwrap();
    assert_eq!(tone.title, "tone title");
    assert_eq!(
        tone.declared_by.as_ref().map(Origin::to_string).as_deref(),
        Some("@acme/persona-desk")
    );
    assert_eq!(
        tone.default_from.as_ref().map(Origin::to_string).as_deref(),
        Some("local:persona-sorter")
    );
    assert_eq!(tone.values[0].title, "Warm");
    // The sorter is the flat draft's layer, `local:persona-sorter`.
    assert_eq!(options.layer(), Some(&slug("sorter")));
}

#[test]
fn options_that_dont_hold_together_make_the_reply_malformed() {
    let mut contradicted = compiled("tone", "@acme/persona-desk", "@acme/persona-desk", true);
    contradicted["title"] = json!("Tone");
    let mut bad_default = compiled("tone", "@acme/persona-desk", "@acme/persona-desk", false);
    bad_default["default"] = json!("loud");
    let mut no_origin = compiled("tone", "@acme/persona-desk", "@acme/persona-desk", false);
    no_origin.as_object_mut().unwrap().remove("declared_by");
    let twice = compiled("tone", "@acme/persona-desk", "@acme/persona-desk", false);
    let mut empty_id = twice.clone();
    empty_id["id"] = json!("");
    let mut bare_base = twice.clone();
    bare_base["declared_by"] = json!("base");
    let mut blank_origin = twice.clone();
    blank_origin["default_from"] = json!(" ");
    let mut local_unknown = compiled("tone", "@acme/persona-desk", "local:persona-sorter", true);
    local_unknown["default_from"] = Value::Null;
    let mut declarer_unknown_default = compiled(
        "length",
        "local:persona-sorter",
        "local:persona-sorter",
        false,
    );
    declarer_unknown_default["default_from"] = Value::Null;
    let cases = [
        ("null", Value::Null),
        ("not a list", json!({"tone": twice.clone()})),
        ("an id given twice", json!([twice.clone(), twice])),
        ("an empty id", json!([empty_id])),
        ("an origin left out", json!([no_origin])),
        ("the built-in base's bare name", json!([bare_base])),
        ("a blank origin", json!([blank_origin])),
        ("a default that isn't a choice", json!([bad_default])),
        ("a local flag on a base's default", json!([contradicted])),
        ("a local flag on an unknown default", json!([local_unknown])),
        (
            "a local declarer with an unknown default",
            json!([declarer_unknown_default]),
        ),
        // The request's draft is the sorter, so no other private persona's
        // option can be local to it.
        (
            "options local to another persona",
            json!([compiled(
                "length",
                "local:persona-stamp",
                "local:persona-stamp",
                true
            )]),
        ),
    ];
    for (what, options) in cases {
        assert_eq!(
            read_sample(&with("options", options)),
            Err(Failure::Malformed),
            "{what}"
        );
    }
    let mut result = sorter_result();
    result["options"] = json!([]);
    let text = serde_json::to_string(&result).unwrap();
    let repeated = text.replacen("\"options\":[]", "\"options\":[],\"options\":[]", 1);
    assert_ne!(repeated, text);
    assert_eq!(
        read_sample(format!("{{\"result\":{repeated}}}").as_bytes()),
        Err(Failure::Malformed)
    );
}

#[test]
fn null_origins_keep_the_options_and_the_preview() {
    let mut undeclared = compiled("tone", "@acme/persona-desk", "local:persona-sorter", true);
    undeclared["declared_by"] = Value::Null;
    let mut unknown = compiled("reply", "@acme/persona-desk", "@acme/persona-desk", false);
    unknown["declared_by"] = Value::Null;
    unknown["default_from"] = Value::Null;
    let options = json!([undeclared, unknown]);

    let rendered = read_sample(&with("options", options.clone())).unwrap();
    assert_eq!(rendered.instructions(), Some("Sort by plain."));
    let listed = rendered.options().unwrap();
    assert_eq!(option_ids(listed), ["tone", "reply"]);
    let tone = listed.get("tone").unwrap();
    assert_eq!(
        (tone.title.as_str(), tone.default.as_str(), tone.local),
        ("tone title", "plain", true)
    );
    assert_eq!(tone.declared_by, None);
    assert_eq!(
        tone.default_from.as_ref().map(Origin::to_string).as_deref(),
        Some("local:persona-sorter")
    );
    assert_eq!(tone.values.len(), 2);

    let mut diagnosed = diagnosed_result();
    diagnosed["options"] = options;
    let diagnosed = read_sample(&body(diagnosed)).unwrap();
    assert_eq!(diagnosed.diagnostics().len(), 1);
    assert_eq!(diagnosed.options(), rendered.options());
}

#[test]
fn who_declared_an_option_is_read_from_the_origins_only() {
    // The draft declares `tone` itself, the instructions name it and a
    // member beside the list mentions it, yet the reply says a base
    // declares it and sets its default: it is the base's.
    let mut draft = sorter();
    draft.options = decoded_options(json!([{
        "default": "plain",
        "id": "tone",
        "title": "Tone",
        "values": [{"id": "warm", "title": "Warm"}, {"id": "plain", "title": "Plain"}],
    }]));
    let request = PreviewRequest::new(flat_preview(draft, None), sample_source(Target::Head), None);
    let mut result = sorter_result();
    result["instructions"] = json!("Sort by tone, which this persona declares.");
    result["message_tool_snapshot"] = json!({"tone": {"declared_by": "local:persona-sorter"}});
    result["options"] = json!([compiled(
        "tone",
        "@acme/persona-desk",
        "@acme/persona-desk",
        false
    )]);
    let preview = preview_reply(&request, Ok(&body(result))).unwrap();
    let options = preview.options().unwrap();
    assert_eq!(options.layer(), None);
    let tone = options.get("tone").unwrap();
    assert_eq!(
        tone.declared_by.as_ref().map(Origin::to_string).as_deref(),
        Some("@acme/persona-desk")
    );
}

fn decoded_options(options: Value) -> Vec<OptionDef> {
    serde_json::from_value(options).unwrap()
}

#[test]
fn a_stored_previews_options_name_their_own_persona() {
    // A stored preview names its kept version by digest only, so the reply
    // is read without knowing the name.
    let request = PreviewRequest::new(
        PreviewDraft::Stored(StoredPreview::of(digest(ALPHA))),
        sample_source(Target::Head),
        None,
    );
    let preview = preview_reply(&request, Ok(&with("options", sorter_options()))).unwrap();
    let options = preview.options().unwrap();
    assert_eq!(options.layer(), Some(&slug("sorter")));
}

#[test]
fn recorded_previews_leave_options_unknown() {
    // The published recordings predate the options list; every preview
    // they hold reads with its options unknown, never as an empty list.
    let recordings: Value = serde_json::from_str(PREVIEW).unwrap();
    let mut read = 0;
    for (name, case) in recordings["samples"].as_object().unwrap() {
        if case["request"]["method"] != json!(Op::CorePersonaPreview.name())
            || case["reply"].get("result").is_none()
        {
            continue;
        }
        assert!(case["reply"]["result"].get("options").is_none(), "{name}");
        let request = built(name).unwrap();
        let preview = preview_reply(&request, reply_of(name).as_deref()).unwrap();
        assert_eq!(preview.options(), None, "{name}");
        read += 1;
    }
    // Thirteen rendered previews and three with diagnostics.
    assert_eq!(read, 16);
}
