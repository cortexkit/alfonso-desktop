//! The search over a tool list, its filter menu, the empty state, rows
//! opened to their details and the description that scrolls on its own, in
//! a settled window whose requests go to the recorded stand-in for Service
//! Connections. Searching, filtering and opening rows only choose what is
//! drawn: none of them sends a change, and none lets a control drawn for one
//! tool act on another.

use rune::accesskit::Action as Access;
use rune::{Key, KeyEvent, Mods};

use super::super::actions::control_key;
use super::super::search::{clear_all_key, clear_key, field_key, filter_key, nothing_key};
use super::writes::{REMOVE, approvals, drafted, enabled, focused, press, press_at, sets, writes};
use super::*;
use alfonso_core::panes::connections::tools::find::{
    CLEAR_FILTERS, CLEAR_SEARCH, NO_MATCHES, SELECTED, TRY_ANOTHER_FILTER, TRY_ANOTHER_NAME,
};

/// Four tools: one on and destructive, found by its title; one on and read
/// only; one off that changes data; and one on whose name alone says
/// "delete".
fn four() -> Value {
    json!({ "tools": [
        tool("delete_comment", "Delete comment", "active", Value::Null, "destructive", "server"),
        tool("list_issues", "List issues", "active", Value::Null, "read", "server"),
        tool("save_issue", "Save issue", "off", Value::Null, "write", "you"),
        tool("purge_DELETED", "Empty the bin", "active", Value::Null, "destructive", "server"),
    ]})
}

/// A settled window listing `tools`, once its rows show.
fn showing(tools: Value) -> (Runtime<App>, u64) {
    let (mut rt, _) = window(move |plexus| plexus.tools = tools, |_| {});
    let pane = side_pane(&rt.state);
    wait(&mut rt, "the rows show", |rt| {
        target(rt).is_some()
            && listed_tools(rt)
                .first()
                .is_some_and(|first| live(rt, &first.name))
            && rect_of(rt, &field_key(pane)).is_some()
    });
    (rt, pane)
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    frames(rt);
}

/// Types `words` into the tool search of pane `pane`.
fn search(rt: &mut Runtime<App>, pane: u64, words: &str) {
    assert!(rt.accessibility_action(&field_key(pane), Access::Focus, None));
    rt.frame(0.);
    key(rt, Key::Text(words.into()));
}

/// The titles of the rows drawn, in order.
fn titles(rt: &Runtime<App>) -> Vec<String> {
    let pane = side_pane(&rt.state);
    let mut rows: Vec<(f32, String)> = listed_tools(rt)
        .iter()
        .enumerate()
        .filter_map(|(index, tool)| {
            let title = control_key(pane, &id_at(rt, index), "open");
            rect_of(rt, &title).map(|rect| (rect[1], tool.title.clone()))
        })
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|(_, title)| title).collect()
}

/// What a screen reader hears of the element keyed `key`: its role and
/// name.
fn heard(rt: &Runtime<App>, key: &str) -> Option<(String, String)> {
    fn walk(node: &Value, key: &str) -> Option<(String, String)> {
        if node["key"].as_str() == Some(key) {
            return Some((
                node["role"].as_str().unwrap_or_default().to_owned(),
                node["name"].as_str().unwrap_or_default().to_owned(),
            ));
        }
        node["children"]
            .as_array()
            .into_iter()
            .flatten()
            .find_map(|child| walk(child, key))
    }
    walk(&rt.accessibility_json(), key)
}

#[test]
fn a_search_keeps_tools_whose_title_or_name_holds_it_in_any_case_and_says_how_many() {
    let (mut rt, pane) = showing(four());
    assert_eq!(number_beside_heading(&rt).as_deref(), Some("4"));
    search(&mut rt, pane, "DELETE");
    assert_eq!(titles(&rt), ["Delete comment", "Empty the bin"]);
    assert_eq!(number_beside_heading(&rt).as_deref(), Some("2 of 4"));
    assert_eq!(
        heard(&rt, &count_key(pane)),
        Some(("status".into(), "2 of 4".into())),
        "a screen reader hears the count change"
    );
    // Return in the search presses nothing, and Escape empties it.
    key(&mut rt, Key::Enter);
    assert_eq!(writes(), 0);
    assert!(listed_tools(&rt).iter().all(|tool| {
        !rt.state
            .windows
            .first()
            .panes
            .catalog
            .tools
            .open
            .contains(&tool.name)
    }));
    key(&mut rt, Key::Escape);
    assert_eq!(titles(&rt).len(), 4);
    assert_eq!(number_beside_heading(&rt).as_deref(), Some("4"));
    // The button at the field's end empties it too, and keeps the keyboard
    // in the search.
    search(&mut rt, pane, "issue");
    assert_eq!(titles(&rt), ["List issues", "Save issue"]);
    press(&mut rt, &clear_key(pane));
    assert_eq!(titles(&rt).len(), 4);
    assert!(focused(&rt, &field_key(pane)));
    assert!(
        crate::gate::take_attempted().is_empty(),
        "nothing asked the gate"
    );
}

#[test]
fn a_search_that_finds_nothing_says_so_and_clears_from_there() {
    let (mut rt, pane) = showing(four());
    search(&mut rt, pane, "billing portal");
    assert!(titles(&rt).is_empty());
    assert!(rect_of(&rt, &nothing_key(pane)).is_some());
    for words in [NO_MATCHES, TRY_ANOTHER_NAME, CLEAR_SEARCH] {
        assert!(shows(&rt, words), "{words}");
    }
    assert_eq!(number_beside_heading(&rt).as_deref(), Some("0 of 4"));
    press(&mut rt, &clear_all_key(pane));
    assert_eq!(titles(&rt).len(), 4);
    assert!(rect_of(&rt, &nothing_key(pane)).is_none());
    assert!(focused(&rt, &field_key(pane)));
}

/// Picks the row of the filter menu at `at`, opening the menu with a
/// press on the Filter button.
fn pick(rt: &mut Runtime<App>, pane: u64, at: usize) {
    press(rt, &filter_key(pane));
    press(rt, &format!("menu-item-{at}"));
}

#[test]
fn the_state_and_label_filters_combine_and_the_menu_marks_each_choice() {
    let (mut rt, pane) = showing(four());
    press(&mut rt, &filter_key(pane));
    // Each group's choice is marked, and a screen reader hears it.
    assert_eq!(
        heard(&rt, "menu-item-0").map(|(_, name)| name),
        Some(format!("All statuses, {SELECTED}"))
    );
    assert_eq!(
        heard(&rt, "menu-item-5").map(|(_, name)| name),
        Some(format!("All labels, {SELECTED}"))
    );
    assert_eq!(
        heard(&rt, "menu-item-1").map(|(_, name)| name).as_deref(),
        Some(rules::ON)
    );
    assert!(shows(&rt, "Status") && shows(&rt, "Label"));
    press(&mut rt, "menu-item-1");
    assert_eq!(
        titles(&rt),
        ["Delete comment", "List issues", "Empty the bin"]
    );
    assert_eq!(number_beside_heading(&rt).as_deref(), Some("3 of 4"));
    // The second filter narrows what the first kept.
    pick(&mut rt, pane, 8);
    assert_eq!(titles(&rt), ["Delete comment", "Empty the bin"]);
    assert_eq!(
        heard(&rt, &filter_key(pane)).map(|(_, name)| name),
        Some("Filter, showing On and Destructive".into())
    );
    // And a search narrows them both.
    search(&mut rt, pane, "bin");
    assert_eq!(titles(&rt), ["Empty the bin"]);
    assert_eq!(number_beside_heading(&rt).as_deref(), Some("1 of 4"));
    key(&mut rt, Key::Escape);
    // Off and destructive: none, and the empty state clears the filters.
    pick(&mut rt, pane, 2);
    assert!(titles(&rt).is_empty());
    for words in [NO_MATCHES, TRY_ANOTHER_FILTER, CLEAR_FILTERS] {
        assert!(shows(&rt, words), "{words}");
    }
    press(&mut rt, &clear_all_key(pane));
    assert_eq!(titles(&rt).len(), 4);
    assert_eq!(
        heard(&rt, &filter_key(pane)).map(|(_, name)| name),
        Some("Filter".into())
    );
    assert_eq!(writes(), 0, "filtering changed no tool");
}

/// The tool `name`'s row is open in the first window.
fn is_open(rt: &Runtime<App>, name: &str) -> bool {
    rt.state
        .windows
        .first()
        .panes
        .catalog
        .tools
        .open
        .contains(name)
}

#[test]
fn a_rows_title_opens_its_details_by_pointer_and_by_keys_without_a_focus_ring() {
    let (mut rt, pane) = window(|_| {}, |_| {});
    wait(&mut rt, "the rows show", |rt| live(rt, "remove"));
    let title = control_key(pane, &id_at(&rt, 0), "open");
    assert!(!shows(&rt, "Remove an item in the demo service"));
    assert!(!shows(&rt, rules::LABEL_FROM_SERVER));
    press(&mut rt, &title);
    assert!(is_open(&rt, "remove"));
    for words in [
        "remove",
        "Remove an item in the demo service",
        rules::LABEL_FROM_SERVER,
        rules::CHANGE_LABEL,
        rules::TURN_OFF,
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    assert!(
        rt.elements().iter().any(|e| !e.exiting
            && e.text
                .as_deref()
                .is_some_and(|t| t.starts_with("Description from "))),
        "the description says whose words it is"
    );
    assert!(!focused(&rt, &title), "a click leaves no focus ring");
    press(&mut rt, &title);
    assert!(!is_open(&rt, "remove"));
    assert!(!shows(&rt, "Remove an item in the demo service"));
    // Space and Return on the title, from the keyboard.
    assert!(rt.accessibility_action(&title, Access::Focus, None));
    rt.frame(0.);
    key(&mut rt, Key::Text(" ".into()));
    assert!(is_open(&rt, "remove"));
    key(&mut rt, Key::Enter);
    assert!(!is_open(&rt, "remove"));
    assert_eq!(writes(), 0);
}

#[test]
fn a_long_description_scrolls_in_its_own_box_by_keys_and_by_the_wheel() {
    let long: String = (1..=40)
        .map(|line| format!("Line {line} of what the tool does."))
        .collect::<Vec<_>>()
        .join("\n");
    let mut tools = four();
    tools["tools"][0]["description"] = json!(long);
    let (mut rt, pane) = showing(tools);
    press_at(&mut rt, 0, "open");
    let boxed = control_key(pane, &id_at(&rt, 0), "description");
    wait(&mut rt, "the description shows", |rt| {
        rect_of(rt, &boxed).is_some()
    });
    let element = |rt: &Runtime<App>, key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap()
    };
    let drawn = element(&rt, &boxed);
    assert!(drawn.rect[3] <= 163., "the box is capped: {:?}", drawn.rect);
    // How far the description's words have moved up inside their box.
    let scrolled = |rt: &Runtime<App>| {
        let words = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.text.as_deref() == Some(long.as_str()))
            .expect("the description's words are drawn");
        element(rt, &boxed).rect[1] - words.rect[1]
    };
    let area = rect_of(&rt, &format!("catalog-{pane}-tools")).unwrap();
    let at_rest = scrolled(&rt);
    assert!(rt.accessibility_action(&boxed, Access::Focus, None));
    rt.frame(0.);
    key(&mut rt, Key::Down);
    let first = scrolled(&rt);
    assert!(first > at_rest, "Down scrolls the description");
    key(&mut rt, Key::End);
    let end = scrolled(&rt);
    assert!(end > first, "End goes to its end");
    assert_eq!(
        rect_of(&rt, &format!("catalog-{pane}-tools")).unwrap(),
        area,
        "the side stays"
    );
    key(&mut rt, Key::Home);
    assert_eq!(scrolled(&rt), at_rest);
    let [x, y, w, h] = rect_of(&rt, &boxed).unwrap();
    rt.wheel(x + w / 2., y + h / 2., -h / 3.);
    frames(&mut rt);
    assert!(scrolled(&rt) > at_rest, "the wheel scrolls it");
}

/// Where the middle of the control keyed `key` is drawn.
fn middle_of(rt: &Runtime<App>, key: &str) -> (f32, f32) {
    let [x, y, w, h] = rect_of(rt, key).unwrap();
    (x + w / 2., y + h / 2.)
}

#[test]
fn a_pointer_held_on_a_switch_while_a_search_brings_another_tool_there_changes_nothing() {
    let (mut rt, pane) = showing(four());
    let first = control_key(pane, &id_at(&rt, 0), "turn-off");
    let other = control_key(pane, &id_at(&rt, 1), "turn-off");
    let at = middle_of(&rt, &first);
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    // The search changes under the held pointer: another tool's switch
    // now stands where Delete comment's stood.
    update(&mut rt, |s| {
        s.windows.first_mut().panes.catalog.tools.query = rune::TextEdit::new("list");
    });
    assert_eq!(titles(&rt), ["List issues"]);
    assert_eq!(
        middle_of(&rt, &other),
        at,
        "List issues' switch is under it"
    );
    rt.pointer_up(at.0, at.1);
    frames(&mut rt);
    assert!(sets().is_empty(), "the held press switched another tool");
    rt.frame(1.);
    press(&mut rt, &other);
    assert_eq!(
        sets(),
        [json!({ "connection_id": CONNECTION, "tool": "list_issues", "off": true })]
    );
}

#[test]
fn a_review_the_search_hides_closes_and_approves_nothing() {
    let (mut rt, pane) = listed();
    press_at(&mut rt, REMOVE, "review");
    let approve = drafted(&rt, "approve");
    assert!(enabled(&rt, &approve));
    search(&mut rt, pane, "search");
    assert!(
        rt.state
            .windows
            .first()
            .panes
            .catalog
            .tools
            .local
            .draft()
            .is_none(),
        "the review closed with its row"
    );
    assert!(rect_of(&rt, &approve).is_none());
    key(&mut rt, Key::Escape);
    assert!(rect_of(&rt, &control_key(pane, &id_at(&rt, 0), "review")).is_some());
    assert!(rect_of(&rt, &approve).is_none(), "it stays closed");
    assert!(approvals().is_empty());
}

#[test]
fn the_search_filters_and_open_rows_last_through_a_refresh_and_start_afresh_elsewhere() {
    let (mut rt, pane) = listed();
    search(&mut rt, pane, "remove");
    pick(&mut rt, pane, 3);
    assert_eq!(titles(&rt), ["Remove an item"]);
    // The list read again after a new digest keeps them.
    plexus(|plexus| plexus.overview = overview(|body| body["digest"] = json!(CHANGED)));
    update(&mut rt, |s| frame_for_test(s, CHANGED));
    wait(&mut rt, "the list read again", |rt| {
        list_reads().len() == 2 && live(rt, "remove")
    });
    assert_eq!(titles(&rt), ["Remove an item"]);
    assert!(is_open(&rt, "remove"));
    // Another plugin picked, and Linear again: they start afresh.
    update(&mut rt, |s| {
        s.windows.first_mut().panes.catalog.pick =
            Some(Pick::Package("@cortexkit/plugin-notion".into()));
    });
    update(&mut rt, |s| {
        s.windows.first_mut().panes.catalog.pick = Some(Pick::Package(LINEAR.into()));
    });
    wait(&mut rt, "the rows show again", |rt| live(rt, "search"));
    assert_eq!(titles(&rt), ["Remove an item", "Search"]);
    let own = &rt.state.windows.first().panes.catalog.tools;
    assert!(own.query.text.is_empty());
    assert!(!own.filters.on());
    assert!(own.open.is_empty());
}
