//! Settings search gives destinations, never controls: Return or a press
//! opens where a match leads as one step, and Back returns to the search
//! as typed. The search reads the window's own scope and never widens it:
//! a match only another scope can change opens there only through the
//! control that says so. Nothing found is changed, reviewed or discarded
//! from the search.

use alfonso_core::gate::Gate;
use alfonso_core::panes::settings::depth::Depth;
use alfonso_core::wire::catalog::ModelEntry;
use alfonso_core::wire::health::ModuleNames;
use alfonso_core::wire::settings::{EditAction, Schema};
use serde_json::{Value, json};

use super::edits::{enter, focus, value, wait_for};
use super::nested::{click_on, page, routing};
use super::*;
use crate::source::settings_reads::{Driver, take_registry};

const MODULE: &str = sample::READER;
const BILLING: &str = "p-billing";
const WEBSITE: &str = "p-website";

#[test]
fn page_fault_inline_code_is_read_as_words_and_keeps_settings_searchable() {
    let mut rt = sample_form(json!({
        "strategy": {"type":"string", "title":"Account selection strategy", "default":"sticky",
            "description":"Use `sticky` or `round_robin`. A lone ` stays."}
    }));
    let plain = "Use sticky or round_robin. A lone ` stays.";
    wait_for(&mut rt, |rt| has(rt, "Account selection strategy"));
    assert!(has(&rt, plain));
    assert!(
        rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, node)| node.label() == Some(plain) || node.value() == Some(plain))
    );
    search_for(&mut rt, "round_robin");
    let (results, ..) = search_page::results(&rt.state, rt.state.windows.first_id()).unwrap();
    assert!(
        results
            .found
            .iter()
            .any(|hit| hit.goal.anchor().path == "/strategy")
    );
}

#[test]
fn spending_is_a_link_to_analytics_and_back_keeps_the_search_and_both_drafts() {
    let mut rt = searching_at(billing());
    let drafts = held(&rt);
    assert_eq!(drafts.len(), 2);
    search_for(&mut rt, "Spending");
    push(&mut rt, Key::Enter);
    assert_eq!(rt.state.view_of(crate::state::FIRST).id, "Analytics");
    assert_eq!(
        rt.state.data.analytics.tab,
        alfonso_core::analytics::Tab::Budgets
    );
    back(&mut rt);
    assert_eq!(
        rt.state.view_of(crate::state::FIRST).id,
        crate::views::SETTINGS_PLACE
    );
    assert_eq!(own(&rt).page, Page::Module(MODULE.into()));
    assert_eq!(own(&rt).search, "Spending");
    assert_eq!(own(&rt).level, billing());
    assert_eq!(held(&rt), drafts);
    assert!(!wrote(&rt));
}

#[test]
fn forward_to_an_expert_match_restores_the_row_at_simple_depth() {
    let mut rt = searching_at(billing());
    let drafts = held(&rt);
    let streaming = value(&rt, "/streaming");
    assert!(rect_of(&rt, &streaming).is_none());
    search_for(&mut rt, "streaming");
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| focused(rt, &streaming));
    back(&mut rt);
    assert_eq!(own(&rt).search, "streaming");
    rt.update(|s, tx| s.go(true, tx));
    settle(&mut rt, 4);
    assert!(own(&rt).search.is_empty());
    assert_eq!(own(&rt).level, billing());
    assert_eq!(rt.state.panes.settings.depth, Some(Depth::Simple));
    assert!(
        rect_of(&rt, &streaming).is_some(),
        "Forward hid the setting it returned to"
    );
    assert_eq!(held(&rt), drafts);
    assert!(!wrote(&rt));
}

#[test]
fn return_in_the_search_box_never_opens_a_substitute_for_a_removed_match() {
    let list = |title: &str| json!({"type":"array","title":title,"items":{"type":"string"}});
    let mut rt =
        sample_form(json!({"first":list("Route choice A"),"second":list("Route choice B")}));
    let pane = pane_id(&rt.state);
    search_for(&mut rt, "route choice");
    focus(&mut rt, &crate::holder::pane_key(pane));
    push(&mut rt, Key::Down);
    push(&mut rt, Key::Down);
    assert_eq!(own(&rt).anchor.as_ref().unwrap().path, "/second");
    focus(&mut rt, &search_key(pane));
    let replacement = decode_schema(
        &serde_json::to_vec(&json!({"module_id":MODULE,"schema_digest":"after",
        "schema":{"type":"object","properties":{"first":list("Route choice A")}}}))
        .unwrap(),
    )
    .unwrap();
    rt.update(|s, _| sample::install(s, sample::with_defaults(replacement)));
    settle(&mut rt, 4);
    assert_eq!(own(&rt).anchor.as_ref().unwrap().path, "/second");
    assert!(focused(&rt, &search_key(pane)));
    let found = search_page::results(&rt.state, rt.state.windows.first_id())
        .unwrap()
        .0;
    assert_eq!(found.found.len(), 1);
    assert_eq!(found.found[0].goal.anchor().path, "/first");
    push(&mut rt, Key::Enter);
    assert_eq!(
        own(&rt).search,
        "route choice",
        "opened {:?} without a fresh pick",
        page(&rt)
    );
    focus(&mut rt, &crate::holder::pane_key(pane));
    push(&mut rt, Key::Down);
    push(&mut rt, Key::Enter);
    assert_eq!(page(&rt), Page::Values(MODULE.into(), "/first".into()));
}

#[test]
fn two_search_windows_keep_both_indexes_while_nothing_changes() {
    let mut rt = searching_at(Level::User);
    rt.update(|s, _| {
        s.open_test_window("b");
        views_mut(s, crate::state::FIRST).search = "streaming".into();
        let b = views_mut(s, Some("b"));
        b.level = billing();
        b.search = "pinned budget".into();
    });
    let s = &rt.state;
    let a = s.windows.first_id();
    let b = s.windows.id_of(Some("b"));
    let results = |win| search_page::results(s, win).unwrap();
    let (here, first) = results(a);
    let (there, second) = results(b);
    assert_eq!(here.found[0].title, "Streaming");
    assert_eq!(there.found[0].title, "Pinned budget");
    let (again, still_first) = results(a);
    assert_eq!(
        still_first, first,
        "another window invalidated an unchanged search"
    );
    assert!(std::rc::Rc::ptr_eq(&again, &here));
    let (again, still_second) = results(b);
    assert_eq!(still_second, second);
    assert!(std::rc::Rc::ptr_eq(&again, &there));
}

fn schema() -> Schema {
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": MODULE, "schema_digest": "search",
            "schema": {"type": "object", "properties": {
                "plain": {"type":"integer", "title":"Plain", "x-ck-level":"simple"},
                "streaming": {"type":"boolean", "title":"Streaming", "x-ck-level":"expert"},
                "tuning": {"type":"integer", "title":"Deep tuning", "x-ck-level":"expert",
                    "x-ck-layers":["user"]},
                "pinned": {"type":"integer", "title":"Pinned budget", "x-ck-layers":["project"]}
            }}
        }))
        .unwrap(),
    )
    .unwrap()
}

/// Two projects in the workspace Studio.
fn registry() -> Value {
    json!({
        "workspaces": [{"workspaceId": "studio", "name": "Studio"}],
        "projects": [
            {"projectId": BILLING, "workspaceId": "studio", "name": "Billing"},
            {"projectId": WEBSITE, "workspaceId": "studio", "name": "Website"}
        ]
    })
}

fn at(level: Level) -> DraftKey {
    DraftKey::new(MODULE, level)
}

fn billing() -> Level {
    Level::Project(BILLING.into())
}

/// The module's settings as project `project` reads them: its defaults,
/// read through the project, with the workspace's above.
fn install_project(s: &mut App, project: &str) {
    let (schema, mut shown) = sample::with_defaults(schema());
    shown.project_id = Some(project.into());
    shown.through = None;
    let mut above = shown.clone();
    above.through = Some("workspace".into());
    s.data.settings.schemas.insert(MODULE.into(), Ok(schema));
    Driver::sample_shows(
        &mut s.data,
        &at(Level::Project(project.into())),
        shown,
        above,
    );
}

/// Reads the module at Everywhere and in both projects.
fn install(s: &mut App) {
    sample::install(s, sample::with_defaults(schema()));
    install_project(s, BILLING);
    install_project(s, WEBSITE);
}

/// The module's page at `level`, switched to Simple, with a change held
/// under Everywhere and one in Billing.
fn searching_at(level: Level) -> Runtime<App> {
    let mut rt = window();
    rt.update(|s, _| {
        linked(s);
        sample::setup(s, Page::Module(MODULE.into()));
        install(s);
        s.panes.settings.depth = Some(Depth::Simple);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        take_registry(
            &mut s.data,
            Some(serde_json::from_value(registry()).unwrap()),
        );
    });
    settle(&mut rt, 4);
    let pane = pane_id(&rt.state);
    if level != Level::User {
        rt.update(|s, tx| select_level(s, pane, level, tx));
        settle(&mut rt, 4);
    }
    rt.update(|s, _| {
        install(s);
        for (key, path, value) in [
            (at(Level::User), "/plain", json!(3)),
            (at(billing()), "/streaming", json!(true)),
        ] {
            assert!(
                s.data
                    .settings
                    .draft_forms(&key)
                    .unwrap()
                    .stage(path, EditAction::Set(value))
            );
        }
        s.settings_reads.calls.as_mut().unwrap().clear();
    });
    settle(&mut rt, 4);
    rt
}

fn own(rt: &Runtime<App>) -> &Views {
    &rt.state.windows.first().panes.settings
}

/// Empties the search box and types `words` into it, one key at a time.
fn search_for(rt: &mut Runtime<App>, words: &str) {
    let search = search_key(pane_id(&rt.state));
    focus(rt, &search);
    press(
        rt,
        Key::Command('a'),
        Mods {
            cmd: true,
            ..Mods::default()
        },
    );
    for letter in words.chars() {
        push(rt, Key::Text(letter.to_string()));
    }
    wait_for(rt, |rt| {
        rect_of(
            rt,
            &crate::panes::settings::pages::list_key(pane_id(&rt.state), "search"),
        )
        .is_some()
    });
}

fn back(rt: &mut Runtime<App>) {
    rt.update(|s, tx| s.go(false, tx));
    settle(rt, 4);
}

/// The paths each draft of the module holds.
fn held(rt: &Runtime<App>) -> Vec<(Level, Vec<String>)> {
    rt.state
        .data
        .settings
        .drafts
        .iter()
        .filter(|(key, _)| key.module_id == MODULE)
        .map(|(key, draft)| {
            (
                key.level.clone(),
                draft.held().iter().map(|edit| edit.path.clone()).collect(),
            )
        })
        .collect()
}

/// Whether anything was asked to plan, apply or give back a change.
fn wrote(rt: &Runtime<App>) -> bool {
    calls(rt).iter().any(|call| {
        matches!(
            call,
            Request::LevelPlan { .. } | Request::LevelApply { .. } | Request::Discard(_)
        )
    })
}

/// Searching from the project Billing, with a change held under
/// Everywhere and one in Billing, and a second project beside it: the
/// search offers no review or discard; Return opens a setting every scope
/// can change in Billing itself, revealed past the switch, and Back
/// returns to the search; a press on a setting only Everywhere can change
/// moves the keyboard to its link and nothing else, and only the link
/// switches to Everywhere, one step that Back takes back. No change is
/// made, planned or discarded along the way.
#[test]
fn a_search_from_a_project_never_widens_its_scope() {
    let mut rt = searching_at(billing());
    let pane = pane_id(&rt.state);
    let drafts = held(&rt);
    wait_for(&mut rt, |rt| rect_of(rt, review::DISCARD).is_some());

    search_for(&mut rt, "streaming");
    assert!(
        rect_of(&rt, review::DISCARD).is_none() && rect_of(&rt, review::REVIEW).is_none(),
        "a search offers no review or discard"
    );
    assert_eq!(
        crate::panes::settings::key_for(&rt.state, crate::state::FIRST),
        None
    );
    push(&mut rt, Key::Enter);
    assert_eq!(page(&rt), Page::Module(MODULE.into()));
    assert_eq!(own(&rt).level, billing(), "Return opened it in Billing");
    assert!(own(&rt).search.is_empty());
    let streaming = value(&rt, "/streaming");
    wait_for(&mut rt, |rt| focused(rt, &streaming));
    assert_eq!(
        rt.state.panes.settings.depth,
        Some(Depth::Simple),
        "an Expert setting is revealed and the switch stays"
    );
    back(&mut rt);
    assert_eq!(own(&rt).search, "streaming", "Back returns to the search");
    assert_eq!(own(&rt).level, billing());

    search_for(&mut rt, "deep tuning");
    wait_for(&mut rt, |rt| {
        super::nested::shows(rt, words::CHANGE_UNDER_EVERYWHERE)
    });
    click_on(&mut rt, &pick_key(pane, 0));
    assert_eq!(own(&rt).level, billing(), "a press never widens the scope");
    assert_eq!(own(&rt).search, "deep tuning");
    let link = search_page::action_key(pane, 0);
    wait_for(&mut rt, |rt| focused(rt, &link));
    focus(&mut rt, &crate::holder::pane_key(pane));
    push(&mut rt, Key::Enter);
    assert_eq!(own(&rt).level, billing(), "nor does Return on the match");
    wait_for(&mut rt, |rt| focused(rt, &link));
    push(&mut rt, Key::Enter);
    assert_eq!(
        own(&rt).level,
        Level::User,
        "the link switches to Everywhere"
    );
    assert_eq!(page(&rt), Page::Module(MODULE.into()));
    assert!(own(&rt).search.is_empty());
    wait_for(&mut rt, |rt| rect_of(rt, &value(rt, "/tuning")).is_some());
    back(&mut rt);
    assert_eq!(own(&rt).level, billing(), "Back returns to Billing");
    assert_eq!(own(&rt).search, "deep tuning");

    assert_eq!(held(&rt), drafts, "no change was made or dropped");
    assert!(
        held(&rt)
            .iter()
            .all(|(level, _)| *level != Level::Project(WEBSITE.into()))
    );
    assert!(!wrote(&rt), "nothing was planned, applied or given back");
}

/// At Simple, the Expert setting a search led to takes the person's press
/// on the row the search revealed, and no plan, approval or discard is
/// asked for;
/// an Expert setting the search didn't reveal stays hidden and a press
/// left over for it changes nothing.
#[test]
fn a_revealed_expert_setting_takes_its_press_at_simple_depth() {
    let mut rt = searching_at(Level::User);
    let everywhere = at(Level::User);
    search_for(&mut rt, "streaming");
    push(&mut rt, Key::Enter);
    let streaming = value(&rt, "/streaming");
    wait_for(&mut rt, |rt| focused(rt, &streaming));
    assert_eq!(rt.state.panes.settings.depth, Some(Depth::Simple));
    assert!(rect_of(&rt, &value(&rt, "/tuning")).is_none());
    let hidden = fields::target(&rt.state, &everywhere, "/tuning");
    // The setting has no value yet: its control offers On and Off.
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| rt.state.windows.first().menu.is_some());
    push(&mut rt, Key::Enter);
    let edit = |rt: &Runtime<App>, path: &str| {
        rt.state.data.settings.drafts[&everywhere]
            .held()
            .iter()
            .find(|edit| edit.path == path)
            .map(|edit| edit.action.clone())
    };
    assert_eq!(
        edit(&rt, "/streaming"),
        Some(EditAction::Set(json!(true))),
        "the revealed setting took the press"
    );
    let staged = std::rc::Rc::new(std::cell::Cell::new(true));
    let into = staged.clone();
    rt.update(move |s, tx| {
        into.set(act_stage(
            s,
            tx.window_key(),
            &hidden,
            EditAction::Set(json!(5)),
        ));
    });
    assert!(!staged.get(), "a hidden Expert setting takes no press");
    assert_eq!(edit(&rt, "/tuning"), None);
    assert_eq!(edit(&rt, "/plain"), Some(EditAction::Set(json!(3))));
    assert!(!wrote(&rt), "nothing was planned, applied or given back");
}

/// A setting only a project can change, found under Everywhere, says so
/// and opens only through its Choose scope button: the scope picker it
/// opens offers only projects, closing it leaves the search as it was, and
/// picking Billing opens the setting there as one step.
#[test]
fn choose_scope_opens_a_match_only_at_a_scope_that_can_change_it() {
    let mut rt = searching_at(Level::User);
    let pane = pane_id(&rt.state);
    let drafts = held(&rt);
    search_for(&mut rt, "pinned budget");
    wait_for(&mut rt, |rt| super::nested::shows(rt, words::ONLY_PROJECT));
    let button = search_page::action_key(pane, 0);
    push(&mut rt, Key::Enter);
    assert_eq!(own(&rt).level, Level::User);
    wait_for(&mut rt, |rt| focused(rt, &button));
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| {
        rect_of(rt, crate::ui::picker::PANEL).is_some()
    });
    let panel = rect_of(&rt, crate::ui::picker::PANEL).unwrap();
    let inside = |rect: [f32; 4]| {
        rect[0] >= panel[0] - 0.5
            && rect[0] + rect[2] <= panel[0] + panel[2] + 0.5
            && rect[1] >= panel[1] - 0.5
            && rect[1] + rect[3] <= panel[1] + panel[3] + 0.5
    };
    let options: Vec<(String, bool)> = rt
        .elements()
        .into_iter()
        .filter(|e| e.role == "option" && !e.exiting && inside(e.rect))
        .filter_map(|e| Some((e.label?, e.description.is_some())))
        .collect();
    assert!(options.len() >= 4, "{options:?}");
    for (label, marked) in &options {
        assert_eq!(
            *marked,
            !label.contains("Billing") && !label.contains("Website"),
            "{label}: only a project can be picked"
        );
    }
    push(&mut rt, Key::Escape);
    wait_for(&mut rt, |rt| {
        rect_of(rt, crate::ui::picker::PANEL).is_none()
    });
    assert_eq!(
        own(&rt).level,
        Level::User,
        "closing the picker changes nothing"
    );
    assert_eq!(own(&rt).search, "pinned budget");

    enter(&mut rt, &button);
    wait_for(&mut rt, |rt| {
        rect_of(rt, crate::ui::picker::PANEL).is_some()
    });
    for letter in "Billing".chars() {
        push(&mut rt, Key::Text(letter.to_string()));
    }
    push(&mut rt, Key::Enter);
    assert_eq!(own(&rt).level, billing());
    assert_eq!(page(&rt), Page::Module(MODULE.into()));
    assert!(own(&rt).search.is_empty());
    wait_for(&mut rt, |rt| rect_of(rt, &value(rt, "/pinned")).is_some());
    back(&mut rt);
    assert_eq!(own(&rt).level, Level::User);
    assert_eq!(own(&rt).search, "pinned budget");
    assert_eq!(held(&rt), drafts);
    assert!(!wrote(&rt));
}

/// The microphone is one Return from the search on a module's page: the
/// Appearance & input page opens with its control holding the keyboard,
/// and Back returns to the search with the match picked.
#[test]
fn the_microphone_is_one_jump_from_a_search() {
    let mut rt = searching_at(Level::User);
    let pane = pane_id(&rt.state);
    search_for(&mut rt, "microphone");
    push(&mut rt, Key::Enter);
    assert_eq!(page(&rt), Page::Appearance);
    let microphone = super::input::control_key(pane, super::input::MICROPHONE);
    wait_for(&mut rt, |rt| focused(rt, &microphone));
    in_sight(&mut rt, &microphone, "the microphone's choice");
    back(&mut rt);
    assert_eq!(own(&rt).search, "microphone");
    assert_eq!(own(&rt).picked, Some(0), "its match is picked again");
    assert_eq!(page(&rt), Page::Module(MODULE.into()));
}

/// The routing module, once the catalog says it provides routing and lists
/// Anthropic: Anthropic is found by name and opens on the Providers page
/// with its entry open, and its account order opens on its own page.
fn routing_with_names() -> Runtime<App> {
    let mut rt = routing();
    rt.update(|s, _| {
        let catalog = serde_json::from_value(json!({"generation": 1, "modules": [{
            "module_id": MODULE, "display_name": "AI Model Routing", "ready": true,
            "roles": [], "control_ops": [], "nonce_verified": true,
            "capabilities": {"provides": ["routing/v1"], "requires": [], "must_never_reach": []}
        }]}))
        .unwrap();
        s.data
            .apply_module_names(ModuleNames::from_catalog(&catalog));
        Driver::sample_models(
            &mut s.data,
            vec![ModelEntry {
                id: "anthropic/claude~opus-5-5".into(),
                name: Some("Claude Opus 5.5".into()),
                provider: "Anthropic".into(),
                retired: false,
            }],
        );
    });
    settle(&mut rt, 4);
    rt
}

#[test]
fn the_registered_module_name_finds_the_page_even_when_its_settings_have_an_older_title() {
    let mut rt = routing_with_names();
    rt.update(|s, _| {
        let modules = s.data.settings.modules.as_mut().unwrap().as_mut().unwrap();
        let row = modules
            .modules
            .iter_mut()
            .find(|row| row.module_id == MODULE)
            .unwrap();
        row.display_name = Some("Routing".into());
    });
    settle(&mut rt, 3);
    let key = nav_key(pane_id(&rt.state), &Page::Module(MODULE.into()));
    let entry = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(&key))
        .unwrap();
    assert_eq!(entry.label.as_deref(), Some("AI Model Routing"));
    search_for(&mut rt, "AI Model Routing");
    push(&mut rt, Key::Enter);
    assert!(own(&rt).search.is_empty(), "Return opens the named module");
    assert_eq!(page(&rt), Page::Module(MODULE.into()));
    assert!(
        rt.elements()
            .iter()
            .filter(|e| e.text.as_deref() == Some("AI Model Routing")
                && e.visible[3] > 0.
                && !e.exiting)
            .count()
            >= 2,
        "The page heading and sidebar agree"
    );
    assert!(!wrote(&rt));
}

#[test]
fn a_provider_and_its_list_are_one_jump_from_a_search() {
    let mut rt = routing_with_names();
    let pane = pane_id(&rt.state);
    search_for(&mut rt, "Anthropic");
    push(&mut rt, Key::Enter);
    let anthropic = "/providers/anthropic";
    assert_eq!(page(&rt), Page::Values(MODULE.into(), "/providers".into()));
    assert!(
        own(&rt)
            .open_entries
            .iter()
            .any(|(key, entry)| key.module_id == MODULE && entry == anthropic),
        "Anthropic's entry is open"
    );
    wait_for(&mut rt, |rt| focused(rt, &value(rt, anthropic)));
    back(&mut rt);
    assert_eq!(own(&rt).search, "Anthropic");

    let list = "/providers/anthropic/accounts/order";
    search_for(&mut rt, "Preferred account order");
    focus(&mut rt, &crate::holder::pane_key(pane));
    for _ in 0..8 {
        if own(&rt).anchor.as_ref().is_some_and(|at| at.path == list) {
            break;
        }
        push(&mut rt, Key::Down);
    }
    push(&mut rt, Key::Enter);
    assert_eq!(page(&rt), Page::Values(MODULE.into(), list.into()));
    back(&mut rt);
    assert_eq!(own(&rt).search, "Preferred account order");
    assert_eq!(
        own(&rt).anchor.as_ref().map(|at| at.path.as_str()),
        Some(list)
    );
}

/// Coming from another page, a match far down its page is in sight and has the
/// keyboard: typing would otherwise change a setting out of sight.
#[test]
fn a_match_far_down_another_page_comes_into_sight() {
    let fields: serde_json::Map<String, Value> = (0..60)
        .map(|at| {
            let field = json!({"type": "integer", "title": format!("Garden bed {at:02}")});
            (format!("bed_{at:02}"), field)
        })
        .collect();
    let mut rt = sample_form(Value::Object(fields));
    let pane = pane_id(&rt.state);
    for wanted in ["Garden bed 55", "Garden bed 31", "Garden bed 02"] {
        rt.update(move |s, tx| crate::panes::settings::go(s, pane, Page::Appearance, tx));
        settle(&mut rt, 4);
        search_for(&mut rt, wanted);
        push(&mut rt, Key::Enter);
        assert_eq!(page(&rt), Page::Module(MODULE.into()));
        let setting = value(&rt, &format!("/bed_{}", &wanted[11..]));
        wait_for(&mut rt, |rt| focused(rt, &setting));
        in_sight(&mut rt, &setting, wanted);
    }
}

/// Fails unless the control `key` stands whole within its page once the page
/// has come to rest.
fn in_sight(rt: &mut Runtime<App>, key: &str, what: &str) {
    settle(rt, 20);
    let page = scroll(pane_id(&rt.state), "page");
    let [_, top, _, height] = rect_of(rt, &page).expect("the page");
    let [_, y, _, h] = rect_of(rt, key).expect("the control is drawn");
    let bottom = top + height;
    assert!(
        y >= top && y + h <= bottom,
        "{what} at {y}, {h} high, in {top} to {bottom}"
    );
}

/// Many matches are built only near sight, and the keyboard's pick brings
/// each into sight as it moves down the list.
#[test]
fn a_long_list_of_matches_is_built_near_sight_and_follows_the_keyboard() {
    let properties: serde_json::Map<String, Value> = (0..90)
        .map(|n| {
            (
                format!("knob_{n:02}"),
                json!({"type":"integer", "title": format!("Knob {n:02}")}),
            )
        })
        .collect();
    let mut rt = sample_form(Value::Object(properties));
    settle(&mut rt, 4);
    let pane = pane_id(&rt.state);
    search_for(&mut rt, "knob");
    let built = |rt: &Runtime<App>| {
        rt.elements()
            .iter()
            .filter(|e| {
                e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with(&format!("settings-row-{pane}-")))
            })
            .count()
    };
    assert!(built(&rt) < 90, "only the matches near sight are built");
    assert!(rect_of(&rt, &pick_key(pane, 89)).is_none());
    focus(&mut rt, &crate::holder::pane_key(pane));
    for _ in 0..90 {
        push(&mut rt, Key::Down);
    }
    assert_eq!(own(&rt).picked, Some(89));
    wait_for(&mut rt, |rt| rect_of(rt, &pick_key(pane, 89)).is_some());
    assert!(built(&rt) < 90);
    push(&mut rt, Key::Escape);
    assert!(own(&rt).search.is_empty(), "Escape clears the search");
}
