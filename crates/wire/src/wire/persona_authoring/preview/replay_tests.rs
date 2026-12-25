//! Every recorded `persona.preview` case, each one on its own: its request
//! rebuilt from typed values and compared with the recorded params, and its
//! reply read by the production reader, refusals included. The two saves
//! the recordings make to set up a kept version are replayed as saves with
//! the private persona replies.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};
use subc_client_rs::CallError;

use crate::wire::Op;

use super::super::private::{
    EditDraft, FlatDraft, Installed, InstalledSelection, LoadedBase, PackageKind, read_reply,
};
use super::super::{
    Base, Body, Diagnostic, Digest, Failure, OptionDef, PackageName, Refusal, Slug,
};
use super::*;

/// The recordings file, by the label the expected cases are keyed with.
const PREVIEW_FILE: &str = "preview";
pub(super) const PREVIEW: &str =
    include_str!("../../../../../../fixtures/persona-authoring-v1/preview.json");

/// The cases of the recordings file that are saves, not previews. The
/// private persona replies' replay lists and checks them.
const SETUP_SAVES: [&str; 2] = ["setup-old-closure", "setup-successor"];

/// The kept version the recordings preview by digest: the one the
/// `setup-old-closure` save made.
const OLD_CLOSURE: &str = "a67135092f17aa7dc2cb240e02f96d29853cd69aa33c5aa5f31fcfde1d7860d1";

/// A fictional digest for the made-up replies.
pub(super) const ALPHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

/// What each recorded preview is expected to read as.
#[derive(Debug)]
enum Expect {
    /// A preview with instructions.
    Rendered,
    /// A preview with diagnostics.
    Diagnosed,
    /// A refusal, read as this.
    Refused(Refusal),
}

/// Every `persona.preview` case of the recordings, by file and case name,
/// and what it is expected to read as. A recording added, renamed or
/// dropped shows up in [`every_recorded_case_is_listed_with_its_method`]
/// instead of going untested.
fn expected() -> BTreeMap<(&'static str, &'static str), Expect> {
    let unclassified = |message: &str| {
        Expect::Refused(Refusal::InvalidUnclassified {
            message: message.into(),
        })
    };
    let cases = [
        ("agent-before-draft", Expect::Refused(Refusal::AgentNotHead)),
        ("already-taken-slug", Expect::Rendered),
        (
            "chain-too-deep",
            Expect::Refused(Refusal::ChainTooDeep { depth: 4 }),
        ),
        (
            "context-before-template",
            unclassified("context is missing `model`"),
        ),
        ("default-option", Expect::Rendered),
        (
            "dependency-before-option",
            Expect::Refused(Refusal::DependencyMissing {
                package: "@cortexkit/persona-base".into(),
                version: None,
            }),
        ),
        ("head-target", Expect::Rendered),
        ("identical-edits", Expect::Rendered),
        (
            "incorrect-tool-type",
            unclassified("`tools` must be an object"),
        ),
        ("inherited-option", Expect::Rendered),
        (
            "message-tool-option",
            Expect::Refused(Refusal::MessageToolOption),
        ),
        (
            "missing-digest",
            Expect::Refused(Refusal::PrivateMissing {
                digest: "absent".into(),
            }),
        ),
        ("named-agent", Expect::Rendered),
        ("named-agent-model-changed", Expect::Rendered),
        (
            "option-before-context",
            unclassified("Option `length` has no value with that name."),
        ),
        (
            "option-changed",
            Expect::Refused(Refusal::OptionChanged {
                option: "inherited".into(),
            }),
        ),
        (
            "quick-with-agent",
            unclassified("Send either a sample context or a head's agent_id."),
        ),
        ("recompiled-edit", Expect::Rendered),
        ("reference-errors", Expect::Diagnosed),
        ("render-error", Expect::Diagnosed),
        ("sample-context", Expect::Rendered),
        ("selected-option", Expect::Rendered),
        ("session-target", Expect::Rendered),
        ("stale-edit", Expect::Rendered),
        ("stored-closure", Expect::Rendered),
        ("syntax-error", Expect::Diagnosed),
        (
            "unauthorized-agent-context",
            Expect::Refused(Refusal::CallerNotAdmitted),
        ),
        (
            "unsupported-base",
            Expect::Refused(Refusal::BaseUnsupported {
                package: "local:persona-old-closure".into(),
            }),
        ),
    ];
    cases
        .into_iter()
        .map(|(name, expect)| ((PREVIEW_FILE, name), expect))
        .collect()
}

/// The recorded cases no typed request can express, each for its reason:
/// an agent id and a digest that isn't one, a context that isn't an
/// object, a Fonso named for a quick session, and a body with a member
/// this editor can't represent. Their replies are still read.
const UNBUILDABLE: [&str; 6] = [
    "agent-before-draft",
    "dependency-before-option",
    "missing-digest",
    "option-before-context",
    "quick-with-agent",
    "unsupported-base",
];

fn recordings() -> Value {
    serde_json::from_str(PREVIEW).unwrap()
}

fn case(name: &str) -> Value {
    recordings()["samples"][name].clone()
}

fn params(name: &str) -> Value {
    case(name)["request"]["params"].clone()
}

fn text(name: &str, member: &str) -> String {
    params(name)[member].as_str().unwrap().to_owned()
}

pub(super) fn slug(slug: &str) -> Slug {
    Slug::parse(slug).unwrap()
}

pub(super) fn digest(digest: &str) -> Digest {
    Digest::parse(digest).unwrap()
}

pub(super) fn package(name: &str) -> PackageName {
    PackageName::parse(name).unwrap()
}

fn decoded<T: serde::de::DeserializeOwned>(value: Value) -> T {
    serde_json::from_value(value).unwrap()
}

pub(super) fn persona(name: &str, version: &str) -> Installed {
    Installed {
        name: package(name),
        kind: PackageKind::Persona,
        version: version.into(),
    }
}

/// The recorded case's sample context. It is data the person sets up, so
/// it is taken as recorded; which members go out is what the tests check.
fn sample(name: &str, target: Target) -> Source {
    let context = SampleContext::new(params(name)["context"].clone()).unwrap();
    Source::choose(Some(context), None, target).unwrap()
}

pub(super) fn agent(id: &str) -> Source {
    Source::choose(None, Some(AgentId::new(id).unwrap()), Target::Head).unwrap()
}

/// The recordings' flat draft: no declarations, the `preview` slug unless
/// the case says otherwise, and the case's prompt.
fn flat(name: &str) -> FlatDraft {
    FlatDraft {
        capabilities: vec![],
        extends: None,
        flows: vec![],
        options: vec![],
        prompt: text(name, "prompt"),
        skills: vec![],
        slug: slug("preview"),
        summary: "Triage requests.".into(),
        title: "Triage".into(),
    }
}

pub(super) fn flat_preview(
    draft: FlatDraft,
    selection: Option<&InstalledSelection>,
) -> PreviewDraft {
    PreviewDraft::Flat(FlatPreview::new(draft, selection).unwrap())
}

/// The two options the option cases declare.
fn length_and_unused() -> Vec<OptionDef> {
    decoded(json!([
        {
            "default": "short",
            "id": "length",
            "title": "Length",
            "values": [{"id": "short", "title": "Short"}, {"id": "detailed", "title": "Detailed"}],
        },
        {
            "default": "on",
            "id": "unused",
            "title": "Unused",
            "values": [{"id": "on", "title": "On"}, {"id": "off", "title": "Off"}],
        },
    ]))
}

pub(super) fn values(pairs: &[(&str, &str)]) -> Option<BTreeMap<String, String>> {
    Some(
        pairs
            .iter()
            .map(|(id, value)| ((*id).to_owned(), (*value).to_owned()))
            .collect(),
    )
}

/// The kept version `setup-old-closure` saved, as a `persona.read` of it
/// would give it. No read of it is recorded, so this read is made up from
/// what that save sent, and stands only as the version the identical edit
/// is drafted against.
fn old_closure_baseline() -> LoadedBase {
    let read = json!({"result": {
        "body": {
            "capabilities": [],
            "extends": "base",
            "flows": [],
            "options": [],
            "prompt": "prompt.md",
            "skills": [],
        },
        "digest": OLD_CLOSURE,
        "edited_from": null,
        "extends": "base",
        "latest": true,
        "name": "local:persona-old-closure",
        "prompt": "Local prompt.",
        "requires": {"packages": {}},
        "summary": "Triage requests.",
        "title": "Triage",
        "version": 1,
    }});
    read_reply(
        &digest(OLD_CLOSURE),
        Ok(&serde_json::to_vec(&read).unwrap()),
    )
    .unwrap()
    .into_base()
}

/// The request each recorded preview is, built from typed values
/// independently of the recording, or `None` for one of [`UNBUILDABLE`].
pub(super) fn built(name: &str) -> Option<PreviewRequest> {
    let base_installed = InstalledSelection {
        revision: 1,
        installed: vec![
            persona("@cortexkit/persona-base", "1.0.0"),
            persona("@fixture/persona-third", "1.0.0"),
        ],
    };
    let reply_style = || values(&[("reply_style", "end_of_turn")]);
    let based = |catalog: &str| {
        let mut draft = flat(name);
        draft.extends = Some(Base::Catalog(package(catalog)));
        draft
    };
    let stored = || StoredPreview::of(digest(OLD_CLOSURE));
    let head = || sample(name, Target::Head);
    let (draft, source, option_values) = match name {
        "already-taken-slug" => {
            let mut draft = flat(name);
            draft.slug = slug("old-closure");
            (flat_preview(draft, None), head(), None)
        }
        "context-before-template"
        | "head-target"
        | "incorrect-tool-type"
        | "reference-errors"
        | "render-error"
        | "sample-context"
        | "syntax-error" => (flat_preview(flat(name), None), head(), None),
        "session-target" => (
            flat_preview(flat(name), None),
            sample(name, Target::QuickSession),
            None,
        ),
        "named-agent" | "named-agent-model-changed" | "unauthorized-agent-context" => {
            (flat_preview(flat(name), None), agent("preview-agent"), None)
        }
        "chain-too-deep" => (
            flat_preview(based("@fixture/persona-third"), Some(&base_installed)),
            head(),
            reply_style(),
        ),
        "inherited-option" => (
            flat_preview(based("@cortexkit/persona-base"), Some(&base_installed)),
            head(),
            reply_style(),
        ),
        "option-changed" => {
            let mut draft = based("@cortexkit/persona-base");
            draft.options = decoded(json!([{
                "default": "on",
                "id": "inherited",
                "title": "Changed",
                "values": [{"id": "on", "title": "On"}, {"id": "off", "title": "Off"}],
            }]));
            (
                flat_preview(draft, Some(&base_installed)),
                head(),
                reply_style(),
            )
        }
        "default-option" | "selected-option" => {
            let mut draft = flat(name);
            draft.options = length_and_unused();
            let picked = (name == "selected-option").then(|| values(&[("length", "detailed")]));
            (flat_preview(draft, None), head(), picked.flatten())
        }
        "message-tool-option" => {
            let mut draft = flat(name);
            draft.options = decoded(json!([{
                "default": "say",
                "id": "reply",
                "title": "Reply",
                "values": [{"id": "say", "message_tool": "say", "title": "Say"}],
            }]));
            (flat_preview(draft, None), head(), None)
        }
        "stored-closure" => (PreviewDraft::Stored(stored()), head(), None),
        "recompiled-edit" | "stale-edit" => (
            PreviewDraft::Stored(stored().with_prompt(text(name, "prompt"))),
            head(),
            None,
        ),
        "identical-edits" => {
            let base = old_closure_baseline();
            let edit = StoredPreview::edit(&base, &EditDraft::of(&base), None).unwrap();
            (PreviewDraft::Stored(edit), head(), None)
        }
        _ => return None,
    };
    Some(PreviewRequest::new(draft, source, option_values))
}

/// A fictional request for reading the replies of cases no typed request
/// can express. Only a refusal is read against it, and a refusal is read
/// the same whatever was asked.
fn placeholder() -> PreviewRequest {
    let context = SampleContext::new(json!({"tools": {}})).unwrap();
    PreviewRequest::new(
        PreviewDraft::Stored(StoredPreview::of(digest(ALPHA))),
        Source::choose(Some(context), None, Target::Head).unwrap(),
        None,
    )
}

/// The recorded reply as the call hands it over, with a vocabulary
/// reference expanded into the vocabulary the recordings' README says it
/// stands for. Only tests expand one; the service sends the vocabulary
/// itself.
pub(super) fn reply_of(name: &str) -> Result<Vec<u8>, CallError> {
    let recordings = recordings();
    let mut reply = recordings["samples"][name]["reply"].clone();
    if reply.get("code").is_some() {
        return Err(CallError::Module(decoded(reply)));
    }
    let vocabulary = &mut reply["result"]["vocabulary"];
    let reference = vocabulary["$ref"].as_str().unwrap().to_owned();
    let key = reference.strip_prefix("#/vocabularies/").unwrap();
    *vocabulary = recordings["vocabularies"][key].clone();
    Ok(serde_json::to_vec(&reply).unwrap())
}

/// A diagnostic taken member by member from its recorded JSON, with an
/// absent position read as a fault rather than as `null`.
fn diagnostic_of(recorded: &Value) -> Diagnostic {
    let position = |member: &str| {
        let value = recorded.get(member).expect("a position is never left out");
        value.as_u64().map(|at| u32::try_from(at).unwrap())
    };
    Diagnostic {
        code: recorded["code"].as_str().unwrap().into(),
        column: position("column"),
        kind: recorded["kind"].as_str().unwrap().into(),
        line: position("line"),
        message: recorded["message"].as_str().unwrap().into(),
    }
}

fn ids(recorded: &Value) -> Option<Vec<String>> {
    recorded.as_array().map(|ids| {
        ids.iter()
            .map(|id| id.as_str().unwrap().to_owned())
            .collect()
    })
}

/// A vocabulary written back as JSON, member for member.
pub(super) fn vocabulary_json(vocabulary: &Vocabulary) -> Value {
    let entries: Vec<Value> = vocabulary
        .entries
        .iter()
        .map(|entry| {
            let mut written = json!({
                "can_be_undefined": entry.can_be_undefined,
                "kinds": entry.kinds,
                "nullable": entry.nullable,
                "pattern": entry.pattern,
                "type": entry.value_type,
            });
            if let Some(availability) = &entry.availability {
                written["availability"] = json!(availability);
            }
            if let Some(title) = &entry.title {
                written["title"] = json!(title);
            }
            if let Some(category) = &entry.category {
                written["category"] = json!(category);
            }
            written
        })
        .collect();
    let mut written = json!({
        "entries": entries,
        "key_rules": vocabulary.key_rules.0,
        "undefined_rule": vocabulary.undefined_rule,
    });
    if let Some(categories) = &vocabulary.categories {
        written["categories"] = categories
            .iter()
            .map(|category| {
                json!({"id": category.id, "title": category.title, "summary": category.summary})
            })
            .collect();
    }
    written
}

/// Context keys written back as JSON, group by group.
pub(super) fn context_keys_json(keys: &ContextKeys) -> Value {
    let groups: Map<String, Value> = keys
        .0
        .iter()
        .map(|(group, members)| (group.clone(), json!(members.0)))
        .collect();
    Value::Object(groups)
}

// --- The recordings ---------------------------------------------------------------

#[test]
fn every_recorded_case_is_listed_with_its_method() {
    let recordings = recordings();
    let samples = recordings["samples"].as_object().unwrap();
    let expected = expected();
    let listed: BTreeSet<(&str, &str)> = expected.keys().copied().collect();
    let mut previews = BTreeSet::new();
    let mut saves = BTreeSet::new();
    for (name, case) in samples {
        match case["request"]["method"].as_str() {
            Some("persona.preview") => previews.insert((PREVIEW_FILE, name.as_str())),
            Some("persona.save") => saves.insert(name.as_str()),
            method => panic!("{name} records {method:?}"),
        };
    }
    assert_eq!(previews, listed);
    assert_eq!(saves, BTreeSet::from(SETUP_SAVES));
    for (file, name) in expected.keys() {
        assert_eq!(*file, PREVIEW_FILE);
        assert_eq!(
            case(name)["request"]["method"],
            json!(Op::CorePersonaPreview.name()),
            "{name}"
        );
    }
    assert_eq!(listed.len() + SETUP_SAVES.len(), samples.len());
}

#[test]
fn built_requests_send_the_recorded_params() {
    let mut rebuilt = 0;
    for (_, name) in expected().into_keys() {
        let Some(request) = built(name) else {
            assert!(UNBUILDABLE.contains(&name), "{name} has no typed request");
            continue;
        };
        assert!(!UNBUILDABLE.contains(&name), "{name}");
        let mut recorded = params(name);
        recorded.sort_all_objects();
        assert_eq!(request.params(), recorded, "{name}");
        assert_eq!(
            request.body(),
            crate::wire::request(Op::CorePersonaPreview, &recorded).2,
            "{name}"
        );
        rebuilt += 1;
    }
    // Twenty-eight previews, six of which no typed request can express.
    assert_eq!(rebuilt, 22);
}

#[test]
fn unbuildable_recordings_are_refused_before_a_request() {
    // `agent-before-draft` names a digest that isn't one.
    assert_eq!(text("agent-before-draft", "digest"), "unknown");
    assert!(Digest::parse("unknown").is_none());
    // Three cases send `false` for the context.
    for name in [
        "dependency-before-option",
        "missing-digest",
        "option-before-context",
    ] {
        assert_eq!(params(name)["context"], json!(false), "{name}");
        assert!(SampleContext::new(params(name)["context"].clone()).is_none());
    }
    // `missing-digest` also sends `false` for the option values, which a
    // map of picked values can't be, and a digest that isn't one.
    assert_eq!(params("missing-digest")["option_values"], json!(false));
    assert!(Digest::parse(&text("missing-digest", "digest")).is_none());
    // `quick-with-agent` names a Fonso for a quick session.
    let quick = params("quick-with-agent");
    assert_eq!(quick["target"], json!("quick_session"));
    assert_eq!(
        Source::choose(
            None,
            AgentId::new(quick["agent_id"].as_str().unwrap()),
            Target::QuickSession,
        ),
        Err(SourceRejected::AgentForQuickSession)
    );
    // `unsupported-base` adds a body member that this editor never adds. One
    // that was read goes back as it came, and the service judges it.
    let body = params("unsupported-base")["body"].clone();
    assert!(body.get("delegates_to").is_some());
    let read = serde_json::from_value::<Body>(body.clone()).unwrap();
    assert_eq!(serde_json::to_value(read).unwrap(), body);
}

#[test]
fn recorded_replies_read_as_recorded() {
    for ((_, name), expect) in expected() {
        let request = built(name).unwrap_or_else(placeholder);
        let reply = reply_of(name);
        let read = preview_reply(&request, reply.as_deref());
        let recorded = &case(name)["reply"]["result"];
        match expect {
            Expect::Refused(refusal) => {
                assert_eq!(read, Err(Failure::Refused(refusal)), "{name}");
                continue;
            }
            Expect::Rendered | Expect::Diagnosed => {}
        }
        let preview = read.unwrap_or_else(|failure| panic!("{name}: {failure:?}"));
        let outcome = match expect {
            Expect::Rendered => Outcome::Rendered {
                instructions: recorded["instructions"].as_str().unwrap().into(),
                referenced: ids(&recorded["referenced"]).unwrap(),
                unreferenced: ids(&recorded["unreferenced"]).unwrap(),
            },
            _ => Outcome::Diagnosed {
                errors: recorded["errors"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(diagnostic_of)
                    .collect(),
                referenced: ids(&recorded["referenced"]),
                unreferenced: ids(&recorded["unreferenced"]),
            },
        };
        assert_eq!(preview.outcome(), &outcome, "{name}");
        assert_eq!(
            preview.target(),
            request.source().target(),
            "{name}: the target is the request's"
        );
        assert_eq!(
            context_keys_json(preview.context_keys()),
            recorded["context_keys"],
            "{name}"
        );
        let expanded: Value = serde_json::from_slice(&reply.unwrap()).unwrap();
        assert_eq!(
            vocabulary_json(preview.vocabulary()),
            expanded["result"]["vocabulary"],
            "{name}"
        );
    }
}

#[test]
fn recorded_replies_keep_what_each_case_shows() {
    let read =
        |name: &str| preview_reply(&built(name).unwrap(), reply_of(name).as_deref()).unwrap();

    let sample = read("sample-context");
    assert_eq!(
        sample.instructions(),
        Some("Search available. Linear available.")
    );
    assert_eq!(sample.context_source(), &ContextSource::Sample);
    assert_eq!(read("default-option").instructions(), Some("Short"));
    assert_eq!(read("selected-option").instructions(), Some("Detailed"));
    let Outcome::Rendered {
        referenced,
        unreferenced,
        ..
    } = read("default-option").outcome().clone()
    else {
        panic!("default-option rendered");
    };
    assert_eq!(referenced, vec!["length".to_owned()]);
    assert_eq!(unreferenced, vec!["unused".to_owned()]);

    let named = read("named-agent");
    assert_eq!(
        named.context_source(),
        &ContextSource::Agent {
            agent_id: "preview-agent".into()
        }
    );
    // The same request gave other instructions once the Fonso's model
    // changed: a named Fonso's preview is of its live setup.
    let changed = read("named-agent-model-changed");
    assert_ne!(named.instructions(), changed.instructions());

    let head = read("head-target");
    let quick = read("session-target");
    assert_eq!(head.target(), Target::Head);
    assert_eq!(quick.target(), Target::QuickSession);
    assert_eq!(quick.instructions(), Some("gpt-5:no agent"));
    assert_ne!(head.vocabulary(), quick.vocabulary());
    assert!(
        quick
            .vocabulary()
            .entries
            .iter()
            .any(|entry| entry.availability.is_some())
    );
    assert!(quick.context_keys().0["tools"].0.is_empty());

    // The stored version and the edit of its prompt render differently.
    assert_ne!(
        read("stored-closure").instructions(),
        read("recompiled-edit").instructions()
    );

    let syntax = read("syntax-error");
    assert_eq!(syntax.instructions(), None);
    assert_eq!(
        syntax.diagnostics(),
        &[Diagnostic {
            code: "persona_parse_failure".into(),
            column: Some(6),
            kind: "syntax".into(),
            line: Some(1),
            message: "unexpected `)`".into(),
        }]
    );
    assert!(matches!(
        syntax.outcome(),
        Outcome::Diagnosed {
            referenced: None,
            unreferenced: None,
            ..
        }
    ));

    let references = read("reference-errors");
    assert_eq!(references.diagnostics().len(), 4);
    assert!(matches!(
        references.outcome(),
        Outcome::Diagnosed { referenced: Some(referenced), unreferenced: Some(unreferenced), .. }
            if *referenced == ["ghost", "missing"] && unreferenced.is_empty()
    ));

    let render = read("render-error");
    assert_eq!(render.diagnostics().len(), 1);
    assert_eq!(render.diagnostics()[0].kind, "render");
    assert_eq!(render.diagnostics()[0].line, None);
    assert_eq!(render.diagnostics()[0].column, None);
}

#[test]
fn a_vocabulary_reference_is_malformed() {
    let name = "sample-context";
    let raw = serde_json::to_vec(&case(name)["reply"]).unwrap();
    assert_eq!(
        preview_reply(&built(name).unwrap(), Ok(&raw)),
        Err(Failure::Malformed)
    );
}

// --- Flat previews beside the recorded ones -----------------------------------------

/// A fictional flat draft on `extends`, previewed against a fictional
/// sample context for a head.
fn stamp_request(extends: Option<Base>, selection: Option<&InstalledSelection>) -> Value {
    let draft = FlatDraft {
        capabilities: vec![],
        extends,
        flows: vec![],
        options: vec![],
        prompt: "Stamp it.".into(),
        skills: vec![],
        slug: slug("stamp"),
        summary: "Stamps the mail.".into(),
        title: "Stamp".into(),
    };
    let context = SampleContext::new(json!({"tools": {"lookup": true}})).unwrap();
    let source = Source::choose(Some(context), None, Target::Head).unwrap();
    PreviewRequest::new(flat_preview(draft, selection), source, None).params()
}

#[test]
fn a_flat_preview_names_its_base_without_a_version_or_pins() {
    let without_base = json!({
        "capabilities": [],
        "context": {"tools": {"lookup": true}},
        "flows": [],
        "options": [],
        "prompt": "Stamp it.",
        "skills": [],
        "slug": "stamp",
        "summary": "Stamps the mail.",
        "title": "Stamp",
    });
    assert_eq!(stamp_request(None, None), without_base);

    let mut on_builtin = without_base.clone();
    on_builtin["extends"] = json!("base");
    assert_eq!(stamp_request(Some(Base::Builtin), None), on_builtin);

    let installed = InstalledSelection {
        revision: 2,
        installed: vec![persona("@acme/persona-desk", "1.2.0")],
    };
    let on_catalog = stamp_request(
        Some(Base::Catalog(package("@acme/persona-desk"))),
        Some(&installed),
    );
    let mut expected = without_base;
    expected["extends"] = json!("@acme/persona-desk");
    assert_eq!(on_catalog, expected);
    // The installed version decides only whether the preview may be asked
    // for; it is never sent, and neither are pins: a draft not yet saved
    // has none, and the service resolves its base itself.
    let sent = serde_json::to_string(&on_catalog).unwrap();
    assert!(!sent.contains("1.2.0"));
    assert!(on_catalog.get("requires").is_none());
}
