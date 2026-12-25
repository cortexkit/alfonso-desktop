//! Every `persona.preview` case of the persona-authoring-v1.1 recordings,
//! read by the production reader. The editor's own tests are written
//! against the v1.0 recordings, but Agent Coordination serves v1.1 live, so
//! the reader must also read every v1.1 reply: v1.1 adds each option's
//! origins (`declared_by`, `default_from`, `local`) and one case,
//! `inherited-default-override`. A case both versions record must read the
//! same way in both, apart from its options.

use serde_json::{Value, json};
use subc_client_rs::CallError;

use crate::wire::Op;

use super::super::private::{FlatDraft, InstalledSelection};
use super::super::{Base, Failure, OptionDef, Refusal};
use super::replay_tests::{ALPHA, built, digest, flat_preview, package, persona, values};
use super::*;

const TAGGED: &str = include_str!("../../../../../../fixtures/persona-authoring-v1.1/preview.json");

const WITH_CONTEXT: &str =
    include_str!("../../../../../../fixtures/persona-authoring-v1.3/preview.json");

#[test]
fn explicit_sources_are_identical_with_and_without_context() {
    let before: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/persona-authoring-v1.2/preview.json"
    ))
    .unwrap();
    let after: Value = serde_json::from_str(WITH_CONTEXT).unwrap();
    // Some recorded requests now name a different stored revision. Check the
    // effect of adding context in isolation on both versions of those replies.
    let mut without_context = after.clone();
    for row in without_context["samples"]
        .as_object_mut()
        .unwrap()
        .values_mut()
    {
        if let Some(result) = row["reply"]["result"].as_object_mut() {
            result.remove("context");
        }
    }
    let mut changed_revisions = Vec::new();
    let mut counts = [0; 3];
    for (name, case) in before["samples"].as_object().unwrap() {
        if case["request"]["method"] != "persona.preview" {
            continue;
        }
        let request = if name == NEW_CASE {
            new_case_request(&before)
        } else {
            built(name).unwrap_or_else(placeholder)
        };
        let old = preview_reply(&request, tagged_reply(&before, name).as_deref());
        let current = preview_reply(&request, tagged_reply(&after, name).as_deref());
        assert_eq!(
            current,
            preview_reply(&request, tagged_reply(&without_context, name).as_deref()),
            "{name}"
        );
        let newer = &after["samples"][name];
        if case["request"] == newer["request"] {
            assert_eq!(current, old, "{name}");
        } else {
            changed_revisions.push(name.as_str());
            let mut params = case["request"].clone();
            let digest = &newer["request"]["params"]["digest"];
            assert!(digest.is_string());
            params["params"]["digest"] = digest.clone();
            assert_eq!(params, newer["request"], "{name}");
            let mut with_context = before.clone();
            if let Some(context) = newer["reply"]["result"].get("context") {
                with_context["samples"][name]["reply"]["result"]["context"] = context.clone();
            }
            assert_eq!(
                old,
                preview_reply(&request, tagged_reply(&with_context, name).as_deref()),
                "{name}"
            );
        }
        if case["reply"].get("code").is_some() {
            assert!(matches!(current, Err(Failure::Refused(_))), "{name}");
            counts[0] += 1;
        } else {
            let result = &after["samples"][name]["reply"]["result"];
            assert!(result["context"].is_object() && result["context"].get("options").is_none());
            let preview = current.unwrap();
            match result["context_source"]["kind"].as_str().unwrap() {
                "sample" => {
                    assert_eq!(preview.context_source(), &ContextSource::Sample);
                    counts[1] += 1;
                }
                "agent" => {
                    assert!(matches!(
                        preview.context_source(),
                        ContextSource::Agent { .. }
                    ));
                    counts[2] += 1;
                }
                _ => panic!("{name}"),
            }
        }
    }
    assert_eq!(counts, [12, 15, 2]);
    changed_revisions.sort_unstable();
    assert_eq!(
        changed_revisions,
        [
            "identical-edits",
            "recompiled-edit",
            "stale-edit",
            "stored-closure",
            "unsupported-base"
        ]
    );
}

#[test]
fn default_for_each_target_is_the_sample_rendered_by_the_service() {
    let recordings: Value = serde_json::from_str(WITH_CONTEXT).unwrap();
    for (name, target) in [
        ("default-context", Target::Head),
        ("default-session", Target::QuickSession),
    ] {
        let case = &recordings["samples"][name];
        let draft = FlatDraft {
            capabilities: vec![],
            extends: None,
            flows: vec![],
            options: vec![],
            prompt: case["request"]["params"]["prompt"].as_str().unwrap().into(),
            skills: vec![],
            slug: super::replay_tests::slug("preview"),
            summary: "Triage requests.".into(),
            title: "Triage".into(),
        };
        let request = PreviewRequest::new(flat_preview(draft, None), Source::Default(target), None);
        assert_eq!(request.params(), case["request"]["params"], "{name}");
        let preview = preview_reply(&request, tagged_reply(&recordings, name).as_deref()).unwrap();
        assert_eq!(preview.context_source(), &ContextSource::Default);
        assert_eq!(preview.target(), target);
        let result = &case["reply"]["result"];
        assert_eq!(
            preview.instructions().unwrap(),
            result["instructions"].as_str().unwrap()
        );
        assert_eq!(result["context"]["model"]["id"], "claude-opus-5-5");
        match target {
            Target::Head => {
                let sample = preview.default_context().unwrap();
                assert_eq!(sample.members(), result["context"].as_object().unwrap());
                assert!(!sample.members().contains_key("options"));
            }
            Target::QuickSession => {
                assert_eq!(result["context"].as_object().unwrap().len(), 1);
                assert!(preview.default_context().is_none());
            }
        }
    }
}

/// The case only v1.1 records.
const NEW_CASE: &str = "inherited-default-override";

fn recordings() -> Value {
    serde_json::from_str(TAGGED).unwrap()
}

/// The recorded reply as the call hands it over, with its vocabulary
/// reference expanded from the recordings' `vocabularies` map, as the
/// v1.0 replay does: the service sends the vocabulary itself.
fn tagged_reply(recordings: &Value, name: &str) -> Result<Vec<u8>, CallError> {
    let mut reply = recordings["samples"][name]["reply"].clone();
    if reply.get("code").is_some() {
        return Err(CallError::Module(serde_json::from_value(reply).unwrap()));
    }
    let vocabulary = &mut reply["result"]["vocabulary"];
    let reference = vocabulary["$ref"].as_str().unwrap().to_owned();
    let key = reference.strip_prefix("#/vocabularies/").unwrap();
    *vocabulary = recordings["vocabularies"][key].clone();
    Ok(serde_json::to_vec(&reply).unwrap())
}

/// The request `inherited-default-override` records, built from typed
/// values: a flat draft on the catalog base that sets the default of the
/// base's `inherited` option, previewed for a head against the recorded
/// sample context.
fn new_case_request(recordings: &Value) -> PreviewRequest {
    let params = &recordings["samples"][NEW_CASE]["request"]["params"];
    let selection = InstalledSelection {
        revision: 1,
        installed: vec![persona("@cortexkit/persona-base", "1.0.0")],
    };
    let options: Vec<OptionDef> = serde_json::from_value(params["options"].clone()).unwrap();
    let draft = FlatDraft {
        capabilities: vec![],
        extends: Some(Base::Catalog(package("@cortexkit/persona-base"))),
        flows: vec![],
        options,
        prompt: params["prompt"].as_str().unwrap().into(),
        skills: vec![],
        slug: super::replay_tests::slug("preview"),
        summary: "Triage requests.".into(),
        title: "Triage".into(),
    };
    let context = SampleContext::new(params["context"].clone()).unwrap();
    PreviewRequest::new(
        flat_preview(draft, Some(&selection)),
        Source::choose(Some(context), None, Target::Head).unwrap(),
        values(&[("reply_style", "end_of_turn")]),
    )
}

/// A fictional request for the refusals no typed request can express. A
/// refusal is read the same whatever was asked.
fn placeholder() -> PreviewRequest {
    let context = SampleContext::new(json!({"tools": {}})).unwrap();
    PreviewRequest::new(
        PreviewDraft::Stored(StoredPreview::of(digest(ALPHA))),
        Source::choose(Some(context), None, Target::Head).unwrap(),
        None,
    )
}

#[test]
fn every_tagged_preview_reply_is_read() {
    let recordings = recordings();
    let samples = recordings["samples"].as_object().unwrap();
    let mut read_cases = 0;
    for (name, case) in samples {
        if case["request"]["method"] != json!(Op::CorePersonaPreview.name()) {
            continue;
        }
        let request = if name == NEW_CASE {
            new_case_request(&recordings)
        } else {
            built(name).unwrap_or_else(placeholder)
        };
        let read = preview_reply(&request, tagged_reply(&recordings, name).as_deref());
        if case["reply"].get("code").is_some() {
            match &read {
                Err(Failure::Refused(refusal)) => {
                    assert!(
                        !matches!(refusal, Refusal::Malformed { .. }),
                        "{name}: {refusal:?}"
                    );
                }
                other => panic!("{name} is a refusal, read as {other:?}"),
            }
        } else {
            let preview = read
                .as_ref()
                .unwrap_or_else(|failure| panic!("{name}: {failure:?}"));
            let recorded = case["reply"]["result"]["options"].as_array();
            assert_eq!(
                preview.options().map(|options| options.entries().len()),
                recorded.map(Vec::len),
                "{name}: every recorded option is read"
            );
        }
        if name != NEW_CASE {
            // The same case read from the v1.0 recordings: the same refusal,
            // or a preview of the same kind (instructions or diagnostics).
            // The rendered text itself may differ, since v1.1 re-recorded
            // some cases against other kept versions.
            let older = preview_reply(&request, super::replay_tests::reply_of(name).as_deref());
            match (&read, &older) {
                (Ok(tagged), Ok(older)) => {
                    assert_eq!(
                        std::mem::discriminant(tagged.outcome()),
                        std::mem::discriminant(older.outcome()),
                        "{name}"
                    );
                    assert_eq!(tagged.target(), older.target(), "{name}");
                    assert_eq!(tagged.context_source(), older.context_source(), "{name}");
                }
                _ => assert_eq!(read, older, "{name}"),
            }
        }
        read_cases += 1;
    }
    // Twenty-nine previews: the twenty-eight both versions record, and the
    // new one.
    assert_eq!(read_cases, 29);
}
