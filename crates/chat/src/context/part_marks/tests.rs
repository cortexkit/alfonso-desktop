use super::super::{States, result_of, states};
use super::*;

const WRAPPED: &[u8] =
    include_bytes!("../../../../../fixtures/mc-app-read-samples-v26/states.json");
const BARE: &[u8] =
    include_bytes!("../../../../../fixtures/mc-app-read/context.states/part-refs-mode3.json");

fn message(recording: &[u8], id: &str) -> MessageState {
    let sample: serde_json::Value = serde_json::from_slice(recording).unwrap();
    let body = serde_json::to_vec(&sample["response"]).unwrap();
    let body = if sample["response"].get("result").is_some() {
        result_of(&body).unwrap()
    } else {
        body
    };
    let States::Ready { messages, .. } = states(&body).unwrap() else {
        panic!("expected a ready context states reply");
    };
    messages.into_iter().find(|m| m.message_id == id).unwrap()
}

#[test]
fn a_stamped_call_keeps_its_stage_and_uses_only_the_current_count() {
    let m = message(BARE, "m3");
    assert_eq!(
        m.call_mark(Some("prt_3a")),
        Some(CallMark {
            dropped: false,
            stamp: Some("queued"),
            tokens: None,
            not_sent: false,
        })
    );
}

#[test]
fn a_dropped_call_is_marked_even_when_its_message_is_raw() {
    let m = message(BARE, "m3");
    assert_eq!(m.state, State::Raw);
    assert_eq!(
        m.call_mark(Some("prt_3b")),
        Some(CallMark {
            dropped: true,
            stamp: None,
            tokens: None,
            not_sent: false,
        })
    );
}

#[test]
fn a_message_dropped_whole_marks_even_unnamed_or_unkeyed_parts() {
    let m = message(WRAPPED, "m3");
    for key in [Some("unnamed"), None] {
        assert_eq!(
            m.call_mark(key),
            Some(CallMark {
                dropped: true,
                stamp: None,
                tokens: None,
                not_sent: false,
            })
        );
        assert_eq!(m.dropped_reasoning(key), Some(DroppedReasoning::Unknown));
    }
    assert_eq!(
        m.call_mark(Some("p")).unwrap().tokens,
        Some(TokenCount {
            tokens: 0,
            estimated: false
        })
    );
}

#[test]
fn a_provider_figure_and_an_estimate_keep_their_source_distinction() {
    let mut m = message(WRAPPED, "m2");
    let figure = |m: &MessageState| m.call_mark(Some("tool")).unwrap().tokens;
    assert_eq!(
        figure(&m),
        Some(TokenCount {
            tokens: 700,
            estimated: false
        })
    );
    let tool = m
        .items
        .as_mut()
        .unwrap()
        .iter_mut()
        .find(|item| item.kind == "tool")
        .unwrap();
    tool.source = "estimate".into();
    tool.tokens = Some(1_200);
    assert_eq!(
        figure(&m),
        Some(TokenCount {
            tokens: 1_200,
            estimated: true
        })
    );
}

#[test]
fn a_part_magic_context_does_not_name_has_no_mark() {
    let mut m = message(WRAPPED, "m2");
    m.items.as_mut().unwrap()[0].part_ref = PartRef::ContentKey("opaque".into());
    for key in [Some("unnamed"), Some("opaque"), None] {
        assert_eq!(m.call_mark(key), None);
        assert_eq!(m.dropped_reasoning(key), None);
    }
    assert_eq!(m.dropped_reasoning(Some("reasoning-a")), None);
}

#[test]
fn dropped_reasoning_with_tokens_uses_them_before_bytes() {
    let mut m = message(WRAPPED, "m3");
    m.state = State::Raw;
    assert_eq!(
        m.dropped_reasoning(Some("p")),
        Some(DroppedReasoning::Tokens(3))
    );
}

#[test]
fn dropped_reasoning_with_bytes_only_uses_bytes() {
    let mut m = message(WRAPPED, "m3");
    m.dropped_parts[0].size.tokens = None;
    assert_eq!(
        m.dropped_reasoning(Some("p")),
        Some(DroppedReasoning::Bytes(12))
    );
}

#[test]
fn dropped_reasoning_with_neither_has_unknown_size() {
    let mut m = message(WRAPPED, "m3");
    m.state = State::Raw;
    m.dropped_parts[0].size.tokens = None;
    m.dropped_parts[0].size.bytes = None;
    assert_eq!(
        m.dropped_reasoning(Some("p")),
        Some(DroppedReasoning::Unknown)
    );
}

/// One message with two tool calls: one the host stored and never sent to
/// the model, as happens when a reply is cut after it asks for a tool, and
/// one that ran. Written in the shape Magic Context gives such parts; no
/// tagged sample holds one yet.
const CUT_REPLY: &[u8] = br#"{"response":{"result":{"as_of_ms":1,"compartments":[],
    "messages":[{"compartment_id":null,"dropped_parts":[],"items":[
        {"kind":"tool","not_sent":true,"part_ref":{"part_key":"never-ran"},
         "source":"counted","state":"live","tokens":0,"tool":"read"},
        {"kind":"tool","part_ref":{"part_key":"ran"},
         "source":"counted","state":"live","tokens":40,"tool":"read"}],
      "message_id":"cut","outside_reason":null,
      "parts":{"dropped":0,"stamped":0,"tagged":0},"split":null,
      "stamped_parts":[],"state":"raw"}],
    "moved_from_standalone":false,"op":"context.states","schema":1,
    "state":"ready","version":"v"}}}"#;

#[test]
fn a_call_the_model_never_saw_is_marked_and_one_without_the_member_is_not() {
    let m = message(CUT_REPLY, "cut");
    let never_ran = m.call_mark(Some("never-ran")).unwrap();
    assert!(never_ran.not_sent);
    assert!(!never_ran.dropped);
    assert_eq!(
        never_ran.tokens,
        Some(TokenCount {
            tokens: 0,
            estimated: false
        })
    );
    assert!(!m.call_mark(Some("ran")).unwrap().not_sent);
}
