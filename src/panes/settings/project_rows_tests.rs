//! The person's own settings for one project, as Atlas Web's Settings
//! page shows them and its controls change them: a press stages exactly
//! the member it changes into that project's own draft, under the page's
//! authority it was drawn under, and never into the project file's; the
//! foot offers the draft that claims the page; a draft stranded by the
//! project's loss shows only saved values and is discarded from the foot
//! of any page of its module; and a window never keeps a page of these
//! settings it may no longer show, in its place or through its history.

use alfonso_core::panes::settings::editing::complete_add::{Add, Place};
use alfonso_core::wire::settings::{Edit, WatchEvent};

use super::scenes::project_rows::{self, ATLAS, ATLAS_NAME, BILLING, MAP, MODULE, State, member};
use super::*;
use crate::panes::settings::pages::personal as owned;
use crate::source::settings_reads::{take_registry, take_watch};

fn scene(state: State) -> Runtime<App> {
    let mut rt = window_of((1280., 800.));
    rt.update(|s, _| {
        s.settings_reads.calls = Some(Vec::new());
        s.settings_reads.now = Some(Instant::now());
    });
    rt.update(move |s, _| project_rows::show(s, state));
    settle(&mut rt, 6);
    rt
}

fn personal(project: &str) -> DraftKey {
    DraftKey::personal_project(MODULE, project)
}

fn project(id: &str) -> DraftKey {
    DraftKey::new(MODULE, Level::Project(id.into()))
}

fn maintenance(project: &str) -> String {
    member(project, "maintenance")
}

fn branches(project: &str) -> String {
    member(project, "branches")
}

/// The control the page draws for the setting at `path` of `key`'s draft,
/// as the window shows it now.
fn drawn(rt: &Runtime<App>, key: &DraftKey, path: &str) -> owned::Bound {
    let window = rt.state.windows.first_id();
    owned::Bound::new(&rt.state, window, key, path)
}

/// A press of the control `bound` in the first window, holding `action`.
fn press(rt: &mut Runtime<App>, bound: &owned::Bound, action: EditAction) -> bool {
    let mut staged = false;
    let bound = bound.clone();
    rt.update(|s, _| {
        let window = s.windows.first_id();
        staged = owned::act_stage(s, window, &bound, action);
    });
    settle(rt, 3);
    staged
}

/// A press of the control the page draws now for `path` of `key`'s draft.
fn press_drawn(rt: &mut Runtime<App>, key: &DraftKey, path: &str, action: EditAction) -> bool {
    let bound = drawn(rt, key, path);
    press(rt, &bound, action)
}

#[track_caller]
fn click_key(rt: &mut Runtime<App>, key: &str, what: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{what} is drawn"));
    click(rt, rect);
}

fn held(rt: &Runtime<App>, key: &DraftKey) -> Option<Vec<Edit>> {
    rt.state
        .data
        .settings
        .drafts
        .get(key)
        .map(|draft| draft.held().to_vec())
}

/// One edit of the person's own settings file at `path`: never routed to
/// a project or a workspace.
fn edit(path: &str, action: EditAction) -> Vec<Edit> {
    vec![Edit {
        module_id: MODULE.into(),
        layer: "user".into(),
        path: path.into(),
        workspace_id: None,
        project_id: None,
        action,
    }]
}

fn said(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
        .and_then(|element| element.text)
}

fn claim(rt: &Runtime<App>) -> Option<DraftKey> {
    Driver::level_review(&rt.state.data).page_claim(&rt.state.data.settings, &project(ATLAS))
}

fn set(path: &str, value: Value) -> Vec<Edit> {
    edit(path, EditAction::Set(value))
}

fn level_to(rt: &mut Runtime<App>, level: Level) {
    rt.update(|s, tx| {
        let pane = pane_id(s);
        select_level(s, pane, level, tx);
    });
    settle(rt, 4);
}

#[test]
fn the_menu_stages_one_personal_set_and_the_foot_offers_that_draft() {
    let mut rt = scene(State::Follow);
    let path = maintenance(ATLAS);
    let pane = pane_id(&rt.state);
    let window = rt.state.windows.first_id();
    let pick = crate::panes::settings::pages::pick_rows(&rt.state, window)
        .iter()
        .position(|row| row.path() == path)
        .expect("the project's own row");
    rt.update(|_, tx| tx.scroll_into_view_in(scroll(pane, "page"), pick_key(pane, pick)));
    settle(&mut rt, 6);
    click_key(
        &mut rt,
        &fields::control_key(pane, &path),
        "the shared menu",
    );
    settle(&mut rt, 3);
    let on = rt
        .elements()
        .into_iter()
        .filter(|e| e.text.as_deref() == Some("On") && !e.exiting)
        .map(|e| e.rect)
        .next_back()
        .expect("the menu's On");
    click(&mut rt, on);
    settle(&mut rt, 4);
    assert_eq!(held(&rt, &personal(ATLAS)), Some(set(&path, json!("on"))));
    assert!(!rt.state.data.settings.drafts.contains_key(&project(ATLAS)));
    assert_eq!(claim(&rt), Some(personal(ATLAS)));
    assert_eq!(
        said(&rt, review::SUMMARY).as_deref(),
        Some(
            "1 unsaved change \u{b7} Context and Memory Manager \u{b7} your personal settings \
             for Studio / Atlas Web"
        )
    );
    assert_eq!(
        review::target(&rt.state, window, &personal(ATLAS)),
        "Context and Memory Manager \u{b7} your personal settings for Studio / Atlas Web"
    );
    assert_eq!(
        review::draft_scope(&rt.state, window, &personal(ATLAS)),
        "your personal settings for Studio / Atlas Web"
    );
    assert!(rect_of(&rt, review::REVIEW).is_some());
    assert!(calls(&rt).is_empty(), "staging sends nothing");
}

#[test]
fn the_project_files_controls_wait_while_the_personal_draft_claims_the_page() {
    let mut rt = scene(State::Follow);
    let ordinary = "/memory/enabled";
    let ordinary_press = drawn(&rt, &project(ATLAS), ordinary);
    assert!(ordinary_press.press.is_some(), "bound to the page");
    assert!(press_drawn(
        &mut rt,
        &personal(ATLAS),
        &maintenance(ATLAS),
        EditAction::Set(json!("off"))
    ));
    // The press drawn before the claim, and one drawn now, both do nothing.
    assert!(!press(
        &mut rt,
        &ordinary_press,
        EditAction::Set(json!(false))
    ));
    assert!(!press_drawn(
        &mut rt,
        &project(ATLAS),
        ordinary,
        EditAction::Set(json!(false))
    ));
    assert!(!rt.state.data.settings.drafts.contains_key(&project(ATLAS)));
    // Discard in the foot gives the page back; the old press stays spent.
    click_key(&mut rt, review::DISCARD, "Discard");
    settle(&mut rt, 3);
    assert!(!rt.state.data.settings.drafts.contains_key(&personal(ATLAS)));
    assert_eq!(claim(&rt), None);
    assert!(!press(
        &mut rt,
        &ordinary_press,
        EditAction::Set(json!(false))
    ));
    assert!(press_drawn(
        &mut rt,
        &project(ATLAS),
        ordinary,
        EditAction::Set(json!(false))
    ));
    assert_eq!(claim(&rt), Some(project(ATLAS)));
    assert!(!press_drawn(
        &mut rt,
        &personal(ATLAS),
        &maintenance(ATLAS),
        EditAction::Set(json!("on"))
    ));
    assert!(!rt.state.data.settings.drafts.contains_key(&personal(ATLAS)));
}

#[test]
fn a_press_drawn_on_an_earlier_visit_or_for_another_project_stages_nothing() {
    let mut rt = scene(State::Follow);
    let earlier = drawn(&rt, &personal(ATLAS), &maintenance(ATLAS));
    level_to(&mut rt, Level::Project(BILLING.into()));
    level_to(&mut rt, Level::Project(ATLAS.into()));
    assert!(!press(&mut rt, &earlier, EditAction::Set(json!("on"))));
    // Billing's member, pressed on Atlas Web's page, is never drawn here.
    rt.update(|s, _| project_rows::project_pair(s, MODULE, BILLING));
    let billing = drawn(&rt, &personal(BILLING), &maintenance(BILLING));
    assert!(!press(&mut rt, &billing, EditAction::Set(json!("on"))));
    assert!(rt.state.data.settings.drafts.is_empty());
    assert!(press_drawn(
        &mut rt,
        &personal(ATLAS),
        &maintenance(ATLAS),
        EditAction::Set(json!("on"))
    ));
}

#[test]
fn the_reset_arrow_takes_out_only_its_saved_member() {
    let mut rt = scene(State::Override);
    let path = maintenance(ATLAS);
    let pane = pane_id(&rt.state);
    rt.update(|_, tx| tx.scroll_key_to(fields::row_key(pane, "/dreamer"), 0.));
    settle(&mut rt, 6);
    click_key(
        &mut rt,
        &format!("settings-reset-{pane}-{path}"),
        "the reset arrow",
    );
    settle(&mut rt, 3);
    assert_eq!(
        held(&rt, &personal(ATLAS)),
        Some(edit(&path, EditAction::Remove))
    );
}

#[test]
fn the_personal_list_adds_through_the_standard_sheet_only_under_its_page() {
    let mut rt = scene(State::Branches);
    let list = branches(ATLAS);
    let window = rt.state.windows.first_id();
    let press_now = |rt: &Runtime<App>| {
        owned::press(&rt.state, window, &personal(ATLAS)).expect("the page's authority")
    };
    let mut opened = None;
    let press = press_now(&rt);
    rt.update(|s, _| {
        opened = add_form::open_personal(s, window, &list, Place::List(&list), press.clone());
    });
    let form = opened.take().expect("the sheet opens");
    let mut added = None;
    rt.update(|s, _| {
        added = Some(add_form::commit(
            s,
            window,
            &form,
            Add::Item {
                list: &list,
                value: Some(json!("nightly")),
            },
        ))
    });
    assert_eq!(added, Some(Ok(format!("{list}/2"))));
    assert_eq!(
        held(&rt, &personal(ATLAS)),
        Some(set(&list, json!(["stable", "release", "nightly"])))
    );
    // A sheet left open while the window moves to another project adds
    // nothing, and neither does one whose row the switch hides now.
    let press = press_now(&rt);
    rt.update(|s, _| {
        opened = add_form::open_personal(s, window, &list, Place::List(&list), press.clone());
    });
    let form = opened.take().expect("a second sheet opens");
    level_to(&mut rt, Level::Project(BILLING.into()));
    level_to(&mut rt, Level::Project(ATLAS.into()));
    rt.update(|s, _| {
        added = Some(add_form::commit(
            s,
            window,
            &form,
            Add::Item {
                list: &list,
                value: Some(json!("late")),
            },
        ))
    });
    assert_eq!(added, Some(Err(add_form::AddFailure::Stale)));
    // A sheet whose row the switch then hides adds nothing either.
    rt.update(|s, tx| {
        let pane = pane_id(s);
        go(s, pane, Page::Values(MODULE.into(), list.clone()), tx);
    });
    settle(&mut rt, 3);
    let press = press_now(&rt);
    rt.update(|s, _| {
        opened = add_form::open_personal(s, window, &list, Place::List(&list), press.clone());
    });
    let form = opened.take().expect("a third sheet opens");
    rt.update(|s, tx| {
        let pane = pane_id(s);
        pick_depth(s, pane, Depth::Simple, tx);
    });
    settle(&mut rt, 3);
    rt.update(|s, _| {
        added = Some(add_form::commit(
            s,
            window,
            &form,
            Add::Item {
                list: &list,
                value: Some(json!("hidden")),
            },
        ))
    });
    assert_eq!(added, Some(Err(add_form::AddFailure::Stale)));
    assert_eq!(
        held(&rt, &personal(ATLAS)),
        Some(set(&list, json!(["stable", "release", "nightly"])))
    );
}

#[test]
fn a_press_drawn_in_one_window_does_nothing_in_another() {
    const SECOND: &str = "second";
    let mut rt = scene(State::Follow);
    let first = drawn(&rt, &personal(ATLAS), &maintenance(ATLAS));
    rt.update(|s, _| {
        s.open_test_window(SECOND);
        opening_level(s, Some(SECOND), Some((ATLAS.into(), ATLAS_NAME.into())));
        views_mut(s, Some(SECOND)).page = Page::Module(MODULE.into());
    });
    settle(&mut rt, 4);
    let second = rt.state.windows.id_of(Some(SECOND));
    let mut staged = None;
    rt.update(|s, _| {
        staged = Some(owned::act_stage(
            s,
            second,
            &first,
            EditAction::Set(json!("on")),
        ))
    });
    assert_eq!(staged, Some(false));
    assert!(rt.state.data.settings.drafts.is_empty());
    let own = owned::Bound::new(&rt.state, second, &personal(ATLAS), &maintenance(ATLAS));
    rt.update(|s, _| {
        staged = Some(owned::act_stage(
            s,
            second,
            &own,
            EditAction::Set(json!("on")),
        ))
    });
    assert_eq!(staged, Some(true));
    assert_eq!(
        held(&rt, &personal(ATLAS)),
        Some(set(&maintenance(ATLAS), json!("on")))
    );
}

#[test]
fn a_stranded_draft_shows_saved_values_and_is_discarded_from_its_modules_foot() {
    let mut rt = scene(State::Follow);
    assert!(press_drawn(
        &mut rt,
        &personal(ATLAS),
        &maintenance(ATLAS),
        EditAction::Set(json!("on"))
    ));
    // Billing's own draft, staged on Billing's page.
    level_to(&mut rt, Level::Project(BILLING.into()));
    rt.update(|s, _| project_rows::project_pair(s, MODULE, BILLING));
    settle(&mut rt, 3);
    assert!(press_drawn(
        &mut rt,
        &personal(BILLING),
        &maintenance(BILLING),
        EditAction::Set(json!("off"))
    ));
    // Atlas Web leaves the registry, then comes back under the same id.
    rt.update(|s, _| {
        let mut listing = project_rows::listing();
        if let Some(projects) = listing.projects.as_mut() {
            projects.retain(|row| row.id() != Some(ATLAS));
        }
        take_registry(&mut s.data, Some(listing));
        take_registry(&mut s.data, Some(project_rows::listing()));
    });
    level_to(&mut rt, Level::Project(ATLAS.into()));
    let drafts = &rt.state.data.settings.drafts;
    assert!(drafts[&personal(ATLAS)].personal_stranded());
    assert!(!drafts[&personal(BILLING)].personal_stranded());
    let pane = pane_id(&rt.state);
    rt.update(|_, tx| tx.scroll_key_to(fields::row_key(pane, "/dreamer"), 0.));
    settle(&mut rt, 6);
    // The rows show what is saved, never the stranded edit, and offer no
    // control; the page claims nothing.
    assert!(has(&rt, "Saved in your personal settings for Atlas Web."));
    assert!(has(&rt, "Follow the stack setting"));
    assert!(rect_of(&rt, &fields::control_key(pane, &maintenance(ATLAS))).is_none());
    assert_eq!(claim(&rt), None);
    let notice = "1 unsaved change in your personal settings for Studio / Atlas Web";
    assert_eq!(said(&rt, review::STRANDED).as_deref(), Some(notice));
    assert!(rect_of(&rt, review::REVIEW).is_none(), "never reviewed");
    // Another module's page names nothing of it.
    page(&mut rt, "aft");
    assert_eq!(said(&rt, review::STRANDED), None);
    // Everywhere's page of its module names it, and Discard takes out that
    // draft alone.
    level_to(&mut rt, Level::User);
    page(&mut rt, MODULE);
    assert_eq!(said(&rt, review::STRANDED).as_deref(), Some(notice));
    click_key(&mut rt, review::DISCARD_STRANDED, "Discard");
    settle(&mut rt, 3);
    let drafts = &rt.state.data.settings.drafts;
    assert!(!drafts.contains_key(&personal(ATLAS)));
    assert_eq!(
        held(&rt, &personal(BILLING)),
        Some(set(&maintenance(BILLING), json!("off")))
    );
    assert!(calls(&rt).is_empty(), "discarding sends nothing");
}

#[test]
fn a_window_never_keeps_a_personal_page_it_may_no_longer_show() {
    let mut rt = scene(State::Branches);
    let list = branches(ATLAS);
    let atlas_page = Page::Values(MODULE.into(), list.clone());
    let module_page = Page::Module(MODULE.into());
    assert_eq!(views(&rt.state, FIRST_WINDOW).page, atlas_page);
    // Lowering the switch moves the window to the module's page, and
    // raising it again brings nothing back.
    rt.update(|s, tx| {
        let pane = pane_id(s);
        pick_depth(s, pane, Depth::Simple, tx);
    });
    settle(&mut rt, 3);
    assert_eq!(views(&rt.state, FIRST_WINDOW).page, module_page);
    rt.update(|s, tx| {
        let pane = pane_id(s);
        pick_depth(s, pane, Depth::Advanced, tx);
    });
    settle(&mut rt, 3);
    assert_eq!(views(&rt.state, FIRST_WINDOW).page, module_page);
    // The map's own page and another project's member never show.
    for path in [MAP.to_owned(), branches(BILLING)] {
        rt.update(|s, tx| {
            let pane = pane_id(s);
            go(s, pane, Page::Values(MODULE.into(), path.clone()), tx);
        });
        settle(&mut rt, 3);
        assert_eq!(views(&rt.state, FIRST_WINDOW).page, module_page, "{path}");
    }
}

#[test]
fn history_never_brings_a_personal_page_to_another_project_of_the_same_name() {
    let mut rt = scene(State::Branches);
    let list = branches(ATLAS);
    let atlas_page = Page::Values(MODULE.into(), list.clone());
    let module_page = Page::Module(MODULE.into());
    // A second Atlas Web, in another workspace.
    const TWIN: &str = "pj-1111111111111111";
    rt.update(|s, _| {
        let mut listing = project_rows::listing();
        listing.workspaces.get_or_insert_default().push(
            serde_json::from_value(json!({"workspaceId": "w-other", "name": "Other"})).unwrap(),
        );
        listing.projects.get_or_insert_default().push(
            serde_json::from_value(
                json!({"projectId": TWIN, "workspaceId": "w-other", "name": ATLAS_NAME}),
            )
            .unwrap(),
        );
        take_registry(&mut s.data, Some(listing));
        project_rows::project_pair(s, MODULE, TWIN);
    });
    settle(&mut rt, 3);
    assert_eq!(views(&rt.state, FIRST_WINDOW).page, atlas_page);
    level_to(&mut rt, Level::Project(TWIN.into()));
    assert_eq!(views(&rt.state, FIRST_WINDOW).page, module_page);
    assert!(!has(&rt, "stable") && !has(&rt, "release"));
    // Back is Atlas Web's own page again, its list in place; Forward is
    // the twin's module page, never Atlas Web's list under the twin.
    rt.update(|s, tx| s.go(false, tx));
    settle(&mut rt, 4);
    assert_eq!(
        views(&rt.state, FIRST_WINDOW).level,
        Level::Project(ATLAS.into())
    );
    assert_eq!(views(&rt.state, FIRST_WINDOW).page, atlas_page);
    assert!(has(&rt, "stable") && has(&rt, "release"));
    rt.update(|s, tx| s.go(true, tx));
    settle(&mut rt, 4);
    assert_eq!(
        views(&rt.state, FIRST_WINDOW).level,
        Level::Project(TWIN.into())
    );
    assert_eq!(views(&rt.state, FIRST_WINDOW).page, module_page);
    assert!(!has(&rt, "stable") && !has(&rt, "release"));
    // Changed back to Atlas Web and its list once more, then the switch
    // lowered: Back and Forward land on the module's page.
    level_to(&mut rt, Level::Project(ATLAS.into()));
    rt.update(|s, tx| {
        let pane = pane_id(s);
        go(s, pane, Page::Values(MODULE.into(), list.clone()), tx);
    });
    settle(&mut rt, 3);
    assert_eq!(views(&rt.state, FIRST_WINDOW).page, atlas_page);
    rt.update(|s, tx| {
        let pane = pane_id(s);
        go(s, pane, Page::Module(MODULE.into()), tx);
        pick_depth(s, pane, Depth::Simple, tx);
    });
    settle(&mut rt, 3);
    rt.update(|s, tx| s.go(false, tx));
    settle(&mut rt, 4);
    assert_eq!(views(&rt.state, FIRST_WINDOW).page, module_page);
}

const FIRST_WINDOW: Option<&str> = crate::state::FIRST;

/// The pinned top-level map keyed by project ids, a loose setting of its
/// module: its member shows in General, at the map's place, from Advanced
/// on, though the member declares no level of its own.
#[test]
fn the_pinned_top_level_map_shows_its_member_in_general_from_advanced_on() {
    const HINTS: &str = "sample-display-hints";
    let mut rt = window_of((1280., 800.));
    rt.update(|s, _| {
        s.settings_reads.calls = Some(Vec::new());
        s.settings_reads.now = Some(Instant::now());
    });
    rt.update(|s, _| {
        sample::setup(s, Page::Module(HINTS.into()));
        let roster = s.data.settings.modules.as_mut().unwrap().as_mut().unwrap();
        roster.modules.push(
            serde_json::from_value(json!({
                "module_id": HINTS, "display_name": "Display hints", "status": "adopted",
                "gated": true
            }))
            .unwrap(),
        );
        let schema = decode_schema(include_bytes!(
            "../../../fixtures/config-settings-v1/schema-display-hints.reply.json"
        ))
        .unwrap();
        sample::install(s, sample::with_defaults(schema));
        let roster = s
            .data
            .settings
            .modules
            .clone()
            .and_then(Result::ok)
            .unwrap();
        take_watch(&mut s.data, WatchEvent::Resync(roster));
        take_registry(&mut s.data, Some(project_rows::listing()));
        let first = s.windows.first_id();
        opening_level(s, first, Some((ATLAS.into(), ATLAS_NAME.into())));
        project_rows::project_pair(s, HINTS, ATLAS);
    });
    settle(&mut rt, 4);
    let note = "Saved in your personal settings for Atlas Web.";
    let switch = |rt: &mut Runtime<App>, depth: Depth| {
        rt.update(move |s, tx| {
            let pane = pane_id(s);
            pick_depth(s, pane, depth, tx);
        });
        settle(rt, 4);
    };
    switch(&mut rt, Depth::Simple);
    assert!(!has(&rt, note) && !has(&rt, "Enable maintenance"));
    for depth in [Depth::Advanced, Depth::Expert] {
        switch(&mut rt, depth);
        assert!(
            has(&rt, note) && has(&rt, "Enable maintenance"),
            "{depth:?}"
        );
        assert!(has(&rt, "General"));
        assert!(top_of(&rt, "General") < top_of(&rt, note));
        assert!(top_of(&rt, note) < top_of(&rt, "Enable maintenance"));
        assert!(!has(&rt, "Project maintenance") && !has(&rt, "Maintenance settings"));
    }
    let path = format!("/maintenance/{ATLAS}/enabled");
    let key = DraftKey::personal_project(HINTS, ATLAS);
    assert!(press_drawn(
        &mut rt,
        &key,
        &path,
        EditAction::Set(json!(true))
    ));
    assert_eq!(
        held(&rt, &key),
        Some(vec![Edit {
            module_id: HINTS.into(),
            layer: "user".into(),
            path,
            workspace_id: None,
            project_id: None,
            action: EditAction::Set(json!(true)),
        }])
    );
    assert!(
        !rt.state
            .data
            .settings
            .drafts
            .contains_key(&DraftKey::new(HINTS, Level::Project(ATLAS.into())))
    );
}

/// Atlas Web's page with nothing of its own saved, as [`scene`]'s Follow
/// draws it, over the declaration as `change` leaves it.
fn scene_over(change: impl FnOnce(&mut Value)) -> Runtime<App> {
    let mut rt = window_of((1280., 800.));
    rt.update(|s, _| {
        s.settings_reads.calls = Some(Vec::new());
        s.settings_reads.now = Some(Instant::now());
    });
    rt.update(move |s, _| {
        super::scenes::capy::open(s, Page::Module(MODULE.into()), Depth::Advanced, true, false);
        let mut raw = project_rows::declaration().raw;
        change(&mut raw);
        project_rows::install(s, project_rows::decode(raw), json!({}));
        let first = s.windows.first_id();
        opening_level(s, first, Some((ATLAS.into(), ATLAS_NAME.into())));
        project_rows::project_pair(s, MODULE, ATLAS);
    });
    settle(&mut rt, 6);
    rt
}

/// A control drawn while its row showed, pressed on the same visit once
/// Background maintenance folds behind its feature's switch, stages
/// nothing; once the section opens again, the same press stages its edit.
#[test]
fn a_held_press_stages_nothing_once_its_section_folds_on_the_same_visit() {
    use alfonso_core::panes::settings::setup::FeatureFold;
    let mut rt = scene_over(|raw| {
        raw["properties"]["dreamer"]["x-ck-setup"] = json!({
            "feature": "maintenance", "order": 0, "recommended": {"/dreamer/enabled": true}
        });
    });
    let path = maintenance(ATLAS);
    let pane = pane_id(&rt.state);
    let control = drawn(&rt, &personal(ATLAS), &path);
    assert!(control.press.is_some(), "drawn under the page's authority");
    let visit = views(&rt.state, FIRST_WINDOW).visit;
    rt.update(|s, _| {
        s.panes
            .settings
            .feature_folds
            .insert("/dreamer".into(), FeatureFold { folded: true });
    });
    settle(&mut rt, 3);
    assert_eq!(
        views(&rt.state, FIRST_WINDOW).visit,
        visit,
        "the same visit"
    );
    assert!(rect_of(&rt, &fields::control_key(pane, &path)).is_none());
    assert!(!press(&mut rt, &control, EditAction::Set(json!("on"))));
    assert!(rt.state.data.settings.drafts.is_empty());
    rt.update(|s, _| {
        s.panes
            .settings
            .feature_folds
            .insert("/dreamer".into(), FeatureFold { folded: false });
    });
    settle(&mut rt, 3);
    assert!(press(&mut rt, &control, EditAction::Set(json!("on"))));
    assert_eq!(held(&rt, &personal(ATLAS)), Some(set(&path, json!("on"))));
}

/// The same for a control whose row the depth switch hides on the same
/// visit, and for one pressed while the window's search shows in place of
/// the page.
#[test]
fn a_held_press_stages_nothing_while_the_switch_or_a_search_hides_its_row() {
    let mut rt = scene(State::Follow);
    let path = maintenance(ATLAS);
    let control = drawn(&rt, &personal(ATLAS), &path);
    let visit = views(&rt.state, FIRST_WINDOW).visit;
    let switch = |rt: &mut Runtime<App>, depth: Depth| {
        rt.update(move |s, tx| {
            let pane = pane_id(s);
            pick_depth(s, pane, depth, tx);
        });
        settle(rt, 3);
    };
    switch(&mut rt, Depth::Simple);
    assert_eq!(
        views(&rt.state, FIRST_WINDOW).visit,
        visit,
        "the same visit"
    );
    assert!(!press(&mut rt, &control, EditAction::Set(json!("on"))));
    switch(&mut rt, Depth::Advanced);
    rt.update(|s, _| views_mut(s, FIRST_WINDOW).search = "maintenance".into());
    settle(&mut rt, 3);
    assert_eq!(
        views(&rt.state, FIRST_WINDOW).visit,
        visit,
        "the same visit"
    );
    assert!(!press(&mut rt, &control, EditAction::Set(json!("on"))));
    assert!(rt.state.data.settings.drafts.is_empty());
    rt.update(|s, _| views_mut(s, FIRST_WINDOW).search.clear());
    settle(&mut rt, 3);
    assert!(press(&mut rt, &control, EditAction::Set(json!("on"))));
    assert_eq!(held(&rt, &personal(ATLAS)), Some(set(&path, json!("on"))));
}

/// A member whose map, or whose section, a shown-when condition hides on
/// the project's page has no row, and a control for it stages nothing;
/// with the condition met, the same control stages its edit.
#[test]
fn a_press_for_a_member_hidden_by_its_maps_or_sections_condition_stages_nothing() {
    for at in [
        "/properties/dreamer/properties/project_settings",
        "/properties/dreamer",
    ] {
        for (equals, shows) in [(false, false), (true, true)] {
            let mut rt = scene_over(|raw| {
                raw.pointer_mut(at).expect("the marked field")["x-ck-shown-when"] =
                    json!({"setting": "/dreamer/enabled", "equals": equals});
            });
            let path = maintenance(ATLAS);
            let pane = pane_id(&rt.state);
            let control = drawn(&rt, &personal(ATLAS), &path);
            assert_eq!(
                crate::panes::settings::pages::pick_rows(&rt.state, FIRST_WINDOW)
                    .iter()
                    .any(|row| row.path() == path),
                shows,
                "{at} shown when {equals}"
            );
            if !shows {
                assert!(rect_of(&rt, &fields::control_key(pane, &path)).is_none());
            }
            assert_eq!(
                press(&mut rt, &control, EditAction::Set(json!("on"))),
                shows,
                "{at} shown when {equals}"
            );
            assert_eq!(
                held(&rt, &personal(ATLAS)),
                shows.then(|| set(&path, json!("on"))),
                "{at} shown when {equals}"
            );
        }
    }
}

/// Chooses On from Nightly maintenance's shared menu on Atlas Web's page,
/// by pointer, as the person does.
fn choose_on(rt: &mut Runtime<App>) {
    let path = maintenance(ATLAS);
    let pane = pane_id(&rt.state);
    let window = rt.state.windows.first_id();
    let pick = crate::panes::settings::pages::pick_rows(&rt.state, window)
        .iter()
        .position(|row| row.path() == path)
        .expect("the project's own row");
    rt.update(|_, tx| tx.scroll_into_view_in(scroll(pane, "page"), pick_key(pane, pick)));
    settle(rt, 6);
    click_key(rt, &fields::control_key(pane, &path), "the shared menu");
    settle(rt, 3);
    let on = rt
        .elements()
        .into_iter()
        .filter(|e| e.text.as_deref() == Some("On") && !e.exiting)
        .map(|e| e.rect)
        .next_back()
        .expect("the menu's On");
    click(rt, on);
    settle(rt, 4);
}

/// Answers every read, schema and watch request the settings driver has
/// recorded since `seen` with what the scene installed, as a daemon that
/// still holds the same settings would, until it asks for nothing more.
fn fulfil(rt: &mut Runtime<App>, seen: &mut usize) {
    use crate::source::settings_reads::take_shows;
    use alfonso_core::panes::settings::levels::Half;
    use alfonso_core::wire::settings::Show;

    for _ in 0..12 {
        settle(rt, 3);
        let (mut reads, mut schemas, mut watch, mut registry) =
            (Vec::new(), Vec::new(), false, false);
        for call in &calls(rt)[*seen..] {
            match call {
                Request::Shows(read) => reads.push(read.clone()),
                Request::Schema(module) => schemas.push(module.clone()),
                Request::Watch => watch = true,
                Request::Registry => registry = true,
                _ => {}
            }
        }
        *seen = calls(rt).len();
        if reads.is_empty() && schemas.is_empty() && !watch && !registry {
            return;
        }
        rt.update(move |s, _| {
            if watch {
                let roster = s
                    .data
                    .settings
                    .modules
                    .clone()
                    .and_then(Result::ok)
                    .unwrap();
                take_watch(&mut s.data, WatchEvent::Resync(roster));
            }
            if registry {
                take_registry(&mut s.data, Some(project_rows::listing()));
            }
            for module in schemas {
                if let Some(Ok(schema)) = s.data.settings.schemas.get(&module).cloned() {
                    take_schema(&mut s.data, module, Ok(schema));
                }
            }
            for read in reads {
                let Some(pair) = s.data.settings.show_pairs.get(read.key()).cloned() else {
                    continue;
                };
                let answer = |show: &Show, half: Half| {
                    let mut show = show.clone();
                    let target = read.target(half);
                    show.project_id = target.project_id.clone();
                    show.through = target.through.map(str::to_owned);
                    show
                };
                let shown = answer(&pair.shown, Half::Shown);
                let above = answer(&pair.above, Half::Above);
                take_shows(&mut s.data, &read, Some(shown), Some(above));
            }
        });
    }
    panic!("the settings driver kept asking: {:?}", &calls(rt)[*seen..]);
}

/// On a linked window whose reads are answered, Review… in the foot of
/// the personal draft, pressed by pointer, asks for exactly one plan: of
/// Atlas Web's own draft, over the generation read, holding the one
/// user-layer Set the menu staged, and nothing is applied.
#[test]
fn review_in_the_foot_plans_the_personal_draft_alone() {
    let mut rt = scene(State::Follow);
    choose_on(&mut rt);
    let path = maintenance(ATLAS);
    assert_eq!(held(&rt, &personal(ATLAS)), Some(set(&path, json!("on"))));
    rt.update(|s, _| {
        linked(s);
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
    });
    let mut seen = 0;
    fulfil(&mut rt, &mut seen);
    assert_eq!(
        held(&rt, &personal(ATLAS)),
        Some(set(&path, json!("on"))),
        "the draft stays through the reads"
    );
    assert_eq!(claim(&rt), Some(personal(ATLAS)));
    let before = calls(&rt).len();
    click_key(&mut rt, review::REVIEW, "Review\u{2026}");
    settle(&mut rt, 3);
    let sent = &calls(&rt)[before..];
    let plans: Vec<_> = sent
        .iter()
        .filter_map(|call| match call {
            Request::LevelPlan { id, bases, edits } => Some((
                id.key.clone(),
                bases.clone(),
                serde_json::to_value(edits).unwrap(),
            )),
            _ => None,
        })
        .collect();
    assert_eq!(
        plans,
        [(
            personal(ATLAS),
            std::collections::BTreeMap::from([(MODULE.to_owned(), 3)]),
            json!([{"module_id": MODULE, "layer": "user", "path": path, "set": "on"}]),
        )],
        "one plan request among {sent:?}"
    );
    assert!(
        !sent
            .iter()
            .any(|call| matches!(call, Request::LevelApply { .. })),
        "nothing is applied"
    );
}
