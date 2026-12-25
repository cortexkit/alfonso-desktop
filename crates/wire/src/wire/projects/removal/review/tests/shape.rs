//! Replies that are not a review object of the expected shape at all.

use super::*;

fn mc_body(body: &[u8]) -> Result<Review, Error> {
    decode(Owner::MagicContext, body, MC_COMPUTER)
}

/// Decode Magic Context's sharing-off text after replacing its first `from`.
fn mc_edited(from: &str, to: &str) -> Result<Review, Error> {
    let text = mc_text("sharing-off");
    assert!(text.contains(from), "{from}");
    mc_body(text.replacen(from, to, 1).as_bytes())
}

#[test]
fn only_a_wrapped_result_object_is_read() {
    let bare = serde_json::to_vec(&mc_reply("sharing-off")["result"]).unwrap();
    assert_eq!(mc_body(&bare), Err(Error::Unreadable));
    for body in [
        "",
        "not json",
        "null",
        "[]",
        "{}",
        r#"{"result": null}"#,
        r#"{"result": "review"}"#,
    ] {
        assert_eq!(mc_body(body.as_bytes()), Err(Error::Unreadable), "{body}");
    }
    let mut extra = mc_reply("sharing-off");
    extra["error"] = json!(null);
    assert_eq!(mc(&extra), Err(Error::Unreadable));
}

#[test]
fn positional_arrays_are_not_objects() {
    let mut reply = mc_reply("empty");
    let r = &reply["result"];
    let positional = json!([
        r["computer"],
        r["review_id"],
        r["review_digest"],
        r["created_at_ms"],
        r["expires_at_ms"],
        r["groups"],
    ]);
    reply["result"] = positional;
    assert_eq!(mc(&reply), Err(Error::Unreadable), "result");

    assert_eq!(
        mc_with(
            "sharing-off",
            |r| *group(r, "notes") =
                json!(["notes", "2 project notes", "this_computer", {"notes": 2}])
        ),
        Err(Error::Unreadable),
        "group"
    );
    assert_eq!(
        mc_with("sharing-off", |r| group(r, "notes")["counts"] = json!([2])),
        Err(Error::Unreadable),
        "counts"
    );
    assert_eq!(
        mc_with(
            "sharing-on",
            |r| group(r, "memories_shared")["shared_view"] = json!([
                1,
                "73c888ba15d393fd8439e78336fbf00af5c7baf565d1a5f85d967bf3b3213139",
                42
            ])
        ),
        Err(Error::Unreadable),
        "shared view"
    );
    assert_eq!(
        mc_with("sharing-off", |r| group(r, "chats")["chats"][1] =
            json!(["opencode2", "thalamus-harness", "s"])),
        Err(Error::Unreadable),
        "chat"
    );
    assert_eq!(
        ac_with(|r| r["held"] = json!([1, 2])),
        Err(Error::Unreadable),
        "held"
    );
    assert_eq!(
        mc_with("sharing-off", |r| r["groups"] = json!({"notes": {}})),
        Err(Error::Unreadable),
        "groups"
    );
}

#[test]
fn a_member_given_twice_is_refused() {
    for (from, to) in [
        (
            r#""sharing": "off""#,
            r#""sharing": "off", "sharing": "off""#,
        ),
        (
            r#""created_at_ms": 1800000000000,"#,
            r#""created_at_ms": 1800000000000, "created_at_ms": 1800000000000,"#,
        ),
        (
            r#""group": "notes","#,
            r#""group": "notes", "group": "notes","#,
        ),
        (r#""notes": 2"#, r#""notes": 2, "notes": 2"#),
        (
            r#""not_synced": 1,"#,
            r#""not_synced": 1, "not_synced": 1,"#,
        ),
        (
            r#""session_id": "legacy""#,
            r#""session_id": "legacy", "session_id": "legacy""#,
        ),
        (
            r#""runner": "thalamus-harness","#,
            r#""runner": "thalamus-harness", "runner": "thalamus-harness","#,
        ),
    ] {
        assert_eq!(mc_edited(from, to), Err(Error::Unreadable), "{to}");
    }
    let text = String::from_utf8(serde_json::to_vec_pretty(&ac_reply("review.json")).unwrap())
        .unwrap()
        .replacen(
            r#""worker_chats": 2"#,
            r#""worker_chats": 2, "worker_chats": 2"#,
            1,
        );
    assert_eq!(
        decode(Owner::AgentCoordination, text.as_bytes(), AC_COMPUTER),
        Err(Error::Unreadable)
    );
}

#[test]
fn null_is_not_an_omitted_member() {
    assert_eq!(
        ac_with(|r| r["held"] = json!(null)),
        Err(Error::Unreadable),
        "held"
    );
    assert_eq!(
        mc_with("sharing-off", |r| r["sharing"] = json!(null)),
        Err(Error::Unreadable),
        "sharing"
    );
    for (id, member) in [
        ("notes", "shared_view"),
        ("notes", "chats"),
        ("memories_shared", "shared_view"),
        ("chats", "chats"),
    ] {
        assert_eq!(
            mc_with("sharing-on", |r| group(r, id)[member] = json!(null)),
            Err(Error::Unreadable),
            "{id} {member}"
        );
    }
    assert_eq!(
        mc_with("sharing-on", |r| group(r, "chats")["chats"][0]["runner"] =
            json!(null)),
        Err(Error::Unreadable),
        "runner"
    );
    assert_eq!(
        mc_with(
            "sharing-on",
            |r| group(r, "memories_local")["counts"]["not_synced"] = json!(null)
        ),
        Err(Error::Unreadable),
        "not_synced"
    );
    for member in ["computer", "review_id", "review_digest", "groups"] {
        assert_eq!(
            mc_with("sharing-on", |r| r[member] = json!(null)),
            Err(Error::Unreadable),
            "{member}"
        );
    }
    assert_eq!(
        mc_with("sharing-on", |r| group(r, "notes")["label"] = json!(null)),
        Err(Error::Unreadable),
        "label"
    );
}

#[test]
fn a_required_member_left_out_is_refused() {
    for member in [
        "computer",
        "review_id",
        "review_digest",
        "created_at_ms",
        "expires_at_ms",
        "groups",
    ] {
        assert_eq!(
            mc_with("sharing-on", |r| {
                r.as_object_mut().unwrap().remove(member);
            }),
            Err(Error::Unreadable),
            "{member}"
        );
    }
    for member in ["group", "label", "scope", "counts"] {
        assert_eq!(
            mc_with("sharing-on", |r| {
                group(r, "notes").as_object_mut().unwrap().remove(member);
            }),
            Err(Error::Unreadable),
            "{member}"
        );
    }
    for member in ["count", "ids_digest", "synced_through"] {
        assert_eq!(
            mc_with("sharing-on", |r| {
                group(r, "memories_shared")["shared_view"]
                    .as_object_mut()
                    .unwrap()
                    .remove(member);
            }),
            Err(Error::Unreadable),
            "{member}"
        );
    }
    for member in ["quick_sessions", "worker_chats"] {
        assert_eq!(
            ac_with(|r| {
                r["held"].as_object_mut().unwrap().remove(member);
            }),
            Err(Error::Unreadable),
            "{member}"
        );
    }
}

#[test]
fn an_unknown_member_is_refused() {
    assert_eq!(
        mc_with("sharing-on", |r| r["note"] = json!("x")),
        Err(Error::Unreadable),
        "result"
    );
    assert_eq!(
        mc_with("sharing-on", |r| group(r, "notes")["selected"] =
            json!(true)),
        Err(Error::Unreadable),
        "group"
    );
    assert_eq!(
        mc_with("sharing-on", |r| group(r, "memories_shared")["shared_view"]
            ["ids"] = json!([])),
        Err(Error::Unreadable),
        "shared view"
    );
    assert_eq!(
        mc_with("sharing-on", |r| group(r, "chats")["chats"][0]["title"] =
            json!("x")),
        Err(Error::Unreadable),
        "chat"
    );
    assert_eq!(
        ac_with(|r| r["held"]["running"] = json!(1)),
        Err(Error::Unreadable),
        "held"
    );
}
