use super::*;
use serde_json::json;
use sha2::{Digest, Sha256};

macro_rules! sample {
    ($name:literal) => {
        include_str!(concat!(
            "../../../../../fixtures/peer-thread-vectors-v2/",
            $name
        ))
    };
}

const SUMS: &str = sample!("SHA256SUMS");
const FIRST: &str = sample!("first-page.json");
const NEXT: &str = sample!("next-page.json");
const TWO_WAY: &str = sample!("two-way.json");
const AROUND: &str = sample!("around-page.json");
const AROUND_NEXT: &str = sample!("around-next-page.json");
const AROUND_NEWER: &str = sample!("around-newer-page.json");

fn vector(sample: &str) -> Value {
    serde_json::from_str(sample).unwrap()
}

fn reply(sample: &str) -> Result<Page, Failure> {
    decode(vector(sample)["reply"].to_string().as_bytes())
}

#[test]
fn pinned_peer_samples_decode_and_match_sha256sums() {
    fn check_hash(name: &str, sample: &str) {
        let hash = SUMS
            .lines()
            .find_map(|line| line.split_once("  ").filter(|(_, path)| *path == name));
        assert_eq!(
            Some(hex::encode(Sha256::digest(sample))),
            hash.map(|(sum, _)| sum.to_owned()),
            "checksum of {name}"
        );
    }
    let pages = [
        (
            "unknown-agent.json",
            sample!("unknown-agent.json"),
            0,
            false,
            false,
        ),
        ("first-page.json", FIRST, 5, true, false),
        ("next-page.json", NEXT, 2, false, false),
        ("two-way.json", TWO_WAY, 7, false, false),
        ("around-page.json", AROUND, 3, true, true),
        ("around-next-page.json", AROUND_NEXT, 1, false, false),
        ("around-newer-page.json", AROUND_NEWER, 2, false, true),
        (
            "around-newest.json",
            sample!("around-newest.json"),
            3,
            true,
            false,
        ),
    ];
    let refusals = [
        (
            "refused-unknown-around.json",
            sample!("refused-unknown-around.json"),
            "not_found",
        ),
        (
            "refused-discarded-around.json",
            sample!("refused-discarded-around.json"),
            "not_found",
        ),
        (
            "refused-around-outside-pair.json",
            sample!("refused-around-outside-pair.json"),
            "invalid_request",
        ),
        (
            "refused-around-with-before.json",
            sample!("refused-around-with-before.json"),
            "invalid_request",
        ),
        (
            "refused-cursor-direction.json",
            sample!("refused-cursor-direction.json"),
            "invalid_request",
        ),
        (
            "refused-non-operator.json",
            sample!("refused-non-operator.json"),
            "operator_carrier_required",
        ),
    ];
    assert_eq!(SUMS.lines().count(), pages.len() + refusals.len());
    for (name, sample, count, older, later) in pages {
        check_hash(name, sample);
        let page = reply(sample).unwrap_or_else(|error| panic!("{name}: {error:?}"));
        assert_eq!(page.messages.len(), count, "message count in {name}");
        assert_eq!(page.next.is_some(), older, "older cursor in {name}");
        assert_eq!(page.newer.is_some(), later, "later cursor in {name}");
    }
    for (name, sample, code) in refusals {
        check_hash(name, sample);
        assert_eq!(
            reply(sample),
            Err(Failure::Refused(Refusal {
                code: code.into(),
                message: vector(sample)["reply"]["message"].as_str().unwrap().into(),
            })),
            "refusal in {name}"
        );
    }
}

#[test]
fn peer_cursors_continue_in_their_own_direction() {
    let first = reply(FIRST).unwrap();
    let next = reply(NEXT).unwrap();
    assert_eq!(
        first.next.as_deref(),
        vector(NEXT)["request"]["params"]["before"].as_str()
    );
    assert!(next.next.is_none());
    let around = reply(AROUND).unwrap();
    assert_eq!(
        around.next.as_deref(),
        vector(AROUND_NEXT)["request"]["params"]["before"].as_str()
    );
    assert_eq!(
        around.newer.as_deref(),
        vector(AROUND_NEWER)["request"]["params"]["after"].as_str()
    );
    let all = reply(TWO_WAY).unwrap().messages;
    assert_eq!(
        first
            .messages
            .into_iter()
            .chain(next.messages)
            .collect::<Vec<_>>(),
        all
    );
    assert_eq!(all[3].from_agent_id, "agent_b");
    assert_eq!(all[3].to_agent_id, "agent_a");
    assert!(!all[3].read);
    assert_eq!(all[3].read_at, None);
    assert_eq!(all[3].urgency, Urgency::Medium);
    assert_eq!(all[4].from_agent_id, "agent_a");
    assert_eq!(all[4].body, "I marked the detour on the map, Robin.");
    assert_eq!(all[4].sent_at, 2000);
    assert!(all[4].read);
    assert_eq!(all[4].read_at, Some(2100));
    assert_eq!(all[4].reply_to_id.as_deref(), Some("pm_02"));
    assert_eq!(all[4].urgency, Urgency::High);
    assert_eq!(all[5].urgency, Urgency::Low);
}

#[test]
fn unreadable_peer_message_is_skipped_and_the_rest_show() {
    let mut v = vector(TWO_WAY);
    v["reply"]["result"]["messages"][1]["body"] = json!(false);
    let page = decode(v["reply"].to_string().as_bytes()).unwrap();
    assert_eq!(
        page.messages
            .iter()
            .map(|m| m.id.as_str())
            .collect::<Vec<_>>(),
        ["pm_07", "pm_05", "pm_04", "pm_03", "pm_02", "pm_01"]
    );
}

#[test]
fn peer_urgency_keeps_an_unknown_word_distinct_from_the_old_reply_default() {
    let mut v = vector(AROUND);
    let messages = v["reply"]["result"]["messages"].as_array_mut().unwrap();
    messages[1]["urgency"] = json!("future-word");
    messages[2].as_object_mut().unwrap().remove("urgency");
    let page = decode(v["reply"].to_string().as_bytes()).unwrap();
    assert_eq!(page.messages[1].urgency, Urgency::Unknown);
    assert_eq!(page.messages[2].urgency, Urgency::Medium);
}

#[test]
fn other_peer_refusal_codes_are_preserved() {
    for code in ["invalid_request", "future_code"] {
        let reply = json!({"code": code, "message": "No such cursor"});
        assert_eq!(
            decode(reply.to_string().as_bytes()),
            Err(Failure::Refused(Refusal {
                code: code.into(),
                message: "No such cursor".into(),
            }))
        );
    }
}

#[test]
fn a_page_outside_its_result_wrapper_is_not_read() {
    let bare = vector(TWO_WAY)["reply"]["result"].clone();
    assert!(bare["messages"].is_array(), "the sample holds a page");
    assert!(matches!(
        decode(bare.to_string().as_bytes()),
        Err(Failure::Unreadable(_))
    ));
}

#[test]
fn peer_requests_use_the_local_operator_route_and_omit_missing_fields() {
    assert_eq!(
        Op::CorePeerThread.reach(),
        super::super::Reach::ThisComputer
    );
    assert_eq!(
        serde_json::to_value(Request {
            agent_a: "agent_a",
            agent_b: "agent_b",
            position: None,
            limit: None,
        })
        .unwrap(),
        vector(TWO_WAY)["request"]["params"]
    );
    for (sample, key) in [
        (AROUND, "around"),
        (NEXT, "before"),
        (AROUND_NEWER, "after"),
    ] {
        let request = vector(sample)["request"]["params"].clone();
        let value = request[key].as_str().unwrap();
        let position = match key {
            "around" => Position::Around(value),
            "before" => Position::Before(value),
            "after" => Position::After(value),
            _ => unreachable!(),
        };
        assert_eq!(
            serde_json::to_value(Request {
                agent_a: request["agent_a"].as_str().unwrap(),
                agent_b: request["agent_b"].as_str().unwrap(),
                position: Some(position),
                limit: Some(request["limit"].as_u64().unwrap().try_into().unwrap()),
            })
            .unwrap(),
            request
        );
    }
}
