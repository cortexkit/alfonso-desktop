use alfonso_core::{
    gate::Gate,
    sign_ins::connect_github::{Action, State},
};
use rune::Key;

use super::{click, focused, key, mount_scene, rect_of, wait, words};
use crate::{gate, source::connect_github::take_presses};

const HEADER: &str = "sign-ins-1-github-disclose";
const CONNECT: &str = "sign-ins-1-github-connect";
const OPEN_AGAIN: &str = "sign-ins-1-github-open-again";
const CHOOSE: &str = "sign-ins-1-github-choose-repositories";
const ASK: &str = "sign-ins-1-github-ask-disconnect";
const KEEP: &str = "sign-ins-1-github-keep";
const USE_KEY: &str = "sign-ins-1-github-use-key";

#[test]
fn connect_github_sign_ins_keyboard_and_gate() {
    let mut rt = mount_scene("sign-ins-github-closed", (1440., 900.));
    wait(&mut rt, "the GitHub row mounted", |rt| {
        rect_of(rt, CONNECT).is_some()
    });
    let _ = take_presses();
    let _ = gate::take_authorized();
    let button = rect_of(&rt, CONNECT).unwrap();
    click(&mut rt, button);
    assert!(take_presses().is_empty(), "a look-only scene cannot act");
    assert!(gate::take_authorized().is_empty());

    rt.update(|s, tx| {
        *s.windows.first_mut().gate = Gate::settled(gate::now(s));
        crate::ui::focus(tx, HEADER);
    });
    key(&mut rt, Key::Tab);
    assert_eq!(focused(&rt).as_deref(), Some(CONNECT));
    key(&mut rt, Key::Enter);
    assert_eq!(take_presses(), [Action::Connect]);
    assert_eq!(gate::take_authorized()[0].choice, "github-connect");

    rt.update(|_, tx| crate::ui::focus(tx, HEADER));
    key(&mut rt, Key::Enter);
    wait(&mut rt, "Return opens the GitHub row", |rt| {
        rect_of(rt, USE_KEY).is_some()
    });
    let title_x = rect_of(&rt, "sign-ins-1-github-name").unwrap()[0];
    let connect_x = rect_of(&rt, CONNECT).unwrap()[0];
    assert!(
        (title_x - connect_x).abs() < 0.5,
        "opened controls line up with the title"
    );
    assert_eq!(
        rt.elements()
            .iter()
            .filter(|e| !e.exiting && e.key.as_deref() == Some(CONNECT))
            .count(),
        1
    );
    rt.update(|s, _| s.data.github_connection.state = State::Waiting);
    wait(&mut rt, "the opened row shows the waiting controls", |rt| {
        rect_of(rt, OPEN_AGAIN).is_some()
    });
    rt.update(|_, tx| crate::ui::focus(tx, OPEN_AGAIN));
    key(&mut rt, Key::Escape);
    wait(&mut rt, "Escape closes the opened row", |rt| {
        rect_of(rt, OPEN_AGAIN).is_none()
    });
    assert!(words(&rt, "Waiting for GitHub…"));
    assert!(
        take_presses().is_empty(),
        "Escape must not cancel the attempt"
    );
}

#[test]
fn connect_github_disconnect_asks_in_place_and_keep_restores_the_actions() {
    let mut rt = mount_scene("sign-ins-github-connected", (1440., 900.));
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(gate::now(s)));
    let _ = take_presses();
    wait(&mut rt, "the Disconnect… button mounted", |rt| {
        rect_of(rt, ASK).is_some()
    });
    rt.update(|_, tx| crate::ui::focus(tx, ASK));
    key(&mut rt, Key::Enter);
    wait(&mut rt, "the question opens in the row", |rt| {
        rect_of(rt, KEEP).is_some()
    });
    assert!(words(
        &rt,
        "Your Fonsos won't hear from GitHub any more, unless a key or a bot watches there."
    ));
    assert!(rect_of(&rt, CHOOSE).is_none());
    rt.update(|_, tx| crate::ui::focus(tx, KEEP));
    key(&mut rt, Key::Enter);
    wait(&mut rt, "Keep closes only the question", |rt| {
        rect_of(rt, CHOOSE).is_some()
    });
    assert_eq!(take_presses(), [Action::AskDisconnect, Action::Keep]);
}
