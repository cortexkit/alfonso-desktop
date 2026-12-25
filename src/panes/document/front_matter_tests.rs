use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use alfonso_core::history::Document;
use rune::Runtime;
use serde_json::Value;

use super::open;
use crate::{
    screen_tests::{rect_of, window_of},
    state::App,
};

fn reader(source: &str) -> Runtime<App> {
    let mut rt = window_of((1250., 850.));
    let bytes = Arc::from(source.as_bytes());
    rt.update(move |s, tx| {
        open(
            s,
            Document::Held {
                known: None,
                name: "Garden survey.md".into(),
                mime: "text/markdown".into(),
                bytes,
            },
            Some(tx),
        );
    });
    let until = Instant::now() + Duration::from_secs(5);
    while rect_of(&rt, super::find::MARKDOWN_SCROLL).is_none() {
        assert!(Instant::now() < until, "the formatted reader did not open");
        rt.frame(0.);
    }
    rt
}

fn keyed<'a>(node: &'a Value, key: &str) -> Option<&'a Value> {
    if node["key"].as_str() == Some(key) {
        return Some(node);
    }
    node["children"]
        .as_array()?
        .iter()
        .find_map(|child| keyed(child, key))
}

#[test]
fn formatted_front_matter_draws_selectable_columns_with_standard_table_roles() {
    let mut rt = reader("---\ntitle: 'North garden'\ntags: [sun, rain]\n---\n# Planting plan\n");
    let a11y = rt.accessibility_json();
    let table = keyed(&a11y, "document-front-matter-table").expect("YAML front matter is a table");
    assert_eq!(table["role"], "table");
    let rows = table["children"]
        .as_array()
        .expect("the table has a header and a data row");
    assert_eq!(rows.len(), 2);
    for (row, role, labels) in [
        (&rows[0], "column-header", ["title", "tags"]),
        (&rows[1], "cell", ["North garden", "[sun, rain]"]),
    ] {
        assert_eq!(row["role"], "row");
        let cells = row["children"]
            .as_array()
            .expect("the row has readable cells");
        assert_eq!(cells.len(), 2);
        for (cell, label) in cells.iter().zip(labels) {
            assert_eq!(cell["role"], role);
            assert!(
                has_accessible_name(cell, label),
                "{label:?} is spoken in its column: {cell}"
            );
        }
    }

    let metadata = rect_of(&rt, "document-front-matter-table").unwrap();
    let ordinary = reader(
        "| title | tags |\n| --- | --- |\n| North garden | `[sun, rain]` |\n\n# Planting plan\n",
    );
    let table_rect = ordinary
        .elements()
        .into_iter()
        .find(|el| el.role == "table")
        .expect("ordinary Markdown draws the table")
        .rect;
    assert_eq!(
        metadata, table_rect,
        "the first blocks have the same inset and table layout"
    );
    assert!(
        rt.elements().iter().any(|el| {
            el.text.as_deref() == Some("Planting plan") && el.rect[1] >= metadata[1] + metadata[3]
        }),
        "the body starts below the table"
    );

    for words in ["title", "North garden"] {
        let path = rt
            .elements()
            .into_iter()
            .find(|el| {
                el.path.contains("/document-front-matter-table/")
                    && el.text.as_deref() == Some(words)
            })
            .unwrap()
            .path;
        rt.update(move |_, tx| tx.select_text(path, 0..words.len()));
        let until = Instant::now() + Duration::from_secs(5);
        while !rt
            .selection()
            .is_some_and(|selection| selection.text() == words)
        {
            assert!(Instant::now() < until, "the {words:?} cell is selectable");
            rt.frame(0.);
        }
    }
}

fn has_accessible_name(node: &Value, words: &str) -> bool {
    node["name"]
        .as_str()
        .is_some_and(|name| name.contains(words))
        || node["children"].as_array().is_some_and(|children| {
            children
                .iter()
                .any(|child| has_accessible_name(child, words))
        })
}

#[test]
fn formatted_front_matter_draws_toml_and_unassigned_yaml_as_code() {
    for (source, code) in [
        (
            "+++\ntitle = 'North garden'\n+++\n# Planting plan\n",
            "title = 'North garden'",
        ),
        (
            "---\n- sun\n- rain\n---\n# Planting plan\n",
            "- sun\n- rain",
        ),
    ] {
        let rt = reader(source);
        assert!(rect_of(&rt, "document-front-matter-table").is_none());
        assert!(rect_of(&rt, "document-front-matter-code").is_some());
        assert!(
            rt.elements()
                .iter()
                .any(|el| el.role == "code" && el.text.as_deref() == Some(code)),
            "metadata source appears verbatim without the delimiters"
        );
    }
}
