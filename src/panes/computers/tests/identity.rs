//! The card about another computer with this computer's identity, in a window
//! over Connected Devices' recorded reply.

use alfonso_core::panes::computers::identity as rules;
use alfonso_core::wire::computers::{DeviceEvent, inventory};
use serde_json::Value;

use super::*;

#[test]
fn a_doubled_identity_shows_the_command_and_copies_it_by_key_and_pointer() {
    let cases: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/devices-identity-in-use-v1-pretag/cases.json"
    ))
    .unwrap();
    let mut reply = cases["cases"][0]["reply"].clone();
    let snapshot = |reply: &Value| {
        DeviceEvent::Snapshot(inventory(&serde_json::to_vec(reply).unwrap()).unwrap().0)
    };
    let mut rt = window_of((1200., 900.));
    let first = snapshot(&reply);
    rt.update(|s, _| {
        crate::live_computers_scene(s);
        s.data.computers.apply_devices(first);
    });
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let copied = || clipboard.content().map(|held| held.text().to_owned());
    let pane = pane_id(&rt);
    rt.update(|_, tx| tx.focus(pane_key(pane), true));
    settle(&mut rt, 3);
    let title = top_of(&rt, rules::TITLE).expect("the card");
    let words = top_of(&rt, rules::WORDS).unwrap();
    let command = top_of(&rt, rules::COMMAND).unwrap();
    let keeps = top_of(&rt, rules::KEEPS).unwrap();
    assert!(title < words && words < command && command < keeps);
    assert!(keeps < top_of(&rt, "This Mac").unwrap_or(f32::MAX));

    press(&mut rt, Key::Home);
    press(&mut rt, Key::Enter);
    settle(&mut rt, 2);
    assert_eq!(copied().as_deref(), Some("ck setup --uninstall"));
    clipboard.set_text("something else");
    let at = labelled(&rt, "Copied").expect("the button says what happened");
    click(&mut rt, at);
    settle(&mut rt, 2);
    assert_eq!(copied().as_deref(), Some("ck setup --uninstall"));

    let this = reply["self"].as_object_mut().unwrap();
    this.remove("identity_in_use_elsewhere");
    let without = snapshot(&reply);
    rt.update(|s, _| {
        s.data.computers.apply_devices(without);
    });
    settle(&mut rt, 2);
    assert!(top_of(&rt, rules::TITLE).is_none());
}
