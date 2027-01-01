//! The start page driven through a window with recorded replies: when it
//! stands, that it sends nothing itself, and the whole way from a sign-in to
//! the first Fonso, by pointer and by keyboard alone.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use alfonso_core::gate::Gate;
use alfonso_core::panes::start::{First, Later};
use alfonso_core::sign_ins::state::{
    Effect, InventoryWatch, Read, ReadKind, SessionWatch, WriteBody, WriteId,
};
use alfonso_core::wire::fleet::IdentityUpdate;
use alfonso_core::wire::{Link, Op};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::scenes::{all_archived, catalog, held, new_computer};
use super::*;
use crate::dialog::Dialog;
use crate::panes::commands::new_alfonso::tests::{Answers, Calls, reply, sent, writes};
use crate::panes::sign_ins::{Told, told};
use crate::screen_tests::{click, rect_of, settle, window_starting};
use crate::state::FIRST;

/// What went to the vault, in place of its route.
#[derive(Default)]
struct Vault {
    starts: Vec<(WriteId, Value)>,
    session: Option<SessionWatch>,
    inventory: Option<InventoryWatch>,
    lists: Vec<Read>,
}

thread_local! {
    static VAULT: RefCell<Vault> = RefCell::default();
}

fn record(effect: Effect) {
    VAULT.with_borrow_mut(|vault| match effect {
        Effect::Read(read) if matches!(read.kind, ReadKind::List) => vault.lists.push(read),
        Effect::Read(_) | Effect::WatchInventory(_) => {}
        Effect::WatchSession(watch) => vault.session = Some(watch),
        Effect::Write {
            id,
            body: WriteBody::Plain((_, _, body)),
            ..
        } => vault
            .starts
            .push((id, serde_json::from_slice(&body).unwrap())),
        _ => panic!("only a sign-in's start goes to the vault here"),
    });
}

/// The words of Routing's reply: no model until a plan has reached it.
#[derive(Clone, Default)]
struct Routing(Rc<RefCell<Option<Value>>>);

impl Routing {
    fn lists(&self, harness: &'static str) {
        *self.0.borrow_mut() = Some(json!(harness));
    }

    fn answer(&self, params: &Value) -> Vec<u8> {
        let on = self.0.borrow().as_ref() == Some(&params["harness"]);
        let models = if on {
            json!([{"provider": "openai", "model": "gpt-5.6", "service_tiers": ["standard"]}])
        } else {
            json!([])
        };
        json!({"result": {"catalog_version": "1", "runner_module": params["runner_module"],
            "models": models}})
        .to_string()
        .into_bytes()
    }
}

struct Rig {
    rt: Runtime<App>,
    calls: Calls,
    routing: Routing,
}

/// A window on a computer that only ran setup, over the vault's list `rows`.
fn rig(rows: Vec<Value>) -> Rig {
    VAULT.with_borrow_mut(|vault| *vault = Vault::default());
    let (calls, routing) = (Calls::default(), Routing::default());
    let (seen, routes) = (calls.clone(), routing.clone());
    let answers = Answers {
        registers: &["create-rootless-with-explicit-id"],
        assigns: &["create-workspace-with-first-project"],
        hired: "hire-rootless-project-head",
    };
    let mut rt = window_starting((1728., 1080.), move |s| {
        new_computer(s);
        let watch = super::super::sign_ins::stand_in(s, rows, catalog(), false);
        VAULT.with_borrow_mut(|vault| vault.inventory = Some(watch));
        s.panes.sign_ins.run_effect = Some(|_, effect, _| record(effect));
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| -> Result<_, CallError> {
            if op == Op::RoutingHeadChoices {
                return Ok(routes.answer(&params));
            }
            // The samples recorded other names for what was made: the reply
            // to a write names what that write asked for.
            let mut answer: Value =
                serde_json::from_slice(&reply(&seen, &answers, op, params.clone())?).unwrap();
            for name in ["projectId", "workspaceId", "name"] {
                if answer["result"].get(name).is_some() && params.get(name).is_some() {
                    answer["result"][name] = params[name].clone();
                }
            }
            Ok(answer.to_string().into_bytes())
        }));
    });
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    settle(&mut rt, 3);
    crate::gate::take_authorized();
    Rig { rt, calls, routing }
}

fn until(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..400 {
        if ready(rt) {
            return;
        }
        rt.frame(0.05);
    }
    panic!("never reached: {what}");
}

fn stands(rt: &Runtime<App>) -> bool {
    rect_of(rt, PAGE_KEY).is_some()
}

fn says(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .and_then(|e| e.key)
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 2);
}

fn press(rt: &mut Runtime<App>, control: &str) {
    until(rt, control, |rt| rect_of(rt, control).is_some());
    let rect = rect_of(rt, control).unwrap();
    click(rt, rect);
    settle(rt, 2);
}

/// Whether the control `key` stands and takes a press.
fn on(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key) && !e.disabled)
}

fn adding(rt: &Runtime<App>) -> bool {
    matches!(
        rt.state.windows.first().dialog.as_ref(),
        Some(Dialog::AddSignIn(_))
    )
}

fn form(rt: &Runtime<App>) -> Option<&hire::Opened> {
    match rt.state.windows.first().dialog.as_ref() {
        Some(Dialog::Hire(form)) => Some(form),
        _ => None,
    }
}

fn chatgpt() -> Value {
    held("chatgpt:openai", "ChatGPT", Some("ada@example.com"), "ok")
}

/// The vault answers the sign-in the Add dialog started, as its recorded
/// session does: a page to open, then that it is done, then the new list.
fn sign_in_completes(rig: &mut Rig) {
    let (id, body) = VAULT.with_borrow(|vault| vault.starts.last().cloned().expect("a start"));
    assert_eq!(body["params"]["id"], "chatgpt:openai");
    rig.rt.update(move |s, tx| {
        let started = json!({"session": "web", "mode": "loopback", "url": "https://auth.example/"});
        told(s, Told::Started(id, started), tx);
    });
    settle(&mut rig.rt, 2);
    let watch = VAULT.with_borrow(|vault| vault.session.clone().expect("a session"));
    rig.routing.lists("opencode2");
    rig.rt.update(move |s, tx| {
        let done = json!({"event": "done", "id": "chatgpt:openai", "identity": {}, "notes": []});
        told(s, Told::Session(watch, done), tx);
    });
    let watch = VAULT.with_borrow(|vault| vault.inventory.expect("the vault's notices"));
    rig.rt.update(move |s, tx| {
        let changed = json!({"kind": "changed", "epoch": "one", "seq": 1, "version": "1"});
        told(s, Told::Changed(watch, changed), tx);
    });
    let list = VAULT.with_borrow_mut(|vault| vault.lists.pop().expect("the list is read again"));
    rig.rt.update(move |s, tx| {
        let rows = json!({"result": {"rows": [chatgpt()]}});
        told(s, Told::Read(list, rows), tx);
    });
    until(&mut rig.rt, "the Add dialog closed", |rt| !adding(rt));
}

/// The words the first Fonso's hire is checked by.
const PURPOSE: &str = "Keeps my week in order.";

/// What one press on Hire sent: today's writes, in today's order.
fn check_the_hire(rig: &Rig) {
    assert_eq!(
        writes(&rig.calls),
        [
            Op::ProjectRegister,
            Op::ProjectAssignWorkspace,
            Op::CoreAgentHire
        ]
    );
    let register = &sent(&rig.calls, Op::ProjectRegister)[0];
    assert!(crate::screen_tests::is_new_id(
        &register["projectId"],
        "pj-personal"
    ));
    assert_eq!(register["roots"], json!([]), "no folder");
    let assign = &sent(&rig.calls, Op::ProjectAssignWorkspace)[0];
    assert_eq!(assign["workspaceName"], "Personal");
    let hired = &sent(&rig.calls, Op::CoreAgentHire)[0];
    assert_eq!(
        hired["persona"],
        json!({"package": "@cortexkit/persona-assistant"}),
        "named by its package, which installs it when it is missing"
    );
    assert_eq!(hired["name"], "Assistant");
    assert_eq!(hired["purpose"], PURPOSE);
    assert_eq!(hired["harness"], "opencode2");
    assert_eq!(hired["model"]["model"], "gpt-5.6");
    assert_eq!(
        hired["placement"],
        json!({"project_id": register["projectId"]})
    );
    assert_eq!(hired.get("start_folder"), None);
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1, "one press, one operation: {passed:?}");
}

/// The new Fonso stands in Focus with the keyboard in its message box, though
/// the list of Fonsos names it only a little later, and the page is gone for
/// good.
fn check_the_new_fonso(rig: &mut Rig) {
    const NEW: &str = "agent_00000003";
    until(&mut rig.rt, "the new Fonso's page", |rt| {
        rt.state.windows.first().dialog.is_none() && *rt.state.windows.first().focus == NEW
    });
    assert!(!stands(&rig.rt), "the page came back");
    assert_eq!(rig.rt.state.view_of(FIRST).template_name(), "Focus");
    for _ in 0..5 {
        rig.rt.frame(0.05);
        assert!(!stands(&rig.rt));
    }
    list(&mut rig.rt, &[NEW]);
    // The box is the new Fonso's own, and the window counts its person as
    // typing there.
    let typing = |rt: &Runtime<App>| {
        let typed_in = *rt.state.windows.first().chat_typing;
        typed_in.is_some_and(|pane| {
            let words = crate::chat::composer::words_key(pane, NEW);
            rect_of(rt, &words).is_some() && focused(rt).is_some()
        })
    };
    until(&mut rig.rt, "the keyboard in its message box", typing);
    for _ in 0..5 {
        rig.rt.frame(0.05);
        assert!(!stands(&rig.rt));
    }
    assert!(typing(&rig.rt));
}

/// The list of Fonsos answers with `ids`.
fn list(rt: &mut Runtime<App>, ids: &[&str]) {
    let agents = ids
        .iter()
        .map(|id| {
            serde_json::from_value(json!({
                "agentId": id, "displayName": id, "tag": "", "labels": [], "role": "head",
            }))
            .unwrap()
        })
        .collect();
    rt.update(move |s, _| {
        s.data.apply_fleet_identity(IdentityUpdate::Listed(agents));
        *s.model = crate::source::model(&s.data, 100_000);
        s.refresh_views();
    });
    settle(rt, 2);
}

/// The whole way by pointer: a sign-in is added, step 2 opens, the assistant
/// is chosen, New Fonso stands at its last step with the right answers, one
/// press on Hire sends what it sends today, and the new Fonso opens.
#[test]
fn a_new_person_signs_in_and_hires_a_first_fonso() {
    let mut rig = rig(Vec::new());
    assert!(says(&rig.rt, rules::WELCOME));
    assert!(says(&rig.rt, rules::PLAN_FIRST));
    assert!(!on(&rig.rt, first_key(First::Assistant)));

    press(&mut rig.rt, &plan_key("chatgpt:openai"));
    until(&mut rig.rt, "the Add dialog", adding);
    assert!(
        VAULT.with_borrow(|vault| vault.starts.is_empty()),
        "opening it starts nothing"
    );
    key(&mut rig.rt, Key::Enter);
    sign_in_completes(&mut rig);
    assert!(says(&rig.rt, "Signed in as ada@example.com"));
    assert!(rect_of(&rig.rt, &plan_key("chatgpt:openai")).is_none());
    until(&mut rig.rt, "step 2", |rt| {
        on(rt, first_key(First::Assistant))
    });

    press(&mut rig.rt, first_key(First::Assistant));
    let opened = form(&rig.rt).expect("New Fonso at its last step");
    assert_eq!(
        opened.steps().unwrap().rules.crumbs(),
        ["New Fonso", "Personal (new)", "Personal (new)"]
    );
    assert!(says(&rig.rt, "Assistant"), "the persona, before its list");
    until(&mut rig.rt, "the form's reads", |rt| {
        form(rt).is_some_and(hire::Opened::ready)
    });
    assert!(writes(&rig.calls).is_empty(), "nothing is made before Hire");
    key(&mut rig.rt, Key::Text(PURPOSE.into()));
    press(&mut rig.rt, hire::HIRE);
    check_the_hire(&rig);
    check_the_new_fonso(&mut rig);
}

/// A model listed on the first page is not proof that its program can
/// start. The form must also have this computer's current permission.
#[test]
fn the_first_hire_waits_for_the_program_even_if_the_model_was_already_listed() {
    let mut rig = rig(Vec::new());
    press(&mut rig.rt, &plan_key("chatgpt:openai"));
    until(&mut rig.rt, "the Add dialog", adding);
    key(&mut rig.rt, Key::Enter);
    sign_in_completes(&mut rig);
    until(&mut rig.rt, "step 2", |rt| {
        on(rt, first_key(First::Assistant))
    });
    press(&mut rig.rt, first_key(First::Assistant));
    until(&mut rig.rt, "the form's reads", |rt| {
        form(rt).is_some_and(hire::Opened::ready)
    });
    key(&mut rig.rt, Key::Text(PURPOSE.into()));
    let programs = |rt: &mut Runtime<App>, reply: &'static str| {
        rt.update(move |s, _| {
            crate::source::programs::recorded_here(s, serde_json::from_str(reply).unwrap());
        });
        settle(rt, 4);
    };
    programs(
        &mut rig.rt,
        include_str!("../../../fixtures/chat-hosts-v1/runner-not-answering.json"),
    );
    assert!(!on(&rig.rt, hire::HIRE));
    assert!(writes(&rig.calls).is_empty());
    programs(
        &mut rig.rt,
        include_str!("../../../fixtures/chat-hosts-v1/all-ready.json"),
    );
    until(&mut rig.rt, "the program can hire", |rt| on(rt, hire::HIRE));
    assert!(writes(&rig.calls).is_empty());
    press(&mut rig.rt, hire::HIRE);
    check_the_hire(&rig);
    check_the_new_fonso(&mut rig);
}

/// From sign-in to the first Fonso without using a pointer.
#[test]
fn the_whole_way_works_by_keyboard_alone() {
    let mut rig = rig(Vec::new());
    key(&mut rig.rt, Key::Tab);
    assert_eq!(focused(&rig.rt), Some(plan_key("chatgpt:openai")));
    key(&mut rig.rt, Key::Enter);
    until(&mut rig.rt, "the Add dialog", adding);
    until(&mut rig.rt, "its search", |rt| focused(rt).is_some());
    key(&mut rig.rt, Key::Enter);
    sign_in_completes(&mut rig);
    until(&mut rig.rt, "step 2", |rt| {
        on(rt, first_key(First::Assistant))
    });
    key(&mut rig.rt, Key::Tab);
    assert_eq!(
        focused(&rig.rt).as_deref(),
        Some(first_key(First::Assistant)),
        "Tab starts at what is still to do"
    );
    key(&mut rig.rt, Key::Text(" ".into()));
    until(&mut rig.rt, "the form's reads", |rt| {
        form(rt).is_some_and(hire::Opened::ready)
    });
    until(&mut rig.rt, "the first field", |rt| {
        focused(rt).as_deref() == Some(hire::PURPOSE)
    });
    key(&mut rig.rt, Key::Text(PURPOSE.into()));
    crate::screen_tests::press_return(&mut rig.rt, true);
    settle(&mut rig.rt, 4);
    check_the_hire(&rig);
    check_the_new_fonso(&mut rig);
}

/// Tab starts at the first step, past the question above it, and goes on
/// through the others as they stand, over the cards that can't be pressed
/// yet, to the links.
#[test]
fn tab_goes_through_the_buttons_in_reading_order() {
    let mut rig = rig(Vec::new());
    let mut order = vec![
        plan_key("chatgpt:openai"),
        plan_key("oauth:anthropic"),
        plan_key("oauth:google"),
        ADD.to_owned(),
    ];
    order.extend([Later::Phone, Later::Backup].map(|l| later_key(l).into()));
    for control in order {
        key(&mut rig.rt, Key::Tab);
        assert_eq!(focused(&rig.rt), Some(control));
    }
    // The letters that act on panes do nothing: there is none.
    key(&mut rig.rt, Key::Text("g".into()));
    assert!(!*rig.rt.state.windows.first().pane_letters);
}

/// The partner's folder comes first; its answer fills New Fonso and makes
/// nothing.
#[test]
fn a_project_partner_asks_for_its_folder_then_opens_new_fonso() {
    let mut rig = rig(vec![chatgpt()]);
    // Only Claude Code has a model here: New Fonso opens on it.
    rig.routing.lists("claude-code");
    until(&mut rig.rt, "step 2", |rt| {
        on(rt, first_key(First::Partner))
    });
    press(&mut rig.rt, first_key(First::Partner));
    assert!(form(&rig.rt).is_none(), "the folder comes first");
    rig.rt
        .resolve_file_dialog(Some(PathBuf::from("/fixture/planting")))
        .expect("the folder picker");
    until(&mut rig.rt, "New Fonso", |rt| {
        form(rt).is_some_and(hire::Opened::ready)
    });
    let opened = form(&rig.rt).unwrap();
    assert_eq!(
        opened.steps().unwrap().rules.crumbs(),
        ["New Fonso", "Projects (new)", "planting (new)"]
    );
    assert!(says(&rig.rt, "Claude Code"));
    assert!(says(&rig.rt, "Software Head"));
    assert!(writes(&rig.calls).is_empty());

    // Esc goes back to the project step, where the answers can be changed.
    key(&mut rig.rt, Key::Escape);
    assert!(matches!(
        rig.rt.state.windows.first().dialog.as_ref(),
        Some(Dialog::Commands(_))
    ));
}

/// The first frames of a start with Fonsos never hold the page, and neither
/// does a list that failed, comes late or misses a computer.
#[test]
fn a_failed_or_missing_list_never_shows_this_page() {
    let shown = |before: fn(&mut App)| {
        let mut rt = window_starting((1100., 760.), move |s| {
            new_computer(s);
            super::super::sign_ins::stand_in(s, Vec::new(), catalog(), false);
            before(s);
        });
        let first = stands(&rt);
        settle(&mut rt, 3);
        assert_eq!(first, stands(&rt), "it changed by itself");
        first
    };
    assert!(shown(|_| {}), "a list that was read and is empty");
    assert!(
        !shown(|s| *s.data.fleet = Default::default()),
        "not read yet"
    );
    assert!(
        !shown(|s| {
            s.data
                .fleet
                .apply(IdentityUpdate::Failed("It timed out.".into()));
        }),
        "the read failed"
    );
    assert!(
        !shown(|s| *s.data.link = Link::Unavailable("CortexKit isn’t running.".into())),
        "no connection"
    );
    assert!(
        !shown(|s| s
            .data
            .links
            .stand_in(&[("laptop", "box")], [("laptop".into(), None)])),
        "a computer is silent"
    );
}

/// Every page of the title bar gives way, and no place of the rail does. A
/// Fonso that arrives brings the views back at once.
#[test]
fn the_page_stands_in_the_views_alone_and_goes_when_a_fonso_arrives() {
    let mut rig = rig(Vec::new());
    for page in ["Focus", "Chats", "Fleet"] {
        rig.rt.update(move |s, _| s.show_page(page));
        settle(&mut rig.rt, 2);
        assert!(stands(&rig.rt), "{page}");
    }
    for place in [
        alfonso_core::panes::catalog::TITLE,
        crate::views::SETTINGS_PLACE,
        sign_ins::TITLE,
        crate::views::COMPUTERS_PLACE,
    ] {
        rig.rt.update(move |s, tx| s.open_view_keyed(place, tx));
        settle(&mut rig.rt, 2);
        assert!(!stands(&rig.rt), "{place}");
    }
    rig.rt.update(|s, _| s.show_page("Focus"));
    settle(&mut rig.rt, 2);
    assert!(stands(&rig.rt));
    list(&mut rig.rt, &["ada"]);
    assert!(!stands(&rig.rt));
}

/// With archived Fonsos alone the page says so, leaves out the plan that is
/// there, and its first link shows them in Fleet until another page shows.
#[test]
fn archived_fonsos_alone_say_so_and_the_archive_opens() {
    let mut rig = rig(vec![chatgpt()]);
    rig.rt.update(|s, _| all_archived(s));
    settle(&mut rig.rt, 3);
    assert!(says(&rig.rt, rules::NO_ACTIVE));
    assert!(!says(&rig.rt, rules::CONNECT));
    assert!(says(&rig.rt, rules::MAKE_NEW));
    press(&mut rig.rt, later_key(Later::Archive));
    assert!(!stands(&rig.rt));
    assert_eq!(rig.rt.state.view_of(FIRST).template_name(), "Fleet");
    rig.rt.update(|s, _| s.show_page("Focus"));
    settle(&mut rig.rt, 2);
    assert!(stands(&rig.rt));
}

/// The account's link opens the ways to sign in, and asks nobody anything. The
/// one to Backup & Restore is pressed in `crates/program`, which has that page.
#[test]
fn the_accounts_link_opens_the_place_it_names() {
    let mut rig = rig(Vec::new());
    rig.rt.update(|s, _| {
        s.panes.computers.account = crate::source::desktop_account::Driver::for_test(
            alfonso_fed::RuntimeState::NotJoined { reason: None },
        );
    });
    settle(&mut rig.rt, 2);
    press(&mut rig.rt, later_key(Later::Account));
    assert_eq!(
        rig.rt.state.view_of(FIRST).template_name(),
        crate::views::COMPUTERS_PLACE
    );
    assert_eq!(
        rig.rt.state.panes.computers.account.joining(None),
        Some(Joining::Choosing)
    );
    assert!(crate::gate::take_authorized().is_empty(), "nothing is sent");
}

/// A computer that was added a moment ago is in the account before Alfonso is,
/// so nobody is asked to add it once more.
#[test]
fn a_computer_that_is_in_an_account_is_not_asked_to_join_one() {
    let mut rig = rig(Vec::new());
    for added in [false, true] {
        rig.rt.update(|s, _| {
            let account = &mut s.panes.computers.account;
            *account = crate::source::desktop_account::Driver::for_test(
                alfonso_fed::RuntimeState::NotJoined { reason: None },
            );
            if added {
                account.show_companion_continue_for_test("account");
            }
        });
        settle(&mut rig.rt, 2);
        let link = rect_of(&rig.rt, later_key(Later::Account));
        assert_eq!(link.is_none(), added, "added: {added}");
        assert_eq!(says(&rig.rt, rules::HAVE_FONSOS), !added, "added: {added}");
    }
}

#[test]
fn the_account_link_takes_the_first_number_key_without_an_extra_tab() {
    let mut rig = rig(Vec::new());
    rig.rt.update(|s, _| {
        s.panes.computers.account = crate::source::desktop_account::Driver::for_test(
            alfonso_fed::RuntimeState::NotJoined { reason: None },
        );
    });
    settle(&mut rig.rt, 2);
    key(&mut rig.rt, Key::Tab);
    assert_eq!(focused(&rig.rt), Some(plan_key("chatgpt:openai")));
    rig.rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    });
    settle(&mut rig.rt, 2);
    assert_eq!(focused(&rig.rt).as_deref(), Some(later_key(Later::Account)));
    key(&mut rig.rt, Key::Enter);
    assert_eq!(
        rig.rt.state.panes.computers.account.joining(None),
        Some(Joining::Choosing)
    );
    use alfonso_core::panes::computers::desktop::{Action, Way};
    assert!(
        crate::gate::take_authorized().is_empty(),
        "the link only opens the choices"
    );
    key(&mut rig.rt, Key::Text(Way::Email.key().into()));
    assert_eq!(
        rig.rt.state.panes.computers.account.joining(None),
        Some(Joining::EmailAddress)
    );
    assert!(focused(&rig.rt).is_some_and(|k| k.ends_with("-field-Address")));
    let way = Action::Way(Way::Email);
    assert_eq!(crate::gate::take_authorized(), [way.operation("").unwrap()]);
    assert_eq!(
        rig.rt.state.panes.computers.account.requests,
        [way],
        "the address was not submitted"
    );
}

/// A sign-in there without a model says so only once the answer has settled,
/// and the card comes on by itself when a model arrives.
#[test]
fn no_usable_model_is_said_once_it_is_sure_and_clears_by_itself() {
    let mut rig = rig(vec![chatgpt()]);
    assert!(says(&rig.rt, rules::CHECKING));
    until(&mut rig.rt, "why there is no model", |rt| {
        says(rt, rules::NO_MODEL)
    });
    rig.routing.lists("broca");
    until(&mut rig.rt, "step 2", |rt| {
        on(rt, first_key(First::Assistant))
    });
}

/// While another sign-in is open, Add shows that one in Sign-ins & keys and
/// opens no dialog. One that failed holds nothing up.
#[test]
fn add_shows_the_open_sign_in_and_replaces_a_failed_one() {
    use crate::panes::sign_ins::scenes::goes_on;

    for control in [plan_key("chatgpt:openai"), ADD.into()] {
        let mut rig = rig(Vec::new());
        rig.rt.update(|s, _| {
            goes_on::another(s);
        });
        press(&mut rig.rt, &control);
        until(&mut rig.rt, "Sign-ins & keys", |rt| {
            rt.state.view_of(FIRST).template_name() == crate::panes::sign_ins::TITLE
        });
        assert!(!adding(&rig.rt));
        assert!(says(&rig.rt, alfonso_core::sign_ins::words::CANCEL));
        assert!(VAULT.with_borrow(|vault| vault.starts.is_empty()));
    }
    let mut rig = rig(Vec::new());
    rig.rt.update(|s, _| {
        let watch = goes_on::another(s);
        goes_on::expires(s, &watch);
    });
    press(&mut rig.rt, &plan_key("chatgpt:openai"));
    until(&mut rig.rt, "the Add dialog", adding);
    key(&mut rig.rt, Key::Enter);
    assert_eq!(VAULT.with_borrow(|vault| vault.starts.len()), 1);
}
