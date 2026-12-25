//! What Service Connections adds to Sign-ins & keys, in a settled window
//! whose overview reads and monthly limit writes go to a recorded stand-in
//! for Service Connections: the rows' searches and health, the Bots group,
//! reading again at each watch frame, and the monthly limit's one write per
//! press with its refusals in words.

use std::cell::RefCell;
use std::sync::Arc;

use alfonso_core::gate::Gate;
use alfonso_core::panes::connections as rules;
use alfonso_core::sign_ins::uses::{Listing, Section};
use rune::{ClipboardContent, Key, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::{App, TITLE, click, focused, key, pane_key, rect_of, row_key, wait, window_of};
use crate::panes::sign_ins::{outside, scenes};
use crate::screen_tests::settle;

const OVERVIEW: &[u8] = include_bytes!("../../../../fixtures/connections-app-v1.4/overview.json");
const LIMITS: &[u8] =
    include_bytes!("../../../../fixtures/connections-app-v1.4/monthly-limit.json");

/// How the stand-in answers a monthly limit's write.
#[derive(Clone)]
enum Answer {
    /// Leaves it unanswered, on its way, until the test answers it.
    Hold,
    /// Answers with the sample's refusal of this name.
    Refuse(&'static str),
}

/// What the stand-in for Service Connections holds and was asked.
struct Plexus {
    /// The overview it answers with, as the management surface wraps it.
    overview: Value,
    /// It refuses every read of the overview.
    refuse_reads: bool,
    limit: Answer,
    /// Every request, as `(method, params)`.
    asked: Vec<(String, Value)>,
}

thread_local! {
    static PLEXUS: RefCell<Plexus> = const {
        RefCell::new(Plexus {
            overview: Value::Null,
            refuse_reads: false,
            limit: Answer::Hold,
            asked: Vec::new(),
        })
    };
}

fn sample(file: &[u8]) -> Value {
    serde_json::from_slice(file).unwrap()
}

/// A recorded error frame's refusal, as the client hands it over.
fn refusal(frame: &Value) -> CallError {
    let body = &frame["body"];
    let mut error = ErrorBody::new(
        body["code"].as_str().unwrap(),
        body["message"].as_str().unwrap(),
    );
    error.detail = body.get("detail").cloned();
    CallError::Module(error)
}

fn answer(request: &alfonso_core::wire::Request) -> Option<Result<Vec<u8>, CallError>> {
    let body: Value = serde_json::from_slice(&request.2).unwrap();
    let method = body["method"].as_str().unwrap().to_owned();
    PLEXUS.with_borrow_mut(|plexus| {
        plexus.asked.push((method.clone(), body["params"].clone()));
        match method.as_str() {
            "connections.overview" if plexus.refuse_reads => {
                Some(Err(refusal(&sample(LIMITS)["caller_not_allowed"])))
            }
            "connections.overview" => Some(Ok(serde_json::to_vec(
                &json!({ "result": plexus.overview }),
            )
            .unwrap())),
            "search.set_monthly_limit" => match plexus.limit {
                Answer::Hold => None,
                Answer::Refuse(name) => Some(Err(refusal(&sample(LIMITS)[name]))),
            },
            other => panic!("an unexpected request {other}"),
        }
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

fn reads() -> usize {
    asked("connections.overview").len()
}

fn writes() -> Vec<Value> {
    asked("search.set_monthly_limit")
}

/// Changes the overview the stand-in answers with.
fn change_overview(change: impl FnOnce(&mut Value)) {
    PLEXUS.with_borrow_mut(|plexus| change(&mut plexus.overview));
}

const BRAVE: &str = "apikey:brave:work";

/// Brave Search's key, listed under Search alone.
fn brave() -> Listing {
    Listing::new(Section::Search, BRAVE)
}

/// The place in a settled window, the vault listing a Brave Search and an
/// Exa key under the ids the sample's search providers name, and Service
/// Connections answering with the sample overview.
fn window(refuse_reads: bool) -> Runtime<App> {
    PLEXUS.with_borrow_mut(|plexus| {
        plexus.overview = sample(OVERVIEW);
        plexus.refuse_reads = refuse_reads;
        plexus.limit = Answer::Hold;
        plexus.asked.clear();
    });
    let mut rt = window_of((1250., 1100.));
    rt.use_clipboard(&rune::clipboard::memory());
    rt.update(|s, _| {
        s.data.connections.calls = Some(Arc::new(answer));
        s.show_view_keyed(TITLE);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.panes.sign_ins.vault = scenes::inventory(
            vec![
                scenes::connector(BRAVE, "Brave Search", "search", "ok", None, true),
                scenes::connector("apikey:exa", "Exa", "search", "ok", None, true),
            ],
            false,
        );
    });
    wait(&mut rt, "the overview was read", |_| reads() == 1);
    rt
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn count(rt: &Runtime<App>, words: &str) -> usize {
    rt.elements()
        .iter()
        .filter(|e| !e.exiting && e.text.as_deref() == Some(words))
        .count()
}

fn press(rt: &mut Runtime<App>, control: &str) {
    wait(rt, control, |rt| rect_of(rt, control).is_some());
    let rect = rect_of(rt, control).unwrap();
    click(rt, rect);
}

/// Opens Brave Search's row and its monthly limit's form, and types
/// `limit` in its field.
fn open_form(rt: &mut Runtime<App>, limit: &str) {
    press(
        rt,
        &format!("{}-disclose", row_key(1, Section::Search, BRAVE)),
    );
    press(rt, &outside::limit_key(1, &brave()));
    wait(rt, "the form's field has the keyboard", |rt| {
        super::focused(rt) == Some(outside::field_key(1, &brave()))
    });
    // The field opens holding the limit there is; the test types its own.
    rt.update(|s, _| {
        if let Some(edit) = s.panes.sign_ins.outside.limit.as_mut() {
            edit.text = rune::TextEdit::default();
        }
    });
    rt.frame(0.);
    press(rt, &outside::field_key(1, &brave()));
    rt.paste_content(ClipboardContent::new(limit));
    rt.frame(0.);
    let typed = limit.to_owned();
    wait(rt, "the field holds what was typed", move |rt| {
        rt.state
            .panes
            .sign_ins
            .outside
            .limit
            .as_ref()
            .is_some_and(|edit| edit.text.text == typed)
    });
}

#[test]
fn the_rows_show_searches_health_and_the_bots_the_overview_names() {
    let mut rt = window(false);
    wait(&mut rt, "Brave Search's searches this month", |rt| {
        shows(rt, "1 of 100 this month")
    });
    assert!(
        shows(&rt, "1 search this month"),
        "Exa has no limit but still counts searches"
    );
    assert!(shows(&rt, "BOTS"));
    assert!(shows(&rt, "bot-on") && shows(&rt, "bot-off"));
    // The sample's Alfonsos aren't in the fleet: no name is guessed.
    assert!(shows(&rt, "GitHub bot"));
    assert!(shows(&rt, "GitHub bot \u{b7} Off"));
    assert!(shows(&rt, "2 repositories") && shows(&rt, "0 repositories"));
    // Brave's connection works, which its row doesn't mark.
    assert_eq!(count(&rt, "Needs sign-in again"), 0);

    // Service Connections finds Exa's key refused, and switches Brave off.
    change_overview(|body| {
        body["connections"][2]["credential"] = json!("apikey:exa");
        body["connections"][0]["state"] = json!("revoked");
        body["digest"] = json!("sha256:changed");
    });
    rt.update(|s, _| crate::source::connections::frame_for_test(s, "sha256:changed"));
    wait(&mut rt, "Exa's row says it needs a sign-in", |rt| {
        shows(rt, "Needs sign-in again")
    });
    assert_eq!(count(&rt, "Needs sign-in again"), 1, "only Exa's row");
    assert!(shows(&rt, "Switched off"), "Brave's row");
    assert_eq!(reads(), 2);
}

#[test]
fn exas_row_shows_the_health_of_the_connection_its_search_provider_names() {
    // In the sample, Exa's connection names no credential and is degraded;
    // Exa's search provider names it as its connection, with Exa's key.
    let mut rt = window(false);
    wait(&mut rt, "Brave Search's searches this month", |rt| {
        shows(rt, "1 of 100 this month")
    });
    assert_eq!(
        count(&rt, "Not working right now"),
        1,
        "Exa's row alone; Brave's connection works"
    );
}

#[test]
fn a_frame_repeating_the_digest_reads_the_counts_again() {
    let mut rt = window(false);
    wait(&mut rt, "Brave Search's count", |rt| {
        shows(rt, "1 of 100 this month")
    });
    let digest = sample(OVERVIEW)["digest"].as_str().unwrap().to_owned();
    // A search was made: the digest leaves counts out, so it is the same.
    change_overview(|body| body["search"][1]["used_this_month"] = json!(2));
    rt.update(move |s, _| crate::source::connections::frame_for_test(s, &digest));
    wait(&mut rt, "the new count", |rt| {
        shows(rt, "2 of 100 this month")
    });
    assert_eq!(reads(), 2, "one read for the frame");
}

#[test]
fn a_failed_read_keeps_the_last_overview() {
    let mut rt = window(false);
    wait(&mut rt, "Brave Search's count", |rt| {
        shows(rt, "1 of 100 this month")
    });
    PLEXUS.with_borrow_mut(|plexus| plexus.refuse_reads = true);
    rt.update(|s, _| crate::source::connections::frame_for_test(s, "sha256:other"));
    wait(&mut rt, "the read was refused", |_| reads() == 2);
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
    assert!(shows(&rt, "1 of 100 this month"));
    assert!(shows(&rt, "bot-on"));
    assert!(!shows(
        &rt,
        "Service Connections isn\u{2019}t running right now, so bots and searches can\u{2019}t be shown."
    ));
}

#[test]
fn a_service_that_cant_be_read_says_so_and_shows_no_counts() {
    let mut rt = window(true);
    wait(
        &mut rt,
        "the page says Service Connections can't be read",
        |rt| {
            shows(
                rt,
                "Service Connections isn\u{2019}t running right now, so bots and searches can\u{2019}t be shown.",
            )
        },
    );
    assert!(!shows(&rt, "BOTS"));
    assert!(!shows(&rt, "0 searches this month"));
    assert!(!shows(&rt, "1 search this month"));
    assert!(shows(&rt, "Brave Search"), "the vault's rows still show");
}

#[test]
fn one_press_sends_exactly_one_limit_and_the_line_follows_the_answer() {
    let mut rt = window(false);
    open_form(&mut rt, "1,000");
    press(&mut rt, &outside::save_key(1, &brave()));
    assert_eq!(writes(), [json!({ "provider": "brave", "limit": 1000 })]);
    // While it is on its way, Return in the field sends nothing more; Save
    // is greyed.
    press(&mut rt, &outside::field_key(1, &brave()));
    wait(&mut rt, "the field has the keyboard again", |rt| {
        super::focused(rt) == Some(outside::field_key(1, &brave()))
    });
    key(&mut rt, Key::Enter);
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
    assert!(
        rect_of(&rt, &outside::field_key(1, &brave())).is_some(),
        "the form waits for the answer"
    );
    assert_eq!(writes().len(), 1, "one press sent one write");

    let set = serde_json::to_vec(&sample(LIMITS)["replace"]["body"]).unwrap();
    change_overview(|body| body["search"][1]["monthly_limit"] = json!(1000));
    rt.update(move |s, _| {
        let id = s.data.connections.writes;
        crate::source::connections::answer_limit_for_test(s, id, Ok(set));
    });
    wait(&mut rt, "the form closed", |rt| {
        rect_of(rt, &outside::field_key(1, &brave())).is_none()
    });
    wait(&mut rt, "the line shows the new limit", |rt| {
        shows(rt, "1 of 1,000 this month \u{b7} starts again on 1 Feb")
    });
    assert!(shows(&rt, rules::CHANGE_LIMIT));
    assert_eq!(reads(), 2, "the overview was read again after the answer");
    for _ in 0..10 {
        rt.frame(1. / 60.);
    }
    assert_eq!(writes().len(), 1, "nothing is sent again");
}

#[test]
fn the_monthly_limit_range_guards_both_save_and_return() {
    let message = "Enter a whole number from 1 to 10,000,000.";
    let save = outside::save_key(1, &brave());
    let disabled = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(save.as_str()))
            .map(|e| e.disabled)
    };
    for text in ["0", "10,000,001", "1.5"] {
        let mut rt = window(false);
        open_form(&mut rt, text);
        key(&mut rt, Key::Enter);
        assert!(writes().is_empty(), "Return sent {text}");
        assert_eq!(disabled(&rt), Some(true), "Save for {text}");
        assert!(shows(&rt, message), "missing range for {text}");
        press(&mut rt, &save);
        assert!(writes().is_empty(), "Save sent {text}");
        press(&mut rt, &outside::remove_key(1, &brave()));
        assert_eq!(writes(), [json!({"provider":"brave", "limit":null})]);
    }
    for (text, n) in [("1", 1), ("10,000,000", 10_000_000)] {
        let mut rt = window(false);
        open_form(&mut rt, text);
        assert_eq!(disabled(&rt), Some(false));
        assert!(!shows(&rt, message));
        if n == 1 {
            key(&mut rt, Key::Enter);
        } else {
            press(&mut rt, &save);
        }
        assert_eq!(writes(), [json!({"provider":"brave", "limit":n})]);
    }
}

#[test]
fn each_refusal_shows_its_words_and_is_never_sent_again() {
    for (name, words) in [
        (
            "invalid_request",
            "Enter a whole number from 1 to 10,000,000.",
        ),
        (
            "unknown_provider",
            "Service Connections no longer knows this search provider.",
        ),
        (
            "store_failure",
            "Service Connections couldn\u{2019}t save the limit, so nothing changed. You can try again.",
        ),
        (
            "caller_not_allowed",
            "This app can\u{2019}t change the limit.",
        ),
    ] {
        let mut rt = window(false);
        PLEXUS.with_borrow_mut(|plexus| plexus.limit = Answer::Refuse(name));
        open_form(&mut rt, "50");
        press(&mut rt, &outside::save_key(1, &brave()));
        wait(&mut rt, name, |rt| shows(rt, words));
        for _ in 0..10 {
            rt.frame(1. / 60.);
        }
        assert_eq!(
            writes(),
            [json!({ "provider": "brave", "limit": 50 })],
            "{name}"
        );
        assert!(
            rect_of(&rt, &outside::field_key(1, &brave())).is_some(),
            "{name}: the form stays"
        );
    }
}

#[test]
fn remove_the_limit_clears_it_with_one_press() {
    let mut rt = window(false);
    open_form(&mut rt, "");
    press(&mut rt, &outside::remove_key(1, &brave()));
    assert_eq!(writes(), [json!({ "provider": "brave", "limit": null })]);
}

fn shared_key() -> Runtime<App> {
    let mut rt = window(false);
    wait(&mut rt, "the first overview reached the list", |rt| {
        shows(rt, "1 of 100 this month")
    });
    change_overview(|body| {
        body["connections"] = json!([
            {"connection_id":"alpha", "credential":BRAVE, "name":"First service", "state":"active"},
            {"connection_id":"beta", "credential":BRAVE, "name":"Second service", "state":"active"}
        ]);
        body["search"] = json!([]);
        body["digest"] = json!("sha256:shared");
    });
    rt.update(|s, _| crate::source::connections::frame_for_test(s, "sha256:shared"));
    wait(&mut rt, "the updated list has both services", |rt| {
        rt.state
            .data
            .connections
            .overview
            .as_ref()
            .is_some_and(|o| {
                o.connections
                    .iter()
                    .map(|c| c.connection_id.as_str())
                    .eq(["alpha", "beta"])
            })
    });
    press(
        &mut rt,
        &format!("{}-disclose", row_key(1, Section::Search, BRAVE)),
    );
    let label = alfonso_core::panes::connection_rules::RULES_AND_HISTORY;
    wait(&mut rt, "the open key offers rules", |rt| shows(rt, label));
    rt
}

#[test]
fn both_services_using_one_key_open_their_own_rules() {
    let mut rt = shared_key();
    let label = alfonso_core::panes::connection_rules::RULES_AND_HISTORY;
    for (index, id) in ["alpha", "beta"].into_iter().enumerate() {
        let mut buttons: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|e| !e.exiting && e.text.as_deref() == Some(label))
            .map(|e| e.rect)
            .collect();
        buttons.sort_by(|a, b| a[1].total_cmp(&b[1]));
        assert_eq!(
            buttons.len(),
            2,
            "one button for each service under the same key"
        );
        let button_key = format!("{}-services-{id}-rules", row_key(1, Section::Search, BRAVE));
        let rect = rect_of(&rt, &button_key).unwrap();
        let text = buttons[index];
        assert!(
            text[1] >= rect[1] && text[1] < rect[1] + rect[3],
            "{id} {text:?} {rect:?}"
        );
        click(&mut rt, buttons[index]);
        wait(
            &mut rt,
            &format!("the selected service {id} owns the dialog"),
            move |rt| matches!(&*rt.state.windows.first().dialog, Some(crate::dialog::Dialog::ConnectionRules(opened)) if opened.state.connection==id),
        );
        // The account row is still mounted behind the modal. Count its
        // buttons only after the dialog is gone from the input tree.
        key(&mut rt, Key::Escape);
        wait(&mut rt, "the same key stays open", |rt| {
            rt.state.windows.first().dialog.is_none()
                && !rt
                    .elements()
                    .iter()
                    .any(|e| e.key.as_deref() == Some(crate::dialog::SURFACE))
                && count(rt, label) == 2
        });
    }
    assert!(writes().is_empty());
}

#[test]
fn pressing_rules_before_an_account_change_cannot_open_the_new_accounts_history() {
    let mut rt = shared_key();
    let button = format!("{}-services-beta-rules", row_key(1, Section::Search, BRAVE));
    let [x, y, width, height] = rect_of(&rt, &button).unwrap();
    let (x, y) = (x + width / 2., y + height / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    change_overview(|body| {
        body["connections"][1]["account"] = json!("Second workspace");
        body["digest"] = json!("sha256:replaced");
    });
    rt.update(|s, _| crate::source::connections::frame_for_test(s, "sha256:replaced"));
    wait(&mut rt, "the new account is visible", |rt| {
        shows(rt, "Second workspace")
    });
    let [left, top, w, h] = rect_of(&rt, &button).unwrap();
    assert!((left..left + w).contains(&x) && (top..top + h).contains(&y));
    rt.pointer_up(x, y);
    rt.frame(0.);
    assert!(
        rt.state.windows.first().dialog.is_none(),
        "the old press opened new history"
    );
    // The replaced button leaves first, then the new one takes the keyboard.
    settle(&mut rt, 6);
    rt.update(|_, tx| crate::ui::focus(tx, button.clone()));
    wait(&mut rt, "the new account's button has the keyboard", |rt| {
        focused(rt).as_deref() == Some(button.as_str())
    });
    key(&mut rt, Key::Enter);
    wait(&mut rt, "a fresh Return opens the new account", |rt| {
        matches!(&*rt.state.windows.first().dialog,
            Some(crate::dialog::Dialog::ConnectionRules(opened))
            if opened.state.connection == "beta" && opened.name == "Second service · Second workspace")
    });
    assert!(writes().is_empty());
}

#[test]
fn rules_and_history_opens_the_dialog_for_the_rows_connection() {
    let mut rt = window(false);
    press(
        &mut rt,
        &format!("{}-disclose", row_key(1, Section::Search, BRAVE)),
    );
    press(
        &mut rt,
        &format!(
            "{}-services-brave-rules",
            row_key(1, Section::Search, BRAVE)
        ),
    );
    wait(&mut rt, "the dialog opened for Brave's connection", |rt| {
        matches!(
            &*rt.state.windows.first().dialog,
            Some(crate::dialog::Dialog::ConnectionRules(opened))
                if opened.state.connection == "brave" && opened.name == "Brave Search \u{b7} work"
        )
    });
    assert!(shows(&rt, "Brave Search \u{b7} work"), "the dialog's title");
}

#[test]
fn a_press_the_gate_refuses_sends_nothing() {
    let mut rt = window(false);
    open_form(&mut rt, "1000");
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press(&mut rt, &outside::save_key(1, &brave()));
    key(&mut rt, Key::Enter);
    assert!(writes().is_empty());
}

#[test]
fn the_keys_reach_the_bots_and_open_one() {
    let mut rt = window(false);
    wait(&mut rt, "the bots are listed", |rt| shows(rt, "bot-on"));
    rt.update(|_, tx| crate::ui::focus(tx, pane_key(1)));
    rt.frame(0.);
    // The sample's one service that needs no sign-in stands below the bots.
    key(&mut rt, Key::End);
    key(&mut rt, Key::Up);
    key(&mut rt, Key::Enter);
    wait(&mut rt, "the last bot opened", |rt| {
        shows(rt, rules::STATUS_FACT) && shows(rt, "example/zeta")
    });
    key(&mut rt, Key::Up);
    key(&mut rt, Key::Up);
    assert!(
        rt.state.panes.sign_ins.outside.picked.is_none(),
        "Up from the first bot goes back to the vault's rows"
    );
}
