//! The dialog for one connection in a settled window whose calls go to a
//! recorded stand-in for Service Connections: what it reads, each write
//! sent once at a press the input gate lets through (and never from a
//! look-only window), a declined check that leaves the row as it was, Show
//! older, and the keys. An "Allow" that counts on all of the person's computers
//! is in [`for_all`].

use std::cell::RefCell;
use std::sync::Arc;

use alfonso_core::gate::Gate;
use alfonso_core::panes::connection_rules::{self as rules, View};
use alfonso_core::wire::connection_rules::{Effect, NewRule, RuleEffect, Scope};
use rune::{ClipboardContent, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::{
    ADD, ADD_RULE, DOMAIN, EFFECT, SHOW_OLDER, TO, WHAT, WHO, opened, rule_button_key, setting_key,
    stop_key,
};
use crate::screen_tests::{click, rect_of, window_of};
use crate::state::App;

mod for_all;

const OPS: &[u8] = include_bytes!("../../../fixtures/person-action-rules-v1.10/app-ops.json");
const CONNECTION: &str = "shared";
/// The served title of the setting the sample calls Other actions.
const OTHERS_SERVED: &str = "Actions without their own setting";

fn sample(name: &str) -> Value {
    if let Some(case) = name.strip_prefix("unavailable/") {
        let all: Value = serde_json::from_slice(include_bytes!(
            "../../../fixtures/person-action-rules-v1.10/unavailable-actions.json"
        ))
        .unwrap();
        return all[case].clone();
    }
    let all: Value = serde_json::from_slice(OPS).expect("the pinned sample");
    all[name].clone()
}

/// The reply the sample `name` records, as the client hands it over.
fn reply(name: &str) -> Result<Vec<u8>, CallError> {
    let case = sample(name);
    let frame = if case.get("reply").is_some() {
        case["reply"].clone()
    } else {
        case
    };
    let body = &frame["body"];
    if frame["type"] == "Error" {
        let mut error = ErrorBody::new(
            body["code"].as_str().unwrap(),
            body["message"].as_str().unwrap(),
        );
        error.detail = body.get("detail").cloned();
        Err(CallError::Module(error))
    } else {
        Ok(serde_json::to_vec(body).unwrap())
    }
}

/// What the stand-in answers with, and what it was asked.
struct Plexus {
    /// The sample `policies.set` answers with.
    set: &'static str,
    /// The sample `rules.add` answers with.
    add: &'static str,
    /// The history's pages, oldest last, as the management surface wraps
    /// them; each read takes the next.
    pages: Vec<Value>,
    /// Every request, as `(method, params)`.
    asked: Vec<(String, Value)>,
}

thread_local! {
    static PLEXUS: RefCell<Plexus> = const {
        RefCell::new(Plexus { set: "policies_set", add: "rules_add", pages: Vec::new(), asked: Vec::new() })
    };
}

fn answer(request: &alfonso_core::wire::Request) -> Option<Result<Vec<u8>, CallError>> {
    let body: Value = serde_json::from_slice(&request.2).unwrap();
    let method = body["method"].as_str().unwrap().to_owned();
    PLEXUS.with_borrow_mut(|plexus| {
        plexus.asked.push((method.clone(), body["params"].clone()));
        Some(match method.as_str() {
            "policies.list" => {
                let listed = sample("policies_list")["reply"]["body"].clone();
                Ok(serde_json::to_vec(&json!({ "result": listed })).unwrap())
            }
            "audit.list" => {
                let page = if plexus.pages.is_empty() {
                    sample("audit_list")["reply"]["body"].clone()
                } else {
                    plexus.pages.remove(0)
                };
                Ok(serde_json::to_vec(&json!({ "result": page })).unwrap())
            }
            "policies.set" => reply(plexus.set),
            "rules.add" => reply(plexus.add),
            "permissions.revoke" => Ok(br#"{"outcome":"revoked"}"#.to_vec()),
            other => panic!("an unexpected request {other}"),
        })
    })
}

fn asked(method: &str) -> Vec<Value> {
    PLEXUS.with_borrow(|plexus| {
        plexus
            .asked
            .iter()
            .filter(|(asked, _)| asked == method)
            .map(|(_, params)| params.clone())
            .collect()
    })
}

fn writes() -> usize {
    ["policies.set", "rules.add", "permissions.revoke"]
        .iter()
        .map(|method| asked(method).len())
        .sum()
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

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn description(rt: &Runtime<App>, label: &str) -> Option<String> {
    rt.accessibility_tree()
        .nodes
        .into_iter()
        .find(|(_, node)| node.label() == Some(label))
        .and_then(|(_, node)| node.description().map(str::to_owned))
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

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .and_then(|e| e.key)
}

fn state(rt: &Runtime<App>) -> Option<&rules::State> {
    let window = rt.state.windows.first_id();
    opened(&rt.state, window).map(|opened| &opened.state)
}

/// A settled window with the dialog for the sample's connection open, once
/// both its reads answered.
fn window(set: &'static str, add: &'static str, pages: Vec<Value>) -> Runtime<App> {
    PLEXUS.with_borrow_mut(|plexus| {
        plexus.set = set;
        plexus.add = add;
        plexus.pages = pages;
        plexus.asked.clear();
    });
    let mut rt = window_of((1250., 1400.));
    rt.use_clipboard(&rune::clipboard::memory());
    rt.update(|s, tx| {
        s.data.connection_rules.calls = Some(Arc::new(answer));
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        super::open(
            s,
            CONNECTION,
            "Test Mail \u{b7} work".into(),
            "nowhere".into(),
            tx,
        );
    });
    wait(&mut rt, "the settings and the history show", |rt| {
        shows(rt, OTHERS_SERVED) && shows(rt, "Send mail \u{b7} bob@example.com")
    });
    // Picks the gate has seen so far belong to no press of this test.
    let _ = crate::gate::take_authorized();
    rt
}

fn settle(rt: &mut Runtime<App>) {
    for _ in 0..10 {
        rt.frame(1. / 60.);
    }
}

fn refresh(rt: &mut Runtime<App>, case: &str) {
    let rows = alfonso_core::wire::connection_rules::policies_reply(reply(case)).unwrap();
    rt.update(|s, tx| {
        super::opened_mut(s, tx.window_key())
            .unwrap()
            .state
            .listed_answered(Ok(rows));
        tx.instant();
    });
    rt.frame(0.);
}

#[test]
fn a_mail_send_refresh_removes_general_allow_and_cannot_spend_an_old_press() {
    let mut rt = window("policies_set", "rules_add", Vec::new());
    let calls: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/email-send-v1.2/calls.json"
    ))
    .unwrap();
    let read = |rt: &mut Runtime<App>, reply: &Value| {
        let rows = alfonso_core::wire::connection_rules::decode_policies(
            &serde_json::to_vec(reply).unwrap(),
        )
        .unwrap();
        rt.update(|s, tx| {
            super::opened_mut(s, tx.window_key())
                .unwrap()
                .state
                .listed_answered(Ok(rows));
            tx.instant();
        });
        rt.frame(0.);
    };
    let mail = &calls["policies_list"]["reply"];
    let mut before = mail.clone();
    let send = before["policies"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["action"] == "send_message")
        .unwrap();
    assert_eq!(
        send.as_object_mut().unwrap().remove("email_send"),
        Some(json!(true))
    );
    read(&mut rt, &before);
    press(&mut rt, &setting_key("send_message"));
    assert!(rect_of(&rt, "menu-item-2").is_some());
    read(&mut rt, mail);
    // Choose Allow from the old menu. Its request must be refused before
    // the gate even though this action still has the same name.
    assert!(rect_of(&rt, "menu-item-2").is_some());
    press(&mut rt, "menu-item-1");
    settle(&mut rt);
    assert_eq!(writes(), 0);
    assert!(crate::gate::take_authorized().is_empty());
    assert!(shows(
        &rt,
        "Allowed by address, on an email\u{2019}s card. Permissions lists them."
    ));
    press(&mut rt, &setting_key("send_message"));
    assert!(rect_of(&rt, "menu-item-1").is_some());
    assert!(rect_of(&rt, "menu-item-2").is_none());
    press(&mut rt, "menu-item-1");
    settle(&mut rt);
    assert_eq!(
        asked("policies.set"),
        [json!({"action":"send_message","connection_id":CONNECTION,"effect":"block"})]
    );
    assert_eq!(writes(), 1);
}

#[test]
fn unavailable_setting_keeps_only_the_two_restrictions_and_saved_rules_are_removable() {
    let mut rt = window(
        "unavailable/policies_set_ask_first",
        "rules_add",
        Vec::new(),
    );
    refresh(&mut rt, "unavailable/policies_list");
    press(&mut rt, &setting_key("send"));
    assert!(rect_of(&rt, "menu-item-1").is_some());
    assert!(rect_of(&rt, "menu-item-2").is_none());
    press(&mut rt, "menu-item-0");
    settle(&mut rt);
    assert_eq!(
        asked("policies.set"),
        [sample("unavailable/policies_set_ask_first")["request"]["params"].clone()]
    );
    refresh(&mut rt, "unavailable/policies_list_after_narrowing");
    assert!(rect_of(&rt, &setting_key("send")).is_none());
    assert!(rect_of(&rt, &setting_key("*")).is_some());
    let rule = "plxr_fixture_unavailable_deny";
    press(&mut rt, &rule_button_key(rule));
    settle(&mut rt);
    assert_eq!(asked("permissions.revoke"), [json!({"id": rule})]);
    assert_eq!(writes(), 2);
}

#[test]
fn unavailable_action_never_becomes_every_action_or_sends_an_old_draft() {
    for deny in [false, true] {
        let mut rt = window("policies_set", "rules_add", Vec::new());
        fill_form(&mut rt, 0, "bob@example.test", deny);
        refresh(&mut rt, "unavailable/policies_list");
        rt.update(super::press_add);
        settle(&mut rt);
        assert_eq!(writes(), 0);
        assert!(crate::gate::take_authorized().is_empty());
        assert!(!shows(&rt, rules::EVERY_ACTION));
        assert!(shows(&rt, "Unavailable"));
        press(&mut rt, WHAT);
        assert!(rect_of(&rt, "menu-item-1").is_some());
        assert!(rect_of(&rt, "menu-item-2").is_none());
    }
}

#[test]
fn unavailable_refusal_names_the_action_instead_of_suggesting_a_retry() {
    let mut rt = window(
        "unavailable/policies_set_unavailable",
        "unavailable/rules_add_unavailable",
        Vec::new(),
    );
    press(&mut rt, &setting_key("send"));
    press(&mut rt, "menu-item-1");
    settle(&mut rt);
    assert_eq!(
        asked("policies.set"),
        [sample("unavailable/policies_set_unavailable")["request"]["params"].clone()]
    );
    assert!(shows(&rt, "Not changed. This action is unavailable."));
    fill_form(&mut rt, 0, "bob@example.test", false);
    press(&mut rt, ADD);
    settle(&mut rt);
    assert_eq!(
        asked("rules.add"),
        [sample("unavailable/rules_add_unavailable")["request"]["params"].clone()]
    );
    assert!(shows(&rt, "Not added. This action is unavailable."));
    assert_eq!(writes(), 2);
}

#[test]
fn the_dialog_reads_its_connection_once_and_shows_the_samples() {
    let mut rt = window("policies_set", "rules_add", Vec::new());
    settle(&mut rt);
    assert_eq!(
        asked("policies.list"),
        [json!({ "connection_id": CONNECTION })]
    );
    assert_eq!(
        asked("audit.list"),
        [json!({ "connection_id": CONNECTION })]
    );
    for words in [
        "Test Mail \u{b7} work",
        rules::SUBTITLE,
        "Send mail",
        rules::SAME_AS_OTHERS,
        "bob@example.com",
        "Anyone at example.com",
        rules::REVOKE,
        rules::REMOVE,
        rules::NOT_ALLOWED,
        rules::KEPT,
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    assert!(
        !shows(&rt, rules::SHOW_OLDER),
        "the sample has no older page"
    );
    assert_eq!(writes(), 0, "opening writes nothing");
}

/// Opens Add a rule and fills it for `who` (the menu's row), the Send
/// action, `typed` in To, and `deny`.
fn fill_form(rt: &mut Runtime<App>, who: usize, typed: &str, deny: bool) {
    press(rt, ADD_RULE);
    wait(rt, "the form shows", |rt| {
        state(rt).is_some_and(|state| state.form().is_some())
    });
    press(rt, WHO);
    press(rt, &format!("picker-row-{who}"));
    press(rt, WHAT);
    // The connection's actions: inspect, navigate, send.
    press(rt, "menu-item-2");
    wait(rt, "Send is picked", |rt| {
        state(rt)
            .and_then(|state| state.form())
            .is_some_and(|form| form.what == "send" && form.who.is_some())
    });
    if deny {
        rt.update(|s, tx| super::pick_effect(s, 1, tx));
        rt.frame(0.);
    }
    press(rt, TO);
    rt.paste_content(ClipboardContent::new(typed));
    rt.frame(0.);
    let typed = typed.to_owned();
    wait(rt, "the field holds what was typed", move |rt| {
        let window = rt.state.windows.first_id();
        opened(&rt.state, window).is_some_and(|opened| opened.to.text == typed)
    });
}

#[test]
fn each_write_is_sent_once_at_a_press_the_gate_lets_through() {
    let mut rt = window("policies_set", "rules_add_deny", Vec::new());

    press(&mut rt, &rule_button_key("plxr_fixture"));
    settle(&mut rt);
    assert_eq!(
        asked("permissions.revoke"),
        [json!({ "id": "plxr_fixture" })]
    );
    assert_eq!(
        crate::gate::take_authorized(),
        [rules::revoke_operation("plxr_fixture")]
    );

    press(&mut rt, &setting_key("send"));
    // Ask first, Allow, Block.
    press(&mut rt, "menu-item-2");
    settle(&mut rt);
    assert_eq!(
        asked("policies.set"),
        [json!({ "connection_id": CONNECTION, "action": "send", "effect": "block" })]
    );
    assert_eq!(
        crate::gate::take_authorized(),
        [rules::set_operation(CONNECTION, "send", Effect::Block)]
    );

    // No Fonso may send mail to anyone at example.com.
    fill_form(&mut rt, 0, "example.com", true);
    press(&mut rt, DOMAIN);
    let sentence = "No Fonso may send mail to anyone at example.com.";
    assert_eq!(description(&rt, rules::ADD_RULE).as_deref(), Some(sentence));
    assert!(!shows(&rt, sentence));
    press(&mut rt, ADD);
    settle(&mut rt);
    assert_eq!(
        asked("rules.add"),
        [sample("rules_add_deny")["request"]["params"].clone()]
    );
    let rule = NewRule {
        action: "send".into(),
        agent: None,
        target: Some(("email".into(), Scope::Domain, "example.com".into())),
        effect: RuleEffect::Deny,
    };
    assert_eq!(
        crate::gate::take_authorized(),
        [rules::add_operation(CONNECTION, &rule)]
    );
    wait(&mut rt, "added: back to the first view", |rt| {
        state(rt).is_some_and(|state| state.view == View::Overview)
    });
    assert_eq!(
        asked("policies.list").len(),
        4,
        "the rules were read again after each write"
    );
    settle(&mut rt);
    assert_eq!(writes(), 3, "nothing is sent again");
}

#[test]
fn the_fields_share_edges_and_dont_move_when_the_effect_changes() {
    let mut rt = window("policies_set", "rules_add", Vec::new());
    fill_form(&mut rt, 0, "maya@example.com", false);
    let bounds = |rt: &Runtime<App>| {
        [super::SURFACE, EFFECT, WHO, WHAT, super::draw::TO_FRAME]
            .map(|key| rect_of(rt, key).unwrap())
    };
    let before = bounds(&rt);
    for field in &before[3..] {
        assert_eq!(
            (field[0], field[2], field[3]),
            (before[2][0], before[2][2], before[2][3])
        );
    }
    assert_eq!(before[1][0] + before[1][2], before[2][0] + before[2][2]);
    let halves: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            !e.exiting
                && e.role == "radio"
                && matches!(e.label.as_deref(), Some(rules::ALLOW | rules::DONT_ALLOW))
        })
        .map(|e| e.rect)
        .collect();
    let [allow, deny] = halves.as_slice() else {
        panic!("two effect choices: {halves:?}")
    };
    assert!((allow[2] - deny[2]).abs() < 0.1);
    assert!((deny[0] + deny[2] - (before[1][0] + before[1][2] - 2.)).abs() < 0.1);
    assert!(shows(&rt, alfonso_core::panes::computer_check::badge()));
    let sentence = "Any Fonso may send mail to maya@example.com.";
    assert_eq!(description(&rt, rules::ADD_RULE).as_deref(), Some(sentence));
    assert!(!shows(&rt, sentence));

    click(&mut rt, *deny);
    wait(&mut rt, "the prohibition is drawn", |rt| {
        description(rt, rules::ADD_RULE).as_deref()
            == Some("No Fonso may send mail to maya@example.com.")
    });
    assert_eq!(bounds(&rt), before);
    assert!(!shows(&rt, alfonso_core::panes::computer_check::badge()));
    assert_eq!(writes(), 0);
}

#[test]
fn the_tick_names_only_a_complete_domain_and_a_public_one_can_be_unchecked() {
    for (typed, label) in [
        ("maya@example.com", "Everyone at example.com"),
        ("maya@example", "Everyone at this domain"),
        ("gmail.com", "Everyone at gmail.com"),
    ] {
        let mut rt = window("policies_set", "public_mail_domain", Vec::new());
        fill_form(&mut rt, 0, typed, false);
        let checkbox = |rt: &Runtime<App>| {
            rt.elements()
                .into_iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some(DOMAIN))
                .unwrap()
        };
        assert_eq!(checkbox(&rt).role, "checkbox");
        assert_eq!(checkbox(&rt).label.as_deref(), Some(label));
        press(&mut rt, DOMAIN);
        if typed != "gmail.com" {
            continue;
        }
        press(&mut rt, ADD);
        let error = "Many people share gmail.com, so only an exact address can be allowed.";
        wait(&mut rt, error, |rt| shows(rt, error));
        let error = rt
            .elements()
            .into_iter()
            .find(|e| e.role == "alert" && e.text.as_deref() == Some(error))
            .unwrap();
        let field = rect_of(&rt, super::draw::TO_FRAME).unwrap();
        assert!(field[1] + field[3] <= error.rect[1] && error.rect[1] < checkbox(&rt).rect[1]);
        press(&mut rt, DOMAIN);
        assert!(state(&rt).unwrap().form().unwrap().line.is_none());
        assert!(!state(&rt).unwrap().form().unwrap().domain);
        assert_eq!(asked("rules.add").len(), 1);
    }
}

#[test]
fn tab_walks_the_fields_and_return_and_escape_keep_their_actions() {
    let mut rt = window("policies_set", "rules_add_deny", Vec::new());
    fill_form(&mut rt, 0, "example.com", true);
    press(&mut rt, WHO);
    key(&mut rt, Key::Escape);
    wait(&mut rt, "Who has focus again", |rt| {
        focused(rt).as_deref() == Some(WHO)
    });
    rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    });
    rt.frame(0.);
    assert!(
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.focused && e.label.as_deref() == Some(rules::DONT_ALLOW))
    );
    for stop in [WHO, WHAT, TO, DOMAIN, ADD] {
        key(&mut rt, Key::Tab);
        assert_eq!(focused(&rt).as_deref(), Some(stop));
    }
    key(&mut rt, Key::Escape);
    wait(&mut rt, "Escape went back without saving", |rt| {
        state(rt).is_some_and(|state| state.view == View::Overview)
    });
    assert_eq!(writes(), 0);
    fill_form(&mut rt, 0, "example.com", true);
    press(&mut rt, DOMAIN);
    press(&mut rt, TO);
    key(&mut rt, Key::Enter);
    wait(&mut rt, "Return added the rule", |_| {
        asked("rules.add").len() == 1
    });
    assert_eq!(
        asked("rules.add"),
        [sample("rules_add_deny")["request"]["params"].clone()]
    );
}

fn who(rt: &Runtime<App>) -> Option<rules::Who> {
    state(rt).and_then(|state| state.form())?.who.clone()
}

/// Who opens the fleet's searchable list over the dialog: typing narrows
/// it, Return picks and gives the keyboard back to Who, and Escape or a
/// press outside closes the list and leaves the form as it was.
#[test]
fn who_is_picked_from_a_searchable_list_that_closes_before_its_dialog() {
    use crate::ui::picker::{FIELD, PANEL};
    let mut rt = window("policies_set", "rules_add", Vec::new());
    press(&mut rt, ADD_RULE);
    wait(&mut rt, "the form shows", |rt| {
        state(rt).is_some_and(|state| state.form().is_some())
    });
    let picked = rt.state.model.agents[1].clone();
    let open = |rt: &mut Runtime<App>| {
        press(rt, WHO);
        wait(rt, "the search field has the keyboard", |rt| {
            focused(rt).as_deref() == Some(FIELD)
        });
    };

    open(&mut rt);
    assert!(shows(&rt, rules::ANY_ALFONSO));
    key(&mut rt, Key::Text(picked.name.clone()));
    settle(&mut rt);
    key(&mut rt, Key::Enter);
    settle(&mut rt);
    assert_eq!(who(&rt), Some(rules::Who::Alfonso(picked.id.clone())));
    assert!(rect_of(&rt, PANEL).is_none());
    assert_eq!(focused(&rt).as_deref(), Some(WHO));

    open(&mut rt);
    key(&mut rt, Key::Escape);
    settle(&mut rt);
    assert!(rect_of(&rt, PANEL).is_none(), "Escape closes the list");
    assert!(state(&rt).is_some_and(|state| state.form().is_some()));
    assert_eq!(focused(&rt).as_deref(), Some(WHO));

    // Outside the list and outside the dialog.
    open(&mut rt);
    click(&mut rt, [4., 1390., 4., 4.]);
    settle(&mut rt);
    assert!(rect_of(&rt, PANEL).is_none(), "a press outside closes it");
    assert!(state(&rt).is_some_and(|state| state.form().is_some()));
    assert_eq!(who(&rt), Some(rules::Who::Alfonso(picked.id)));
    assert_eq!(writes(), 0);
}

/// Whatever a server sends as a title, the form's words stay inside it.
#[test]
fn no_title_or_name_leaves_the_form() {
    for scene in [
        "connection-rules-add-paragraph",
        "connection-rules-add-longest",
    ] {
        for size in [(1250., 800.), (520., 600.)] {
            let mut rt = crate::screen_tests::buttons::scene(scene, size);
            settle(&mut rt);
            let elements = rt.elements();
            let dialog = elements
                .iter()
                .find(|e| e.key.as_deref() == Some("dialog-edge"))
                .expect("the dialog is drawn");
            let within = format!("{}/", dialog.path);
            let dialog = dialog.rect;
            let words: Vec<_> = elements
                .iter()
                .filter(|e| !e.exiting && e.path.starts_with(&within) && e.text.is_some())
                .collect();
            assert!(words.len() > 6, "{scene}: the form's words are found");
            for e in words {
                assert!(
                    e.rect[0] >= dialog[0] && e.rect[0] + e.rect[2] <= dialog[0] + dialog[2],
                    "{scene} at {size:?}: {:?} at {:?} leaves {dialog:?}",
                    e.text,
                    e.rect
                );
            }
            let what = rect_of(&rt, WHAT).expect("What is drawn");
            assert!(what[3] <= 40., "{scene}: What takes one line, not {what:?}");
        }
    }
}

#[test]
fn a_look_only_window_sends_nothing() {
    let mut rt = window("policies_set", "rules_add", Vec::new());
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press(&mut rt, &rule_button_key("plxr_fixture_deny"));
    press(&mut rt, &setting_key("*"));
    press(&mut rt, "menu-item-0");
    fill_form(&mut rt, 0, "bob@example.com", false);
    press(&mut rt, ADD);
    key(&mut rt, Key::Enter);
    settle(&mut rt);
    assert_eq!(writes(), 0);
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn a_declined_check_leaves_the_row_as_it_was_and_says_so() {
    let mut rt = window("policies_set_check_declined", "check_declined", Vec::new());
    let declined = alfonso_core::panes::computer_check::DID_NOT_COMPLETE;
    press(&mut rt, &setting_key("send"));
    press(&mut rt, "menu-item-1");
    let line = format!("Not changed. {declined}.");
    wait(&mut rt, "the row says the check was declined", |rt| {
        shows(rt, &line)
    });
    assert_eq!(asked("policies.set").len(), 1);
    assert_eq!(asked("policies.list").len(), 1, "nothing changed to read");
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some(&setting_key("send"))
                && e.label.as_deref() == Some("Send mail, Block")),
        "the row still shows the setting in force"
    );

    fill_form(&mut rt, 1, "bob@example.com", false);
    let bounds = rect_of(&rt, super::SURFACE);
    press(&mut rt, ADD);
    let line = format!("Not added. {declined}.");
    wait(&mut rt, "the form says the check was declined", |rt| {
        shows(rt, &line)
    });
    assert_eq!(rect_of(&rt, super::SURFACE), bounds);
    let foot = rect_of(&rt, crate::dialog::FOOT).unwrap();
    let status = rect_of(&rt, super::draw::STATUS).unwrap();
    assert!(foot[1] <= status[1] && status[1] + status[3] <= foot[1] + foot[3]);
    assert!(
        state(&rt).is_some_and(|state| state.form().is_some()),
        "the form stays"
    );
    settle(&mut rt);
    assert_eq!(writes(), 2, "nothing is sent again");
}

/// Add a rule… and a rule's own button are compact commands in the Ask
/// dialog's outlined face, beside the heading and the rule they act on.
#[test]
fn the_dialogs_commands_are_compact_and_outlined() {
    let rt = window("policies_set", "rules_add", Vec::new());
    let p = *rt.state.palette;
    let elements = rt.elements();
    for control in [ADD_RULE.to_owned(), rule_button_key("plxr_fixture")] {
        let button = elements
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(control.as_str()))
            .unwrap_or_else(|| panic!("{control} is drawn"));
        assert_eq!(button.role, "button", "{control}");
        assert_eq!(button.rect[3], crate::ui::scale::CONTROL_SMALL, "{control}");
        assert_eq!(button.border_color, Some(p.action_rule), "{control}");
        let inside = format!("{}/", button.path);
        let words = elements
            .iter()
            .find(|e| !e.exiting && e.path.starts_with(&inside) && e.text.is_some())
            .unwrap_or_else(|| panic!("{control} draws its words"));
        let shown = words.text.as_deref().unwrap_or_default();
        assert!(
            crate::screen_tests::offers(button, shown),
            "{control}: {:?}",
            button.label
        );
        assert!(!words.text_cut, "{control}");
    }
}

#[test]
fn show_older_shows_what_is_held_then_reads_the_next_page() {
    let entry = sample("audit_list")["reply"]["body"]["entries"][0].clone();
    let page = |ids: std::ops::Range<i64>, next: Value| {
        let entries: Vec<Value> = ids
            .rev()
            .map(|id| {
                let mut entry = entry.clone();
                entry["journal_id"] = json!(id);
                entry
            })
            .collect();
        json!({ "entries": entries, "next_cursor": next })
    };
    let mut rt = window(
        "policies_set",
        "rules_add",
        vec![page(10..17, json!("c-10")), page(1..10, Value::Null)],
    );
    let shown = |rt: &Runtime<App>| state(rt).map_or(0, |state| state.entries().len());
    assert_eq!(shown(&rt), rules::FIRST);
    assert!(rect_of(&rt, &super::entry_key(12)).is_some());
    assert!(rect_of(&rt, &super::entry_key(11)).is_none());
    press(&mut rt, SHOW_OLDER);
    wait(&mut rt, "the older page shows", |rt| shown(rt) == 16);
    assert_eq!(
        asked("audit.list"),
        [
            json!({ "connection_id": CONNECTION }),
            json!({ "connection_id": CONNECTION, "cursor": "c-10" }),
        ]
    );
    assert!(rect_of(&rt, &super::entry_key(1)).is_some());
    assert!(rect_of(&rt, SHOW_OLDER).is_none(), "nothing older");
}

/// The history used to say nothing about how a card ended. The rows for a
/// timeout and a withdrawal now carry the service's own explanation.
#[test]
fn a_card_that_ended_or_was_withdrawn_says_so_in_its_row() {
    let all: Value = serde_json::from_str(include_str!(
        "../../../fixtures/person-action-rules-v1.13/app-ops.json"
    ))
    .unwrap();
    let page = all["audit_list"]["reply"]["body"].clone();
    let rt = window("policies_set", "rules_add", vec![page]);
    for (id, said) in [
        (8, "The approval was withdrawn"),
        (7, "The approval expired"),
    ] {
        let row = rt.elements().into_iter().find(|element| {
            !element.exiting && element.key.as_deref() == Some(&super::entry_key(id))
        });
        let label = row.and_then(|row| row.label).expect("the call's row");
        assert!(label.ends_with(&format!(" \u{b7} {said}")), "{label}");
    }
}

#[test]
fn the_keys_walk_the_list_open_a_menu_add_a_rule_and_go_back() {
    let mut rt = window("policies_set", "rules_add", Vec::new());
    key(&mut rt, Key::Down);
    assert_eq!(focused(&rt), Some(super::action_key("inspect")));
    key(&mut rt, Key::Enter);
    wait(&mut rt, "Return opened the action's menu", |rt| {
        rt.state
            .windows
            .first()
            .menu
            .as_ref()
            .is_some_and(|menu| menu.anchored_to(&setting_key("inspect")))
    });
    key(&mut rt, Key::Escape);
    wait(&mut rt, "the menu closed", |rt| {
        rt.state.windows.first().menu.is_none()
    });
    for _ in 0..5 {
        key(&mut rt, Key::Down);
    }
    assert_eq!(focused(&rt), Some(super::rule_key("plxr_fixture_deny")));
    key(&mut rt, Key::Enter);
    assert_eq!(focused(&rt), Some(rule_button_key("plxr_fixture_deny")));
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Down);
    let entry = stop_key(&rules::Stop::Entry(6));
    assert_eq!(focused(&rt), Some(entry));
    key(&mut rt, Key::Enter);
    wait(&mut rt, "Return opened the call", |rt| {
        state(rt).is_some_and(|state| state.view == View::Entry(6))
    });
    assert!(shows(&rt, "Allowed"));
    key(&mut rt, Key::Escape);
    wait(&mut rt, "Escape went back", |rt| {
        state(rt).is_some_and(|state| state.view == View::Overview)
    });
    key(&mut rt, Key::Text("a".into()));
    wait(&mut rt, "a opened Add a rule", |rt| {
        state(rt).is_some_and(|state| state.form().is_some())
    });
    key(&mut rt, Key::Escape);
    wait(&mut rt, "Escape went back from Add a rule", |rt| {
        state(rt).is_some_and(|state| state.view == View::Overview)
    });
    key(&mut rt, Key::Escape);
    wait(&mut rt, "Escape closed the dialog", |rt| {
        state(rt).is_none()
    });
    assert_eq!(writes(), 0);
}
