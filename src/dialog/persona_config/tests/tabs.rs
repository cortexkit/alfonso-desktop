//! The tabs in a window, as pages of the details and, before a hire, in a
//! strip: switching changes and sends nothing; each tab keeps its changes and
//! where it was scrolled, and Save sends the changes of every tab as one
//! batch, a flow's as its check alone; the strip takes the arrows, Home and
//! End, and Tab goes on into the shown panel alone; a newer read lands under
//! the tab shown; the hire form's preview has three tabs; and each window
//! keeps its own tab and keyboard.

use alfonso_core::panes::persona_config::Tab;
use alfonso_core::wire::Op;
use rune::{Key, KeyEvent, Runtime};
use serde_json::{Value, json};

use super::*;
use crate::dialog::persona_config::flows::{Group, Section, group_key, press_key, section_key};
use crate::screen_tests::rect_of;
use crate::screen_tests::window_draws::{in_window, two_windows};

/// The key of the element that holds the keyboard.
fn focused(rt: &Runtime<App>) -> Option<String> {
    element(rt, |e| e.focused).and_then(|e| e.key)
}

fn tap(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent::from(key));
    settle(rt, 3);
}

/// Every call that changes something: Prefrontal's batch, a plugin's
/// switch, an ability's grant or revoke, and the read of what an ability
/// may reach, which can ask this computer's person.
const WRITES: [Op; 6] = [
    Op::CoreAgentConfigure,
    Op::PluginAccessGrant,
    Op::PluginAccessRevoke,
    Op::AbilityAccessGrant,
    Op::AbilityAccessRevoke,
    Op::AbilityAccessChoices,
];

fn writes(calls: &Calls) -> usize {
    WRITES.iter().map(|op| sent(calls, *op).len()).sum()
}

/// A pointer event for the previous list may reach the window after a tab
/// was chosen, before the next frame replaces the list's controls.
#[test]
fn a_click_left_in_the_flow_list_cannot_change_a_draft_from_skills() {
    let (mut rt, _, calls) = window("configure");
    open_page(&mut rt);
    show_tab(&mut rt, Tab::Flows);
    let checkbox = control_key(&Item::flow("phone-template"), "check");
    let old = rect_of(&rt, &checkbox).unwrap();
    rt.update(|s, tx| pick_tab(s, Tab::Skills, tx));
    assert_eq!(shown_tab(&rt), Tab::Skills);
    crate::screen_tests::click(&mut rt, old);
    settle(&mut rt, 3);
    assert_eq!(shown_tab(&rt), Tab::Skills);
    assert_eq!(note(&rt), None, "the hidden flow was toggled");
    assert_eq!(writes(&calls), 0);
    show_tab(&mut rt, Tab::Flows);
    press_row(&mut rt, &checkbox);
    assert_eq!(note(&rt).as_deref(), Some("1 change"));
}

/// Going through every tab, by press and by key, leaves nothing for Save to
/// send, authorizes nothing and sends nothing.
#[test]
fn switching_tabs_changes_and_sends_nothing() {
    let (mut rt, _, calls) = window("configure");
    open_page(&mut rt);
    let _ = crate::gate::take_authorized();
    // This Fonso has no page about GitHub.
    for part in alfonso_core::panes::details_dialog::window::parts(false, false) {
        crate::dialog::details::tests::turn_to(&mut rt, part);
    }
    for _ in Part::ALL {
        tap(&mut rt, Key::Up);
    }
    assert!(!page_open(&rt), "the arrows went up to About");
    settle(&mut rt, 10);
    assert_eq!(note(&rt), None, "no change to count");
    let page = opened(&rt.state, crate::state::FIRST).unwrap();
    assert!(page.draft.as_ref().unwrap().changes().is_empty());
    assert!(page.opened.is_empty(), "no capability opened");
    assert_eq!(writes(&calls), 0);
    assert!(crate::gate::take_authorized().is_empty());
    assert!(rect_of(&rt, SAVE).is_none(), "nothing to save");
}

/// A change made on one tab stays while others are shown, and a tab comes
/// back scrolled where it was left. Save sends both tabs' changes in one
/// batch, the flow's as its kind, id and check, under one press.
#[test]
fn each_tab_keeps_its_changes_and_scroll_and_save_sends_them_all() {
    let (mut rt, id, calls) = window("configure");
    open_page(&mut rt);
    press_row(&mut rt, &control_key(&shell(), "check"));
    wait_for(&mut rt, "one change", |rt| {
        note(rt).as_deref() == Some("1 change")
    });
    let list = list_key(Tab::Tools);
    let [x, y, w, h] = rect_of(&rt, &list).unwrap();
    rt.wheel(x + w / 2., y + h / 2., -120.);
    settle(&mut rt, 3);
    let section = "persona-config-section-tools";
    let top = rect_of(&rt, section).unwrap()[1];
    let scrolled =
        opened(&rt.state, crate::state::FIRST).unwrap().scrolls[Tab::Tools.index()].get();
    assert!(scrolled > 0., "the Tools panel scrolled");
    show_tab(&mut rt, Tab::Flows);
    // Basal's templates, which give the flow its purpose and name its inputs.
    rt.update(|s, _| scenes::templates(s));
    wait_for(&mut rt, "the flow's purpose", |rt| text(rt, "A test flow."));
    press_row(
        &mut rt,
        &control_key(&Item::flow("phone-template"), "check"),
    );
    wait_for(&mut rt, "two changes", |rt| {
        note(rt).as_deref() == Some("2 changes")
    });
    settle(&mut rt, 3);
    let field = element(&rt, |e| {
        e.key
            .as_deref()
            .is_some_and(|key| key.starts_with("persona-config-flow-") && key.contains("-setting"))
    });
    assert!(
        field.is_none(),
        "a checked flow offers no fields for its template's inputs"
    );
    for input in ["Tone", "Limit", "When"] {
        assert!(
            !text(&rt, input),
            "the template's input {input} isn't named"
        );
    }
    show_tab(&mut rt, Tab::Abilities);
    show_tab(&mut rt, Tab::Tools);
    wait_for(&mut rt, "the Tools panel where it was", |rt| {
        rect_of(rt, section).is_some_and(|at| (at[1] - top).abs() < 0.5)
    });
    assert_eq!(note(&rt).as_deref(), Some("2 changes"));
    let _ = crate::gate::take_authorized();
    press(&mut rt, SAVE);
    wait_for(&mut rt, "the batch", |_| {
        sent(&calls, Op::CoreAgentConfigure).len() == 1
    });
    let batch = &sent(&calls, Op::CoreAgentConfigure)[0];
    assert_eq!(batch["agentId"], json!(id));
    assert_eq!(batch["expectedRevision"], json!(0));
    assert!(batch["requestKey"].is_string());
    assert_eq!(
        batch["changes"],
        json!([
            {"kind": "capability", "id": "shell.exec/v1", "checked": true},
            {"kind": "flow", "id": "phone-template", "checked": true},
        ])
    );
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1);
    assert_eq!(authorized[0].kind, "agent.configure");
    settle(&mut rt, 10);
    assert_eq!(writes(&calls), 1, "one press, one batch, nothing more");
}

/// While a tab holds the keyboard, the arrows show the tab beside it,
/// round from one end to the other, and Home and End the first and the
/// last; the tab shown takes the keyboard. Tab then goes into the shown
/// panel, never to another tab.
#[test]
fn the_strip_takes_arrows_home_and_end_and_tab_enters_the_panel() {
    let (mut rt, _, _) = window("configure");
    rt.update(cover_preview);
    settle(&mut rt, 4);
    rt.update(|_, tx| crate::ui::focus(tx, tab_key(Tab::Tools)));
    settle(&mut rt, 3);
    for (key, tab) in [
        (Key::Right, Tab::Flows),
        (Key::Right, Tab::Skills),
        (Key::Left, Tab::Flows),
        (Key::End, Tab::Skills),
        (Key::Right, Tab::Tools),
        (Key::Left, Tab::Skills),
        (Key::Home, Tab::Tools),
        (Key::Right, Tab::Flows),
    ] {
        tap(&mut rt, key.clone());
        assert_eq!(shown_tab(&rt), tab, "{key:?}");
        assert_eq!(focused(&rt), Some(tab_key(tab)), "{key:?}");
    }
    let tab = element(&rt, |e| {
        e.key.as_deref() == Some(tab_key(Tab::Flows).as_str())
    })
    .unwrap();
    assert_eq!(
        (tab.role, tab.label.as_deref()),
        ("tab", Some("Automations"))
    );
    tap(&mut rt, Key::Tab);
    let now = focused(&rt).expect("the keyboard is in the page");
    assert!(
        !Tab::ALL.iter().any(|tab| tab_key(*tab) == now),
        "Tab left the strip: {now}"
    );
    let [x, y, w, h] = rect_of(&rt, &list_key(Tab::Flows)).unwrap();
    let [cx, cy, _, _] = rect_of(&rt, &now).unwrap();
    assert!(
        cx >= x && cx <= x + w && cy >= y && cy <= y + h,
        "{now} is in the Flows panel"
    );
}

#[test]
fn tools_and_plugins_tab_through_the_rows_before_discard_and_save() {
    let scene = crate::screen_tests::buttons::scene;
    let mut rt = scene("details-rest", (1440., 900.));
    let tool = Item::capability("code.read/v1");
    rt.update(|s, _| {
        let mut read = scenes::sample("fresh");
        read.listed
            .capabilities
            .retain(|row| row.tag == "code.read/v1");
        read.listed.capabilities[0]
            .candidates
            .retain(|id| id == "fixture-read");
        read.other = None;
        scenes::page_with(s, read, false);
        let draft = scenes::opened(s).draft.as_mut().unwrap();
        assert!(draft.toggle_tool("code.read/v1", "outline"));
    });
    let tool_stops = [
        // What the page is about, before its first row.
        "persona-config-tools-about-sign".into(),
        control_key(&tool, "check"),
        control_key(&tool, "delivery"),
        control_key(&tool, "open"),
        "details-discard".into(),
        SAVE.into(),
    ];
    tab_through(&mut rt, Tab::Tools, &tool_stops);

    let mut rt = scene("persona-config-plugins-on", (1440., 900.));
    let drive = "@cortexkit/plugin-drive";
    let notion = "@cortexkit/plugin-notion";
    // Those that are on when the page opens stand first, and keep their place.
    let plugin_stops = [
        one_list::ADD.to_owned(),
        plugin_key(notion, "check"),
        plugin_key(notion, "more"),
        plugin_key(drive, "check"),
        plugin_key(drive, "more"),
    ];
    tab_through(&mut rt, Tab::Abilities, &plugin_stops);
}

fn tab_through(rt: &mut Runtime<App>, tab: Tab, stops: &[String]) {
    wait_for(rt, "the first row and enabled Save", |rt| {
        rect_of(rt, &stops[0]).is_some()
            && element(rt, |e| {
                e.key.as_deref() == Some(SAVE) && e.focusable && !e.disabled
            })
            .is_some()
    });
    let shows = control_of(rt, tab);
    let to = shows.clone();
    rt.update(move |_, tx| crate::ui::focus(tx, to));
    settle(rt, 1);
    assert_eq!(focused(rt), Some(shows));
    for stop in stops {
        tap(rt, Key::Tab);
        let held = element(rt, |e| e.focused && !e.exiting).expect("a Tab stop");
        // The three delivery choices are one stop; the focused segment has
        // the same local key in every row, so identify it by its group.
        let key = if held.role == "radio" {
            element(rt, |e| {
                e.role == "radiogroup" && held.path.starts_with(&format!("{}/", e.path))
            })
            .and_then(|e| e.key)
        } else {
            held.key
        };
        assert_eq!(key.as_ref(), Some(stop), "{tab:?}: Tab must reach {stop}");
    }
}

/// The pinned `after_changes` read with synthetic marks of how its flows
/// run: one set up to run by itself and one started when needed.
fn marked_after_changes() -> Value {
    let mut reply = scenes::case("after_changes")["reply"].clone();
    for flow in reply["result"]["flows"].as_array_mut().unwrap() {
        match flow["package"].as_str() {
            Some("board-tidy") => flow["runs"] = json!("automatic"),
            Some("phone-template") => flow["runs"] = json!("on_demand"),
            _ => {}
        }
    }
    reply
}

/// A catalog flow available on this computer but not in the persona. The
/// service can record its selection before Automations has finished setup.
fn save_catalog_flow(mixed: bool) -> (Runtime<App>, Calls) {
    let (mut rt, agent, calls) = window("configure");
    open_page(&mut rt);
    let mut read = scenes::case("fresh")["reply"].clone();
    let mut flow = scenes::case("after_catalog_install")["reply"]["result"]["flows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|flow| flow["package"] == "@example/hello-flow")
        .unwrap()
        .clone();
    flow["checked"] = json!(false);
    read["result"]["other"]["flows"]
        .as_array_mut()
        .unwrap()
        .push(flow);
    let seen = calls.clone();
    rt.update(move |s, _| {
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            if op != Op::CoreAgentConfigure {
                return default_reply(&seen, op, params);
            }
            seen.borrow_mut().push((op, params));
            let code = if mixed {
                "flow_change_must_be_alone"
            } else {
                "flow_change_unconfirmed"
            };
            let mut error = subc_protocol::ErrorBody::new(code, "untranslated service message");
            if !mixed {
                error.detail = Some(json!({"retryable":true}));
            }
            Err(subc_client_rs::CallError::Module(error))
        }));
        super::flows::reread(s, &agent, read);
    });
    if mixed {
        press_row(&mut rt, &control_key(&shell(), "check"));
    }
    show_tab(&mut rt, Tab::Flows);
    let key = control_key(&Item::flow("@example/hello-flow"), "check");
    wait_for(&mut rt, "the available catalog flow", |rt| {
        rect_of(rt, &key).is_some()
    });
    press_row(&mut rt, &key);
    wait_for(&mut rt, "the changed flow", |rt| {
        note(rt).as_deref() == Some(if mixed { "2 changes" } else { "1 change" })
    });
    press(&mut rt, SAVE);
    wait_for(&mut rt, "the answer", |rt| {
        !sent(&calls, Op::CoreAgentConfigure).is_empty()
            && opened(&rt.state, crate::state::FIRST).is_some_and(|o| !o.save.sending())
    });
    settle(&mut rt, 10);
    assert_eq!(sent(&calls, Op::CoreAgentConfigure).len(), 1);
    (rt, calls)
}

#[test]
fn a_catalog_flow_awaiting_setup_checks_the_same_request_only_on_save() {
    let (mut rt, calls) = save_catalog_flow(false);
    assert_eq!(
        note(&rt).as_deref(),
        Some("Turning this automation on is still waiting for setup. Press Save again to check.")
    );
    // A separate press, not the second click of a double click.
    rt.frame(1.);
    assert_eq!(sent(&calls, Op::CoreAgentConfigure).len(), 1);
    press(&mut rt, SAVE);
    wait_for(&mut rt, "the second Save", |_| {
        sent(&calls, Op::CoreAgentConfigure).len() == 2
    });
    let attempts = sent(&calls, Op::CoreAgentConfigure);
    assert_eq!(
        attempts[0]["changes"],
        json!([{"kind":"flow","id":"@example/hello-flow","checked":true}])
    );
    assert!(
        attempts[0]["requestKey"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
    );
    assert_eq!(attempts[1], attempts[0]);
}

#[test]
fn a_catalog_flow_refused_in_a_batch_explains_why_without_splitting_the_save() {
    let (rt, calls) = save_catalog_flow(true);
    assert_eq!(
        sent(&calls, Op::CoreAgentConfigure)[0]["changes"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        note(&rt).as_deref(),
        Some("Save this automation separately from other changes.")
    );
}

/// A read from before flows were marked groups no kind under Available. A
/// newer read, with marks, lands under the tab shown, its marked kind in
/// On demand, and keeps the change made on another tab; the inputs it
/// holds for a flow show nowhere, and Save makes the change against the
/// newer revision.
#[test]
fn a_newer_read_lands_under_the_shown_tab_and_keeps_the_changes() {
    let (mut rt, id, calls) = window("configure");
    open_page(&mut rt);
    press_row(&mut rt, &control_key(&shell(), "check"));
    show_tab(&mut rt, Tab::Flows);
    rt.update(|s, _| scenes::templates(s));
    let heading =
        |rt: &Runtime<App>, key: &str| element(rt, |e| e.key.as_deref() == Some(key)).is_some();
    // The Flows tab's groups: the read before marks has no kind to group,
    // its flows either another choice or one this computer can't serve.
    let on_demand = press_key(&group_key(Group::OnDemand));
    assert!(heading(&rt, &press_key(&section_key(Section::Available))));
    assert!(heading(&rt, &press_key(&section_key(Section::Unavailable))));
    assert!(!heading(&rt, &on_demand));
    let newer = marked_after_changes();
    let agent = id.clone();
    rt.update(move |s, _| super::flows::reread(s, &agent, newer));
    wait_for(&mut rt, "the marked flows", |rt| heading(rt, &on_demand));
    assert_eq!(shown_tab(&rt), Tab::Flows);
    assert!(
        heading(&rt, &control_key(&Item::flow("remind-at"), "check")),
        "remind-at, which this computer can't serve, stays in sight"
    );
    assert!(!text(&rt, "short"), "a flow's saved inputs aren't shown");
    assert!(!text(&rt, "Tone"), "nor are they named");
    assert_eq!(note(&rt).as_deref(), Some("1 change"));
    press(&mut rt, SAVE);
    wait_for(&mut rt, "the batch", |_| {
        sent(&calls, Op::CoreAgentConfigure).len() == 1
    });
    let batch = &sent(&calls, Op::CoreAgentConfigure)[0];
    assert_eq!(batch["expectedRevision"], json!(1));
    assert_eq!(
        batch["changes"],
        json!([{"kind": "capability", "id": "shell.exec/v1", "checked": true}])
    );
}

/// The page as the hire form's preview opens it, over the window's dialog.
fn cover_preview(s: &mut App, tx: &mut rune::Tx) {
    let page = Opened::preview(
        "Synthetic hire",
        Some("Synthetic".into()),
        scenes::sample("fresh"),
    );
    cover(s, page, "back", tx);
}

/// The hire form's preview has only Tools, Flows and Skills, and the keys
/// go round those three.
#[test]
fn the_hire_forms_preview_has_three_tabs() {
    let (mut rt, _, calls) = window("configure");
    rt.update(cover_preview);
    settle(&mut rt, 4);
    for tab in Tab::ALL {
        let drawn = rect_of(&rt, &tab_key(tab)).is_some();
        assert_eq!(
            drawn,
            matches!(tab, Tab::Tools | Tab::Flows | Tab::Skills),
            "{tab:?}"
        );
    }
    assert_eq!(shown_tab(&rt), Tab::Tools);
    rt.update(|_, tx| crate::ui::focus(tx, tab_key(Tab::Tools)));
    settle(&mut rt, 3);
    for (key, tab) in [
        (Key::End, Tab::Skills),
        (Key::Right, Tab::Tools),
        (Key::Left, Tab::Skills),
        (Key::Left, Tab::Flows),
        (Key::Home, Tab::Tools),
    ] {
        tap(&mut rt, key.clone());
        assert_eq!(shown_tab(&rt), tab, "{key:?}");
        assert_eq!(focused(&rt), Some(tab_key(tab)), "{key:?}");
    }
    tap(&mut rt, Key::Right);
    assert!(rect_of(&rt, &press_key(&section_key(Section::Available))).is_some());
    assert_eq!(writes(&calls), 0);
}

/// The tab shown in the window `which`.
fn tab_in(rt: &Runtime<App>, which: Option<&str>) -> Tab {
    opened(&rt.state, which).expect("the page is open").tab
}

/// Two windows, each with the page: each shows its own tab and keeps its
/// own keyboard.
#[test]
fn each_window_keeps_its_own_tab_and_keyboard() {
    let (mut rt, b) = two_windows();
    rt.update(cover_preview);
    in_window(&mut rt, &b, cover_preview);
    settle(&mut rt, 4);
    rt.update(|s, tx| pick_tab(s, Tab::Skills, tx));
    settle(&mut rt, 4);
    in_window(&mut rt, &b, |_, tx| {
        crate::ui::focus(tx, tab_key(Tab::Tools))
    });
    rt.with_window(&b, |window| {
        settle(window, 3);
        window.key(KeyEvent::from(Key::Right));
        settle(window, 3);
    })
    .unwrap();
    settle(&mut rt, 3);
    assert_eq!(tab_in(&rt, None), Tab::Skills);
    assert_eq!(tab_in(&rt, Some(b.as_str())), Tab::Flows);
    assert_eq!(focused(&rt), Some(tab_key(Tab::Skills)));
    let in_b = rt.with_window(&b, |window| focused(window)).unwrap();
    assert_eq!(in_b, Some(tab_key(Tab::Flows)));
}

/// Picks `to` with no frame drawn after, then clicks where `key` was drawn
/// on the tab shown before: the press reaches the control of a tab that is
/// no longer shown.
fn click_after_picking(rt: &mut Runtime<App>, key: &str, to: Tab) {
    let old = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    rt.update(|s, tx| pick_tab(s, to, tx));
    assert_eq!(shown_tab(rt), to);
    crate::screen_tests::click(rt, old);
    settle(rt, 3);
    assert_eq!(shown_tab(rt), to, "{key}: the tab stays");
}

fn menu_open(rt: &Runtime<App>) -> bool {
    rt.state.windows.first().menu.is_some()
}

/// None of the Tools tab's controls acts once another tab is picked: not a
/// check, the arrow that lists a capability's tools, the picker of the
/// module that serves it, nor Direct, Pinned and Search. With Tools shown
/// again, each acts as before.
#[test]
fn the_tools_controls_act_only_while_tools_is_shown() {
    use alfonso_core::wire::agent_configuration::Delivery;
    let (mut rt, _, calls) = window("configure");
    open_page(&mut rt);
    let read = Item::capability("code.read/v1");
    let controls = [
        control_key(&shell(), "check"),
        control_key(&read, "open"),
        control_key(&read, "served"),
        control_key(&read, "delivery"),
    ];
    for key in &controls {
        show_tab(&mut rt, Tab::Tools);
        reveal(&mut rt, key);
        click_after_picking(&mut rt, key, Tab::Flows);
        assert_eq!(note(&rt), None, "{key} changed a hidden tab");
        assert!(!menu_open(&rt), "{key} opened a menu");
        let page = opened(&rt.state, crate::state::FIRST).expect("the page stays open");
        assert!(page.opened.is_empty(), "{key} opened a hidden capability");
    }
    assert_eq!(writes(&calls), 0);
    show_tab(&mut rt, Tab::Tools);
    press_row(&mut rt, &controls[0]);
    wait_for(&mut rt, "the checked row", |rt| {
        note(rt).as_deref() == Some("1 change")
    });
    press_row(&mut rt, &controls[1]);
    wait_for(&mut rt, "the capability's tools", |rt| {
        rect_of(rt, &tool_key(&read, "outline")).is_some()
    });
    press_row(&mut rt, &controls[2]);
    wait_for(&mut rt, "the modules' menu", menu_open);
    tap(&mut rt, Key::Escape);
    wait_for(&mut rt, "the menu closed", |rt| !menu_open(rt));
    // The middle of Direct, Pinned and Search is Pinned.
    press_row(&mut rt, &controls[3]);
    wait_for(&mut rt, "Pinned picked", |rt| {
        opened(&rt.state, crate::state::FIRST)
            .and_then(|page| page.draft.as_ref())
            .is_some_and(|draft| {
                draft
                    .changes()
                    .iter()
                    .any(|change| change.id == read.id && change.delivery == Some(Delivery::Pinned))
            })
    });
}

/// A plugin's switch and its way to the Catalog, and an ability's switch,
/// act only while their page is shown.
#[test]
fn the_plugin_and_ability_controls_act_only_while_their_page_is_shown() {
    const DRIVE: &str = "@cortexkit/plugin-drive";
    const NOTION: &str = "@cortexkit/plugin-notion";
    let (mut rt, _, calls) = window("configure");
    open_page(&mut rt);
    show_tab(&mut rt, Tab::Abilities);
    wait_for(&mut rt, "the plugins' rows", |rt| {
        rect_of(rt, &plugin_key(NOTION, "more")).is_some()
    });
    press(&mut rt, &plugin_key(NOTION, "more"));
    for key in [plugin_key(DRIVE, "check"), plugin_key(NOTION, "open")] {
        show_tab(&mut rt, Tab::Abilities);
        wait_for(&mut rt, "the plugins' rows", |rt| {
            rect_of(rt, &key).is_some()
        });
        reveal(&mut rt, &key);
        click_after_picking(&mut rt, &key, Tab::Skills);
        assert_eq!(note(&rt), None, "{key} changed a hidden tab");
        assert!(page_open(&rt), "{key} left the page for the Catalog");
    }
    let calendar = ability_key(ability_scenes::CALENDAR, "check");
    show_tab(&mut rt, Tab::Abilities);
    wait_for(&mut rt, "the abilities' rows", |rt| {
        rect_of(rt, &calendar).is_some()
    });
    reveal(&mut rt, &calendar);
    click_after_picking(&mut rt, &calendar, Tab::Skills);
    assert_eq!(note(&rt), None, "the hidden ability was ticked");
    settle(&mut rt, 5);
    assert_eq!(writes(&calls), 0, "nothing read or sent for it");
    show_tab(&mut rt, Tab::Abilities);
    press_row(&mut rt, &plugin_key(DRIVE, "check"));
    wait_for(&mut rt, "the switched plugin", |rt| {
        note(rt).as_deref() == Some("1 change")
    });
}

/// The page with the scene `name` in a window `size` points big.
fn scene_window(name: &str, size: (f32, f32)) -> Runtime<App> {
    let mut rt = crate::screen_tests::window_of(size);
    let show = crate::scene_table::picture_scenes()
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap_or_else(|| panic!("no scene {name}"))
        .1;
    rt.update(|s, _| show(s));
    settle(&mut rt, 8);
    rt
}

/// The page's own surface, which a screen reader calls by its title.
fn page_height(rt: &Runtime<App>) -> f32 {
    element(rt, |e| {
        e.role == "dialog"
            && e.label
                .as_deref()
                .is_some_and(|label| label.ends_with(" is made of"))
    })
    .expect("the page's surface")
    .rect[3]
}

/// Before a hire, on a large display the page stands no taller than its height
/// bound, on every tab; in a short window it keeps the frame's own smaller bound. Either way
/// the long list scrolls in its panel while the head, the tabs and the foot
/// stay where they are.
#[test]
fn the_page_keeps_its_height_bound_and_its_long_list_scrolls() {
    for (size, capped) in [((1728., 1080.), true), ((980., 640.), false)] {
        let mut rt = scene_window("persona-config-new", size);
        let tall = page_height(&rt);
        if capped {
            assert!((tall - 820.).abs() < 1., "{size:?}: {tall} pt tall");
        } else {
            assert!(
                tall < 820. && tall <= size.1 - 32. + 0.5,
                "{size:?}: {tall}"
            );
        }
        rt.update(|s, tx| pick_tab(s, Tab::Skills, tx));
        settle(&mut rt, 3);
        assert!(
            (page_height(&rt) - tall).abs() < 0.5,
            "{size:?}: one height"
        );
        rt.update(|s, tx| pick_tab(s, Tab::Tools, tx));
        settle(&mut rt, 3);
        let strip = rect_of(&rt, TABS).expect("the strip");
        let section = "persona-config-section-tools";
        let top = rect_of(&rt, section).expect("the persona's tools")[1];
        let [x, y, w, h] = rect_of(&rt, &list_key(Tab::Tools)).unwrap();
        rt.wheel(x + w / 2., y + h / 2., -200.);
        settle(&mut rt, 3);
        assert!(
            rect_of(&rt, section).unwrap()[1] < top - 100.,
            "{size:?}: the long list scrolls"
        );
        assert_eq!(rect_of(&rt, TABS), Some(strip), "{size:?}: the strip stays");
        assert!((page_height(&rt) - tall).abs() < 0.5);
    }
}
