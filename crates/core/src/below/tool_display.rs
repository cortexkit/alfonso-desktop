//! Tests of `crate::wire::tool_display` that need a page: its words, rows or controls.

use crate::wire::tool_display::*;
use occipital_lang as lang;
use occipital_registry::digest::sha256_digest;
use serde_json::Value;
use serde_json::json;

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

fn digest() -> String {
    value("04-template.request")["params"]["digest"]
        .as_str()
        .unwrap()
        .into()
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
fn the_page_draws_a_pending_read_a_result_and_a_refusal_as_the_phone_does() {
    use base64::Engine;
    let result: Value = serde_json::from_str(fixture!(
        "phone-reader-view-read-v2/02-read-record-ids.json"
    ))
    .unwrap();
    let refused: Value =
        serde_json::from_str(fixture!("phone-reader-view-read-v2/05-ids-absent.json")).unwrap();
    for (name, expected_read) in [
        ("pending", Value::Null),
        ("ready", json!({"status":"ready","value":result["result"]})),
        ("failed", json!({"status":"failed","code":refused["code"]})),
    ] {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/occipital-template-rows-v29")
            .join(format!("template-page-read-{name}.json"));
        let vector: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        let context: Value =
            serde_json::from_str(vector["request"]["ctx_json"].as_str().unwrap()).unwrap();
        let tool = &context["context"]["tool"];
        let view = &tool["view"]["value"];
        assert_eq!(view.pointer("/reads/output"), Some(&expected_read));
        let source = base64::engine::general_purpose::STANDARD
            .decode(vector["request"]["src"].as_str().unwrap())
            .unwrap();
        let mut template = template(&sample("04-template"), &digest()).unwrap();
        template.profile = lang::Profile::ToolPage;
        template.source = String::from_utf8(source).unwrap();
        let tree = evaluate(
            &template,
            tool["input"]["value"].clone(),
            view.clone(),
            Vec::new(),
            0,
            "UTC",
        )
        .unwrap();
        let expected: Value = serde_json::from_str(vector["response"].as_str().unwrap()).unwrap();
        assert_eq!(tree_json(&tree), expected["tree"], "{name}");
        assert!(!tree.blocks.is_empty());
        assert!(crate::panes::call_dialog::page::drawn_page(&tree), "{name}");
    }
}

#[test]
fn a_page_can_show_an_input_fact_without_an_input_schema() {
    // The view carries no schema for the input. Keep the requested message
    // number numeric so the viewer can format it.
    let mut page = template(&sample("04-template"), &digest()).unwrap();
    page.profile = lang::Profile::ToolPage;
    page.source = r#"<Facts>
<Fact label="From" value={input.start} />
<Fact label="To" value={input.end ?? 250} />
</Facts>"#
        .into();
    for (input, end) in [
        (json!({"start": 120, "end": 121}), "121"),
        (json!({"start": 120}), "250"),
    ] {
        let tree = evaluate(&page, input, json!({}), vec![], 0, "UTC").unwrap();
        let rendered = tree_json(&tree);
        let facts = &rendered["k"][0]["k"];
        assert_eq!(facts[0]["p"]["value"], json!({"number": "120"}));
        assert_eq!(facts[1]["p"]["value"], json!({"number": end}));
        assert!(crate::panes::call_dialog::page::drawn_page(&tree));
    }
}

#[test]
fn tool_display_evaluation_matches_every_template_vector() {
    let template = template(&sample("04-template"), &digest()).unwrap();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/occipital-template-rows-v25");
    let mut vectors: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("template-") && name.ends_with(".json"))
        })
        .collect();
    vectors.sort();
    assert_eq!(vectors.len(), 21);
    for path in vectors {
        let name = path.file_stem().unwrap().to_str().unwrap();
        let vector: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let context: Value =
            serde_json::from_str(vector["request"]["ctx_json"].as_str().unwrap()).unwrap();
        let tool = &context["context"]["tool"];
        use base64::Engine;
        let source = String::from_utf8(
            base64::engine::general_purpose::STANDARD
                .decode(vector["request"]["src"].as_str().unwrap())
                .unwrap(),
        )
        .unwrap();
        // These examples use a smaller command template than the live chat:
        // only the latter also shows commands still waiting for a result.
        if name.starts_with("template-bash-row-")
            && !name.contains("narrow")
            && !name.contains("preview")
            && !name.contains("one-line")
        {
            assert_eq!(
                sha256_digest(source.as_bytes()),
                "sha256:6a76ec6a8ab0038dfef09b9359fc28cfe3d5417b2e51dcb74acecfefdb735ac6"
            );
        }
        let mut template = template.clone();
        template.source = source;
        template.profile = serde_json::from_value(context["context"]["profile"].clone()).unwrap();
        // None of these examples supplies a clock or zone.
        let tree = evaluate(
            &template,
            tool["input"]["value"].clone(),
            tool["view"]["value"].clone(),
            serde_json::from_value(tool["truncated_fields"].clone()).unwrap(),
            0,
            "UTC",
        )
        .unwrap();
        let expected: Value = serde_json::from_str(vector["response"].as_str().unwrap()).unwrap();
        assert_eq!(tree_json(&tree), expected["tree"], "{name}");
        use crate::panes::call_dialog::page;
        assert!(
            crate::panes::call_view::page::complete(&tree),
            "the page must be drawable from its parts: {name}"
        );
        if name.ends_with("-parts") {
            // The older-parts rule alone never draws the newer parts; the
            // dialog draws them because every one of them lowers.
            assert!(!page::drawable_page(&tree), "older rule: {name}");
            assert!(page::drawn_page(&tree), "the page must draw: {name}");
            super::tool_display_page_parts::check(name, &tree);
        } else if template.profile == lang::Profile::ToolPage {
            assert!(page::drawable_page(&tree), "the page must draw: {name}");
            assert!(page::drawn_page(&tree), "the page must draw: {name}");
        }
        if name.starts_with("template-shell-page-") {
            super::tool_display_shell_page::check(name, &tree);
        }
        if name.starts_with("template-write-page-") {
            assert!(!page::drawable(&tree), "file content is page-only: {name}");
            assert_eq!(
                page::copy_text(&tree, &[], 0).as_deref(),
                expected["tree"]["k"][0]["p"]["text"].as_str(),
                "the page's Copy keeps the file's line endings: {name}"
            );
        }
        if name == "template-patch-page-two-files" {
            assert!(page::several_named_diffs(&tree));
        }
    }
}
