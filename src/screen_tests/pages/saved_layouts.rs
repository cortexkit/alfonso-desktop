use super::Config;
use crate::views::ViewsFile;
use alfonso_core::views::{Component, Pages, SavedViews};
use serde_json::{Value, json};

fn saved(active: &str, strip: &str) -> Value {
    json!({
        "pages":true, "scope":"session_cache", "focus":"stack_cache", "rail_open":true,
        "closed_pages":[{"at":1, "page":{"name":"page-89", "template":"Fleet",
            "root":{"type":"pane","id":1,"component":"session_cache"}}}],
        "views":[
            {"name":"page-21", "template":"Fleet", "customized":true,"title":"session_cache", "locked":true,
             "root":{"type":"split", "axis":"column", "children":[
                {"size":{"px":200.0},"node":{"type":"pane","id":14,"component":active,
                    "tabs":["session_cache", "needs", "stack_cache", "fleet"]}},
                {"size":{"fr":1.0},"node":{"type":"pane","id":12,"component":"fleet"}},
                {"size":{"px":60.0},"node":{"type":"pane","id":99,"component":strip}}
            ]}},
            {"name":"Focus", "template":"Focus", "customized":true,
                "root":{"type":"group","id":5,"agent":"stack_cache", "root":{
                    "type":"pane","id":3,"component":"transcript", "tabs":["cache","transcript"]}}}
        ]
    })
}

#[test]
fn retiring_panes_preserves_titles_ids_and_old_chat_rewrites_in_the_same_file() {
    for selected in ["needs", "session_cache", "stack_cache", "fleet"] {
        for retired in ["stack_cache", "session_cache"] {
            let file = Config::new();
            let original = saved(selected, retired).to_string();
            std::fs::write(file.file(), &original).unwrap();
            for read_only in [true, false] {
                let (store, opened) = ViewsFile::open(Some(&file.0), read_only);
                let pages = Pages::initial(Some(
                    opened.expect("both file readers accept a retired pane"),
                ));
                let fleet = pages.get("page-21").unwrap();
                assert!(fleet.locked && fleet.customized);
                assert_eq!(fleet.title.as_deref(), Some("session_cache"));
                assert!(
                    fleet.next_node_id() > 99,
                    "a new pane must not reuse a retired id"
                );
                assert_eq!(
                    pages.get("Focus").unwrap().root.panes(),
                    [(3, Component::Chat)]
                );
                let saved: Value = serde_json::from_str(&pages.to_text().unwrap()).unwrap();
                // The earlier build's workspace is kept as the list it
                // stands for, under the key this build writes.
                assert_eq!(saved["scope"], Value::Null);
                assert_eq!(
                    saved["rail_list"],
                    json!({"sort": "asks", "choices": [{"workspace": "session_cache"}]})
                );
                assert_eq!(saved["focus"], "stack_cache");
                assert_eq!(saved["rail_open"], true);
                assert_eq!(saved["next_page_id"], 90);
                let children = &saved["views"][0]["root"]["children"];
                assert_eq!(children.as_array().unwrap().len(), 2);
                assert_eq!(children[0]["size"]["px"], 200.0);
                assert_eq!(children[0]["node"]["id"], 14);
                assert_eq!(children[0]["node"]["tabs"], json!(["needs", "fleet"]));
                if matches!(selected, "needs" | "fleet") {
                    assert_eq!(children[0]["node"]["component"], selected);
                }
                assert_eq!(children[1]["node"]["id"], 12);
                assert_eq!(saved["views"][1]["root"]["agent"], "stack_cache");
                store.save(&pages, read_only);
                let after = std::fs::read_to_string(file.file()).unwrap();
                assert!(!file.0.join("views.unreadable.json").exists());
                if read_only {
                    assert_eq!(original, after);
                } else {
                    assert_eq!(after, pages.to_text().unwrap());
                    let again = ViewsFile::open(Some(&file.0), false).1.unwrap();
                    assert_eq!(Pages::initial(Some(again)).to_text().unwrap(), after);
                }
            }
        }
    }
}

#[test]
fn a_bad_tabs_field_is_not_swallowed_together_with_a_retired_pane() {
    let mut broken = saved("stack_cache", "session_cache");
    broken["views"][0]["root"]["children"][0]["node"]["tabs"] = json!(17);
    let text = broken.to_string();
    assert!(Pages::from_text(&text).is_err());
    assert!(SavedViews::from_text(&text).is_err());
}
