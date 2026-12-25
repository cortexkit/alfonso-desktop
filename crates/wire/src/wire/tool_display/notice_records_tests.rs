use super::{tests::tree_json, *};
use crate::wire::{
    notices::{self, Location},
    request,
    transcript::{Readable, Transcript, Transcripts, Update, cache, page},
    wake,
};
use std::time::Instant;

fn sample(name: &str) -> Vec<u8> {
    std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/phone-reader-notice-records-v6")
            .join(format!("{name}.json")),
    )
    .unwrap()
}

fn value(name: &str) -> Value {
    serde_json::from_slice(&sample(name)).unwrap()
}

fn key() -> Key {
    ("opencode2".into(), "ses_head".into())
}

fn staged(accept: bool) -> Transcripts {
    let mut chats = Transcripts::with_notice_records(accept);
    chats.apply_test(&key(), Update::Readable(Readable::Ready));
    chats.apply_test(&key(), Update::Page(page(&sample("01-page")).unwrap()));
    chats
}

fn held() -> Transcripts {
    let now = Instant::now();
    let mut chats = staged(true);
    let asked = chats.begin_wakes(&key(), now).unwrap();
    let reply = wake::decode_records(&sample("02-wake-records-with-notices")).unwrap();
    chats.apply_wakes(&key(), &asked, Ok(reply), now);
    let calls = ["ck_one".into()];
    let reply = notices::decode(&sample("04-notices-riding")).unwrap();
    chats.begin_notices(&key(), &calls);
    chats.apply_notices(&key(), &calls, Ok(reply));
    chats
}

fn record<'a>(held: &'a Transcript, id: &str) -> Option<&'a NoticeRecord> {
    held.notice_records.get(id).and_then(Option::as_ref)
}

fn assert_request(op: Op, params: &Value, name: &str) {
    let (_, _, bytes) = request(op, params);
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap(),
        value(name)
    );
}

fn pointed_sample(name: &str) -> Vec<u8> {
    std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/phone-reader-wake-notice-record-v2")
            .join(format!("{name}.json")),
    )
    .unwrap()
}

fn pointed_value(name: &str) -> Value {
    serde_json::from_slice(&pointed_sample(name)).unwrap()
}

fn pointed_key() -> Key {
    ("opencode2".into(), "ses_aft_notice_samples".into())
}

fn pointed_chat(reply: &[u8]) -> Transcripts {
    let key = pointed_key();
    let now = Instant::now();
    let mut chats = Transcripts::with_notice_records(true);
    chats.apply_test(&key, Update::Readable(Readable::Ready));
    chats.apply_test(
        &key,
        Update::Page(page(&pointed_sample("01-page")).unwrap()),
    );
    let asked = chats.begin_wakes(&key, now).unwrap();
    assert_eq!(
        asked.message_ids,
        ["msg_2", "msg_3", "msg_4", "msg_5", "msg_6", "msg_7"]
    );
    chats.apply_wakes(&key, &asked, Ok(wake::decode_records(reply).unwrap()), now);
    chats
}

#[test]
fn wake_notice_records_keep_only_the_served_cards_from_the_pointed_writer() {
    let chats = pointed_chat(&pointed_sample("02-wake-records"));
    let held = chats.of(&pointed_key()).unwrap();
    for (id, view) in [
        ("msg_2", "nv1:aft:bash_finished:1"),
        ("msg_5", "nv1:aft:bash_watch:1"),
    ] {
        let card = record(held, id).unwrap_or_else(|| panic!("{id}: AFT card was dropped"));
        assert_eq!(card.sender, "aft", "{id}");
        assert_eq!(card.view, view, "{id}");
    }
    for id in ["msg_3", "msg_4", "msg_6", "msg_7"] {
        assert_eq!(held.notice_records.get(id), Some(&None), "{id}");
    }
}

/// The seventh wake names AFT's notice and brought a second notice with it.
/// Occipital serves it with its wake alone, and the app keeps both items.
#[test]
fn wake_notice_with_a_second_item_is_served_and_kept_as_its_wake() {
    let reply = pointed_value("02-wake-records");
    assert!(reply["result"]["notices"].get("msg_7").is_none());
    let chats = pointed_chat(&pointed_sample("02-wake-records"));
    let held = chats.of(&pointed_key()).unwrap();
    let wake = held.wakes["msg_7"].as_ref().unwrap();
    assert_eq!(wake.items.len(), 2);
    assert_eq!(wake.notice_record.as_ref().unwrap().writer, "aft");
    assert_eq!(held.notice_records.get("msg_7"), Some(&None));
}

#[test]
fn wake_notice_riding_a_call_keeps_the_pointed_writers_card() {
    let calls = notices::decode(&pointed_sample("04-notices-riding")).unwrap();
    let [ride] = calls["ck_one"].as_slice() else {
        panic!("the tool result carries one notice");
    };
    assert_eq!(ride.sender, "prefrontal");
    let card = ride.notice_record.as_ref().expect("AFT card was dropped");
    assert_eq!(card.sender, "aft");
    assert_eq!(card.view, "nv1:aft:bash_watch:1");
}

#[test]
fn wake_notice_drops_a_card_from_a_third_sender_on_a_message() {
    let mut reply = pointed_value("02-wake-records");
    reply["result"]["notices"]["msg_2"]["sender"] = json!("other");
    let chats = pointed_chat(&serde_json::to_vec(&reply).unwrap());
    let held = chats.of(&pointed_key()).unwrap();
    assert!(
        record(held, "msg_2").is_none(),
        "unrelated card kept on msg_2"
    );
    assert!(held.wakes["msg_2"].is_some());
    assert_eq!(record(held, "msg_5").unwrap().sender, "aft");
}

#[test]
fn wake_notice_drops_a_card_from_a_third_sender_on_a_tool_result() {
    let mut reply = pointed_value("04-notices-riding");
    reply["result"]["calls"]["ck_one"][0]["noticeRecord"]["sender"] = json!("other");
    let calls = notices::decode(&serde_json::to_vec(&reply).unwrap()).unwrap();
    let ride = &calls["ck_one"][0];
    assert!(
        ride.notice_record.is_none(),
        "unrelated card kept on ck_one"
    );
    assert!(ride.wake.is_some());
}

/// The card is drawn in the wake's place. A wake that brought something
/// else beside the pointed notice keeps the wake, so nothing goes unshown.
#[test]
fn wake_notice_with_more_than_the_pointed_notice_keeps_its_wake() {
    let mut reply = pointed_value("02-wake-records");
    let wake = &mut reply["result"]["messages"]["msg_2"];
    let second = wake["items"][0].clone();
    wake["items"].as_array_mut().unwrap().push(second);
    let chats = pointed_chat(&serde_json::to_vec(&reply).unwrap());
    let held = chats.of(&pointed_key()).unwrap();
    assert!(
        record(held, "msg_2").is_none(),
        "a card replaced a wake of two items"
    );
    assert_eq!(held.wakes["msg_2"].as_ref().unwrap().items.len(), 2);

    let mut reply = pointed_value("02-wake-records");
    reply["result"]["messages"]["msg_5"]["omittedItems"] = json!(3);
    let chats = pointed_chat(&serde_json::to_vec(&reply).unwrap());
    let held = chats.of(&pointed_key()).unwrap();
    assert!(
        record(held, "msg_5").is_none(),
        "a card replaced a wake with items left out"
    );
    assert_eq!(record(held, "msg_2").unwrap().sender, "aft");
}

#[test]
fn wake_notice_cannot_borrow_another_rows_pointer() {
    let mut reply = pointed_value("02-wake-records");
    let cards = reply["result"]["notices"].as_object_mut().unwrap();
    let card = cards.remove("msg_2").unwrap();
    cards.insert("msg_6".into(), card);
    let chats = pointed_chat(&serde_json::to_vec(&reply).unwrap());
    let held = chats.of(&pointed_key()).unwrap();
    assert_eq!(held.notice_records.get("msg_6"), Some(&None));
    assert_eq!(record(held, "msg_5").unwrap().sender, "aft");
}

#[test]
fn wake_notice_records_without_opt_in_keep_wakes_and_pointers_only() {
    let bytes = pointed_sample("03-wake-records-without-opt-in");
    let reply = wake::decode_records(&bytes).unwrap();
    assert!(reply.notices.is_none());
    let wire = pointed_value("03-wake-records-without-opt-in");
    let wire = wire["result"]["messages"].as_object().unwrap();
    assert_eq!(reply.messages.len(), 6);
    for (id, wake) in &reply.messages {
        assert_eq!(wake.items.len(), if id == "msg_7" { 2 } else { 1 }, "{id}");
        assert_eq!(
            serde_json::to_value(&wake.notice_record).unwrap(),
            wire[id]["notice_record"],
            "{id}"
        );
    }
    assert!(reply.messages["msg_6"].notice_record.is_none());
    assert!(
        serde_json::to_value(&reply.messages["msg_6"])
            .unwrap()
            .get("notice_record")
            .is_none()
    );
    let chats = pointed_chat(&bytes);
    let held = chats.of(&pointed_key()).unwrap();
    assert_eq!(held.messages.len(), 7);
    assert_eq!(held.wakes.len(), 6);
    assert!(held.notice_records.is_empty());
}

#[test]
fn wake_notice_sample_cards_stand_until_a_later_card_shares_writer_and_key() {
    let mut chats = pointed_chat(&pointed_sample("02-wake-records"));
    let calls = ["ck_one".into()];
    let key = pointed_key();
    chats.begin_notices(&key, &calls);
    chats.apply_notices(
        &key,
        &calls,
        notices::decode(&pointed_sample("04-notices-riding")),
    );
    let held = chats.of(&key).unwrap();
    assert_eq!(held.notice_records.values().flatten().count(), 2);
    assert!(held.hidden_notices().is_empty());
    let mut records = held.notice_records.clone();
    let earlier = records["msg_2"].as_ref().unwrap().key.clone().unwrap();
    records.get_mut("msg_5").unwrap().as_mut().unwrap().key = Some(earlier);
    assert_eq!(
        notices::hidden(held.messages.iter(), &records, &held.notices),
        HashSet::from([Location::Message("msg_2")])
    );
}

#[test]
fn wake_notice_legacy_saved_chat_is_read_fresh_and_current_cards_reopen() {
    let mut chats = pointed_chat(&pointed_sample("02-wake-records"));
    let writes = cache::take_changed(&mut chats);
    let [(name, bytes)] = writes.as_slice() else {
        panic!("one chat should be saved");
    };
    let mut previous: Value = serde_json::from_slice(bytes).unwrap();
    previous["format"] = json!(20);
    for wake in previous["wakes"].as_object_mut().unwrap().values_mut() {
        wake.as_object_mut().unwrap().remove("notice_record");
    }
    for card in previous["notice_records"]
        .as_object_mut()
        .unwrap()
        .values_mut()
    {
        *card = Value::Null;
    }
    let dir = std::env::temp_dir().join(format!("alfonso-pointed-wakes-{}", std::process::id()));
    cache::write_all(
        &dir,
        vec![(name.clone(), serde_json::to_vec(&previous).unwrap())],
    );
    let mut reopened = Transcripts::with_notice_records(true);
    cache::restore(&mut reopened, cache::read_saved(&dir));
    assert!(reopened.of(&pointed_key()).is_none());
    assert!(!dir.join(name).exists(), "old claims must be discarded");

    cache::write_all(&dir, writes);
    cache::restore(&mut reopened, cache::read_saved(&dir));
    std::fs::remove_dir_all(dir).unwrap();
    let held = reopened.of(&pointed_key()).unwrap();
    assert_eq!(record(held, "msg_2").unwrap().sender, "aft");
    assert_eq!(record(held, "msg_5").unwrap().sender, "aft");
    assert_eq!(held.wakes, chats.of(&pointed_key()).unwrap().wakes);
}

#[test]
fn notice_records_reads_and_joins_the_pinned_transcript() {
    let now = Instant::now();
    let mut chats = staged(true);
    assert!(chats.of(&key()).unwrap().messages.is_empty());
    assert!(chats.of(&key()).unwrap().notice_records.is_empty());
    let asked = chats.begin_wakes(&key(), now).unwrap();
    assert_request(
        Op::OccipitalWakeRecords,
        &wake::params(&key(), &asked.message_ids, true),
        "02-wake-records-with-notices.request",
    );
    assert_request(
        Op::OccipitalWakeRecords,
        &wake::params(&key(), &asked.message_ids, false),
        "03-wake-records-without-opt-in.request",
    );
    assert_request(
        Op::OccipitalNotices,
        &notices::params(&key(), &["ck_one".into()], true),
        "04-notices-riding.request",
    );
    let reply = wake::decode_records(&sample("02-wake-records-with-notices")).unwrap();
    assert!(reply.messages.is_empty());
    let chats = held();
    let held = chats.of(&key()).unwrap();
    assert_eq!(held.messages.len(), 9);
    assert_eq!(
        held.messages[6].marks.notice.as_ref().unwrap().sender,
        "aft"
    );
    for (id, view, title) in [
        ("msg_1", "finished", "cargo test"),
        ("msg_3", "finished", "cargo clippy"),
        ("msg_4", "watch", "build output"),
        ("msg_5", "still_running", "cargo build --release"),
        ("msg_6", "finished", "cargo build --release"),
        ("msg_7", "finished", "npm test"),
    ] {
        let record = record(held, id).unwrap();
        assert_eq!(record.sender, "aft");
        assert_eq!(record.view, format!("nv1:aft:{view}:1"));
        assert_eq!(record.data["title"], title);
    }
    assert_eq!(record(held, "msg_3").unwrap().data["status"], "failed");
    assert_eq!(record(held, "msg_4").unwrap().key, None);
    assert_eq!(
        record(held, "msg_7").unwrap().key.as_deref(),
        Some("task-bg_7")
    );
    assert_eq!(held.notice_records["msg_8"], None);
    assert_eq!(held.notice_records["msg_9"], None);
    let ride = &held.notices["ck_one"][0];
    assert_eq!(ride.delivered_as.as_deref(), Some("tool_result"));
    assert!(ride.text.contains("still running"));
    let ride = ride.notice_record.as_ref().unwrap();
    assert_eq!(ride.view, "nv1:aft:still_running:1");
    assert_eq!(
        ride.data,
        json!({"title":"cargo build","elapsed_seconds":300})
    );
    assert!(!held.notice_records.contains_key("msg_2"));
}

#[test]
fn notice_records_absent_member_is_not_read() {
    let old = sample("03-wake-records-without-opt-in");
    let decoded = wake::decode_records(&old).unwrap();
    assert!(decoded.messages.is_empty());
    assert_eq!(decoded.notices, None);
    let empty = br#"{"result":{"messages":{},"notices":{}}}"#;
    assert_eq!(
        wake::decode_records(empty).unwrap().notices,
        Some(Default::default())
    );
    for (bytes, is_read) in [(&old[..], false), (&empty[..], true)] {
        let now = Instant::now();
        let mut chats = staged(true);
        let asked = chats.begin_wakes(&key(), now).unwrap();
        chats.apply_wakes(
            &key(),
            &asked,
            Ok(wake::decode_records(bytes).unwrap()),
            now,
        );
        let held = chats.of(&key()).unwrap();
        assert_eq!(held.messages.len(), 9);
        assert_eq!(held.notice_records.get("msg_1"), is_read.then_some(&None));
    }
}

#[test]
fn notice_records_reject_oversized_input_without_losing_plain_notice() {
    let record =
        |size| json!({"sender":"aft", "view":"nv1:aft:finished:1", "data":{"x":"x".repeat(size)}});
    // The compact object adds eight bytes around its string value.
    let fits = record(16 * 1024 - 8);
    let too_large = record(16 * 1024 - 7);
    let rows = serde_json::to_vec(
        &json!({"result":{"messages":{},"notices":{"fits":fits,"large":too_large}}}),
    )
    .unwrap();
    let records = wake::decode_records(&rows).unwrap().notices.unwrap();
    assert!(records.contains_key("fits"));
    assert!(!records.contains_key("large"));
    let riding = serde_json::to_vec(&json!({"result":{"calls":{"c":[{"sender":"aft","text":"kept","noticeRecord":too_large}]}}})).unwrap();
    let notices = notices::decode(&riding).unwrap();
    assert_eq!(notices["c"][0].text, "kept");
    assert_eq!(notices["c"][0].notice_record, None);
}

#[test]
fn notice_records_fold_only_the_latest_per_sender_and_key() {
    let chats = held();
    let held = chats.of(&key()).unwrap();
    assert_eq!(
        held.hidden_notices(),
        HashSet::from([Location::Message("msg_5")])
    );
    let mut records = held.notice_records.clone();
    records.get_mut("msg_5").unwrap().as_mut().unwrap().sender = "other".into();
    assert!(notices::hidden(held.messages.iter(), &records, &held.notices).is_empty());
    let mut records = held.notice_records.clone();
    for id in ["msg_5", "msg_6"] {
        records.get_mut(id).unwrap().as_mut().unwrap().key = None;
    }
    assert!(notices::hidden(held.messages.iter(), &records, &held.notices).is_empty());
    records.get_mut("msg_6").unwrap().as_mut().unwrap().key = Some("task-bg_2".into());
    assert_eq!(
        notices::hidden(held.messages.iter(), &records, &held.notices),
        HashSet::from([Location::Riding {
            call: "ck_one",
            index: 0
        }]),
    );
}

#[test]
fn notice_records_saved_chat_round_trips_or_reads_fresh_when_enabled() {
    let mut chats = held();
    let mut writes = cache::take_changed(&mut chats);
    let bytes = writes.pop().unwrap().1;
    let saved = serde_json::from_slice(&bytes).unwrap();
    let mut reopened = Transcripts::with_notice_records(true);
    cache::restore(&mut reopened, vec![saved]);
    let chat = reopened.of(&key()).unwrap();
    assert_eq!(
        chat.notice_records,
        chats.of(&key()).unwrap().notice_records
    );
    assert_eq!(
        chat.hidden_notices(),
        HashSet::from([Location::Message("msg_5")])
    );
    assert!(
        chat.notices.is_empty(),
        "riding notices are read on the call's existing watch"
    );

    let now = Instant::now();
    let mut disabled = staged(false);
    let asked = disabled.begin_wakes(&key(), now).unwrap();
    disabled.apply_wakes(&key(), &asked, Ok(Default::default()), now);
    let bytes = cache::take_changed(&mut disabled).pop().unwrap().1;
    let saved = serde_json::from_slice(&bytes).unwrap();
    let mut enabled = Transcripts::with_notice_records(true);
    cache::restore(&mut enabled, vec![saved]);
    assert!(enabled.of(&key()).is_none());
}

#[test]
fn notice_records_pinned_views_and_template_use_the_shared_read_path() {
    let expected = value("05-notice-views.request");
    let pins: Vec<String> = serde_json::from_value(expected["params"]["pins"].clone()).unwrap();
    let (op, params) = Read::Views(pins, BTreeMap::new()).request();
    assert_request(op, &params, "05-notice-views.request");
    let bytes = sample("05-notice-views");
    let reply = views(&bytes).unwrap();
    assert!(reply.skipped.is_empty());
    for name in ["finished", "still_running", "watch"] {
        let pin = format!("nv1:aft:{name}:1");
        let ViewAnswer::Kept(PinView::View(view)) = &reply.values[&pin] else {
            panic!("missing {pin}");
        };
        assert_eq!(view.provider, "aft");
        assert_eq!(view.template_revision, 1);
        assert!(view.row.is_some() && view.page.is_some());
    }
    assert_eq!(
        reply.values["nv1:aft:paused:1"],
        ViewAnswer::Kept(PinView::Unknown)
    );
    assert_eq!(
        reply.values["nv1:cerebellum:finished:1"],
        ViewAnswer::Unavailable
    );

    let chats = held();
    let held = chats.of(&key()).unwrap();
    let row = record(held, "msg_1");
    let mut state = ToolDisplay::default();
    let mut demand = held.notice_pins();
    assert_eq!(demand.len(), 3);
    demand.extend([
        "nv1:aft:paused:1".to_owned(),
        "nv1:cerebellum:finished:1".to_owned(),
    ]);
    state.shown_notice_pins(&key(), demand);
    assert_eq!(state.notice_card(row, 0, "UTC"), NoticeDisplay::Reading);
    let views_read = state.due(0).pop().unwrap();
    assert!(state.landed(&views_read, Ok(bytes)).is_empty());
    let due = state.due(0);
    assert_eq!(due.len(), 6);
    assert!(due.iter().all(|read| matches!(read, Read::Template(_))));
    assert!(state.watch_plan(0, &[]).open.is_empty());
    let expected = value("06-template-finished-row.request");
    let digest = expected["params"]["digest"].as_str().unwrap();
    let read = Read::Template(digest.to_owned());
    let (op, params) = read.request();
    assert_request(op, &params, "06-template-finished-row.request");
    assert!(due.contains(&read));
    let document = value("06-template-finished-row")["result"]["template"].clone();
    assert_eq!(template_digest(&document), digest);
    let bytes = sample("06-template-finished-row");
    assert_eq!(state.notice_card(row, 0, "UTC"), NoticeDisplay::Reading);
    assert!(state.landed(&read, Ok(bytes)).is_empty());
    let NoticeDisplay::Rich { row: tree, .. } = state.notice_card(row, 0, "UTC") else {
        panic!("the finished notice's row evaluates");
    };
    assert_eq!(tree_json(&tree)["k"][0]["p"]["title"], "cargo test");
    for id in ["msg_8", "msg_9"] {
        assert_eq!(
            state.notice_card(record(held, id), 0, "UTC"),
            NoticeDisplay::Folded
        );
    }
    for (sender, pin) in [
        ("aft", "nv1:aft:paused:1"),
        ("cerebellum", "nv1:cerebellum:finished:1"),
        ("other", "nv1:aft:finished:1"),
    ] {
        let record = NoticeRecord {
            sender: sender.into(),
            view: pin.into(),
            key: None,
            data: json!({}),
        };
        assert_eq!(
            state.notice_card(Some(&record), 0, "UTC"),
            NoticeDisplay::Folded
        );
    }
    let forged = json!({"result":{"views":{"nv1:aft:finished:1":{
        "provider":"other", "templateRevision":1, "row":digest,
    }}}});
    let forged = views(&serde_json::to_vec(&forged).unwrap()).unwrap();
    assert!(forged.values.is_empty());
    assert_eq!(forged.skipped.len(), 1);
}

pub(super) fn template_document(profile: &str, source: &str) -> (String, Vec<u8>) {
    let catalog = lang::CatalogDescriptor::tool_templates();
    let document = json!({
        "schema": "occipital.template/1", "profile":profile, "executionDialect":"1.0",
        "catalog":{"version":catalog.version,"digest":format!("sha256:{}", catalog.digest)},
        "reads":[], "source":source,
    });
    (
        template_digest(&document),
        serde_json::to_vec(&json!({"result":{"template":document}})).unwrap(),
    )
}

#[test]
fn the_recorded_elapsed_time_belongs_to_a_notice_not_a_call() {
    use base64::Engine as _;

    let example = |name: &str| -> Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/occipital-template-rows-v27")
            .join(name);
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    };
    let notice = example("template-notice-row.json");
    let call = example("template-notice-row-as-call.json");
    assert_eq!(notice["status"], 0);
    assert_eq!(call["status"], 3);
    let source = &notice["request"]["src"];
    assert_eq!(source, &call["request"]["src"]);
    let source = base64::engine::general_purpose::STANDARD
        .decode(source.as_str().unwrap())
        .unwrap();
    let (digest, bytes) = template_document("tool_row", std::str::from_utf8(&source).unwrap());
    let doc = template(&bytes, &digest).unwrap();
    let context = |case: &Value| -> Value {
        serde_json::from_str(case["request"]["ctx_json"].as_str().unwrap()).unwrap()
    };
    let mut as_notice = context(&notice);
    assert_eq!(
        as_notice["context"]
            .as_object_mut()
            .unwrap()
            .remove("notice"),
        Some(json!(true))
    );
    let as_call = context(&call);
    assert_eq!(as_notice, as_call);
    let tool = &as_call["context"]["tool"];
    let chats = held();
    let mut row = record(chats.of(&key()).unwrap(), "msg_7").unwrap().clone();
    row.data = tool["input"]["value"].clone();
    let mut state = ToolDisplay::default();
    state.templates.insert(digest.clone(), doc.clone());
    let NoticePage::Some(tree) =
        state.notice_tree(&row, Some(&digest), lang::Profile::ToolRow, 0, "UTC")
    else {
        panic!("the recorded notice should show the elapsed time");
    };
    let response = |case: &Value| -> Value {
        serde_json::from_str(case["response"].as_str().unwrap()).unwrap()
    };
    assert_eq!(tree_json(&tree), response(&notice)["tree"]);
    assert_eq!(response(&call)["diagnostics"][0]["code"], "E_ROW_TIME");
    let err = evaluate(
        &doc,
        row.data,
        tool["view"]["value"].clone(),
        vec![],
        0,
        "UTC",
    )
    .unwrap_err();
    assert!(err.contains("RowTime"), "{err}");
}

#[test]
fn a_notice_can_start_with_text_but_a_tool_call_still_needs_its_header() {
    let chats = held();
    let held = chats.of(&key()).unwrap();
    let notice = record(held, "msg_7").unwrap();
    let (digest, bytes) = template_document("tool_row", r#"<ToolText text={input.title} />"#);
    let doc = template(&bytes, &digest).unwrap();
    let mut state = ToolDisplay::default();
    state.shown_notice_pins(&key(), BTreeSet::from([notice.view.clone()]));
    let request = state.due(0).pop().unwrap();
    let views = json!({"result":{"views":{
        (notice.view.clone()):{"provider":"aft", "templateRevision":1, "row":digest}
    }}});
    assert!(
        state
            .landed(&request, Ok(serde_json::to_vec(&views).unwrap()))
            .is_empty()
    );
    let row_read = Read::Template(digest);
    assert_eq!(state.due(0), std::slice::from_ref(&row_read));
    assert!(state.landed(&row_read, Ok(bytes)).is_empty());
    let NoticeDisplay::Rich { row, .. } = state.notice_card(Some(notice), 0, "UTC") else {
        panic!("a text-only command notice is not a malformed tool call");
    };
    assert_eq!(tree_json(&row)["k"][0]["p"]["text"], "npm test");

    // Both paths share the template cache. The kind of record, not the
    // template's digest, determines which rules to apply each time.
    let view = json!({"call":{"phase":"answered"}, "record":null, "completion":null});
    let err = evaluate(&doc, notice.data.clone(), view, vec![], 0, "UTC").unwrap_err();
    assert!(err.contains("RowShape"), "{err}");
}

#[test]
fn notice_records_row_is_ready_before_its_optional_page() {
    let chats = held();
    let held = chats.of(&key()).unwrap();
    let record = record(held, "msg_7");
    let (row_digest, row_reply) = template_document(
        "tool_row",
        r#"<ToolHeader icon="terminal" title={input.title} />"#,
    );
    let (page_digest, page_reply) = template_document(
        "tool_page",
        r#"<TextContent text={input.title} />
<TextContent text={view.call.phase} />
<TextContent text={view.record ?? "no record"} />
<TextContent text={view.completion ?? "no completion"} />
<TextContent text={view.detail ?? "no detail"} />
<TextContent text={view.output ?? "no output"} />"#,
    );
    let view_reply = serde_json::to_vec(&json!({"result":{"views":{
        "nv1:aft:finished:1":{"provider":"aft", "templateRevision":1, "row":row_digest, "page":page_digest},
        "nv1:aft:still_running:1":{"provider":"aft", "templateRevision":1, "row":row_digest},
    }}})).unwrap();
    let mut state = ToolDisplay::default();
    state.shown_notice_pins(&key(), held.notice_pins());
    let read = state.due(0).pop().unwrap();
    assert!(state.landed(&read, Ok(view_reply)).is_empty());
    let due = state.due(0);
    let row_read = Read::Template(row_digest);
    let page_read = Read::Template(page_digest);
    assert_eq!(due, [row_read.clone(), page_read.clone()]);
    assert!(state.landed(&row_read, Ok(row_reply)).is_empty());
    let NoticeDisplay::Rich {
        row,
        page: NoticePage::Reading,
    } = state.notice_card(record, 0, "UTC")
    else {
        panic!("row must not wait for its page");
    };
    assert_eq!(tree_json(&row)["k"][0]["p"]["title"], "npm test");
    let ride = held.notices["ck_one"][0].notice_record.as_ref();
    let NoticeDisplay::Rich {
        row,
        page: NoticePage::None,
    } = state.notice_card(ride, 0, "UTC")
    else {
        panic!("riding record has a row and no page");
    };
    assert_eq!(tree_json(&row)["k"][0]["p"]["title"], "cargo build");
    assert!(!state.landed(&page_read, Err("refused".into())).is_empty());
    assert!(matches!(
        state.notice_card(record, 0, "UTC"),
        NoticeDisplay::Rich {
            page: NoticePage::None,
            ..
        }
    ));
    assert!(state.landed(&page_read, Ok(page_reply)).is_empty());
    let NoticeDisplay::Rich {
        page: NoticePage::Some(tree),
        ..
    } = state.notice_card(record, 0, "UTC")
    else {
        panic!("the optional notice page should evaluate");
    };
    let shown = tree_json(&tree);
    let text: Vec<_> = shown["k"]
        .as_array()
        .unwrap()
        .iter()
        .map(|node| node["p"]["text"].as_str().unwrap())
        .collect();
    assert_eq!(
        text,
        [
            "npm test",
            "answered",
            "no record",
            "no completion",
            "no detail",
            "no output"
        ]
    );
}
