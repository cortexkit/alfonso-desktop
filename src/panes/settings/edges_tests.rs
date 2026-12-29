//! Where a page's lines stand: its title, the headings of its sections and the
//! lines under them start where its cards start, a setting's description runs
//! up to the setting's control, and a module's only page carries the module's
//! name.

use alfonso_core::wire::mcp_adapter::MODULE_ID;

use super::*;
use crate::screen_tests::buttons::scene;

const SIZES: [(f32, f32); 2] = [(1440., 900.), (1000., 700.)];

/// Where `words` are drawn on the page beside the list of pages, first to
/// last. A line can be given by how it begins.
fn on_page(rt: &Runtime<App>, words: &str) -> Vec<[f32; 4]> {
    let page = rect_of(rt, &scroll(pane_id(&rt.state), "page")).unwrap();
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.rect[0] >= page[0] && e.rect[0] < page[0] + page[2])
        .filter(|e| {
            e.text
                .as_deref()
                .is_some_and(|text| text.starts_with(words))
        })
        .map(|e| e.rect)
        .collect()
}

#[test]
fn titles_headings_and_lines_start_where_the_cards_start() {
    let pages: [(&str, &[&str]); 5] = [
        (
            "settings-capy-simple",
            &[
                "Context and Memory Manager",
                "General",
                "46 more settings show under",
            ],
        ),
        (
            "settings-project-rows-override",
            &[
                "Context and Memory Manager",
                "General",
                "Saved in your personal settings",
            ],
        ),
        (
            "settings-check-task",
            &[
                "Check a task",
                "Based on saved rules",
                "Model choice",
                "Other models",
            ],
        ),
        (
            "settings-routing-tasks",
            &["AI Model Routing", "Who does what"],
        ),
        ("settings-routing-chats", &["AI Model Routing"]),
    ];
    for size in SIZES {
        for (name, lines) in pages {
            let rt = scene(name, size);
            let title = on_page(&rt, lines[0])[0];
            for line in &lines[1..] {
                // What lies below a small window's foot isn't drawn.
                let found = on_page(&rt, line);
                assert!(size == SIZES[1] || !found.is_empty(), "{line} in {name}");
                for rect in found {
                    assert!(
                        (rect[0] - title[0]).abs() <= 0.5,
                        "{line:?} at {}, the title at {}: {name} at {size:?}",
                        rect[0],
                        title[0]
                    );
                }
            }
        }
    }
}

/// The link at the end of a heading ends where the cards end, and the link
/// back to every task starts where they start.
#[test]
fn routings_links_end_and_start_with_the_cards() {
    use alfonso_core::panes::settings::routing_page::words::{ALL_TASKS, SIMULATE_A_JOB};
    let rt = scene("settings-routing-tasks", SIZES[0]);
    let title = on_page(&rt, "AI Model Routing")[0];
    let scope = rect_of(&rt, &scope_picker::key(pane_id(&rt.state))).unwrap();
    let simulate = on_page(&rt, SIMULATE_A_JOB)[0];
    let (ends, right) = (simulate[0] + simulate[2], scope[0] + scope[2]);
    assert!((ends - right).abs() <= 0.5, "{ends} and {right}");

    let rt = scene("settings-routing-chats", SIZES[0]);
    let back = on_page(&rt, ALL_TASKS)[0];
    assert!((back[0] - title[0]).abs() <= 0.5, "{back:?} {title:?}");
}

/// A description takes the row's width up to what stands before the control,
/// less a gap: one that fits there is one line.
#[test]
fn a_description_runs_up_to_the_control() {
    for size in SIZES {
        let rt = scene("settings-fleet-aft", size);
        let pane = pane_id(&rt.state);
        let words = "In OpenCode, update the AFT plugin automatically";
        let description = on_page(&rt, words)[0];
        let mark = rect_of(&rt, &fields::source_key(pane, "/auto_update")).unwrap();
        let gap = mark[0] - (description[0] + description[2]);
        assert!((gap - 24.).abs() <= 0.5, "{gap} at {size:?}");
    }
    let rt = scene("settings-fleet-aft", SIZES[0]);
    let description = on_page(&rt, "In OpenCode, update the AFT plugin automatically")[0];
    let short = on_page(&rt, "Choose a type checker for each language")[0];
    assert_eq!(description[3], short[3], "one line each");
}

/// The MCP servers are all their module's settings hold, so their page has the
/// module's name and no link to a page above it, and the list of pages opens
/// it at once.
#[test]
fn a_modules_only_page_carries_the_modules_name() {
    for size in SIZES {
        let mut rt = scene("settings-mcp-servers", size);
        let pane = pane_id(&rt.state);
        assert_eq!(on_page(&rt, words::MCP_SERVERS_ABOUT).len(), 1);
        assert!(rect_of(&rt, &super::super::pages::crumb_key(pane, 0)).is_none());
        let heading = rt
            .elements()
            .into_iter()
            .filter(|e| e.role == "heading" && !e.exiting)
            .filter_map(|e| e.label)
            .find(|label| label == "MCP Servers" || label == "Servers");
        assert_eq!(heading.as_deref(), Some("MCP Servers"));

        let servers = Page::Values(MODULE_ID.into(), "/servers".into());
        rt.update(move |s, tx| {
            go(s, pane, Page::Appearance, tx);
            go(s, pane, Page::Module(MODULE_ID.into()), tx);
        });
        settle(&mut rt, 3);
        assert_eq!(*shown_page(&rt.state, crate::state::FIRST), servers);
        assert!(!on_page(&rt, words::MCP_SERVERS_ABOUT).is_empty());
    }
}
