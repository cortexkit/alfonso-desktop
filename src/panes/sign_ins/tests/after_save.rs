//! What the app asks after its Add dialog saved a key: when the dialog opens
//! by itself and when not, both answers, everything that can go wrong with
//! one, and the line under the key's row. The key is saved through the real
//! form, and the test stands in for the vault, routing and Subconscious.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use alfonso_core::panes::settings::routing_page::paid_choice::{Request, words as said};
use alfonso_core::panes::settings::routing_page::save::{ApplyAnswer, PlanAnswer};
use alfonso_core::sign_ins::cost::face;
use alfonso_core::wire::routing_page::{Failure, Page, PageQuery, page_reply};
use alfonso_core::wire::settings::decode_plan;
use rune::Key;
use serde_json::{Value, json};

use super::add_key::{
    Folder, PEM, answer, choose, creates, listed, local_row, open_form, press, recorded, type_ids,
    window as add_window,
};
use super::{App, Listing, Runtime, Section, key, wait, words};
use crate::dialog::paid_choice::scenes::{self as question, Keys, PLAN};
use crate::dialog::paid_choice::{DONE, LIMIT, LINE, NO, YES};
use crate::dialog::{Dialog, SURFACE};
use crate::panes::sign_ins::{after_save, cost_dialog, cost_edit, create};
use crate::screen_tests::{rect_of, settle};
use crate::shown::Shown;
use crate::source::routing_page::paid::{self, Answer};
use crate::source::routing_page::tests as wire;

/// The vault's id of the key the form saves.
const KEY: &str = "tokenkey:appstoreconnect";

/// Routing's page once it knows the saved key.
fn asks() -> Value {
    let mut page = question::reply(Keys::One);
    page["plans"][0]["accounts"][0]["account_id"] = json!(KEY);
    page
}

/// The same once `on` was saved, or before routing knows the key: nobody is
/// asked.
fn asks_nothing(on: bool) -> Value {
    let mut page = asks();
    page.as_object_mut().unwrap().remove("paid_choice");
    page["base"]["generation"] = json!(22);
    page["plans"][0]["paid_automatic"]["value"] = json!(on);
    page
}

/// The recorded reply that works out the answer `on`.
fn worked_out(on: bool) -> Value {
    let cases: Value = serde_json::from_str(
        &include_str!("../../../../fixtures/route-settings-page-v1.1/paid-choice.json")
            .replace("example-ai", PLAN),
    )
    .unwrap();
    cases[if on { "after-yes" } else { "after-no" }]["reply"]["result"].clone()
}

fn page(reply: &Value) -> Page {
    page_reply(reply.to_string().as_bytes()).unwrap()
}

/// Sign-ins & keys in the active window over a connection where routing
/// serves its page and has nothing to ask.
fn window() -> Runtime<App> {
    over(add_window())
}

/// [`window`] for a window of another file, whose vault takes that file's
/// writes.
pub(super) fn over(mut rt: Runtime<App>) -> Runtime<App> {
    rt.update(|s, _| {
        wire::connect(s, 1);
        let vault = wire::module("claustrum", "running", &["token-key-local-create/v1"]);
        s.data
            .apply_module_names(wire::names(vec![vault, wire::both()]));
        let inbox = Shown::quiet(&mut s.data.routing_page);
        inbox.paid.calls = Some(Vec::new());
        inbox.now = Some(Instant::now());
        *s.windows.first_mut().window_active = true;
    });
    settle(&mut rt, 3);
    let mut before = asks_nothing(false);
    before["plans"] = json!([]);
    for call in calls(&mut rt) {
        match call {
            Request::Page { id, .. } => reply(&mut rt, id, &before),
            Request::Keys { id } => keys(&mut rt, id, &[]),
            other => panic!("nothing else is asked at a start: {other:?}"),
        }
    }
    assert_eq!(calls(&mut rt), []);
    rt
}

/// The calls the question made since the last look.
pub(super) fn calls(rt: &mut Runtime<App>) -> Vec<Request> {
    let inbox = Shown::quiet(&mut rt.state.data.routing_page);
    std::mem::take(inbox.paid.calls.as_mut().unwrap())
}

fn take(rt: &mut Runtime<App>, reply: Answer) {
    rt.update(move |s, _| paid::take(&mut s.data, reply));
    settle(rt, 3);
}

fn now(rt: &Runtime<App>) -> Instant {
    Shown::peek(&rt.state.data.routing_page).now.unwrap()
}

fn reply(rt: &mut Runtime<App>, id: u64, reply: &Value) {
    let at = now(rt);
    take(rt, Answer::Page(id, at, Box::new(Ok(page(reply)))));
}

fn keys(rt: &mut Runtime<App>, id: u64, ids: &[&str]) {
    let ids = ids
        .iter()
        .map(|id| ((*id).to_owned(), (*id).to_owned()))
        .collect();
    take(rt, Answer::Keys(id, Some(ids)));
}

/// Lets `seconds` pass on every clock the app reads. The input gate's
/// follows the window's own at each frame.
fn pass(rt: &mut Runtime<App>, seconds: f64) {
    rt.frame(seconds);
    rt.update(move |s, _| {
        let inbox = Shown::quiet(&mut s.data.routing_page);
        inbox.now = inbox.now.map(|at| at + Duration::from_secs_f64(seconds));
    });
    settle(rt, 3);
}

/// The one read of the page that went, with `{}`.
fn read(rt: &mut Runtime<App>) -> u64 {
    match calls(rt)[..] {
        [
            Request::Page {
                id,
                query: PageQuery::Saved {},
            },
        ] => id,
        ref other => panic!("one read of the page: {other:?}"),
    }
}

/// The saved key's row, whose cost the vault knows.
fn metered() -> Value {
    let mut row = local_row();
    row["groups"] = json!(["llm-provider"]);
    row["category"] = json!("ai_models");
    row["kind"] = json!("api_key");
    row["charge_basis"] = json!("metered_api");
    row["charge_basis_source"] = json!("method");
    row
}

/// The same with nothing said about its cost.
fn unknown() -> Value {
    let mut row = metered();
    let members = row.as_object_mut().unwrap();
    members.remove("charge_basis");
    members.remove("charge_basis_source");
    row["incarnation"] = json!("00000000000000000000000000000001");
    row
}

/// Saves a key through Add's form. The vault then lists `row`, and Add's
/// dialog is closed.
fn save(rt: &mut Runtime<App>, row: Value) {
    // Tests run at once, and each removes its own folder.
    static SAVES: AtomicUsize = AtomicUsize::new(0);
    let number = SAVES.fetch_add(1, Ordering::Relaxed);
    let folder = Folder::new(&format!("after-save-{number}"));
    let file = folder.file("made-up.p8", PEM.as_bytes());
    open_form(rt);
    type_ids(rt);
    choose(rt, &file);
    press(rt, create::ADD);
    let (id, _) = creates().remove(0);
    let mut created: Value = serde_json::from_slice(&recorded("create")).unwrap();
    created["result"]["incarnation"] = row["incarnation"].clone();
    answer(rt, id, Ok(serde_json::to_vec(&created).unwrap()));
    listed(rt, vec![row]);
    wait(rt, "Add's dialog closed", |rt| {
        !matches!(
            rt.state.windows.first().dialog.as_ref(),
            Some(Dialog::AddSignIn(_))
        )
    });
    settle(rt, 3);
}

fn nothing_open(rt: &Runtime<App>) -> bool {
    rt.state.windows.first().dialog.is_none()
}

fn asked(rt: &Runtime<App>) -> bool {
    matches!(
        rt.state.windows.first().dialog.as_ref(),
        Some(Dialog::PaidChoice(_))
    )
}

pub(super) fn asked_how(rt: &Runtime<App>) -> Option<&cost_edit::Opened> {
    match rt.state.windows.first().dialog.as_ref()? {
        Dialog::KeyCost(opened) => Some(opened),
        _ => None,
    }
}

/// A window whose dialog just opened by itself, and settled.
fn open() -> Runtime<App> {
    let mut rt = window();
    save(&mut rt, metered());
    let id = read(&mut rt);
    assert!(nothing_open(&rt), "routing hasn't answered yet");
    reply(&mut rt, id, &asks());
    assert!(asked(&rt), "the dialog opens by itself");
    pass(&mut rt, 1.);
    let _ = crate::gate::take_authorized();
    rt
}

/// Presses the answer `on`, up to the call to apply it.
fn answered(rt: &mut Runtime<App>, on: bool) -> u64 {
    press(rt, if on { YES } else { NO });
    settle(rt, 3);
    planned(rt, on)
}

/// Works out and plans the answer that was pressed, up to the apply.
fn planned(rt: &mut Runtime<App>, on: bool) -> u64 {
    assert_eq!(crate::gate::take_authorized().len(), 1, "one press");
    let sent = calls(rt);
    let [
        Request::Page {
            id,
            query: PageQuery::Change { change, .. },
        },
    ] = &sent[..]
    else {
        panic!("routing works out the answer: {sent:?}");
    };
    assert_eq!(
        serde_json::to_value(change).unwrap(),
        json!({"kind": "paid_choice", "plan": PLAN, "on": on})
    );
    reply(rt, *id, &worked_out(on));
    let sent = calls(rt);
    let [Request::Plan { id, edits, .. }] = &sent[..] else {
        panic!("one plan: {sent:?}");
    };
    let plan = plan_of(&edits[0].path, &worked_out(on)["edits"][0]["set"]);
    take(rt, Answer::Planned(*id, plan));
    let sent = calls(rt);
    let [Request::Apply { id, .. }] = &sent[..] else {
        panic!("one apply: {sent:?}");
    };
    *id
}

/// Subconscious's plan that sets `path` to `value` and nothing else: its
/// recorded reply with that one setting in it.
fn plan_of(path: &str, value: &Value) -> PlanAnswer {
    let mut pinned: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/config-settings-v1/plan-edit.json"
    ))
    .unwrap();
    let reply = &mut pinned["reply"];
    let changes = &mut reply["view"]["plan"]["changeset"];
    changes["apply_plan"]["edit_plan"]["write_back"][0]["module_id"] = json!("striatum");
    changes["fields"] = json!([{
        "module_id": "striatum", "project_id": null, "path": path,
        "old": {"kind": "value", "value": null}, "old_source": "default",
        "new": {"kind": "value", "value": value}, "new_source": "user",
        "apply": "live", "reasons": []
    }]);
    PlanAnswer::Plan(Box::new(decode_plan(reply.to_string().as_bytes()).unwrap()))
}

fn line(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(LINE) && !e.exiting)
        .and_then(|e| e.text)
}

#[test]
fn the_dialog_opens_after_a_save_and_a_yes_leads_to_a_spending_limit() {
    let mut rt = open();
    for shown in [
        said::TITLE,
        "OpenAI charges for each use.",
        said::NOTHING_RUNS,
        said::NO,
        said::YES,
    ] {
        assert!(words(&rt, shown), "{shown}");
    }
    assert_eq!(line(&rt).as_deref(), Some(said::LATER));
    let id = answered(&mut rt, true);
    assert!(words(&rt, "Saving…") && !words(&rt, said::YES));
    // Both are off: neither sends anything.
    for button in [NO, YES] {
        press(&mut rt, button);
    }
    assert_eq!(calls(&mut rt), []);
    assert!(crate::gate::take_authorized().is_empty());
    take(&mut rt, Answer::Applied(id, ApplyAnswer::Applied));
    let id = read(&mut rt);
    reply(&mut rt, id, &asks_nothing(true));
    assert!(words(&rt, "Fonsos may use OpenAI by themselves"));
    assert!(words(&rt, said::LIMIT));
    pass(&mut rt, 1.);
    press(&mut rt, LIMIT);
    settle(&mut rt, 3);
    assert!(nothing_open(&rt));
    assert_eq!(
        rt.state.data.analytics.tab,
        alfonso_core::analytics::Tab::Budgets
    );
    assert_eq!(
        rt.state.view_of(crate::state::FIRST).template_name(),
        "Analytics"
    );
}

#[test]
fn a_no_is_saved_too_and_closes_the_dialog() {
    let mut rt = open();
    let id = answered(&mut rt, false);
    take(&mut rt, Answer::Applied(id, ApplyAnswer::Applied));
    assert!(nothing_open(&rt));
    let id = read(&mut rt);
    reply(&mut rt, id, &asks_nothing(false));
    pass(&mut rt, 60.);
    assert_eq!(calls(&mut rt), []);
}

#[test]
fn everything_in_the_dialog_works_by_keyboard_alone() {
    let mut rt = open();
    // The keyboard is on no answer, so a Return gives none.
    assert_eq!(super::focused(&rt).as_deref(), Some(SURFACE));
    key(&mut rt, Key::Enter);
    assert!(asked(&rt));
    assert!(crate::gate::take_authorized().is_empty());
    key(&mut rt, Key::Tab);
    assert_eq!(super::focused(&rt).as_deref(), Some(NO));
    key(&mut rt, Key::Tab);
    assert_eq!(super::focused(&rt).as_deref(), Some(YES));
    key(&mut rt, Key::Enter);
    settle(&mut rt, 3);
    let id = planned(&mut rt, true);
    take(&mut rt, Answer::Applied(id, ApplyAnswer::Applied));
    settle(&mut rt, 3);
    assert!(rect_of(&rt, DONE).is_some());
    assert_eq!(super::focused(&rt).as_deref(), Some(SURFACE));
    key(&mut rt, Key::Tab);
    assert_eq!(super::focused(&rt).as_deref(), Some(DONE));
    rt.update(|_, tx| tx.focus(SURFACE, true));
    settle(&mut rt, 3);
    // Return is Done on the last page.
    key(&mut rt, Key::Enter);
    settle(&mut rt, 3);
    assert!(nothing_open(&rt));
}

#[test]
fn escape_answers_nothing_and_the_row_keeps_the_question() {
    let mut rt = open();
    key(&mut rt, Key::Escape);
    settle(&mut rt, 3);
    assert!(nothing_open(&rt));
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(calls(&mut rt), []);
    assert!(words(&rt, said::NOT_YET));
    let decide = after_save::decide_key(1, &Listing::new(Section::AiModels, KEY));
    press(&mut rt, &decide);
    settle(&mut rt, 3);
    assert!(asked(&rt), "Decide… opens the same dialog");
    // Asked for by a press, it takes the next one at once.
    let id = answered(&mut rt, false);
    take(&mut rt, Answer::Applied(id, ApplyAnswer::Applied));
    let id = read(&mut rt);
    reply(&mut rt, id, &asks_nothing(false));
    assert!(nothing_open(&rt));
    assert!(
        !words(&rt, said::NOT_YET),
        "the line goes with the question"
    );
}

/// A dialog that came up by itself takes no press that was already on its
/// way to something else.
#[test]
fn a_press_as_the_dialog_comes_up_answers_nothing() {
    let mut rt = window();
    save(&mut rt, metered());
    let id = read(&mut rt);
    reply(&mut rt, id, &asks());
    assert!(asked(&rt));
    let _ = crate::gate::take_authorized();
    press(&mut rt, YES);
    settle(&mut rt, 3);
    assert_eq!(calls(&mut rt), []);
    assert!(crate::gate::take_authorized().is_empty());
}

/// What the person did between the save and routing's answer, after which no
/// dialog may come up.
#[test]
fn no_dialog_opens_once_the_window_moved_on() {
    type Moves = fn(&mut App);
    let cases: [(&str, Moves); 4] = [
        ("another page", |s| s.show_view_keyed("Analytics")),
        ("another app", |s| {
            *s.windows.first_mut().window_active = false;
        }),
        ("another dialog", |s| {
            s.open_dialog(
                crate::state::FIRST,
                Dialog::SettingsProtection("lock".into()),
            );
        }),
        ("a script", |s| s.windows.first_mut().gate.look_only()),
    ];
    for (what, moves) in cases {
        let mut rt = window();
        save(&mut rt, metered());
        let id = read(&mut rt);
        rt.update(move |s, _| moves(s));
        settle(&mut rt, 3);
        reply(&mut rt, id, &asks());
        assert!(!asked(&rt), "{what}");
        // Coming back changes nothing.
        rt.update(|s, _| {
            *s.windows.first_mut().window_active = true;
            s.close_dialog(crate::state::FIRST);
            s.show_view_keyed(super::TITLE);
        });
        settle(&mut rt, 4);
        assert!(nothing_open(&rt), "{what}, and back");
    }
}

#[test]
fn no_dialog_opens_five_seconds_after_the_save() {
    let mut rt = window();
    save(&mut rt, metered());
    let id = read(&mut rt);
    pass(&mut rt, 5.);
    reply(&mut rt, id, &asks());
    assert!(nothing_open(&rt));
    assert!(words(&rt, said::NOT_YET), "the row asks instead");
}

#[test]
fn changed_settings_apply_nothing_and_say_so() {
    let mut rt = open();
    press(&mut rt, YES);
    settle(&mut rt, 3);
    let sent = calls(&mut rt);
    let [Request::Page { id, .. }] = sent[..] else {
        panic!("{sent:?}");
    };
    let mut more = worked_out(true);
    let other = json!({"path": "/retention/account_observation_days", "before": 30, "after": 14});
    more["changes"]["other"] = json!([other]);
    reply(&mut rt, id, &more);
    assert_eq!(
        line(&rt).as_deref(),
        Some("The settings changed meanwhile. Try again.")
    );
    // The settings are read for the next try, which is a press of its own.
    let id = read(&mut rt);
    reply(&mut rt, id, &asks());
    assert_eq!(calls(&mut rt), []);
    let _ = crate::gate::take_authorized();
    pass(&mut rt, 1.);
    answered(&mut rt, true);
}

#[test]
fn a_lost_answer_is_looked_up_once() {
    for arrived in [true, false] {
        let mut rt = open();
        let id = answered(&mut rt, true);
        take(&mut rt, Answer::Applied(id, ApplyAnswer::Lost));
        assert_eq!(line(&rt).as_deref(), Some(said::CHECKING));
        let id = read(&mut rt);
        if arrived {
            reply(&mut rt, id, &asks_nothing(true));
            assert!(rect_of(&rt, DONE).is_some());
        } else {
            reply(&mut rt, id, &asks());
            assert_eq!(line(&rt).as_deref(), Some("Not saved. No answer came."));
            assert!(words(&rt, said::YES) && words(&rt, said::NO));
            pass(&mut rt, 30.);
            assert_eq!(calls(&mut rt), [], "nothing goes again by itself");
        }
    }
}

/// The page is up to a megabyte, and the vault sends a notice for every
/// change of an entry.
#[test]
fn a_notice_of_the_vault_without_a_new_entry_reads_no_page() {
    let mut rt = window();
    for (ids, reads) in [(vec![], false), (vec![KEY], true), (vec![KEY], false)] {
        pass(&mut rt, 20.);
        rt.update(|s, _| paid::vault_changed(&mut s.data));
        settle(&mut rt, 3);
        let sent = calls(&mut rt);
        let [Request::Keys { id }] = sent[..] else {
            panic!("only the list is read: {sent:?}");
        };
        keys(&mut rt, id, &ids);
        let sent = calls(&mut rt);
        match sent[..] {
            [] => assert!(!reads, "{ids:?}"),
            [Request::Page { id, .. }] => {
                assert!(reads, "{ids:?}");
                take_page(&mut rt, id);
            }
            _ => panic!("{sent:?}"),
        }
    }
}

/// Routing knows the key and has nothing to ask about it, so nothing about
/// it is read again.
fn take_page(rt: &mut Runtime<App>, id: u64) {
    reply(rt, id, &asks_nothing(false));
    let at = now(rt);
    // A reply to a read that was answered already changes nothing.
    take(
        rt,
        Answer::Page(id, at, Box::new(Err(Failure::Unreachable))),
    );
}

#[test]
fn a_key_with_an_unknown_cost_is_asked_about_first() {
    let mut rt = window();
    save(&mut rt, unknown());
    let id = read(&mut rt);
    let opened = asked_how(&rt).expect("the vault doesn't know how it is paid");
    assert!(opened.asks() && !opened.ready, "nothing is picked");
    let text = face::asked("App Store Connect");
    for shown in [face::ASKED_TITLE, &text, face::NOT_NOW] {
        assert!(words(&rt, shown), "{shown}");
    }
    assert!(!words(&rt, face::DEFAULT) && !words(&rt, face::ALLOWANCE));
    // Routing's answer doesn't take its place.
    reply(&mut rt, id, &asks());
    assert!(asked_how(&rt).is_some());

    press(&mut rt, cost_dialog::choice_key(cost_edit::Pick::PayPerUse));
    settle(&mut rt, 3);
    assert!(
        asked_how(&rt).unwrap().ready,
        "Save is on once one is picked"
    );
    press(&mut rt, cost_dialog::CANCEL);
    // Only the choice just made and not saved is asked about.
    crate::dialog::discard::let_go(&mut rt);
    assert!(nothing_open(&rt), "Not now asks nothing more");
}

/// The question whether Fonsos may use the key follows in the same place.
#[test]
fn after_pay_per_use_the_dialog_goes_on_to_routings_question() {
    for asks_more in [true, false] {
        let mut rt = window();
        save(&mut rt, unknown());
        let id = read(&mut rt);
        reply(&mut rt, id, &asks_nothing(false));
        assert!(asked_how(&rt).is_some());
        // The page is read for the other places that ask, too.
        pass(&mut rt, 20.);
        let id = read(&mut rt);
        reply(&mut rt, id, &asks_nothing(false));
        rt.update(|s, _| {
            let window = s.windows.first_id();
            after_save::paid_per_use(s, window, KEY);
        });
        settle(&mut rt, 3);
        assert!(asked_how(&rt).is_some(), "it stays until routing answers");
        let id = read(&mut rt);
        reply(
            &mut rt,
            id,
            &if asks_more {
                asks()
            } else {
                asks_nothing(false)
            },
        );
        assert!(asked_how(&rt).is_none());
        assert_eq!(asked(&rt), asks_more);
        assert_eq!(nothing_open(&rt), !asks_more);
    }
}
