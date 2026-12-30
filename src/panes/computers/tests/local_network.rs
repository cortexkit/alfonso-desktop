//! The line under this computer's row while macOS refuses it the local
//! network, over Callosum's recorded notice with that member put in: when it
//! shows, where it stands, and its button by pointer and keyboard. The test
//! keeps what the button would open.

use alfonso_core::computer_permissions::local_network::sentence;
use alfonso_core::permission_card::LOCAL_NETWORK;
use alfonso_core::wire::computers::{self, DeviceEvent};
use serde_json::{Value, json};

use super::super::local_network::button_key;
use super::*;
use crate::permission_card::take_opened_alone;

/// Callosum's recorded notice about this computer and its paired devices.
fn notice() -> Value {
    let cases: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/computer-pairing-ops-v12/cases.json"
    ))
    .unwrap();
    let cases = cases["cases"].as_array().unwrap();
    cases
        .iter()
        .find(|case| case["id"] == "devices_watch_first_notice")
        .unwrap()["notices"][0]
        .clone()
}

/// The app takes `notice` as its watch gives it.
fn tell(rt: &mut Runtime<App>, notice: &Value) {
    let (inventory, unreadable) =
        computers::inventory(&serde_json::to_vec(notice).unwrap()).unwrap();
    assert!(unreadable.is_empty(), "{unreadable:?}");
    rt.update(move |s, _| {
        s.data
            .apply_computer_devices(DeviceEvent::Snapshot(inventory));
    });
    settle(rt, 3);
}

/// The notice with `member` as what this computer's Callosum says of the
/// local network.
fn say(rt: &mut Runtime<App>, member: Option<Value>) {
    let mut notice = notice();
    if let Some(member) = member {
        notice["self"]["local_network"] = member;
    }
    tell(rt, &notice);
}

/// The Computers pane with the keyboard.
fn pane() -> (Runtime<App>, u64) {
    let mut rt = window_of((1280., 800.));
    rt.update(|s, _| crate::live_computers_scene(s));
    let pane = pane_id(&rt);
    rt.update(|_, tx| tx.focus(pane_key(pane), false));
    settle(&mut rt, 3);
    take_opened_alone();
    (rt, pane)
}

fn lines(rt: &Runtime<App>) -> usize {
    rt.elements()
        .iter()
        .filter(|item| item.text.as_deref() == Some(sentence(None).as_str()) && !item.exiting)
        .count()
}

fn row_top(rt: &Runtime<App>, pane: u64, id: &str) -> f32 {
    rect_of(rt, &format!("computers-{pane}-computer-{id}"))
        .unwrap_or_else(|| panic!("{id}'s row is drawn"))[1]
}

/// The line shows only for the word "refused", by itself, whether this
/// computer's row is open or closed, and goes with the word.
#[test]
fn the_local_network_line_comes_and_goes_with_callosums_word() {
    let (mut rt, pane) = pane();
    assert_eq!(lines(&rt), 0);
    say(&mut rt, Some("refused".into()));
    assert_eq!(lines(&rt), 1, "the row is closed");
    let here = row_top(&rt, pane, rules::LOCAL_ROW);
    let sentence = sentence(None);
    let at = top_of(&rt, &sentence).unwrap();
    let next = top_of(&rt, "Office Mac").unwrap();
    assert!(here < at && at < next, "{here}, {at}, {next}");
    press(&mut rt, Key::Enter);
    settle(&mut rt, 2);
    assert_eq!(lines(&rt), 1, "the row is open");
    assert_eq!(top_of(&rt, &sentence), Some(at), "opening moves nothing");
    assert!(top_of(&rt, "Pairing id").unwrap() > at);

    for other in [
        None,
        Some(Value::Null),
        Some(json!("allowed")),
        Some(json!(true)),
    ] {
        say(&mut rt, other.clone());
        assert_eq!(lines(&rt), 0, "{other:?}");
        assert!(rect_of(&rt, &button_key(pane)).is_none(), "{other:?}");
        say(&mut rt, Some("refused".into()));
        assert_eq!(lines(&rt), 1, "it comes back after {other:?}");
    }
}

/// The line is about this computer alone: the same word on a paired one puts
/// it nowhere, and another row that is open has none.
#[test]
fn no_other_computer_has_the_local_network_line() {
    let (mut rt, pane) = pane();
    let mut theirs = notice();
    for device in theirs["devices"].as_array_mut().unwrap() {
        device["local_network"] = "refused".into();
    }
    tell(&mut rt, &theirs);
    assert_eq!(lines(&rt), 0);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    settle(&mut rt, 2);
    let office = rt
        .state
        .data
        .computers
        .read
        .as_ref()
        .unwrap()
        .as_ref()
        .unwrap()
        .devices
        .iter()
        .find(|computer| computer.name == "Office Mac")
        .unwrap();
    assert_eq!(
        rt.state.windows.first().panes.computers.open(pane),
        Some(office.fingerprint.as_str()),
        "Office Mac is open"
    );
    assert_eq!(lines(&rt), 0);
    theirs["self"]["local_network"] = "refused".into();
    tell(&mut rt, &theirs);
    assert_eq!(lines(&rt), 1);
    assert!(top_of(&rt, &sentence(None)).unwrap() < top_of(&rt, "Office Mac").unwrap());
}

/// The page's keys in the status bar, as they read.
fn keys(rt: &Runtime<App>) -> Vec<&'static str> {
    let s = crate::state::InWindow::new(&rt.state, crate::state::FIRST);
    let mut keys = super::super::hints(&s, pane_id(rt)).to_vec();
    super::super::local_network::add_hint(&s, &mut keys);
    keys.into_iter().map(|(key, _)| key).collect()
}

/// The button's letter opens System Settings from any row, and shows beside
/// the button and in the status bar only while the line does. A click does the
/// same, and Return and Space on the clicked button. None of them moves the
/// row, and a window that only looks opens nothing.
#[test]
fn the_local_network_button_is_pressed_by_its_letter_or_a_click() {
    const HINT: &str = "Open System Settings";
    let (mut rt, pane) = pane();
    let letter = || Key::Text("o".into());
    press(&mut rt, letter());
    assert!(take_opened_alone().is_empty(), "there is no line yet");
    assert!(!keys(&rt).contains(&"o"));
    assert!(top_of(&rt, HINT).is_none());

    say(&mut rt, Some("refused".into()));
    assert_eq!(keys(&rt)[..3], ["\u{2191}\u{2193}", "Enter", "o"]);
    let named = rt
        .elements()
        .iter()
        .filter(|item| item.text.as_deref() == Some(HINT) && !item.exiting)
        .count();
    assert_eq!(named, 2, "the button and the status bar");
    press(&mut rt, letter());
    assert_eq!(
        take_opened_alone(),
        [LOCAL_NETWORK],
        "on this computer's row"
    );
    press(&mut rt, Key::Down);
    press(&mut rt, letter());
    assert_eq!(take_opened_alone(), [LOCAL_NETWORK], "on another row");

    let key = button_key(pane);
    let button = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|item| item.key.as_deref() == Some(&key) && !item.exiting)
            .expect("the button is drawn")
    };
    let drawn = button(&rt);
    assert_eq!(drawn.role, "button");
    assert_eq!(
        drawn.label.as_deref(),
        Some("Open System Settings, Local Network")
    );
    click(&mut rt, drawn.rect);
    assert_eq!(take_opened_alone(), [LOCAL_NETWORK], "a click");
    assert!(button(&rt).focused, "the click focuses the button");
    press(&mut rt, Key::Enter);
    press(&mut rt, Key::Text(" ".into()));
    assert_eq!(take_opened_alone(), [LOCAL_NETWORK; 2], "Return and Space");
    assert!(
        rt.state
            .windows
            .first()
            .panes
            .computers
            .open(pane)
            .is_none(),
        "no row opened"
    );

    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    settle(&mut rt, 1);
    click(&mut rt, drawn.rect);
    press(&mut rt, letter());
    press(&mut rt, Key::Enter);
    assert!(take_opened_alone().is_empty(), "a look opened something");

    say(&mut rt, None);
    assert!(!keys(&rt).contains(&"o"), "the key goes with the line");
    assert!(top_of(&rt, HINT).is_none());
}

/// While this computer's name is typed its letters go into the field, so the
/// button's letter opens nothing and the status bar doesn't name it.
#[test]
fn the_local_network_letter_is_typed_into_an_open_name() {
    let (mut rt, _) = pane();
    say(&mut rt, Some("refused".into()));
    press(&mut rt, Key::Enter);
    settle(&mut rt, 2);
    assert!(keys(&rt).contains(&"o"));
    press(&mut rt, Key::Text("r".into()));
    settle(&mut rt, 3);
    assert_eq!(keys(&rt), ["Return", "Esc"], "the field is open");
    press(&mut rt, Key::Text("o".into()));
    assert!(take_opened_alone().is_empty());
}
