//! The top of a module's page and a set value's controls: the level picker
//! at the page's top right, every section a heading on the one page while
//! the list down the left keeps its length, no picker for a module without
//! settings, and one control to clear a value set at the level shown. A
//! group an edit creates without a field it requires says so on the page.

use super::*;

/// How many rows the list down the left holds.
fn nav_rows(rt: &Runtime<App>) -> usize {
    let prefix = format!("settings-nav-{}-", pane_id(&rt.state));
    rt.elements()
        .iter()
        .filter(|e| e.key.as_deref().is_some_and(|key| key.starts_with(&prefix)))
        .count()
}

fn label_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .and_then(|e| e.label)
}

#[test]
fn settings_opens_the_daemon_page_without_a_catalog_entry() {
    let mut rt = window();
    rt.update(|s, _| sample::setup(s, Page::Appearance));
    let pane = pane_id(&rt.state);
    let page = Page::Module(sample::DAEMON.into());
    let tab = nav_key(pane, &page);
    wait_for_settings(&mut rt, |rt| rect_of(rt, &tab).is_some());
    assert_eq!(label_of(&rt, &tab).as_deref(), Some("CortexKit service"));
    let prefix = format!("settings-module-icon-{pane}-daemon-");
    let marks: Vec<_> = rt
        .elements()
        .into_iter()
        .filter_map(|element| {
            element
                .key
                .as_deref()?
                .strip_prefix(&prefix)
                .map(str::to_owned)
        })
        .collect();
    assert_eq!(marks, ["server-cog"]);
    assert_eq!(
        rect_of(&rt, &format!("{prefix}server-cog")).map(|[_, _, w, h]| [w, h]),
        Some([16., 16.])
    );

    let daemon_tab = rect_of(&rt, &tab).unwrap();
    click(&mut rt, daemon_tab);
    let settings = [
        "/confirm_module_control",
        "/confirm_update_undo",
        "/dangerous_from_terminal",
        "/routine_actions",
        "/settings_changes",
    ];
    wait_for_settings(&mut rt, |rt| {
        settings
            .iter()
            .all(|path| rect_of(rt, &fields::row_key(pane, path)).is_some())
    });
    assert_eq!(rt.state.windows.first().panes.settings.page, page);
    assert!(!has(&rt, "Install"));
    assert!(!has(&rt, "x-ck-safety"));
}

/// A module is one page: its title, the level picker at the top right, and
/// each section a heading over its rows, one after another. There is no
/// section picker, and the list down the left never lists sections.
#[test]
fn settings_a_module_is_one_page_with_every_section_and_the_level_at_its_top_right() {
    let mut rt = window();
    rt.update(|s, _| {
        linked(s);
        sample::setup(s, Page::Appearance);
    });
    wait_for_settings(&mut rt, |rt| nav_rows(rt) > 0);
    let pane = pane_id(&rt.state);
    let listed = nav_rows(&rt);
    page(&mut rt, sample::READER);
    let level = format!("settings-level-{pane}");
    let general = fields::row_key(pane, "");
    let group = fields::row_key(pane, "/group");
    wait_for_settings(&mut rt, |rt| {
        rect_of(rt, &general).is_some() && rect_of(rt, &group).is_some()
    });
    assert_eq!(
        nav_rows(&rt),
        listed,
        "a module's sections never join the list"
    );
    let [lx, ly, lw, _] = rect_of(&rt, &level).expect("the level picker");
    let [gx, gy, gw, _] = rect_of(&rt, &general).expect("the first section's heading");
    let [_, second, _, _] = rect_of(&rt, &group).expect("the second section's heading");
    assert!(
        lx + lw >= gx + gw - 2. && ly < gy,
        "the level picker sits at the top right, over the sections"
    );
    assert!(second > gy, "the sections follow one another down the page");
    assert!(
        rt.elements()
            .iter()
            .all(|e| e.key.as_deref() != Some(&format!("settings-groups-{pane}"))),
        "no section picker"
    );

    // Ctrl+Tab and Ctrl+Shift+Tab step through the pages of the list.
    let ctrl = Mods {
        ctrl: true,
        ..Mods::default()
    };
    rt.update(|_, tx| tx.focus(crate::holder::pane_key(pane), true));
    press(&mut rt, Key::Tab, ctrl);
    assert_ne!(
        rt.state.windows.first().panes.settings.page,
        Page::Module(sample::READER.into())
    );
    press(
        &mut rt,
        Key::Tab,
        Mods {
            shift: true,
            ..ctrl
        },
    );
    assert_eq!(
        rt.state.windows.first().panes.settings.page,
        Page::Module(sample::READER.into())
    );
    assert_eq!(nav_rows(&rt), listed);
}

/// Settings that name a section with `x-ck-section` are drawn as one
/// section of the page, under that name and placed by their order among
/// the groups, and the keys step through its rows where the page shows
/// them.
#[test]
fn settings_a_named_section_is_drawn_and_reached_by_keyboard_in_order() {
    let mut rt = sample_form(json!({
        "loose": {"type": "integer", "default": 1},
        "checks": {"type": "object", "title": "Checks", "x-ck-order": 5,
            "properties": {"on": {"type": "boolean", "default": true}}},
        "retries": {"type": "integer", "default": 2, "x-ck-section": "Network",
            "x-ck-order": 2},
        "timeout": {"type": "integer", "default": 3, "x-ck-section": "Network",
            "x-ck-order": 1}
    }));
    let pane = pane_id(&rt.state);
    let general = fields::row_key(pane, "");
    let network = fields::row_key(pane, &format!("{}Network", rules::NAMED_SECTION_KEY));
    let checks = fields::row_key(pane, "/checks");
    let rows = ["/loose", "/timeout", "/retries", "/checks/on"];
    wait_for_settings(&mut rt, |rt| {
        [&general, &network, &checks]
            .into_iter()
            .chain(&rows.map(|path| fields::row_key(pane, path)))
            .all(|key| rect_of(rt, key).is_some())
    });
    assert!(has(&rt, "Network"));
    let row = |path: &str| fields::row_key(pane, path);
    let drawn = [
        general.clone(),
        row("/loose"),
        network.clone(),
        row("/timeout"),
        row("/retries"),
        checks.clone(),
        row("/checks/on"),
    ];
    let tops: Vec<f32> = drawn
        .iter()
        .map(|key| rect_of(&rt, key).unwrap()[1])
        .collect();
    assert!(
        tops.windows(2).all(|pair| pair[0] < pair[1]),
        "General over its row, Network over its two rows, then the group: {tops:?}"
    );

    rt.update(|_, tx| tx.focus(crate::holder::pane_key(pane), true));
    let mut reached = Vec::new();
    for _ in rows {
        push(&mut rt, Key::Down);
        let picked = rt.state.windows.first().panes.settings.picked;
        reached.push(rows.into_iter().find(|path| row_of(&rt, path) == picked));
    }
    assert_eq!(reached, rows.map(Some));
}

#[test]
fn settings_shows_no_level_picker_for_a_module_without_settings() {
    let mut rt = sample_form(json!({"only": {"type": "integer", "default": 1}}));
    let pane = pane_id(&rt.state);
    let level = format!("settings-level-{pane}");
    wait_for_settings(&mut rt, |rt| {
        rect_of(rt, &fields::control_key(pane, "/only")).is_some()
    });
    assert!(rect_of(&rt, &level).is_some());
    page(&mut rt, sample::EMPTY);
    wait_for_settings(&mut rt, |rt| has(rt, rules::MODULE_NO_SETTINGS));
    assert!(
        rect_of(&rt, &level).is_none(),
        "a module without settings has no level to pick"
    );
    assert!(!has(&rt, words::EVERYWHERE));
}

/// A value set here has one arrow, named for the default it puts back. On
/// a setting's own page a key the person added has its bin alone.
#[test]
fn settings_a_set_switch_has_one_arrow_naming_the_default_and_an_added_key_has_a_bin() {
    let mut rt = window();
    rt.update(|s, _| {
        linked(s);
        sample::setup(s, Page::Module(sample::READER.into()));
    });
    let pane = pane_id(&rt.state);
    let arrow = format!("settings-reset-{pane}-/group/enabled");
    wait_for_settings(&mut rt, |rt| rect_of(rt, &arrow).is_some());
    assert!(
        rect_of(&rt, &format!("settings-remove-{pane}-/group/enabled")).is_none(),
        "a set switch has no Remove beside its arrow"
    );
    let spoken = label_of(&rt, &arrow).unwrap();
    assert!(spoken.contains("Use the default: Off"), "{spoken}");
    rt.update(|_, tx| tx.focus(arrow.clone(), true));
    push(&mut rt, Key::Enter);
    let key = DraftKey::new(sample::READER, Level::User);
    assert_eq!(
        rt.state.data.settings.drafts[&key].held()[0].action,
        EditAction::Remove
    );

    // A key of a map is taken out by its own bin, on the map's own page.
    let mut rt = window();
    rt.update(|s, _| {
        linked(s);
        scenes::hints::show(s, scenes::hints::Scene::PerModel);
    });
    let pane = pane_id(&rt.state);
    let remove = format!("settings-remove-{pane}-/output_limits/openai~1gpt-5-5");
    wait_for_settings(&mut rt, |rt| rect_of(rt, &remove).is_some());
    assert!(
        rect_of(
            &rt,
            &format!("settings-reset-{pane}-/output_limits/openai~1gpt-5-5")
        )
        .is_none(),
        "a map key set here has its bin alone"
    );
}

/// A top-level group the saved settings don't hold, which requires a field,
/// is created by an edit of one of its other members. The module's page,
/// where the group's members are edited, says what the group lacks under
/// the group's heading, and Review stays blocked. This checks that the
/// draft's check of such a group is shown under the group's heading, which
/// already reports an issue of its group; it guards that drawing, not a
/// fix to it.
#[test]
fn settings_an_edit_that_creates_a_group_missing_a_field_says_so_and_blocks_review() {
    use super::edits::{type_over, wait_for};
    let mut rt = window();
    rt.update(|s, _| {
        linked(s);
        sample::setup(s, Page::Module(sample::READER.into()));
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
        let schema = decode_schema(
            json!({"module_id": sample::READER, "schema_digest": "test",
            "schema": {"properties": {
                "other": {"type": "integer", "default": 0},
                "box": {"type": "object", "title": "Box", "required": ["name"],
                    "properties": {
                        "name": {"type": "string", "title": "Account name"},
                        "count": {"type": "integer"}
                    }}
            }}})
            .to_string()
            .as_bytes(),
        )
        .unwrap();
        let show = serde_json::from_value(json!({
            "module_id": sample::READER, "base_generation": 1, "stamped": true,
            "effective": {"other": 0}, "sources": {"/other": "default"},
            "layers": [{"layer": "default", "document": {"other": 0}}]
        }))
        .unwrap();
        sample::install(s, (schema, show));
    });
    let pane = pane_id(&rt.state);
    let count = fields::control_key(pane, "/box/count");
    wait_for(&mut rt, |rt| rect_of(rt, &count).is_some());
    type_over(&mut rt, &count, "3");
    let key = DraftKey::new(sample::READER, Level::User);
    wait_for(&mut rt, |rt| {
        rt.state
            .data
            .settings
            .drafts
            .get(&key)
            .is_some_and(|draft| draft.issues().contains_key("/box"))
    });
    let why = rt.state.data.settings.drafts[&key].issues()["/box"]
        .reason
        .clone();
    assert_eq!(why, "Account name is missing.");
    assert_eq!(
        rt.state.windows.first().panes.settings.page,
        Page::Module(sample::READER.into())
    );
    assert!(has(&rt, &why), "{why:?} is drawn on the page");
    assert!(
        rt.elements()
            .iter()
            .any(|el| el.key.as_deref() == Some(review::REVIEW) && !el.focusable),
        "Review is blocked"
    );
}
