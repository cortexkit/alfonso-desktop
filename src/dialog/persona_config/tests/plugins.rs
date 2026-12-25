//! The Plugins tab in a window: Service Connections' pinned list read
//! as the page opens, a switch that only changes the draft, and Save
//! sending one grant or revoke per switched plugin, under the one operation
//! its press authorized, never again on its own.

use alfonso_core::panes::persona_config::plugins::{self as plugin_rules, SAVE_KIND};
use alfonso_core::wire::Op;
use rune::{Key, KeyEvent, Runtime};
use serde_json::{Value, json};

use super::*;
use crate::dialog::details::tests::{Calls, default_reply, element, sent, show, text};
use crate::screen_tests::settle;

mod local_servers;

const DRIVE: &str = "@cortexkit/plugin-drive";
const NOTION: &str = "@cortexkit/plugin-notion";

fn sample(file: &str, case: &str) -> Value {
    let set: Value = serde_json::from_str(match file {
        "switch" => include_str!("../../../../fixtures/plugin-access-v1.8/switch.json"),
        "confirmation" => {
            include_str!(
                "../../../../fixtures/plugin-access-v1.8/switch-confirmation-refusals.json"
            )
        }
        other => panic!("no sample set {other}"),
    })
    .expect("a pinned sample set");
    set[case].clone()
}

/// The details of the sample Alfonso, open, with Prefrontal answering a
/// save with `configure`'s sample reply, Service Connections answering its
/// list with `list` and each switch with `switch`.
fn window(configure: &'static str, list: Value, switch: Value) -> (Runtime<App>, String, Calls) {
    let (mut rt, id, calls) = crate::dialog::details::tests::window();
    let seen = calls.clone();
    rt.update(|s, _| {
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            let reply = match op {
                Op::CoreAgentConfigure => scenes::case(configure)["reply"].clone(),
                Op::PluginAccessList => list.clone(),
                Op::PluginAccessGrant | Op::PluginAccessRevoke => switch.clone(),
                _ => return default_reply(&seen, op, params),
            };
            seen.borrow_mut().push((op, params));
            if reply.get("code").is_some() {
                return Err(subc_client_rs::CallError::Module(
                    serde_json::from_value(reply).expect("a recorded refusal"),
                ));
            }
            Ok(reply.to_string().into_bytes())
        }));
    });
    show(&mut rt, &id);
    (rt, id, calls)
}

/// Draws frames until `done` holds, failing after a second's worth.
fn wait_for(rt: &mut Runtime<App>, what: &str, done: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..60 {
        if done(rt) {
            return;
        }
        settle(rt, 1);
    }
    panic!("waited in vain for {what}");
}

fn page_open(rt: &Runtime<App>) -> bool {
    matches!(
        &*rt.state.windows.first().dialog,
        Some(Dialog::PersonaConfig(_))
    )
}

/// Opens the page from the Made of row, once the row has counted the read,
/// shows its Plugins tab and waits for the plugins' rows.
fn open_page(rt: &mut Runtime<App>) {
    wait_for(rt, "the Made of row's count", |rt| {
        text(rt, super::FRESH_MADE_OF)
    });
    crate::dialog::details::tests::press(rt, crate::dialog::details::MADE_OF);
    wait_for(rt, "the page's tabs", |rt| {
        page_open(rt)
            && element(rt, |e| {
                e.key.as_deref() == Some(tab_key(Tab::Plugins).as_str())
            })
            .is_some()
    });
    crate::dialog::details::tests::press(rt, &tab_key(Tab::Plugins));
    wait_for(rt, "the page's plugins", |rt| {
        element(rt, |e| e.key.as_deref() == Some("persona-config-plugins")).is_some()
    });
}

fn note(rt: &Runtime<App>) -> Option<String> {
    element(rt, |e| e.key.as_deref() == Some("persona-config-note")).and_then(|e| e.text)
}

/// Gives the keyboard to the control `key` and presses `with` on it.
fn key_on(rt: &mut Runtime<App>, key: String, with: Key) {
    rt.update(move |_, tx| crate::ui::focus(tx, key));
    settle(rt, 3);
    rt.key(KeyEvent::from(with));
    settle(rt, 3);
}

/// Space on a plugin's switch, which holds the keyboard.
fn switch(rt: &mut Runtime<App>, package: &str) {
    key_on(rt, plugin_key(package, "check"), Key::Text(" ".into()));
}

fn switches_sent(calls: &Calls) -> usize {
    sent(calls, Op::PluginAccessGrant).len() + sent(calls, Op::PluginAccessRevoke).len()
}

/// Opening the page lists the plugins installed on this computer, by the
/// Alfonso's id alone, and shows each with its switch.
#[test]
fn opening_the_page_lists_the_installed_plugins() {
    let (mut rt, id, calls) = window(
        "configure",
        scenes::plugins_reply("granted"),
        sample("switch", "grant"),
    );
    open_page(&mut rt);
    assert_eq!(
        sent(&calls, Op::PluginAccessList),
        [json!({"agent_id": id})]
    );
    assert!(text(&rt, rules::ON_THIS_COMPUTER));
    assert!(text(&rt, "1 of 2 on"));
    // With no catalog read, a title is the package's short name.
    assert!(text(&rt, "plugin-drive") && text(&rt, "plugin-notion"));
    let check = element(&rt, |e| {
        e.key.as_deref() == Some(plugin_key(NOTION, "check").as_str())
    })
    .expect("Notion's switch");
    assert_eq!(check.role, "checkbox");
    assert_eq!(check.label.as_deref(), Some("plugin-notion"));
    assert!(check.focusable, "Tab reaches a switch");
}

/// Switching a plugin on only changes the draft. One press on Save
/// authorizes exactly one grant and sends it once; nothing else changed, so
/// Prefrontal gets no batch. Granted, the page closes.
#[test]
fn save_grants_a_plugin_switched_on_once() {
    let (mut rt, id, calls) = window(
        "configure",
        scenes::plugins_reply("granted"),
        sample("switch", "grant"),
    );
    open_page(&mut rt);
    switch(&mut rt, DRIVE);
    wait_for(&mut rt, "one change", |rt| {
        note(rt).as_deref() == Some("1 change")
    });
    assert!(text(&rt, &plugin_rules::confirm_note("plugin-drive")));
    assert!(text(&rt, "2 of 2 on"));
    assert_eq!(switches_sent(&calls), 0, "switching sends nothing");
    let _ = crate::gate::take_authorized();
    crate::dialog::details::tests::press(&mut rt, SAVE);
    wait_for(&mut rt, "the details again", |rt| {
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Details(_)))
    });
    assert_eq!(
        sent(&calls, Op::PluginAccessGrant),
        [json!({"agent_id": id, "package": DRIVE})]
    );
    assert!(sent(&calls, Op::PluginAccessRevoke).is_empty());
    assert!(sent(&calls, Op::CoreAgentConfigure).is_empty());
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1);
    assert_eq!(
        (authorized[0].kind, authorized[0].target.as_str()),
        (SAVE_KIND, id.as_str())
    );
    assert_eq!(
        serde_json::from_str::<Value>(&authorized[0].choice).unwrap(),
        json!([{"method": "plugin_access.grant", "params": {"agent_id": id, "package": DRIVE}}])
    );
}

/// A declined check leaves the plugin off and says so on its row. The app
/// asks no second time on its own, and reads the list again.
#[test]
fn a_declined_check_leaves_the_plugin_off_and_says_so() {
    let declined = sample("confirmation", "operator_declined");
    let (mut rt, _, calls) = window("configure", scenes::plugins_reply("granted"), declined);
    open_page(&mut rt);
    switch(&mut rt, DRIVE);
    crate::dialog::details::tests::press(&mut rt, SAVE);
    wait_for(&mut rt, "the row's refusal", |rt| {
        text(rt, "Not confirmed, so plugin-drive stays off.")
    });
    settle(&mut rt, 30);
    assert!(page_open(&rt), "a refusal leaves the page open");
    assert_eq!(
        switches_sent(&calls),
        1,
        "a declined check is never asked again by the app"
    );
    assert_eq!(note(&rt), None, "the plugin is off as it was: no change");
    assert!(text(&rt, "1 of 2 on"));
    wait_for(&mut rt, "the list read again", |_| {
        sent(&calls, Op::PluginAccessList).len() == 2
    });
}

/// With a change for Prefrontal as well, one press authorizes both calls,
/// batch first. The batch saved and the plugin's check declined: the save
/// stands, the page stays open on the plugin's refusal, and what the
/// Alfonso is made of is read again.
#[test]
fn a_declined_plugin_leaves_the_rest_of_the_save_standing() {
    let declined = sample("confirmation", "operator_declined");
    let (mut rt, id, calls) = window("configure", scenes::plugins_reply("granted"), declined);
    open_page(&mut rt);
    super::show_tab(&mut rt, Tab::Tools);
    super::press_row(
        &mut rt,
        &control_key(&Item::capability("shell.exec/v1"), "check"),
    );
    super::show_tab(&mut rt, Tab::Plugins);
    switch(&mut rt, DRIVE);
    wait_for(&mut rt, "two changes", |rt| {
        note(rt).as_deref() == Some("2 changes")
    });
    let _ = crate::gate::take_authorized();
    let reads = sent(&calls, Op::CoreAgentConfiguration).len();
    crate::dialog::details::tests::press(&mut rt, SAVE);
    wait_for(&mut rt, "the row's refusal", |rt| {
        text(rt, "Not confirmed, so plugin-drive stays off.")
    });
    assert_eq!(sent(&calls, Op::CoreAgentConfigure).len(), 1);
    assert_eq!(switches_sent(&calls), 1);
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1, "one press, one authorization");
    let calls_named: Value = serde_json::from_str(&authorized[0].choice).unwrap();
    assert_eq!(calls_named[0]["method"], "agent.configure");
    assert_eq!(
        calls_named[1],
        json!({"method": "plugin_access.grant", "params": {"agent_id": id, "package": DRIVE}})
    );
    assert!(page_open(&rt));
    wait_for(&mut rt, "the configuration read again", |_| {
        sent(&calls, Op::CoreAgentConfiguration).len() == reads + 1
    });
}

/// Turning a plugin off sends a revoke without a separate prompt in the app.
#[test]
fn save_revokes_a_plugin_switched_off() {
    let (mut rt, id, calls) = window(
        "configure",
        scenes::plugins_reply("granted"),
        sample("switch", "revoke"),
    );
    open_page(&mut rt);
    switch(&mut rt, NOTION);
    wait_for(&mut rt, "one change", |rt| {
        note(rt).as_deref() == Some("1 change")
    });
    assert!(!text(&rt, &plugin_rules::confirm_note("plugin-notion")));
    crate::dialog::details::tests::press(&mut rt, SAVE);
    wait_for(&mut rt, "the details again", |rt| !page_open(rt));
    assert_eq!(
        sent(&calls, Op::PluginAccessRevoke),
        [json!({"agent_id": id, "package": NOTION})]
    );
    assert!(sent(&calls, Op::PluginAccessGrant).is_empty());
}

/// A window a script drives switches nothing and sends nothing.
#[test]
fn a_look_only_window_sends_no_switch() {
    let (mut rt, _, calls) = window(
        "configure",
        scenes::plugins_reply("granted"),
        sample("switch", "grant"),
    );
    open_page(&mut rt);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    switch(&mut rt, DRIVE);
    crate::dialog::details::tests::press(&mut rt, SAVE);
    settle(&mut rt, 10);
    assert_eq!(switches_sent(&calls), 0);
    assert!(page_open(&rt));
}

/// With no plugin installed, the tab says so beside the button that opens
/// the Catalog, with no heading or count.
#[test]
fn with_none_installed_the_section_opens_the_catalog() {
    let (mut rt, _, _) = window(
        "configure",
        scenes::plugins_reply("empty"),
        sample("switch", "grant"),
    );
    open_page(&mut rt);
    wait_for(&mut rt, "the empty list's words", |rt| {
        text(rt, plugin_rules::NONE_INSTALLED)
    });
    assert!(
        !text(&rt, rules::ON_THIS_COMPUTER),
        "no heading without plugins"
    );
    key_on(&mut rt, PLUGINS_CATALOG.into(), Key::Enter);
    wait_for(&mut rt, "the Catalog", |rt| {
        rt.state.windows.first().dialog.is_none()
            && rt
                .state
                .shown_panes(crate::state::FIRST)
                .iter()
                .any(|(_, component)| matches!(component, crate::views::Component::Catalog))
    });
}

/// A plugin's arrow opens it in the Catalog, picked, from the keyboard too.
#[test]
fn a_plugins_arrow_opens_it_in_the_catalog() {
    let (mut rt, _, _) = window(
        "configure",
        scenes::plugins_reply("granted"),
        sample("switch", "grant"),
    );
    open_page(&mut rt);
    let arrow = element(&rt, |e| {
        e.key.as_deref() == Some(plugin_key(NOTION, "open").as_str())
    })
    .expect("Notion's arrow");
    assert_eq!(arrow.role, "button");
    assert_eq!(
        arrow.label.as_deref(),
        Some("Open plugin-notion in the Catalog")
    );
    key_on(&mut rt, plugin_key(NOTION, "open"), Key::Enter);
    wait_for(&mut rt, "Notion picked in the Catalog", |rt| {
        let own = &rt.state.windows.first().panes.catalog;
        rt.state.windows.first().dialog.is_none()
            && own.pick == Some(alfonso_core::panes::catalog::Pick::Package(NOTION.into()))
    });
}

/// An Alfonso read from another computer has that computer's plugins,
/// which this computer's list doesn't tell: the section says it isn't read,
/// offers no switch, and this computer is asked no more.
#[test]
fn an_alfonso_read_elsewhere_shows_its_plugins_unread() {
    const WORKSHOP: &str = "workshop-fingerprint";
    const WORKSHOP_BOX: &str = "0123456789abcdef0123456789abcdef";
    let (mut rt, id, calls) = window(
        "configure",
        scenes::plugins_reply("granted"),
        sample("switch", "grant"),
    );
    open_page(&mut rt);
    wait_for(&mut rt, "the plugins' rows", |rt| text(rt, "1 of 2 on"));
    let moved = id.clone();
    rt.update(move |s, _| {
        s.data
            .links
            .stand_in(&[(WORKSHOP, WORKSHOP_BOX)], [(WORKSHOP.to_owned(), None)]);
        let place = crate::source::reach::tests::elsewhere(&moved, WORKSHOP_BOX, "Workshop");
        s.data.places.by_agent.insert(moved.clone(), place);
        s.data.decide_for_test(&moved);
    });
    wait_for(&mut rt, "the section unread", |rt| {
        !text(rt, "1 of 2 on")
            && element(rt, |e| {
                e.key.as_deref() == Some("persona-config-plugins-unread")
            })
            .is_some()
    });
    assert!(
        element(&rt, |e| e.key.as_deref()
            == Some(plugin_key(DRIVE, "check").as_str()))
        .is_none(),
        "no switch for another computer's plugin"
    );
    // What opening the page again makes due.
    rt.update(|s, _| source::read_page_again(&mut s.data, &id));
    settle(&mut rt, 10);
    assert_eq!(
        sent(&calls, Op::PluginAccessList).len(),
        1,
        "no list read for a Fonso elsewhere"
    );
}

/// The open page wants the catalog's list, as a memory pack picker does: a
/// plugin's row takes its description and counts from it.
#[test]
fn the_open_page_reads_the_catalog_for_its_rows_words() {
    use std::sync::{Arc, Mutex};

    use alfonso_core::wire::cloud_catalog::{Get, Reply};

    let browse: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/catalog-browse-v1/browse.json"
    ))
    .unwrap();
    let page = Reply {
        status: 200,
        etag: None,
        body: browse["complete"]["body"]
            .as_str()
            .expect("the recorded page")
            .as_bytes()
            .to_vec(),
    };
    let list = json!({"result": {"plugins": [
        {"package": "@cortexkit/plugin-sample", "state": "none"},
    ]}});
    let (mut rt, _, _) = window("configure", list, sample("switch", "grant"));
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&asked);
    rt.update(move |s, _| {
        crate::shown::Shown::quiet(&mut s.data.cloud_catalog).fetch =
            Some(Arc::new(move |get: Get| {
                seen.lock().unwrap().push(get.path().to_owned());
                Ok(page.clone())
            }));
    });
    open_page(&mut rt);
    wait_for(&mut rt, "the catalog's words for the plugin", |rt| {
        text(rt, "A plugin with a connector. Reads 2 \u{b7} Changes 0")
    });
    assert!(text(&rt, "plugin-sample"), "the title is its short name");
    assert!(
        asked
            .lock()
            .unwrap()
            .iter()
            .any(|path| path == "/v1/browse"),
        "the catalog's list was read"
    );
}

/// Open the Catalog is a compact plain command in the Ask dialog's flat
/// style, whole and in sight beside its words at every reference window
/// size. Under the pointer and while held only its fill changes; a click
/// opens the Catalog, as Return does, and leaves the keyboard where it was.
#[test]
fn open_the_catalog_is_a_compact_plain_command_a_click_presses() {
    use crate::screen_tests::buttons::{COMPACT, assert_flat, command, scene, words_of};
    use crate::ui::action::{self, Size, Weight};

    let width = |rt: &Runtime<App>| {
        let palette = &rt.state.palette;
        let words = plugin_rules::OPEN_CATALOG;
        let max = crate::ui::scale::ACTION_MAX_WIDTH;
        action::draw(palette, words, Weight::Plain, Size::Compact, None, max).1
    };
    for size in [(980., 640.), (1280., 800.), (1728., 1080.)] {
        let mut rt = scene("persona-config-plugins-none", size);
        assert_flat(&mut rt, PLUGINS_CATALOG, Weight::Plain, COMPACT);
        let button = command(&mut rt, PLUGINS_CATALOG);
        assert_eq!(button.rect[2], width(&rt), "{size:?}: width");
        assert_eq!(button.label.as_deref(), Some(plugin_rules::OPEN_CATALOG));
        assert_eq!(
            words_of(&rt, PLUGINS_CATALOG).text.as_deref(),
            Some(plugin_rules::OPEN_CATALOG)
        );
    }

    let (mut rt, _, _) = window(
        "configure",
        scenes::plugins_reply("empty"),
        sample("switch", "grant"),
    );
    open_page(&mut rt);
    wait_for(&mut rt, "the empty list's words", |rt| {
        text(rt, plugin_rules::NONE_INSTALLED)
    });
    let [x, y, w, h] = command(&mut rt, PLUGINS_CATALOG).rect;
    let (cx, cy) = (x + w / 2., y + h / 2.);
    rt.pointer_move(cx, cy);
    rt.pointer_down(cx, cy);
    settle(&mut rt, 2);
    assert!(
        !command(&mut rt, PLUGINS_CATALOG).focused,
        "a click took the keyboard"
    );
    rt.pointer_up(cx, cy);
    wait_for(&mut rt, "the Catalog", |rt| {
        rt.state.windows.first().dialog.is_none()
            && rt
                .state
                .shown_panes(crate::state::FIRST)
                .iter()
                .any(|(_, component)| matches!(component, crate::views::Component::Catalog))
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

/// Where Drive's row, its switch and its title, which reads `title`, are
/// drawn, on this computer's list or a paired computer's.
fn drive_row(rt: &Runtime<App>, title: &str) -> [[f32; 4]; 3] {
    let part = |part: &str| {
        let end = format!("{DRIVE}-{part}");
        element(rt, |e| {
            e.key
                .as_deref()
                .is_some_and(|key| key.starts_with("persona-config-plugin-") && key.ends_with(&end))
        })
        .unwrap_or_else(|| panic!("Drive's {part}"))
        .rect
    };
    let title = element(rt, |e| e.text.as_deref() == Some(title))
        .unwrap_or_else(|| panic!("the title {title}"))
        .rect;
    [part("row"), part("check"), title]
}

/// A paired computer's rows keep this computer's switch, padding and title
/// at each reference window size. Only the catalog's line and the Catalog
/// arrow are left out, so each row is one text line shorter. This
/// computer's rows keep their arrow and line.
#[test]
fn paired_rows_keep_the_switch_padding_and_title_of_this_computers_rows() {
    use crate::ui::scale::{S2, S12};
    for size in [(980., 640.), (1280., 800.), (1728., 1080.)] {
        let local = scene_window("persona-config-plugins", size);
        let paired = scene_window("persona-config-plugins-paired", size);
        let [row, check, title] = drive_row(&local, "Google Drive");
        let [there, there_check, there_title] = drive_row(&paired, "plugin-drive");
        eprintln!(
            "{size:?}: this computer's row {row:?}, switch {check:?}, title {title:?}; \
             the paired computer's row {there:?}, switch {there_check:?}, title {there_title:?}"
        );
        let offset = |of: [f32; 4], row: [f32; 4]| (of[0] - row[0], of[1] - row[1]);
        assert_eq!(
            (there[0], there[2]),
            (row[0], row[2]),
            "{size:?}: row width"
        );
        assert_eq!(
            (offset(there_check, there), there_check[2], there_check[3]),
            (offset(check, row), check[2], check[3]),
            "{size:?}: switch"
        );
        assert_eq!(
            (offset(there_title, there), there_title[3]),
            (offset(title, row), title[3]),
            "{size:?}: title"
        );
        // The switch, one point lower than the title, is the paired row's
        // tallest part; this computer's row has its line under the title.
        assert_eq!(
            there[1] + there[3],
            there_check[1] + there_check[3] + S12,
            "{size:?}: one line"
        );
        assert!(
            row[3] >= title[1] - row[1] + title[3] + S2 + 17. + S12,
            "{size:?}: this computer's row keeps its line"
        );
        assert!(
            element(&local, |e| e.key.as_deref()
                == Some(plugin_key(DRIVE, "open").as_str()))
            .is_some()
        );
        assert!(
            element(&paired, |e| e
                .key
                .as_deref()
                .is_some_and(|key| key.ends_with(&format!("{DRIVE}-open"))))
            .is_none(),
            "{size:?}: a Catalog arrow on a paired computer's row"
        );
        assert!(text(&paired, "Plugins on Studio") && text(&local, rules::ON_THIS_COMPUTER));
    }
}
