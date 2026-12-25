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
    super::super::transcript::page(&sample("01-page-with-call-keys"))
        .unwrap()
        .messages
        .iter()
        .flat_map(|m| m.parts.iter().filter_map(Call::of))
        .collect()
}
fn state() -> ToolDisplay {
    let mut state = ToolDisplay::default();
    state.shown(&key(), calls());
    let request = state
        .due(0)
        .into_iter()
        .find(|r| matches!(r, Read::Views(..)))
        .unwrap();
    assert!(state.landed(&request, Ok(sample("02-views"))).is_empty());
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
fn finish(state: &mut ToolDisplay, reads: Vec<Read>) {
    for read in reads {
        state.landed(&read, Err("offline".into()));
    }
}
fn record_keys(reads: &[Read]) -> Vec<String> {
    reads
        .iter()
        .flat_map(|r| match r {
            Read::Records(_, calls) => calls.clone(),
            _ => Vec::new(),
        })
        .collect()
}

#[test]
fn tool_display_pinned_requests_and_replies() {
    for name in [
        "02-views",
        "03-views-held",
        "04-template",
        "05-records",
        "06-detail",
        "07-records-watch-open",
        "08-records-watch-hint",
        "09-records-watch-pins",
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
            "session.tool_records" => Read::Records(
                key(),
                serde_json::from_value(p["callKeys"].clone()).unwrap(),
            )
            .request(),
            "session.tool_detail" => {
                Read::Detail(key(), p["callKey"].as_str().unwrap().into()).request()
            }
            "session.tool_records_watch" => (Op::OccipitalToolRecordsWatch, watch_params(&key())),
            other => panic!("unexpected {other}"),
        };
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
    let first = state.due(0);
    assert!(
        !first
            .iter()
            .any(|r| matches!(r, Read::Views(p, _) if p.contains(&new)))
    );
    finish(&mut state, first);
    let mut visible = calls();
    let mut new_call = call.clone();
    new_call.pin = new.clone();
    new_call.key = "new".into();
    visible.push(new_call);
    state.shown(&key(), visible);
    let due = state.due(0);
    assert!(
        due.iter()
            .any(|r| matches!(r, Read::Views(p, _) if p.contains(&new)))
    );
    assert!(
        !due.iter()
            .any(|r| matches!(r, Read::Views(p, _) if p.contains(&unknown)))
    );
    let unavailable = due
        .iter()
        .find(|r| matches!(r, Read::Views(p, _) if p.contains(&new)))
        .unwrap();
    state.landed(unavailable, Ok(sample("02-views")));
    assert!(
        state.pin(&new).is_none(),
        "an unavailable answer must not be kept as unknown"
    );
    finish(&mut state, due);
    state.watch_notice(&key(), notice(&sample("09-records-watch-pins")).unwrap());
    let held = state
        .due(0)
        .into_iter()
        .find(|r| matches!(r, Read::Views(..)))
        .unwrap();
    assert!(
        matches!(&held, Read::Views(pins, revisions) if pins == std::slice::from_ref(&call.pin) && revisions[&call.pin] == 1)
    );
    state.landed(&held, Ok(sample("03-views-held")));
    assert!(matches!(state.pin(&call.pin), Some(PinView::View(v)) if v.template_revision == 1));
    state.landed(&held, Err("offline".into()));
    assert!(matches!(state.pin(&call.pin), Some(PinView::View(v)) if v.template_revision == 1));
}

#[test]
fn tool_display_records_are_immutable_absence_retries_and_loading_expires() {
    let mut state = state();
    let reads = state.due(0);
    let read = reads
        .iter()
        .find(|r| matches!(r, Read::Records(..)))
        .unwrap()
        .clone();
    state.landed(&read, Ok(sample("13-records-after-completion")));
    let original = state.record(&key(), "ck_ls").unwrap().clone();
    assert!(original.completion.is_some());
    state.landed(&read, Ok(br#"{"result":{"calls":{"ck_ls":{"record":{"wrong":true},"detail":true}},"loadingWindowMs":5000}}"#.to_vec()));
    assert_eq!(state.record(&key(), "ck_ls"), Some(&original));
    let mut missing = call();
    missing.key = "missing".into();
    missing.finished_at_ms = Some(100);
    state.shown(&key(), vec![call(), missing.clone()]);
    let reads = state.due(101);
    assert_eq!(record_keys(&reads), ["missing"]);
    finish(&mut state, reads);
    state.shown(&key(), vec![missing.clone()]);
    let retry = state.due(5099);
    assert_eq!(record_keys(&retry), ["missing"]);
    finish(&mut state, retry);
    state.shown(&key(), vec![missing]);
    assert!(record_keys(&state.due(5100)).is_empty());
}

#[test]
fn the_held_call_gains_its_completion_and_then_its_detail_on_the_same_watch() {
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
    display.open(&key(), "ck_ls");
    let detail = Read::Detail(key(), "ck_ls".into());
    for request in display.due(0) {
        let reply = match &request {
            Read::Records(..) => sample("05-records"),
            Read::Template(d) if *d == digest() => sample("04-template"),
            _ => {
                display.landed(&request, Err("not available yet".into()));
                continue;
            }
        };
        assert!(display.landed(&request, Ok(reply)).is_empty());
    }
    let first = display.record(&key(), "ck_ls").unwrap().clone();
    assert!(!first.detail && first.completion.is_none());
    assert_eq!(first.record.as_ref().unwrap()["outcome"], "held");
    assert_row_badge(&display, "Running");
    for (hint, reply, with_detail) in [
        (
            "12-records-watch-completion",
            "13-records-after-completion",
            false,
        ),
        ("14-records-watch-detail", "15-records-after-detail", true),
    ] {
        display.watch_notice(&key(), notice(&sample(hint)).unwrap());
        let reads = display.due(u64::MAX);
        assert_eq!(record_keys(&reads), ["ck_ls"]);
        let request = reads
            .iter()
            .find(|r| matches!(r, Read::Records(..)))
            .unwrap();
        display.landed(request, Ok(sample(reply)));
        let now = display.record(&key(), "ck_ls").unwrap();
        assert_eq!(now.record, first.record);
        assert_eq!(now.completion.as_ref().unwrap()["outcome"], "success");
        assert_eq!(now.detail, with_detail);
        assert_row_badge(&display, "Done");
        let due = display.due(u64::MAX);
        assert_eq!(due.contains(&detail), with_detail);
        assert!(record_keys(&due).is_empty());
    }
}

#[test]
fn a_call_can_gain_a_completion_after_its_held_record_was_read() {
    let mut state = state();
    let read = state
        .due(0)
        .into_iter()
        .find(|r| matches!(r, Read::Records(..)))
        .unwrap();
    let completion =
        value("13-records-after-completion")["result"]["calls"]["ck_ls"]["completion"].clone();
    assert!(completion.is_object());
    state.landed(&read, Ok(sample("05-records")));
    let first = state.record(&key(), "ck_ls").unwrap().clone();
    assert!(first.completion.is_none());
    assert_eq!(first.record.as_ref().unwrap()["outcome"], "held");
    let notice = Notice::Calls(vec!["ck_ls".into()]);
    state.watch_notice(&key(), notice.clone());
    state.watch_notice(&key(), notice);
    let due = state.due(u64::MAX);
    assert_eq!(record_keys(&due), ["ck_ls"]);
    assert!(record_keys(&state.due(u64::MAX)).is_empty());
    state.landed(&due[0], Ok(sample("13-records-after-completion")));
    let after = state.record(&key(), "ck_ls").unwrap();
    assert_eq!(after.completion.as_ref(), Some(&completion));
    assert_eq!(after.record, first.record);
    assert!(record_keys(&state.due(u64::MAX)).is_empty());
}

#[test]
fn a_completion_notice_while_reading_survives_the_earlier_snapshot() {
    let mut state = state();
    let read = state
        .due(0)
        .into_iter()
        .find(|r| matches!(r, Read::Records(..)))
        .unwrap();
    state.watch_notice(&key(), Notice::Calls(vec!["ck_ls".into()]));
    assert!(record_keys(&state.due(u64::MAX)).is_empty());
    state.landed(&read, Ok(sample("05-records")));
    assert!(state.record(&key(), "ck_ls").unwrap().completion.is_none());
    let due = state.due(u64::MAX);
    assert_eq!(record_keys(&due), ["ck_ls"]);
    state.landed(&due[0], Ok(sample("13-records-after-completion")));
    assert!(state.record(&key(), "ck_ls").unwrap().completion.is_some());
}

#[test]
fn a_detail_that_arrives_after_opening_gets_one_new_read() {
    let mut state = state();
    state.open(&key(), "ck_edit");
    let mut before = value("05-records");
    before["result"]["calls"]["ck_edit"]["detail"] = json!(false);
    for read in state.due(0) {
        if matches!(read, Read::Records(..)) {
            state.landed(&read, Ok(serde_json::to_vec(&before).unwrap()));
        } else {
            state.landed(&read, Err("not available yet".into()));
        }
    }
    assert!(!state.record(&key(), "ck_edit").unwrap().detail);
    state.watch_ended(&key());
    let again = state.due(u64::MAX);
    let record = again
        .iter()
        .find(|r| matches!(r, Read::Records(..)))
        .unwrap();
    assert!(record_keys(&again).contains(&"ck_edit".into()));
    state.landed(record, Ok(sample("05-records")));
    assert!(state.record(&key(), "ck_edit").unwrap().detail);
    let detail = Read::Detail(key(), "ck_edit".into());
    assert!(state.due(u64::MAX).contains(&detail));
    state.landed(&detail, Ok(sample("06-detail")));
    assert!(state.kept_detail(&key(), "ck_edit").is_some());
    assert!(!state.due(u64::MAX).contains(&detail));
}

#[test]
fn tool_display_watch_open_hints_pins_and_end() {
    let mut state = state();
    let reads = state.due(u64::MAX);
    finish(&mut state, reads);
    state.watch_notice(&key(), notice(&sample("07-records-watch-open")).unwrap());
    let reads = state.due(u64::MAX);
    assert!(record_keys(&reads).contains(&"ck_ls".into()));
    finish(&mut state, reads);
    // A hint for a call with no view still cannot cause a records read.
    state.watch_notice(&key(), notice(&sample("08-records-watch-hint")).unwrap());
    assert!(record_keys(&state.due(u64::MAX)).is_empty());
    state.watch_ended(&key());
    assert!(record_keys(&state.due(u64::MAX)).contains(&"ck_ls".into()));
    state.watch_notice(&key(), notice(&sample("09-records-watch-pins")).unwrap());
    assert!(state.due(0).iter().any(|r| matches!(r, Read::Views(..))));
}

#[test]
fn tool_display_read_limits_and_bad_rows_are_independent() {
    assert!(records_params(&key(), &vec!["call".into(); 101]).is_err());
    let mut state = ToolDisplay::default();
    let mut many = Vec::new();
    for i in 0..201 {
        let mut call = call();
        call.key = format!("c{i:03}");
        call.pin = format!("p{i:03}");
        many.push(call);
    }
    state.shown(&key(), many.clone());
    let reads = state.due(0);
    assert_eq!(reads.len(), 4);
    for read in reads {
        let Read::Views(pins, _) = &read else {
            panic!()
        };
        assert!(pins.len() <= 64);
        let view = value("02-views")["result"]["views"][&call().pin].clone();
        let values: serde_json::Map<_, _> =
            pins.iter().map(|p| (p.clone(), view.clone())).collect();
        state.landed(
            &read,
            Ok(serde_json::to_vec(&json!({"result":{"views":values}})).unwrap()),
        );
    }
    let reads = state.due(0);
    assert_eq!(
        reads
            .iter()
            .filter(|r| matches!(r, Read::Records(..)))
            .count(),
        3
    );
    assert!(
        reads
            .iter()
            .all(|r| !matches!(r, Read::Records(_, calls) if calls.len()>100))
    );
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

#[test]
fn tool_display_watch_budget_newest_first_and_fallback() {
    let mut state = state();
    for i in 0..8 {
        state.shown(&("opencode2".into(), format!("s{i}")), vec![call()]);
    }
    let chosen = state.watch_sessions(6 * 3 + 4);
    assert_eq!(
        chosen,
        vec![
            ("opencode2".into(), "s7".into()),
            ("opencode2".into(), "s6".into())
        ]
    );
    assert!(state.watch_sessions(24).is_empty());
    let mut current = state.watch_sessions(18);
    let plan = state.watch_plan(24, &current);
    current.reverse();
    assert_eq!(
        plan.close, current,
        "close oldest first before opening replacements"
    );
    assert!(plan.open.is_empty());
    assert_eq!(state.watch_plan(22, &[]).open, chosen);
    assert!(state.watch_sessions(25).is_empty());
    state.hidden(&chosen[0]);
    assert_eq!(state.watch_sessions(23), vec![chosen[1].clone()]);
    let reads = state.due(0);
    finish(&mut state, reads);
    state.shown(&key(), vec![call()]);
    assert!(
        record_keys(&state.due(0)).contains(&"ck_ls".into()),
        "no watch is needed for fresh draw fallback reads"
    );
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
fn tool_display_slots_expire_and_detail_is_on_demand() {
    let mut state = state();
    state.landed(&Read::Template(digest()), Ok(sample("04-template")));
    let mut call = call();
    call.finished_at_ms = Some(100);
    state.landed(
        &Read::Records(key(), vec![call.key.clone()]),
        Ok(br#"{"result":{"calls":{},"loadingWindowMs":5000}}"#.to_vec()),
    );
    assert!(
        matches!(state.row(&key(), &call, 101, "UTC"), Display::Rich {slots, ..} if slots[0].state == SlotState::Loading)
    );
    assert!(
        matches!(state.row(&key(), &call, 5100, "UTC"), Display::Rich {slots, ..} if slots[0].state == SlotState::NotKept)
    );
    assert!(!state.due(0).iter().any(|r| matches!(r, Read::Detail(..))));
    state.open(&key(), "ck_edit");
    let read = state
        .due(0)
        .into_iter()
        .find(|r| matches!(r, Read::Detail(..)))
        .unwrap();
    state.landed(&read, Ok(sample("06-detail")));
    assert_eq!(
        state.kept_detail(&key(), "ck_edit").unwrap()["diff"],
        "@@ -1 +1 @@\n-a\n+b\n"
    );
    state.landed(&read, Err("offline".into()));
    assert!(state.kept_detail(&key(), "ck_edit").is_some());
}

#[test]
fn tool_display_part_members_and_cache_roundtrip() {
    let page = super::super::transcript::page(&sample("01-page-with-call-keys")).unwrap();
    let call = call();
    assert_eq!(call.truncated_fields, ["/command"]);
    assert!(call.input["command"].as_str().unwrap().ends_with('…'));
    let mut all = super::super::transcript::Transcripts::default();
    all.apply_test(&key(), super::super::transcript::Update::Page(page));
    let saved = super::super::transcript::cache::take_changed(&mut all);
    assert_eq!(saved.len(), 1);
    let value: Value = serde_json::from_slice(&saved[0].1).unwrap();
    assert_eq!(value["format"], super::super::transcript::cache::FORMAT);
    let mut back = super::super::transcript::Transcripts::default();
    let tool = value["messages"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|m| m["parts"].as_array().unwrap())
        .find(|p| p["call_key"] == "ck_ls")
        .unwrap();
    assert_eq!(tool["schema_pin"], call.pin);
    assert_eq!(tool["input"], json!(call.input));
    assert_eq!(tool["input_truncated_fields"], json!(["/command"]));
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
        "../../target/scratch/tool-display-cache-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let cache = super::super::transcript::cache::read_saved;
    super::super::transcript::cache::write_all(&dir, saved);
    super::super::transcript::cache::restore(&mut back, cache(&dir));
    let restored = back
        .of(&key())
        .unwrap()
        .messages
        .iter()
        .flat_map(|m| &m.parts)
        .filter_map(Call::of)
        .find(|c| c.key == "ck_ls")
        .unwrap();
    assert_eq!(restored, call);
    let mut old = value;
    old["format"] = json!(11);
    std::fs::write(dir.join("old.json"), serde_json::to_vec(&old).unwrap()).unwrap();
    assert_eq!(cache(&dir).len(), 1);
    assert!(!dir.join("old.json").exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn tool_display_watch_notice_during_read_is_not_lost() {
    let mut state = state();
    let first = state.due(0);
    let read = first
        .iter()
        .find(|r| matches!(r, Read::Records(..)))
        .unwrap()
        .clone();
    state.watch_notice(&key(), Notice::Calls(Vec::new()));
    assert!(
        record_keys(&state.due(0)).is_empty(),
        "do not overlap reads of one call"
    );
    state.landed(
        &read,
        Ok(br#"{"result":{"calls":{},"loadingWindowMs":5000}}"#.to_vec()),
    );
    assert!(
        record_keys(&state.due(0)).contains(&"ck_ls".into()),
        "read after the listener was established"
    );
    state.watch_notice(&key(), Notice::Pins(vec![call().pin]));
    let read = state
        .due(0)
        .into_iter()
        .find(|r| matches!(r, Read::Views(..)))
        .unwrap();
    state.watch_notice(&key(), Notice::Pins(vec![call().pin]));
    assert!(!state.due(0).iter().any(|r| matches!(r, Read::Views(..))));
    state.landed(&read, Ok(sample("03-views-held")));
    assert!(state.due(0).iter().any(|r| matches!(r, Read::Views(..))));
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
    let mut message = super::super::transcript::page(&sample("01-page-with-call-keys"))
        .unwrap()
        .messages
        .remove(0);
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
    let due = state.due(0);
    assert!(
        !due.iter()
            .any(|r| matches!(r, Read::Template(d) if d == &digest))
    );
    finish(&mut state, due);
    state.shown(&key(), calls());
    assert!(
        !state
            .due(0)
            .iter()
            .any(|r| matches!(r, Read::Template(d) if d == &digest))
    );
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
    state.shown(&key(), calls());
    assert!(state.due(0).iter().any(|r| matches!(r, Read::Views(..))));
}

/// An older app keeps running after a module starts publishing its rows on a
/// newer template catalog. Each such template is asked for once: its digest
/// names exact bytes, so another read can only bring the same answer. Before
/// this rule, every fresh draw of the chat asked for it again.
#[test]
fn a_template_for_another_catalog_is_asked_for_once() {
    let mut state = ToolDisplay::default();
    state.shown(&key(), calls());
    let views_read = state
        .due(0)
        .into_iter()
        .find(|r| matches!(r, Read::Views(..)))
        .unwrap();
    // The same row template, published on a catalog this build does not know.
    let mut newer = value("04-template");
    newer["result"]["template"]["catalog"]["digest"] = json!(format!("sha256:{}", "0".repeat(64)));
    let digest = template_digest(&newer["result"]["template"]);
    let mut views = value("02-views");
    views["result"]["views"][&call().pin]["row"] = json!(digest);
    assert!(
        state
            .landed(&views_read, Ok(serde_json::to_vec(&views).unwrap()))
            .is_empty()
    );
    let asked = |reads: &[Read]| {
        reads
            .iter()
            .any(|r| matches!(r, Read::Template(d) if d == &digest))
    };
    let first = state.due(0);
    assert!(asked(&first), "the template is asked for once");
    let errors = state.landed(
        &Read::Template(digest.clone()),
        Ok(serde_json::to_vec(&newer).unwrap()),
    );
    assert_eq!(errors.len(), 1, "and its refusal is reported once");
    assert!(errors[0].contains("Unsupported"), "{errors:?}");
    assert!(state.kept_template(&digest).is_none());
    for _ in 0..3 {
        state.shown(&key(), calls());
        let again = state.due(0);
        assert!(!asked(&again), "a fresh draw must not ask for it again");
        finish(&mut state, again);
    }

    // A read that never arrived says nothing about the template, so a fresh
    // draw still asks again.
    let page = match state.pin(&call().pin) {
        Some(PinView::View(view)) => view.page.clone().unwrap(),
        other => panic!("no view: {other:?}"),
    };
    state.landed(&Read::Template(page.clone()), Err("offline".into()));
    state.shown(&key(), calls());
    assert!(
        state
            .due(0)
            .iter()
            .any(|r| matches!(r, Read::Template(d) if d == &page)),
        "a failed read is tried again on a fresh draw"
    );
}

#[test]
fn tool_display_keeps_the_completion_only_tail() {
    let page = fixture_bytes!("phone-reader-tool-tail-v7/01-page.json");
    let views = fixture_bytes!("phone-reader-tool-tail-v7/02-views.json");
    let records = fixture_bytes!("phone-reader-tool-tail-v7/03-records.json");
    let calls: Vec<_> = super::super::transcript::page(page)
        .unwrap()
        .messages
        .iter()
        .flat_map(|message| message.parts.iter().filter_map(Call::of))
        .collect();
    assert_eq!(calls.len(), 1);
    let call_key = calls[0].key.clone();
    let mut state = ToolDisplay::default();
    state.shown(&key(), calls);
    let read = state
        .due(0)
        .into_iter()
        .find(|read| matches!(read, Read::Views(..)))
        .unwrap();
    assert!(state.landed(&read, Ok(views.to_vec())).is_empty());
    let read = state
        .due(0)
        .into_iter()
        .find(|read| matches!(read, Read::Records(..)))
        .unwrap();
    assert!(state.landed(&read, Ok(records.to_vec())).is_empty());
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
/// Occipital serves a higher revision; and the growth makes the app read the
/// call's held completion once more, so it gains the field the grown view
/// declares, which Occipital left out before.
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
        let (op, params) = read.request();
        let (_, _, body) = super::super::request(op, &params);
        serde_json::from_slice::<Value>(&body).unwrap()
    };
    let calls: Vec<Call> = super::super::transcript::page(&set("01-page"))
        .unwrap()
        .messages
        .iter()
        .flat_map(|m| m.parts.iter().filter_map(Call::of))
        .collect();
    let pin = calls
        .iter()
        .find(|call| call.key == "ck_test")
        .expect("the sample call")
        .pin
        .clone();
    assert!(pin.starts_with("tp2:bash:"), "{pin}");

    let mut state = ToolDisplay::default();
    state.shown(&key(), calls);
    let read = state
        .due(0)
        .into_iter()
        .find(|read| matches!(read, Read::Views(..)))
        .expect("the view is read");
    assert_eq!(
        body(&read),
        json("02-views.request"),
        "the pin goes back as served"
    );
    assert!(state.landed(&read, Ok(set("02-views"))).is_empty());
    let revision = |state: &ToolDisplay| match state.views.get(&pin) {
        Some(PinView::View(view)) => Some(view.template_revision),
        _ => None,
    };
    assert_eq!(revision(&state), Some(1));

    // The completion as Occipital first serves it, without the field its
    // view doesn't declare yet.
    let tail = |state: &ToolDisplay| {
        state
            .record(&key(), "ck_test")
            .and_then(|record| record.completion.as_ref())
            .map(|completion| completion.get("tail").is_some())
    };
    let read = state
        .due(0)
        .into_iter()
        .find(|read| matches!(read, Read::Records(..)))
        .expect("the record is read");
    assert_eq!(body(&read), json("03-records.request"));
    assert!(state.landed(&read, Ok(set("03-records"))).is_empty());
    assert_eq!(
        tail(&state),
        Some(false),
        "a field ahead of its view is left out"
    );

    let held = BTreeMap::from([(pin.clone(), 1)]);
    let read = Read::Views(vec![pin.clone()], held);
    assert_eq!(body(&read), json("04-views-grown.request"));
    assert!(state.landed(&read, Ok(set("04-views-grown"))).is_empty());
    assert_eq!(revision(&state), Some(2), "the view grew under its pin");

    // The grown view makes the held completion be read once more, long after
    // the call's loading window, and the old one draws until it lands.
    let read = state
        .due(u64::MAX / 2)
        .into_iter()
        .find(|read| matches!(read, Read::Records(..)))
        .expect("the grown view's calls are read again");
    assert_eq!(tail(&state), Some(false), "the held record still draws");
    assert!(state.landed(&read, Ok(set("05-records-grown"))).is_empty());
    assert_eq!(tail(&state), Some(true), "the grown view's field arrives");
    assert!(
        !state
            .due(u64::MAX / 2)
            .iter()
            .any(|read| matches!(read, Read::Records(..))),
        "it is read once, not again"
    );
}
