//! Instruction previews: singles and pairs, which answers show, and when
//! two answers may be set side by side. Played with the recorded
//! `persona.preview` cases, and with made-up replies (marked where they are
//! built) for what no recording shows.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::wire::persona_authoring::{
    Digest, Failure, Refusal, Slug,
    preview::{
        AgentId, ContextSource, FlatPreview, Outcome, Preview, PreviewDraft, SampleContext, Source,
        SourceRejected, StoredPreview, Target,
    },
    private::{FlatDraft, KeptVersion, read_reply},
};

const PREVIEW: &str = include_str!("../../../../../fixtures/persona-authoring-v1/preview.json");

/// The kept version the recordings preview by digest.
const OLD_CLOSURE: &str = "a67135092f17aa7dc2cb240e02f96d29853cd69aa33c5aa5f31fcfde1d7860d1";

/// A fictional digest for the made-up kept persona.
const ALPHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const SORTER: &str = "local:persona-sorter";

// --- The recordings ---------------------------------------------------------------

fn recordings() -> Value {
    serde_json::from_str(PREVIEW).unwrap()
}

fn params(name: &str) -> Value {
    recordings()["samples"][name]["request"]["params"].clone()
}

/// The recorded success reply, with its vocabulary reference (`$ref`)
/// expanded into the entry of the recordings' `vocabularies` it names.
fn recorded_reply(name: &str) -> Value {
    let recordings = recordings();
    let mut reply = recordings["samples"][name]["reply"].clone();
    let vocabulary = &mut reply["result"]["vocabulary"];
    let reference = vocabulary["$ref"].as_str().unwrap().to_owned();
    let kind = reference.strip_prefix("#/vocabularies/").unwrap();
    *vocabulary = recordings["vocabularies"][kind].clone();
    reply
}

/// The recorded reply as the call hands it over: a refusal as a module
/// error, a success as its bytes.
fn reply_of(name: &str) -> Result<Vec<u8>, CallError> {
    let recorded = recordings()["samples"][name]["reply"].clone();
    if recorded.get("code").is_some() {
        return Err(CallError::Module(serde_json::from_value(recorded).unwrap()));
    }
    Ok(bytes(recorded_reply(name)))
}

fn bytes(reply: Value) -> Vec<u8> {
    serde_json::to_vec(&reply).unwrap()
}

fn context_of(name: &str) -> SampleContext {
    SampleContext::new(params(name)["context"].clone()).unwrap()
}

fn sample_of(name: &str, target: Target) -> Source {
    Source::choose(Some(context_of(name)), None, target).unwrap()
}

fn agent() -> Source {
    let agent = AgentId::new("preview-agent").unwrap();
    Source::choose(None, Some(agent), Target::Head).unwrap()
}

/// The recorded case's flat draft, taken member by member from its params.
fn flat(name: &str) -> PreviewDraft {
    let params = params(name);
    let text = |member: &str| params[member].as_str().unwrap().to_owned();
    let draft = FlatDraft {
        capabilities: vec![],
        extends: None,
        flows: vec![],
        options: serde_json::from_value(params["options"].clone()).unwrap(),
        prompt: text("prompt"),
        skills: vec![],
        slug: Slug::parse(&text("slug")).unwrap(),
        summary: text("summary"),
        title: text("title"),
    };
    PreviewDraft::Flat(FlatPreview::new(draft, None).unwrap())
}

fn inputs(draft: PreviewDraft, source: Source) -> PreviewInputs {
    PreviewInputs {
        draft,
        source,
        option_values: None,
    }
}

/// The recorded case's flat draft rendered for a head from its sample.
fn head_inputs(name: &str) -> PreviewInputs {
    inputs(flat(name), sample_of(name, Target::Head))
}

/// The `default-option` setup: a draft declaring `length` and `unused`,
/// nothing picked.
fn option_inputs() -> PreviewInputs {
    head_inputs("default-option")
}

/// The `sample-context` setup, whose sample has `web_search` available.
fn tool_inputs() -> PreviewInputs {
    head_inputs("sample-context")
}

fn agent_inputs() -> PreviewInputs {
    inputs(flat("named-agent"), agent())
}

/// `length` left at its default on the left, `detailed` on the right.
fn length_pair() -> Dimension {
    Dimension::Option {
        id: "length".into(),
        left: None,
        right: Some("detailed".into()),
    }
}

fn web_search_pair() -> Dimension {
    Dimension::Tool {
        key: "web_search".into(),
    }
}

/// Made up: what the `sample-context` prompt would render to with
/// `web_search` unavailable. The service's context keys are the same.
fn web_search_off() -> Result<Vec<u8>, CallError> {
    let mut reply = recorded_reply("sample-context");
    reply["result"]["instructions"] = json!("Linear available.");
    Ok(bytes(reply))
}

/// `inputs` with the sample's model changed, every other member as it was.
fn other_model(inputs: &PreviewInputs) -> PreviewInputs {
    let Source::Sample { context, target } = &inputs.source else {
        panic!("a sample setup");
    };
    let mut members = context.members().clone();
    members["model"]["id"] = json!("gpt-5-mini");
    let context = SampleContext::new(Value::Object(members)).unwrap();
    PreviewInputs {
        source: Source::Sample {
            context,
            target: *target,
        },
        ..inputs.clone()
    }
}

/// `inputs` rendered for `target` from the same sample.
fn for_target(inputs: &PreviewInputs, target: Target) -> PreviewInputs {
    let Source::Sample { context, .. } = &inputs.source else {
        panic!("a sample setup");
    };
    PreviewInputs {
        source: Source::Sample {
            context: context.clone(),
            target,
        },
        ..inputs.clone()
    }
}

// --- Openings ------------------------------------------------------------------------

fn mac() -> ComputerId {
    ComputerId::new("computer-mac")
}

fn pc() -> ComputerId {
    ComputerId::new("computer-pc")
}

fn ready(token: u64, inputs: PreviewInputs) -> Opening {
    let mut opening = Opening::new(OpeningToken(token), mac(), 1);
    opening.set_preview(Some(inputs));
    opening
}

fn land(
    opening: &mut Opening,
    ticket: &PreviewTicket,
    reply: Result<Vec<u8>, CallError>,
) -> PreviewLanded {
    match &reply {
        Ok(body) => opening.preview_landed(ticket, Ok(body)),
        Err(error) => opening.preview_landed(ticket, Err(error)),
    }
}

fn single(opening: &Opening) -> &Result<Preview, Failure> {
    match opening.shown_preview() {
        Some(ShownPreview::Single(read)) => read,
        other => panic!("not a single: {other:?}"),
    }
}

fn rendered(opening: &Opening) -> &Preview {
    single(opening).as_ref().unwrap()
}

fn pair(opening: &Opening) -> &PairShown {
    match opening.shown_preview() {
        Some(ShownPreview::Pair(pair)) => pair,
        other => panic!("not a pair: {other:?}"),
    }
}

fn instructions(preview: &Preview) -> Option<&str> {
    preview.instructions()
}

/// Nothing shown and nothing waited for.
fn blank(opening: &Opening) {
    assert_eq!(opening.shown_preview(), None);
    assert!(!opening.preview_pending());
}

/// A fresh `length` pair on `opening` lands in reverse order and compares
/// Short with Detailed.
fn fresh_length_pair_compares(opening: &mut Opening) {
    let sides = opening.issue_comparison(length_pair()).unwrap();
    assert_eq!(
        land(opening, &sides.right, reply_of("selected-option")),
        PreviewLanded::Waiting
    );
    assert_eq!(
        land(opening, &sides.left, reply_of("default-option")),
        PreviewLanded::Shown
    );
    let (left, right) = pair(opening).compared().unwrap();
    assert_eq!(instructions(left), Some("Short"));
    assert_eq!(instructions(right), Some("Detailed"));
}

// --- Comparing one option's value ----------------------------------------------------

#[test]
fn an_option_pair_sends_the_recorded_default_and_selected_requests() {
    let mut opening = ready(1, option_inputs());
    let sides = opening.issue_comparison(length_pair()).unwrap();
    assert_ne!(sides.left, sides.right);
    assert_eq!(sides.left.side(), Some(Side::Left));
    assert_eq!(sides.right.side(), Some(Side::Right));
    assert_eq!(sides.left.request().params(), params("default-option"));
    assert_eq!(sides.right.request().params(), params("selected-option"));
}

#[test]
fn an_option_pair_compares_short_with_detailed_in_either_order() {
    for left_first in [true, false] {
        let mut opening = ready(1, option_inputs());
        let sides = opening.issue_comparison(length_pair()).unwrap();
        let (first, first_reply, second, second_reply) = if left_first {
            (
                &sides.left,
                "default-option",
                &sides.right,
                "selected-option",
            )
        } else {
            (
                &sides.right,
                "selected-option",
                &sides.left,
                "default-option",
            )
        };
        assert_eq!(
            land(&mut opening, first, reply_of(first_reply)),
            PreviewLanded::Waiting
        );
        assert_eq!(opening.shown_preview(), None);
        assert!(opening.preview_pending());
        assert_eq!(
            land(&mut opening, second, reply_of(second_reply)),
            PreviewLanded::Shown
        );
        assert!(!opening.preview_pending());
        let shown = pair(&opening);
        assert_eq!(shown.dimension(), &length_pair());
        let (left, right) = shown.compared().unwrap();
        assert_eq!(instructions(left), Some("Short"));
        assert_eq!(instructions(right), Some("Detailed"));
    }
}

#[test]
fn an_explicit_default_and_other_picked_values_go_out_as_given() {
    let mut picked = option_inputs();
    picked.option_values = Some(BTreeMap::from([("unused".into(), "off".into())]));
    let mut opening = ready(1, picked);
    let explicit = Dimension::Option {
        id: "length".into(),
        left: Some("short".into()),
        right: Some("detailed".into()),
    };
    let sides = opening.issue_comparison(explicit).unwrap();
    let values = |ticket: &PreviewTicket| ticket.request().params()["option_values"].clone();
    assert_eq!(
        values(&sides.left),
        json!({"length": "short", "unused": "off"})
    );
    assert_eq!(
        values(&sides.right),
        json!({"length": "detailed", "unused": "off"})
    );
    let rest = |ticket: &PreviewTicket| {
        let mut params = ticket.request().params();
        params.as_object_mut().unwrap().remove("option_values");
        params
    };
    assert_eq!(rest(&sides.left), rest(&sides.right));
}

#[test]
fn a_pair_that_changes_nothing_or_names_no_option_asks_for_nothing() {
    let mut opening = ready(1, option_inputs());
    let same = Dimension::Option {
        id: "length".into(),
        left: Some("short".into()),
        right: Some("short".into()),
    };
    assert_eq!(opening.issue_comparison(same), Err(NoComparison::Unchanged));
    let nameless = Dimension::Option {
        id: String::new(),
        left: None,
        right: Some("short".into()),
    };
    assert_eq!(
        opening.issue_comparison(nameless),
        Err(NoComparison::NoOption)
    );
    assert!(!opening.preview_pending());
}

// --- Comparing one tool's availability -----------------------------------------------

#[test]
fn a_tool_pair_sends_the_same_setup_with_only_the_tool_flipped() {
    let mut opening = ready(1, tool_inputs());
    let sides = opening.issue_comparison(web_search_pair()).unwrap();
    let mut off = params("sample-context");
    off["context"]["tools"]["web_search"] = json!(false);
    assert_eq!(sides.left.request().params(), off);
    assert_eq!(sides.right.request().params(), params("sample-context"));
    assert_eq!(sides.left.request().option_values(), None);
    assert_eq!(sides.right.request().option_values(), None);
}

#[test]
fn a_tool_pair_compares_unavailable_with_available_in_either_order() {
    for left_first in [true, false] {
        let mut opening = ready(1, tool_inputs());
        let sides = opening.issue_comparison(web_search_pair()).unwrap();
        let on = || reply_of("sample-context");
        if left_first {
            assert_eq!(
                land(&mut opening, &sides.left, web_search_off()),
                PreviewLanded::Waiting
            );
            assert_eq!(land(&mut opening, &sides.right, on()), PreviewLanded::Shown);
        } else {
            assert_eq!(
                land(&mut opening, &sides.right, on()),
                PreviewLanded::Waiting
            );
            assert_eq!(
                land(&mut opening, &sides.left, web_search_off()),
                PreviewLanded::Shown
            );
        }
        let (left, right) = pair(&opening).compared().unwrap();
        assert_eq!(instructions(left), Some("Linear available."));
        assert_eq!(
            instructions(right),
            Some("Search available. Linear available.")
        );
    }
}

#[test]
fn a_tool_pair_keeps_picked_options_on_both_sides() {
    let mut picked = option_inputs();
    picked.option_values = Some(BTreeMap::from([("length".into(), "detailed".into())]));
    let mut opening = ready(1, picked);
    let sides = opening.issue_comparison(web_search_pair()).unwrap();
    for ticket in [&sides.left, &sides.right] {
        assert_eq!(
            ticket.request().params()["option_values"],
            json!({"length": "detailed"})
        );
    }
}

#[test]
fn a_tool_pair_needs_a_named_tool_and_a_sample_tools_object() {
    let mut opening = ready(1, tool_inputs());
    let nameless = Dimension::Tool { key: String::new() };
    assert_eq!(
        opening.issue_comparison(nameless),
        Err(NoComparison::NoTools)
    );
    let mut no_tools = context_of("sample-context").members().clone();
    no_tools.remove("tools");
    let source = Source::choose(
        SampleContext::new(Value::Object(no_tools)),
        None,
        Target::Head,
    )
    .unwrap();
    opening.set_preview(Some(inputs(flat("sample-context"), source)));
    assert_eq!(
        opening.issue_comparison(web_search_pair()),
        Err(NoComparison::NoTools)
    );
    assert!(!opening.preview_pending());
}

#[test]
fn a_tool_pair_whose_replies_lack_the_boolean_key_does_not_compare() {
    let mut opening = ready(1, tool_inputs());
    let sides = opening.issue_comparison(web_search_pair()).unwrap();
    // Made up: both replies report no tools among the context keys.
    let keyless = |instructions: &str| {
        let mut reply = recorded_reply("sample-context");
        reply["result"]["context_keys"]["tools"] = json!({});
        reply["result"]["instructions"] = json!(instructions);
        Ok(bytes(reply))
    };
    land(&mut opening, &sides.left, keyless("Linear available."));
    land(
        &mut opening,
        &sides.right,
        keyless("Search available. Linear available."),
    );
    let shown = pair(&opening);
    assert_eq!(shown.compared(), Err(NotCompared::ToolNotBoolean));
    assert!(shown.left().is_ok() && shown.right().is_ok());
}

#[test]
fn a_quick_session_preview_shows_alone_but_forms_no_tool_pair() {
    let session = inputs(
        flat("session-target"),
        sample_of("session-target", Target::QuickSession),
    );
    let mut opening = ready(1, session);
    let ticket = opening.issue_preview().unwrap();
    assert_eq!(ticket.request().params(), params("session-target"));
    assert_eq!(
        land(&mut opening, &ticket, reply_of("session-target")),
        PreviewLanded::Shown
    );
    assert_eq!(instructions(rendered(&opening)), Some("gpt-5:no agent"));

    let sides = opening.issue_comparison(web_search_pair()).unwrap();
    land(&mut opening, &sides.left, reply_of("session-target"));
    land(&mut opening, &sides.right, reply_of("session-target"));
    assert_eq!(pair(&opening).compared(), Err(NotCompared::ToolNotBoolean));
}

// --- What keeps a pair from comparing ------------------------------------------------

/// Made up: the recorded reply listing `length` as the draft's own option
/// under `title`.
fn listing_length(name: &str, title: &str) -> Result<Vec<u8>, CallError> {
    let mut reply = recorded_reply(name);
    reply["result"]["options"] = json!([{
        "declared_by": "local:persona-preview",
        "default": "short",
        "default_from": "local:persona-preview",
        "id": "length",
        "local": true,
        "title": title,
        "values": [{"id": "short", "title": "Short"}, {"id": "detailed", "title": "Detailed"}],
    }]);
    Ok(bytes(reply))
}

#[test]
fn a_pair_whose_replies_list_different_options_does_not_compare() {
    let mut opening = ready(1, option_inputs());
    let sides = opening.issue_comparison(length_pair()).unwrap();
    land(
        &mut opening,
        &sides.left,
        listing_length("default-option", "Length"),
    );
    land(
        &mut opening,
        &sides.right,
        listing_length("selected-option", "Size"),
    );
    assert_eq!(pair(&opening).compared(), Err(NotCompared::OtherOptions));

    let sides = opening.issue_comparison(length_pair()).unwrap();
    land(
        &mut opening,
        &sides.left,
        listing_length("default-option", "Length"),
    );
    land(
        &mut opening,
        &sides.right,
        listing_length("selected-option", "Length"),
    );
    let (left, right) = pair(&opening).compared().unwrap();
    assert_eq!(left.options(), right.options());
    assert!(left.options().is_some());
}

#[test]
fn a_pair_where_only_one_reply_lists_options_does_not_compare() {
    let mut opening = ready(1, option_inputs());
    let sides = opening.issue_comparison(length_pair()).unwrap();
    land(
        &mut opening,
        &sides.left,
        listing_length("default-option", "Length"),
    );
    land(&mut opening, &sides.right, reply_of("selected-option"));
    assert_eq!(pair(&opening).compared(), Err(NotCompared::OtherOptions));
}

#[test]
fn a_pair_with_a_diagnosed_or_failed_side_shows_each_side_as_it_answered() {
    let mut opening = ready(1, option_inputs());
    let sides = opening.issue_comparison(length_pair()).unwrap();
    land(&mut opening, &sides.left, reply_of("render-error"));
    land(&mut opening, &sides.right, reply_of("selected-option"));
    let shown = pair(&opening);
    assert_eq!(shown.compared(), Err(NotCompared::Diagnosed));
    let left = shown.left().as_ref().unwrap();
    assert_eq!(instructions(left), None);
    assert_eq!(left.diagnostics().len(), 1);
    let right = shown.right().as_ref().unwrap();
    assert_eq!(instructions(right), Some("Detailed"));
    assert!(right.diagnostics().is_empty());

    let sides = opening.issue_comparison(length_pair()).unwrap();
    land(&mut opening, &sides.left, reply_of("incorrect-tool-type"));
    land(&mut opening, &sides.right, reply_of("selected-option"));
    assert_eq!(pair(&opening).compared(), Err(NotCompared::Failed));
}

#[test]
fn a_pair_whose_replies_rendered_against_other_context_keys_does_not_compare() {
    let mut opening = ready(1, option_inputs());
    let sides = opening.issue_comparison(length_pair()).unwrap();
    // Made up: the right reply reports one more MCP server.
    let mut other = recorded_reply("selected-option");
    other["result"]["context_keys"]["mcp"]["github"] = json!("boolean");
    land(&mut opening, &sides.left, reply_of("default-option"));
    land(&mut opening, &sides.right, Ok(bytes(other)));
    assert_eq!(
        pair(&opening).compared(),
        Err(NotCompared::OtherContextKeys)
    );
}

#[test]
fn a_reply_echoing_another_target_or_source_is_no_preview() {
    let mut opening = ready(1, head_inputs("head-target"));
    let ticket = opening.issue_preview().unwrap();
    land(&mut opening, &ticket, reply_of("session-target"));
    assert_eq!(single(&opening), &Err(Failure::Malformed));

    let ticket = opening.issue_preview().unwrap();
    land(&mut opening, &ticket, reply_of("named-agent"));
    assert_eq!(single(&opening), &Err(Failure::Malformed));

    let sides = opening.issue_comparison(web_search_pair()).unwrap();
    land(&mut opening, &sides.left, reply_of("head-target"));
    land(&mut opening, &sides.right, reply_of("session-target"));
    let shown = pair(&opening);
    assert_eq!(shown.right(), &Err(Failure::Malformed));
    assert_eq!(shown.compared(), Err(NotCompared::Failed));
}

// --- Pair and single tickets -----------------------------------------------------------

#[test]
fn only_both_sides_of_the_newest_pair_complete_it() {
    let mut opening = ready(1, option_inputs());
    let a = opening.issue_comparison(length_pair()).unwrap();
    let b = opening.issue_comparison(length_pair()).unwrap();
    assert_eq!(a.left.request(), b.left.request());
    assert_ne!(a.left, b.left);
    assert_eq!(
        land(&mut opening, &a.left, reply_of("default-option")),
        PreviewLanded::Stale
    );
    assert_eq!(
        land(&mut opening, &b.right, reply_of("selected-option")),
        PreviewLanded::Waiting
    );
    // The same side again is no second completion.
    assert_eq!(
        land(&mut opening, &b.right, reply_of("selected-option")),
        PreviewLanded::Stale
    );
    assert_eq!(opening.shown_preview(), None);
    assert_eq!(
        land(&mut opening, &b.left, reply_of("default-option")),
        PreviewLanded::Shown
    );
    assert_eq!(
        land(&mut opening, &a.right, reply_of("selected-option")),
        PreviewLanded::Stale
    );
    let (left, right) = pair(&opening).compared().unwrap();
    assert_eq!(instructions(left), Some("Short"));
    assert_eq!(instructions(right), Some("Detailed"));
}

#[test]
fn a_single_supersedes_a_pending_pair() {
    let mut opening = ready(1, option_inputs());
    let sides = opening.issue_comparison(length_pair()).unwrap();
    assert_eq!(
        land(&mut opening, &sides.left, reply_of("default-option")),
        PreviewLanded::Waiting
    );
    let ticket = opening.issue_preview().unwrap();
    assert_eq!(
        land(&mut opening, &sides.right, reply_of("selected-option")),
        PreviewLanded::Stale
    );
    assert_eq!(opening.shown_preview(), None);
    assert_eq!(
        land(&mut opening, &ticket, reply_of("default-option")),
        PreviewLanded::Shown
    );
    assert_eq!(instructions(rendered(&opening)), Some("Short"));
}

#[test]
fn a_pair_supersedes_a_pending_single() {
    let mut opening = ready(1, option_inputs());
    let ticket = opening.issue_preview().unwrap();
    let sides = opening.issue_comparison(length_pair()).unwrap();
    assert_eq!(
        land(&mut opening, &ticket, reply_of("default-option")),
        PreviewLanded::Stale
    );
    assert_eq!(
        land(&mut opening, &sides.left, reply_of("default-option")),
        PreviewLanded::Waiting
    );
    assert_eq!(
        land(&mut opening, &sides.right, reply_of("selected-option")),
        PreviewLanded::Shown
    );
}

#[test]
fn a_shown_preview_stays_until_a_newer_one_of_the_same_setup_lands() {
    let mut opening = ready(1, option_inputs());
    let ticket = opening.issue_preview().unwrap();
    land(&mut opening, &ticket, reply_of("default-option"));
    let sides = opening.issue_comparison(length_pair()).unwrap();
    assert_eq!(instructions(rendered(&opening)), Some("Short"));
    land(&mut opening, &sides.left, reply_of("default-option"));
    assert_eq!(instructions(rendered(&opening)), Some("Short"));
    land(&mut opening, &sides.right, reply_of("selected-option"));
    assert!(pair(&opening).compared().is_ok());
}

#[test]
fn no_preview_ticket_retires_a_list_or_a_read() {
    let owner = WriteOwner::new();
    let mut opening = ready(1, option_inputs());
    opening.select(Some(sorter_slot()));
    opening.set_preview(Some(option_inputs()));
    let list = opening.issue_list(&owner);
    let read = opening.issue_read(&owner).unwrap();
    let ticket = opening.issue_preview().unwrap();
    let sides = opening.issue_comparison(length_pair()).unwrap();
    land(&mut opening, &ticket, reply_of("default-option"));
    land(&mut opening, &sides.left, reply_of("default-option"));
    land(&mut opening, &sides.right, reply_of("selected-option"));
    assert_eq!(opening.read_landed(&read, kept()), Landed::Installed);
    assert_eq!(
        opening.list_landed(&list, Err(Failure::Malformed)),
        Landed::Withdrew
    );
}

#[test]
fn both_sides_need_the_same_sample_before_they_can_be_compared() {
    let mut inputs = option_inputs();
    inputs.source = Source::Default(Target::Head);
    let mut opening = ready(1, inputs);
    let ticket = opening.issue_preview().unwrap();
    assert!(ticket.request().params().get("context").is_none());
    for dimension in [length_pair(), web_search_pair()] {
        assert_eq!(
            opening.issue_comparison(dimension),
            Err(NoComparison::AwaitingSample)
        );
    }
    assert!(opening.preview_pending());
    opening.set_preview(Some(option_inputs()));
    let pair = opening.issue_comparison(length_pair()).unwrap();
    assert_eq!(pair.left.request().source(), pair.right.request().source());
    assert!(matches!(
        pair.left.request().source(),
        Source::Sample { .. }
    ));
}

// --- A named Fonso (a head agent) --------------------------------------------------

#[test]
fn a_named_fonso_is_previewed_alone_and_never_compared() {
    let mut opening = ready(1, agent_inputs());
    let ticket = opening.issue_preview().unwrap();
    for dimension in [length_pair(), web_search_pair()] {
        assert_eq!(
            opening.issue_comparison(dimension),
            Err(NoComparison::NamedAgent)
        );
    }
    // The refused comparisons asked for nothing and dropped nothing.
    assert!(opening.preview_pending());
    let params = ticket.request().params();
    assert_eq!(params, self::params("named-agent"));
    assert_eq!(params.get("context"), None);
    assert_eq!(
        land(&mut opening, &ticket, reply_of("named-agent")),
        PreviewLanded::Shown
    );
    let preview = rendered(&opening);
    assert_eq!(
        preview.context_source(),
        &ContextSource::Agent {
            agent_id: "preview-agent".into()
        }
    );
}

#[test]
fn two_singles_of_one_fonso_landing_newer_first_keep_the_newer() {
    let mut opening = ready(1, agent_inputs());
    let older = opening.issue_preview().unwrap();
    let newer = opening.issue_preview().unwrap();
    assert_eq!(older.request(), newer.request());
    assert_eq!(
        land(&mut opening, &newer, reply_of("named-agent-model-changed")),
        PreviewLanded::Shown
    );
    assert_eq!(
        land(&mut opening, &older, reply_of("named-agent")),
        PreviewLanded::Stale
    );
    assert_eq!(
        instructions(rendered(&opening)),
        Some("preview-agent (Fixture head 1): reported/broca + served web")
    );
}

#[test]
fn a_named_fonso_for_a_quick_session_is_no_source() {
    let agent = AgentId::new("preview-agent").unwrap();
    assert_eq!(
        Source::choose(None, Some(agent), Target::QuickSession),
        Err(SourceRejected::AgentForQuickSession)
    );
}

// --- What recorded singles show ------------------------------------------------------

/// Shows the recorded case `name` as a single of `inputs`.
fn shown_alone(inputs: PreviewInputs, name: &str) -> Opening {
    let mut opening = ready(1, inputs);
    let ticket = opening.issue_preview().unwrap();
    assert_eq!(ticket.request().params(), params(name));
    assert_eq!(
        land(&mut opening, &ticket, reply_of(name)),
        PreviewLanded::Shown
    );
    opening
}

#[test]
fn a_default_option_preview_shows_the_used_and_unused_options() {
    let opening = shown_alone(option_inputs(), "default-option");
    let Outcome::Rendered {
        referenced,
        unreferenced,
        ..
    } = rendered(&opening).outcome()
    else {
        panic!("rendered");
    };
    assert_eq!(referenced.len(), 1);
    assert_eq!(referenced, &["length"]);
    assert_eq!(unreferenced, &["unused"]);
}

#[test]
fn head_and_quick_session_previews_show_their_own_vocabularies() {
    let head = shown_alone(head_inputs("head-target"), "head-target");
    let session = shown_alone(
        inputs(
            flat("session-target"),
            sample_of("session-target", Target::QuickSession),
        ),
        "session-target",
    );
    let (head, session) = (rendered(&head), rendered(&session));
    assert_eq!(head.target(), Target::Head);
    assert_eq!(session.target(), Target::QuickSession);
    assert_ne!(head.vocabulary(), session.vocabulary());
    assert_eq!(instructions(head), Some("gpt-5:head"));
    assert_eq!(instructions(session), Some("gpt-5:no agent"));
}

#[test]
fn a_stored_version_and_its_recompiled_edit_show_their_own_instructions() {
    let stored = StoredPreview::of(Digest::parse(OLD_CLOSURE).unwrap());
    let sample = || sample_of("stored-closure", Target::Head);
    let kept = shown_alone(
        inputs(PreviewDraft::Stored(stored.clone()), sample()),
        "stored-closure",
    );
    let changed = stored.with_prompt("Changed prompt.".into());
    let edited = shown_alone(
        inputs(PreviewDraft::Stored(changed), sample()),
        "recompiled-edit",
    );
    assert_eq!(
        instructions(rendered(&kept)),
        Some("Old embedded base.\nLocal prompt.")
    );
    let recompiled = recorded_reply("recompiled-edit")["result"]["instructions"].clone();
    assert_eq!(instructions(rendered(&edited)), recompiled.as_str());
    assert_ne!(instructions(rendered(&kept)), recompiled.as_str());
}

#[test]
fn a_fonso_whose_model_changed_renders_differently_from_the_same_request() {
    let before = shown_alone(agent_inputs(), "named-agent");
    let after = shown_alone(agent_inputs(), "named-agent-model-changed");
    assert_eq!(
        rendered(&before).context_keys(),
        rendered(&after).context_keys()
    );
    assert_ne!(
        instructions(rendered(&before)),
        instructions(rendered(&after))
    );
}

#[test]
fn syntax_reference_and_render_errors_show_as_diagnostics() {
    let syntax = shown_alone(head_inputs("syntax-error"), "syntax-error");
    let Outcome::Diagnosed {
        errors,
        referenced,
        unreferenced,
    } = rendered(&syntax).outcome()
    else {
        panic!("diagnosed");
    };
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].kind, "syntax");
    assert_eq!((errors[0].line, errors[0].column), (Some(1), Some(6)));
    assert_eq!((referenced, unreferenced), (&None, &None));

    let references = shown_alone(head_inputs("reference-errors"), "reference-errors");
    let kinds: Vec<&str> = rendered(&references)
        .diagnostics()
        .iter()
        .map(|error| error.kind.as_str())
        .collect();
    assert!(kinds.contains(&"undeclared_option") && kinds.contains(&"unknown_reference"));
    assert_eq!(instructions(rendered(&references)), None);

    let render = shown_alone(head_inputs("render-error"), "render-error");
    let Outcome::Diagnosed {
        errors,
        referenced,
        unreferenced,
    } = rendered(&render).outcome()
    else {
        panic!("diagnosed");
    };
    assert_eq!(errors[0].kind, "render");
    assert_eq!((errors[0].line, errors[0].column), (None, None));
    assert_eq!(referenced, &Some(vec![]));
    assert_eq!(unreferenced, &Some(vec![]));
}

#[test]
fn a_refused_context_shows_the_refusal() {
    let opening = shown_alone(head_inputs("incorrect-tool-type"), "incorrect-tool-type");
    assert_eq!(
        single(&opening),
        &Err(Failure::Refused(Refusal::InvalidUnclassified {
            message: "`tools` must be an object".into()
        }))
    );
}

// --- Nothing mixed or stale ------------------------------------------------------------

#[test]
fn a_late_answer_after_a_newer_one_shows_nothing() {
    let mut opening = ready(1, option_inputs());
    let older = opening.issue_preview().unwrap();
    let newer = opening.issue_preview().unwrap();
    assert_eq!(
        land(&mut opening, &newer, reply_of("default-option")),
        PreviewLanded::Shown
    );
    assert_eq!(
        land(&mut opening, &older, reply_of("selected-option")),
        PreviewLanded::Stale
    );
    assert_eq!(instructions(rendered(&opening)), Some("Short"));
}

#[test]
fn a_cancelled_preview_or_pair_shows_nothing_when_it_answers() {
    let mut opening = ready(1, option_inputs());
    let ticket = opening.issue_preview().unwrap();
    opening.cancel_preview();
    assert_eq!(
        land(&mut opening, &ticket, reply_of("default-option")),
        PreviewLanded::Stale
    );
    blank(&opening);

    let sides = opening.issue_comparison(length_pair()).unwrap();
    land(&mut opening, &sides.left, reply_of("default-option"));
    opening.cancel_preview();
    assert_eq!(
        land(&mut opening, &sides.right, reply_of("selected-option")),
        PreviewLanded::Stale
    );
    blank(&opening);
    fresh_length_pair_compares(&mut opening);
}

#[test]
fn a_context_switch_between_replies_retires_an_option_pair() {
    for left_first in [true, false] {
        let mut opening = ready(1, option_inputs());
        let sides = opening.issue_comparison(length_pair()).unwrap();
        let (first, first_reply, second, second_reply) = if left_first {
            (
                &sides.left,
                "default-option",
                &sides.right,
                "selected-option",
            )
        } else {
            (
                &sides.right,
                "selected-option",
                &sides.left,
                "default-option",
            )
        };
        land(&mut opening, first, reply_of(first_reply));
        opening.set_preview(Some(other_model(&option_inputs())));
        assert_eq!(
            land(&mut opening, second, reply_of(second_reply)),
            PreviewLanded::Stale
        );
        blank(&opening);
        fresh_length_pair_compares(&mut opening);
        let (left, _) = pair(&opening).compared().unwrap();
        assert_eq!(left.context_source(), &ContextSource::Sample);
    }
}

#[test]
fn a_context_switch_between_replies_retires_a_tool_pair() {
    for left_first in [true, false] {
        let mut opening = ready(1, tool_inputs());
        let sides = opening.issue_comparison(web_search_pair()).unwrap();
        if left_first {
            land(&mut opening, &sides.left, web_search_off());
        } else {
            land(&mut opening, &sides.right, reply_of("sample-context"));
        }
        opening.set_preview(Some(other_model(&tool_inputs())));
        let late = if left_first {
            land(&mut opening, &sides.right, reply_of("sample-context"))
        } else {
            land(&mut opening, &sides.left, web_search_off())
        };
        assert_eq!(late, PreviewLanded::Stale);
        blank(&opening);
        let sides = opening.issue_comparison(web_search_pair()).unwrap();
        land(&mut opening, &sides.left, web_search_off());
        land(&mut opening, &sides.right, reply_of("sample-context"));
        assert!(pair(&opening).compared().is_ok());
    }
}

#[test]
fn changed_options_retire_shown_and_waiting_previews() {
    let mut opening = ready(1, option_inputs());
    fresh_length_pair_compares(&mut opening);
    let sides = opening.issue_comparison(length_pair()).unwrap();
    land(&mut opening, &sides.left, reply_of("default-option"));
    let mut picked = option_inputs();
    picked.option_values = Some(BTreeMap::from([("unused".into(), "off".into())]));
    opening.set_preview(Some(picked));
    blank(&opening);
    assert_eq!(
        land(&mut opening, &sides.right, reply_of("selected-option")),
        PreviewLanded::Stale
    );
    blank(&opening);
    opening.set_preview(Some(option_inputs()));
    fresh_length_pair_compares(&mut opening);
}

#[test]
fn head_then_quick_session_then_head_retires_a_complete_pair() {
    let mut opening = ready(1, option_inputs());
    fresh_length_pair_compares(&mut opening);
    let before = opening.preview_freshness();
    opening.set_preview(Some(for_target(&option_inputs(), Target::QuickSession)));
    blank(&opening);
    opening.set_preview(Some(option_inputs()));
    blank(&opening);
    assert!(opening.preview_freshness() > before + 1);
    fresh_length_pair_compares(&mut opening);
}

#[test]
fn head_then_quick_session_then_head_retires_a_pair_with_one_side_pending() {
    let mut opening = ready(1, option_inputs());
    let sides = opening.issue_comparison(length_pair()).unwrap();
    land(&mut opening, &sides.left, reply_of("default-option"));
    opening.set_preview(Some(for_target(&option_inputs(), Target::QuickSession)));
    opening.set_preview(Some(option_inputs()));
    assert_eq!(
        land(&mut opening, &sides.right, reply_of("selected-option")),
        PreviewLanded::Stale
    );
    assert_eq!(
        land(&mut opening, &sides.left, reply_of("default-option")),
        PreviewLanded::Stale
    );
    blank(&opening);
    fresh_length_pair_compares(&mut opening);
}

#[test]
fn a_flat_draft_returning_to_the_same_text_retires_what_was_asked() {
    let mut opening = ready(1, option_inputs());
    let ticket = opening.issue_preview().unwrap();
    let mut other = option_inputs();
    other.draft = flat("head-target");
    opening.set_preview(Some(other));
    opening.set_preview(Some(option_inputs()));
    assert_eq!(
        land(&mut opening, &ticket, reply_of("default-option")),
        PreviewLanded::Stale
    );
    blank(&opening);
    fresh_length_pair_compares(&mut opening);
}

#[test]
fn setting_the_same_inputs_again_keeps_what_is_shown() {
    let mut opening = ready(1, option_inputs());
    fresh_length_pair_compares(&mut opening);
    let freshness = opening.preview_freshness();
    opening.set_preview(Some(option_inputs()));
    assert_eq!(opening.preview_freshness(), freshness);
    assert!(pair(&opening).compared().is_ok());
}

#[test]
fn another_computer_with_the_same_digest_shows_nothing_asked_on_the_first() {
    let stored = || {
        inputs(
            PreviewDraft::Stored(StoredPreview::of(Digest::parse(OLD_CLOSURE).unwrap())),
            sample_of("stored-closure", Target::Head),
        )
    };
    let mut opening = ready(1, stored());
    let ticket = opening.issue_preview().unwrap();
    let sides = opening.issue_comparison(length_pair()).unwrap();
    opening.switch_computer(pc(), 1);
    opening.set_preview(Some(stored()));
    assert_eq!(
        land(&mut opening, &ticket, reply_of("stored-closure")),
        PreviewLanded::Stale
    );
    assert_eq!(
        land(&mut opening, &sides.left, reply_of("stored-closure")),
        PreviewLanded::Stale
    );
    blank(&opening);
    let ticket = opening.issue_preview().unwrap();
    assert_eq!(
        land(&mut opening, &ticket, reply_of("stored-closure")),
        PreviewLanded::Shown
    );
}

#[test]
fn a_reconnection_retires_what_was_asked_over_the_old_connection() {
    let mut opening = ready(1, option_inputs());
    fresh_length_pair_compares(&mut opening);
    let sides = opening.issue_comparison(length_pair()).unwrap();
    land(&mut opening, &sides.left, reply_of("default-option"));
    opening.reconnect(2);
    blank(&opening);
    assert_eq!(
        land(&mut opening, &sides.right, reply_of("selected-option")),
        PreviewLanded::Stale
    );
    blank(&opening);
    fresh_length_pair_compares(&mut opening);
}

#[test]
fn an_old_openings_ticket_shows_nothing_in_a_new_one() {
    let mut first = ready(1, option_inputs());
    let ticket = first.issue_preview().unwrap();
    let sides = first.issue_comparison(length_pair()).unwrap();
    let freshness = first.preview_freshness();
    first.close();
    // The same freshness on a new opening: only the opening tells them apart.
    let mut second = ready(2, option_inputs());
    assert_eq!(second.preview_freshness(), freshness);
    assert_eq!(
        land(&mut second, &ticket, reply_of("default-option")),
        PreviewLanded::Stale
    );
    let own = second.issue_comparison(length_pair()).unwrap();
    assert_eq!(
        land(&mut second, &sides.left, reply_of("default-option")),
        PreviewLanded::Stale
    );
    assert_eq!(
        land(&mut second, &sides.right, reply_of("selected-option")),
        PreviewLanded::Stale
    );
    assert_eq!(second.shown_preview(), None);
    land(&mut second, &own.left, reply_of("default-option"));
    land(&mut second, &own.right, reply_of("selected-option"));
    assert!(pair(&second).compared().is_ok());
}

#[test]
fn a_new_installed_selection_retires_what_was_asked() {
    use crate::wire::persona_authoring::private::Installed;
    let selection = |revision: u64| InstalledSelection {
        revision,
        installed: vec![Installed {
            name: PackageName::parse("@acme/writer").unwrap(),
            kind: PackageKind::Persona,
            version: "1.0.0".into(),
        }],
    };
    let mut opening = ready(1, option_inputs());
    opening.set_installed(selection(1)).unwrap();
    fresh_length_pair_compares(&mut opening);
    let ticket = opening.issue_preview().unwrap();
    opening.set_installed(selection(2)).unwrap();
    blank(&opening);
    assert_eq!(
        land(&mut opening, &ticket, reply_of("default-option")),
        PreviewLanded::Stale
    );
    fresh_length_pair_compares(&mut opening);
    opening.clear_installed();
    blank(&opening);
}

// --- An edit's previews ------------------------------------------------------------------

fn sorter_slot() -> SlotReference {
    SlotReference {
        slug: Slug::parse("sorter").unwrap(),
        digest: Digest::parse(ALPHA).unwrap(),
    }
}

/// Made up: the sorter's v1 as `persona.read` gives it, declaring `tone`.
fn kept() -> Result<KeptVersion, Failure> {
    let reply = json!({"result": {
        "body": {
            "capabilities": [],
            "flows": [],
            "options": [{
                "default": "plain",
                "id": "tone",
                "title": "Tone",
                "values": [{"id": "plain", "title": "Plain"}, {"id": "warm", "title": "Warm"}],
            }],
            "prompt": "prompt.md",
            "skills": [],
        },
        "created_at_ms": 0,
        "digest": ALPHA,
        "edited_from": null,
        "extends": null,
        "forked_from": null,
        "latest": true,
        "lineage": "<lineage>",
        "message_tool_snapshot": {},
        "name": SORTER,
        "prompt": "Sort the inbox.\n",
        "requires": {"packages": {}},
        "summary": "Sorts the inbox.",
        "title": "Sorter",
        "updated_at_ms": 0,
        "version": 1,
    }});
    read_reply(&Digest::parse(ALPHA).unwrap(), Ok(&bytes(reply)))
}

/// An opening with the sorter read and loaded for editing.
fn loaded(owner: &WriteOwner) -> Opening {
    let mut opening = Opening::new(OpeningToken(1), mac(), 1);
    opening.select(Some(sorter_slot()));
    let read = opening.issue_read(owner).unwrap();
    assert_eq!(opening.read_landed(&read, kept()), Landed::Installed);
    opening
}

/// A preview of everything the typed edit saves.
fn edit_inputs(opening: &Opening) -> PreviewInputs {
    let stored = StoredPreview::edit(opening.loaded().unwrap(), opening.text().unwrap(), None);
    inputs(
        PreviewDraft::Stored(stored.unwrap()),
        sample_of("stored-closure", Target::Head),
    )
}

#[test]
fn typed_text_returning_to_the_same_words_retires_what_was_asked() {
    let owner = WriteOwner::new();
    let mut opening = loaded(&owner);
    opening.set_preview(Some(edit_inputs(&opening)));
    let ticket = opening.issue_preview().unwrap();
    let sides = opening.issue_comparison(length_pair()).unwrap();
    assert!(opening.edit(|text| text.prompt = "Sort the mail.\n".into()));
    assert!(opening.edit(|text| text.prompt = "Sort the inbox.\n".into()));
    let same = edit_inputs(&opening);
    assert_eq!(Some(&same), opening.preview_inputs());
    opening.set_preview(Some(same));
    for late in [&ticket, &sides.left, &sides.right] {
        assert_eq!(
            land(&mut opening, late, reply_of("stored-closure")),
            PreviewLanded::Stale
        );
    }
    blank(&opening);
    let ticket = opening.issue_preview().unwrap();
    assert_eq!(
        land(&mut opening, &ticket, reply_of("stored-closure")),
        PreviewLanded::Shown
    );
}
