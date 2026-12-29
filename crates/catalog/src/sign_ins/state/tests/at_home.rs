//! Changing a login that another computer keeps, over the recordings of the
//! Credential Vault: what the copy's row offers for each state of the login,
//! what a request is made from, and what each answer leads to.

use super::*;
use crate::sign_ins::rows::RowAction;
use crate::sign_ins::state::at_home::{CopyFace, HomeCall, HomeLink, Reach, buttons};
use crate::sign_ins::uses::Section;
use crate::wire::conn::{PairedError, PairedFailure};
use crate::wire::connectors::Connector;
use crate::wire::connectors::manage::{Change, Order};

const STUDIO: &str = "0123456789abcdef0123456789abcdef";
const MAC: Option<&str> = Some("Mac Studio");
const LOGIN: &str = "antigravity:google:manage-condition";

fn recorded() -> Value {
    serde_json::from_str(fixture!("manage-phone-v1.2-pretag/cases.json")).unwrap()
}

/// The recorded row `id` of the vault that keeps it.
fn listed(id: &str) -> Value {
    let list = recorded()["connectors_list"]["reply"]["body"]["result"]["rows"].clone();
    let rows = list.as_array().unwrap();
    rows.iter().find(|row| row["id"] == id).unwrap().clone()
}

/// The login in `state`, without the recorded problem.
fn login(state: &str) -> Value {
    let mut row = listed(LOGIN);
    row.as_object_mut().unwrap().remove("condition");
    row["status"]["state"] = json!(state);
    row
}

/// What this computer's own vault lists of `row`: a copy, saved here on its
/// own.
fn copy(row: &Value) -> Value {
    let mut copy = row.clone();
    let members = copy.as_object_mut().unwrap();
    members.remove("permission_labels");
    members.insert("incarnation".into(), json!("copy"));
    members.insert(
        "home_computer".into(),
        json!(format!("fed-computer:{STUDIO}")),
    );
    copy
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

impl Route {
    fn follow(&mut self, reach: Reach) {
        let (_, effects) = self.state.follow_homes([(STUDIO.into(), reach)].into());
        self.effects.extend(effects);
        self.flush();
    }

    /// The read on its way, which must be the only call made since the last
    /// one was taken.
    fn home_read(&mut self) -> (HomeLink, String, u64) {
        let calls = std::mem::take(&mut self.homes);
        let [(to, HomeCall::Read { id, read })] = calls.as_slice() else {
            panic!("{calls:?}");
        };
        (to.clone(), id.clone(), *read)
    }

    fn home_change(&mut self) -> (WriteId, Order) {
        let calls = std::mem::take(&mut self.homes);
        let [(to, HomeCall::Change { write, order })] = calls.as_slice() else {
            panic!("{calls:?}");
        };
        assert_eq!(to.computer, STUDIO);
        (*write, order.clone())
    }

    fn home_answers(&mut self, rows: &[Value]) {
        let (to, id, read) = self.home_read();
        let reply = bytes(&json!({"result": {"rows": rows}}));
        self.state.home_read_reply(&to, &id, read, Ok(&reply));
    }

    fn change_answers(&mut self, write: WriteId, body: &Value) {
        let effect = self.state.home_change_reply(write, Ok(&bytes(body)));
        self.effects.extend(effect);
        self.flush();
    }

    fn press(&mut self, key: &RowKey, write: RowWrite) {
        self.action(Press::Direct, |state, input| {
            state.press_row(key, write, input)
        });
        match write {
            RowWrite::SignOut => {
                self.action(Press::Direct, |state, input| {
                    state.press_row(key, write, input)
                });
            }
            RowWrite::Remove => {
                if let Some(timer) = self.state.hold_timer() {
                    run_hold(self, timer);
                }
            }
            RowWrite::ClearCondition | RowWrite::Reactivate => {}
        }
    }

    fn copy_row(&self) -> Connector {
        self.state.rows().unwrap()[0].clone()
    }

    fn said(&self) -> Option<String> {
        self.state.home_notice(LOGIN, true, MAC)
    }
}

/// The page with one copy, whose login its own computer keeps as `home`.
fn opened(home: &Value) -> Route {
    let mut route = Route::new();
    route.list(vec![copy(home)]);
    assert!(route.state.open_row(home["id"].as_str().unwrap()));
    route.follow(Reach::Offered(1));
    route.home_answers(std::slice::from_ref(home));
    route
}

fn offered(route: &Route) -> Vec<String> {
    let copy = route.copy_row();
    let CopyFace::Changes(changes) = route.state.copy_face(&copy) else {
        panic!("{:?}", route.state.copy_face(&copy));
    };
    buttons(&changes.login, &copy, Section::AiModels, None)
        .into_iter()
        .map(|button| button.label.into_owned())
        .collect()
}

#[test]
fn a_copy_offers_what_its_login_offers_at_home_but_for_signing_in() {
    let mut suspended = suspension("ok");
    suspended["permission_labels"] = json!([]);
    suspended["fusiform_provider_id"] = json!("google");
    suspended["category"] = json!("ai_models");
    let mut planned = login("ok");
    planned["plan"] = json!({"tier": "pro", "name": "Pro", "source": "operator"});
    for (home, expected) in [
        (login("ok"), &["Set a plan…", "Sign out", "Remove…"][..]),
        (
            login("needs_sign_in"),
            &["Set a plan…", "Sign out", "Remove…"],
        ),
        (
            login("signed_out"),
            &["Turn back on", "Set a plan…", "Remove…"],
        ),
        (login("damaged"), &["Remove…"]),
        (planned, &["Set a plan…", "Sign out", "Remove…"]),
        (
            listed(LOGIN),
            &["I’ve confirmed it", "Set a plan…", "Sign out", "Remove…"],
        ),
        (
            suspended,
            &[
                "Google restored access",
                "Set a plan…",
                "Sign out",
                "Remove…",
            ],
        ),
    ] {
        let route = opened(&home);
        assert_eq!(offered(&route), expected, "{home}");
        // The same as on its own computer, where the sign-in can run.
        let own = decode(&home);
        let there: Vec<_> = crate::sign_ins::rows::row_buttons(&own, true, None)
            .into_iter()
            .filter(|button| button.action != RowAction::SignInAgain)
            .map(|button| button.label.into_owned())
            .collect();
        assert_eq!(offered(&route), there);
    }
}

fn decode(row: &Value) -> Connector {
    let list = bytes(&json!({"result": {"rows": [row]}}));
    crate::wire::connectors::decode_list(&list)
        .unwrap()
        .remove(0)
}

/// The buttons, the state and everything a request names come from the row
/// of the login's own vault, however the copy here stands.
#[test]
fn a_change_is_based_on_the_home_row_and_never_on_the_copy() {
    let home = login("signed_out");
    let mut route = Route::new();
    let mut behind = copy(&login("ok"));
    behind["sync"] = json!({"items": [{"item_id": "copy", "version": 9, "owner": "o",
        "created_at_ms": 1}]});
    route.list(vec![behind]);
    assert!(route.state.open_row(LOGIN));
    let own = route.state.row_key(LOGIN).unwrap();

    route.follow(Reach::Offered(1));
    assert_eq!(route.state.home_key(LOGIN), None, "nothing was read yet");
    assert_eq!(offered(&route), ["Set a plan…", "Sign out", "Remove…"]);
    route.home_answers(&[home]);
    assert_eq!(offered(&route), ["Turn back on", "Set a plan…", "Remove…"]);

    // The copy itself takes nothing, whatever is pressed on it.
    route.press(&own, RowWrite::Reactivate);
    route.press(&own, RowWrite::Remove);
    assert!(route.homes.is_empty() && route.writes.is_empty());

    let key = route.state.home_key(LOGIN).unwrap();
    route.press(&key, RowWrite::Reactivate);
    let (_, order) = route.home_change();
    assert_eq!(
        order,
        Order::new(Change::TurnOn, LOGIN, "<incarnation>", None)
    );
    assert!(
        route.writes.is_empty(),
        "this computer's vault is not asked"
    );
}

/// A name that sync carries sends the versions its own vault listed.
#[test]
fn a_removal_and_a_plan_name_the_versions_of_the_home_row() {
    let mut home = login("ok");
    home["sync"] = listed("apikey:openai:manage-synced")["sync"].clone();
    let mut route = opened(&home);
    let key = route.state.home_key(LOGIN).unwrap();
    route.press(&key, RowWrite::Remove);
    let (write, order) = route.home_change();
    let items = order.items.unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(
        (items[0].item_id.as_str(), items[0].version),
        ("55555555555555555555555555555555", 1)
    );
    route.change_answers(write, &json!({"result": {"removed": true}}));
    let reply = bytes(&json!({"result": {"rows": []}}));
    route.follow(Reach::Offered(1));
    let (to, id, read) = route.home_read();
    route.state.home_read_reply(&to, &id, read, Ok(&reply));
    let copy = route.copy_row();
    assert_eq!(route.state.copy_face(&copy), CopyFace::Removed);
    assert_eq!(route.said().as_deref(), Some("Changed on Mac Studio."));
}

#[test]
fn a_plan_is_set_and_let_go_on_the_home_row() {
    let mut home = login("ok");
    home["plan"] = json!({"tier": "max", "name": "Max", "source": "operator"});
    let mut route = opened(&home);
    let prices_read = route.read(ReadKind::Prices("google".into()));
    route.reply(&prices_read, prices("google", true));
    let pick = |route: &mut Route, tier: Option<&str>| {
        let key = route.state.home_key(LOGIN).unwrap();
        assert!(route.state.open_plan_picker(&key));
        route.action(Press::Direct, |state, input| {
            state.pick_plan(&key, tier, input)
        });
        route.home_change()
    };
    let (write, order) = pick(&mut route, Some("pro"));
    assert_eq!(order.change, Change::SetPlan(Some("pro".into())));
    route.change_answers(write, &json!({"result": {"plan_tier": "pro"}}));
    // The row shows the new plan before its own computer's list is read.
    let shown = route.state.shown(&route.copy_row()).into_owned();
    assert_eq!(shown.plan.unwrap().name.as_deref(), Some("Pro"));
    home["plan"] = json!({"tier": "pro", "name": "Pro", "source": "operator"});
    route.follow(Reach::Offered(1));
    route.home_answers(&[home]);
    let (_, order) = pick(&mut route, None);
    assert_eq!(order.change, Change::SetPlan(None));
}

/// Each recorded refusal, in the page's words, and whether the login is read
/// again before another press can go.
#[test]
fn every_recorded_refusal_has_its_words() {
    let looked = "It changed on Mac Studio meanwhile. Look at it once more, then press again.";
    let mut seen = std::collections::BTreeSet::new();
    for (method, write) in [
        ("manage.logout", RowWrite::SignOut),
        ("manage.remove", RowWrite::Remove),
        ("manage.reactivate", RowWrite::Reactivate),
        ("manage.clear_condition", RowWrite::ClearCondition),
    ] {
        let home = match write {
            RowWrite::Reactivate => login("signed_out"),
            _ => listed(LOGIN),
        };
        let recorded = recorded();
        for (name, case) in recorded["ops"][method]["refusals"].as_object().unwrap() {
            let mut route = opened(&home);
            let key = route.state.home_key(LOGIN).unwrap();
            route.press(&key, write);
            let (id, _) = route.home_change();
            assert_eq!(route.state.home_key(LOGIN), None, "{name}: it waits");
            route.change_answers(id, &case["reply"]["body"]);
            let code = case["reply"]["body"]["result"]["error"]["code"]
                .as_str()
                .unwrap();
            let (words, reads) = match code {
                "approval_declined" if write == RowWrite::Remove => {
                    (Some("You didn’t confirm. Nothing was deleted."), false)
                }
                "approval_declined" => (Some("You didn’t confirm."), false),
                "approval_unavailable" => (
                    Some(
                        "This computer couldn’t ask you to verify it’s you. Try again in a moment.",
                    ),
                    false,
                ),
                "row_changed" | "not_found" => (Some(looked), true),
                "sync_not_ready" => (Some("Sync of saved keys is off on Mac Studio."), false),
                "phone_not_registered" => (
                    Some("This app isn’t paired with Mac Studio any more."),
                    false,
                ),
                "manage_home_elsewhere" => (None, true),
                _ => (Some("Mac Studio refused it."), false),
            };
            assert_eq!(route.said().as_deref(), words, "{method} {name}");
            route.follow(Reach::Offered(1));
            assert_eq!(!route.homes.is_empty(), reads, "{method} {name}");
            // Whatever it said, nothing is sent again.
            assert!(
                route
                    .homes
                    .iter()
                    .all(|(_, call)| matches!(call, HomeCall::Read { .. }))
            );
            let copy = route.copy_row();
            let face = route.state.copy_face(&copy);
            if code == "phone_not_registered" {
                assert_eq!(face, CopyFace::Read { away: false }, "{name}");
            } else {
                assert!(matches!(face, CopyFace::Changes(_)), "{name}: {face:?}");
            }
            seen.insert(code.to_owned());
        }
    }
    assert_eq!(seen.len(), 12, "{seen:?}");
}

/// The two refusals that only a desktop app gets come with the vault's own
/// sentence, which is right as it stands.
#[test]
fn a_check_that_couldnt_be_asked_says_the_vaults_sentence() {
    let samples: Value =
        serde_json::from_str(fixture!("manage-desktop-v1-pretag/cases.json")).unwrap();
    for (name, words) in [
        (
            "approval_unavailable.no_key",
            "The other computer doesn't have this app's approval key yet.",
        ),
        (
            "approval_unavailable.not_connected",
            "Alfonso is disconnected on this computer. Try again when it reconnects.",
        ),
    ] {
        let cases = samples["cases"].as_array().unwrap();
        let case = cases.iter().find(|case| case["name"] == name).unwrap();
        let mut route = opened(&login("ok"));
        let key = route.state.home_key(LOGIN).unwrap();
        route.press(&key, RowWrite::SignOut);
        let (id, _) = route.home_change();
        route.change_answers(id, &case["reply"]["body"]);
        assert_eq!(route.said().as_deref(), Some(words));
        assert!(route.state.home_key(LOGIN).is_some(), "it can be pressed");
    }
}

/// A lost answer is settled by one read of the login, and never by sending
/// the change again.
#[test]
fn after_a_lost_answer_the_home_row_says_whether_it_worked() {
    for (after, said) in [("signed_out", Some("Changed on Mac Studio.")), ("ok", None)] {
        let mut route = opened(&login("ok"));
        let key = route.state.home_key(LOGIN).unwrap();
        route.press(&key, RowWrite::SignOut);
        let (id, _) = route.home_change();
        let lost = PairedError::Failed(PairedFailure::TimedOut);
        assert!(route.state.home_change_reply(id, Err(&lost)).is_none());
        assert_eq!(
            route.said().as_deref(),
            Some("It isn’t known whether it worked.")
        );
        assert_eq!(route.state.home_key(LOGIN), None);
        route.follow(Reach::Offered(1));

        // A read that fails settles nothing.
        let (to, name, read) = route.home_read();
        route.state.home_read_reply(&to, &name, read, Err(&lost));
        let copy = route.copy_row();
        let CopyFace::Changes(changes) = route.state.copy_face(&copy) else {
            panic!("the row still offers its buttons");
        };
        assert!(changes.failed && changes.key.is_none());
        route.follow(Reach::Offered(1));
        assert!(route.homes.is_empty(), "nothing reads on its own");
        route.state.read_home_again(LOGIN);
        route.follow(Reach::Offered(1));
        route.home_answers(&[login(after)]);

        assert_eq!(route.said().as_deref(), said, "{after}");
        assert!(route.state.home_key(LOGIN).is_some(), "it can be pressed");
        route.follow(Reach::Offered(1));
        assert!(route.homes.is_empty());
    }
}

#[test]
fn a_press_made_for_an_earlier_row_sends_nothing() {
    let mut route = opened(&login("ok"));
    let drawn = route.state.home_key(LOGIN).unwrap();
    // The link was replaced, and the login was saved anew meanwhile.
    route.follow(Reach::Offered(2));
    route.press(&drawn, RowWrite::SignOut);
    let mut anew = login("ok");
    anew["incarnation"] = json!("another");
    let (to, id, read) = route.home_read();
    assert_eq!(to.link, 2);
    let reply = bytes(&json!({"result": {"rows": [anew]}}));
    route.state.home_read_reply(&to, &id, read, Ok(&reply));
    route.press(&drawn, RowWrite::SignOut);
    route.press(&drawn, RowWrite::Remove);
    assert!(route.homes.is_empty());

    let now = route.state.home_key(LOGIN).unwrap();
    route.press(&now, RowWrite::SignOut);
    assert_eq!(route.home_change().1.incarnation, "another");
}

/// One press authorises one request, and the operation the gate is asked for
/// names the computer and the whole request.
#[test]
fn a_press_names_the_computer_and_what_it_was_drawn_for() {
    let mut route = opened(&login("ok"));
    let key = route.state.home_key(LOGIN).unwrap();
    route.action(Press::Direct, |state, input| {
        state.press_row(&key, RowWrite::SignOut, input)
    });
    assert!(route.homes.is_empty(), "the first press only readies it");
    let (_, operation) = route.state.armed().unwrap();
    assert_eq!(operation.kind, "manage.logout");
    assert_eq!(operation.target, json!([STUDIO, LOGIN]).to_string());
    let choice: Value = serde_json::from_str(&operation.choice).unwrap();
    assert_eq!(
        choice,
        json!({"method": "manage.logout",
            "params": {"id": LOGIN, "incarnation": "<incarnation>"}})
    );
    // A look-only window sends nothing.
    route.gate = Gate::default();
    route.action(Press::Direct, |state, input| {
        state.press_row(&key, RowWrite::SignOut, input)
    });
    assert!(route.homes.is_empty());
}

fn face<'a>(route: &'a Route, copy: &'a Connector) -> CopyFace<'a> {
    route.state.copy_face(copy)
}

#[test]
fn a_copy_is_only_read_unless_its_computer_takes_changes_now() {
    let mut route = Route::new();
    route.list(vec![copy(&login("ok"))]);
    let copy = route.copy_row();
    assert_eq!(face(&route, &copy), CopyFace::Read { away: false });
    route.follow(Reach::Away);
    assert_eq!(face(&route, &copy), CopyFace::Read { away: true });

    // Reached, it is asked only once the row opens, and once.
    route.follow(Reach::Offered(1));
    assert!(route.homes.is_empty());
    route.state.open_row(LOGIN);
    route.follow(Reach::Offered(1));
    route.home_answers(&[login("ok")]);
    route.follow(Reach::Offered(1));
    assert!(route.homes.is_empty());

    // The link went and came back: what was read before doesn't count.
    route.follow(Reach::Away);
    assert_eq!(face(&route, &copy), CopyFace::Read { away: true });
    assert_eq!(route.state.home_key(LOGIN), None);
    route.follow(Reach::Offered(2));
    assert_eq!(route.state.home_key(LOGIN), None);
    route.home_answers(&[login("ok")]);
    assert!(route.state.home_key(LOGIN).is_some());
}

/// Services on either side that are too old refuse the read or leave out what
/// only a newer vault sends: the row then reads as it always did.
#[test]
fn an_older_computer_leaves_the_copy_as_it_was() {
    let refused = |code: &str| PairedError::Refused {
        code: code.into(),
        message: String::new(),
        detail: None,
    };
    let mut old = login("ok");
    old.as_object_mut().unwrap().remove("permission_labels");
    let old = bytes(&json!({"result": {"rows": [old]}}));
    let shut = refused("fed_not_exposed");
    for reply in [
        Ok(&old[..]),
        Err(&PairedError::OperationNotShared),
        Err(&shut),
    ] {
        let mut route = Route::new();
        route.list(vec![copy(&login("ok"))]);
        route.state.open_row(LOGIN);
        route.follow(Reach::Offered(1));
        let (to, id, read) = route.home_read();
        route.state.home_read_reply(&to, &id, read, reply);
        let copy = route.copy_row();
        assert_eq!(route.state.copy_face(&copy), CopyFace::Read { away: false });
        assert_eq!(route.said(), None);
        route.follow(Reach::Offered(1));
        assert!(
            route.homes.is_empty(),
            "it isn't asked again over this link"
        );
        // Its services started again, over the link that stayed.
        route.follow(Reach::Unoffered);
        route.follow(Reach::Offered(1));
        assert!(!route.homes.is_empty(), "they may be newer now");
    }

    // The same for a change: nothing was made, and no refusal is claimed.
    let mut route = opened(&login("ok"));
    let key = route.state.home_key(LOGIN).unwrap();
    route.press(&key, RowWrite::SignOut);
    let (id, _) = route.home_change();
    route.state.home_change_reply(id, Err(&shut));
    let copy = route.copy_row();
    assert_eq!(route.state.copy_face(&copy), CopyFace::Read { away: false });
    assert_eq!(route.said(), None);
}

/// The row shows the new state at once, and stops saying that it changed once
/// this computer's own list says the same.
#[test]
fn a_changed_login_shows_until_this_computers_list_says_the_same() {
    let mut route = opened(&login("ok"));
    let key = route.state.home_key(LOGIN).unwrap();
    route.press(&key, RowWrite::SignOut);
    assert_eq!(
        route.state.home_notice(LOGIN, true, MAC).as_deref(),
        Some("Waiting for you to verify it’s you…")
    );
    let (id, _) = route.home_change();
    let done = recorded()["ops"]["manage.logout"]["success"]["success"]["reply"]["body"].clone();
    route.change_answers(id, &done);
    let state = |route: &Route| route.state.shown(&route.copy_row()).status.state;
    assert_eq!(state(&route), connectors_state("signed_out"));
    route.follow(Reach::Offered(1));
    route.home_answers(&[login("signed_out")]);
    assert_eq!(offered(&route)[0], "Turn back on");

    // The own list is read for another reason, and the copy still lags.
    let read = route.state.reread_list();
    route.effects.push(read);
    route.flush();
    route.list(vec![copy(&login("ok"))]);
    assert_eq!(state(&route), connectors_state("signed_out"));
    assert_eq!(route.said().as_deref(), Some("Changed on Mac Studio."));
    assert_eq!(route.state.home_notice(LOGIN, false, MAC), None);

    let read = route.state.reread_list();
    route.effects.push(read);
    route.flush();
    route.list(vec![copy(&login("signed_out"))]);
    assert_eq!(route.said(), None);
    assert_eq!(state(&route), connectors_state("signed_out"));
}

fn connectors_state(state: &str) -> crate::wire::connectors::State {
    decode(&login(state)).status.state
}

#[test]
fn without_a_name_the_sentences_still_say_which_computer() {
    use crate::sign_ins::at_home::words;
    assert_eq!(
        words::away(None),
        "The computer that keeps it isn’t connected right now."
    );
    assert_eq!(
        words::remove("Claude", None, MAC),
        "Remove Claude from Mac Studio and all your computers?"
    );
    assert_eq!(
        words::remove("Claude", Some("me@example.com"), None),
        "Remove Claude, me@example.com, from the computer that keeps it and all your computers?"
    );
    assert_eq!(words::sign_in_again(MAC), "Sign in again on Mac Studio.");
    assert_eq!(
        words::remove_note(false, MAC),
        "This deletes the sign-in from the vault on Mac Studio."
    );
}
