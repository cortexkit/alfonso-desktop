//! The app learns what to call Test VM, or another name for it, while its
//! card is open. The card's words say the new name. It asks for what it
//! asked for before, so nothing the person did on it is lost: where they
//! had scrolled, the time they picked, a press they hold or this computer's
//! check they are answering. The name is in nothing the press authorizes or
//! sends.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

use super::*;

/// Where the text reading exactly `words` stands in the first window.
fn at(rt: &Runtime<App>, words: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|element| !element.exiting && element.text.as_deref() == Some(words))
        .unwrap_or_else(|| panic!("{words} not drawn"))
        .rect
}

/// Test VM has no name yet. The person picks the longer time and holds
/// Allow down; the name comes, and letting go still counts as the one press
/// it was. The name changes again during the check of the person, and the
/// Allow goes once, for the time picked. Neither name is in it, nor in the
/// operation the window's input gate authorized for the press.
#[test]
fn a_name_learned_while_allow_is_held_or_checked_takes_nothing_away() {
    let _on = allow_for_tests();
    let unnamed = Named {
        there: "",
        ..Named::default()
    };
    let (mut f, ()) = Filed::start_as(unnamed, vec![v4(CARD)], |key, vm| {
        vm.reply(STATUS, registered(key, |_| {}));
    });
    let check = f.check();
    f.open(CARD);
    f.allow_drawn("Allow offered");
    assert!(f.drawn("another computer"));
    f.rt.key(KeyEvent {
        key: Key::Text(alfonso_core::panes::ask_dialog::approval::grants::DURATION_KEY.into()),
        mods: Mods::default(),
    });
    f.idle();
    f.allow_drawn("Allow offered for the longer time");
    f.hold("option-1");
    f.called(TEST_VM);
    assert!(!f.drawn("another computer"), "the old words are gone");
    f.let_go_over("option-1");
    f.until("the check of the person", |_| check.asked() == 1);
    f.called("Bench by the window");
    check.answer(CheckOutcome::Approved);
    let vm = f.vm.clone();
    f.until("the signed Allow sent", |_| !answers(&vm).is_empty());
    f.idle();
    let sent = answers(&f.vm);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["choiceId"], "allow");
    let envelope = URL_SAFE_NO_PAD
        .decode(sent[0]["envelope_b64url"].as_str().unwrap())
        .unwrap();
    let envelope = String::from_utf8(envelope).unwrap();
    let signed: Value = serde_json::from_str(&envelope).unwrap();
    assert_eq!(signed["duration"], "session", "the time picked was lost");
    let spent = crate::gate::take_authorized();
    assert_eq!(spent.len(), 1, "{spent:?}");
    let gone = format!("{}{envelope}{spent:?}", sent[0]);
    for name in [TEST_VM, "Bench by the window", "another computer"] {
        assert!(!gone.contains(name), "{name} went with the Allow");
    }
    assert_eq!((check.asked(), f.status_reads()), (1, 2));
}

/// In a short window, scrolled down a card asking for the sudo password: a
/// name for the paired computer changes its question and its Computer row,
/// and leaves the person's place where it was. Both names are the same
/// letters, so the question wraps the same, and the line under the answers
/// names no computer: nothing moves for want of room.
#[test]
fn a_name_learned_while_reading_keeps_the_place() {
    let _on = allow_for_tests();
    let short = Named {
        size: (980., 460.),
        there: "The left desk",
        ..Named::default()
    };
    let sudo = served(
        include_str!("../../../../../fixtures/secret-use-fleet-statements-v1.9/local-v2-get.json"),
        CARD,
        |_| {},
    );
    let (mut f, ()) = Filed::start_as(short, vec![sudo], |key, vm| {
        let since = registered(key, |reply| reply["fleet_since_ms"] = json!(FILED + 1));
        vm.reply(STATUS, since);
    });
    shown_and_answered(&mut f);
    let question = |name: &str| format!("Use the sudo password on {name}?");
    assert!(f.drawn(&question("The left desk")));
    let top = at(&f.rt, "Issued by");
    f.rt.update(|_, tx| tx.scroll_to_y("approval-card-scroll", 40.));
    f.idle();
    let before = at(&f.rt, "Issued by");
    assert!(before[1] < top[1] - 10., "the card didn't scroll");
    f.called("The felt desk");
    assert!(f.drawn(&question("The felt desk")));
    assert!(!f.drawn("The left desk"));
    assert_eq!(at(&f.rt, "Issued by"), before, "the place moved");
}
