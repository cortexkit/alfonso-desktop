use std::io::Write;

use super::*;
use crate::panes::rail::{Choice, Sort};
use crate::placement::{file, next_to};
use crate::views::Component;

fn rect(x: f32, y: f32, width: f32, height: f32) -> SavedBounds {
    SavedBounds {
        x,
        y,
        width,
        height,
    }
}

fn record(page: &str) -> WindowRecord {
    WindowRecord {
        page: page.into(),
        ..WindowRecord::default()
    }
}

#[test]
fn wayland_size_unreadable_or_impossible_does_not_discard_the_record() {
    let fields = |width: &str, height: &str, maximized: &str| {
        format!(r#"{{"width":{width},"height":{height},"maximized":{maximized}}}"#)
    };
    for member in [
        "null".into(),
        "[]".into(),
        r#"{"maximized":true}"#.into(),
        fields("1300", "850", r#""yes""#),
        fields("0", "850", "true"),
        fields("1300", "639", "true"),
        fields("979", "850", "true"),
        fields("1300", "20000", "true"),
        fields("1e309", "850", "true"),
    ] {
        let json = format!(
            r#"{{"windows":[{{"page":"Focus","focus":"A","place":{{"display":"Side"}},"wayland_size":{member}}},{{"page":"Fleet"}}]}}"#
        );
        let saved = serde_json::from_str::<WindowRecords>(&json).unwrap();
        assert_eq!(saved.windows.len(), 2);
        let first = &saved.windows[0];
        assert_eq!(first.wayland_size, None, "{member}");
        assert_eq!(first.page, "Focus");
        assert_eq!(first.focus.as_deref(), Some("A"));
        assert_eq!(first.place.as_ref().unwrap().display, "Side");
        assert_eq!(saved.windows[1].page, "Fleet");
    }
    assert!(WaylandSize::new((f32::NAN, 850.), false).is_none());
    assert!(WaylandSize::new((1300., f32::INFINITY), false).is_none());
}

#[test]
fn wayland_size_is_omitted_for_an_old_record_and_ignored_by_an_old_reader() {
    let mut record: WindowRecord =
        serde_json::from_str(r#"{"view":"Focus","place":{"display":"Side"}}"#).unwrap();
    assert_eq!(record.wayland_size, None);
    assert!(
        serde_json::to_value(&record)
            .unwrap()
            .get("wayland_size")
            .is_none()
    );
    record.wayland_size = WaylandSize::new((1325.5, 895.), true);
    let json = serde_json::to_value(&record).unwrap();
    assert_eq!(
        json["wayland_size"],
        serde_json::json!({"width":1325.5,"height":895.,"maximized":true})
    );
    assert_eq!(
        serde_json::from_value::<WindowRecord>(json.clone()).unwrap(),
        record
    );

    // The older shape has no Wayland member and reads the same physical place.
    #[derive(Deserialize)]
    struct OldRecord {
        page: String,
        place: Option<Saved>,
    }
    let old: OldRecord = serde_json::from_value(json).unwrap();
    assert_eq!(old.page, "Focus");
    assert_eq!(old.place, record.place);
}

#[test]
fn record_round_trip_keeps_inherited_and_explicit_all_workspaces_distinct() {
    let mut a = record("Focus");
    a.place = Some(Saved {
        display: "Side".into(),
        bounds: Some(rect(-1500., 40., 1280., 820.)),
        maximized: true,
    });
    a.focus = Some("A".into());
    a.rail_open = Some(true);
    a.choices.for_page("Focus").picks.insert(1, "A".into());
    a.choices.for_page("page-9").picks.insert(1, "B".into());
    a.choices.for_page("Focus").tabs.insert(4, Component::Work);
    let b = WindowRecord {
        rail_list: Some(RailList::default()),
        rail_open: Some(false),
        ..record("Fleet")
    };
    let saved = WindowRecords {
        windows: vec![a, b],
    };
    let json = serde_json::to_value(&saved).unwrap();
    assert!(json["windows"][0].get("rail_list").is_none());
    assert_eq!(
        json["windows"][1]["rail_list"],
        serde_json::json!({"sort": "asks", "choices": []})
    );
    for window in json["windows"].as_array().unwrap() {
        assert!(window.get("scope").is_none(), "{window}");
    }
    assert_eq!(
        serde_json::from_value::<WindowRecords>(json).unwrap(),
        saved
    );
}

/// A views file as this build writes one, with `extra` keys put in, read
/// as a start reads it.
fn views_with(extra: serde_json::Value) -> Pages {
    let mut file = serde_json::to_value(Pages::initial(None)).unwrap();
    for (key, value) in extra.as_object().unwrap() {
        file[key] = value.clone();
    }
    Pages::initial(Some(Pages::from_text(&file.to_string()).unwrap()))
}

fn one_workspace(id: &str) -> RailList {
    RailList {
        sort: Sort::Asks,
        choices: vec![Choice::Workspace(id.into())],
    }
}

/// The views file's list in the tests below: nothing like the default.
fn views_list() -> RailList {
    RailList {
        sort: Sort::Name,
        choices: vec![Choice::Project("p-views".into())],
    }
}

fn restored(text: &str, pages: &Pages) -> WindowRecord {
    serde_json::from_str::<WindowRecord>(text)
        .unwrap()
        .restore(pages, &Fleet::default())
}

#[test]
fn record_restore_uses_legacy_defaults_and_drops_choices_for_missing_pages_and_nodes() {
    let mut pages = views_with(serde_json::json!({"scope": "legacy-workspace"}));
    pages.focus = Some("legacy-focus".into());
    pages.rail_open = true;
    let mut window: WindowRecord = serde_json::from_str(r#"{"view":"Focus"}"#).unwrap();
    let group = pages.get("Focus").unwrap().root.groups()[0].0;
    let held = window.choices.for_page("Focus");
    held.picks.extend([
        (group, "keep".into()),
        (999, "drop".into()),
        (4, "not-a-group".into()),
    ]);
    held.tabs.extend([
        (4, Component::Work),
        (999, Component::Work),
        (group, Component::Work),
    ]);
    window
        .choices
        .for_page("missing")
        .picks
        .insert(group, "drop".into());
    window
        .choices
        .for_page("missing")
        .tabs
        .insert(4, Component::Work);
    let mut all = window.clone();
    all.scope = Some(None);
    all.choices
        .for_page("Focus")
        .tabs
        .insert(4, Component::Empty);

    let restored = window.restore(&pages, &Fleet::default());
    assert_eq!(restored.page, "Focus");
    assert_eq!(restored.rail_list, Some(one_workspace("legacy-workspace")));
    assert_eq!(restored.scope, None, "restored, a record holds no scope");
    assert_eq!(restored.focus.as_deref(), Some("legacy-focus"));
    assert_eq!(restored.rail_open, Some(true));
    assert!(restored.choices.get("missing").is_none());
    let choices = restored.choices.get("Focus").unwrap();
    assert_eq!(choices.picks, [(group, "keep".into())].into());
    assert_eq!(choices.tabs, [(4, Component::Work)].into());

    let restored_all = all.restore(&pages, &Fleet::default());
    assert_eq!(restored_all.rail_list, Some(RailList::default()));
    assert!(restored_all.choices.get("Focus").unwrap().tabs.is_empty());
}

#[test]
fn interrupted_window_snapshot_keeps_the_old_records() {
    let dir = std::env::temp_dir().join(format!("alfonso-window-snapshot-{}", std::process::id()));
    let old = WindowRecords {
        windows: vec![record("Focus"), record("Fleet")],
    };
    old.write(&dir).unwrap();
    let old_bytes = std::fs::read(file(&dir)).unwrap();
    let error = write_snapshot(&dir, |out| {
        out.write_all(br#"{"windows":[{"page":"Work"}"#)?;
        Err(io::Error::from(io::ErrorKind::Interrupted))
    })
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    assert!(
        std::fs::read(file(&dir)).unwrap() == old_bytes,
        "interrupted publication overwrote the old window snapshot"
    );
    assert_eq!(WindowRecords::read(Some(&dir), |err| panic!("{err}")), old);
    let replacement = WindowRecords {
        windows: vec![record("Work")],
    };
    replacement.write(&dir).unwrap();
    assert_eq!(
        WindowRecords::read(Some(&dir), |err| panic!("{err}")),
        replacement
    );
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn first_window_follows_registration_order_not_id_or_focus() {
    let mut windows = WindowRegistry::default();
    assert!(windows.register(20, record("Focus")));
    assert!(windows.register(10, record("Fleet")));
    assert!(!windows.register(20, record("Work")));
    windows.focused(10);
    assert_eq!(windows.first(), Some(20));
    assert_eq!(windows.saved().windows, [record("Focus"), record("Fleet")]);

    let mut changed = record("Fleet");
    changed.rail_list = Some(RailList::default());
    assert!(windows.update(10, changed.clone()));
    assert!(!windows.update(10, changed.clone()));
    windows.close(20);
    assert_eq!(windows.first(), Some(10));
    windows.close(10);
    assert_eq!(windows.first(), None);
    assert_eq!(windows.saved().windows, [changed]);
}

#[test]
fn used_last_follows_recent_keyboard_focus_among_live_windows() {
    let mut windows = WindowRegistry::default();
    windows.register(20, record("Focus"));
    windows.register(10, record("Fleet"));
    windows.register(30, record("Work"));
    assert_eq!(windows.last_used(), None);
    windows.focused(10);
    windows.focused(20);
    windows.focused(99);
    assert_eq!(windows.last_used(), Some(20));
    windows.close(20);
    assert_eq!(windows.last_used(), Some(10));
    windows.focused(30);
    windows.focused(10);
    assert_eq!(windows.last_used(), Some(10));
    windows.close(10);
    assert_eq!(windows.last_used(), Some(30));
    windows.close(30);
    assert_eq!(windows.last_used(), None);
}

#[test]
fn next_to_clamps_to_the_windows_work_area_not_the_whole_display() {
    let display = Display {
        name: "Side".into(),
        bounds: rect(1600., 0., 1600., 1000.),
        visible_bounds: rect(1640., 0., 1560., 940.),
    };
    let opener = rect(2000., 108., 1180., 820.);
    assert_eq!(
        next_to(opener, Some(display.visible_bounds)),
        rect(2020., 120., 1180., 820.)
    );
    assert_eq!(
        next_to(opener, Some(display.bounds)),
        rect(2020., 136., 1180., 820.)
    );
}

#[test]
fn next_to_clamps_oversized_axes_independently_without_changing_size() {
    let room = rect(-1560., 40., 1560., 940.);
    assert_eq!(
        next_to(rect(-1500., 100., 1600., 820.), Some(room)),
        rect(-1560., 128., 1600., 820.)
    );
    assert_eq!(
        next_to(rect(-1500., 100., 1280., 1000.), Some(room)),
        rect(-1472., 40., 1280., 1000.)
    );
    assert_eq!(
        next_to(rect(-1500., 100., 1600., 1000.), Some(room)),
        rect(-1560., 40., 1600., 1000.)
    );
}

/// An earlier build's window file with two records of its own and one that
/// saved neither key, read against a views file whose list is nothing like
/// the default: the first record's workspace is chosen at once, before any
/// identity list, the explicit null shows every workspace in the default
/// order rather than the views file's, and only the record with neither key
/// takes the views file's list. Saved again, every record holds
/// `rail_list` and none holds `scope`, and the file reads back the same.
#[test]
fn an_earlier_builds_records_restore_their_lists_and_are_saved_with_rail_list_alone() {
    let pages = views_with(serde_json::json!({
        "rail_list": {"sort": "name", "choices": [{"project": "p-views"}]}
    }));
    assert_eq!(pages.rail_list(), views_list());
    let old: WindowRecords = serde_json::from_str(
        r#"{"windows": [
            {"page": "Focus", "scope": "w-one", "rail_open": true},
            {"page": "Fleet", "scope": null},
            {"page": "Work"}
        ]}"#,
    )
    .unwrap();
    let mut windows = WindowRegistry::default();
    for (id, record) in old.windows.into_iter().enumerate() {
        windows.register(id as u64, record.restore(&pages, &Fleet::default()));
    }
    let saved = windows.saved();
    let lists: Vec<_> = saved.windows.iter().map(|r| r.rail_list.clone()).collect();
    assert_eq!(
        lists,
        [
            Some(one_workspace("w-one")),
            Some(RailList::default()),
            Some(views_list())
        ]
    );

    let dir = std::env::temp_dir().join(format!("alfonso-rail-lists-{}", std::process::id()));
    saved.write(&dir).unwrap();
    let text = std::fs::read_to_string(file(&dir)).unwrap();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    let written: Vec<_> = json["windows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|window| {
            assert!(window.get("scope").is_none(), "{window}");
            window["rail_list"].clone()
        })
        .collect();
    assert_eq!(
        written,
        [
            serde_json::json!({"sort": "asks", "choices": [{"workspace": "w-one"}]}),
            serde_json::json!({"sort": "asks", "choices": []}),
            serde_json::json!({"sort": "name", "choices": [{"project": "p-views"}]}),
        ]
    );
    assert_eq!(
        WindowRecords::read(Some(&dir), |err| panic!("{err}")),
        saved
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// What an earlier build's `scope` stands for. A workspace id is that one
/// workspace in the default order straight away: no identity list is read,
/// and neither a workspace the fleet doesn't list nor the only one widens it
/// to every workspace. Saved and restored again, the choice is kept; a blank
/// id, like null, is every workspace.
#[test]
fn a_legacy_workspace_is_chosen_at_once_and_kept_across_an_early_save() {
    let pages = views_with(serde_json::json!({
        "rail_list": {"sort": "name", "choices": [{"project": "p-views"}]}
    }));
    for (scope, list) in [
        (r#""only""#, one_workspace("only")),
        (r#""""#, RailList::default()),
        ("null", RailList::default()),
    ] {
        let record = restored(&format!(r#"{{"page": "Focus", "scope": {scope}}}"#), &pages);
        assert_eq!(record.rail_list, Some(list.clone()), "scope {scope}");
        // Saved before any identity list, then read and restored again.
        let text = serde_json::to_string(&record).unwrap();
        assert!(!text.contains("scope"), "{text}");
        assert_eq!(restored(&text, &pages).rail_list, Some(list), "{text}");
    }
    assert_eq!(
        restored(r#"{"page": "Focus"}"#, &pages).rail_list,
        Some(views_list()),
        "a record with neither key takes the views file's list"
    );
}

/// `rail_list` wins over `scope` when a record holds both. One this build
/// can't read, whole or in part, counts as absent: the record still loads
/// with everything else it saved, and takes its `scope`, or else the views
/// file's list whole, never a sort from one and choices from the other.
#[test]
fn rail_list_wins_over_scope_and_an_unreadable_one_counts_as_absent() {
    let pages = views_with(serde_json::json!({
        "rail_list": {"sort": "name", "choices": [{"project": "p-views"}]}
    }));
    let both = restored(
        r#"{"page": "Focus", "scope": "w-old",
            "rail_list": {"sort": "project", "choices": [{"no_workspace": true}]}}"#,
        &pages,
    );
    assert_eq!(
        both.rail_list,
        Some(RailList {
            sort: Sort::Project,
            choices: vec![Choice::NoWorkspace]
        })
    );
    let bad_with_scope = restored(
        r#"{"page": "Focus", "scope": "w-old", "rail_list": {"sort": "status", "choices": []}}"#,
        &pages,
    );
    assert_eq!(bad_with_scope.rail_list, Some(one_workspace("w-old")));
    for bad in [
        r#"{"sort": "status", "choices": []}"#,
        r#"{"sort": "name"}"#,
        r#"{"choices": [{"workspace": "w"}]}"#,
        r#"{"sort": "asks", "choices": [{"workspace": ""}]}"#,
        r#"{"sort": "asks", "choices": [{"no_project": ""}]}"#,
        r#"{"sort": "asks", "choices": [{"no_workspace": false}]}"#,
        r#"{"sort": "asks", "choices": [{"bucket": "w"}]}"#,
        r#"{"sort": "asks", "choices": [{"workspace": "w", "project": "p"}]}"#,
        r#"{"sort": "asks", "choices": {"workspace": "w"}}"#,
        "5",
        "null",
    ] {
        let text = format!(
            r#"{{"windows": [
                {{"page": "Focus", "rail_open": true, "focus": "kept",
                  "choices": {{"Focus": {{"picks": {{"1": "A"}}}}}}, "rail_list": {bad}}},
                {{"page": "Fleet", "rail_list": {{"sort": "project", "choices": []}}}}
            ]}}"#
        );
        let file: WindowRecords = serde_json::from_str(&text).unwrap();
        let [first, second] = <[WindowRecord; 2]>::try_from(file.windows).unwrap();
        assert_eq!(first.rail_list, None, "{bad}");
        assert_eq!(first.focus.as_deref(), Some("kept"), "{bad}");
        assert_eq!(first.rail_open, Some(true), "{bad}");
        assert_eq!(first.choices.get("Focus").unwrap().picks[&1], "A", "{bad}");
        assert_eq!(
            first.restore(&pages, &Fleet::default()).rail_list,
            Some(views_list()),
            "{bad}"
        );
        assert_eq!(
            second.rail_list,
            Some(RailList {
                sort: Sort::Project,
                choices: Vec::new()
            }),
            "the other record is read as saved: {bad}"
        );
    }
}

/// The views file: `rail_list` wins over an earlier build's `scope`, which
/// stands for one workspace or, blank or absent, every workspace. An
/// unreadable `rail_list` counts as absent and leaves the pages as saved.
/// Kept again, the file holds `rail_list` and no `scope`.
#[test]
fn the_views_file_reads_rail_list_before_scope_and_writes_rail_list_alone() {
    let views = |extra| views_with(extra).rail_list();
    assert_eq!(views(serde_json::json!({})), RailList::default());
    assert_eq!(views(serde_json::json!({"scope": ""})), RailList::default());
    assert_eq!(
        views(serde_json::json!({"scope": "w-one"})),
        one_workspace("w-one")
    );
    // Written back before the app keeps a list of its own, as a file with a
    // retired pane is, an earlier build's workspace stays chosen.
    let legacy = views_with(serde_json::json!({"scope": "w-one"}))
        .to_text()
        .unwrap();
    assert!(!legacy.contains("\"scope\""), "{legacy}");
    assert_eq!(
        Pages::from_text(&legacy).unwrap().rail_list(),
        one_workspace("w-one")
    );
    assert_eq!(
        views(serde_json::json!({
            "scope": "w-one",
            "rail_list": {"sort": "name", "choices": [{"project": "p-views"}]}
        })),
        views_list()
    );
    let bad = views_with(serde_json::json!({
        "scope": "w-one",
        "rail_list": {"sort": "name", "choices": [{"project": ""}]},
        "rail_open": true
    }));
    assert_eq!(bad.rail_list(), one_workspace("w-one"));
    assert!(bad.rail_open);
    assert_eq!(bad.views(), Pages::initial(None).views(), "the pages load");

    let mut kept = bad;
    kept.set_rail_list(views_list());
    let text = kept.to_text().unwrap();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert!(json.get("scope").is_none(), "{text}");
    assert_eq!(
        json["rail_list"],
        serde_json::json!({"sort": "name", "choices": [{"project": "p-views"}]})
    );
    assert_eq!(Pages::from_text(&text).unwrap().rail_list(), views_list());
}

/// A record's Settings page and routing tab are written as stable words of
/// their own, left out when absent, and read back whole.
#[test]
fn settings_page_and_tab_round_trip_and_are_omitted_when_absent() {
    let routing = crate::wire::Op::RoutingSettingsPage.module();
    let plain = WindowRecord {
        settings_page: Some(Page::Updates),
        ..record("Settings")
    };
    let routed = WindowRecord {
        settings_page: Some(Page::Module(routing.into())),
        settings_tab: Some(crate::panes::settings::navigation::Tab::Models),
        ..record("Settings")
    };
    let bare = record("Settings");
    let saved = WindowRecords {
        windows: vec![plain.clone(), routed.clone(), bare],
    };
    let json = serde_json::to_value(&saved).unwrap();
    assert_eq!(json["windows"][0]["settings_page"], "updates");
    assert!(json["windows"][0].get("settings_tab").is_none());
    assert_eq!(
        json["windows"][1]["settings_page"],
        serde_json::json!(format!("module:{routing}"))
    );
    assert_eq!(json["windows"][1]["settings_tab"], "models");
    assert!(json["windows"][2].get("settings_page").is_none());
    assert!(json["windows"][2].get("settings_tab").is_none());
    assert_eq!(
        serde_json::from_value::<WindowRecords>(json).unwrap(),
        saved
    );
}

/// Older files without the new keys, and files holding a page or tab this
/// build doesn't know (or another place's page), read as absent for that
/// field and load everything else they saved.
#[test]
fn unknown_or_missing_settings_pages_still_load_the_rest_of_the_record() {
    let pages = Pages::initial(None);
    let routing = crate::wire::Op::RoutingSettingsPage.module();

    let old: WindowRecord =
        serde_json::from_str(r#"{"page": "Settings", "focus": "kept", "rail_open": true}"#)
            .unwrap();
    assert_eq!(old.settings_page, None);
    assert_eq!(old.settings_tab, None);
    let restored = old.restore(&pages, &Fleet::default());
    assert_eq!(restored.page, "Settings");
    assert_eq!(restored.focus.as_deref(), Some("kept"));
    assert_eq!(restored.rail_open, Some(true));

    let text = r#"{"windows": [
            {"page": "Settings", "focus": "kept-a", "settings_page": "telepathy"},
            {"page": "Settings", "focus": "kept-b", "settings_page": "module:"},
            {"page": "Settings", "focus": "kept-c", "settings_page": 5},
            {"page": "Settings", "focus": "kept-d", "settings_page": {"debug": "Updates"}},
            {"page": "Settings", "focus": "kept-e", "settings_page": "updates", "settings_tab": "sideways"},
            {"page": "Settings", "focus": "kept-f", "settings_page": "updates", "settings_tab": "models"},
            {"page": "Settings", "focus": "kept-g", "settings_page": "spending"},
            {"page": "Focus", "focus": "kept-h", "settings_page": "updates", "settings_tab": "plans"}
        ]}"#;
    let file: WindowRecords = serde_json::from_str(text).unwrap();
    assert_eq!(file.windows.len(), 8, "every record loaded");
    for (i, focus) in ["a", "b", "c", "d"].into_iter().enumerate() {
        let expected = format!("kept-{focus}");
        let r = &file.windows[i];
        assert_eq!(r.settings_page, None);
        assert_eq!(r.focus.as_deref(), Some(expected.as_str()));
        let r = r.clone().restore(&pages, &Fleet::default());
        assert_eq!(r.focus.as_deref(), Some(expected.as_str()));
    }
    let tab_unknown = &file.windows[4];
    assert_eq!(tab_unknown.settings_page, Some(Page::Updates));
    assert_eq!(tab_unknown.settings_tab, None);
    let non_routing_tab = file.windows[5].clone().restore(&pages, &Fleet::default());
    assert_eq!(non_routing_tab.settings_page, Some(Page::Updates));
    assert_eq!(non_routing_tab.settings_tab, None);
    let spending = file.windows[6].clone().restore(&pages, &Fleet::default());
    assert_eq!(
        spending.settings_page, None,
        "Spending is a link, not a page"
    );
    let elsewhere = file.windows[7].clone().restore(&pages, &Fleet::default());
    assert_eq!(elsewhere.settings_page, None);
    assert_eq!(elsewhere.settings_tab, None);
    assert_eq!(elsewhere.focus.as_deref(), Some("kept-h"));

    // Routing's own page keeps a tab, and restores without one too.
    let routed = WindowRecord {
        page: "Settings".into(),
        settings_page: Some(Page::Module(routing.into())),
        settings_tab: Some(crate::panes::settings::navigation::Tab::Plans),
        ..WindowRecord::default()
    }
    .restore(&pages, &Fleet::default());
    assert_eq!(
        routed.settings_tab,
        Some(crate::panes::settings::navigation::Tab::Plans)
    );
    let no_tab = WindowRecord {
        settings_tab: None,
        ..routed.clone()
    }
    .restore(&pages, &Fleet::default());
    assert_eq!(no_tab.settings_tab, None);
}

/// A file this build writes with the new members still reads in an earlier
/// build's record struct, which knows only the older members and ignores
/// keys it doesn't have (`WindowRecord` denies no unknown fields).
#[test]
fn an_earlier_build_reads_a_file_with_settings_page_members() {
    #[derive(serde::Deserialize)]
    struct EarlierWindow {
        page: String,
        focus: Option<String>,
        rail_open: Option<bool>,
    }
    #[derive(serde::Deserialize)]
    struct EarlierRecords {
        windows: Vec<EarlierWindow>,
    }

    let routing = crate::wire::Op::RoutingSettingsPage.module();
    let saved = WindowRecords {
        windows: vec![WindowRecord {
            page: "Settings".into(),
            focus: Some("f-1".into()),
            rail_open: Some(true),
            settings_page: Some(Page::Module(routing.into())),
            settings_tab: Some(crate::panes::settings::navigation::Tab::Advanced),
            ..WindowRecord::default()
        }],
    };
    let text = serde_json::to_string_pretty(&saved).unwrap();
    let earlier: EarlierRecords = serde_json::from_str(&text).unwrap();
    assert_eq!(earlier.windows.len(), 1);
    assert_eq!(earlier.windows[0].page, "Settings");
    assert_eq!(earlier.windows[0].focus.as_deref(), Some("f-1"));
    assert_eq!(earlier.windows[0].rail_open, Some(true));
    assert_eq!(serde_json::from_str::<WindowRecords>(&text).unwrap(), saved);
}
