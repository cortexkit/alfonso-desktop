use super::*;

fn sample(name: &str) -> Vec<u8> {
    std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/phone-reader-tool-display-v12")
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
fn calls() -> Vec<Call> {
    super::super::transcript::page_messages(&sample("01-page-with-call-keys"))
        .iter()
        .flat_map(|m| m.parts.iter().filter_map(Call::of))
        .collect()
}
fn views_read() -> Read {
    let mut pins: Vec<String> = calls().into_iter().map(|call| call.pin).collect();
    pins.sort();
    pins.dedup();
    Read::Views(pins, BTreeMap::new())
}
fn state() -> ToolDisplay {
    let mut state = ToolDisplay::default();
    assert!(
        state
            .landed(&views_read(), Ok(sample("02-views")))
            .is_empty()
    );
    state
}
fn digest() -> String {
    value("04-template.request")["params"]["digest"]
        .as_str()
        .unwrap()
        .into()
}
fn call() -> Call {
    calls().into_iter().find(|c| c.key == "ck_ls").unwrap()
}
#[test]
fn tool_display_pinned_requests_and_replies() {
    for name in [
        "02-views",
        "03-views-held",
        "04-template",
        "06-detail",
        "11-template-not-found",
    ] {
        let expected = value(&format!("{name}.request"));
        let p = &expected["params"];
        let (op, params) = match expected["method"].as_str().unwrap() {
            "display.views" => Read::Views(
                serde_json::from_value(p["pins"].clone()).unwrap(),
                p.get("held")
                    .map(|h| serde_json::from_value(h.clone()).unwrap())
                    .unwrap_or_default(),
            )
            .request(),
            "display.template" => Read::Template(p["digest"].as_str().unwrap().into()).request(),
            "session.tool_detail" => {
                Read::Detail(key(), p["callKey"].as_str().unwrap().into()).request()
            }
            other => panic!("unexpected {other}"),
        }
        .expect("it is asked for");
        let (target, _, body) = super::super::request(op, &params);
        assert_eq!(
            target,
            subc_protocol::RouteTarget::ManagementSurface {
                module_id: "occipital".into()
            }
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            expected,
            "{name}"
        );
    }
    let pins: Vec<String> =
        serde_json::from_value(value("10-views-too-many-pins.request")["params"]["pins"].clone())
            .unwrap();
    assert_eq!(pins.len(), 65);
    assert!(views_params(&pins, &BTreeMap::new()).is_err());
    assert_eq!(views(&sample("02-views")).unwrap().values.len(), 5);
    assert_eq!(views(&sample("03-views-held")).unwrap().values.len(), 1);
    assert_eq!(
        records(&sample("05-records")).unwrap().loading_window_ms,
        5000
    );
    assert_eq!(
        detail(&sample("06-detail")).unwrap()["diff"],
        "@@ -1 +1 @@\n-a\n+b\n"
    );
    assert_eq!(detail(br#"{"result":{}}"#).unwrap(), Value::Null);
    assert!(
        matches!(views(&sample("10-views-too-many-pins")), Err(Failure::Refused(Refusal { code, .. })) if code == "invalid_params")
    );
    assert!(
        matches!(template(&sample("11-template-not-found"), &digest()), Err(Failure::Refused(Refusal { code, .. })) if code == "not_found")
    );
    assert!(views(br#"{"views":{}}"#).is_err(), "live reads are wrapped");
}

#[test]
fn tool_display_digest_mismatch_is_dropped() {
    let mut state = state();
    let read = Read::Template(digest());
    let changed = String::from_utf8(sample("04-template"))
        .unwrap()
        .replace("Done", "Gone");
    assert!(!state.landed(&read, Ok(changed.into_bytes())).is_empty());
    assert!(state.kept_template(&digest()).is_none());
    assert_eq!(state.row(&key(), &call(), 0, "UTC"), Display::Plain);
    assert!(state.landed(&read, Ok(sample("04-template"))).is_empty());
    assert!(state.kept_template(&digest()).is_some());
}

#[test]
fn tool_display_held_unknown_unavailable_and_last_good() {
    let mut state = state();
    let call = call();
    assert!(matches!(state.pin(&call.pin), Some(PinView::View(_))));
    let new = value("02-views")["result"]["views"]
        .as_object()
        .unwrap()
        .iter()
        .find(|(_, v)| *v == "unavailable")
        .unwrap()
        .0
        .clone();
    let unknown = calls()
        .into_iter()
        .find(|c| c.key == "ck_read")
        .unwrap()
        .pin;
    assert!(matches!(state.pin(&unknown), Some(PinView::Unknown)));
    assert!(state.pin(&new).is_none());
    let held = Read::Views(
        vec![call.pin.clone()],
        BTreeMap::from([(call.pin.clone(), 1)]),
    );
    state.landed(&held, Ok(sample("03-views-held")));
    assert!(matches!(state.pin(&call.pin), Some(PinView::View(v)) if v.template_revision == 1));
    state.landed(&held, Err("offline".into()));
    assert!(matches!(state.pin(&call.pin), Some(PinView::View(v)) if v.template_revision == 1));
}

#[test]
fn the_held_call_gains_its_completion_and_then_its_detail() {
    let assert_row_badge = |display: &ToolDisplay, expected: &str| {
        let Display::Rich { tree, .. } = display.row(&key(), &call(), 0, "UTC") else {
            panic!("expected a rich row with a {expected} badge");
        };
        let tree = tree_json(&tree);
        let badge = &tree["k"][0]["k"][0]["k"][0];
        assert_eq!(badge["c"], "Badge");
        assert_eq!(badge["p"]["text"], expected);
    };
    let mut display = state();
    let template = Read::Template(digest());
    assert!(
        display
            .landed(&template, Ok(sample("04-template")))
            .is_empty()
    );
    display.land_records(&key(), &sample("05-records"));
    let first = display.record(&key(), "ck_ls").unwrap().clone();
    assert!(!first.detail && first.completion.is_none());
    assert_eq!(first.record.as_ref().unwrap()["outcome"], "held");
    assert_row_badge(&display, "Running");
    for (reply, with_detail) in [
        ("13-records-after-completion", false),
        ("15-records-after-detail", true),
    ] {
        display.land_records(&key(), &sample(reply));
        let now = display.record(&key(), "ck_ls").unwrap();
        assert_eq!(now.record, first.record);
        assert_eq!(now.completion.as_ref().unwrap()["outcome"], "success");
        assert_eq!(now.detail, with_detail);
        assert_row_badge(&display, "Done");
    }
}

#[test]
fn a_bad_row_costs_no_other() {
    let mut v = value("02-views");
    v["result"]["views"]["bad"] = json!({"provider":7});
    let decoded = views(&serde_json::to_vec(&v).unwrap()).unwrap();
    assert_eq!(decoded.skipped.len(), 1);
    assert_eq!(decoded.values.len(), 5);
    let decoded =
        records(br#"{"result":{"calls":{"bad":{},"ok":{"detail":false}},"loadingWindowMs":5000}}"#)
            .unwrap();
    assert_eq!(decoded.calls.skipped.len(), 1);
    assert_eq!(decoded.calls.values.len(), 1);
}

/// The tree as the FFI vectors write it: a number as its decimal text under
/// `number`, a record under `record`, a list as an array.
pub(super) fn tree_json(tree: &lang::Tree) -> Value {
    fn value(v: &lang::TreeValue) -> Value {
        match v {
            lang::TreeValue::Null => Value::Null,
            lang::TreeValue::String(s) => json!(s.as_str()),
            lang::TreeValue::Number(n) => json!({"number": n.to_string()}),
            lang::TreeValue::Boolean(b) => json!(b),
            lang::TreeValue::List(items) => items.iter().map(value).collect(),
            lang::TreeValue::Record(fields) => json!({"record": Value::Object(
                fields
                    .iter()
                    .map(|(k, v)| (k.as_str().into(), value(v)))
                    .collect(),
            )}),
            other => panic!("unexpected vector value {other:?}"),
        }
    }
    fn node(n: &lang::TreeNode) -> Value {
        match n {
            lang::TreeNode::Component {
                name,
                props,
                children,
                ..
            } => {
                let props = props
                    .iter()
                    .map(|(k, v)| (k.as_str().into(), value(v)))
                    .collect();
                let children: Vec<_> = children.iter().map(node).collect();
                json!({"c": name.as_str(), "p": Value::Object(props), "k": children})
            }
            other => panic!("unexpected vector node {other:?}"),
        }
    }
    json!({"m":"root","k":tree.blocks.iter().map(node).collect::<Vec<_>>()})
}

#[test]
fn tool_display_slots_expire_and_a_failed_read_keeps_the_detail() {
    let mut state = state();
    state.landed(&Read::Template(digest()), Ok(sample("04-template")));
    let mut call = call();
    call.finished_at_ms = Some(100);
    let nothing_yet = json!({"result": {
        "calls": {call.key.as_str(): {"detail": false}}, "loadingWindowMs": 5000,
    }});
    state.land_records(&key(), nothing_yet.to_string().as_bytes());
    assert!(
        matches!(state.row(&key(), &call, 101, "UTC"), Display::Rich {slots, ..} if slots[0].state == SlotState::Loading)
    );
    assert!(
        matches!(state.row(&key(), &call, 5100, "UTC"), Display::Rich {slots, ..} if slots[0].state == SlotState::NotKept)
    );
    let read = Read::Detail(key(), "ck_edit".into());
    state.landed(&read, Ok(sample("06-detail")));
    assert_eq!(
        state.kept_detail(&key(), "ck_edit").unwrap()["diff"],
        "@@ -1 +1 @@\n-a\n+b\n"
    );
    state.landed(&read, Err("offline".into()));
    assert!(state.kept_detail(&key(), "ck_edit").is_some());
}

#[test]
fn tool_display_reads_a_calls_shortened_input() {
    let call = call();
    assert_eq!(call.truncated_fields, ["/command"]);
    assert!(call.input["command"].as_str().unwrap().ends_with('…'));
}

#[test]
fn tool_display_pages_show_detail_before_exact_and_never_row_output() {
    let mut state = state();
    let mut document = value("04-template")["result"]["template"].clone();
    document["profile"] = json!("tool_page");
    document["source"] = json!(
        "<TextContent text={input.command} />\n<TextContent text={view.output ?? \"no output\"} />\n<TextContent text={view.detail.note ?? \"no detail\"} />"
    );
    let digest = sha256_digest(&canonicalize(&serde_json::to_vec(&document).unwrap()).unwrap());
    let PinView::View(view) = state.views.get_mut(&call().pin).unwrap() else {
        panic!()
    };
    view.page = Some(digest.clone());
    assert!(
        state
            .landed(
                &Read::Template(digest),
                Ok(serde_json::to_vec(&json!({"result":{"template":document}})).unwrap())
            )
            .is_empty()
    );
    let mut call = call();
    call.input = serde_json::from_value(json!({"command":"short…"})).unwrap();
    state.landed(
        &Read::Detail(key(), call.key.clone()),
        Ok(br#"{"result":{"detail":{"note":"kept detail"}}}"#.to_vec()),
    );
    let texts = |display| {
        let Display::Rich { tree, .. } = display else {
            panic!("a rich page")
        };
        tree_json(&tree)["k"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["p"]["text"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        texts(state.page(&key(), &call, None, 0, "UTC")),
        ["short…", "no output", "kept detail"]
    );
    let mut message =
        super::super::transcript::page_messages(&sample("01-page-with-call-keys")).remove(0);
    message.parts = vec![serde_json::from_value(json!({"type":"tool","tool":"bash","callKey":"ck_ls","arguments":{"command":"whole command"},"content":"whole output","argumentsTruncated":false})).unwrap()];
    let mut exact = ExactMessage {
        message,
        unavailable: None,
    };
    assert_eq!(
        texts(state.page(&key(), &call, Some(&exact), 0, "UTC")),
        ["whole command", "whole output", "kept detail"]
    );
    exact.unavailable = Some("not_recorded".into());
    assert_eq!(
        texts(state.page(&key(), &call, Some(&exact), 0, "UTC"))[1],
        "no output"
    );
}

#[test]
fn tool_display_nullable_facts_and_plain_inputs() {
    let part: Part = serde_json::from_value(
        json!({"type":"tool","tool":"bash","schemaPin":"pin","callKey":"key","input":{}}),
    )
    .unwrap();
    let call = Call::of(&part).unwrap();
    for field in [
        "phase",
        "isError",
        "startedAtMs",
        "finishedAtMs",
        "outputBytes",
        "unanswered",
    ] {
        assert!(call.facts[field].is_null(), "{field}");
    }
    for value in [Value::Null, json!([]), json!("input")] {
        let part = serde_json::from_value(
            json!({"type":"tool","schemaPin":"pin","callKey":"key","input":value}),
        )
        .unwrap();
        assert!(Call::of(&part).is_none());
    }
    let part = serde_json::from_value(json!({"type":"tool","callKey":"key","input":{}})).unwrap();
    assert!(Call::of(&part).is_none());
}

#[test]
fn tool_display_retired_catalog_is_not_accepted() {
    let mut document = value("04-template")["result"]["template"].clone();
    document["catalog"]["digest"] =
        json!("sha256:be97546e213cd7984b2d94765a2dbafcf33438dfa01e49d33c882f06db467654");
    let digest = sha256_digest(&canonicalize(&serde_json::to_vec(&document).unwrap()).unwrap());
    assert!(
        template(
            &serde_json::to_vec(&json!({"result":{"template":document}})).unwrap(),
            &digest
        )
        .is_err()
    );
}

#[test]
fn tool_display_context_keeps_truncation_and_only_declared_host_values() {
    let template = template(&sample("04-template"), &digest()).unwrap();
    let input = json!({"command":"short…"});
    let view = json!({"record":null,"completion":null});
    let context = template_context(
        &template,
        input.clone(),
        view.clone(),
        vec!["/command".into()],
    );
    assert_eq!(context.profile, lang::Profile::ToolRow);
    assert_eq!(context.catalog, CatalogVersion::Tool1_1);
    assert_eq!(context.execution_dialect, "1.0");
    assert!(context.references.is_empty());
    assert!(context.handles.is_empty());
    let tool = context.tool.unwrap();
    assert_eq!(tool.input.value, input);
    assert_eq!(tool.view.value, view);
    assert_eq!(serde_json::to_value(&tool.input.schema).unwrap(), json!({}));
    assert_eq!(serde_json::to_value(&tool.view.schema).unwrap(), json!({}));
    assert!(tool.truncated);
    assert_eq!(tool.truncated_fields, ["/command"]);
    assert!(
        !template_context(&template, json!({}), Value::Null, vec![])
            .tool
            .unwrap()
            .truncated
    );
}

#[test]
fn tool_display_templates_live_for_good_and_revisions_never_go_back() {
    let mut state = state();
    let digest = digest();
    state.landed(&Read::Template(digest.clone()), Ok(sample("04-template")));
    state.landed(&Read::Template(digest.clone()), Err("offline".into()));
    assert!(state.kept_template(&digest).is_some());
    let mut changed = value("02-views");
    changed["result"]["views"][&call().pin]["templateRevision"] = json!(2);
    let read = Read::Views(vec![call().pin], BTreeMap::new());
    state.landed(&read, Ok(serde_json::to_vec(&changed).unwrap()));
    state.landed(&read, Ok(sample("02-views")));
    assert!(
        matches!(state.pin(&call().pin), Some(PinView::View(view)) if view.template_revision == 2)
    );
    changed["result"]["views"][&call().pin] = json!("unavailable");
    state.landed(&read, Ok(serde_json::to_vec(&changed).unwrap()));
    assert!(state.pin(&call().pin).is_none());
}

/// An older app keeps running after a module starts publishing its rows on a
/// newer template catalog. A digest names exact bytes, so another read of such a
/// template can only bring the same answer, and whoever opens a call goes by this.
#[test]
fn a_template_for_another_catalog_is_known_as_one() {
    let mut state = state();
    // The same row template, published on a catalog this build does not know.
    let mut newer = value("04-template");
    newer["result"]["template"]["catalog"]["digest"] = json!(format!("sha256:{}", "0".repeat(64)));
    let digest = template_digest(&newer["result"]["template"]);
    let read = Read::Template(digest.clone());
    let errors = state.landed(&read, Ok(serde_json::to_vec(&newer).unwrap()));
    assert_eq!(errors.len(), 1, "its refusal is reported once");
    assert!(errors[0].contains("Unsupported"), "{errors:?}");
    assert!(state.kept_template(&digest).is_none());
    assert!(state.unsupported_template(&digest));
    // A read that never arrived says nothing about the template.
    state.landed(&Read::Template("other".into()), Err("offline".into()));
    assert!(!state.unsupported_template("other"));
}

#[test]
fn tool_display_keeps_the_completion_only_tail() {
    let page = fixture_bytes!("phone-reader-tool-tail-v7/01-page.json");
    let views = fixture_bytes!("phone-reader-tool-tail-v7/02-views.json");
    let records = fixture_bytes!("phone-reader-tool-tail-v7/03-records.json");
    let calls: Vec<_> = super::super::transcript::page_messages(page)
        .iter()
        .flat_map(|message| message.parts.iter().filter_map(Call::of))
        .collect();
    assert_eq!(calls.len(), 1);
    let call_key = calls[0].key.clone();
    let mut state = ToolDisplay::default();
    let read = Read::Views(vec![calls[0].pin.clone()], BTreeMap::new());
    assert!(state.landed(&read, Ok(views.to_vec())).is_empty());
    assert!(state.land_records(&key(), records).is_empty());
    assert_eq!(
        state
            .record(&key(), &call_key)
            .unwrap()
            .completion
            .as_ref()
            .unwrap()["tail"],
        json!([
            {"text":"running 12 tests"},
            {"text":"test result: ok. 12 passed; 0 failed","tone":"muted"},
            {"text":"warning: 1 test took over 60 s","tone":"danger"}
        ])
    );
}

/// A call whose tool carries a version, from Occipital's
/// `phone-reader-tool-versions-v6`. Its `tp2` pin identifies the tool version
/// and is sent back unchanged. The view held for it grows under that pin when
/// Occipital serves a higher revision, and the call's record then gains the field
/// the grown view declares, which was left out before.
#[test]
fn tool_display_tp2_pin_round_trips_and_its_view_grows() {
    let set = |name: &str| {
        std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures/phone-reader-tool-versions-v6")
                .join(format!("{name}.json")),
        )
        .unwrap()
    };
    let json = |name: &str| serde_json::from_slice::<Value>(&set(name)).unwrap();
    let body = |read: &Read| {
        let (op, params) = read.request().unwrap();
        let (_, _, body) = super::super::request(op, &params);
        serde_json::from_slice::<Value>(&body).unwrap()
    };
    let messages = super::super::transcript::page_messages(&set("01-page"));
    let mut calls = messages.iter().flat_map(|m| m.parts.iter());
    let call = calls.find_map(|part| Call::of(part).filter(|call| call.key == "ck_test"));
    let pin = call.expect("the sample call").pin;
    assert!(pin.starts_with("tp2:bash:"), "{pin}");

    let mut state = ToolDisplay::default();
    let read = Read::Views(vec![pin.clone()], BTreeMap::new());
    assert_eq!(
        body(&read),
        json("02-views.request"),
        "the pin goes back as served"
    );
    assert!(state.landed(&read, Ok(set("02-views"))).is_empty());
    assert_eq!(state.view_revision(&pin), Some(1));

    // The completion as Occipital first serves it, without the field its
    // view doesn't declare yet.
    let tail = |state: &ToolDisplay| {
        state
            .record(&key(), "ck_test")
            .and_then(|record| record.completion.as_ref())
            .map(|completion| completion.get("tail").is_some())
    };
    assert!(state.land_records(&key(), &set("03-records")).is_empty());
    assert_eq!(
        tail(&state),
        Some(false),
        "a field ahead of its view is left out"
    );

    let held = BTreeMap::from([(pin.clone(), 1)]);
    let read = Read::Views(vec![pin.clone()], held);
    assert_eq!(body(&read), json("04-views-grown.request"));
    assert!(state.landed(&read, Ok(set("04-views-grown"))).is_empty());
    assert_eq!(
        state.view_revision(&pin),
        Some(2),
        "the view grew under its pin"
    );
    assert_eq!(tail(&state), Some(false), "the held record still draws");
    assert!(
        state
            .land_records(&key(), &set("05-records-grown"))
            .is_empty()
    );
    assert_eq!(tail(&state), Some(true), "the grown view's field arrives");
}

/// A template of this profile, named by its digest, and the reply that serves it.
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
