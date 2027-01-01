use super::*;
use alfonso_core::gate::Gate;
use alfonso_core::log;
use rune::{ClipboardContent, Cursor, Key, KeyEvent, Mods, Runtime};
use serde_json::Value;
use std::cell::RefCell;

use super::super::tests::{after_commits, in_sight};
use crate::screen_tests::window_draws::{in_window, two_windows};
use crate::screen_tests::{click, labelled, offered, rect_of, settle, window_of};
use driver::{Call, Purpose};

mod edit;
mod kept;
mod unanswered;

const HOME: &str = include_str!("../../../../fixtures/secret-home-desktop-v1/home.confirm.json");
const ELSEWHERE: &str =
    include_str!("../../../../fixtures/secret-home-desktop-v1/home.remote.named.json");
const LIST: &str = include_str!("../../../../fixtures/desktop-secrets-v1/list.result.json");
const STORED: &str = include_str!("../../../../fixtures/desktop-secrets-v1/put.stored.json");
const SITE_STORED: &str =
    include_str!("../../../../fixtures/desktop-secrets-v1/put.site-login.with-otp.stored.json");
const SUDO_STORED: &str =
    include_str!("../../../../fixtures/desktop-secrets-v1/put.sudo.stored.json");
const SUDO_SETTING_OFF: &str =
    include_str!("../../../../fixtures/desktop-secrets-v1/put.sudo.refused.setting-off.json");
const REVOKED: &str = include_str!("../../../../fixtures/desktop-secrets-v1/revoke.result.json");
const DELETE_PREVIEW: &str =
    include_str!("../../../../fixtures/desktop-secrets-v1/delete.statement.json");
const DELETED: &str = include_str!("../../../../fixtures/desktop-confirm-v1/delete.confirmed.json");

thread_local! {
    static REQUESTS: RefCell<Vec<(Purpose, Value)>> = const { RefCell::new(Vec::new()) };
}

fn record(_: &mut App, call: Call, purpose: Purpose, _: &mut Tx) {
    let message: Value = match call {
        Call::Plain((_, _, body)) => serde_json::from_slice(&body).unwrap(),
        Call::Put((_, _, body)) => {
            let mut message: Value = serde_json::from_slice(body.as_ref()).unwrap();
            assert!(
                message["params"]["material_b64url"]
                    .as_str()
                    .is_some_and(|text| !text.is_empty())
            );
            // The test records the route and metadata, not a second copy of the value.
            message["params"]
                .as_object_mut()
                .unwrap()
                .remove("material_b64url");
            message
        }
    };
    REQUESTS.with_borrow_mut(|calls| calls.push((purpose, message)));
}

fn reply(rt: &mut Runtime<App>, method: &str, sample: &str) -> Value {
    let (purpose, message) = REQUESTS.with_borrow_mut(|requests| {
        assert_eq!(
            requests.len(),
            1,
            "exactly one request must reach the route"
        );
        requests.pop().unwrap()
    });
    assert_eq!(message["method"], method);
    let recorded: Value = serde_json::from_str(sample).unwrap();
    let body = serde_json::to_vec(&recorded["reply"]).unwrap();
    rt.update(move |s, tx| driver::receive(s, purpose, Ok(body), tx));
    message
}

fn wait(rt: &mut Runtime<App>, reason: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..60 {
        if ready(rt) {
            return;
        }
        rt.frame(1. / 60.);
    }
    assert!(ready(rt), "{reason}");
}

fn press(rt: &mut Runtime<App>, control: &str) {
    wait(rt, control, |rt| rect_of(rt, control).is_some());
    let rect = rect_of(rt, control).unwrap();
    click(rt, rect);
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

fn type_at(rt: &mut Runtime<App>, id: &str, words: &str) {
    press(rt, id);
    rt.paste_content(ClipboardContent::new(words));
    rt.frame(0.);
}

fn has_words(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.opacity > 0. && e.text.as_deref() == Some(words))
}

fn quiet(message: &str) {
    REQUESTS.with_borrow(|calls| assert!(calls.is_empty(), "{message}"));
}

/// Records the Secrets driver's calls instead of sending them, and lets the
/// first window's presses count.
fn stand_in(s: &mut App) {
    *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    let held = &mut s.panes.sign_ins.secrets.driver;
    held.run = Some(record);
    held.test_now = Some(1_700_000_000_000);
    // The place's read of the vault's sync setting is answered by the test.
    s.panes.sign_ins.sync.asks = Some(Vec::new());
}

/// The Sign-ins & keys place in a window `size` points wide and high, on its
/// first tab, with the Secrets driver's calls recorded instead of sent.
fn place(size: (f32, f32)) -> Runtime<App> {
    REQUESTS.with_borrow_mut(Vec::clear);
    let mut rt = window_of(size);
    rt.update(|s, _| {
        s.show_view_keyed(super::super::TITLE);
        stand_in(s);
    });
    wait(&mut rt, "the Secrets choice is visible", |rt| {
        labelled(rt, "Secrets").is_some()
    });
    rt
}

/// Opens the Secrets tab and answers its question of which computer keeps
/// the secrets with `home`.
fn open_secrets(rt: &mut Runtime<App>, home: &str) {
    let secrets = labelled(rt, "Secrets").unwrap();
    click(rt, secrets);
    wait(rt, "the Secrets subtab opened", |rt| {
        rt.state.panes.sign_ins.secrets.selected
    });
    rt.update(driver::refresh);
    reply(rt, "secret.home", home);
}

fn window(home: &str) -> Runtime<App> {
    let mut rt = place((1250., 960.));
    open_secrets(&mut rt, home);
    rt
}

fn local_window() -> Runtime<App> {
    let mut rt = window(HOME);
    reply(&mut rt, "secret.list", LIST);
    wait(&mut rt, "the saved key appears", |rt| {
        has_words(rt, "desktop-key")
    });
    rt
}

#[test]
fn waiting_controls_keep_the_secrets_retry_in_place() {
    use crate::test_support::waiting::observe;
    use alfonso_core::wire::secrets::Failure;
    const KEY: &str = "secrets-retry";
    for (failure, make_window) in [
        ("secret.home", place as fn((f32, f32)) -> Runtime<App>),
        ("secret.list", |_| local_window()),
    ] {
        let mut rt = make_window((1250., 960.));
        if failure == "secret.home" {
            let secrets = labelled(&rt, "Secrets").unwrap();
            click(&mut rt, secrets);
            wait(&mut rt, "the Secrets subtab opened", |rt| {
                rt.state.panes.sign_ins.secrets.selected
            });
            rt.update(driver::refresh);
            let (purpose, _) = REQUESTS.with_borrow_mut(|calls| calls.pop().unwrap());
            rt.update(|s, tx| driver::receive(s, purpose, Err(Failure::Unanswered), tx));
        } else {
            rt.update(|s, tx| driver::receive(s, Purpose::List, Err(Failure::Unanswered), tx));
        }
        wait(&mut rt, "the refusal's retry button", |rt| {
            rect_of(rt, KEY).is_some()
        });
        settle(&mut rt, 3);
        let before = rect_of(&rt, KEY);
        let seen = observe(
            &mut rt,
            KEY,
            |_| {
                REQUESTS.with_borrow(|calls| {
                    calls.iter().any(|(call, _)| matches!(call, Purpose::Home))
                })
            },
            |rt| {
                reply(rt, "secret.home", HOME);
                settle(rt, 3);
                assert_eq!(
                    rect_of(rt, KEY),
                    before,
                    "home is known but the list has not answered"
                );
                let retry = rt
                    .elements()
                    .into_iter()
                    .find(|e| e.key.as_deref() == Some(KEY))
                    .unwrap();
                assert!(
                    retry.disabled && retry.focused,
                    "home alone does not finish the retry"
                );
                reply(rt, "secret.list", LIST);
            },
            |rt| rect_of(rt, KEY).is_none() && has_words(rt, "desktop-key"),
        );
        assert!(
            seen.while_waiting().is_empty(),
            "{failure}: {:?}",
            seen.while_waiting()
        );
        assert!(
            seen.waits_with_focus(),
            "{failure}: {:?}",
            seen.focus_problem()
        );
    }
}

fn assert_face_before(rt: &Runtime<App>, key: &str, name: &str) {
    let face = rect_of(rt, key).unwrap_or_else(|| panic!("missing avatar {key}"));
    let words = rt
        .elements()
        .into_iter()
        .find(|element| !element.exiting && element.text.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("missing holder {name}"));
    assert!(face[0] + face[2] <= words.rect[0]);
    // Under the name stands how long it lasts, and the face beside both.
    let middle = face[1] + face[3] / 2.;
    assert!((words.rect[1]..words.rect[1] + 2.5 * words.rect[3]).contains(&middle));
}

#[test]
fn secret_holders_of_the_fleet_all_show_their_creature_and_an_unknown_one_none() {
    let mut rt = window_of((1280., 900.));
    let show = scenes::SCENES
        .iter()
        .find(|(name, _)| *name == "story-opened")
        .unwrap()
        .1;
    rt.update(|s, _| show(s));
    settle(&mut rt, 4);
    let entry = rt
        .state
        .panes
        .sign_ins
        .secrets
        .book
        .entry("github")
        .unwrap();
    let mut entry = entry.clone();
    let face = |grant: &Grant| format!("secret-grant-avatar-{}", grant.grant_id);
    assert_eq!(entry.grants.len(), 2);
    for (grant, name) in entry
        .grants
        .iter()
        .zip(["Mae and its workers", "A worker of Celia"])
    {
        assert_face_before(&rt, &face(grant), name);
    }

    entry.grants[1].agent_id = Some("gone".into());
    rt.update(|s, _| {
        let list = alfonso_core::wire::secrets::Listing {
            secrets: vec![entry.clone()],
            ..Default::default()
        };
        s.panes.sign_ins.secrets.book.set_list(Ok(list));
    });
    settle(&mut rt, 4);
    assert!(rect_of(&rt, &face(&entry.grants[0])).is_some());
    assert!(rect_of(&rt, &face(&entry.grants[1])).is_none());
    assert!(has_words(
        &rt,
        "A worker of a Fonso this app doesn\u{2019}t know"
    ));

    let mut rt = window_of((1280., 900.));
    let show = scenes::SCENES
        .iter()
        .find(|(name, _)| *name == "secrets-fleet-own")
        .unwrap()
        .1;
    rt.update(|s, _| show(s));
    settle(&mut rt, 4);
    let grant = rt
        .state
        .panes
        .sign_ins
        .secrets
        .book
        .entry("deploy-key")
        .unwrap()
        .fleet_grants
        .as_ref()
        .unwrap()
        .iter()
        .find(|grant| {
            matches!(
                &grant.holder,
                alfonso_core::wire::secrets::Holder::Agent { agent_id, workers: true }
                    if rt.state.agent(agent_id).is_some()
            )
        })
        .unwrap();
    let unknown_id = match &grant.holder {
        alfonso_core::wire::secrets::Holder::Agent { agent_id, .. } => agent_id.clone(),
        _ => unreachable!(),
    };
    let key = format!("secret-fleet-grant-avatar-{}", grant.grant_id);
    assert_face_before(&rt, &key, "A Fonso and its workers");
    rt.update(move |s, _| s.model.agents.retain(|agent| agent.id != unknown_id));
    settle(&mut rt, 3);
    assert!(rect_of(&rt, &key).is_none());
    assert!(has_words(&rt, "A Fonso and its workers"));
}

/// The element that holds the keyboard, by its key, and whether it shows
/// its ring.
fn focused(rt: &Runtime<App>) -> Option<(Option<String>, bool)> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .map(|e| (e.key, e.focus_visible))
}

#[test]
fn a_click_on_a_segment_draws_no_ring_and_an_arrow_then_does() {
    let mut rt = window_of((1250., 960.));
    rt.update(|s, _| s.show_view_keyed(super::super::TITLE));
    wait(&mut rt, "the Secrets choice is visible", |rt| {
        labelled(rt, "Secrets").is_some()
    });
    let secrets = labelled(&rt, "Secrets").unwrap();
    click(&mut rt, secrets);
    wait(&mut rt, "the Secrets subtab opened", |rt| {
        rt.state.panes.sign_ins.secrets.selected && focused(rt).is_some()
    });
    let (at, ring) = focused(&rt).unwrap();
    assert!(
        !ring,
        "a click on the Secrets segment drew a ring on {at:?}"
    );

    key(&mut rt, Key::Left);
    wait(&mut rt, "Left returns to Sign-ins & keys", |rt| {
        !rt.state.panes.sign_ins.secrets.selected
    });
    let (at, ring) = focused(&rt).expect("the switch keeps the keyboard");
    assert!(ring, "Left drew no ring on {at:?}");
}

#[test]
fn a_click_on_add_puts_the_keyboard_in_the_name_without_a_ring_and_tab_shows_it() {
    let mut rt = local_window();
    press(&mut rt, draw::ADD_KEY);
    wait(&mut rt, "the name field takes the keyboard", |rt| {
        focused(rt).is_some_and(|(at, _)| at.as_deref() == Some(form::NAME))
    });
    assert_eq!(focused(&rt), Some((Some(form::NAME.into()), false)));

    press(&mut rt, form::VALUE);
    assert_eq!(
        focused(&rt),
        Some((Some(form::VALUE.into()), false)),
        "a click in the secret's field drew a ring"
    );

    key(&mut rt, Key::Tab);
    let (at, ring) = focused(&rt).expect("Tab keeps the keyboard in the form");
    assert_ne!(at.as_deref(), Some(form::VALUE), "Tab left the field");
    assert!(ring, "Tab drew no ring on {at:?}");
}

#[test]
fn secrets_window_arrow_keys_switch_the_segmented_tabs() {
    let mut rt = window_of((1250., 960.));
    rt.update(|s, _| s.show_view_keyed(super::super::TITLE));
    wait(&mut rt, "the two Sign-ins choices are visible", |rt| {
        rect_of(rt, draw::TAB_KEY).is_some()
    });
    rt.update(|_, tx| tx.focus(draw::TAB_KEY, true));
    key(&mut rt, Key::Right);
    wait(&mut rt, "Right selects Secrets", |rt| {
        rt.state.panes.sign_ins.secrets.selected
    });
    key(&mut rt, Key::Left);
    wait(&mut rt, "Left returns to Sign-ins & keys", |rt| {
        !rt.state.panes.sign_ins.secrets.selected
    });
}

#[test]
fn secret_disclosure_keeps_the_arrow_while_a_store_confirmation_is_open() {
    let mut rt = window_of((1728., 1080.));
    let show = scenes::SCENES
        .iter()
        .find(|(name, _)| *name == "story-add-login")
        .expect("the add-login scene")
        .1;
    rt.update(|s, _| show(s));
    let control = "secrets-1-disclose-ops-sudo";
    wait(
        &mut rt,
        "the store confirmation and saved row are drawn",
        |rt| rect_of(rt, draw::CONFIRM).is_some() && rect_of(rt, control).is_some(),
    );
    let rect = rect_of(&rt, control).unwrap();
    let [x, y, w, h] = rect;
    rt.pointer_move(x + w / 2., y + h / 2.);
    assert_eq!(
        rt.cursor(),
        Cursor::Default,
        "a saved secret can't be opened during store confirmation"
    );
    click(&mut rt, rect);
    assert!(rt.state.panes.sign_ins.secrets.opened.is_none());

    press(&mut rt, "secrets-cancel-question");
    wait(&mut rt, "the store confirmation is gone", |rt| {
        rect_of(rt, draw::CONFIRM).is_none() && rect_of(rt, control).is_some()
    });
    let rect = rect_of(&rt, control).unwrap();
    let [x, y, w, h] = rect;
    rt.pointer_move(x + w / 2., y + h / 2.);
    assert_eq!(rt.cursor(), Cursor::Pointer, "the row can open again");
    click(&mut rt, rect);
    assert_eq!(
        rt.state.panes.sign_ins.secrets.opened.as_deref(),
        Some("ops-sudo")
    );
}

/// Where the place's title, the switch between the tabs and the Add button
/// are drawn on the open tab.
#[derive(Debug)]
struct Head {
    title: [f32; 4],
    switch: [f32; 4],
    add: [f32; 4],
}

fn head(rt: &Runtime<App>, add: &str) -> Head {
    let title = rt
        .elements()
        .into_iter()
        .find(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("sign-ins-") && key.ends_with("-title"))
        })
        .expect("the place's title is drawn");
    Head {
        title: title.rect,
        switch: rect_of(rt, draw::TAB_KEY).expect("the switch is drawn"),
        add: rect_of(rt, add).expect("the Add button is drawn"),
    }
}

/// The switch hugs its two segments: each as wide as its words, the picked
/// pill and both segments inside the groove's 2-point inset, and 2 points
/// between the segments so the one under the pointer can't paint over the
/// picked one's edge.
fn assert_switch_hugs_its_segments(rt: &Runtime<App>, tab: &str) {
    const INSET: f32 = 2.;
    let elements = rt.elements();
    let groove = elements
        .iter()
        .find(|e| e.key.as_deref() == Some(draw::TAB_KEY) && !e.exiting)
        .expect("the switch is drawn");
    let within = |e: &&rune::ElementInfo| {
        !e.exiting && e.path.starts_with(&groove.path) && e.path != groove.path
    };
    let segments: Vec<_> = elements
        .iter()
        .filter(within)
        .filter(|e| e.role == "radio")
        .collect();
    let [first, second] = segments.as_slice() else {
        panic!("{tab}: the switch has two segments, got {}", segments.len());
    };
    let pill = elements
        .iter()
        .filter(within)
        .find(|e| e.key.as_deref() == Some("indicator"))
        .expect("the picked pill is drawn");
    let picked = segments
        .iter()
        .find(|e| e.item_selected)
        .expect("one segment is picked");
    let [gx, gy, gw, gh] = groove.rect;
    let [px, py, pw, ph] = pill.rect;
    assert!(
        px >= gx + INSET - 0.01
            && py >= gy + INSET - 0.01
            && px + pw <= gx + gw - INSET + 0.01
            && py + ph <= gy + gh - INSET + 0.01,
        "{tab}: the picked pill {:?} must lie inside the groove {:?}",
        pill.rect,
        groove.rect
    );
    assert_eq!(
        pill.rect, picked.rect,
        "{tab}: the pill covers the picked segment"
    );
    let first_end = first.rect[0] + first.rect[2];
    let second_end = second.rect[0] + second.rect[2];
    assert!(
        (first.rect[0] - gx - INSET).abs() < 0.01 && (gx + gw - INSET - second_end).abs() < 0.01,
        "{tab}: the groove {:?} hugs its segments {:?} and {:?}",
        groove.rect,
        first.rect,
        second.rect
    );
    assert!(
        second.rect[0] - first_end >= 2. - 0.01,
        "{tab}: the segments {:?} and {:?} need 2 points between them",
        first.rect,
        second.rect
    );
    assert!(
        first.rect[2] > second.rect[2] + 20.,
        "{tab}: each segment is as wide as its own words, so Secrets is narrower than Sign-ins & keys, got {:.1} and {:.1}",
        first.rect[2],
        second.rect[2]
    );
}

#[test]
fn secrets_window_both_tabs_put_the_title_switch_and_add_button_in_one_place() {
    for size in [(1440., 900.), (760., 900.)] {
        let mut rt = place(size);
        wait(&mut rt, "the Sign-ins tab's Add button is drawn", |rt| {
            rect_of(rt, "sign-ins-add").is_some()
        });
        assert_switch_hugs_its_segments(&rt, "Sign-ins & keys");
        let sign_ins = head(&rt, "sign-ins-add");
        open_secrets(&mut rt, HOME);
        reply(&mut rt, "secret.list", LIST);
        wait(&mut rt, "the Secrets tab's Add button is drawn", |rt| {
            rect_of(rt, draw::ADD_KEY).is_some()
        });
        assert_switch_hugs_its_segments(&rt, "Secrets");
        let secrets = head(&rt, draw::ADD_KEY);
        assert_eq!(
            (sign_ins.title, sign_ins.switch),
            (secrets.title, secrets.switch),
            "at {size:?} the title and the switch stay in place when the tab changes: {sign_ins:?} then {secrets:?}"
        );
        // The two buttons' words differ, so only their right ends line up.
        let place_of = |[x, y, w, h]: [f32; 4]| [x + w, y, h];
        assert_eq!(
            place_of(sign_ins.add),
            place_of(secrets.add),
            "at {size:?} the Add button keeps its place at the end of the title's line: {sign_ins:?} then {secrets:?}"
        );
        assert_eq!(
            sign_ins.add[3],
            crate::ui::scale::CONTROL_REGULAR,
            "at {size:?} the Add button is the page's main command, at the form height"
        );
    }
}

#[test]
fn secrets_window_input_centers_the_text_line_in_its_frame() {
    let mut rt = local_window();
    press(&mut rt, draw::ADD_KEY);
    wait(&mut rt, "the key field is visible", |rt| {
        rect_of(rt, form::VALUE).is_some()
    });
    let elements = rt.elements();
    let editor = elements
        .iter()
        .find(|item| item.key.as_deref() == Some(form::VALUE))
        .unwrap();
    let parent = editor.path.rsplit_once('/').unwrap().0;
    let frame = elements.iter().find(|item| item.path == parent).unwrap();
    let top = editor.rect[1] - frame.rect[1];
    let bottom = frame.rect[1] + frame.rect[3] - editor.rect[1] - editor.rect[3];
    assert!(
        top > 2. && (top - bottom).abs() <= 1.,
        "the editor needs equal space above and below it, got {top:.2} and {bottom:.2}"
    );
}

/// The vault's recorded list `case` of keys for a port or an IP address, as
/// [`reply`] takes a sample.
fn ports_list(case: usize) -> String {
    let cases: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/secret-rule-port-vault-v1/list.json"
    ))
    .unwrap();
    cases[case].to_string()
}

/// Reads the page's list again, answered by the recorded list `case`.
fn list_again(rt: &mut Runtime<App>, case: usize) {
    rt.update(driver::refresh);
    reply(rt, "secret.home", HOME);
    reply(rt, "secret.list", &ports_list(case));
    settle(rt, 2);
}

/// A port or an IP address is asked for only once the vault's list says that
/// it would be taken. Until then the field says why under itself, and nothing
/// is sent.
#[test]
fn secrets_window_sends_a_port_only_to_a_vault_that_takes_one() {
    let mut rt = local_window();
    list_again(&mut rt, 1);
    press(&mut rt, draw::ADD_KEY);
    type_at(&mut rt, form::NAME, "nas-key");
    type_at(&mut rt, "secrets-host-0", "nas.home.example:8443/v1");
    type_at(&mut rt, form::VALUE, "desktop-store-test-value");
    key(&mut rt, Key::Enter);
    wait(
        &mut rt,
        "the field says that the vault takes no port",
        |rt| has_words(rt, rules::NO_PORTS),
    );
    let field = rect_of(&rt, "secrets-host-0").unwrap();
    let words = rect_of(&rt, form::HOST_PROBLEM).unwrap();
    let path = rect_of(&rt, "secrets-prefix-0").unwrap();
    assert!(
        words[1] >= field[1] + field[3] && words[1] + words[3] <= path[1],
        "the words stand right under their field: {field:?} {words:?} {path:?}"
    );
    quiet("a port isn't sent to a vault that would refuse it");
    wait_focus(&mut rt, "secrets-host-0");

    list_again(&mut rt, 0);
    key(&mut rt, Key::Enter);
    wait(&mut rt, "the Store question opened", |rt| {
        has_words(rt, "Store nas-key?")
    });
    press(&mut rt, draw::CONFIRM);
    let message = reply(&mut rt, "operator.op", STORED);
    assert_eq!(
        message["params"]["rules"],
        serde_json::json!([{"host": "nas.home.example", "path_prefix": "/v1", "port": 8443}])
    );
    assert!(message["params"].get("host").is_none());
    assert!(message["params"].get("port").is_none());
    reply(&mut rt, "secret.list", LIST);
}

/// A key that another computer can't hold yet names it as the page names it
/// elsewhere, and one whose address isn't allowed any more says so in place
/// of the general line for a secret that can't be read.
#[test]
fn secrets_window_says_what_keeps_a_key_from_use_under_its_name() {
    let mut rt = local_window();
    list_again(&mut rt, 2);
    wait(&mut rt, "an unpaired computer has no name here", |rt| {
        has_words(
            rt,
            "Not on a computer that isn’t paired here yet: CortexKit there needs an update.",
        )
    });
    let mut rt = scene_window("secrets-key-ports");
    let line = |rt: &Runtime<App>, words: &str| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.text.as_deref() == Some(words))
            .unwrap_or_else(|| panic!("“{words}” is drawn"))
            .rect
    };
    for (name, words) in [
        (
            "backup-box",
            "Not on studio yet: CortexKit there needs an update.",
        ),
        (
            "old-router",
            "This key can’t be used: its address isn’t allowed any more. Delete it and save it again.",
        ),
    ] {
        let (name, words) = (line(&rt, name), line(&rt, words));
        assert!(words[1] >= name[1] + name[3] - 0.5, "{name:?} {words:?}");
        assert!((words[0] - name[0]).abs() < 1., "{name:?} {words:?}");
    }
    assert!(!has_words(&rt, rules::CORRUPT));
    // Opened, the row still says it once.
    rt.update(|s, _| s.panes.sign_ins.secrets.opened = Some("old-router".into()));
    settle(&mut rt, 2);
    assert!(!has_words(&rt, rules::CORRUPT));
}

fn scene_window(name: &str) -> Runtime<App> {
    let mut rt = window_of((1250., 960.));
    let show = scenes::SCENES
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap()
        .1;
    rt.update(|s, _| show(s));
    settle(&mut rt, 4);
    rt
}

#[test]
fn secrets_window_keeps_empty_access_and_key_addresses_at_the_right_level() {
    let mut rt = scene_window("secrets-key-ports");
    let control = "secrets-1-disclose-mixed";
    let label = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(control))
            .and_then(|e| e.label.map(|label| label.to_string()))
            .unwrap()
    };
    let address_list = |rt: &Runtime<App>, prefix: &str| {
        rt.elements().iter().any(|e| {
            !e.exiting
                && e.text.as_deref().is_some_and(|text| {
                    text.starts_with(prefix)
                        && text.contains("192.0.2.10")
                        && text.contains("[2001:db8::1]:8443/v1")
                        && text.contains("api.example/v1")
                })
        })
    };
    wait(&mut rt, "the closed key's addresses show", |rt| {
        address_list(rt, "Used on ")
    });
    assert!(!has_words(&rt, rules::NONE_LISTED));
    assert!(label(&rt).contains(rules::NONE_LISTED));
    assert!(label(&rt).contains("Used on "));

    press(&mut rt, control);
    wait(
        &mut rt,
        "the opened key shows its empty permissions",
        |rt| has_words(rt, rules::NONE_LISTED),
    );
    assert!(address_list(&rt, "192.0.2.10"));
    assert!(!address_list(&rt, "Used on "));
    assert!(!label(&rt).contains(rules::NONE_LISTED));
    assert!(!label(&rt).contains("Used on "));
}

#[test]
fn secrets_window_store_requires_second_press_and_erases_the_value() {
    let mut rt = local_window();
    let clipboard = rune::clipboard::memory();
    clipboard.set_text("unchanged");
    rt.use_clipboard(&clipboard);
    let draft = Shown::version(&rt.state.drafts);
    let private = "desktop-store-test-value";
    let lines = log::capture(|| {
        press(&mut rt, draw::ADD_KEY);
        type_at(&mut rt, form::NAME, "new-key");
        type_at(&mut rt, "secrets-host-0", "x.test");
        type_at(&mut rt, form::VALUE, private);
        assert!(
            rt.state
                .panes
                .sign_ins
                .secrets
                .add
                .as_ref()
                .is_some_and(|form| !form.value.text.is_empty())
        );
        assert!(!rt.accessibility_json().to_string().contains(private));
        assert!(!format!("{:?}", rt.elements()).contains(private));
        key(&mut rt, Key::Command('a'));
        key(&mut rt, Key::Command('c'));
        assert_eq!(clipboard.content().unwrap().text(), "unchanged");
        key(&mut rt, Key::Enter);
        quiet("the first Store press must not send a request");
        wait(&mut rt, "the Store question opened", |rt| {
            has_words(rt, "Store new-key?")
        });
        press(&mut rt, draw::CONFIRM);
        assert!(
            rt.state
                .panes
                .sign_ins
                .secrets
                .add
                .as_ref()
                .unwrap()
                .value
                .text
                .is_empty()
        );
        key(&mut rt, Key::Enter);
        let message = reply(&mut rt, "operator.op", STORED);
        assert_eq!(message["params"]["op"], "admin.secret_put");
        assert_eq!(message["params"]["name"], "new-key");
        reply(&mut rt, "secret.list", LIST);
        wait(&mut rt, "Store closed the form", |rt| {
            rect_of(rt, form::VALUE).is_none()
        });
    });
    assert!(lines.iter().all(|line| !line.contains(private)));
    assert_eq!(
        Shown::version(&rt.state.drafts),
        draft,
        "no persistent draft was touched"
    );
    quiet("Store is never resent");
}

#[test]
fn secrets_window_site_and_sudo_store_once_and_erase_values() {
    for (kind, sample) in [("site_login", SITE_STORED), ("local_program", SUDO_STORED)] {
        let is_site = kind == "site_login";
        let mut rt = local_window();
        let clipboard = rune::clipboard::memory();
        clipboard.set_text("unchanged");
        rt.use_clipboard(&clipboard);
        let draft = Shown::version(&rt.state.drafts);
        let password = "sample-private-password";
        let code = "otpauth://totp/Test?secret=JBSWY3DPEHPK3PXP";
        let username = "sample-private-username";
        let lines = log::capture(|| {
            press(&mut rt, draw::ADD_KEY);
            offers_sudo(&mut rt, true);
            press(&mut rt, &format!("secrets-kind-{kind}"));
            type_at(&mut rt, form::NAME, "new-secret");
            if is_site {
                type_at(&mut rt, "secrets-site-0", "https://x.test");
                type_at(&mut rt, form::CODE, code);
                type_at(&mut rt, form::USERNAME, username);
                key(&mut rt, Key::Command('a'));
                key(&mut rt, Key::Command('c'));
                assert_eq!(clipboard.content().unwrap().text(), username);
                clipboard.set_text("unchanged");
            }
            type_at(&mut rt, form::VALUE, password);
            key(&mut rt, Key::Command('a'));
            key(&mut rt, Key::Command('c'));
            assert_eq!(clipboard.content().unwrap().text(), "unchanged");
            let tree = rt.accessibility_json().to_string();
            assert!(!tree.contains(password) && !tree.contains(code));
            key(&mut rt, Key::Enter);
            quiet("the first Store press must not send a request");
            wait(&mut rt, "the Store question opened", |rt| {
                has_words(rt, "Store new-secret?")
            });
            press(&mut rt, draw::CONFIRM);
            let form = rt.state.panes.sign_ins.secrets.add.as_ref().unwrap();
            assert!(
                form.value.text.is_empty()
                    && form.user.text.is_empty()
                    && form.code.text.is_empty()
            );
            key(&mut rt, Key::Enter);
            let message = reply(&mut rt, "operator.op", sample);
            assert_eq!(message["params"]["op"], "admin.secret_put");
            assert_eq!(message["params"]["name"], "new-secret");
            assert_eq!(message["params"]["kind"], kind);
            if is_site {
                assert_eq!(message["params"]["origin"], "https://x.test");
            } else {
                assert_eq!(
                    message["params"]["targets"],
                    serde_json::json!([{"user": "root"}])
                );
            }
            reply(&mut rt, "secret.list", LIST);
            wait(&mut rt, "Store closed the form", |rt| {
                rect_of(rt, form::VALUE).is_none()
            });
        });
        assert!(lines.iter().all(|line| {
            [password, code, username]
                .iter()
                .all(|value| !line.contains(value))
        }));
        assert_eq!(Shown::version(&rt.state.drafts), draft);
        quiet("Store is never resent");
    }
}

/// Has the open form offer a password for sudo or not, as on a Mac or Linux
/// and on Windows, whichever system runs the test.
fn offers_sudo(rt: &mut Runtime<App>, sudo: bool) {
    rt.update(|s, _| {
        s.panes
            .sign_ins
            .secrets
            .add
            .as_mut()
            .expect("an open form")
            .sudo = sudo
    });
    settle(rt, 2);
}

#[test]
fn secrets_window_offers_no_sudo_password_where_no_fonso_can_use_it() {
    let mut rt = local_window();
    press(&mut rt, draw::ADD_KEY);
    for sudo in [true, false] {
        offers_sudo(&mut rt, sudo);
        let kinds: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|el| !el.exiting)
            .filter_map(|el| el.key?.strip_prefix("secrets-kind-").map(str::to_owned))
            .collect();
        assert_eq!(kinds.contains(&"local_program".to_owned()), sudo);
        assert_eq!(kinds.len(), if sudo { 3 } else { 2 }, "{kinds:?}");
    }
}

#[test]
fn secrets_window_sudo_refusal_keeps_the_form_without_its_password() {
    let mut rt = local_window();
    press(&mut rt, draw::ADD_KEY);
    offers_sudo(&mut rt, true);
    press(&mut rt, "secrets-kind-local_program");
    type_at(&mut rt, form::NAME, "new-sudo");
    type_at(&mut rt, form::VALUE, "fixture-only-password");
    key(&mut rt, Key::Enter);
    press(&mut rt, draw::CONFIRM);
    reply(&mut rt, "operator.op", SUDO_SETTING_OFF);
    wait(&mut rt, "Store explained the refusal", |rt| {
        has_words(
            rt,
            "Turn on local programs for this vault first. The secret was cleared from this screen, so type it again to store it.",
        )
    });
    let add = rt.state.panes.sign_ins.secrets.add.as_ref().unwrap();
    assert_eq!(add.name.text, "new-sudo");
    assert!(add.value.text.is_empty());
    quiet("a refused Store is never resent");
}

#[test]
fn secrets_window_site_password_and_code_link_menu_disables_copy_and_cut() {
    let mut rt = local_window();
    press(&mut rt, draw::ADD_KEY);
    press(&mut rt, "secrets-kind-site_login");
    for (field, value) in [
        (form::VALUE, "test-password"),
        (form::CODE, "otpauth://totp/test"),
    ] {
        type_at(&mut rt, field, value);
        key(&mut rt, Key::Command('a'));
        let [x, y, _, h] = rect_of(&rt, field).unwrap();
        rt.secondary_down(x + 6., y + h / 2.);
        rt.secondary_up(x + 6., y + h / 2.);
        wait(&mut rt, "the field menu opened", |rt| {
            rt.popup_menu().is_some()
        });

        let form = rt.state.panes.sign_ins.secrets.add.as_ref().unwrap();
        let edit = if field == form::VALUE {
            &form.value
        } else {
            &form.code
        };
        assert_eq!(
            edit.range(),
            (0, value.len()),
            "the field still has a selection"
        );
        let menu = rt.popup_menu().unwrap();
        assert!(menu.find("paste").is_some_and(|item| item.is_enabled()));
        for id in ["cut", "copy"] {
            assert!(
                menu.find(id).is_none_or(|item| !item.is_enabled()),
                "{field} menu enabled {id}"
            );
        }
        rt.resolve_popup(None).unwrap();
        rt.frame(0.);
    }
}

#[test]
fn secrets_window_revoke_needs_the_question_and_a_second_press() {
    let mut rt = local_window();
    press(&mut rt, "secrets-1-disclose-desktop-key");
    press(&mut rt, "secrets-revoke-01HF7YAT000000000000000001");
    quiet("opening the Revoke question sends nothing");
    wait(&mut rt, "Revoke asks a question", |rt| {
        has_words(rt, "Revoke access to desktop-key?")
    });
    press(&mut rt, draw::CONFIRM);
    let revoke = reply(&mut rt, "operator.op", REVOKED);
    assert_eq!(revoke["params"]["op"], "admin.secret_revoke_grant");
    assert_eq!(revoke["params"]["grant_id"], "01HF7YAT000000000000000001");
    wait(&mut rt, "the revoke reply appears", |rt| {
        has_words(rt, "Revoked. The Fonso has to ask again.")
    });
}

#[test]
fn waiting_controls_saved_secret_delete_preview() {
    use crate::test_support::waiting::observe;

    let mut rt = local_window();
    press(&mut rt, "secrets-1-disclose-desktop-key");
    let key = "secrets-delete";
    rt.update(|_, tx| crate::ui::focus(tx, key));
    settle(&mut rt, 3);
    let seen = observe(
        &mut rt,
        key,
        |_| {
            REQUESTS
                .with_borrow(|calls| calls.len() == 1 && calls[0].1["method"] == "secret.delete")
        },
        |rt| {
            assert_eq!(
                reply(rt, "secret.delete", DELETE_PREVIEW)["params"],
                serde_json::json!({"name":"desktop-key"})
            );
        },
        |rt| has_words(rt, "Delete desktop-key?"),
    );
    let moved = seen.while_waiting();
    assert!(moved.is_empty(), "{moved:?}");
    assert!(seen.waits_with_focus(), "{:?}", seen.focus_problem());
    quiet("a delete statement alone must not send the commit");
}

#[test]
fn waiting_controls_saved_secret_delete_confirmation() {
    use crate::test_support::waiting::observe;

    for lost in [false, true] {
        let mut rt = local_window();
        press(&mut rt, "secrets-1-disclose-desktop-key");
        press(&mut rt, "secrets-delete");
        reply(&mut rt, "secret.delete", DELETE_PREVIEW);
        let key = draw::CONFIRM;
        wait(&mut rt, "Delete asks first", |rt| {
            has_words(rt, "Delete desktop-key?")
        });
        rt.update(|_, tx| crate::ui::focus(tx, key));
        settle(&mut rt, 3);
        let seen = observe(
            &mut rt,
            key,
            |_| {
                REQUESTS.with_borrow(|calls| {
                    calls.len() == 1 && calls[0].1["method"] == "secret.delete"
                })
            },
            |rt| {
                if lost {
                    unanswered::unanswered(rt, "secret.delete");
                } else {
                    let sent = reply(rt, "secret.delete", DELETED);
                    assert!(sent["params"]["envelope_b64url"].is_string());
                }
                reply(rt, "secret.list", LIST);
            },
            |rt| {
                has_words(
                    rt,
                    if lost {
                        "Couldn’t tell whether desktop-key was deleted. Look at the list before trying again."
                    } else {
                        "Deleted desktop-key."
                    },
                )
            },
        );
        let moved = seen.while_waiting();
        assert!(moved.is_empty(), "lost={lost}: {moved:?}");
        assert!(
            seen.waits_with_focus(),
            "lost={lost}: {:?}",
            seen.focus_problem()
        );
        quiet("Delete can’t be replayed automatically");
    }
}

#[test]
fn secrets_window_sends_a_delete_statement_then_one_unsigned_commit() {
    let mut rt = local_window();
    press(&mut rt, "secrets-1-disclose-desktop-key");
    press(&mut rt, "secrets-delete");
    let request = reply(&mut rt, "secret.delete", DELETE_PREVIEW);
    assert_eq!(request["params"], serde_json::json!({"name":"desktop-key"}));
    quiet("a delete statement alone must not send the commit");
    wait(
        &mut rt,
        "Delete asks before requesting the computer’s check",
        |rt| has_words(rt, "Delete desktop-key?"),
    );
    press(&mut rt, draw::CONFIRM);
    let commit = reply(&mut rt, "secret.delete", DELETED);
    assert_eq!(commit["params"].as_object().unwrap().len(), 1);
    assert!(commit["params"]["envelope_b64url"].is_string());
    wait(&mut rt, "the recorded confirmation reports success", |rt| {
        has_words(rt, "Deleted desktop-key.")
    });
    reply(&mut rt, "secret.list", LIST);
    quiet("Delete can’t be replayed automatically");
}

/// Delete stands on an opened secret only where the vault asks the person
/// here to confirm. A vault that has that off, doesn't say, or says it in a
/// way that can't be read sends the person to the phone. Before the vault
/// answers it shows neither.
#[test]
fn secrets_window_offers_delete_only_where_the_vault_confirms() {
    use alfonso_core::sign_ins::secrets::DELETE_ON_PHONE;
    const DELETE: &str = "secrets-delete";
    for (home, delete) in [
        (HOME, true),
        (
            include_str!("../../../../fixtures/secret-home-desktop-v1/home.off.json"),
            false,
        ),
        (
            r#"{"reply":{"result":{"home":true,"home_member_id":null}}}"#,
            false,
        ),
        (
            include_str!("../../../../fixtures/secret-home-desktop-v1/home.development.json"),
            false,
        ),
    ] {
        let mut rt = place((1250., 960.));
        let secrets = labelled(&rt, "Secrets").unwrap();
        click(&mut rt, secrets);
        wait(&mut rt, "the Secrets subtab opened", |rt| {
            rt.state.panes.sign_ins.secrets.selected
        });
        rt.update(driver::refresh);
        assert!(rect_of(&rt, DELETE).is_none() && !has_words(&rt, DELETE_ON_PHONE));
        reply(&mut rt, "secret.home", home);
        reply(&mut rt, "secret.list", LIST);
        press(&mut rt, "secrets-1-disclose-desktop-key");
        wait(&mut rt, "the opened secret's details", |rt| {
            has_words(rt, "WHO MAY USE IT")
        });
        assert_eq!(rect_of(&rt, DELETE).is_some(), delete, "{home}");
        assert_eq!(has_words(&rt, DELETE_ON_PHONE), !delete, "{home}");
    }
}

#[test]
fn secrets_window_elsewhere_never_reads_or_offers_changes() {
    let mut rt = window(ELSEWHERE);
    quiet("another computer’s vault must not be listed");
    wait(
        &mut rt,
        "the elsewhere state explains where to open Secrets",
        |rt| has_words(rt, "Fonso secrets are kept on another computer"),
    );
    assert!(rect_of(&rt, draw::ADD_KEY).is_none());
    assert!(rect_of(&rt, "secrets-delete").is_none());
}

/// A saved API key named `secret-NNN`, so the names sort in number order,
/// with `grants` agents allowed to use it.
fn long_secret(i: usize, grants: usize) -> Value {
    let grants: Vec<Value> = (0..grants)
        .map(|g| {
            serde_json::json!({
                "grant_id": format!("01HF7YAT{g:018}"), "agent_id": format!("agent-{g}"),
                "scope": {"kind": "head", "owner": "reserved:aft", "ref": "sample"},
                "coverage": "scope", "duration": "permanent", "last_use_ms": 1_699_999_000_000_i64,
            })
        })
        .collect();
    serde_json::json!({
        "name": format!("secret-{i:03}"), "kind": "agent_api_key", "state": "active",
        "host": "api.example.com", "location": "authorization_bearer",
        "grants": grants, "flow_grants": [], "incarnation": format!("{i:032x}"),
    })
}

/// Shows `entries` as the list the computer that keeps the secrets gave.
fn show_list(rt: &mut Runtime<App>, entries: Vec<Value>) {
    rt.update(move |s, _| {
        s.panes
            .sign_ins
            .secrets
            .book
            .set_list(alfonso_core::wire::secrets::decode_list(
                &serde_json::to_vec(&serde_json::json!({ "secrets": entries })).unwrap(),
            ));
    });
}

#[test]
fn secrets_window_keeps_only_the_secrets_near_sight_of_a_long_list() {
    let mut rt = local_window();
    show_list(&mut rt, (0..400).map(|i| long_secret(i, 0)).collect());
    let rows = |rt: &Runtime<App>, sight: bool| {
        rt.elements()
            .into_iter()
            .filter(|e| {
                !e.exiting
                    && e.role == "listitem"
                    && e.path.contains("secrets-1-inventory")
                    && (!sight || e.visible[3] > 0.)
            })
            .count()
    };
    let mounted = |rt: &Runtime<App>| rows(rt, false);
    let row = |i: usize| format!("secrets-1-disclose-secret-{i:03}");
    wait(&mut rt, "the top of the long list is in sight", |rt| {
        in_sight(rt, &row(0))
    });
    after_commits(&mut rt);
    assert!(
        in_sight(&rt, &row(0)),
        "the first secret left sight at rest"
    );
    assert!(
        rect_of(&rt, &row(399)).is_none(),
        "the last secret was built at the top"
    );
    assert!(
        mounted(&rt) < 60,
        "at rest at the top Secrets kept {} rows built",
        mounted(&rt)
    );
    let full = rows(&rt, true);
    assert!(
        full > 0,
        "the viewport must contain visible rows before scrolling"
    );
    type_at(&mut rt, "secrets-search", "secret-399");
    wait(
        &mut rt,
        "the search brought the last secret into sight",
        |rt| in_sight(rt, &row(399)),
    );
    assert_eq!(mounted(&rt), 1, "the search left other secrets built");
    press(&mut rt, "secrets-clear-search");
    wait(
        &mut rt,
        "clearing the search brought the first secret back",
        |rt| in_sight(rt, &row(0)),
    );
    let [x, y, w, h] = rect_of(&rt, &row(0)).unwrap();
    for _ in 0..30 {
        rt.wheel(x + w / 2., y + h / 2., -120.);
        rt.frame(1. / 60.);
    }
    wait(
        &mut rt,
        "the wheel took the first secret out of sight",
        |rt| !in_sight(rt, &row(0)),
    );
    after_commits(&mut rt);
    assert!(
        rows(&rt, true) >= full,
        "the wheel left blank space: {} rows in sight, {full} at the top",
        rows(&rt, true)
    );
    assert!(
        mounted(&rt) < 60,
        "at rest after the wheel Secrets kept {} rows built",
        mounted(&rt)
    );
}

#[test]
fn secrets_window_keeps_only_the_grants_near_sight_of_a_long_access_list() {
    let mut rt = local_window();
    show_list(&mut rt, vec![long_secret(0, 300), long_secret(1, 0)]);
    press(&mut rt, "secrets-1-disclose-secret-000");
    let prefix = "secrets-access-secret-000-";
    let grants = |rt: &Runtime<App>, sight: bool| {
        rt.elements()
            .into_iter()
            .filter(|e| {
                !e.exiting
                    && e.key.as_deref().is_some_and(|key| key.starts_with(prefix))
                    && (!sight || e.visible[3] > 0.)
            })
            .count()
    };
    let mounted = |rt: &Runtime<App>| grants(rt, false);
    let grant = |i: usize| format!("{prefix}{i}");
    wait(&mut rt, "opening the secret showed its first grant", |rt| {
        in_sight(rt, &grant(0))
    });
    after_commits(&mut rt);
    assert!(
        in_sight(&rt, &grant(0)),
        "the first grant left sight at rest"
    );
    assert!(
        rect_of(&rt, &grant(299)).is_none(),
        "the last grant was built at the top"
    );
    assert!(
        mounted(&rt) < 60,
        "at rest at the top the access list kept {} grants built",
        mounted(&rt)
    );
    let full = grants(&rt, true);
    assert!(
        full > 0,
        "the viewport must contain visible grants before scrolling"
    );
    let [x, y, w, h] = rect_of(&rt, &grant(0)).unwrap();
    for _ in 0..30 {
        rt.wheel(x + w / 2., y + h / 2., -120.);
        rt.frame(1. / 60.);
    }
    wait(
        &mut rt,
        "the wheel took the first grant out of sight",
        |rt| !in_sight(rt, &grant(0)),
    );
    after_commits(&mut rt);
    assert!(
        grants(&rt, true) >= full,
        "the wheel left blank space: {} grants in sight, {full} at the top",
        grants(&rt, true)
    );
    assert!(
        mounted(&rt) < 60,
        "at rest after the wheel the access list kept {} grants built",
        mounted(&rt)
    );
}

mod delete;
mod fleet;
mod reported_permissions;
mod site_icons;
mod there;
mod there_delete;
mod this_computer_only;
mod versions;

/// Forwarded to this computer, the opening lines say the sync setting is
/// unknown until the vault's settings answer, then follow them; and no
/// note closes the page under the list.
#[test]
fn the_forwarded_intro_follows_the_sync_setting_and_no_note_closes_the_page() {
    let mut rt = local_window();
    let computer = draw::computer(&rt.state).to_owned();
    let unknown = rules::intro(false, None, &computer);
    wait(&mut rt, "the intro says the secrets may be copied", |rt| {
        has_words(rt, &unknown)
    });
    // Answer the page's one request as a vault with sync turned on.
    let asked = rt.state.panes.sign_ins.sync.asks.clone().unwrap();
    assert_eq!(asked.len(), 1, "the place asks for the sync setting once");
    rt.update(move |s, _| {
        crate::panes::sign_ins::sync_setting::receive(
            s,
            asked[0],
            alfonso_core::sign_ins::secrets::sync_setting(br#"{"secrets_sync":true}"#),
        );
    });
    let synced = format!(
        "Secrets are API keys, website logins and sudo passwords your Fonsos can use without ever seeing them.\nAPI keys and site logins are copied to your other computers unless you keep them only here. Uses go through {computer}, and a Fonso needs your approval before it can use one."
    );
    wait(&mut rt, "the intro shows the synced forwarded line", |rt| {
        has_words(rt, &synced)
    });
    assert!(!has_words(&rt, &unknown), "the unknown line is gone");
    assert!(
        !rt.elements().iter().any(|e| !e.exiting
            && e.text
                .as_deref()
                .is_some_and(|text| text.contains("never shows a secret"))),
        "no note closes the page"
    );
    quiet("the sync answer sends nothing");
}

fn focused_key(rt: &mut Runtime<App>) -> Option<String> {
    let mut found = None;
    rt.update(|_, tx| found = tx.focused().map(str::to_owned));
    found
}

fn wait_focus(rt: &mut Runtime<App>, key: &str) {
    for _ in 0..30 {
        if focused_key(rt).as_deref() == Some(key) {
            return;
        }
        rt.frame(1. / 60.);
    }
    assert_eq!(focused_key(rt).as_deref(), Some(key), "keyboard in {key}");
}

fn leave_field(rt: &mut Runtime<App>, to: &str) {
    rt.update(move |_, tx| crate::ui::focus(tx, to));
    rt.frame(0.);
}

#[test]
fn secrets_window_short_service_key_checks_on_leave_and_save_never_first_typing() {
    use alfonso_core::sign_ins::secrets as rules;

    let mut rt = local_window();
    press(&mut rt, draw::ADD_KEY);
    wait(&mut rt, "the key field is visible", |rt| {
        rect_of(rt, form::VALUE).is_some()
    });
    type_at(&mut rt, form::NAME, "service-sample");
    type_at(&mut rt, "secrets-host-0", "api.example.com");

    // Typing for the first time shows no length line, even two bytes in.
    press(&mut rt, form::VALUE);
    for letter in ["a", "b"] {
        key(&mut rt, Key::Text(letter.into()));
    }
    rt.frame(0.);
    assert!(!has_words(&rt, rules::TOO_SHORT));
    assert!(
        rt.state
            .panes
            .sign_ins
            .secrets
            .add
            .as_ref()
            .unwrap()
            .problem
            .is_none()
    );

    // Leaving the field with only two bytes says why, and typing stays.
    leave_field(&mut rt, form::NAME);
    wait(&mut rt, "too-short line after leaving field", |rt| {
        has_words(rt, rules::TOO_SHORT)
    });
    assert_eq!(
        rt.state
            .panes
            .sign_ins
            .secrets
            .add
            .as_ref()
            .unwrap()
            .value
            .text,
        "ab"
    );

    // Save with a short key opens no review, sends nothing, keeps the text
    // and gives the keyboard to the key field. By pointer first:
    press(&mut rt, form::STORE);
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
    assert!(rt.state.panes.sign_ins.secrets.question.is_none());
    assert!(!has_words(&rt, "Store service-sample?"));
    assert!(has_words(&rt, rules::TOO_SHORT));
    assert_eq!(
        rt.state
            .panes
            .sign_ins
            .secrets
            .add
            .as_ref()
            .unwrap()
            .value
            .text,
        "ab"
    );
    wait_focus(&mut rt, form::VALUE);
    quiet("a short service key is never sent");

    // While editing after leaving, the line stays until long enough, then
    // goes at once without leaving the field again.
    for letter in ["c", "d", "e"] {
        key(&mut rt, Key::Text(letter.into()));
    }
    rt.frame(0.);
    assert!(has_words(&rt, rules::TOO_SHORT));
    for letter in ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "z"] {
        key(&mut rt, Key::Text(letter.into()));
    }
    rt.frame(0.);
    assert_eq!(
        rt.state
            .panes
            .sign_ins
            .secrets
            .add
            .as_ref()
            .unwrap()
            .value
            .text
            .len(),
        16
    );
    assert!(
        !has_words(&rt, rules::TOO_SHORT),
        "16 bytes clears the line"
    );

    // The floor is 16 bytes of UTF-8, not characters: seven two-byte
    // characters are 14 bytes, and the eighth reaches 16 bytes.
    key(&mut rt, Key::Command('a'));
    key(&mut rt, Key::Backspace);
    for _ in 0..7 {
        key(&mut rt, Key::Text("é".into()));
    }
    rt.frame(0.);
    assert_eq!(
        rt.state
            .panes
            .sign_ins
            .secrets
            .add
            .as_ref()
            .unwrap()
            .value
            .text
            .chars()
            .count(),
        7
    );
    assert!(
        has_words(&rt, rules::TOO_SHORT),
        "14 UTF-8 bytes are still short"
    );
    key(&mut rt, Key::Text("é".into()));
    rt.frame(0.);
    assert_eq!(
        rt.state
            .panes
            .sign_ins
            .secrets
            .add
            .as_ref()
            .unwrap()
            .value
            .text
            .chars()
            .count(),
        8
    );
    assert!(
        !has_words(&rt, rules::TOO_SHORT),
        "16 UTF-8 bytes are enough"
    );

    // And Save by Return in the field blocks a short key the same way.
    key(&mut rt, Key::Backspace);
    rt.frame(0.);
    key(&mut rt, Key::Enter);
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
    assert!(rt.state.panes.sign_ins.secrets.question.is_none());
    assert!(has_words(&rt, rules::TOO_SHORT));
    assert_eq!(
        rt.state
            .panes
            .sign_ins
            .secrets
            .add
            .as_ref()
            .unwrap()
            .value
            .text,
        "é".repeat(7)
    );
    wait_focus(&mut rt, form::VALUE);
    quiet("a short key by Return sends nothing either");
}

#[test]
fn secrets_window_short_length_rule_skips_basic_site_login_and_sudo() {
    use alfonso_core::sign_ins::secrets as rules;

    // Basic sign-in placement on an API key ("Sign in with this token").
    let mut rt = local_window();
    press(&mut rt, draw::ADD_KEY);
    press(&mut rt, "secrets-placement");
    wait(&mut rt, "placement choices open", |rt| {
        rect_of(rt, "secrets-placement-1").is_some()
    });
    press(&mut rt, "secrets-placement-1");
    type_at(&mut rt, form::NAME, "basic-token");
    type_at(&mut rt, "secrets-host-0", "api.example.com");
    type_at(&mut rt, "secrets-qualifier", "git");
    type_at(&mut rt, form::VALUE, "short");
    leave_field(&mut rt, form::NAME);
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
    assert!(
        !has_words(&rt, rules::TOO_SHORT),
        "Basic sign-in is never length-checked"
    );
    leave_field(&mut rt, form::VALUE);
    key(&mut rt, Key::Enter);
    wait(&mut rt, "Basic sign-in reaches its Store question", |rt| {
        has_words(rt, "Store basic-token?")
    });
    quiet("the review alone sends nothing");

    // Website sign-in password.
    let mut rt = local_window();
    press(&mut rt, draw::ADD_KEY);
    press(&mut rt, "secrets-kind-site_login");
    type_at(&mut rt, form::NAME, "site-login");
    type_at(&mut rt, "secrets-site-0", "https://x.test");
    type_at(&mut rt, form::USERNAME, "user");
    type_at(&mut rt, form::VALUE, "short");
    leave_field(&mut rt, form::NAME);
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
    assert!(
        !has_words(&rt, rules::TOO_SHORT),
        "a password has no 16-byte floor"
    );
    leave_field(&mut rt, form::VALUE);
    key(&mut rt, Key::Enter);
    wait(&mut rt, "site login reaches its Store question", |rt| {
        has_words(rt, "Store site-login?")
    });
    quiet("the review alone sends nothing");

    // Sudo password.
    let mut rt = local_window();
    press(&mut rt, draw::ADD_KEY);
    offers_sudo(&mut rt, true);
    press(&mut rt, "secrets-kind-local_program");
    type_at(&mut rt, form::NAME, "sudo-pass");
    type_at(&mut rt, form::VALUE, "short");
    leave_field(&mut rt, form::NAME);
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
    assert!(
        !has_words(&rt, rules::TOO_SHORT),
        "sudo password is never length-checked"
    );
    leave_field(&mut rt, form::VALUE);
    key(&mut rt, Key::Enter);
    wait(&mut rt, "sudo reaches its Store question", |rt| {
        has_words(rt, "Store sudo-pass?")
    });
    quiet("the review alone sends nothing");
}

#[test]
fn secrets_window_vault_replays_refusals_then_stores_corrected_key_under_same_name() {
    // Recorded `operator.op` replies in `secret-key-unusable-v1`, all
    // for name `service-sample` on `x.test`.
    const PLACEHOLDER: &str =
        include_str!("../../../../fixtures/secret-key-unusable-v1/operator.placeholder_text.json");
    const UNSENDABLE: &str = include_str!(
        "../../../../fixtures/secret-key-unusable-v1/operator.unsendable_character.json"
    );
    const TOO_SHORT_SAMPLE: &str =
        include_str!("../../../../fixtures/secret-key-unusable-v1/operator.too_short.json");
    const STORED_SAMPLE: &str =
        include_str!("../../../../fixtures/secret-key-unusable-v1/operator.stored.json");

    let mut rt = local_window();
    press(&mut rt, draw::ADD_KEY);
    type_at(&mut rt, form::NAME, "service-sample");
    type_at(&mut rt, "secrets-host-0", "x.test");

    for (sample, words) in [
        (
            PLACEHOLDER,
            Some("This isn’t a real key. Paste the key itself."),
        ),
        (
            UNSENDABLE,
            Some(
                "This key has a character that can’t be sent, such as a line break or an accent. Copy it again.",
            ),
        ),
        (
            TOO_SHORT_SAMPLE,
            Some(
                "This key is too short. A Fonso can only use service keys with at least 16 characters.",
            ),
        ),
        (STORED_SAMPLE, None),
    ] {
        type_at(&mut rt, form::VALUE, "abcdefghijklmnop");
        key(&mut rt, Key::Enter);
        wait(&mut rt, "Store question opens", |rt| {
            has_words(rt, "Store service-sample?")
        });
        press(&mut rt, draw::CONFIRM);
        let message = reply(&mut rt, "operator.op", sample);
        assert_eq!(message["params"]["op"], "admin.secret_put");
        assert_eq!(message["params"]["name"], "service-sample");
        assert_eq!(message["params"]["kind"], "agent_api_key");
        assert_eq!(message["params"]["host"], "x.test");
        match words {
            Some(words) => {
                wait(&mut rt, "the vault's refusal is drawn", |rt| {
                    has_words(rt, words)
                });
                let add = rt.state.panes.sign_ins.secrets.add.as_ref().unwrap();
                assert_eq!(
                    add.problem.as_deref(),
                    Some(words),
                    "refusal words stand alone"
                );
                assert_eq!(add.name.text, "service-sample", "the name stays free");
                assert!(add.value.text.is_empty());
                wait_focus(&mut rt, form::VALUE);
                quiet("a refused put is never sent again on its own");
            }
            None => {
                reply(&mut rt, "secret.list", LIST);
                wait(&mut rt, "Store closed the form", |rt| {
                    rt.state.panes.sign_ins.secrets.add.is_none()
                        && rect_of(rt, form::VALUE).is_none()
                });
                quiet("the corrected key is stored once");
            }
        }
    }
}

#[test]
fn secrets_window_unknown_key_unusable_reason_says_a_fonso_couldnt_use_it_then_stores() {
    const PLACEHOLDER: &str =
        include_str!("../../../../fixtures/secret-key-unusable-v1/operator.placeholder_text.json");
    const TOO_SHORT_SAMPLE: &str =
        include_str!("../../../../fixtures/secret-key-unusable-v1/operator.too_short.json");
    const STORED_SAMPLE: &str =
        include_str!("../../../../fixtures/secret-key-unusable-v1/operator.stored.json");

    // Both derived by editing only the named field of a recorded refusal's
    // reply, so the rest of the envelope is the vault's own.
    let mut unknown_reason: Value = serde_json::from_str(PLACEHOLDER).unwrap();
    unknown_reason["reply"]["result"]["error"]["reason"] = serde_json::json!("a_reason_from_later");
    let mut no_min_length: Value = serde_json::from_str(TOO_SHORT_SAMPLE).unwrap();
    no_min_length["reply"]["result"]["error"]["min_length"] = Value::Null;

    for recording in [unknown_reason, no_min_length] {
        let words = "A Fonso couldn’t use this key.";
        let mut rt = local_window();
        press(&mut rt, draw::ADD_KEY);
        type_at(&mut rt, form::NAME, "service-sample");
        type_at(&mut rt, "secrets-host-0", "x.test");
        type_at(&mut rt, form::VALUE, "abcdefghijklmnop");
        key(&mut rt, Key::Enter);
        wait(&mut rt, "Store question opens", |rt| {
            has_words(rt, "Store service-sample?")
        });
        press(&mut rt, draw::CONFIRM);
        reply(&mut rt, "operator.op", &recording.to_string());
        wait(&mut rt, "the unusable-key line is drawn", |rt| {
            has_words(rt, words)
        });
        assert_eq!(
            rt.state
                .panes
                .sign_ins
                .secrets
                .add
                .as_ref()
                .unwrap()
                .problem
                .as_deref(),
            Some(words)
        );
        wait_focus(&mut rt, form::VALUE);
        quiet("a refused put is never resent");

        // A corrected key under the same name goes again and is stored.
        type_at(&mut rt, form::VALUE, "abcdefghijklmnopq");
        key(&mut rt, Key::Enter);
        wait(&mut rt, "Store question opens again", |rt| {
            has_words(rt, "Store service-sample?")
        });
        press(&mut rt, draw::CONFIRM);
        reply(&mut rt, "operator.op", STORED_SAMPLE);
        reply(&mut rt, "secret.list", LIST);
        wait(
            &mut rt,
            "Store closed the form after a corrected key",
            |rt| rt.state.panes.sign_ins.secrets.add.is_none(),
        );
        quiet("nothing resent");
    }
}

#[test]
fn secrets_service_key_unusable_scenes_draw_their_lines_at_wide_and_narrow_sizes() {
    use alfonso_core::sign_ins::secrets as rules;

    for size in [(1440., 900.), (760., 900.)] {
        let mut rt = window_of(size);
        for (scene, words) in [
            ("secrets-service-key-too-short", rules::TOO_SHORT),
            (
                "secrets-service-key-unusable-refused",
                "This isn’t a real key. Paste the key itself.",
            ),
        ] {
            let show = scenes::SCENES
                .iter()
                .find(|(name, _)| *name == scene)
                .unwrap_or_else(|| panic!("scene {scene} exists"))
                .1;
            rt.update(move |s, _| show(s));
            settle(&mut rt, 4);
            assert!(has_words(&rt, words), "{scene} at {size:?} draws {words}");
        }
    }
}

/// A secret being typed, and one the vault is storing, stand while another
/// window leaves the page or closes, and the answer still arrives.
#[test]
fn a_secret_and_its_answer_stand_while_another_window_leaves_or_closes() {
    REQUESTS.with_borrow_mut(Vec::clear);
    let (mut rt, b) = two_windows();
    rt.use_clipboard(&rune::clipboard::memory());
    rt.update(|s, tx| {
        s.open_view_keyed(super::super::TITLE, tx);
        stand_in(s);
    });
    in_window(&mut rt, &b, |s, tx| {
        s.open_view(crate::views::place_key(super::super::TITLE), tx);
    });
    settle(&mut rt, 3);
    open_secrets(&mut rt, HOME);
    reply(&mut rt, "secret.list", LIST);
    press(&mut rt, draw::ADD_KEY);
    type_at(&mut rt, form::NAME, "new-key");
    type_at(&mut rt, "secrets-host-0", "x.test");
    type_at(&mut rt, form::VALUE, "desktop-store-test-value");

    in_window(&mut rt, &b, |s, tx| {
        s.press_view(crate::views::place_key("Fleet"), tx);
    });
    settle(&mut rt, 3);
    let typed = rt.state.panes.sign_ins.secrets.add.as_ref();
    let typed = typed.expect("the form was thrown away as the other window left");
    assert_eq!(typed.value.text, "desktop-store-test-value");

    press(&mut rt, form::VALUE);
    key(&mut rt, Key::Enter);
    wait(&mut rt, "the Store question opened", |rt| {
        has_words(rt, "Store new-key?")
    });
    press(&mut rt, draw::CONFIRM);
    assert!(rt.request_close_window(&b));
    settle(&mut rt, 2);
    reply(&mut rt, "operator.op", STORED);
    reply(&mut rt, "secret.list", LIST);
    wait(&mut rt, "Store closed the form", |rt| {
        rect_of(rt, form::VALUE).is_none()
    });
}

/// Nothing keeps a half-typed secret, so the question before a restart names
/// its form, and the page with it stays in sight.
#[test]
fn a_secret_being_typed_is_named_before_a_restart() {
    use alfonso_core::app_update::Unfinished;

    let mut rt = local_window();
    assert!(crate::unfinished::list(&rt.state).is_empty());
    press(&mut rt, draw::ADD_KEY);
    type_at(&mut rt, form::VALUE, "half a secret");
    assert_eq!(crate::unfinished::list(&rt.state), [Unfinished::Form]);
    assert!(crate::unfinished::on_page(&rt.state, crate::state::FIRST));
}
