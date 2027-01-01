//! Back and Forward in Settings walk the window's own history, the one its
//! title-bar arrows, shortcuts and mouse buttons walk. Going deeper one
//! step at a time is retraced one parent at a time; a page opened from a
//! search goes back to the search and its match; the scope is a step; the
//! depth, an edit and the row moving are not. Each window keeps its own
//! page, scope and search.

use alfonso_core::panes::settings::depth::Depth;
use alfonso_core::panes::settings::navigation::Anchor;
use alfonso_core::wire::settings::{Level, decode_schema};
use serde_json::json;

use super::edits::{enter, focus, type_over, value, wait_for};
use super::nested::{MODULE, click_on, eventually, label_of, page, routing, shows};
use super::*;

const B: &str = "b";

#[test]
fn losing_the_project_mark_retires_current_back_and_forward_in_every_window() {
    let mut rt = routing();
    let old = values("/providers/anthropic/accounts/order");
    let other = values("/accounts/order");
    let module = Page::Module(MODULE.into());
    rt.update(|s, _| {
        s.open_test_window(B);
        let unmarked = s.data.settings.schemas[MODULE].as_ref().unwrap().clone();
        let mut marked = unmarked.clone();
        marked.schema_digest = "project-map".into();
        marked
            .fields
            .iter_mut()
            .find(|f| f.pointer == "/providers")
            .unwrap()
            .annotations
            .insert("x-ck-key-kind".into(), json!("project_ref"));
        take_schema(&mut s.data, MODULE.into(), Ok(marked.clone()));
        for id in s.windows.ids() {
            let mut here = s.place_of(id);
            let settings = here.settings.as_mut().expect("both windows show Settings");
            settings.page = old.clone();
            settings.open = vec!["/providers/anthropic".into()];
            settings.reveal = Some(Anchor {
                module: MODULE.into(),
                path: "/providers/anthropic".into(),
            });
            let mut away = here.clone();
            away.settings.as_mut().unwrap().page = other.clone();
            let history = &mut s.windows.get_mut(id).pages.history;
            *history = Default::default();
            history.note(here.clone());
            history.note(away.clone());
            history.note(here.clone());
            assert_eq!(history.back(here).unwrap().settings.unwrap().page, other);
            history.arrived(away);
            let own = views_mut(s, id);
            own.page = old.clone();
            own.open_entries.insert((
                DraftKey::new(MODULE, Level::User),
                "/providers/anthropic".into(),
            ));
        }
        take_schema(&mut s.data, MODULE.into(), Err("unavailable".into()));
        places::retire_replaced(s);
        // A failed read is no loss of the mark and retires none of what the
        // window keeps. The window itself is already on the module's page:
        // a page under a map keyed by project ids never shows under
        // Everywhere, so the window doesn't keep it as its place.
        assert_eq!(views(s, Some(B)).page, module);
        assert!(!views(s, Some(B)).open_entries.is_empty());
        // Losing and regaining the mark in the same frame still retires
        // the page, without touching unrelated destinations.
        take_schema(&mut s.data, MODULE.into(), Ok(unmarked));
        take_schema(&mut s.data, MODULE.into(), Ok(marked));
        assert!(places::retire_replaced(s));
        assert!(!places::retire_replaced(s));
        assert_eq!(s.windows.ids().len(), 2);
        for id in s.windows.ids() {
            assert_eq!(views(s, id).page, module);
            assert!(views(s, id).open_entries.is_empty());
            let mut away = s.place_of(id);
            away.settings.as_mut().unwrap().page = other.clone();
            let history = &mut s.windows.get_mut(id).pages.history;
            let back = history.back(away.clone()).unwrap();
            assert_eq!(back.settings.as_ref().unwrap().page, module);
            assert_eq!(history.forward(back).unwrap().settings.unwrap().page, other);
            let forward = history.forward(away).unwrap().settings.unwrap();
            assert_eq!(forward.page, module);
            assert!(forward.open.is_empty() && forward.reveal.is_none());
        }
    });
}

#[test]
fn a_removed_project_mark_cannot_redirect_a_different_modules_page() {
    let mut rt = routing();
    let held = values("/providers");
    rt.update(|s, _| {
        let mut other = s.data.settings.schemas[MODULE].as_ref().unwrap().clone();
        other.module_id = "other-module".into();
        let mut previous = other.clone();
        previous.schema_digest = "marked".into();
        previous
            .fields
            .iter_mut()
            .find(|f| f.pointer == "/providers")
            .unwrap()
            .annotations
            .insert("x-ck-key-kind".into(), json!("project_ref"));
        take_schema(&mut s.data, other.module_id.clone(), Ok(previous));
        views_mut(s, crate::state::FIRST).page = held.clone();
        take_schema(&mut s.data, other.module_id.clone(), Ok(other));
    });
    settle(&mut rt, 4);
    assert_eq!(page(&rt), held);
}

fn back(rt: &mut Runtime<App>) {
    rt.update(|s, tx| s.go(false, tx));
    settle(rt, 4);
}

fn forward(rt: &mut Runtime<App>) {
    rt.update(|s, tx| s.go(true, tx));
    settle(rt, 4);
}

fn values(path: &str) -> Page {
    Page::Values(MODULE.into(), path.into())
}

fn own(rt: &Runtime<App>) -> &Views {
    &rt.state.windows.first().panes.settings
}

/// Whether the first window shows the map entry at `entry` open.
fn open(rt: &Runtime<App>, entry: &str) -> bool {
    own(rt)
        .open_entries
        .iter()
        .any(|(key, open)| key.module_id == MODULE && open == entry)
}

fn at(rt: &Runtime<App>) -> Option<String> {
    own(rt).anchor.as_ref().map(|anchor| anchor.path.clone())
}

/// Types `words` into the first window's search box, one key at a time.
fn search_for(rt: &mut Runtime<App>, words: &str) {
    let search = search_key(pane_id(&rt.state));
    focus(rt, &search);
    for letter in words.chars() {
        push(rt, Key::Text(letter.to_string()));
    }
}

/// Moves the keyboard's pick down the search's matches, which other
/// modules' matches come before, to this module's setting at `path`.
#[track_caller]
fn pick_match(rt: &mut Runtime<App>, path: &str) {
    focus(rt, &crate::holder::pane_key(pane_id(&rt.state)));
    for _ in 0..40 {
        if own(rt)
            .anchor
            .as_ref()
            .is_some_and(|at| at.module == MODULE && at.path == path)
        {
            return;
        }
        push(rt, Key::Down);
    }
    panic!("no match for {path} among the search's rows");
}

/// Going down to Anthropic's own account order one page at a time, Back
/// shows Anthropic open on the Providers page with the list's row holding
/// the keyboard, then the Providers page with Anthropic closed and its
/// entry holding the keyboard, then the module's page with the Providers
/// row picked. Forward goes down again the same way. The links over the
/// list's title name the same parents.
#[test]
fn back_retraces_a_drill_down_one_parent_at_a_time_and_forward_goes_down_again() {
    let mut rt = routing();
    let pane = pane_id(&rt.state);
    let anthropic = "/providers/anthropic";
    let list = "/providers/anthropic/accounts/order";
    let providers = value(&rt, "/providers");
    click_on(&mut rt, &providers);
    assert_eq!(page(&rt), values("/providers"));
    let entry = value(&rt, anthropic);
    enter(&mut rt, &entry);
    assert!(open(&rt, anthropic));
    let opener = value(&rt, list);
    click_on(&mut rt, &opener);
    assert_eq!(page(&rt), values(list));
    let crumbs: Vec<Option<String>> = (0..3)
        .map(|i| label_of(&rt, &crate::panes::settings::pages::crumb_key(pane, i)))
        .collect();
    assert_eq!(
        crumbs[1..],
        [
            Some(words::back_to("Providers")),
            Some(words::back_to("anthropic"))
        ],
        "the links name each parent"
    );

    back(&mut rt);
    assert_eq!(page(&rt), values("/providers"));
    assert!(open(&rt, anthropic), "the first Back reaches Anthropic");
    assert!(
        eventually(&mut rt, |rt| focused(rt, &value(rt, list))),
        "the list the person left from holds the keyboard"
    );
    back(&mut rt);
    assert_eq!(page(&rt), values("/providers"));
    assert!(!open(&rt, anthropic), "then the Providers page");
    assert!(
        eventually(&mut rt, |rt| focused(rt, &value(rt, anthropic))),
        "with Anthropic's entry holding the keyboard"
    );
    back(&mut rt);
    assert_eq!(page(&rt), Page::Module(MODULE.into()));
    assert_eq!(at(&rt).as_deref(), Some("/providers"));
    let picked = own(&rt).picked.expect("the Providers row is picked");
    let rows = crate::panes::settings::pages::pick_rows(&rt.state, crate::state::FIRST);
    assert_eq!(rows[picked].path(), "/providers");

    forward(&mut rt);
    assert_eq!(page(&rt), values("/providers"));
    assert!(!open(&rt, anthropic));
    forward(&mut rt);
    assert!(open(&rt, anthropic), "Forward opens Anthropic again");
    forward(&mut rt);
    assert_eq!(page(&rt), values(list));
    assert!(!rt.state.can_go(crate::state::FIRST, true));
}

/// A link over a nested list's title goes to that parent: Anthropic's link
/// shows the Providers page with Anthropic open and its entry holding the
/// keyboard, and Back returns to the list.
#[test]
fn a_parents_link_opens_its_entry_and_back_returns_to_the_list() {
    let mut rt = routing();
    let pane = pane_id(&rt.state);
    let anthropic = "/providers/anthropic";
    let list = "/providers/anthropic/accounts/order";
    rt.update(|s, tx| go(s, pane, values(list), tx));
    settle(&mut rt, 4);
    click_on(&mut rt, &crate::panes::settings::pages::crumb_key(pane, 2));
    assert_eq!(page(&rt), values("/providers"));
    assert!(open(&rt, anthropic));
    assert!(eventually(&mut rt, |rt| focused(rt, &value(rt, anthropic))));
    back(&mut rt);
    assert_eq!(page(&rt), values(list));

    // The arrow before the links goes one page up, as the last link does.
    click_on(&mut rt, &format!("settings-crumb-{pane}-up"));
    assert_eq!(page(&rt), values("/providers"));
    assert!(open(&rt, anthropic));
}

/// A page opened from the search's match goes back to the search as it
/// was typed, with that match picked; typing it was one step, so the next
/// Back shows the page the search began on. Forward retraces both.
#[test]
fn a_page_opened_from_search_goes_back_to_its_query_and_match() {
    let mut rt = routing();
    let pane = pane_id(&rt.state);
    search_for(&mut rt, "Prov");
    pick_match(&mut rt, "/providers");
    push(&mut rt, Key::Enter);
    assert_eq!(page(&rt), values("/providers"));
    assert!(
        own(&rt).search.is_empty(),
        "opening the match ends the search"
    );

    back(&mut rt);
    assert_eq!(own(&rt).search, "Prov", "the search comes back as typed");
    assert_eq!(at(&rt).as_deref(), Some("/providers"));
    let picked = own(&rt).picked.expect("its match is picked");
    wait_for(&mut rt, |rt| rect_of(rt, &pick_key(pane, picked)).is_some());
    back(&mut rt);
    assert!(
        own(&rt).search.is_empty(),
        "four letters typed were one step"
    );
    assert_eq!(page(&rt), Page::Module(MODULE.into()));

    forward(&mut rt);
    assert_eq!(own(&rt).search, "Prov");
    forward(&mut rt);
    assert_eq!(page(&rt), values("/providers"));
}

/// Emptying the search box where the search began leaves no step: Back
/// then goes where it went before the search.
#[test]
fn a_search_emptied_again_leaves_no_step_behind() {
    let mut rt = routing();
    let pane = pane_id(&rt.state);
    rt.update(|s, tx| go(s, pane, values("/providers"), tx));
    settle(&mut rt, 4);
    search_for(&mut rt, "Ac");
    push(&mut rt, Key::Escape);
    assert!(own(&rt).search.is_empty());
    back(&mut rt);
    assert_eq!(page(&rt), Page::Module(MODULE.into()));
    assert!(own(&rt).search.is_empty());
}

/// Switching the scope is a step: Back shows Everywhere again, Forward the
/// workspace.
#[test]
fn switching_the_scope_is_a_step() {
    let mut rt = routing();
    let pane = pane_id(&rt.state);
    let workspace = Level::Workspace("W".into());
    rt.update(|s, tx| select_level(s, pane, workspace.clone(), tx));
    settle(&mut rt, 4);
    back(&mut rt);
    assert_eq!(own(&rt).level, Level::User);
    assert_eq!(page(&rt), Page::Module(MODULE.into()));
    forward(&mut rt);
    assert_eq!(own(&rt).level, workspace);
}

/// Three settings of which the first shows only in Expert, on the
/// module's page after a stop on Appearance.
fn three_rows() -> Runtime<App> {
    let mut rt = sample_form(json!({
        "a_expert": {"type":"integer", "title":"Alpha", "x-ck-level":"expert"},
        "b_plain": {"type":"integer", "title":"Bravo", "x-ck-level":"simple"},
        "c_plain": {"type":"integer", "title":"Charlie", "x-ck-level":"simple"}
    }));
    settle(&mut rt, 4);
    let pane = pane_id(&rt.state);
    rt.update(|s, tx| go(s, pane, Page::Appearance, tx));
    settle(&mut rt, 3);
    rt.update(|s, tx| go(s, pane, Page::Module(sample::READER.into()), tx));
    settle(&mut rt, 4);
    rt
}

/// The row picked stays on its setting when the depth shows more rows
/// above it or fewer, and moving the switch, an edit or the pick is no
/// step: Back goes to the page before.
#[test]
fn the_picked_row_stays_on_its_setting_across_depths_and_neither_is_a_step() {
    let mut rt = three_rows();
    let pane = pane_id(&rt.state);
    enter(&mut rt, &toolbar::depth_key(pane, Depth::Simple));
    let charlie = value(&rt, "/c_plain");
    wait_for(&mut rt, |rt| rect_of(rt, &charlie).is_some());
    focus(&mut rt, &crate::holder::pane_key(pane));
    push(&mut rt, Key::Down);
    push(&mut rt, Key::Down);
    assert_eq!(own(&rt).picked, Some(1));
    let anchor = Some(Anchor {
        module: sample::READER.into(),
        path: "/c_plain".into(),
    });
    assert_eq!(own(&rt).anchor, anchor);
    enter(&mut rt, &toolbar::depth_key(pane, Depth::Expert));
    assert_eq!(own(&rt).picked, Some(2), "Charlie is still picked");
    assert_eq!(own(&rt).anchor, anchor);
    enter(&mut rt, &toolbar::depth_key(pane, Depth::Simple));
    assert_eq!(own(&rt).picked, Some(1));
    type_over(&mut rt, &charlie, "7");
    back(&mut rt);
    assert_eq!(
        page(&rt),
        Page::Appearance,
        "the depth, the edit and the pick were no steps"
    );
}

/// Return follows the setting picked, not its old place among the rows: a
/// refresh that puts a new setting above the picked one leaves Return
/// opening the picked setting's own page.
#[test]
fn return_after_a_refresh_follows_the_picked_setting_not_the_old_index() {
    let mut rt = routing();
    let pane = pane_id(&rt.state);
    focus(&mut rt, &crate::holder::pane_key(pane));
    push(&mut rt, Key::Down);
    let selected = at(&rt).unwrap();
    let picked = own(&rt).picked.unwrap();
    assert_eq!(picked, 0);
    assert!(
        [
            "/providers",
            "/models",
            "/accounts/order",
            "/limits",
            "/streaming"
        ]
        .contains(&selected.as_str())
    );
    let mut fields = serde_json::Map::new();
    let list = json!({"type":"array","title":"A new list","items":{"type":"string"}});
    fields.insert("a_new".into(), list.clone());
    if selected == "/accounts/order" {
        fields.insert(
            "accounts".into(),
            json!({"type":"object", "title":"Accounts", "properties":{"order":list}}),
        );
    } else {
        fields.insert(
            selected[1..].into(),
            json!({"type":"object", "title":"Zed", "additionalProperties":{"type":"integer"}}),
        );
    }
    let schema = decode_schema(&serde_json::to_vec(&json!({"module_id":MODULE,"schema_digest":"inserted", "schema":{"type":"object","properties":fields}})).unwrap()).unwrap();
    rt.update(|s, _| sample::install(s, sample::with_defaults(schema)));
    settle(&mut rt, 4);
    let rows = crate::panes::settings::pages::pick_rows(&rt.state, crate::state::FIRST);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].path(), "/a_new");
    assert_eq!(rows[1].path(), selected);
    push(&mut rt, Key::Enter);
    assert_eq!(
        page(&rt),
        values(&selected),
        "Return opened a newly inserted row"
    );
}

/// A picked setting that a refresh takes out is no pick: Return then opens
/// nothing, least of all the setting that took its place among the rows.
#[test]
fn return_after_the_picked_setting_is_gone_reaches_no_other_row() {
    let mut rt = routing();
    let pane = pane_id(&rt.state);
    focus(&mut rt, &crate::holder::pane_key(pane));
    push(&mut rt, Key::Down);
    assert_eq!(own(&rt).picked, Some(0));
    let gone = at(&rt).expect("a row is picked");
    let list = json!({"type":"array","title":"A list","items":{"type":"string"}});
    let schema = decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": MODULE, "schema_digest": "taken-out",
            "schema": {"type": "object", "properties": {"a_new": list, "b_next": list}}
        }))
        .unwrap(),
    )
    .unwrap();
    rt.update(|s, _| sample::install(s, sample::with_defaults(schema)));
    settle(&mut rt, 4);
    let rows = crate::panes::settings::pages::pick_rows(&rt.state, crate::state::FIRST);
    assert!(rows.iter().all(|row| row.path() != gone));
    assert_eq!(
        rows[0].path(),
        "/a_new",
        "a row now stands where the pick was"
    );
    push(&mut rt, Key::Enter);
    assert_eq!(
        page(&rt),
        Page::Module(MODULE.into()),
        "Return reached the row that took the gone setting's place"
    );
}

/// A page whose setting has gone stays that page when Forward reaches it
/// again, saying the setting is no longer available; it never becomes its
/// module's page.
#[test]
fn a_page_whose_setting_has_gone_stays_unavailable() {
    let mut rt = routing();
    let pane = pane_id(&rt.state);
    let list = "/providers/anthropic/accounts/order";
    rt.update(|s, tx| go(s, pane, values(list), tx));
    settle(&mut rt, 4);
    back(&mut rt);
    rt.update(|s, _| {
        let schema = decode_schema(
            &serde_json::to_vec(&json!({
                "module_id": MODULE, "schema_digest": "without-providers",
                "schema": {"type": "object", "properties": {
                    "limits": {"type":"integer", "title":"Limit"}
                }}
            }))
            .unwrap(),
        )
        .unwrap();
        sample::install(s, sample::with_defaults(schema));
    });
    settle(&mut rt, 4);
    forward(&mut rt);
    assert_eq!(page(&rt), values(list));
    assert!(
        !shows(&rt, rules::MODULE_READING),
        "a removed setting still claims to be loading"
    );
    assert!(shows(&rt, "This setting is no longer available."));
    assert!(!shows(&rt, "Limit"), "never the module's page in its place");
}

/// A setting's own page tells settings still being read from a read that
/// failed, and shows neither as the setting being gone.
#[test]
fn a_settings_page_tells_a_read_under_way_from_a_failed_one() {
    let mut rt = routing();
    let pane = pane_id(&rt.state);
    rt.update(|s, tx| go(s, pane, values("/accounts/order"), tx));
    settle(&mut rt, 4);
    rt.update(|s, _| {
        s.data.settings.schemas.remove(MODULE);
    });
    settle(&mut rt, 4);
    assert!(shows(&rt, rules::MODULE_READING));
    assert!(!shows(&rt, rules::SETTING_GONE));
    let failed = "The module's settings couldn't be read.";
    rt.update(|s, _| {
        s.data
            .settings
            .schemas
            .insert(MODULE.into(), Err(failed.into()));
    });
    settle(&mut rt, 4);
    assert!(shows(&rt, failed));
    assert!(!shows(&rt, rules::MODULE_READING) && !shows(&rt, rules::SETTING_GONE));
    assert_eq!(page(&rt), values("/accounts/order"));
}

/// Two windows on the same module's page: a search typed and a page
/// opened from it in one, then an entry opened there, leave the other
/// window's page, scope, search and entries as they were, and its own
/// steps move only itself.
#[test]
fn a_page_opened_from_search_in_one_window_never_moves_another() {
    let mut rt = routing();
    rt.update(|s, _| s.open_test_window(B));
    rt.set_window_key(Some(B));
    rt.update(|s, tx| {
        let pane = settings_pane(s, Some(B)).expect("B shows Settings");
        go(s, pane, Page::Module(MODULE.into()), tx);
    });
    rt.set_window_key(None);
    let other = places::place(&rt.state, Some(B)).expect("B's place");

    search_for(&mut rt, "Prov");
    pick_match(&mut rt, "/providers");
    push(&mut rt, Key::Enter);
    let entry = value(&rt, "/providers/anthropic");
    enter(&mut rt, &entry);
    assert_eq!(page(&rt), values("/providers"));
    assert_eq!(
        places::place(&rt.state, Some(B)),
        Some(other.clone()),
        "B is where it was"
    );
    assert!(views(&rt.state, Some(B)).search.is_empty());

    let mine = places::place(&rt.state, crate::state::FIRST);
    rt.set_window_key(Some(B));
    rt.update(|s, tx| {
        let pane = settings_pane(s, Some(B)).unwrap();
        go(s, pane, values("/accounts/order"), tx);
    });
    rt.set_window_key(None);
    assert_eq!(
        places::place(&rt.state, crate::state::FIRST),
        mine,
        "B's step leaves A where it is"
    );
    assert_eq!(
        places::place(&rt.state, Some(B)).map(|place| place.page),
        Some(values("/accounts/order"))
    );
}
