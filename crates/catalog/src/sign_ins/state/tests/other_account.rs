//! Asking before a saved sign-in gets another account, played back from the
//! vault's samples (`login-account-change-v1`): when the page is asked, what
//! its two answers send, and when it goes on its own.

use super::*;
use crate::sign_ins::rows::RowAction;
use crate::sign_ins::words;
use crate::wire::login::server;

const ID: &str = "oauth:google";
const SAVED: &str = "fixture-person@example.com";
const SERVER: &str = "https://mcp.example.com/team";

fn samples() -> Value {
    serde_json::from_str(fixture!("login-account-change-v1/cases.json")).unwrap()
}

/// A route whose list holds the case's rows before the sign-in.
fn before(case: &Value) -> Route {
    let mut route = Route::new();
    route.list(case["connectors_before"].as_array().unwrap().clone());
    route
}

fn sign_in_again(route: &mut Route, id: &str) -> WriteId {
    assert!(route.state.open_row(id));
    let key = route.state.row_key(id).unwrap();
    route
        .action(Press::Direct, |s, i| {
            s.start_row(&key, RowAction::SignInAgain, i)
        })
        .expect("the sign-in starts")
}

/// The vault's recorded answers to the start `id`: its reply, then every
/// frame of the watch.
fn answer(route: &mut Route, id: WriteId, case: &Value) {
    let wire = &case["wire"];
    route.start_reply(id, wire["start"]["body"].clone());
    let watch = route.session.clone().unwrap();
    for frame in wire["watch"].as_array().unwrap() {
        match frame["frame"].as_str().unwrap() {
            "StreamData" => route.session_event(frame["body"].clone()),
            "StreamEnd" => route.state.session_watch_ended(&watch),
            other => panic!("a frame this test doesn't know: {other}"),
        }
    }
}

fn yes(route: &mut Route, id: WriteId) -> Option<WriteId> {
    route.action(Press::Direct, |s, i| s.replace_account(id, i))
}

/// The page asked from the recorded failure, and the panel it stands on.
fn asked() -> (Route, WriteId) {
    let samples = samples();
    let case = &samples["other_account"];
    let mut route = before(case);
    let id = sign_in_again(&mut route, ID);
    answer(&mut route, id, case);
    let panel = route.state.panel().expect("the sign-in's place stays open");
    assert_eq!(panel.phase(), &PanelPhase::AccountChanged);
    assert_eq!(panel.id(), id);
    (route, id)
}

/// A recorded start as the app sends it: the app's sign-in again names a
/// saved sign-in by its id alone, since a row of the vault's list doesn't
/// name the vault's own provider.
fn as_sent(case: &Value) -> Value {
    assert!(case["connectors_before"][0].get("provider").is_none());
    let mut params = case["params"].clone();
    assert_eq!(
        params.as_object_mut().unwrap().remove("provider"),
        Some(json!("google"))
    );
    json!({"method": "login.start", "params": params})
}

#[test]
fn every_recorded_case_replays_from_the_start_the_app_sends() {
    let samples = samples();
    assert_eq!(samples.as_object().unwrap().len(), 6);
    for name in [
        "other_account",
        "other_account_allowed",
        "same_account",
        "new_account_unknown",
        "saved_account_unknown",
    ] {
        let case = &samples[name];
        // The start that is allowed to replace the account follows the
        // person's yes to the page.
        let (mut route, id) = if name == "other_account_allowed" {
            let (mut route, asked) = asked();
            let id = yes(&mut route, asked).expect("the yes starts the sign-in again");
            (route, id)
        } else {
            let mut route = before(case);
            let id = sign_in_again(&mut route, ID);
            (route, id)
        };
        assert_eq!(route.writes.last().unwrap().2, as_sent(case), "{name}");
        let sent = route.writes.len();
        answer(&mut route, id, case);
        route.notice();
        route.list(case["connectors_after"].as_array().unwrap().clone());
        assert_eq!(
            route.state.rows().unwrap()[0].identity.as_deref(),
            case["connectors_after"][0]["identity"].as_str(),
            "{name}"
        );
        if name == "other_account" {
            assert_eq!(
                route.state.panel().and_then(Panel::account_question),
                Some(&words::account_question(Some(SAVED)))
            );
        } else {
            assert!(route.state.panel().is_none(), "{name}");
            let finished = route.state.take_finished().unwrap();
            assert_eq!(finished.id, ID, "{name}");
            assert_eq!(
                finished.name.as_deref(),
                case["wire"]["watch"][1]["body"]["identity"]["email"].as_str(),
                "{name}"
            );
        }
        assert_eq!(route.writes.len(), sent, "{name}: nothing goes by itself");
    }
    // The three refused starts are ones the app never builds: the wire's own
    // tests show that a new sign-in can't carry the yes and that it is never
    // null, and a key is never asked about.
    let mut route = Route::new();
    let mut key = row("apikey:openai", "key_refused");
    key["kind"] = json!("api_key");
    route.list(vec![key]);
    let key = route.state.row_key("apikey:openai").unwrap();
    let id = route
        .action(Press::Direct, |s, i| {
            s.start_row(&key, RowAction::ReplaceKey, i)
        })
        .unwrap();
    route.start_reply(id, json!({"session": "one", "mode": "key"}));
    route.session_event(json!({"event": "failed", "reason": "account_changed"}));
    assert!(route.state.panel().unwrap().account_question().is_none());
    assert_eq!(yes(&mut route, id), None);
    for (name, refused) in samples["refusals"].as_object().unwrap() {
        let (mut route, asked) = asked();
        let id = yes(&mut route, asked).unwrap();
        route.start_reply(id, refused["reply"]["body"].clone());
        assert_eq!(
            route.state.panel().and_then(Panel::problem),
            Some("The vault didn’t accept this request."),
            "{name}"
        );
    }
}

#[test]
fn the_vault_names_the_new_account_even_when_the_saved_one_is_unknown() {
    let cases: Value =
        serde_json::from_str(fixture!("login-account-change-v1-pretag/cases.json")).unwrap();
    for name in ["other_account", "saved_account_unknown"] {
        let case = &cases[name];
        let mut route = before(case);
        let id = sign_in_again(&mut route, ID);
        answer(&mut route, id, case);
        let panel = route.state.panel().unwrap();
        let question = panel.account_question().unwrap();
        assert_eq!(question.title, "Replace the saved sign-in?");
        assert_eq!(
            question.text,
            case["wire"]["watch"][1]["body"]["message"]
                .as_str()
                .unwrap()
        );
        assert!(question.text.contains("fixture-work@example.com"));
        assert!(panel.page().is_none() && panel.copy_link().is_none());
        assert_eq!(route.writes.len(), 1);
        let next = yes(&mut route, id).unwrap();
        let allowed = &cases[format!("{name}_allowed")];
        assert_eq!(route.writes[1].2, as_sent(allowed));
        answer(&mut route, next, allowed);
        assert!(route.state.panel().is_none());
    }
}

#[test]
fn the_page_names_the_saved_account_and_says_when_it_has_no_name() {
    let (route, _) = asked();
    let question = route.state.panel().unwrap().account_question().unwrap();
    assert_eq!(question.title, "You signed in with a different account");
    assert_eq!(
        question.text,
        "Alfonso keeps the sign-in of fixture-person@example.com. Replace it with the account you just used?"
    );
    assert_eq!(question.keep, "Keep fixture-person@example.com");
    assert_eq!(question.replace, "Replace and sign in");

    for blank in [Value::Null, json!("  ")] {
        let mut case = samples()["other_account"].clone();
        case["connectors_before"][0]["identity"] = blank;
        let mut route = before(&case);
        let id = sign_in_again(&mut route, ID);
        answer(&mut route, id, &case);
        let question = route.state.panel().unwrap().account_question().unwrap();
        assert_eq!(
            question.text,
            "Alfonso keeps another account’s sign-in. Replace it with the account you just used?"
        );
        assert_eq!(question.keep, "Keep the saved one");
    }
}

#[test]
fn keeping_the_saved_account_sends_nothing_and_says_nothing() {
    for close in [Close::Panel, Close::Escape] {
        let (mut route, id) = asked();
        route.action(Press::Direct, |s, i| s.close(close, i));
        assert!(route.state.panel().is_none());
        assert_eq!(route.writes.len(), 1);
        assert_eq!(route.state.row_notice(ID), None);
        assert_eq!(route.state.list_notice(), None);
        assert!(route.state.done_notes(ID).is_empty());
        assert_eq!(yes(&mut route, id), None);
        // The next sign-in again is an ordinary one.
        sign_in_again(&mut route, ID);
        assert_eq!(route.writes[1].2, route.writes[0].2);
    }
}

#[test]
fn one_press_starts_one_session_and_only_that_one_carries_the_yes() {
    let (mut route, id) = asked();
    let refused = route.action(Press::Refused, |s, i| s.replace_account(id, i));
    assert_eq!(refused, None);
    assert!(route.state.panel().unwrap().account_question().is_some());
    assert_eq!(route.writes.len(), 1);

    let again = yes(&mut route, id).unwrap();
    assert_eq!(route.writes.len(), 2);
    assert_eq!(yes(&mut route, id), None, "a second press on the page");
    assert_eq!(yes(&mut route, again), None, "the session under way");
    assert_eq!(route.writes.len(), 2);
    assert_eq!(route.state.panel().unwrap().phase(), &PanelPhase::Starting);

    // The vault refuses the account all the same: an ordinary failure, and
    // starting again from it is an ordinary sign-in without the yes.
    answer(&mut route, again, &samples()["other_account"]);
    let panel = route.state.panel().unwrap();
    assert!(panel.account_question().is_none());
    assert!(matches!(panel.phase(), PanelPhase::Failed { .. }));
    assert_eq!(
        panel.words().unwrap().text,
        "You signed in to a different account. Nothing was changed."
    );
    assert_eq!(yes(&mut route, again), None);
    route
        .action(Press::Direct, |s, i| s.start_again(again, i))
        .expect("the failure offers the sign-in again");
    assert_eq!(route.writes[2].2, route.writes[0].2);
}

#[test]
fn the_page_goes_when_the_row_is_another_sign_in_and_stays_through_the_rest() {
    let listed = samples()["other_account"]["connectors_before"][0].clone();
    for (what, change) in [
        ("identity", json!("someone-else@example.com")),
        ("identity", Value::Null),
        ("account_id", json!("another-account")),
        ("incarnation", json!("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")),
        ("kind", json!("api_key")),
        ("home_computer", json!("fed-computer:other")),
        ("id", json!("oauth:other")),
    ] {
        let (mut route, id) = asked();
        let mut changed = listed.clone();
        changed[what] = change;
        route.notice();
        // Until the list is read again the row isn't known to be the same,
        // so the yes waits, and the page stays where it was.
        assert_eq!(yes(&mut route, id), None, "{what}");
        assert!(route.state.panel().is_some(), "{what}");
        route.list(vec![changed]);
        assert!(route.state.panel().is_none(), "{what}");
        assert_eq!(route.state.row_notice(ID), None, "{what}");
        assert_eq!(yes(&mut route, id), None, "{what}");
        assert_eq!(route.writes.len(), 1, "{what}");
    }

    let (mut route, id) = asked();
    let mut same = listed;
    same["status"] = json!({"state": "needs_sign_in"});
    same["name"] = json!("Gemini again");
    route.notice();
    route.list(vec![same]);
    assert!(route.state.panel().unwrap().account_question().is_some());
    assert!(yes(&mut route, id).is_some());
    assert_eq!(route.writes[1].2["params"]["replace_account"], json!(true));

    // A row that changed before the failure arrived is not asked about.
    let samples = samples();
    let case = &samples["other_account"];
    let mut route = before(case);
    let id = sign_in_again(&mut route, ID);
    let mut changed = case["connectors_before"][0].clone();
    changed["identity"] = json!("someone-else@example.com");
    route.notice();
    route.list(vec![changed]);
    answer(&mut route, id, case);
    let panel = route.state.panel().unwrap();
    assert!(matches!(panel.phase(), PanelPhase::Failed { .. }));
}

#[test]
fn losing_the_vault_takes_the_page_without_a_word() {
    let (mut route, id) = asked();
    route.state.route_lost();
    assert!(route.state.panel().is_none());
    assert_eq!(route.state.row_notice(ID), None);
    assert_eq!(yes(&mut route, id), None);
    assert_eq!(route.writes.len(), 1);
}

/// An MCP server's saved sign-in is asked about too, and its yes names the
/// server's address as its first start did.
#[test]
fn an_mcp_servers_sign_in_again_asks_and_keeps_its_address() {
    let id = server::new_id(SERVER).unwrap();
    let mut saved = row(&id, "needs_sign_in");
    saved["resource"] = json!(SERVER);
    saved["identity"] = json!("ada@example.com");
    let mut route = Route::new();
    route.list(vec![saved]);
    let start = sign_in_again(&mut route, &id);
    route.start_reply(
        start,
        json!({"session": "one", "mode": "loopback", "url": "https://accounts.example/"}),
    );
    route.session_event(json!({"event": "failed", "reason": "account_changed"}));
    yes(&mut route, start).expect("the yes starts the sign-in again");
    assert_eq!(
        route.writes[1].2["params"],
        json!({"provider": "mcp", "id": id, "resource": SERVER, "replace": true, "replace_account": true})
    );
}
