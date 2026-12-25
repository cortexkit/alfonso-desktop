//! Tests of `crate::wire::tool_display::shell_page` that need a page: its words, rows or controls.

use super::tool_display::tree_json;
use crate::panes::call_dialog::page;
use crate::panes::call_dialog::page::ShellOutput;
use lang::Decimal;
use lang::Height;
use lang::LayoutContext;
use lang::MeasureRevision;
use lang::Metrics;
use lang::Network;
use lang::Placement;
use lang::TextStyle;
use occipital_lang as lang;
use serde_json::Value;

// Occipital recorded the sample page's height with 20 units per line and
// one width unit per UTF-8 byte, so the result does not depend on fonts.
struct Fixed;

impl Metrics for Fixed {
    fn l(&self, _: TextStyle) -> Decimal {
        Decimal::from_integer(20).unwrap()
    }

    fn t(&self, _: &str, _: TextStyle, _: Decimal, _: Option<u32>) -> Decimal {
        Decimal::from_integer(20).unwrap()
    }

    fn tw(&self, text: &str, _: TextStyle) -> Decimal {
        Decimal::from_integer(text.len() as i128).unwrap()
    }
}

fn measure(tree: &lang::Tree) {
    let vector: Value = serde_json::from_slice(fixture_bytes!(
        "occipital-template-rows-v25/measure-tree-shell-page.json"
    ))
    .unwrap();
    let parse = |text: &Value| serde_json::from_str::<Value>(text.as_str().unwrap()).unwrap();
    let request = &vector["request"];
    assert_eq!(tree_json(tree), parse(&request["tree_json"]));
    let layout = parse(&request["layout_json"]);
    assert_eq!(layout["network"], "yes");
    assert_eq!(layout["placement"], "page");
    let measured = lang::measure(
        &MeasureRevision {
            instance_epoch: 0,
            revision: 0,
            state_hash: "",
            tree,
            first: None,
        },
        &LayoutContext {
            width: Decimal::from_integer(layout["width"].as_str().unwrap().parse().unwrap())
                .unwrap(),
            content_size_category: layout["content_size_category"].as_str().unwrap().into(),
            network: Network::Yes,
            placement: Placement::Page,
        },
        &Fixed,
    )
    .unwrap();
    let expected = parse(&vector["response"]);
    let Height::Known(height) = measured.height else {
        panic!("the shell page fallback has a known height");
    };
    assert_eq!(
        height.to_string(),
        expected["height"]["known"].as_str().unwrap()
    );
    let boxes = expected["boxes"].as_array().unwrap();
    assert_eq!(measured.boxes.len(), boxes.len());
    for (actual, expected) in measured.boxes.iter().zip(boxes) {
        assert_eq!(actual.path, expected["path"].as_str().unwrap());
        assert_eq!(
            actual.height.to_string(),
            expected["height"].as_str().unwrap()
        );
        assert_eq!(
            actual.width.to_string(),
            expected["width"].as_str().unwrap()
        );
        assert_eq!(actual.state, lang::RenderState::Ready);
    }
}

pub(super) fn check(name: &str, tree: &lang::Tree) {
    assert!(!page::drawable(tree), "shell output is page-only: {name}");
    let task = name == "template-shell-page-task";
    assert!(matches!(
        (task, ShellOutput::first(&tree.blocks)),
        (true, Some(ShellOutput::Task("bg_7f3a"))) | (false, Some(ShellOutput::Call))
    ));
    assert_eq!(
        page::copy_text(tree, &[], 0).as_deref(),
        Some("cargo test --workspace\nWaiting for output…\nRun the tests")
    );
    assert_eq!(
        page::copy_text_with_shell(tree, &[], 0, |_| Some("output arrived")).as_deref(),
        Some("cargo test --workspace\noutput arrived\nRun the tests")
    );
    if task {
        measure(tree);
    }
}
