//! Transport checks against the published complete-preview recordings. The
//! synthetic preview is not a test of what the mail service displays.

use super::*;
use crate::wire::consent::{Input, LIST_FEATURES, sandbox_escape};
use crate::wire::vault_answer::VaultAnswer;
use crate::wire::vault_approval::Authority;

const ROUTES: [(&str, &str); 3] = [
    ("phone.json", "phone"),
    ("paired-desktop.json", "paired_desktop"),
    ("local-desktop.json", "local_desktop"),
];

fn pinned_folder() -> std::path::PathBuf {
    folder().with_file_name("transient-preview-once-v1")
}

fn manifest() -> String {
    let bytes = std::fs::read(pinned_folder().join("SHA256SUMS")).unwrap();
    assert!(
        hex::encode(Sha256::digest(&bytes))
            == "beca936614abbe66010c44e329e5c92a4a97173af29c52bea46b71e04ef1a55b",
        "not the published SHA256SUMS"
    );
    String::from_utf8(bytes).unwrap()
}

fn pinned(name: &str, digest: &str) -> Vec<u8> {
    let bytes = std::fs::read(pinned_folder().join(name)).unwrap();
    assert!(
        hex::encode(Sha256::digest(&bytes)) == digest,
        "changed fixture: {name}"
    );
    bytes
}

fn recording(name: &str) -> Value {
    let manifest = manifest();
    let digest = manifest
        .lines()
        .filter_map(|line| line.split_once("  "))
        .find_map(|(digest, listed)| (listed == name).then_some(digest))
        .expect("recording listed in pinned manifest");
    serde_json::from_slice(&pinned(name, digest)).unwrap()
}

fn phone() -> Value {
    recording("phone.json")["new_reader"].take()
}

#[test]
fn complete_preview_recordings_match_the_pinned_bytes() {
    let manifest = manifest();
    let mut files = BTreeSet::new();
    for (digest, name) in manifest.lines().map(|line| line.split_once("  ").unwrap()) {
        assert!(files.insert(name.to_owned()), "duplicate manifest entry");
        pinned(name, digest);
    }
    assert_eq!(files.len(), 6);
    let actual: BTreeSet<_> = std::fs::read_dir(pinned_folder())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| !matches!(name.as_str(), "SHA256SUMS" | "PROVENANCE.md"))
        .collect();
    assert_eq!(files, actual);
}

fn changed(wire: &Value) -> Card {
    let Item::Changed { card, cursor, .. } = item(&body(wire)).unwrap() else {
        panic!("expected a changed card from the watch");
    };
    assert!(!cursor.is_null());
    *card
}

fn settled(raw: &Value, read: &Card, open: &Opened) {
    assert_eq!(read.state, "answered");
    assert!(raw.get("transientPreview").is_none());
    let options = raw["options"].as_array().unwrap();
    assert_eq!(options.len(), 2);
    assert!(options.iter().all(|option| option.get("once").is_none()));
    assert!(read.transient_preview.is_none());
    assert!(!open.one_activation(read, "send"));
    assert!(Hold::default().ask(read).is_none());
}

#[test]
fn both_reader_generations_list_get_watch_open_and_answer_on_all_three_routes() {
    let mut walked = 0;
    let (mut pending, mut settled_count) = (0, 0);
    for (name, route) in ROUTES {
        let file = recording(name);
        for (reader, complete) in [("new_reader", true), ("old_reader", false)] {
            let book = &file[reader];
            let features = if complete {
                json!([FEATURE, ONCE_FEATURE])
            } else {
                json!([FEATURE])
            };
            for step in [
                "list",
                "get",
                "watch",
                "preview_open",
                "approve",
                "settled_get",
            ] {
                let at = format!("{name} {reader} {step}");
                assert_eq!(book[step]["route"], route, "{at}");
                assert_eq!(book[step]["params"]["clientFeatures"], features, "{at}");
            }
            if complete {
                // The reader advertises other card families too. These two
                // entries are shared by list, get and watch.
                assert!(LIST_FEATURES.windows(2).any(|pair| json!(pair) == features));
            }

            let get = &book["get"]["reply"];
            let read = card(get).unwrap();
            assert!(
                read == card(&get["result"]).unwrap(),
                "wrapped and bare get disagree"
            );
            assert_eq!(read.state, "pending");
            let (listed, next, unreadable) = page(&body(&book["list"]["reply"])).unwrap();
            assert_eq!(listed.len(), 1);
            assert!(next.is_none() && unreadable.is_empty());
            let events = book["watch"]["items"].as_array().unwrap();
            assert_eq!(events.len(), 3);
            assert!(matches!(item(&body(&events[0])), Ok(Item::Reread)));

            let open_reply = &book["preview_open"]["reply"];
            let recorded_open = &book["preview_open"]["params"];
            let params = open_params(&read.id);
            assert_eq!(params.as_object().unwrap().len(), 2);
            assert_eq!(params["elicitationId"], recorded_open["elicitationId"]);
            assert_eq!(params["clientFeatures"], json!([FEATURE]));
            assert_eq!(recorded_open["clientFeatures"][0], FEATURE);
            let hold = holding(&read, &body(open_reply));
            let open = hold.get(&read).unwrap();
            let bare = opened(&read.id, &body(&open_reply["result"])).unwrap();
            assert_eq!((open.label(), open.bytes()), ("Email", 119));
            assert!(open.text() == bare.text && open.challenge() == bare.challenge);

            for read_back in [&read, &listed[0], &changed(&events[1])] {
                assert!(
                    read_back == &read,
                    "pending projections differ on {route} for {reader}"
                );
                assert!(read_back.can_grant());
                assert_eq!(
                    open.one_activation(read_back, "send"),
                    complete,
                    "{route} {reader}"
                );
                assert!(!open.one_activation(read_back, "deny"));
                assert!(AnswerRequest::new(read_back, "send", vec![]).is_err());
                assert!(AnswerRequest::previewed(read_back, "send", None).is_err());
                pending += 1;
            }
            let approve = &book["approve"];
            let built = AnswerRequest::previewed(&read, "send", Some(open)).unwrap();
            let (_, _, expected) = request(Op::ConsentAnswer, &approve["params"]);
            assert!(
                built.body() == expected,
                "answer bytes differ on {route} for {reader}"
            );
            let (outcome, answered_card) = answered(&body(&approve["reply"])).unwrap();
            assert_eq!(outcome, Answered::Taken);
            let get = &book["settled_get"]["reply"];
            for (raw, read_back) in [
                (&get["result"], card(get).unwrap()),
                (&events[2]["card"], changed(&events[2])),
                (
                    &approve["reply"]["result"]["elicitation"],
                    answered_card.unwrap(),
                ),
            ] {
                settled(raw, &read_back, open);
                settled_count += 1;
            }
            walked += 1;
        }
    }
    assert_eq!((walked, pending, settled_count), (6, 18, 18));
}

fn sibling() -> Value {
    json!({"id": "another", "label": "Another grant", "effect": "grant", "group": "danger"})
}

#[test]
fn only_the_marked_grant_skips_confirmation_and_the_device_check_still_applies() {
    let book = phone();
    let mut raw = book["get"]["reply"]["result"].clone();
    raw["options"][0]["id"] = json!("opaque-grant-id");
    let mut other = sibling();
    // Neither the old id, the label nor first position can select the shortcut.
    other["id"] = json!("send");
    other["label"] = raw["options"][0]["label"].clone();
    raw["options"].as_array_mut().unwrap().insert(0, other);
    raw["requirePresence"] = json!(true);
    let reply = body(&book["preview_open"]["reply"]);
    for marked in [true, false] {
        if !marked {
            raw["options"][1].as_object_mut().unwrap().remove("once");
        }
        let current = card(&raw).unwrap();
        let hold = holding(&current, &reply);
        let open = hold.get(&current).unwrap();
        assert_eq!(open.one_activation(&current, "opaque-grant-id"), marked);
        for choice in ["send", "deny", "no-such-choice"] {
            assert!(!open.one_activation(&current, choice), "{choice}");
        }
        for (choice, features) in [
            ("opaque-grant-id", json!([FEATURE, ONCE_FEATURE])),
            ("send", json!(["option-group", FEATURE, ONCE_FEATURE])),
        ] {
            assert!(AnswerRequest::previewed(&current, choice, None).is_err());
            let grant = AnswerRequest::previewed(&current, choice, Some(open)).unwrap();
            assert!(grant.presence, "{choice} lost its device check");
            let request: Value = serde_json::from_slice(grant.body()).unwrap();
            assert_eq!(request["params"]["clientFeatures"], features);
        }

        let mut blocked = current.clone();
        blocked.inputs.push(Input::Unsupported);
        assert!(!open.one_activation(&blocked, "opaque-grant-id"));
    }
}

#[test]
fn complete_card_decline_matches_the_recording_without_an_open() {
    let book = phone();
    let read = card(&book["get"]["reply"]).unwrap();
    let file = recording("decline.json");
    let step = &file["decline"];
    let decline = AnswerRequest::previewed(&read, "deny", None).unwrap();
    let (_, _, expected) = request(Op::ConsentAnswer, &step["params"]);
    assert!(
        decline.body() == expected,
        "decline request differs from the recording"
    );
    assert!(!decline.presence);
    let (outcome, settled) = answered(&body(&step["reply"])).unwrap();
    assert_eq!(outcome, Answered::Taken);
    let settled = settled.unwrap();
    assert_eq!(settled.state, "answered");
    assert!(settled.transient_preview.is_none());
}

fn assert_unreadable(raw: &Value, good_open: &Opened, case: &str) {
    let read = card(raw).unwrap();
    assert!(
        matches!(read.transient_preview, Some(Err(_))),
        "{case}: accepted marker"
    );
    assert!(!read.can_grant(), "{case}: grantable card");
    assert!(
        Hold::default().ask(&read).is_none(),
        "{case}: open requested"
    );
    for choice in ["send", "another", "also_send"] {
        assert!(!good_open.one_activation(&read, choice), "{case}: shortcut");
        assert!(
            AnswerRequest::new(&read, choice, vec![]).is_err(),
            "{case}: built a plain grant"
        );
        assert!(
            AnswerRequest::previewed(&read, choice, Some(good_open)).is_err(),
            "{case}: built a preview grant"
        );
    }
    for decline in [
        AnswerRequest::new(&read, "deny", vec![]).unwrap(),
        AnswerRequest::previewed(&read, "deny", Some(good_open)).unwrap(),
    ] {
        let request: Value = serde_json::from_slice(decline.body()).unwrap();
        assert_eq!(request["params"]["choiceId"], "deny", "{case}");
        assert!(
            request["params"].get("previewChallenge").is_none(),
            "{case}"
        );
    }
}

#[test]
fn published_malformed_declarations_fail_closed_as_reader_cards() {
    let book = phone();
    let raw = &book["get"]["reply"]["result"];
    let valid = card(raw).unwrap();
    let hold = holding(&valid, &body(&book["preview_open"]["reply"]));
    let open = hold.get(&valid).unwrap();
    let file = recording("filing-refusals.json");
    let refusals = file.as_object().unwrap();
    assert_eq!(refusals.len(), 10);
    let mut tested = 0;
    for (name, step) in refusals {
        assert_eq!(
            step["reply"]["error"]["code"],
            "elicitation_invalid_request"
        );
        if name == "forged_preview_complete" {
            // Only the request to file a card can carry this rejected field.
            continue;
        }
        let filing = &step["params"];
        let mut malformed = raw.clone();
        malformed["options"] = filing["options"].clone();
        malformed["options"].as_array_mut().unwrap().push(sibling());
        malformed["kind"] = filing["kind"].clone();
        // Carry only the public marker and the raw choices into the read.
        malformed
            .as_object_mut()
            .unwrap()
            .remove("transientPreview");
        if let Some(preview) = filing.get("transient_preview") {
            let mut marker = json!({"label": preview["label"], "bytes": 119});
            if let Some(complete) = preview.get("complete") {
                marker["complete"] = complete.clone();
            }
            malformed["transientPreview"] = marker;
        }
        assert_unreadable(&malformed, open, name);
        tested += 1;
    }
    assert_eq!(tested, 9);
}

#[test]
fn malformed_members_and_hidden_raw_choices_do_not_enable_a_grant() {
    let book = phone();
    let mut raw = book["get"]["reply"]["result"].clone();
    raw["options"].as_array_mut().unwrap().push(sibling());
    let valid = card(&raw).unwrap();
    let hold = holding(&valid, &body(&book["preview_open"]["reply"]));
    let open = hold.get(&valid).unwrap();
    assert!(open.one_activation(&valid, "send"));
    assert!(AnswerRequest::previewed(&valid, "another", Some(open)).is_ok());

    for (name, path, value) in [
        ("null preview", "/transientPreview", Value::Null),
        ("wrong preview type", "/transientPreview", json!(3)),
        ("zero bytes", "/transientPreview/bytes", json!(0)),
        ("null complete", "/transientPreview/complete", Value::Null),
        ("null once", "/options/0/once", Value::Null),
        ("wrong once type", "/options/0/once", json!("true")),
        ("null id", "/options/0/id", Value::Null),
        ("empty id", "/options/0/id", json!("")),
        ("non-string id", "/options/0/id", json!(7)),
        ("unknown effect", "/options/0/effect", json!("run")),
        ("settled but still marked", "/state", json!("answered")),
    ] {
        let mut malformed = raw.clone();
        *malformed.pointer_mut(path).unwrap() = value;
        assert_unreadable(&malformed, open, name);
    }
    for (index, field) in [(0, "id"), (0, "label"), (2, "id")] {
        let mut malformed = raw.clone();
        malformed["options"][index]
            .as_object_mut()
            .unwrap()
            .remove(field);
        assert_unreadable(&malformed, open, field);
    }
    let mut duplicated_grant = raw.clone();
    duplicated_grant["options"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "send", "effect": "grant"}));
    assert_unreadable(
        &duplicated_grant,
        open,
        "unique decline with a duplicated grant",
    );

    for hidden in [
        json!({"id": "hidden", "effect": "grant", "once": true}),
        json!({"label": "Missing identity", "effect": "grant", "once": true}),
    ] {
        let mut malformed = raw.clone();
        malformed["options"].as_array_mut().unwrap().push(hidden);
        let decoded = card(&malformed).unwrap();
        assert_eq!(
            decoded.options, valid.options,
            "hidden row changed decoded choices"
        );
        assert_unreadable(&malformed, open, "invalid choice hidden by filtering");
    }
    // Bad completeness is invalid even with no option declaring `once`.
    raw["options"][0].as_object_mut().unwrap().remove("once");
    raw["transientPreview"]["complete"] = json!(false);
    assert_unreadable(&raw, open, "false complete without a once option");
}

// Match the existing malformed marker on every version so the retry has to
// check the choice itself, rather than being refused for a changed marker.
fn malformed_with_decline() -> (Value, Hold, Card) {
    let book = phone();
    let mut raw = book["get"]["reply"]["result"].clone();
    let valid = card(&raw).unwrap();
    let hold = holding(&valid, &body(&book["preview_open"]["reply"]));
    raw["transientPreview"]["complete"] = json!(false);
    (raw, hold, valid)
}

fn ambiguous_declines(raw: &Value) -> impl Iterator<Item = (Card, &'static str)> + '_ {
    [
        ("first, labeled", true, true),
        ("last, labeled", false, true),
        ("first, no label", true, false),
        ("last, no label", false, false),
    ]
    .into_iter()
    .map(|(case, first, labeled)| {
        let mut raw = raw.clone();
        let mut duplicate = json!({"id": "deny", "effect": "grant"});
        if labeled {
            duplicate["label"] = json!("A grant");
        }
        let options = raw["options"].as_array_mut().unwrap();
        let index = if first { 0 } else { options.len() };
        options.insert(index, duplicate);
        (card(&raw).unwrap(), case)
    })
}

#[test]
fn ambiguous_decline_id_never_builds_an_answer() {
    let (raw, hold, valid) = malformed_with_decline();
    let open = hold.get(&valid).unwrap();
    let read = card(&raw).unwrap();
    assert!(AnswerRequest::new(&read, "deny", vec![]).is_ok());
    assert!(AnswerRequest::previewed(&read, "deny", Some(open)).is_ok());
    for (ambiguous, case) in ambiguous_declines(&raw) {
        assert!(
            AnswerRequest::new(&ambiguous, "deny", vec![]).is_err(),
            "{case}: a plain answer was built for an ambiguous choice id"
        );
        assert!(
            AnswerRequest::previewed(&ambiguous, "deny", Some(open)).is_err(),
            "{case}: a preview answer was built for an ambiguous choice id"
        );
    }
}

#[test]
fn ambiguous_decline_id_never_reuses_a_retained_answer() {
    let (raw, hold, valid) = malformed_with_decline();
    let open = hold.get(&valid).unwrap();
    let read = card(&raw).unwrap();
    let decline = Arc::new(AnswerRequest::previewed(&read, "deny", Some(open)).unwrap());
    let mut kept = AnswerRequests::default();
    kept.keep(&read, decline.clone()).unwrap();
    assert!(kept.get(&read, "deny").is_some());
    assert!(kept.previewed(&read, "deny", Some(open)).is_some());
    for (ambiguous, case) in ambiguous_declines(&raw) {
        assert!(
            kept.get(&ambiguous, "deny").is_none(),
            "{case}: retained plain answer"
        );
        assert!(
            kept.previewed(&ambiguous, "deny", Some(open)).is_none(),
            "{case}: retained preview answer"
        );
        assert!(
            kept.keep(&ambiguous, decline.clone()).is_err(),
            "{case}: accepted an old request for the ambiguous choice"
        );
    }
}

fn marked_command_record() -> Value {
    let book: Value =
        serde_json::from_slice(fixture_bytes!("sandbox-escape-v1/cases.json")).unwrap();
    let mut raw = book["desktop-get"]["reply"]["result"].clone();
    raw["transientPreview"] = json!({"label": "Preview", "bytes": 119, "complete": true});
    let options = raw["options"].as_array_mut().unwrap();
    options
        .iter_mut()
        .find(|option| option["id"] == sandbox_escape::Choice::RunOnce.id())
        .unwrap()["once"] = json!(true);
    raw
}

#[test]
fn ambiguous_command_decline_cannot_be_built_or_reused() {
    use sandbox_escape::Choice::Decline;

    let mut raw = marked_command_record();
    let read = card(&raw).unwrap();
    let now = read.expires_at.unwrap() - 1;
    let mut kept = AnswerRequests::default();
    let decline = AnswerRequest::command(&read, Decline, false, true, now, &kept).unwrap();
    kept.keep(&read, decline.clone()).unwrap();
    assert!(kept.get(&read, Decline.id()).is_some());

    for first in [true, false] {
        let mut duplicate = read.options[0].clone();
        duplicate.effect = "grant".into();
        let mut ambiguous = read.clone();
        let index = if first { 0 } else { ambiguous.options.len() };
        ambiguous.options.insert(index, duplicate);
        assert!(
            AnswerRequest::command(&ambiguous, Decline, false, true, now, &kept).is_err(),
            "a command answer was built or reused for an ambiguous choice id"
        );
        assert!(kept.get(&ambiguous, Decline.id()).is_none());
        assert!(kept.keep(&ambiguous, decline.clone()).is_err());
    }

    // Recorded command cards are stricter still: their raw options must
    // match the command's exact grant and decline choices before decoding.
    raw["options"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": Decline.id(), "effect": "grant"}));
    assert!(card(&raw).is_err());
}

fn assert_no_kept_choice(
    kept: &AnswerRequests,
    changed: &Card,
    choice: &str,
    open: Option<&Opened>,
    case: &str,
) {
    assert!(
        kept.get(changed, choice).is_none(),
        "{case}: get found an old answer"
    );
    assert!(
        kept.previewed(changed, choice, None).is_none(),
        "{case}: previewed found an old answer without an open"
    );
    assert!(
        kept.previewed(changed, choice, open).is_none(),
        "{case}: previewed found an old answer"
    );
    assert!(
        kept.picked(changed, choice, &Default::default()).is_none(),
        "{case}: picked found an old answer"
    );
}

fn deny_option(raw: &mut Value) -> &mut Value {
    raw["options"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|option| option["id"] == "deny")
        .unwrap()
}

#[test]
fn a_retained_preview_answer_cannot_cross_between_decline_and_grant() {
    let book = phone();
    let mut raw = book["get"]["reply"]["result"].clone();
    let declining = card(&raw).unwrap();
    let decline = Arc::new(AnswerRequest::previewed(&declining, "deny", None).unwrap());
    deny_option(&mut raw)["effect"] = json!("grant");
    let granting = card(&raw).unwrap();
    let hold = holding(&declining, &body(&book["preview_open"]["reply"]));
    let open = hold.get(&declining).unwrap();
    assert!(
        open.fits(&granting),
        "the choice replacement must keep the same preview version"
    );
    assert!(AnswerRequest::previewed(&granting, "deny", None).is_err());
    let grant = Arc::new(AnswerRequest::previewed(&granting, "deny", Some(open)).unwrap());

    for (name, old_card, old, changed, fresh) in [
        (
            "a decline was returned for a grant",
            &declining,
            &decline,
            &granting,
            &grant,
        ),
        (
            "a grant was returned for a decline",
            &granting,
            &grant,
            &declining,
            &decline,
        ),
    ] {
        let mut kept = AnswerRequests::default();
        kept.keep(old_card, old.clone()).unwrap();
        kept.retain_pending(&[(old_card.id.clone(), old_card.clone())].into());
        assert!(Arc::ptr_eq(
            &kept.previewed(old_card, "deny", Some(open)).unwrap(),
            old
        ));

        assert_no_kept_choice(&kept, changed, "deny", Some(open), name);
        assert!(
            kept.keep(changed, old.clone()).is_err(),
            "{name}: keep accepted the stale request"
        );

        // A watch can replace an option and then restore it under the same id.
        // A request from before either update must not reappear after both.
        kept.retain_pending(&[(changed.id.clone(), changed.clone())].into());
        kept.retain_pending(&[(old_card.id.clone(), old_card.clone())].into());
        assert_no_kept_choice(
            &kept,
            old_card,
            "deny",
            Some(open),
            "choice restored after replacement",
        );

        // Keep the new press even if the cached request has not yet been
        // retired by a watch.
        kept.keep(old_card, old.clone()).unwrap();
        assert!(Arc::ptr_eq(
            &kept.keep(changed, fresh.clone()).unwrap(),
            fresh
        ));
        assert!(Arc::ptr_eq(
            &kept.previewed(changed, "deny", Some(open)).unwrap(),
            fresh
        ));
    }
}

#[test]
fn same_id_preview_choice_with_changed_words_or_danger_needs_a_fresh_answer() {
    let raw = phone()["get"]["reply"]["result"].clone();
    let read = card(&raw).unwrap();
    let decline = Arc::new(AnswerRequest::previewed(&read, "deny", None).unwrap());
    let mut kept = AnswerRequests::default();
    kept.keep(&read, decline.clone()).unwrap();
    assert!(Arc::ptr_eq(&kept.get(&read, "deny").unwrap(), &decline));
    assert!(Arc::ptr_eq(
        &kept.picked(&read, "deny", &Default::default()).unwrap(),
        &decline
    ));

    for (field, replacement) in [
        ("label", json!("Cancel this request")),
        ("detail", json!("No action is taken")),
        ("group", json!("danger")),
    ] {
        let mut raw = raw.clone();
        deny_option(&mut raw)[field] = replacement;
        let changed = card(&raw).unwrap();
        assert_no_kept_choice(&kept, &changed, "deny", None, field);
        assert!(kept.keep(&changed, decline.clone()).is_err(), "{field}");
        let fresh = Arc::new(AnswerRequest::previewed(&changed, "deny", None).unwrap());
        if field != "group" {
            assert!(
                fresh.body() == decline.body(),
                "{field} alone changed answer bytes"
            );
        }
        assert!(
            Arc::ptr_eq(&kept.keep(&changed, fresh.clone()).unwrap(), &fresh),
            "{field}: keep replaced a fresh request with the cached one"
        );
        assert!(
            Arc::ptr_eq(&kept.get(&changed, "deny").unwrap(), &fresh),
            "{field}"
        );
        kept.keep(&read, decline.clone()).unwrap();
    }
}

#[test]
fn a_command_preview_answer_also_keeps_its_reviewed_choice() {
    use sandbox_escape::Choice::Decline;

    let read = card(&marked_command_record()).unwrap();
    let now = read.expires_at.unwrap() - 1;
    let mut kept = AnswerRequests::default();
    let decline = AnswerRequest::command(&read, Decline, false, true, now, &kept).unwrap();
    kept.keep(&read, decline.clone()).unwrap();
    assert!(Arc::ptr_eq(
        &kept.get(&read, Decline.id()).unwrap(),
        &decline
    ));

    // Keep the separate command review unchanged to isolate the choice check.
    let mut changed = read.clone();
    assert_eq!(changed.options[0].id, Decline.id());
    changed.options[0].detail = Some("Do not run the command".into());
    assert_no_kept_choice(
        &kept,
        &changed,
        Decline.id(),
        None,
        "changed command choice",
    );
    assert!(kept.keep(&changed, decline.clone()).is_err());
    let fresh = AnswerRequest::command(&changed, Decline, false, true, now, &kept).unwrap();
    assert!(!Arc::ptr_eq(&fresh, &decline));
    assert!(Arc::ptr_eq(
        &kept.keep(&changed, fresh.clone()).unwrap(),
        &fresh
    ));
}

#[test]
fn changing_preview_declarations_invalidates_opens_and_retained_answers() {
    let book = phone();
    let mut raw = book["get"]["reply"]["result"].clone();
    raw["options"].as_array_mut().unwrap().push(sibling());
    let original = card(&raw).unwrap();
    let reply = body(&book["preview_open"]["reply"]);
    let hold = holding(&original, &reply);
    let open = hold.get(&original).unwrap();
    assert!(open.one_activation(&original, "send"));
    let mut kept = AnswerRequests::default();
    let grant = Arc::new(AnswerRequest::previewed(&original, "send", Some(open)).unwrap());
    let decline = Arc::new(AnswerRequest::previewed(&original, "deny", None).unwrap());
    kept.keep(&original, grant.clone()).unwrap();
    kept.keep(&original, decline.clone()).unwrap();
    assert!(kept.get(&original, "deny").is_some());
    assert!(kept.previewed(&original, "send", Some(open)).is_some());

    // Keep label, bytes, round, filing time and all decoded choices the
    // same so only the preview declarations can invalidate the answer.
    for (name, complete, once) in [
        ("once moved to another grant", true, Some("another")),
        ("once removed", true, None),
        ("complete and once removed", false, None),
    ] {
        let mut changed = raw.clone();
        changed["options"][0]
            .as_object_mut()
            .unwrap()
            .remove("once");
        if once.is_some() {
            changed["options"][2]["once"] = json!(true);
        }
        if !complete {
            changed["transientPreview"]
                .as_object_mut()
                .unwrap()
                .remove("complete");
        }
        let current = card(&changed).unwrap();
        assert_eq!(current.options, original.options);
        assert!(!open.fits(&current), "{name}: old preview still fits");
        assert!(
            hold.get(&current).is_none(),
            "{name}: old preview still held"
        );
        assert!(!open.one_activation(&current, "send"), "{name}");
        assert!(!open.one_activation(&current, "another"), "{name}");
        assert!(
            AnswerRequest::previewed(&current, "send", Some(open)).is_err(),
            "{name}"
        );
        assert!(
            kept.previewed(&current, "send", Some(open)).is_none(),
            "{name}"
        );
        assert!(kept.get(&current, "deny").is_none(), "{name}");
        assert!(kept.keep(&current, grant.clone()).is_err(), "{name}");
        assert!(kept.keep(&current, decline.clone()).is_err(), "{name}");

        let mut opening = Hold::default();
        let ticket = opening.ask(&original).unwrap();
        assert!(
            !opening.receive(
                &ticket,
                Some(&current),
                opened(&current.id, &reply).unwrap()
            ),
            "{name}"
        );
        let fresh = holding(&current, &reply);
        let new_open = fresh.get(&current).unwrap();
        assert!(!new_open.one_activation(&current, "send"), "{name}");
        assert_eq!(
            new_open.one_activation(&current, "another"),
            once.is_some(),
            "{name}"
        );
    }
}

#[test]
fn malformed_preview_on_a_special_card_leaves_only_the_decline_builder() {
    use sandbox_escape::Choice::{Decline, RunOnce};

    let book: Value =
        serde_json::from_slice(fixture_bytes!("sandbox-escape-v1/cases.json")).unwrap();
    let mut raw = book["desktop-get"]["reply"]["result"].clone();
    let good = card(&raw).unwrap();
    let now = good.expires_at.unwrap() - 1;
    let kept = AnswerRequests::default();
    assert!(AnswerRequest::command(&good, RunOnce, false, true, now, &kept).is_ok());
    raw["transientPreview"] = json!({"label": "Preview", "bytes": 119, "complete": true});
    let once = raw["options"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|option| option["id"] == RunOnce.id())
        .unwrap();
    once["once"] = json!(true);
    let bad = card(&raw).unwrap();
    assert!(matches!(bad.transient_preview, Some(Err(_))));
    assert_eq!(bad.options.len(), 1);
    assert_eq!(bad.options[0].id, Decline.id());
    assert!(
        AnswerRequest::command(&bad, RunOnce, false, true, now, &kept).is_err(),
        "built a command grant on a malformed preview"
    );
    assert!(AnswerRequest::command(&bad, Decline, false, true, now, &kept).is_ok());

    let list: Value = serde_json::from_slice(fixture_bytes!(
        "desktop-vault-cards-v1/desktop-list-pending-reply.json"
    ))
    .unwrap();
    let mut raw = list["result"]["records"][0].clone();
    let grant = |card: &Card| {
        VaultAnswer::new(
            card,
            "allow",
            &["01HF7YAT000000000000000001".to_owned()],
            Some(crate::wire::vault_approval::Duration::Once),
            card.created_at,
            &Authority::Confirm("00000000000000000000000000000011".into()),
        )
    };
    let good = card(&raw).unwrap();
    assert_eq!(good.kind, "secret_use");
    assert!(grant(&good).is_ok());
    let once = raw["options"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|option| option["id"] == "allow")
        .unwrap();
    once["once"] = json!(true);
    let bad = card(&raw).unwrap();
    assert!(matches!(bad.transient_preview, Some(Err(_))));
    assert_eq!(bad.options.len(), 1);
    assert_eq!(bad.options[0].effect, "decline");
    assert!(
        grant(&bad).is_err(),
        "built a vault grant on a malformed preview"
    );
    assert!(AnswerRequest::new(&bad, &bad.options[0].id, vec![]).is_ok());
}

#[test]
fn complete_preview_secrets_stay_out_of_debug_and_diagnostics() {
    let book = phone();
    let file = &book["preview_open"]["reply"]["result"];
    let text = file["text"].as_str().unwrap();
    let challenge = file["challenge"].as_str().unwrap();
    let digest = book["requester_get"]["reply"]["result"]["preview_digest"]
        .as_str()
        .unwrap();
    let mut raw = book["get"]["reply"]["result"].clone();
    let valid = card(&raw).unwrap();
    let reply = body(file);
    let hold = holding(&valid, &reply);
    let mut debug = Vec::new();
    let lines = crate::log::capture(|| {
        debug.push(format!("{valid:?} {hold:?}"));
        let mut wrong = valid.clone();
        wrong.id = "another-card".into();
        let mut fresh = Hold::default();
        let ticket = fresh.ask(&valid).unwrap();
        assert!(!fresh.receive(&ticket, Some(&wrong), opened(&valid.id, &reply).unwrap()));
        debug.push(format!("{ticket:?}"));
        for secret in [text, challenge, digest] {
            raw["transientPreview"]["complete"] = json!(secret);
            let bad = card(&raw).unwrap();
            debug.push(format!("{bad:?}"));
            let err = AnswerRequest::previewed(&bad, "send", hold.get(&valid))
                .err()
                .unwrap();
            debug.push(err);
        }
    });
    assert!(lines.iter().any(|line| line.contains("didn't match")));
    for line in debug.iter().chain(&lines) {
        for secret in text
            .split(['\n', '\t', '"', '\\'])
            .filter(|part| part.len() > 8)
            .chain([text, challenge, digest])
        {
            assert!(
                !line.contains(secret),
                "a preview secret reached Debug or diagnostics"
            );
        }
    }
}

/// On an email's card only the answer that lasts asks for the person's
/// check, on both desktop routes, and it alone declares that this app knows
/// such an answer. A reader that doesn't is never offered it.
#[test]
fn a_choice_with_its_own_check_runs_it_and_declares_it() {
    let folder = pinned_folder().with_file_name("option-presence-v1");
    for name in ["local-desktop.json", "paired-desktop.json"] {
        let bytes = std::fs::read(folder.join(name)).unwrap();
        let file: Value = serde_json::from_slice(&bytes).unwrap();
        let declared = &file["list"]["params"]["clientFeatures"];
        for feature in declared.as_array().unwrap() {
            assert!(
                LIST_FEATURES.contains(&feature.as_str().unwrap()),
                "{feature}"
            );
        }
        let read = card(&file["get"]["reply"]).unwrap();
        let checks: Vec<(&str, bool)> = read
            .options
            .iter()
            .map(|option| (option.id.as_str(), read.runs_check(option)))
            .collect();
        assert_eq!(
            checks,
            [("approve", false), ("always_exact", true), ("deny", false)],
            "{name}"
        );
        for option in &read.options {
            let mut features = vec![FEATURE, ONCE_FEATURE];
            features.extend(option.check.then_some(OPTION_CHECK_FEATURE));
            assert_eq!(answer_features(&read, option), features, "{name}");
        }
        assert_eq!(
            json!(answer_features(&read, &read.options[1])),
            file["answer"]["params"]["clientFeatures"],
            "{name}"
        );
        let old = card(&file["old_reader_get"]["reply"]).unwrap();
        assert_eq!(old.options.len(), 2, "{name}");
    }
}

/// What Approvals serves for the Gmail card that Service Connections files.
fn served(name: &str) -> Value {
    let path = pinned_folder()
        .with_file_name("gmail-send-card-served-v2-pretag")
        .join(name);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// The answers a card offers, and which of them ask for the person's check.
fn offered(read: &Card) -> Vec<(&str, &str, bool)> {
    read.options
        .iter()
        .map(|option| {
            (
                option.id.as_str(),
                option.label.as_str(),
                read.runs_check(option),
            )
        })
        .collect()
}

#[test]
fn a_gmail_send_offers_its_three_answers_and_checks_only_the_lasting_one() {
    let lasting = "Always allow emails to zoe@example.com";
    for name in ["local-desktop", "paired-desktop"] {
        let file = served(&format!("always-allow-{name}-get.json"));
        let read = card(&file["reply"]).unwrap();
        assert_eq!(read.prompt, "Send this email with Gmail?", "{name}");
        assert_eq!(
            offered(&read),
            [
                ("approve", "Send", false),
                ("always_exact", lasting, true),
                ("deny", "Don't send", false),
            ],
            "{name}"
        );
        assert!(read.can_grant(), "{name}");
    }
    let older = served("always-allow-phone-get-without-option-presence.json");
    assert_eq!(
        offered(&card(&older["reply"]).unwrap()),
        [("approve", "Send", false), ("deny", "Don't send", false)]
    );
}

/// The answers as this app sends them are the recorded ones, and what comes
/// back says which one was taken.
#[test]
fn a_gmail_sends_lasting_answer_is_the_one_the_service_recorded() {
    let read = card(&served("always-allow-local-desktop-get.json")["reply"]).unwrap();
    let hold = holding(
        &read,
        &body(&served("always-allow-phone-preview-open.json")["reply"]),
    );
    let open = hold.get(&read).unwrap();
    assert!(open.one_activation(&read, "approve"));
    let recorded = served("always-allow-local-desktop-answer.json");
    let built = AnswerRequest::previewed(&read, "always_exact", Some(open)).unwrap();
    let (_, _, expected) = request(Op::ConsentAnswer, &recorded["params"]);
    assert!(built.body() == expected, "answer bytes differ");
    let (outcome, taken) = answered(&body(&recorded["reply"])).unwrap();
    assert_eq!(outcome, Answered::Taken);
    let taken = taken.unwrap();
    assert_eq!(taken.state, "answered");
    assert_eq!(taken.options.len(), 3, "a settled card names all three");

    let refused = served("always-allow-phone-answer-unverified.json");
    let (outcome, again) = answered(&body(&refused["reply"])).unwrap();
    assert_ne!(outcome, Answered::Taken);
    assert_eq!(again.unwrap().state, "pending", "the card can be answered");
}

/// With nobody in Cc and Bcc the preview leaves both lines out, and a card
/// for a paired computer's Fonso keeps the sentence Approvals wrote.
#[test]
fn a_gmail_preview_and_a_paired_computers_card_read_as_served() {
    let read = card(&served("single-recipient-local-desktop-get.json")["reply"]).unwrap();
    let hold = holding(
        &read,
        &body(&served("single-recipient-phone-preview-open.json")["reply"]),
    );
    let text = hold.get(&read).unwrap().text().to_owned();
    assert_eq!(
        text,
        "From: fixture@example.test\nTo: zoe@example.com\nSubject: Status\n\nFirst line.\nSecond line."
    );

    let read = card(&served("federated-local-desktop-get.json")["reply"]).unwrap();
    assert!(read.prompt.contains("Juniper"), "{}", read.prompt);
    assert_eq!(
        offered(&read),
        [("approve", "Send", false), ("deny", "Don't send", false)]
    );
}
