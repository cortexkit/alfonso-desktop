//! The second recording supplies the two documents the first one names.

use alfonso_core::wire::tool_display::{self, PinView, Read, ViewAnswer};
use serde_json::{Value, json};

#[test]
fn the_live_command_requests_the_recorded_row_and_page_by_digest() {
    let views = tool_display::views(include_bytes!(
        "../../../fixtures/phone-reader-tool-live-v1/02-views.json"
    ))
    .unwrap();
    assert!(views.skipped.is_empty());
    assert_eq!(views.values.len(), 1);
    let ViewAnswer::Kept(PinView::View(view)) = views.values.into_values().next().unwrap() else {
        panic!("the recorded command has a view");
    };
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/phone-reader-tool-live-v2");
    for (name, digest, profile) in [
        (
            "12-template-row",
            view.row.unwrap(),
            occipital_lang::Profile::ToolRow,
        ),
        (
            "13-template-page",
            view.page.unwrap(),
            occipital_lang::Profile::ToolPage,
        ),
    ] {
        let bytes =
            |suffix: &str| std::fs::read(folder.join(format!("{name}{suffix}.json"))).unwrap();
        let (op, params) = Read::Template(digest.clone()).request().unwrap();
        let request: Value = serde_json::from_slice(&bytes(".request")).unwrap();
        assert_eq!(json!({"method":op.name(), "params":params}), request);
        let doc = tool_display::template(&bytes(""), &digest).unwrap();
        assert_eq!(doc.profile, profile);
    }
}
