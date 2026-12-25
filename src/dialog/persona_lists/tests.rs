//! The editor's Tools, Skills and Flows tabs and the Add picker in a
//! window: what each shows, the keyboard reaching and working every
//! control, and presses that reach an editor opened again since they were
//! drawn.

use alfonso_core::panes::persona_authoring::{ComputerId, OpeningToken};
use alfonso_core::panes::persona_editor::lists::{
    ADD_SELECTED, FLOWS_NOTE, Kind, SKILLS_NOTE, TOOLS_NOTE, TOOLS_SEARCH_NOTE,
};
use alfonso_core::panes::persona_editor::{Entry, Origin, Start, Tab};
use alfonso_core::wire::persona_authoring::private::ForkedFrom;
use alfonso_core::wire::persona_authoring::{Delivery, ExactVersion, Need, PackageName};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::pick::{add_selected_as_drawn, toggle_as_drawn};
use super::rows::{
    open_deliveries_as_drawn, open_needs_as_drawn, remove_as_drawn, set_delivery_as_drawn,
    set_need_as_drawn,
};
use super::{add_key, key};
use crate::dialog::Dialog;
use crate::dialog::persona_editor::Opened as Editor;
use crate::panes::catalog::personas::HERE;
use crate::screen_tests::buttons::scene;
use crate::screen_tests::settle;
use crate::state::{App, FIRST};

const SIZE: (f32, f32) = (1280., 800.);

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|element| element.text.as_deref() == Some(words) && !element.exiting)
}

fn has_key(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|element| element.key.as_deref() == Some(key) && !element.exiting)
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.focused && !element.exiting)
        .and_then(|element| element.key)
}

/// The editor, on top or under the Add picker.
fn editor(rt: &Runtime<App>) -> &Editor {
    let window = rt.state.windows.first();
    window
        .dialog
        .iter()
        .chain(window.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .find_map(|dialog| match dialog {
            Dialog::PersonaEditor(opened) => Some(&**opened),
            _ => None,
        })
        .expect("the editor is open")
}

fn token(rt: &Runtime<App>) -> OpeningToken {
    editor(rt).token()
}

fn picker_open(rt: &Runtime<App>) -> bool {
    matches!(
        rt.state.windows.first().dialog.as_ref(),
        Some(Dialog::PersonaLists(_))
    )
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 2);
}

fn focus(rt: &mut Runtime<App>, control: String) {
    rt.update(move |_, tx| crate::ui::focus(tx, control));
    settle(rt, 2);
}

fn needs(rt: &Runtime<App>, kind: Kind) -> Vec<(String, Need, Option<Delivery>)> {
    editor(rt)
        .lists
        .rows(kind, &editor(rt).inputs.names)
        .unwrap()
        .into_iter()
        .map(|row| (row.id, row.need, row.delivery))
        .collect()
}

/// The Tools tab lists each tool group with its own requirement and
/// delivery and a way to remove it, under Add tools….
#[test]
fn the_tools_tab_shows_each_groups_requirement_and_delivery() {
    let rt = scene("persona-editor-tools", SIZE);
    for words in [
        "Tools",
        "Add tools\u{2026}",
        "Read files",
        "Read project files and folders.",
        "Search files",
        "Ask questions",
        "Mandatory",
        "Recommended",
        "Optional",
        "Direct",
        TOOLS_NOTE,
        TOOLS_SEARCH_NOTE,
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    let token = token(&rt);
    for id in ["files.read/v1", "files.search/v1", "chat.ask/v1"] {
        assert!(
            has_key(&rt, &key(token, Kind::Tools, &format!("remove-{id}"))),
            "{id}"
        );
    }
}

/// Skills take a requirement and a delivery as a Fonso's configuration
/// does; flows take a requirement only.
#[test]
fn skills_and_flows_show_their_requirements_and_delivery() {
    let rt = scene("persona-editor-skills", SIZE);
    for words in ["Review changes", "Recommended", "Pinned", SKILLS_NOTE] {
        assert!(shows(&rt, words), "skills: {words}");
    }
    let rt = scene("persona-editor-flows", SIZE);
    for words in ["Tidy the board", "Optional", FLOWS_NOTE, "Add flow\u{2026}"] {
        assert!(shows(&rt, words), "flows: {words}");
    }
    let token = token(&rt);
    assert!(has_key(
        &rt,
        &key(token, Kind::Flows, "need-@cortexkit/flow-tidy-board")
    ));
    assert!(!has_key(
        &rt,
        &key(token, Kind::Flows, "delivery-@cortexkit/flow-tidy-board")
    ));
}

/// The picker offers what the draft doesn't list, and Add selected changes
/// the draft: the group joins the list as optional, nothing else changes.
#[test]
fn add_selected_changes_the_draft_from_the_keyboard() {
    let mut rt = scene("persona-editor-pick", SIZE);
    assert!(picker_open(&rt));
    for words in [
        "Add tools",
        "Review files",
        "Board",
        "Rooms",
        "Send messages (say)",
        ADD_SELECTED,
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    let token = token(&rt);
    let revision = editor(&rt).lists.revision();
    focus(&mut rt, key(token, Kind::Tools, "add-selected"));
    press(&mut rt, Key::Enter);
    assert!(!picker_open(&rt), "Add selected closes the picker");
    assert_eq!(
        needs(&rt, Kind::Tools).last(),
        Some(&(
            "review.files/v1".to_owned(),
            Need::Optional,
            Some(Delivery::Direct)
        ))
    );
    assert_eq!(editor(&rt).lists.revision(), revision + 1);
    assert!(shows(&rt, "Review files"));
    assert_eq!(focused(&rt), Some(add_key(token, Kind::Tools)));
}

/// The keyboard alone opens Add tools…, narrows the offer by typing, ticks
/// an entry with Space and goes Back without changing the draft.
#[test]
fn the_keyboard_works_the_add_picker() {
    let mut rt = scene("persona-editor-tools", SIZE);
    let token = token(&rt);
    focus(&mut rt, add_key(token, Kind::Tools));
    press(&mut rt, Key::Enter);
    assert!(picker_open(&rt), "Return opens the picker");
    let search = key(token, Kind::Tools, "search");
    let mut reached = Vec::new();
    for _ in 0..8 {
        press(&mut rt, Key::Tab);
        reached.extend(focused(&rt));
        if reached.last() == Some(&search) {
            break;
        }
    }
    assert_eq!(
        reached.last(),
        Some(&search),
        "Tab reaches the search: {reached:?}"
    );
    assert!(shows(&rt, "Read and post in rooms."));
    press(&mut rt, Key::Text("board".into()));
    assert!(shows(&rt, "Read and update the work board."));
    assert!(
        !shows(&rt, "Read and post in rooms."),
        "the search narrows the offer"
    );
    let board = key(token, Kind::Tools, "pick-board/v1");
    focus(&mut rt, board.clone());
    press(&mut rt, Key::Text(" ".into()));
    let ticked = |rt: &Runtime<App>| match rt.state.windows.first().dialog.as_ref() {
        Some(Dialog::PersonaLists(picker)) => picker.picking.is_chosen("board/v1"),
        _ => false,
    };
    assert!(ticked(&rt), "Space ticks");
    press(&mut rt, Key::Enter);
    assert!(!ticked(&rt), "Return unticks");
    let before = editor(&rt).lists.clone();
    press(&mut rt, Key::Escape);
    assert!(!picker_open(&rt));
    assert_eq!(editor(&rt).lists, before, "closing adds nothing");
}

/// The keyboard alone changes a requirement and a delivery, and removes a
/// group, the keyboard then on the next remove button.
#[test]
fn the_keyboard_changes_and_removes_a_tool_group() {
    let mut rt = scene("persona-editor-tools", SIZE);
    let token = token(&rt);
    focus(&mut rt, key(token, Kind::Tools, "need-files.search/v1"));
    press(&mut rt, Key::Enter);
    assert!(rt.state.windows.first().menu.is_some(), "Return opens it");
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    assert_eq!(
        needs(&rt, Kind::Tools)[1],
        (
            "files.search/v1".into(),
            Need::Optional,
            Some(Delivery::Direct)
        )
    );

    focus(&mut rt, key(token, Kind::Tools, "delivery-files.search/v1"));
    press(&mut rt, Key::Text(" ".into()));
    assert!(rt.state.windows.first().menu.is_some(), "Space opens it");
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    assert_eq!(
        needs(&rt, Kind::Tools)[1],
        (
            "files.search/v1".into(),
            Need::Optional,
            Some(Delivery::Pinned)
        )
    );

    focus(&mut rt, key(token, Kind::Tools, "remove-files.search/v1"));
    press(&mut rt, Key::Enter);
    assert_eq!(
        editor(&rt).lists.ids(Kind::Tools),
        ["files.read/v1", "chat.ask/v1"]
    );
    assert_eq!(
        focused(&rt),
        Some(key(token, Kind::Tools, "remove-chat.ask/v1"))
    );
    assert!(!shows(&rt, "Search files"));
}

/// Tab reaches the Add button and every row's pickers and remove button,
/// but not a mandatory group's delivery, which is fixed.
#[test]
fn tab_reaches_every_list_control() {
    let mut rt = scene("persona-editor-tools", SIZE);
    let token = token(&rt);
    let mut reached = Vec::new();
    for _ in 0..30 {
        press(&mut rt, Key::Tab);
        reached.extend(focused(&rt));
    }
    let mut expected = vec![add_key(token, Kind::Tools)];
    for id in ["files.read/v1", "files.search/v1", "chat.ask/v1"] {
        expected.push(key(token, Kind::Tools, &format!("need-{id}")));
        expected.push(key(token, Kind::Tools, &format!("remove-{id}")));
    }
    for id in ["files.search/v1", "chat.ask/v1"] {
        expected.push(key(token, Kind::Tools, &format!("delivery-{id}")));
    }
    for control in expected {
        assert!(reached.contains(&control), "{control} in {reached:?}");
    }
    let fixed = key(token, Kind::Tools, "delivery-files.read/v1");
    assert!(!reached.contains(&fixed), "{fixed}");
}

/// Until a copy's source was read its lists aren't known and can't change:
/// the tab says it is being read, and has no Add button.
#[test]
fn a_copy_says_its_source_is_being_read_and_offers_nothing_to_add() {
    let mut rt = scene("persona-editor-update", SIZE);
    rt.update(|s, _| {
        let entry = Entry {
            start: Start::ForkCatalog {
                release: ForkedFrom {
                    name: PackageName::parse("@cortexkit/persona-code").unwrap(),
                    version: ExactVersion::parse("2.0.0").unwrap(),
                },
                title: "Code".into(),
            },
            computer: ComputerId::new(HERE),
            generation: s.data.persona_list.generation,
            origin: Origin::Catalog,
        };
        let window = s.windows.first_id();
        let opened = crate::dialog::persona_editor::opened_over(
            s,
            window,
            entry,
            Some("Studio".into()),
            String::new(),
        )
        .on(Tab::Tools);
        s.open_dialog(window, Dialog::PersonaEditor(Box::new(opened)));
    });
    settle(&mut rt, 2);
    let token = token(&rt);
    let window = rt.state.windows.first_id();
    assert!(shows(&rt, "Reading what Code is made of\u{2026}"));
    assert!(!has_key(&rt, &add_key(token, Kind::Tools)));
    rt.update(move |s, _| super::open_add(s, window, token, Kind::Tools));
    settle(&mut rt, 2);
    assert!(!picker_open(&rt));
}

/// Every press acts only on the opening it was drawn for: a menu's
/// opening, a pick from it, a remove, a tick and Add selected that reach
/// an editor opened again since change nothing; the same press drawn for
/// the editor open now acts.
#[test]
fn presses_drawn_for_an_earlier_opening_change_nothing() {
    let mut rt = scene("persona-editor-tools", SIZE);
    let earlier = token(&rt);
    // The same editor opened again over the window, as the scene opens it.
    let again = crate::dialog::persona_editor::scenes::SCENES
        .iter()
        .find(|(name, _)| *name == "persona-editor-tools")
        .map(|(_, scene)| *scene)
        .unwrap();
    rt.update(move |s, _| again(s));
    settle(&mut rt, 2);
    let now = token(&rt);
    assert_ne!(earlier, now);
    let window = rt.state.windows.first_id();
    let tools = Kind::Tools;
    let search = "files.search/v1";

    rt.update(move |s, tx| open_needs_as_drawn(s, earlier, tools, search, tx));
    settle(&mut rt, 2);
    assert!(rt.state.windows.first().menu.is_none());
    rt.update(move |s, tx| open_needs_as_drawn(s, now, tools, search, tx));
    settle(&mut rt, 2);
    assert!(rt.state.windows.first().menu.is_some());
    rt.update(|s, _| *s.windows.get_mut(FIRST).menu = None);

    rt.update(move |s, tx| open_deliveries_as_drawn(s, earlier, tools, search, tx));
    settle(&mut rt, 2);
    assert!(rt.state.windows.first().menu.is_none());
    // A mandatory group's delivery is fixed: its menu never opens.
    rt.update(move |s, tx| open_deliveries_as_drawn(s, now, tools, "files.read/v1", tx));
    settle(&mut rt, 2);
    assert!(rt.state.windows.first().menu.is_none());

    rt.update(move |s, _| set_need_as_drawn(s, window, earlier, tools, search, Need::Mandatory));
    assert_eq!(needs(&rt, tools)[1].1, Need::Recommended);
    rt.update(move |s, _| set_need_as_drawn(s, window, now, tools, search, Need::Mandatory));
    assert_eq!(needs(&rt, tools)[1].1, Need::Mandatory);

    let ask = "chat.ask/v1";
    rt.update(move |s, _| set_delivery_as_drawn(s, window, earlier, tools, ask, Delivery::Search));
    assert_eq!(needs(&rt, tools)[2].2, Some(Delivery::Direct));
    rt.update(move |s, _| set_delivery_as_drawn(s, window, now, tools, ask, Delivery::Search));
    assert_eq!(needs(&rt, tools)[2].2, Some(Delivery::Search));

    rt.update(move |s, tx| remove_as_drawn(s, window, earlier, tools, ask, tx));
    assert_eq!(editor(&rt).lists.ids(tools).len(), 3);
    rt.update(move |s, tx| remove_as_drawn(s, window, now, tools, ask, tx));
    assert_eq!(editor(&rt).lists.ids(tools).len(), 2);

    rt.update(move |s, _| super::open_add(s, window, earlier, tools));
    settle(&mut rt, 2);
    assert!(!picker_open(&rt));
    rt.update(move |s, _| super::open_add(s, window, now, tools));
    settle(&mut rt, 2);
    assert!(picker_open(&rt));

    let ticked = |rt: &Runtime<App>| match rt.state.windows.first().dialog.as_ref() {
        Some(Dialog::PersonaLists(picker)) => picker.picking.chosen(),
        _ => Vec::new(),
    };
    rt.update(move |s, _| toggle_as_drawn(s, window, earlier, tools, "board/v1"));
    assert!(ticked(&rt).is_empty());
    rt.update(move |s, _| toggle_as_drawn(s, window, now, tools, "board/v1"));
    assert_eq!(ticked(&rt), ["board/v1"]);
    // Add selected on the skills picker it wasn't drawn for adds nothing.
    rt.update(move |s, tx| add_selected_as_drawn(s, window, now, Kind::Skills, tx));
    settle(&mut rt, 2);
    assert!(picker_open(&rt));
    rt.update(move |s, tx| add_selected_as_drawn(s, window, earlier, tools, tx));
    settle(&mut rt, 2);
    assert!(picker_open(&rt));
    assert!(
        !editor(&rt)
            .lists
            .ids(tools)
            .contains(&"board/v1".to_owned())
    );
    rt.update(move |s, tx| add_selected_as_drawn(s, window, now, tools, tx));
    settle(&mut rt, 2);
    assert!(!picker_open(&rt));
    assert!(
        editor(&rt)
            .lists
            .ids(tools)
            .contains(&"board/v1".to_owned())
    );
}

// --- Pictures for design-check ------------------------------------------------------

/// The window sizes, in points, and the scale of their pictures.
const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];
const SCALE: f32 = 2.;

/// Draws the Tools, Add tools, Skills and Flows states at each size into
/// `$PERSONA_PICTURES/<state>-<width>`: the picture as PNG, and as JSON the
/// words and box, in points, of each line of text, for a script to make
/// design-check's frames from. Then long words in every place a name goes,
/// at the narrowest size, to look at. Run by hand, on a computer with a
/// graphics device.
#[test]
#[ignore = "writes pictures for design-check; requires a headless graphics adapter"]
fn picture_each_list_state() {
    use crate::screen_tests::gpu::Pictures;
    use crate::screen_tests::window_at_scale;
    use serde_json::json;

    let dir = std::path::PathBuf::from(
        std::env::var_os("PERSONA_PICTURES").expect("PERSONA_PICTURES names a folder"),
    );
    std::fs::create_dir_all(&dir).unwrap();
    let scene_named = |state: &str| {
        crate::dialog::persona_editor::scenes::SCENES
            .iter()
            .find(|(name, _)| *name == format!("persona-editor-{state}"))
            .map(|(_, scene)| *scene)
            .unwrap()
    };
    for (width, height) in SIZES {
        let mut pictures = Pictures::sized((width * SCALE) as u32, (height * SCALE) as u32);
        for state in ["tools", "pick", "skills", "flows"] {
            let scene = scene_named(state);
            let mut rt = window_at_scale((width, height), SCALE);
            rt.update(|s, _| scene(s));
            settle(&mut rt, 4);
            let rgba = pictures.capture(&mut rt);
            let name = format!("{state}-{width}");
            rune::render::write_png(
                &dir.join(format!("{name}.png")),
                (width * SCALE) as u32,
                (height * SCALE) as u32,
                &rgba,
            )
            .unwrap();
            let words: Vec<_> = rt
                .elements()
                .into_iter()
                .filter(|element| !element.exiting)
                .filter_map(|element| {
                    // A row's remove button is drawn as a glyph, not text; count it as ×.
                    let removes = element.key.as_deref().is_some_and(|key| {
                        key.starts_with("persona-lists-") && key.contains("-remove-")
                    });
                    let text = element
                        .text
                        .clone()
                        .or_else(|| removes.then(|| "\u{d7}".to_owned()))?;
                    let [x, y, w, h] = element.visible;
                    (w > 0. && h > 0.)
                        .then(|| json!({"text": text, "x": x, "y": y, "w": w, "h": h}))
                })
                .collect();
            std::fs::write(
                dir.join(format!("{name}.json")),
                serde_json::to_vec_pretty(&json!({
                    "width": width, "height": height, "scale": SCALE, "words": words,
                }))
                .unwrap(),
            )
            .unwrap();
        }
    }

    // Long words in every place a name goes: a tool group's name and
    // summary in the list and in the Add picker, at the narrowest size.
    let (width, height) = SIZES[0];
    let long = |what: &str| {
        format!("{what} with a remarkably long name that keeps going well past its row")
    };
    let mut pictures = Pictures::sized((width * SCALE) as u32, (height * SCALE) as u32);
    for state in ["tools", "pick"] {
        let scene = scene_named(state);
        let mut rt = window_at_scale((width, height), SCALE);
        let (title, summary) = (long("A tool group"), long("What it does,"));
        rt.update(move |s, _| {
            scene(s);
            let window = s.windows.get_mut(FIRST);
            let dialogs = window
                .dialog
                .iter_mut()
                .chain(window.covered_dialogs.iter_mut().map(|(dialog, _)| dialog));
            for dialog in dialogs {
                if let Dialog::PersonaEditor(opened) = dialog {
                    let names = &mut opened.inputs.names.capabilities;
                    let offered = &mut opened.inputs.offered.capabilities;
                    for served in names.iter_mut().take(1).chain(offered.iter_mut().take(1)) {
                        served.title = title.clone();
                        served.summary = Some(summary.clone());
                    }
                }
            }
        });
        settle(&mut rt, 4);
        let rgba = pictures.capture(&mut rt);
        rune::render::write_png(
            &dir.join(format!("long-{state}-980.png")),
            (width * SCALE) as u32,
            (height * SCALE) as u32,
            &rgba,
        )
        .unwrap();
    }
}
