//! Sign-ins & keys with a copy of a login that the paired Mac Studio keeps:
//! what the open row offers, that each change goes once to Mac Studio's vault
//! and never to this computer's, and what it is made from.

use alfonso_core::gate::Gate;
use alfonso_core::wire::Op;
use alfonso_core::wire::computers::{Device, Inventory};
use alfonso_core::wire::conn::{PairedError, PairedFailure};
use rune::{ElementInfo, Key};

use super::*;
use crate::panes::sign_ins::TITLE;
use crate::panes::sign_ins::scenes::at_home::{listed_here, listed_there};
use crate::screen_tests::{click, press_key};
use crate::test_support::offers;

const LIST: &str = "connectors.list";
const LOGOUT: &str = "manage.logout";
const LOGIN: &str = "copy";
const AS_BEFORE: &str = "Manage this sign-in on Mac Studio.";
const WAITING: &str = alfonso_core::panes::computer_check::WAITING;

const SHARED: [Op; 6] = [
    Op::ConnectorsList,
    Op::VaultManageLogout,
    Op::VaultManageRemove,
    Op::VaultManageReactivate,
    Op::VaultManageSetPlan,
    Op::VaultManageClearCondition,
];

/// Mac Studio, whose vault lists the login in `state` as `incarnation`.
fn mac_studio(state: &str, incarnation: &str) -> Arc<Recorder> {
    let studio = computer(&[]);
    studio.offer(&SHARED);
    studio.reply(LIST, bytes(&listed_there(state, incarnation)));
    studio
}

fn relist(studio: &Recorder, state: &str, incarnation: &str) {
    let list = bytes(&listed_there(state, incarnation));
    studio.replace_reply_when(LIST, json!({}), &list);
}

/// The page over Mac Studio, which Connected Devices reports as `tunnel`.
fn page(studio: &Arc<Recorder>, tunnel: &str) -> Paired {
    let mut w = window_with(|s, agent| {
        place_elsewhere(
            s,
            agent,
            &[(WORKSHOP, WORKSHOP_BOX, Some(studio))],
            (WORKSHOP_BOX, "Mac Studio"),
        );
    });
    let device = Device {
        fingerprint: WORKSHOP.into(),
        name: Some("Mac Studio".into()),
        class: "computer".into(),
        tunnel: tunnel.into(),
        ..Device::default()
    };
    w.rt.update(move |s, _| {
        s.data.computers.inventory = Some(Inventory {
            devices: vec![device],
            ..Inventory::default()
        });
        listed_here(s, WORKSHOP);
        s.show_view_keyed(TITLE);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    w.rt.window_focus(true);
    w.until("the copy", |rt| copy(rt).is_some());
    w.idle();
    w
}

/// The row that opens the copy.
fn copy(rt: &Runtime<App>) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|element| {
        let label = element.label.as_deref().unwrap_or_default();
        !element.exiting
            && element.role == "button"
            && label.starts_with("Claude, Kept on Mac Studio")
    })
}

fn button(rt: &Runtime<App>, words: &str) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|element| !element.exiting && element.role == "button" && offers(element, words))
}

fn live(rt: &Runtime<App>, words: &str) -> bool {
    button(rt, words).is_some_and(|button| !button.disabled)
}

fn press(w: &mut Paired, words: &str) {
    let rect = button(&w.rt, words)
        .unwrap_or_else(|| panic!("no {words}"))
        .rect;
    click(&mut w.rt, rect);
}

fn open(w: &mut Paired) {
    let row = copy(&w.rt).unwrap().rect;
    click(&mut w.rt, row);
}

/// Every change a computer was asked for, by method and parameters.
fn changes(on: &Recorder) -> Vec<(String, Value)> {
    on.asked()
        .into_iter()
        .filter(|asked| asked.method.starts_with("manage."))
        .inspect(|asked| assert!(asked.write, "{asked:?} goes as a change"))
        .map(|asked| (asked.method, asked.params))
        .collect()
}

fn lists(on: &Recorder) -> usize {
    on.asked()
        .iter()
        .filter(|asked| asked.method == LIST)
        .count()
}

fn signed_out(incarnation: &str) -> (String, Value) {
    (
        LOGOUT.into(),
        json!({"id": LOGIN, "incarnation": incarnation}),
    )
}

const DONE: &[u8] =
    br#"{"result":{"handles_revoked":0,"intent_cleared":false,"state_changed":true}}"#;

#[test]
fn a_copy_is_signed_out_once_on_the_computer_that_keeps_it() {
    let studio = mac_studio("ok", "saved-there");
    studio.reply(LOGOUT, DONE);
    let mut w = page(&studio, "established");
    assert_eq!(lists(&studio), 0, "nothing is read before the row opens");
    open(&mut w);
    w.until("the buttons", |rt| live(rt, "Sign out"));
    assert!(drawn(&w.rt, "Kept on Mac Studio") && !drawn(&w.rt, AS_BEFORE));
    assert!(!drawn(&w.rt, "Last checked") && !drawn(&w.rt, "What you change here"));
    assert!(live(&w.rt, "Change plan…") && live(&w.rt, "Remove…"));
    assert!(button(&w.rt, "Sign in again").is_none());
    assert_eq!(lists(&studio), 1);

    studio.hold_replies(LOGOUT);
    press(&mut w, "Sign out");
    w.idle();
    assert!(changes(&studio).is_empty(), "the first press only asks");
    assert!(drawn(&w.rt, "This signs you out on all your computers."));
    press(&mut w, "Press again to sign out");
    w.until("the question's place", |rt| drawn(rt, WAITING));
    w.idle();
    assert_eq!(changes(&studio), [signed_out("saved-there")]);
    assert!(button(&w.rt, "Sign out").is_none() && button(&w.rt, "Remove…").is_none());
    assert!(button(&w.rt, "Change plan…").unwrap().disabled);
    // Closed, the row says it too.
    open(&mut w);
    w.until("the closed row's words", |rt| {
        drawn(rt, WAITING) && button(rt, "Change plan…").is_none()
    });
    open(&mut w);
    w.until("the open row", |rt| {
        drawn(rt, WAITING) && button(rt, "Change plan…").is_some()
    });

    w.idle();
    let before = lists(&studio);
    relist(&studio, "signed_out", "saved-there");
    studio.release_replies(LOGOUT);
    w.until("the new state", |rt| {
        drawn(rt, "Signed out") && live(rt, "Turn back on")
    });
    assert!(!drawn(&w.rt, "Changed on Mac Studio."));
    assert!(!drawn(&w.rt, "Nothing can use it"));
    w.idle();
    assert_eq!(changes(&studio).len(), 1);
    assert_eq!(lists(&studio), before + 1, "read again once");
    assert!(changes(&w.here).is_empty(), "this computer isn't asked");
}

#[test]
fn a_copy_whose_computer_isnt_connected_says_so_and_asks_nothing() {
    let studio = mac_studio("ok", "saved-there");
    let mut w = page(&studio, "lost");
    open(&mut w);
    w.until("the quiet line", |rt| {
        drawn(rt, "Mac Studio isn’t connected right now.")
    });
    assert!(
        !drawn(&w.rt, AS_BEFORE),
        "offline explains the missing controls"
    );
    w.idle();
    assert!(button(&w.rt, "Sign out").is_none());
    assert_eq!(lists(&studio), 0);

    // It comes back while the row is open.
    w.rt.update(|s, _| {
        s.data.computers.inventory.as_mut().unwrap().devices[0].tunnel = "established".into();
    });
    w.until("the buttons", |rt| live(rt, "Sign out"));
    assert_eq!(lists(&studio), 1);
}

#[test]
fn an_older_mac_studio_leaves_the_row_as_it_was() {
    let studio = mac_studio("ok", "saved-there");
    studio.offer(&[Op::AgentMoves]);
    let mut w = page(&studio, "established");
    open(&mut w);
    w.until("the open row", |rt| drawn(rt, AS_BEFORE));
    w.idle();
    assert!(button(&w.rt, "Sign out").is_none());
    assert!(!drawn(&w.rt, "isn’t connected"));
    assert_eq!(lists(&studio), 0);

    // It says that it shares the calls, and refuses the read all the same, as
    // services of two ages on one computer can.
    studio.replace_answer(LIST, json!({}), Err(PairedError::OperationNotShared));
    studio.offer(&SHARED);
    w.until("the read", |_| lists(&studio) == 1);
    w.until("the row as before", |rt| drawn(rt, AS_BEFORE));
    w.idle();
    assert!(button(&w.rt, "Sign out").is_none());
    assert_eq!(lists(&studio), 1, "it isn't asked again over this link");
}

/// This computer's list lags: the login was signed out on Mac Studio since.
#[test]
fn the_buttons_stand_grey_until_the_home_row_says_which_they_are() {
    let studio = mac_studio("signed_out", "saved-there");
    studio.reply("manage.reactivate", br#"{"result":{"state_changed":true}}"#);
    studio.hold_replies(LIST);
    let mut w = page(&studio, "established");
    open(&mut w);
    w.until("the read", |_| lists(&studio) == 1);
    let grey = button(&w.rt, "Sign out").expect("in its place");
    assert!(grey.disabled);
    click(&mut w.rt, grey.rect);
    press_key(&mut w.rt, Key::Text("o".into()));
    press_key(&mut w.rt, Key::Text("o".into()));
    w.idle();
    assert!(changes(&studio).is_empty(), "a grey button sends nothing");

    studio.release_replies(LIST);
    w.until("the home row's buttons", |rt| live(rt, "Turn back on"));
    assert!(button(&w.rt, "Sign out").is_none());
    press(&mut w, "Turn back on");
    w.until("the change", |_| !changes(&studio).is_empty());
    assert_eq!(
        changes(&studio),
        [(
            "manage.reactivate".into(),
            json!({"id": LOGIN, "incarnation": "saved-there"})
        )]
    );
}

/// The login was saved anew on Mac Studio between the two presses of Sign
/// out, and the app learned so when the link came back.
#[test]
fn a_press_on_a_login_that_changed_in_between_sends_nothing() {
    let studio = mac_studio("ok", "saved-there");
    let mut w = page(&studio, "established");
    open(&mut w);
    w.until("the buttons", |rt| live(rt, "Sign out"));
    press(&mut w, "Sign out");
    assert!(live(&w.rt, "Press again to sign out"));

    let anew = mac_studio("ok", "saved-anew");
    anew.reply(LOGOUT, DONE);
    let agent = w.agent.clone();
    w.hold_elsewhere(
        &agent,
        &[(WORKSHOP, WORKSHOP_BOX, Some(&anew))],
        (WORKSHOP_BOX, "Mac Studio"),
    );
    w.until("the read over the new link", |rt| {
        lists(&anew) == 1 && live(rt, "Sign out")
    });
    // Long enough after the first click not to be the second of a double click.
    for _ in 0..60 {
        w.rt.frame(1. / 60.);
    }
    press(&mut w, "Sign out");
    w.idle();
    assert!(changes(&studio).is_empty() && changes(&anew).is_empty());
    press(&mut w, "Press again to sign out");
    w.until("the change", |_| !changes(&anew).is_empty());
    assert_eq!(changes(&anew), [signed_out("saved-anew")]);
}

#[test]
fn a_lost_answer_is_read_back_and_never_sent_again() {
    let studio = mac_studio("ok", "saved-there");
    studio.answer_when(
        LOGOUT,
        json!({}),
        Err(PairedError::Failed(PairedFailure::TimedOut)),
    );
    let mut w = page(&studio, "established");
    open(&mut w);
    w.until("the buttons", |rt| live(rt, "Sign out"));
    studio.hold_replies(LIST);
    press(&mut w, "Sign out");
    press(&mut w, "Press again to sign out");
    w.until("the doubt", |rt| {
        drawn(rt, "It isn’t known whether it worked.")
    });
    studio.release_replies(LIST);
    w.until("the row as it is", |rt| {
        live(rt, "Sign out") && !drawn(rt, "It isn’t known whether it worked.")
    });
    w.idle();
    assert_eq!(changes(&studio).len(), 1);
    assert_eq!(lists(&studio), 2);
}

#[test]
fn removing_it_names_the_computer_and_takes_a_hold() {
    let studio = mac_studio("ok", "saved-there");
    studio.reply(
        "manage.remove",
        br#"{"result":{"handles_deleted":0,"removed":true}}"#,
    );
    let mut w = page(&studio, "established");
    open(&mut w);
    w.until("the buttons", |rt| live(rt, "Remove…"));
    press(&mut w, "Remove…");
    w.until("the question", |rt| {
        drawn(
            rt,
            "Remove Claude, person@example.com, from Mac Studio and all your computers?",
        )
    });
    assert!(drawn(
        &w.rt,
        "This deletes the sign-in from the vault on Mac Studio."
    ));
    for repeated in [
        "It can’t be brought back",
        "Everything that uses it",
        "After the hold",
    ] {
        assert!(!drawn(&w.rt, repeated), "{repeated}");
    }
    let hold = button(&w.rt, "Hold to remove").unwrap().rect;
    let (x, y) = (hold[0] + hold[2] / 2., hold[1] + hold[3] / 2.);
    w.rt.pointer_move(x, y);
    w.rt.pointer_down(x, y);
    let empty = bytes(&json!({"result": {"rows": []}}));
    studio.replace_reply_when(LIST, json!({}), &empty);
    for _ in 0..130 {
        w.rt.frame(1. / 60.);
    }
    w.rt.pointer_up(x, y);
    w.until("that it is gone there", |rt| {
        drawn(rt, "Changed on Mac Studio.") && button(rt, "Remove…").is_none()
    });
    w.idle();
    assert_eq!(
        changes(&studio),
        [(
            "manage.remove".into(),
            json!({"id": LOGIN, "incarnation": "saved-there"})
        )]
    );
}

#[test]
fn everything_on_the_open_copy_works_by_keyboard() {
    let studio = mac_studio("ok", "saved-there");
    studio.reply(LOGOUT, DONE);
    studio.reply("manage.set_plan", br#"{"result":{"plan_tier":"team"}}"#);
    let mut w = page(&studio, "established");
    press_key(&mut w.rt, Key::Enter);
    w.until("the buttons", |rt| live(rt, "Change plan…"));

    press_key(&mut w.rt, Key::Text("p".into()));
    w.until("the plans", |rt| drawn(rt, "Set this plan"));
    press_key(&mut w.rt, Key::Down);
    press_key(&mut w.rt, Key::Enter);
    w.until("the plan sent", |_| !changes(&studio).is_empty());
    assert_eq!(
        changes(&studio),
        [(
            "manage.set_plan".into(),
            json!({"credential_id": LOGIN, "incarnation": "saved-there", "plan_tier": "team"})
        )]
    );
    w.until("the buttons again", |rt| live(rt, "Sign out"));

    // The keyboard is still on the list, so the next letters act there.
    press_key(&mut w.rt, Key::Text("o".into()));
    press_key(&mut w.rt, Key::Text("o".into()));
    w.until("the sign-out", |_| changes(&studio).len() == 2);
    assert_eq!(changes(&studio)[1], signed_out("saved-there"));

    w.until("the buttons once more", |rt| live(rt, "Remove…"));
    press_key(&mut w.rt, Key::Text("r".into()));
    w.until("the question", |rt| {
        drawn(rt, "from Mac Studio and all your computers?")
    });
    press_key(&mut w.rt, Key::Escape);
    w.until("the row again", |rt| {
        !drawn(rt, "from Mac Studio and all your computers?")
    });
    assert_eq!(changes(&studio).len(), 2);
}
