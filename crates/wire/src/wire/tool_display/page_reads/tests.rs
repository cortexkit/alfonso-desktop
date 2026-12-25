use super::super::{
    Display, PinView, Read, live_frame, notice_records_tests::template_document, tests::tree_json,
};
use super::*;
use crate::wire::transcript::{self, ExactMessage};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::path::Path;

fn fixture(dir: &str, name: &str) -> Vec<u8> {
    std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures")
            .join(dir)
            .join(format!("{name}.json")),
    )
    .unwrap()
}

fn phone(name: &str) -> Vec<u8> {
    fixture("phone-reader-view-read-v2", name)
}

fn refusal(name: &str) -> CallError {
    CallError::Module(serde_json::from_slice(&phone(name)).unwrap())
}

fn view<'a>(display: &'a mut ToolDisplay, call: &Call) -> &'a mut View {
    let Some(PinView::View(view)) = display.views.get_mut(&call.pin) else {
        panic!("the recorded pin has no view");
    };
    view
}

fn load() -> (ToolDisplay, Key, Message, Call) {
    let chat = ("broca".into(), "alfonso:head".into());
    let message = transcript::page(&phone("01-page"))
        .unwrap()
        .messages
        .into_iter()
        .find(|m| m.message_id == "m2")
        .unwrap();
    let call = Call::of(&message.parts[0]).unwrap();
    let mut display = ToolDisplay::default();
    let pins = Read::Views(vec![call.pin.clone()], Default::default());
    assert!(display.landed(&pins, Ok(phone("10-views"))).is_empty());
    let pin = view(&mut display, &call);
    let row = pin.row.clone().unwrap();
    let page = pin.page.clone().unwrap();
    for (digest, file) in [(row, "11-template-row"), (page, "12-template-page")] {
        assert!(
            display
                .landed(&Read::Template(digest), Ok(phone(file)))
                .is_empty()
        );
    }
    (display, chat, message, call)
}

fn only_output(display: &mut ToolDisplay, call: &Call) {
    view(display, call)
        .reads
        .retain(|read| read["name"] == "output");
}

fn identity(display: &ToolDisplay, chat: &Key, message: &Message) -> Identity {
    display
        .page_read_identity(chat, message, &message.parts[0])
        .unwrap()
}

fn calls() -> LiveFrame {
    live_frame(br#"{"callKeys":["ck_other","ck_tests","ck_tests"]}"#).unwrap()
}

fn one(reads: &mut Opening, now: Instant) -> Ticket {
    let mut due = reads.due(now);
    assert_eq!(due.len(), 1);
    due.pop().unwrap().ticket
}

#[test]
fn only_the_stored_unambiguous_keyed_part_and_supported_page_can_open() {
    let (mut display, chat, stored, call) = load();
    let open = |display: &ToolDisplay, stored: &Message| {
        display.page_read_identity(&chat, stored, &stored.parts[0])
    };
    assert!(open(&display, &stored).is_some());
    assert!(
        display
            .page_read_identity(&chat, &stored, &stored.parts[0].clone())
            .is_none()
    );
    assert!(
        display
            .page_read_identity(&(chat.0.clone(), String::new()), &stored, &stored.parts[0])
            .is_none()
    );
    let mut missing = stored.clone();
    missing.message_id.clear();
    assert!(open(&display, &missing).is_none());
    let mut ambiguous = stored.clone();
    ambiguous.parts.push(ambiguous.parts[0].clone());
    assert!(open(&display, &ambiguous).is_none());
    let mut missing = stored.clone();
    let Part::Tool { call_key, .. } = &mut missing.parts[0] else {
        panic!("expected a call")
    };
    *call_key = None;
    assert!(open(&display, &missing).is_none());
    let mut missing = stored.clone();
    let Part::Tool { schema_pin, .. } = &mut missing.parts[0] else {
        panic!("expected a call")
    };
    *schema_pin = None;
    assert!(open(&display, &missing).is_none());

    let original = view(&mut display, &call).page.take();
    assert!(open(&display, &stored).is_none());
    view(&mut display, &call).page = Some("not-held".into());
    assert!(open(&display, &stored).is_none());
    let pin = view(&mut display, &call);
    pin.page = pin.row.clone();
    assert!(open(&display, &stored).is_none());
    view(&mut display, &call).page = original;
    view(&mut display, &call).reads.clear();
    assert!(open(&display, &stored).is_none());
}

#[test]
fn each_declared_name_uses_the_recorded_request_and_leaves_once() {
    let (mut display, chat, stored, call) = load();
    let now = Instant::now();
    let mut opening = Opening::new(identity(&display, &chat, &stored), now);
    assert_eq!(opening.next_due(), Some(now));
    let due = opening.due(now);
    assert_eq!(due.len(), 5);
    for (request, (name, sample)) in due.iter().zip([
        ("audit", "08-provider-refused"),
        ("files", "03-read-input-ids"),
        ("output", "02-read-record-ids"),
        ("slow", "07-provider-unavailable"),
        ("summary", "05-ids-absent"),
    ]) {
        let expected: Value = serde_json::from_slice(&phone(&format!("{sample}.request"))).unwrap();
        assert_eq!(
            json!({"method":request.op.name(),"params":request.params}),
            expected,
            "{name}"
        );
        assert_eq!(opening.values.get(name), Some(&Value::Null));
    }
    assert_eq!(opening.next_due(), None);
    assert!(opening.due(now + Duration::from_secs(60)).is_empty());

    view(&mut display, &call)
        .reads
        .extend((0..256).map(|i| json!({"name":format!("read_{i}")})));
    let mut opening = Opening::new(identity(&display, &chat, &stored), now);
    assert_eq!(opening.due(now).len(), 261);
}

#[test]
fn only_matching_call_notices_coalesce_before_and_during_dispatch() {
    let (mut display, chat, stored, call) = load();
    only_output(&mut display, &call);
    let now = Instant::now();
    let mut reads = Opening::new(identity(&display, &chat, &stored), now);
    for _ in 0..2 {
        reads.observe(&chat, &calls(), now);
    }
    let ticket = one(&mut reads, now);
    reads.observe(&(chat.0.clone(), "another chat".into()), &calls(), now);
    reads.observe(&("another harness".into(), chat.1.clone()), &calls(), now);
    for frame in [
        live_frame(br#"{"callKeys":[]}"#).unwrap(),
        live_frame(br#"{"callKeys":["ck_other"]}"#).unwrap(),
        live_frame(&serde_json::to_vec(&json!({"pins":[call.pin]})).unwrap()).unwrap(),
        live_frame(br#"{"callKey":"ck_tests","liveSeq":22}"#).unwrap(),
        LiveFrame::Ignored,
    ] {
        reads.observe(&chat, &frame, now);
    }
    assert!(reads.landed(ticket, Ok(br#"{"result":null}"#.to_vec()), now));
    assert_eq!(
        reads.values["output"],
        json!({"status":"ready","value":null})
    );
    assert_eq!(
        reads.next_due(),
        None,
        "no other frame requests a named read"
    );

    for _ in 0..2 {
        reads.observe(&chat, &calls(), now);
    }
    let ticket = one(&mut reads, now);
    for _ in 0..2 {
        reads.observe(&chat, &calls(), now);
    }
    assert!(
        reads.due(now).is_empty(),
        "the notice must wait for the in-flight answer"
    );
    let landed = now + Duration::from_secs(3);
    assert!(!reads.landed(ticket, Ok(br#"{"result":null}"#.to_vec()), landed));
    assert_eq!(reads.next_due(), Some(landed));
    let follow_up = one(&mut reads, landed);
    assert!(reads.landed(follow_up, Ok(phone("02-read-record-ids")), landed));
    assert_eq!(
        reads.next_due(),
        None,
        "the notices schedule exactly one follow-up"
    );
}

#[test]
fn unavailable_retries_from_landing_on_a_capped_backoff() {
    let (mut display, chat, stored, call) = load();
    only_output(&mut display, &call);
    let mut now = Instant::now();
    let mut reads = Opening::new(identity(&display, &chat, &stored), now);
    for seconds in [2, 4, 8, 16, 30, 30] {
        let ticket = one(&mut reads, now);
        now += Duration::from_secs(1);
        assert!(!reads.landed(ticket, Err(refusal("07-provider-unavailable")), now));
        assert_eq!(reads.values["output"], Value::Null);
        now += Duration::from_secs(seconds);
        assert_eq!(reads.next_due(), Some(now));
        assert!(reads.due(now - Duration::from_millis(1)).is_empty());
    }
}

#[test]
fn a_notice_expedites_unavailable_reads_without_resetting_their_streak() {
    let (mut display, chat, stored, call) = load();
    only_output(&mut display, &call);
    let now = Instant::now();
    let mut reads = Opening::new(identity(&display, &chat, &stored), now);
    let read = one(&mut reads, now);
    reads.landed(read, Err(refusal("07-provider-unavailable")), now);
    let next = now + Duration::from_secs(1);
    reads.observe(&chat, &calls(), next);
    assert_eq!(reads.next_due(), Some(next));
    let read = one(&mut reads, next);
    reads.observe(&chat, &calls(), next);
    let landed = next + Duration::from_secs(1);
    reads.landed(read, Err(refusal("07-provider-unavailable")), landed);
    let read = one(&mut reads, landed);
    reads.landed(read, Err(refusal("07-provider-unavailable")), landed);
    assert_eq!(reads.next_due(), Some(landed + Duration::from_secs(8)));

    for reply in [
        Ok(br#"{"result":null}"#.to_vec()),
        Err(refusal("05-ids-absent")),
    ] {
        reads.observe(&chat, &calls(), landed);
        let read = one(&mut reads, landed);
        assert!(reads.landed(read, reply, landed));
        assert_eq!(reads.next_due(), None);
        reads.observe(&chat, &calls(), landed);
        let read = one(&mut reads, landed);
        assert!(reads.landed(read, Err(refusal("07-provider-unavailable")), landed));
        assert_eq!(reads.next_due(), Some(landed + Duration::from_secs(2)));
    }
}

#[test]
fn ids_absent_waits_for_a_notice_but_permanent_failures_never_retry() {
    let (mut display, chat, stored, call) = load();
    only_output(&mut display, &call);
    let now = Instant::now();
    let id = identity(&display, &chat, &stored);
    let mut reads = Opening::new(id.clone(), now);
    let read = one(&mut reads, now);
    assert!(reads.landed(read, Err(refusal("05-ids-absent")), now));
    assert_eq!(
        reads.values["output"],
        json!({"status":"failed","code":"read_ids_absent"})
    );
    assert_eq!(reads.next_due(), None);
    reads.observe(&chat, &calls(), now);
    let read = one(&mut reads, now);
    reads.observe(&chat, &calls(), now);
    reads.landed(read, Err(refusal("05-ids-absent")), now);
    assert_eq!(
        reads.next_due(),
        Some(now),
        "IDs might have appeared while reading"
    );
    let _follow_up = one(&mut reads, now);

    for (sample, code) in [
        ("08-provider-refused", "read_refused"),
        ("06-not-in-message", "not_found"),
        ("04-not-declared", "read_not_declared"),
        ("08-provider-refused", "other_module_error"),
    ] {
        let mut reads = Opening::new(id.clone(), now);
        let read = one(&mut reads, now);
        reads.observe(&chat, &calls(), now);
        let mut error: Value = serde_json::from_slice(&phone(sample)).unwrap();
        if code == "other_module_error" {
            error["code"] = code.into();
        }
        let error = CallError::Module(serde_json::from_value(error).unwrap());
        assert!(reads.landed(read, Err(error), now));
        assert_eq!(
            reads.values["output"],
            json!({"status":"failed","code":code})
        );
        reads.observe(&chat, &calls(), now);
        assert_eq!(reads.next_due(), None, "{code} must stay final");
        assert!(reads.due(now + Duration::from_secs(60)).is_empty());
    }
}

#[test]
fn a_retired_ticket_cannot_land_after_reopening_the_same_identity() {
    let (mut display, chat, stored, call) = load();
    only_output(&mut display, &call);
    let now = Instant::now();
    let id = identity(&display, &chat, &stored);
    let mut old = Opening::new(id.clone(), now);
    let retired = one(&mut old, now);
    drop(old);
    let mut reopened = Opening::new(id, now);
    let current = one(&mut reopened, now);
    assert!(
        !reopened.landed(retired, Ok(phone("02-read-record-ids")), now),
        "a retired reply must not cross into an identical opening"
    );
    assert_eq!(reopened.values["output"], Value::Null);
    assert!(reopened.landed(current, Ok(br#"{"result":null}"#.to_vec()), now));
}

fn page_vector(name: &str) -> Value {
    serde_json::from_slice(&fixture(
        "occipital-template-rows-v29",
        &format!("template-page-read-{name}"),
    ))
    .unwrap()
}

fn install_page(display: &mut ToolDisplay, call: &Call) {
    let vector = page_vector("pending");
    let source = STANDARD
        .decode(vector["request"]["src"].as_str().unwrap())
        .unwrap();
    let (digest, bytes) = template_document("tool_page", &String::from_utf8(source).unwrap());
    view(display, call).page = Some(digest.clone());
    assert!(
        display
            .landed(&Read::Template(digest), Ok(bytes))
            .is_empty()
    );
}

#[test]
fn a_page_evaluates_pending_ready_and_refused_from_its_opening() {
    let (mut display, chat, stored, call) = load();
    let row = display.row(&chat, &call, 0, "UTC");
    only_output(&mut display, &call);
    install_page(&mut display, &call);
    let now = Instant::now();
    let mut reads = Opening::new(identity(&display, &chat, &stored), now);
    let exact = ExactMessage {
        message: stored.clone(),
        unavailable: None,
    };
    let check = |reads: &Opening, name: &str| {
        let Display::Rich { tree, .. } =
            display.page_with_reads(&chat, &call, Some(&exact), (&stored, reads), 0, "UTC")
        else {
            panic!("the {name} reading did not reach the page template");
        };
        let expected: Value =
            serde_json::from_str(page_vector(name)["response"].as_str().unwrap()).unwrap();
        assert_eq!(tree_json(&tree), expected["tree"], "{name}");
    };

    check(&reads, "pending");
    let ticket = one(&mut reads, now);
    reads.landed(ticket, Ok(phone("02-read-record-ids")), now);
    check(&reads, "ready");
    reads.observe(&chat, &calls(), now);
    let ticket = one(&mut reads, now);
    reads.landed(ticket, Err(refusal("08-provider-refused")), now);
    check(&reads, "failed");
    assert_eq!(display.row(&chat, &call, 0, "UTC"), row);
}

#[test]
fn a_pages_reads_cannot_follow_a_repeated_call_key_or_changed_view() {
    let (mut display, chat, stored, call) = load();
    only_output(&mut display, &call);
    install_page(&mut display, &call);
    let now = Instant::now();
    let id = identity(&display, &chat, &stored);
    let mut reads = Opening::new(id.clone(), now);
    let ticket = one(&mut reads, now);
    reads.landed(ticket, Ok(phone("02-read-record-ids")), now);
    let old_page = display.page_with_reads(&chat, &call, None, (&stored, &reads), 0, "UTC");
    assert_ne!(old_page, display.page(&chat, &call, None, 0, "UTC"));
    let check = |display: &ToolDisplay,
                 chat: &Key,
                 call: &Call,
                 stored: &Message,
                 exact: Option<&ExactMessage>| {
        assert_eq!(
            display.page_with_reads(chat, call, exact, (stored, &reads), 0, "UTC"),
            display.page(chat, call, exact, 0, "UTC"),
            "a different page must not receive the old reading"
        );
    };

    let mut repeated = stored.clone();
    repeated.message_id = "m5".into();
    let other_id = identity(&display, &chat, &repeated);
    assert_ne!(id, other_id);
    let mut repeated_open = Opening::new(other_id, now);
    assert_eq!(repeated_open.due(now)[0].params["messageId"], "m5");
    check(&display, &chat, &call, &repeated, None);
    let late = ExactMessage {
        message: repeated.clone(),
        unavailable: None,
    };
    check(&display, &chat, &call, &stored, Some(&late));

    let other_chat = (chat.0.clone(), "another chat".into());
    assert_ne!(identity(&display, &other_chat, &stored), id);
    check(&display, &other_chat, &call, &stored, None);

    let mut wrong_call = call.clone();
    wrong_call.key = "ck_other".into();
    check(&display, &chat, &wrong_call, &stored, None);

    let mut wrong_pin = call.clone();
    wrong_pin.pin = "another pin".into();
    let same_view = display.pin(&call.pin).unwrap().clone();
    display.views.insert(wrong_pin.pin.clone(), same_view);
    check(&display, &chat, &wrong_pin, &stored, None);

    let mut changed = stored.clone();
    let Part::Tool { schema_pin, .. } = &mut changed.parts[0] else {
        panic!("expected a call")
    };
    *schema_pin = Some(wrong_pin.pin.clone());
    assert_ne!(identity(&display, &chat, &changed), id);
    check(&display, &chat, &call, &changed, None);
    check(&display, &chat, &wrong_pin, &changed, None);

    let mut ambiguous = stored.clone();
    ambiguous.parts.push(ambiguous.parts[0].clone());
    check(&display, &chat, &call, &ambiguous, None);

    let original = view(&mut display, &call).clone();
    view(&mut display, &call).template_revision += 1;
    assert_ne!(identity(&display, &chat, &stored), id);
    check(&display, &chat, &call, &stored, None);
    *view(&mut display, &call) = original.clone();
    view(&mut display, &call).reads[0]["name"] = "other".into();
    assert_ne!(identity(&display, &chat, &stored), id);
    check(&display, &chat, &call, &stored, None);
    *view(&mut display, &call) = original;
    let expected = display.page(&chat, &call, None, 0, "UTC");
    let digest = view(&mut display, &call).page.clone().unwrap();
    let source = format!("{}\n", display.templates[&digest].source);
    let (digest, bytes) = template_document("tool_page", &source);
    view(&mut display, &call).page = Some(digest.clone());
    assert!(
        display
            .landed(&Read::Template(digest), Ok(bytes))
            .is_empty()
    );
    assert_ne!(identity(&display, &chat, &stored), id);
    assert_eq!(display.page(&chat, &call, None, 0, "UTC"), expected);
    check(&display, &chat, &call, &stored, None);
}
