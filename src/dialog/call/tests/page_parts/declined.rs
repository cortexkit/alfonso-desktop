use super::*;

const RAW: &str = "Synthetic result for the Raw tab";
const SENTENCE: &str = "The provider's explanation.";

fn control(tool: &str, action: &str, result: Value, status: &str) -> Runtime<App> {
    let m = serde_json::from_value(json!({
        "messageId":"dialog-step", "ordinal":7, "role":"assistant", "parts":[{
            "type":"tool", "tool":tool, "status":status, "callKey":KEY, "schemaPin":PIN,
            "input":{"action":action}, "content":RAW
        }]
    }))
    .unwrap();
    let mut rt = open((980., 640.), m);
    let (document, digest) = template(&format!("<TextContent text=\"{SENTENCE}\" />\n"));
    views(&mut rt, &digest);
    template_read(&mut rt, document, digest);
    answer(
        &mut rt,
        |read| matches!(read, Read::Records(_, calls) if calls == &[KEY]),
        Ok(json!({"result":{"calls":{KEY:{"detail":false,
            "record":{"outcome":"held","reason":"consent"},"completion":result
        }},"loadingWindowMs":5000}})),
    );
    detail(&mut rt, Ok(json!({})));
    reached(&mut rt, |rt| {
        opened(rt).page(&rt.state).is_some() && !opened(rt).page_reading(&rt.state)
    });
    rt
}

fn body(rt: &Runtime<App>) -> Vec<String> {
    twins::inside(rt, "call-dialog-body")
        .into_iter()
        .filter_map(|el| el.text.map(|text| text.to_string()))
        .filter(|text| !text.trim().is_empty())
        .collect()
}

#[test]
fn a_declined_control_shows_the_providers_sentence_and_keeps_the_result_under_raw() {
    for (tool, action) in [
        ("browser_use", "snapshot"),
        ("computer_use", "press_element"),
    ] {
        let mut rt = control(
            tool,
            action,
            json!({"outcome":"error","reason":"consent_declined"}),
            "error",
        );
        assert_eq!(body(&rt), [SENTENCE], "{tool}");
        let clipboard = watch_clipboard(&mut rt);
        letter(&mut rt, "c");
        assert_eq!(copied(&clipboard), SENTENCE);
        letter(&mut rt, "2");
        assert_eq!(selected(&rt), Tab::Raw);
        assert!(has_text(&rt, RAW));
        letter(&mut rt, "c");
        assert_eq!(copied(&clipboard), RAW);
    }
}

#[test]
fn a_success_or_unrelated_failure_keeps_the_snapshot_view() {
    for (status, result) in [
        ("completed", json!({"outcome":"success"})),
        (
            "error",
            json!({"outcome":"error","reason":"consent_expired"}),
        ),
    ] {
        let rt = control("browser_use", "snapshot", result, status);
        assert!(matches!(
            opened(&rt).view(&rt.state),
            call_view::Body::Built(_)
        ));
        assert!(
            body(&rt)
                .iter()
                .any(|text| text.contains("Read what is on the page"))
        );
        assert!(!has_text(&rt, SENTENCE));
    }
}
