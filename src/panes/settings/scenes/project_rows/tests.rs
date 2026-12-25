//! The project-rows pictures drawn as `script/try.sh` draws them, at both
//! of their sizes: each shows Background maintenance in sight with the
//! rows its state is about, in the order the module serves them, under the
//! scope it is drawn for, with the shared controls and source marks, and
//! never the map of every project or a project's id. Drawing reads and
//! sends nothing. The keyboard reaches, changes and leaves the rows, a
//! screen reader hears them, and a review of a change names the personal
//! scope it is saved in.

use alfonso_core::wire::settings::{Edit, EditAction};
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::panes::settings::{fields, pages, pick_key, scroll, settings_pane, views};
use crate::screen_tests::{settle, window_of};

/// The window sizes the pictures come in.
const SIZES: [(f32, f32); 2] = [(1280., 800.), (980., 640.)];
const MAINTENANCE: &str = "Nightly maintenance";
const BRANCHES: &str = "Other live branches";
/// The line over Atlas Web's own rows: the project's own name.
const NOTE: &str = "Saved in your personal settings for Atlas Web.";
/// Background maintenance's own help, which stays over the line.
const HELP: &str = "The dreamer's scheduled background tasks.";
/// What the scope picker says at Atlas Web: its workspace and its name.
const ATLAS_SCOPE: &str = "Studio / Atlas Web";
/// The scope the review, reset and spoken words name these settings by.
const PERSONAL: &str = "your personal settings for Studio / Atlas Web";

/// The scene of `state` drawn in a window `size` large, recording every
/// request the Settings reads would send.
fn drawn(state: &str, size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, _| s.settings_reads.calls = Some(Vec::new()));
    let scene = format!("settings-project-rows-{state}");
    let draw = crate::scene_table::picture_scenes()
        .iter()
        .find(|(named, _)| *named == scene)
        .unwrap_or_else(|| panic!("{scene} is registered"))
        .1;
    rt.update(|s, _| draw(s));
    settle(&mut rt, 8);
    let calls = rt.state.settings_reads.calls.as_deref().unwrap_or_default();
    assert!(calls.is_empty(), "{scene} sent {calls:?}");
    rt
}

fn shown(rt: &Runtime<App>) -> Vec<ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

/// Where the words `text` are drawn, when they are drawn whole and inside
/// a window `size` large.
fn in_sight(all: &[ElementInfo], text: &str, size: (f32, f32)) -> Option<[f32; 4]> {
    all.iter()
        .filter(|e| e.text.as_deref() == Some(text))
        .map(|e| e.rect)
        .find(|[x, y, w, h]| *x >= 0. && *y >= 0. && x + w <= size.0 && y + h <= size.1)
}

#[track_caller]
fn top(all: &[ElementInfo], text: &str, size: (f32, f32)) -> f32 {
    in_sight(all, text, size)
        .unwrap_or_else(|| panic!("{text:?} is not in sight at {size:?}:\n{}", dump(all)))[1]
}

/// Every drawn text with where it is drawn, for a failure's message.
fn dump(all: &[ElementInfo]) -> String {
    all.iter()
        .filter_map(|e| Some(format!("{:?} {:?}", e.text.as_deref()?, e.rect)))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether any drawn words or spoken label mention `part`.
fn mentions(all: &[ElementInfo], part: &str) -> bool {
    all.iter().any(|e| {
        [e.text.as_deref(), e.label.as_deref()]
            .into_iter()
            .flatten()
            .any(|words| words.contains(part))
    })
}

/// No picture shows the map of every project, a project's id or an
/// unknown project, in words or in speech.
fn no_map_or_id(rt: &Runtime<App>, all: &[ElementInfo]) {
    assert!(!mentions(all, "Project settings"), "the map's row shows");
    assert!(!mentions(all, "pj-"), "a project id shows");
    assert!(!mentions(all, "Unknown project"));
    let tree = rt.accessibility_tree();
    for (_, node) in tree.nodes {
        for said in [node.label(), node.description()].into_iter().flatten() {
            assert!(!said.contains("pj-"), "a project id is spoken: {said}");
        }
    }
}

fn pane(rt: &Runtime<App>) -> u64 {
    settings_pane(&rt.state, rt.state.windows.first_id()).expect("the Settings pane")
}

/// Scrolls the page until Background maintenance's heading is at its top,
/// as the person scrolls to reach it: the module serves the section last.
fn scroll_to_section(rt: &mut Runtime<App>) {
    let pane = pane(rt);
    rt.update(|_, tx| {
        tx.scroll_key_to(fields::row_key(pane, "/dreamer"), 0.);
    });
    settle(rt, 8);
}

/// Scrolls the page until the row of the setting at `path` is in sight.
fn scroll_to_row(rt: &mut Runtime<App>, path: &str) {
    let pane = pane(rt);
    let window = rt.state.windows.first_id();
    let pick = pages::pick_rows(&rt.state, window)
        .iter()
        .position(|row| row.path() == path)
        .unwrap_or_else(|| panic!("{path} has a row"));
    rt.update(|_, tx| tx.scroll_into_view_in(scroll(pane, "page"), pick_key(pane, pick)));
    settle(rt, 8);
}

/// What a screen reader says of the row titled `title`, beside its name.
fn description_of(rt: &Runtime<App>, title: &str) -> Vec<String> {
    rt.accessibility_tree()
        .nodes
        .into_iter()
        .filter(|(_, node)| node.label() == Some(title))
        .filter_map(|(_, node)| node.description().map(str::to_owned))
        .collect()
}

#[test]
fn project_rows_everywhere_shows_the_stack_choice_and_no_projects_rows() {
    for size in SIZES {
        let mut rt = drawn("everywhere", size);
        scroll_to_row(&mut rt, "/dreamer/maintenance_default");
        let all = shown(&rt);
        let heading = top(&all, "Background maintenance", size);
        assert!(heading < top(&all, "Nightly maintenance for projects", size));
        assert!(in_sight(&all, "Everywhere", size).is_some(), "the scope");
        for gone in [MAINTENANCE, BRANCHES, NOTE] {
            assert!(
                !all.iter().any(|e| e.text.as_deref() == Some(gone)),
                "{gone:?} shows on Everywhere"
            );
        }
        assert!(!mentions(&all, ATLAS_NAME));
        no_map_or_id(&rt, &all);
    }
}

#[test]
fn project_rows_follow_shows_the_note_after_the_help_then_both_defaults() {
    for size in SIZES {
        let mut rt = drawn("follow", size);
        scroll_to_section(&mut rt);
        let all = shown(&rt);
        let heading = top(&all, "Background maintenance", size);
        let help = top(&all, HELP, size);
        let note = top(&all, NOTE, size);
        let maintenance = top(&all, MAINTENANCE, size);
        let branches = top(&all, BRANCHES, size);
        assert!(
            heading < help && help < note && note < maintenance && maintenance < branches,
            "{}",
            dump(&all)
        );
        assert_eq!(
            all.iter()
                .filter(|e| e.text.as_deref() == Some(NOTE))
                .count(),
            1,
            "the line shows once"
        );
        for words in [
            "Follow the stack setting",
            "Whether background maintenance runs for this project.",
            "Branches people run besides the default branch; nightly tasks read them too.",
            ATLAS_SCOPE,
        ] {
            in_sight(&all, words, size)
                .unwrap_or_else(|| panic!("{words:?} at {size:?}:\n{}", dump(&all)));
        }
        assert!(
            all.iter()
                .any(|e| e.text.as_deref() == Some("None") && e.rect[1] >= branches),
            "the empty list's opener reads None at {size:?}"
        );
        // Nothing is saved for the project: no dot and no reset arrow, and
        // a screen reader hears the module's default.
        let pane = pane(&rt);
        for name in ["maintenance", "branches"] {
            let path = member(ATLAS, name);
            assert!(rect_of(&rt, &format!("settings-reset-{pane}-{path}")).is_none());
        }
        assert_eq!(description_of(&rt, MAINTENANCE), ["Default"]);
        // The stack-wide choice is changed only under Everywhere.
        assert!(in_sight(&all, "Nightly maintenance for projects", size).is_none());
        no_map_or_id(&rt, &all);
    }
}

#[test]
fn project_rows_override_marks_saved_values_and_resets_them_in_the_personal_scope() {
    for size in SIZES {
        let mut rt = drawn("override", size);
        scroll_to_section(&mut rt);
        let all = shown(&rt);
        let note = top(&all, NOTE, size);
        let maintenance = top(&all, MAINTENANCE, size);
        let branches = top(&all, BRANCHES, size);
        assert!(note < maintenance && maintenance < branches);
        in_sight(&all, "On", size).expect("the project's own maintenance");
        in_sight(&all, "stable, release", size).expect("the project's own branches");
        assert!(in_sight(&all, "Follow the stack setting", size).is_none());
        let pane = pane(&rt);
        let saved = format!("Saved in {PERSONAL}");
        assert_eq!(description_of(&rt, MAINTENANCE), vec![saved.clone()]);
        assert_eq!(description_of(&rt, BRANCHES), vec![saved]);
        let path = member(ATLAS, "maintenance");
        let arrow = all
            .iter()
            .find(|e| e.key.as_deref() == Some(&format!("settings-reset-{pane}-{path}")))
            .expect("the saved value's reset arrow");
        assert_eq!(
            arrow.label.as_deref(),
            Some(
                "Nightly maintenance. Remove from your personal settings for Studio / Atlas \
                 Web. Use the default: Follow the stack setting"
            )
        );
        let list = member(ATLAS, "branches");
        let arrow = all
            .iter()
            .find(|e| e.key.as_deref() == Some(&format!("settings-reset-{pane}-{list}")))
            .expect("the saved list's reset arrow");
        assert!(
            arrow.label.as_deref().is_some_and(|said| said.starts_with(
                "Other live branches. Remove from your personal settings for Studio / Atlas \
                 Web. "
            )),
            "{:?}",
            arrow.label
        );
        assert!(
            rect_of(&rt, &fields::source_key(pane, &path)).is_some(),
            "the dot's room"
        );
        no_map_or_id(&rt, &all);
    }
}

#[test]
fn project_rows_branches_page_names_the_project_and_offers_the_standard_list() {
    for size in SIZES {
        let rt = drawn("branches", size);
        let all = shown(&rt);
        let pane = pane(&rt);
        // The links over the title: the module, then the project by its
        // name, never the map of every project or the project's id.
        let crumbs: Vec<Option<String>> = (0..3)
            .map(|i| {
                all.iter()
                    .find(|e| e.key.as_deref() == Some(&pages::crumb_key(pane, i)))
                    .map(|e| e.label.clone().unwrap_or_default())
            })
            .collect();
        assert_eq!(
            crumbs,
            [
                Some(words::back_to("Context and Memory Manager")),
                Some(words::back_to(ATLAS_NAME)),
                None
            ]
        );
        for words in [BRANCHES, "stable", "release", ATLAS_SCOPE, ATLAS_NAME] {
            in_sight(&all, words, size)
                .unwrap_or_else(|| panic!("{words:?} at {size:?}:\n{}", dump(&all)));
        }
        assert!(top(&all, ATLAS_NAME, size) < top(&all, BRANCHES, size));
        assert!(top(&all, "stable", size) < top(&all, "release", size));
        assert!(
            all.iter()
                .any(|e| e.text.as_deref().is_some_and(|t| t.starts_with("Add item"))),
            "the standard Add item\u{2026}"
        );
        no_map_or_id(&rt, &all);
    }
}

/// The page keeps the order of the declaration it is handed, whatever that
/// order is: over the module's bundled file, which lists Background
/// maintenance last and the entry's branches before its maintenance, the
/// sections follow the declaration with Background maintenance last, and
/// the one value still comes before the list. The registered scenes are
/// drawn in the order the daemon serves instead; see
/// [`project_rows_follow_the_order_magic_context_serves`].
#[test]
fn project_rows_keep_the_declared_order_and_put_one_value_before_a_list() {
    let schema = declaration();
    let map = schema
        .fields
        .iter()
        .find(|f| f.pointer == "/dreamer")
        .and_then(|group| group.children.iter().find(|f| f.pointer == MAP))
        .expect("the map");
    let entry = editing::personal::marked(map)
        .then(|| map.pattern_properties.values().next())
        .flatten()
        .expect("a marked map with one entry");
    let served: Vec<&str> = entry.children.iter().map(|f| f.pointer.as_str()).collect();
    assert_eq!(served, ["/branches", "/maintenance"], "the declared order");
    let rt = drawn_over(State::Follow, SIZES[0], schema.clone());
    let window = rt.state.windows.first_id();
    let rows: Vec<String> = pages::pick_rows(&rt.state, window)
        .iter()
        .map(|row| row.path().to_owned())
        .filter(|path| path.starts_with(MAP))
        .collect();
    assert_eq!(
        rows,
        [member(ATLAS, "maintenance"), member(ATLAS, "branches")]
    );
    // The page keeps the module's own order of its sections.
    let headings = headings(&rt);
    let order: Vec<String> = alfonso_core::panes::settings::form_sections(&schema.fields)
        .into_iter()
        .map(|section| section.key)
        .filter(|key| headings.contains(key))
        .collect();
    assert_eq!(headings, order);
    assert_eq!(headings.last().map(String::as_str), Some("/dreamer"));
}

/// The scene of `state` drawn over `schema` instead of the declaration its
/// registered scene serves, in a window `size` large. Drawing sends
/// nothing.
fn drawn_over(state: State, size: (f32, f32), schema: Schema) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, _| s.settings_reads.calls = Some(Vec::new()));
    rt.update(move |s, _| show_declared(s, state, schema));
    settle(&mut rt, 8);
    let calls = rt.state.settings_reads.calls.as_deref().unwrap_or_default();
    assert!(calls.is_empty(), "{state:?} sent {calls:?}");
    rt
}

/// The keys of the sections the first window's page draws, top first: ""
/// for General, else the path of the group a section is made from.
fn headings(rt: &Runtime<App>) -> Vec<String> {
    let window = rt.state.windows.first_id();
    pages::page_lines(&rt.state, window)
        .expect("the module's page")
        .1
        .iter()
        .filter_map(|line| match line.identity() {
            alfonso_core::panes::settings::depth::Line::Heading(key) => Some(key),
            _ => None,
        })
        .collect()
}

/// The order Magic Context's schema is served in, written out from the
/// live read of it (`fixtures/settings-census/magic-context.schema.json`)
/// and from the Background maintenance section the module emits, rather
/// than worked out from the scene: every object's members by name. These
/// are the module's top-level groups in that order.
const SERVED_GROUPS: [&str; 9] = [
    "/caveman_text_compression",
    "/commit_cluster_trigger",
    "/dreamer",
    "/embedding",
    "/memory",
    "/mural",
    "/prompt_surface",
    "/rerank",
    "/rerank_backend",
];
/// Background maintenance's members, as served.
const SERVED_DREAMER: [&str; 5] = [
    "enabled",
    "maintenance_default",
    "max_tokens",
    "project_settings",
    "tasks",
];
/// The members of one project's entry in the map, as served.
const SERVED_ENTRY: [&str; 2] = ["branches", "maintenance"];
/// The members of the keeper task, as served.
const SERVED_KEEPER: [&str; 3] = ["apply", "projects", "schedule"];

/// The registered scenes hand the page Magic Context's schema in the order
/// the daemon serves it, and the page keeps that order: General first,
/// then the groups by name, Background maintenance among them, and on
/// Everywhere its rows in their served order. The one place the page sets
/// its own order is the projected run on a project's page, where the one
/// value comes before the list though the entry serves the list first.
#[test]
fn project_rows_follow_the_order_magic_context_serves() {
    let raw = served().raw;
    let names = |at: &Value| -> Vec<String> {
        at.as_object()
            .expect("an object's members")
            .keys()
            .cloned()
            .collect()
    };
    let dreamer = &raw["properties"]["dreamer"]["properties"];
    assert_eq!(names(dreamer), SERVED_DREAMER);
    assert_eq!(
        names(&dreamer["project_settings"]["patternProperties"][KEYS]["properties"]),
        SERVED_ENTRY
    );
    assert_eq!(
        names(&dreamer["tasks"]["properties"]["keeper"]["properties"]),
        SERVED_KEEPER
    );
    for state in ["everywhere", "follow"] {
        for size in SIZES {
            let rt = drawn(state, size);
            let headings = headings(&rt);
            let expected: Vec<&str> = std::iter::once("")
                .chain(
                    SERVED_GROUPS
                        .into_iter()
                        .filter(|key| headings.iter().any(|drawn| drawn == key)),
                )
                .collect();
            assert_eq!(headings, expected, "{state} at {size:?}");
            assert!(
                headings.iter().any(|key| key == "/dreamer"),
                "{state} at {size:?} draws Background maintenance"
            );
        }
    }
    for size in SIZES {
        let mut rt = drawn("everywhere", size);
        scroll_to_section(&mut rt);
        let all = shown(&rt);
        let tops: Vec<f32> = [
            "Enable background maintenance",
            "Nightly maintenance for projects",
            "Maintenance token budget",
            "Maintenance task schedules",
        ]
        .into_iter()
        .map(|title| top(&all, title, size))
        .collect();
        assert!(
            tops.windows(2).all(|pair| pair[0] < pair[1]),
            "Background maintenance's rows in their served order at {size:?}:\n{}",
            dump(&all)
        );
        let mut rt = drawn("follow", size);
        let window = rt.state.windows.first_id();
        let rows: Vec<String> = pages::pick_rows(&rt.state, window)
            .iter()
            .map(|row| row.path().to_owned())
            .filter(|path| path.starts_with(MAP))
            .collect();
        assert_eq!(
            rows,
            [member(ATLAS, "maintenance"), member(ATLAS, "branches")]
        );
        scroll_to_section(&mut rt);
        let all = shown(&rt);
        assert!(top(&all, MAINTENANCE, size) < top(&all, BRANCHES, size));
    }
}

use crate::screen_tests::rect_of;
use alfonso_core::panes::settings::words;

/// What the picture of `state` is about: words drawn whole inside the
/// window once Background maintenance is scrolled into sight, which the
/// list's own page needs no scroll for.
fn about(state: &str) -> &'static [&'static str] {
    match state {
        "everywhere" => &[
            "Background maintenance",
            HELP,
            "Nightly maintenance for projects",
            "Every project with chats",
            "Everywhere",
        ],
        "follow" => &[
            "Background maintenance",
            HELP,
            NOTE,
            MAINTENANCE,
            "Follow the stack setting",
            BRANCHES,
            "None",
            ATLAS_SCOPE,
        ],
        "override" => &[
            "Background maintenance",
            HELP,
            NOTE,
            MAINTENANCE,
            "On",
            BRANCHES,
            "stable, release",
            ATLAS_SCOPE,
        ],
        _ => &[BRANCHES, "stable", "release", ATLAS_NAME, ATLAS_SCOPE],
    }
}

/// Fails unless some element of `all` draws exactly the words `text`
/// whole: inside a window `size` large, not cut by a scrolling edge and not
/// cut short.
#[track_caller]
fn whole(all: &[ElementInfo], text: &str, size: (f32, f32)) {
    let drawn = all
        .iter()
        .filter(|e| e.text.as_deref() == Some(text))
        .any(|e| inside(e, size) && !e.text_cut);
    assert!(
        drawn,
        "{text:?} is not drawn whole at {size:?}:\n{}",
        dump(all)
    );
}

/// Whether `e` lies whole inside a window `size` large, nothing of it cut
/// by the edge of a part that scrolls.
fn inside(e: &ElementInfo, size: (f32, f32)) -> bool {
    let [x, y, w, h] = e.rect;
    x >= 0. && y >= 0. && x + w <= size.0 && y + h <= size.1 && e.visible == e.rect
}

/// Each picture at both of the reference pictures' sizes, scrolled as the
/// person scrolls to Background maintenance on a module's page: the words
/// its state is about are drawn whole inside the window, the headings keep
/// clear of the rows under them as every grouped list's headings do, and
/// nothing names the map of every project or a project's id.
#[test]
fn project_rows_pictures_draw_their_rows_whole_at_both_sizes() {
    for state in ["everywhere", "follow", "override", "branches"] {
        for size in SIZES {
            let mut rt = drawn(state, size);
            if state != "branches" {
                scroll_to_section(&mut rt);
            }
            let all = shown(&rt);
            for words in about(state) {
                whole(&all, words, size);
            }
            crate::screen_tests::nothing_touches::assert_group_headings_keep_clear(
                &rt,
                size,
                &format!("{state} at {size:?}"),
                // A setting's own page puts its title 8 points under the links over it in a
                // narrow pane; this check's rule is for a list's group headings.
                |words| words != BRANCHES,
            );
            no_map_or_id(&rt, &all);
        }
    }
}

fn push(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

/// The key of the element holding the keyboard.
fn keyboard_at(rt: &Runtime<App>) -> Option<String> {
    shown(rt)
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key)
}

/// Presses Tab until the element keyed `key` holds the keyboard, and says
/// how many presses that took.
#[track_caller]
fn tab_to(rt: &mut Runtime<App>, key: &str) -> usize {
    for presses in 0..120 {
        if keyboard_at(rt).as_deref() == Some(key) {
            return presses;
        }
        push(rt, Key::Tab);
    }
    panic!(
        "Tab never reached {key}; the keyboard is at {:?}",
        keyboard_at(rt)
    );
}

/// Fails unless the element keyed `key` is drawn whole inside a window
/// `size` large.
#[track_caller]
fn whole_key(rt: &Runtime<App>, key: &str, size: (f32, f32)) {
    let e = shown(rt)
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is drawn"));
    assert!(
        inside(&e, size),
        "{key} at {:?}, seen at {:?}, in a window {size:?}",
        e.rect,
        e.visible
    );
}

/// The draft of the person's own settings for Atlas Web.
fn atlas() -> DraftKey {
    DraftKey::personal_project(MODULE, ATLAS)
}

fn held(rt: &Runtime<App>, key: &DraftKey) -> Option<Vec<Edit>> {
    rt.state
        .data
        .settings
        .drafts
        .get(key)
        .map(|draft| draft.held().to_vec())
}

/// One edit of the person's own settings file at `path`, routed to no
/// project and no workspace.
fn user_edit(path: &str, action: EditAction) -> Edit {
    Edit {
        module_id: MODULE.into(),
        layer: "user".into(),
        path: path.into(),
        workspace_id: None,
        project_id: None,
        action,
    }
}

/// The keyboard alone, at both sizes: Tab from the page's first row
/// reaches Nightly maintenance's menu and brings it into sight, a screen
/// reader hears the menu by the member's title, Return opens it, the arrow
/// and Return choose On into Atlas Web's personal draft alone and give the
/// keyboard back to the menu, the next stops reach the list's opener, which
/// opens the list's page, and Back finds the window at that row again, in
/// sight and holding the keyboard.
#[test]
fn project_rows_keyboard_reaches_chooses_opens_and_comes_back() {
    for size in SIZES {
        let mut rt = drawn("follow", size);
        let pane = pane(&rt);
        let window = rt.state.windows.first_id();
        let maintenance = member(ATLAS, "maintenance");
        let branches = member(ATLAS, "branches");
        let rows = pages::pick_rows(&rt.state, window);
        let first = rows
            .first()
            .expect("the page's first row")
            .path()
            .to_owned();
        let start = fields::control_key(pane, &first);
        let at = start.clone();
        rt.update(move |_, tx| crate::ui::focus(tx, at));
        settle(&mut rt, 3);
        assert_eq!(keyboard_at(&rt), Some(start), "at {size:?}");
        let control = fields::control_key(pane, &maintenance);
        tab_to(&mut rt, &control);
        whole_key(&rt, &control, size);
        let tree = rt.accessibility_tree();
        assert!(
            tree.nodes
                .iter()
                .any(|(_, node)| node.label() == Some(MAINTENANCE)),
            "a screen reader names the menu by the member's title"
        );
        assert!(
            tree.nodes
                .iter()
                .any(|(_, node)| node.label() == Some(NOTE)),
            "a screen reader hears the line over the rows"
        );
        push(&mut rt, Key::Enter);
        assert!(
            rt.state.windows.first().menu.is_some(),
            "Return opens the menu at {size:?}"
        );
        let all = shown(&rt);
        for choice in ["Follow the stack setting", "On", "Off"] {
            whole(&all, choice, size);
        }
        push(&mut rt, Key::Down);
        push(&mut rt, Key::Enter);
        assert!(rt.state.windows.first().menu.is_none(), "the menu closes");
        assert_eq!(
            held(&rt, &atlas()),
            Some(vec![user_edit(&maintenance, EditAction::Set(json!("on")))])
        );
        assert!(
            !rt.state
                .data
                .settings
                .drafts
                .contains_key(&DraftKey::new(MODULE, Level::Project(ATLAS.into())))
        );
        assert_eq!(
            keyboard_at(&rt).as_deref(),
            Some(control.as_str()),
            "the keyboard goes back to the menu"
        );
        let opener = fields::control_key(pane, &branches);
        let presses = tab_to(&mut rt, &opener);
        assert!(
            presses <= 3,
            "the list's opener follows the menu: {presses} presses"
        );
        whole_key(&rt, &opener, size);
        push(&mut rt, Key::Enter);
        assert_eq!(
            views(&rt.state, window).page,
            Page::Values(MODULE.into(), branches.clone())
        );
        whole(&shown(&rt), BRANCHES, size);
        rt.update(|s, tx| s.go(false, tx));
        settle(&mut rt, 6);
        assert_eq!(views(&rt.state, window).page, Page::Module(MODULE.into()));
        let pick = pages::pick_rows(&rt.state, window)
            .iter()
            .position(|row| row.path() == branches)
            .expect("the list's row");
        assert_eq!(views(&rt.state, window).picked, Some(pick), "at {size:?}");
        whole_key(&rt, &pick_key(pane, pick), size);
        assert_eq!(
            keyboard_at(&rt),
            Some(crate::holder::pane_key(pane)),
            "the page holds the keyboard again"
        );
        assert_eq!(
            held(&rt, &atlas()),
            Some(vec![user_edit(&maintenance, EditAction::Set(json!("on")))])
        );
        let calls = rt.state.settings_reads.calls.as_deref().unwrap_or_default();
        assert!(calls.is_empty(), "the keyboard sent {calls:?}");
    }
}

/// Back to Atlas Web's page with the list's row picked, then at once, in
/// the same update and before the page has drawn, Billing's page of the
/// same module: the look for Atlas Web's row once the page has drawn
/// never scrolls Billing's page, which stays at its top though its own
/// list's row stands where Atlas Web's did, below the first screen.
#[test]
fn project_rows_back_then_another_scope_at_once_leaves_the_new_page_at_its_top() {
    for size in SIZES {
        let mut rt = drawn("follow", size);
        rt.update(|s, _| project_pair(s, MODULE, BILLING));
        settle(&mut rt, 3);
        let pane = pane(&rt);
        let window = rt.state.windows.first_id();
        let list = Page::Values(MODULE.into(), member(ATLAS, "branches"));
        rt.update(move |s, tx| crate::panes::settings::go(s, pane, list, tx));
        settle(&mut rt, 4);
        rt.update(move |s, tx| {
            s.go(false, tx);
            crate::panes::settings::select_level(s, pane, Level::Project(BILLING.into()), tx);
        });
        settle(&mut rt, 8);
        assert_eq!(
            views(&rt.state, window).level,
            Level::Project(BILLING.into())
        );
        assert_eq!(views(&rt.state, window).page, Page::Module(MODULE.into()));
        let billing = member(BILLING, "branches");
        assert!(
            pages::pick_rows(&rt.state, window)
                .iter()
                .any(|row| row.path() == billing),
            "Billing's own list has a row at {size:?}"
        );
        assert_eq!(
            rt.scroll_offset_f64(&scroll(pane, "page")).map(|(_, y)| y),
            Some(0.),
            "Billing's page stays at its top at {size:?}"
        );
    }
}

/// Draws each scene at both sizes, two pixels to a point, in the light
/// palette, scrolled as the screen tests above scroll it, and writes it
/// into the folder `PROJECT_ROWS_PICTURES` names as
/// `<number>-<state>-<width>x<height>.png`, for looking at; nothing is
/// compared here.
#[test]
#[ignore = "draws pictures into the folder PROJECT_ROWS_PICTURES names; needs a graphics device"]
fn project_rows_pictures_to_look_at() {
    use crate::screen_tests::gpu::Pictures;

    const SCALE: f32 = 2.;
    let folder = std::path::PathBuf::from(
        std::env::var_os("PROJECT_ROWS_PICTURES").expect("PROJECT_ROWS_PICTURES names a folder"),
    );
    std::fs::create_dir_all(&folder).expect("the pictures' folder");
    let pixels = |points: f32| (points * SCALE).round() as u32;
    for (number, state) in [
        (1, "everywhere"),
        (2, "follow"),
        (3, "override"),
        (4, "branches"),
    ] {
        for size in SIZES {
            let mut pictures = Pictures::sized(pixels(size.0), pixels(size.1));
            let mut rt = drawn(state, size);
            rt.set_viewport(size, SCALE);
            settle(&mut rt, 3);
            if state != "branches" {
                scroll_to_section(&mut rt);
            }
            let mut picture = pictures.capture(&mut rt);
            let mut steady = false;
            for _ in 0..4 {
                rt.frame(0.);
                let again = pictures.capture(&mut rt);
                steady = again == picture;
                picture = again;
                if steady {
                    break;
                }
            }
            assert!(steady, "{state} at {size:?} keeps changing");
            let name = format!("{number}-{state}-{}x{}.png", size.0, size.1);
            rune::render::write_png(&folder.join(name), pixels(size.0), pixels(size.1), &picture)
                .expect("a picture");
        }
    }
}
