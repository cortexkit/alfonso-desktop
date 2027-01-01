//! Settings' frame: the bar over every page, the list of pages and its fold
//! in a narrow pane, the title held over the rows, the scope picker, the
//! mark that says file changes apply immediately, and the reading place a
//! depth switch keeps.

use alfonso_core::panes::settings::depth::Depth;
use alfonso_core::wire::settings::{Schema, Show};
use serde_json::{Value, json};

use super::edits::{enter, focus, wait_for};
use super::*;
use crate::source::settings_reads::take_registry;
use crate::ui::scale::SETTINGS_BAR_HEIGHT;

const MODULE: &str = sample::READER;

fn schema(properties: Value) -> Schema {
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": MODULE, "schema_digest": "frame",
            "schema": {"type": "object", "properties": properties}
        }))
        .unwrap(),
    )
    .unwrap()
}

/// The sample reader's page at Everywhere, in a window `size` big, with
/// `properties` for its settings at their defaults.
fn page_at(size: (f32, f32), properties: Value) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, _| {
        s.settings_reads.calls = Some(Vec::new());
        s.settings_reads.now = Some(Instant::now());
    });
    let schema = schema(properties);
    let install = move |s: &mut App| sample::install(s, sample::with_defaults(schema.clone()));
    rt.update(|s, _| {
        linked(s);
        sample::setup(s, Page::Module(MODULE.into()));
        install(s);
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 4);
    rt.update(|s, _| install(s));
    settle(&mut rt, 4);
    rt
}

fn wide(properties: Value) -> Runtime<App> {
    page_at((1728., 1080.), properties)
}

fn pane(rt: &Runtime<App>) -> u64 {
    pane_id(&rt.state)
}

fn label_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .and_then(|e| e.label)
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(words)))
}

/// Says whether Subconscious's modules reply has the installation stamped.
fn stamp(rt: &mut Runtime<App>, stamped: bool) {
    rt.update(|s, _| {
        if let Some(Ok(modules)) = &mut s.data.settings.modules {
            modules.stamped = stamped;
        }
    });
    settle(rt, 3);
}

/// The labels of the options in the open picker's list, top first.
fn options(rt: &Runtime<App>) -> Vec<String> {
    let Some(panel) = rect_of(rt, crate::ui::picker::PANEL) else {
        return Vec::new();
    };
    let inside = |rect: [f32; 4]| {
        rect[0] >= panel[0] - 0.5
            && rect[0] + rect[2] <= panel[0] + panel[2] + 0.5
            && rect[1] >= panel[1] - 0.5
            && rect[1] + rect[3] <= panel[1] + panel[3] + 0.5
    };
    let mut found: Vec<(f32, String)> = rt
        .elements()
        .into_iter()
        .filter(|e| e.role == "option" && !e.exiting && inside(e.rect))
        .filter_map(|e| Some((e.rect[1], e.label?)))
        .collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().map(|(_, label)| label).collect()
}

/// Nine workspaces in the registry's order, the last with no project, and
/// fifty projects: six in each of the first eight, every workspace with
/// one called "Billing", and two no listed workspace holds.
fn registry() -> Value {
    let names = [
        "Studio", "Research", "Archive", "Website", "Notebook", "Design", "Ops", "Labs", "Empty",
    ];
    let workspaces: Vec<Value> = names
        .iter()
        .enumerate()
        .map(|(w, name)| json!({"workspaceId": format!("w{w}"), "name": name}))
        .collect();
    let mut projects = Vec::new();
    for (w, workspace) in names.iter().enumerate().take(8) {
        for p in 0..6 {
            let name = if p == 0 {
                "Billing".to_owned()
            } else {
                format!("{workspace} {p}")
            };
            projects.push(json!({
                "projectId": format!("p{w}-{p}"), "workspaceId": format!("w{w}"), "name": name
            }));
        }
    }
    projects.push(json!({"projectId": "loose-a", "name": "Loose"}));
    projects.push(json!({"projectId": "loose-b", "workspaceId": "gone", "name": "Billing"}));
    json!({"workspaces": workspaces, "projects": projects})
}

fn read_registry(rt: &mut Runtime<App>, listing: Value) {
    rt.update(|s, _| {
        take_registry(
            &mut s.data,
            Some(serde_json::from_value(listing).expect("a registry listing")),
        )
    });
    settle(rt, 3);
}

/// The bar holds the search box, the depth switch and, while the install
/// is confirmed unstamped, the lock, in that order, one bar high. In a pane
/// too narrow for one line the bar wraps: nothing on it is cut off.
#[test]
fn settings_bar_keeps_its_order_and_height_and_wraps_rather_than_cuts() {
    let mut rt = wide(json!({"limit": {"type":"integer"}}));
    stamp(&mut rt, false);
    let pane = pane(&rt);
    let bar = rect_of(&rt, &format!("settings-bar-{pane}")).expect("the bar");
    assert!((bar[3] - SETTINGS_BAR_HEIGHT).abs() < 0.5, "{bar:?}");
    let search = rect_of(&rt, &search_key(pane)).expect("the search box");
    let simple = rect_of(&rt, &toolbar::depth_key(pane, Depth::Simple)).unwrap();
    let expert = rect_of(&rt, &toolbar::depth_key(pane, Depth::Expert)).unwrap();
    let lock = rect_of(&rt, &protection::key(pane)).expect("the lock");
    assert!(search[0] < simple[0] && simple[0] < expert[0] && expert[0] < lock[0]);
    for rect in [search, simple, expert, lock] {
        assert!(rect[1] >= bar[1] && rect[1] + rect[3] <= bar[1] + bar[3]);
    }
    assert!(
        rect_of(&rt, &toolbar::pages_key(pane)).is_none(),
        "a wide pane shows the list, not its button"
    );
    assert!(rect_of(&rt, &nav_key(pane, &Page::Appearance)).is_some());
    // The title and the scope stay over the rows, outside what scrolls.
    let head = rect_of(&rt, &format!("settings-head-{pane}")).expect("the title");
    let rows = rect_of(&rt, &scroll(pane, "page")).unwrap();
    assert!(head[1] + head[3] <= rows[1] + 0.5 && head[1] >= bar[1] + bar[3] - 0.5);

    let mut rt = page_at((640., 700.), json!({"limit": {"type":"integer"}}));
    stamp(&mut rt, false);
    let pane = pane_id(&rt.state);
    let bar = rect_of(&rt, &format!("settings-bar-{pane}")).expect("the bar");
    let button = rect_of(&rt, &toolbar::pages_key(pane)).expect("the Settings button");
    let search = rect_of(&rt, &search_key(pane)).unwrap();
    let expert = rect_of(&rt, &toolbar::depth_key(pane, Depth::Expert)).unwrap();
    let lock = rect_of(&rt, &protection::key(pane)).unwrap();
    assert!(rect_of(&rt, &nav_key(pane, &Page::Appearance)).is_none());
    assert!(bar[3] > SETTINGS_BAR_HEIGHT, "the bar wrapped: {bar:?}");
    assert!(expert[1] > search[1], "the switch went to the next line");
    for rect in [button, search, expert, lock] {
        assert!(
            rect[0] >= bar[0] && rect[0] + rect[2] <= bar[0] + bar[2] + 0.5,
            "nothing is cut off: {rect:?} in {bar:?}"
        );
    }
}

/// ⌘F on macOS, Ctrl+F elsewhere, puts the keyboard in the search box
/// while Settings has it; with Shift it is not the shortcut.
#[test]
fn settings_find_shortcut_reaches_the_search_box() {
    let mut rt = wide(json!({"limit": {"type":"integer"}}));
    let pane = pane(&rt);
    let command = Mods {
        cmd: true,
        ..Mods::default()
    };
    focus(&mut rt, &crate::holder::pane_key(pane));
    press(
        &mut rt,
        Key::Command('f'),
        Mods {
            shift: true,
            ..command
        },
    );
    assert!(!focused(&rt, &search_key(pane)));
    press(&mut rt, Key::Command('f'), command);
    assert!(focused(&rt, &search_key(pane)));
    assert_eq!(
        label_of(&rt, &search_key(pane)).as_deref(),
        Some(words::SEARCH_ALL)
    );
    // From a setting's own box too: typing there is still Settings.
    let field = super::edits::value(&rt, "/limit");
    focus(&mut rt, &field);
    press(&mut rt, Key::Command('f'), command);
    assert!(focused(&rt, &search_key(pane)));
}

#[test]
fn commands_take_the_keyboard_from_settings_pages_and_project_scope_lists() {
    let mut rt = page_at((640., 700.), json!({"limit": {"type":"integer"}}));
    let pane = pane_id(&rt.state);
    let page = rt.state.windows.first().panes.settings.page.clone();
    let command = Mods {
        cmd: true,
        ..Mods::default()
    };
    for button in [toolbar::pages_key(pane), scope_picker::key(pane)] {
        enter(&mut rt, &button);
        assert!(rect_of(&rt, crate::ui::picker::PANEL).is_some(), "{button}");
        assert!(focused(&rt, crate::ui::picker::FIELD));

        press(&mut rt, Key::Command('k'), command);
        assert!(rect_of(&rt, crate::ui::picker::PANEL).is_none());
        assert!(focused(&rt, "command-query"));
        press(
            &mut rt,
            Key::Text("zz-no-such-command".into()),
            Mods::default(),
        );
        assert!(shows(&rt, "No results found."));
        press(&mut rt, Key::Escape, Mods::default());
        press(&mut rt, Key::Escape, Mods::default());
        assert!(rt.state.windows.first().dialog.is_none());
        assert!(rect_of(&rt, crate::ui::picker::PANEL).is_none());
        assert_eq!(rt.state.windows.first().panes.settings.page, page);
    }
}

/// The open lock shows only while Subconscious confirms the install has no
/// release stamp. If that changes while the explanation is open, it must
/// stop saying file changes apply immediately. Done returns focus to the lock.
#[test]
fn settings_lock_shows_only_for_a_confirmed_unstamped_install() {
    let mut rt = wide(json!({"limit": {"type":"integer"}}));
    let pane = pane(&rt);
    let lock = protection::key(pane);
    stamp(&mut rt, true);
    assert!(rect_of(&rt, &lock).is_none(), "stamped: no lock");
    rt.update(|s, _| s.data.settings.modules = None);
    settle(&mut rt, 3);
    assert!(rect_of(&rt, &lock).is_none(), "not read: no lock");
    rt.update(|s, _| s.data.settings.modules = Some(Ok(sample::roster())));
    stamp(&mut rt, false);
    wait_for(&mut rt, |rt| rect_of(rt, &lock).is_some());
    assert_eq!(
        label_of(&rt, &lock).as_deref(),
        Some(words::FILE_CHANGES_APPLY)
    );
    // The page itself no longer repeats it under every title.
    assert!(!shows(&rt, "protected"));
    enter(&mut rt, &lock);
    wait_for(&mut rt, |rt| shows(rt, words::FILE_CHANGES_ABOUT));
    assert!(matches!(
        rt.state.windows.first().dialog.as_ref(),
        Some(crate::dialog::Dialog::SettingsProtection(key)) if *key == lock
    ));
    assert!(shows(&rt, words::FILE_CHANGES_TITLE) && shows(&rt, words::FILE_CHANGES_REVIEW));
    assert!(!shows(&rt, "sealed") && !shows(&rt, "can\u{2019}t turn on"));
    // A reply that no longer confirms it: the open explanation stops
    // saying so, rather than keep the old state as if it were current.
    stamp(&mut rt, true);
    wait_for(&mut rt, |rt| shows(rt, words::FILE_CHANGES_UNKNOWN));
    assert!(!shows(&rt, words::FILE_CHANGES_ABOUT));
    stamp(&mut rt, false);
    enter(&mut rt, protection::DONE);
    wait_for(&mut rt, |rt| rt.state.windows.first().dialog.is_none());
    settle(&mut rt, 3);
    assert!(focused(&rt, &lock), "the keyboard goes back to the lock");
}

/// Under the fold the list is one Settings button: it opens the searchable
/// list of pages, Escape closes it with the keyboard back on the button,
/// and typing then Return opens the page found.
#[test]
fn settings_folded_list_opens_as_a_searchable_picker_and_gives_the_keyboard_back() {
    let mut rt = page_at((1000., 700.), json!({"limit": {"type":"integer"}}));
    let pane = pane(&rt);
    let button = toolbar::pages_key(pane);
    assert!(rect_of(&rt, &nav_key(pane, &Page::Appearance)).is_none());
    enter(&mut rt, &button);
    wait_for(&mut rt, |rt| focused(rt, crate::ui::picker::FIELD));
    assert!(
        options(&rt)
            .iter()
            .any(|label| label == rules::APPEARANCE_TITLE)
    );
    push(&mut rt, Key::Escape);
    wait_for(&mut rt, |rt| focused(rt, &button));
    assert_eq!(
        rt.state.windows.first().panes.settings.page,
        Page::Module(MODULE.into())
    );
    enter(&mut rt, &button);
    wait_for(&mut rt, |rt| focused(rt, crate::ui::picker::FIELD));
    for c in "appear".chars() {
        push(&mut rt, Key::Text(c.to_string()));
    }
    push(&mut rt, Key::Enter);
    assert_eq!(
        rt.state.windows.first().panes.settings.page,
        Page::Appearance
    );
    wait_for(&mut rt, |rt| shows(rt, rules::APPEARANCE_TITLE));
}

/// Nine workspaces and fifty projects: Everywhere first, then each
/// workspace with its projects under it, each project spoken with its
/// workspace so equal names never sound alike, and a workspace with no
/// project shown with why it can't be picked. A newer registry read
/// replaces the choices without losing what was typed, and the pick is the
/// project its row names, wherever the new list put it.
#[test]
fn settings_scope_picker_groups_nine_workspaces_and_fifty_projects() {
    let mut rt = wide(json!({"limit": {"type":"integer"}}));
    read_registry(&mut rt, registry());
    let trigger = super::edits::level_control(&rt);
    enter(&mut rt, &trigger);
    wait_for(&mut rt, |rt| focused(rt, crate::ui::picker::FIELD));
    let shown = options(&rt);
    assert_eq!(shown[0], "Everywhere");
    assert_eq!(shown[1], "Workspace: Archive");
    assert_eq!(shown[2], "Project: Archive / Archive 1");
    // The workspace with no project is last among the workspaces; reach
    // it by its name.
    for c in "Empty".chars() {
        push(&mut rt, Key::Text(c.to_string()));
    }
    wait_for(&mut rt, |rt| {
        options(rt).first().map(String::as_str) == Some("Workspace: Empty")
    });
    assert!(shows(&rt, &words::workspace_without_project("Empty")));
    for _ in 0.."Empty".len() {
        push(&mut rt, Key::Backspace);
    }
    for c in "Billing".chars() {
        push(&mut rt, Key::Text(c.to_string()));
    }
    wait_for(&mut rt, |rt| {
        let shown = options(rt);
        !shown.is_empty() && shown.iter().all(|label| label.contains("Billing"))
    });
    let shown = options(&rt);
    let distinct: std::collections::BTreeSet<&String> = shown.iter().collect();
    assert_eq!(distinct.len(), shown.len(), "no two read alike: {shown:?}");
    assert!(
        shown
            .iter()
            .any(|label| label == "Project: Studio / Billing")
    );
    assert!(
        shown
            .iter()
            .any(|label| label == "Project: Research / Billing")
    );
    // A newer read adds a workspace whose name sorts first, with its own
    // Billing: the typing stays and the list is the new one.
    let mut newer = registry();
    newer["workspaces"]
        .as_array_mut()
        .unwrap()
        .push(json!({"workspaceId": "aa", "name": "Aardvark"}));
    newer["projects"]
        .as_array_mut()
        .unwrap()
        .push(json!({"projectId": "aa-1", "workspaceId": "aa", "name": "Billing"}));
    read_registry(&mut rt, newer);
    wait_for(&mut rt, |rt| {
        options(rt)
            .iter()
            .any(|label| label == "Project: Aardvark / Billing")
    });
    assert!(options(&rt).iter().all(|label| label.contains("Billing")));
    assert!(shows(&rt, "Billing"), "the typed words stay");
    let first = options(&rt)[0].clone();
    push(&mut rt, Key::Enter);
    let level = rt.state.windows.first().panes.settings.level.clone();
    let Level::Project(id) = &level else {
        panic!("a project is picked, not {level:?}");
    };
    let (listing, _) = Driver::level_registry(&rt.state.data);
    let choices = rules::scope::choices(listing, false);
    assert_eq!(
        rules::scope::spoken(&choices, &level, None),
        first,
        "{id} is the project the first row named"
    );
    wait_for(&mut rt, |rt| {
        label_of(rt, &trigger).is_some_and(|label| label == first)
    });
}

#[test]
fn the_picker_opens_on_this_windows_project_even_at_the_end_of_a_long_list() {
    let mut rt = wide(json!({"limit":{"type":"integer"}}));
    read_registry(&mut rt, registry());
    let last = Level::Project("loose-a".into());
    let other = Level::Project("p2-1".into());
    rt.update(|s, tx| {
        s.open_test_window("b");
        select_level(s, pane_id(s), last.clone(), tx);
    });
    rt.set_window_key(Some("b"));
    rt.update(|s, tx| {
        let pane = settings_pane(s, Some("b")).unwrap();
        go(s, pane, Page::Module(MODULE.into()), tx);
        select_level(s, pane, other.clone(), tx);
    });
    rt.set_window_key(None);
    settle(&mut rt, 3);
    let trigger = super::edits::level_control(&rt);
    enter(&mut rt, &trigger);
    wait_for(&mut rt, |rt| focused(rt, crate::ui::picker::FIELD));
    wait_for(&mut rt, |rt| {
        options(rt).iter().any(|name| name == "Project: Loose")
    });
    push(&mut rt, Key::Enter);
    assert_eq!(views(&rt.state, crate::state::FIRST).level, last);
    assert_eq!(views(&rt.state, Some("b")).level, other);
}

/// A suffix is sometimes the only visible difference between two projects.
/// Both names must have room for it, even in the folded list layout.
#[test]
fn scope_names_wrap_instead_of_hiding_their_last_word() {
    let mut rt = page_at((980., 640.), json!({"limit":{"type":"integer"}}));
    let prefix = "One shared name long enough to reach the very edge of the scope picker";
    let names = [format!("{prefix} East"), format!("{prefix} West")];
    read_registry(
        &mut rt,
        json!({"workspaces": [], "projects": [
            {"projectId":"one", "name":names[0]}, {"projectId":"two", "name":names[1]}
        ]}),
    );
    let trigger = super::edits::level_control(&rt);
    enter(&mut rt, &trigger);
    wait_for(&mut rt, |rt| focused(rt, crate::ui::picker::FIELD));
    let panel = rect_of(&rt, crate::ui::picker::PANEL).unwrap();
    let elements = rt.elements();
    let mut last_bottom = panel[1];
    for name in names {
        let line = elements
            .iter()
            .find(|e| !e.exiting && e.text.as_deref() == Some(name.as_str()))
            .expect("the full name");
        let [x, y, w, h] = line.rect;
        assert!(h > 30. && y >= last_bottom, "{name}: {:?}", line.rect);
        assert!(x >= panel[0] && x + w <= panel[0] + panel[2] + 1.);
        last_bottom = y + h;
    }
    assert!(last_bottom <= panel[1] + panel[3]);
}

/// Two projects have the same name. The arrow chooses the second one.
/// A refresh must not redirect Return to a different project, even when
/// the same name now occupies exactly the same place in the list.
#[test]
fn scope_refresh_keeps_the_highlighted_project_or_waits_for_a_new_pick() {
    let listing = |projects: Value| {
        json!({
            "workspaces": [{"workspaceId":"studio", "name":"Studio"}],
            "projects": projects.as_array().unwrap().iter().map(|id| json!({
                "workspaceId":"studio", "projectId": id, "name":"Billing"
            })).collect::<Vec<_>>()
        })
    };
    for keep in [true, false] {
        let mut rt = wide(json!({"limit":{"type":"integer"}}));
        read_registry(&mut rt, listing(json!(["one", "two"])));
        let trigger = super::edits::level_control(&rt);
        enter(&mut rt, &trigger);
        wait_for(&mut rt, |rt| focused(rt, crate::ui::picker::FIELD));
        for c in "Billing".chars() {
            push(&mut rt, Key::Text(c.to_string()));
        }
        wait_for(&mut rt, |rt| options(rt).len() == 2);
        push(&mut rt, Key::Down);
        let ids = if keep {
            json!(["new", "one", "two"])
        } else {
            json!(["new", "one", "other"])
        };
        read_registry(&mut rt, listing(ids));
        wait_for(&mut rt, |rt| options(rt).len() == 3);
        push(&mut rt, Key::Enter);
        if keep {
            assert_eq!(
                rt.state.windows.first().panes.settings.level,
                Level::Project("two".into())
            );
        } else {
            assert_eq!(rt.state.windows.first().panes.settings.level, Level::User);
            assert!(focused(&rt, crate::ui::picker::FIELD));
            push(&mut rt, Key::Down);
            push(&mut rt, Key::Enter);
            assert_eq!(
                rt.state.windows.first().panes.settings.level,
                Level::Project("new".into())
            );
        }
    }
}

/// On a project's page a setting only Everywhere can change has no row and
/// no repeated "change it under Everywhere": one line links to Everywhere,
/// and following it is a step Back undoes.
#[test]
fn settings_a_project_page_links_once_to_everywhere_for_global_only_settings() {
    let properties = json!({
        "global_one": {"type":"integer", "title":"Global one", "x-ck-layers":["user"]},
        "global_two": {"type":"integer", "title":"Global two", "x-ck-layers":["user"]},
        "local": {"type":"integer", "title":"Local knob"}
    });
    let mut rt = wide(properties.clone());
    let pane = pane(&rt);
    let link = crate::panes::settings::pages::everywhere_key(pane);
    wait_for(&mut rt, |rt| {
        shows(rt, "Global one") && shows(rt, "Local knob")
    });
    assert!(rect_of(&rt, &link).is_none(), "Everywhere shows them all");
    let project = DraftKey::new(MODULE, Level::Project("P".into()));
    rt.update(|s, _| {
        take_registry(
            &mut s.data,
            Some(
                serde_json::from_value(json!({
                    "workspaces": [{"workspaceId":"W", "name":"Atlas"}],
                    "projects": [{"projectId":"P", "workspaceId":"W", "name":"Reader"}]
                }))
                .unwrap(),
            ),
        );
        let (_, mut shown) = sample::with_defaults(schema(properties.clone()));
        shown.project_id = Some("P".into());
        let mut above: Show = shown.clone();
        above.through = Some("workspace".into());
        Driver::sample_shows(&mut s.data, &project, shown, above);
    });
    rt.update(|s, tx| select_level(s, pane_id(s), Level::Project("P".into()), tx));
    wait_for(&mut rt, |rt| {
        shows(rt, "Local knob") && rect_of(rt, &link).is_some()
    });
    assert!(!shows(&rt, "Global one") && !shows(&rt, "Global two"));
    assert!(!shows(&rt, words::ONLY_EVERYWHERE));
    assert!(shows(&rt, words::ONLY_UNDER_EVERYWHERE));
    assert_eq!(
        label_of(&rt, &link).as_deref(),
        Some(words::VIEW_EVERYWHERE)
    );
    assert_eq!(
        label_of(&rt, &super::edits::level_control(&rt)).as_deref(),
        Some("Project: Atlas / Reader")
    );
    enter(&mut rt, &link);
    assert_eq!(rt.state.windows.first().panes.settings.level, Level::User);
    wait_for(&mut rt, |rt| shows(rt, "Global one"));
    rt.update(|s, tx| s.go(false, tx));
    settle(&mut rt, 4);
    assert_eq!(
        rt.state.windows.first().panes.settings.level,
        Level::Project("P".into())
    );
}

/// Twenty groups, each with a plain setting and an expert one.
fn groups() -> Value {
    let mut properties = serde_json::Map::new();
    for g in 0..20 {
        properties.insert(
            format!("g{g:02}"),
            json!({"type":"object", "title": format!("Group {g:02}"), "properties": {
                "plain": {"type":"integer", "title": format!("Plain {g:02}"), "x-ck-level":"simple"},
                "deep": {"type":"integer", "title": format!("Deep {g:02}"), "x-ck-level":"expert"}
            }}),
        );
    }
    Value::Object(properties)
}

/// Puts the row of the setting at `path` at the top of the page's rows,
/// and gives where it stands on screen.
fn row_to_top(rt: &mut Runtime<App>, path: &str) -> f32 {
    let pane = pane_id(&rt.state);
    let at = crate::panes::settings::pages::pick_rows(&rt.state, crate::state::FIRST)
        .iter()
        .position(|row| row.path() == path)
        .expect("the row is on the page");
    let key = pick_key(pane, at);
    rt.update(|_, tx| tx.scroll_key_to(key.clone(), 0.));
    settle(rt, 4);
    rect_of(rt, &pick_key(pane, at)).expect("the row is drawn")[1]
}

/// Moving the switch keeps the row the person was reading where it was on
/// the screen; a row the new depth leaves out gives its place to its
/// group's heading.
#[test]
fn settings_a_depth_switch_keeps_the_row_in_sight_or_its_nearest_shown_parent() {
    let mut rt = wide(groups());
    let pane = pane(&rt);
    enter(&mut rt, &toolbar::depth_key(pane, Depth::Expert));
    wait_for(&mut rt, |rt| shows(rt, "Deep 00"));
    let control = fields::control_key(pane, "/g12/plain");
    let y = row_to_top(&mut rt, "/g12/plain");
    let before = rect_of(&rt, &control).unwrap()[1];
    enter(&mut rt, &toolbar::depth_key(pane, Depth::Simple));
    wait_for(&mut rt, |rt| !shows(rt, "Deep 00"));
    let after = rect_of(&rt, &control).expect("the row stays in sight")[1];
    assert!((after - before).abs() <= 1., "{before} became {after}");

    enter(&mut rt, &toolbar::depth_key(pane, Depth::Expert));
    wait_for(&mut rt, |rt| shows(rt, "Deep 12"));
    let deep = row_to_top(&mut rt, "/g07/deep");
    assert!((deep - y).abs() <= 1., "rows go to the same place");
    enter(&mut rt, &toolbar::depth_key(pane, Depth::Simple));
    wait_for(&mut rt, |rt| !shows(rt, "Deep 07"));
    let heading = rect_of(&rt, &fields::row_key(pane, "/g07")).expect("its group's heading")[1];
    assert!((heading - deep).abs() <= 1., "{deep} became {heading}");
}

/// The list counts each page's changes not approved yet, at every level,
/// and labels the page “Appearance & input”.
#[test]
fn settings_list_counts_a_pages_changes_and_names_appearance_and_input() {
    let mut rt = wide(json!({
        "a": {"type":"integer", "title":"Alpha"},
        "b": {"type":"integer", "title":"Bravo"}
    }));
    let pane = pane(&rt);
    assert_eq!(
        label_of(&rt, &nav_key(pane, &Page::Appearance)).as_deref(),
        Some("Appearance & input")
    );
    rt.update(|s, _| {
        let key = DraftKey::new(MODULE, Level::User);
        let mut forms = s.data.settings.draft_forms(&key).unwrap();
        forms.stage("/a", EditAction::Set(json!(1)));
        forms.stage("/b", EditAction::Set(json!(2)));
    });
    settle(&mut rt, 3);
    wait_for(&mut rt, |rt| {
        rt.elements().iter().any(|e| {
            e.role == "status" && e.label.as_deref() == Some(words::not_approved(2).as_str())
        })
    });
}
