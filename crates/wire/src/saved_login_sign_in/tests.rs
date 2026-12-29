//! Approvals' recordings of a yes to a saved login that also covers signing in
//! (`fixtures/secret-sign-in-v1`): what this app reads of each card on
//! each kind of computer, what it says, and what it refuses. The answers of a
//! paired computer's card are replayed beside its route's own tests, and
//! those that sign a permission beside the permissions'.

use serde_json::{Value, json};

use super::FEATURE;
use crate::fleet_secret_card::local::{self, Facts, Serving};
use crate::fleet_secret_card::samples::{card, decode, encode};
use crate::fleet_secret_card::{
    Action, Route, allow_for_tests, declines_with, offers_allow, switched_for_tests,
};
use crate::grant_review::ALTERNATIVES;
use crate::vault_view::{ItemView, Names, VaultView, view_on};
use crate::wire::consent::{AnswerRequest, Card, answer_refusal_words, list_features};
use crate::wire::vault_approval::{
    Duration::{self, Once, Permanent, Session},
    statement_sha256,
};
use crate::wire::vault_cards::{FleetUse, UNREADABLE, VaultCard, home};

pub(crate) const ROUTES: [&str; 3] = ["local-desktop", "paired-desktop", "paired-phone"];
/// When every recorded card was filed and answered.
pub(crate) const FILED: i64 = 1_700_000_000_000;
/// The computer whose vault filed the cards, and the machine it runs on.
pub(crate) const HOME: &str = "11111111111111111111111111111111";
const MACHINE: &str = "22222222222222222222222222222222";
pub(crate) const GRANT: &str = "37373737373737373737373737373737";
const SENTENCE: &str =
    "Cedar may sign in to https://login.example.test with the secret example-login.";

pub(crate) fn permission() -> Value {
    serde_json::from_str(fixture!("secret-sign-in-v1/permission-card.json")).unwrap()
}

pub(crate) fn worker() -> Value {
    serde_json::from_str(fixture!("secret-sign-in-v1/worker-card.json")).unwrap()
}

/// The card of `suite` as `route` gets it.
pub(crate) fn served(suite: &Value, route: &str) -> Value {
    suite[route]["get"]["reply"]["result"].clone()
}

/// Checks that `ours` is the recorded answer, byte for byte but for the
/// features: the recorder names all it knows, and this app those the card
/// needs, `secret-sign-in` among them.
#[track_caller]
pub(crate) fn assert_recorded(exchange: &Value, ours: &Value) {
    let (mut recorded, mut ours) = (exchange["params"].clone(), ours.clone());
    let take = |value: &mut Value| -> Vec<Value> {
        let features = value.as_object_mut().unwrap().remove("clientFeatures");
        features.unwrap().as_array().unwrap().clone()
    };
    let (all, named) = (take(&mut recorded), take(&mut ours));
    assert_eq!(ours, recorded);
    assert!(named.contains(&json!(FEATURE)), "{named:?}");
    assert!(named.iter().all(|one| all.contains(one)), "{named:?}");
}

struct Known;

impl Names for Known {
    fn agent(&self, id: &str) -> Option<String> {
        (id == "agent-A").then(|| "Cedar".into())
    }
    fn computer(&self, _: &str) -> Option<String> {
        None
    }
    fn this_computer(&self) -> Option<String> {
        Some("Study computer".into())
    }
}

fn fleet(card: &Card) -> &FleetUse {
    match &card.vault {
        Some(Ok(VaultCard::FleetSecretUse(fleet))) => fleet,
        other => panic!("a request for a secret: {other:?}"),
    }
}

fn shown(card: &Card) -> VaultView {
    let route = crate::vault_view::Route::Here;
    let vault = card.vault.as_ref().unwrap();
    view_on(vault, card.expires_at, card.agent.as_deref(), &Known, route)
}

fn only_item(view: &VaultView) -> &ItemView {
    let [item] = view.items.as_slice() else {
        panic!("one request: {view:?}")
    };
    item
}

/// Whether `outer` can be allowed here, by the same rules on either kind of
/// list, and whether it can be declined.
fn takes(outer: &Value) -> (bool, bool) {
    let card = card(outer);
    let allows = offers_allow(&card, Route::Local);
    assert_eq!(allows, offers_allow(&card, Route::Paired));
    let declines = declines_with(&card, "decline")
        || matches!(
            card.pending_grant(&card.id, FILED),
            Some(crate::wire::consent::grant_frame::PendingGrant::DeclineOnly { .. })
        );
    (allows, declines)
}

/// Both cards read whole wherever they are listed: a yes that signs in, with
/// the choices they offer, said in the one sentence for it.
#[test]
fn both_cards_read_and_say_that_the_yes_signs_in_on_every_route() {
    let _fleet = allow_for_tests();
    let suite = permission();
    assert_eq!(suite["permission_line"], SENTENCE);
    for route in ROUTES {
        let outer = served(&suite, route);
        assert_eq!(takes(&outer), (true, true), "{route}");
        let read = card(&outer);
        let asked = fleet(&read);
        assert!(asked.item.decoded.sign_in, "{route}");
        assert_eq!(asked.item.decoded.durations, [Once, Session]);
        let [record] = asked.records.as_slice() else {
            panic!("one lasting choice")
        };
        assert_eq!(
            (record.grant_id.as_str(), record.duration, record.workers),
            (GRANT, Permanent, false)
        );
        let view = shown(&read);
        assert_eq!(
            view.header.as_deref(),
            Some(
                "Sign in to login.example.test with the saved login \u{201c}example-login\u{201d}?"
            )
        );
        let item = only_item(&view);
        assert_eq!(item.use_lines, [SENTENCE], "{route}");
        assert_eq!(item.records[0].signs_in.as_deref(), Some(SENTENCE));
    }
    let suite = worker();
    for route in ROUTES {
        let outer = served(&suite, route);
        assert_eq!(takes(&outer), (true, true), "{route}");
        let read = card(&outer);
        assert!(fleet(&read).item.decoded.sign_in && fleet(&read).records.is_empty());
        let view = shown(&read);
        assert_eq!(
            only_item(&view).use_lines,
            [
                "A worker of Cedar may sign in to https://login.example.test with the secret \
              example-login."
            ],
            "{route}"
        );
    }
}

/// The words of a Fonso's workers and of several sites. They are the grant
/// library's own from 0.6.6 on.
#[test]
fn the_sentence_names_the_workers_and_every_site() {
    let sites = |sites: &[&str]| sites.iter().map(|&one| one.to_owned()).collect::<Vec<_>>();
    for (who, origins, said) in [
        (
            "Cedar and its workers",
            sites(&["https://a.test"]),
            "Cedar and its workers may sign in to https://a.test with the secret x.",
        ),
        (
            "Cedar",
            sites(&["https://a.test", "https://b.test"]),
            "Cedar may sign in to https://a.test and https://b.test with the secret x.",
        ),
        (
            "Cedar",
            sites(&["https://a.test", "https://b.test", "https://c.test"]),
            "Cedar may sign in to https://a.test, https://b.test and https://c.test with the \
             secret x.",
        ),
    ] {
        assert_eq!(super::sentence(who, &origins, "x"), said);
    }
}

/// Without the feature the same card is served, and only its Decline works.
#[test]
fn an_app_without_the_feature_only_declines() {
    let _fleet = switched_for_tests(false);
    for suite in [permission(), worker()] {
        for route in ROUTES {
            let without = &suite[route]["app_without_the_feature"];
            let outer = served(&suite, route);
            assert_eq!(without["get"]["reply"]["result"], outer, "{route}");
            assert_eq!(takes(&outer), (false, true), "{route}");
            let refused = &without["allow"]["reply"]["error"];
            assert_eq!(refused["code"], "elicitation_invalid_choice");
            assert_eq!(
                answer_refusal_words(refused["code"].as_str().unwrap(), None),
                "The answer was not taken."
            );
            let declined = &without["decline"]["reply"]["result"];
            assert_eq!(declined["elicitation"]["answeredChoiceId"], "decline");
        }
    }
    assert!(!list_features().contains(&FEATURE));
}

/// A read of the list names the feature last, and only beside those of the
/// cards that can carry such a yes.
#[test]
fn a_read_names_the_feature_while_the_app_answers_such_cards() {
    for cards in [true, false] {
        let _fleet = switched_for_tests(cards);
        let named = list_features().last() == Some(&FEATURE);
        assert_eq!(named, cards);
    }
}

/// This computer's own list: the vault gets the statement as it was filed, and
/// Approvals then the recorded choice.
#[test]
fn this_computers_answers_are_the_recorded_ones() {
    let _fleet = allow_for_tests();
    let home = home::decode(
        format!(
            r#"{{"result":{{"mode":"fleet","home":true,"home_member_id":null,"desktop_approval":{{"mode":"confirm","device_fingerprint":"{HOME}"}}}}}}"#
        )
        .as_bytes(),
    )
    .unwrap();
    for (suite, choices) in [
        (permission(), &[("once", Once), ("session", Session)][..]),
        (worker(), &[("allow", Once)]),
    ] {
        let route = &suite["local-desktop"];
        let read = card(&served(&suite, "local-desktop"));
        let filing = read.fleet.as_deref().unwrap();
        let sent = |action: Action, duration: Duration| -> Value {
            let round = read.round;
            let answer =
                AnswerRequest::fleet_choice(&read.id, round, (filing, duration), action, false);
            let body: Value = serde_json::from_slice(answer.body()).unwrap();
            body["params"].clone()
        };
        for &(choice, duration) in choices {
            let facts = Facts {
                machine: Some(MACHINE),
                collides: false,
                home: Some(&home),
                duration: Some(duration),
                serving: Serving {
                    epoch: 1,
                    list: 1,
                    home: 1,
                },
            };
            let review = local::review(&read, &facts, FILED).unwrap();
            let handoff = review.issue(FILED).unwrap();
            let envelope = decode(handoff.envelope_b64url());
            let statement = &fleet(&read).item.statement_b64url;
            assert_eq!(decode(statement)["sign_in"], true);
            assert_eq!(
                envelope["items"][0]["statement_sha256"],
                statement_sha256(statement).unwrap(),
                "{choice}"
            );
            // The recording has no "For a day". Its answer differs from the
            // one for "Once" in the choice alone.
            let mut ours = sent(Action::Allow, duration);
            assert_eq!(ours["choiceId"], choice);
            let recorded = if duration == Session { "once" } else { choice };
            ours["choiceId"] = json!(recorded);
            assert_recorded(&route["answers"][recorded]["answer"], &ours);
        }
        let ours = sent(Action::Decline, Once);
        assert_recorded(&route["answers"]["decline"]["answer"], &ours);
    }
}

/// Every filing Approvals refuses, served as if it hadn't: no Allow, the
/// ordinary words for a card that can't be read whole, and Decline.
#[test]
fn no_filing_the_service_refuses_can_be_allowed() {
    let _fleet = allow_for_tests();
    let refusals: Value =
        serde_json::from_str(fixture!("secret-sign-in-v1/refusals.json")).unwrap();
    let refusals = refusals.as_object().unwrap();
    assert_eq!(refusals.len(), 6);
    for (case, refused) in refusals {
        assert_eq!(
            refused["reply"]["error"]["code"],
            "elicitation_invalid_request"
        );
        let params = &refused["params"];
        let outer = if params["kind"] == "grant" {
            let mut outer = served(&permission(), "local-desktop");
            let rendering = outer["grant"][ALTERNATIVES][0]["card"].take();
            outer["grant"] = params["grant"].clone();
            outer["grant"][ALTERNATIVES][0]["card"] = rendering;
            outer
        } else {
            let mut outer = served(&worker(), "local-desktop");
            outer["secretUse"]["items"] = params["secret_use"]["items"].clone();
            outer
        };
        only_declined(case, &outer);
    }
}

#[track_caller]
fn only_declined(case: &str, outer: &Value) {
    assert_eq!(takes(outer), (false, true), "{case}");
    let read = card(outer);
    if outer["kind"] == "grant" {
        assert!(read.is_grant() && read.grant_review().is_none(), "{case}");
    } else {
        assert_eq!(read.vault, Some(Err(UNREADABLE.to_owned())), "{case}");
    }
}

/// The worker's card with its statement changed, as the vault would encode it.
fn stated(change: impl FnOnce(&mut Value)) -> Value {
    crate::fleet_secret_card::samples::changed(&served(&worker(), "local-desktop"), change)
}

/// The Fonso's card with its one permission changed, and its record with it.
fn allowing(change: impl FnOnce(&mut Value)) -> Value {
    let mut outer = served(&permission(), "local-desktop");
    crate::grant_review::edit_listed_fixture(&mut outer, 0, |payload, _, _| change(payload));
    outer
}

type Change = fn(&mut Value);

/// The member says yes or isn't there, and only a website login has it.
#[test]
fn a_statement_that_says_it_in_any_other_way_leaves_only_decline() {
    let _fleet = allow_for_tests();
    assert_eq!(takes(&stated(|_| {})), (true, true));
    let changes: [(&str, Change); 5] = [
        ("false", |one| one["sign_in"] = json!(false)),
        ("a word", |one| one["sign_in"] = json!("true")),
        ("null", |one| one["sign_in"] = json!(null)),
        ("an API key", |one| {
            one["secret"]["kind"] = json!("agent_api_key");
            one["use"] = json!({"host": "api.test", "path_prefix": "",
                                "location": "authorization_bearer"});
        }),
        ("another spelling", |one| {
            let fields = one.as_object_mut().unwrap();
            fields.remove("sign_in");
            fields.insert("signIn".into(), json!(true));
        }),
    ];
    for (case, change) in changes {
        only_declined(case, &stated(change));
    }
    // The key itself is fine, so what was refused is the member.
    let key = stated(|one| {
        changes[3].1(one);
        one.as_object_mut().unwrap().remove("sign_in");
    });
    assert_eq!(takes(&key), (true, true));
}

/// The action stands alone and whole, on a saved login, and an automation
/// never has it.
#[test]
fn a_row_that_says_it_in_any_other_way_leaves_only_decline() {
    let _fleet = allow_for_tests();
    assert_eq!(takes(&allowing(|_| {})), (true, true));
    let changes: [(&str, Change); 6] = [
        ("another label", |one| {
            one["rows"][0]["actions"][0]["label"] = json!("Use this secret");
        }),
        ("another definition", |one| {
            one["rows"][0]["actions"][0]["definition_digest"] = json!("0".repeat(64));
        }),
        ("another effect", |one| {
            one["rows"][0]["actions"][0]["effect"] = json!("read");
        }),
        ("twice", |one| {
            let action = one["rows"][0]["actions"][0].clone();
            one["rows"][0]["actions"]
                .as_array_mut()
                .unwrap()
                .push(action);
        }),
        ("an unknown action", |one| {
            one["rows"][0]["actions"][0]["id"] = json!("sign_up");
        }),
        ("an automation", |one| {
            one["rows"][0]["holder"] = json!({
                "kind": "flow", "machine_id": MACHINE, "flow_id": "f", "install_id": "i",
                "version": 1, "code_hash": "0".repeat(64),
            });
        }),
    ];
    for (case, change) in changes {
        only_declined(case, &allowing(change));
    }
}

/// What the person signs is the permission as it was served, and a payload
/// that isn't the one its record names is none.
#[test]
fn the_permission_that_is_signed_is_the_served_one() {
    let _fleet = allow_for_tests();
    let outer = served(&permission(), "paired-desktop");
    let entry = &outer["grant"][ALTERNATIVES][0];
    let review = crate::grant_review::GrantReview::decode(&outer).unwrap();
    let signed = review.records()[0].signed();
    for (bytes, member) in [
        (signed.bytes(), "record_b64url"),
        (signed.payload(), "payload_b64url"),
    ] {
        use base64::Engine as _;
        let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
        assert_eq!(entry[member], bytes, "{member}");
    }
    let card = review.records()[0].card();
    assert_eq!(serde_json::to_value(card).unwrap(), entry["card"]);

    let mut other = outer.clone();
    let mut payload = decode(entry["payload_b64url"].as_str().unwrap());
    payload["rows"][0]["subject"]["id"] = json!("another-login");
    other["grant"][ALTERNATIVES][0]["payload_b64url"] = json!(encode(&payload));
    only_declined("another payload than the record's", &other);
}

/// A yes from before, which covers only filling the login in, keeps its words.
#[test]
fn a_yes_that_only_fills_the_login_in_keeps_its_words() {
    let _fleet = allow_for_tests();
    let refusals: Value =
        serde_json::from_str(fixture!("secret-sign-in-v1/refusals.json")).unwrap();
    let filed = |case: &str| refusals[case]["params"]["grant"].clone();
    // The parts of two refused filings that say nothing of signing in are
    // together an ordinary one.
    let mut grant = filed("only-the-statement-signs-in");
    grant["local_statement_b64url"] =
        filed("only-the-row-signs-in")["local_statement_b64url"].clone();
    let mut outer = served(&permission(), "local-desktop");
    let mut rendering = outer["grant"][ALTERNATIVES][0]["card"].take();
    rendering["rows"][0]["sends"] = json!(["Use this secret"]);
    rendering["expert"]["rows"][0]["actions"][0]["id"] = json!("use");
    outer["grant"] = grant;
    outer["grant"][ALTERNATIVES][0]["card"] = rendering;
    for one in [
        outer,
        stated(|one| {
            one.as_object_mut().unwrap().remove("sign_in");
        }),
    ] {
        assert_eq!(takes(&one), (true, true));
        let read = card(&one);
        assert!(!fleet(&read).item.decoded.sign_in);
        let features = read.fleet.as_deref().unwrap().answer_features();
        assert!(!features.contains(&FEATURE));
        let view = shown(&read);
        let item = only_item(&view);
        assert_eq!(item.use_lines, ["Signs in at https://login.example.test."]);
        assert!(item.records.iter().all(|one| one.signs_in.is_none()));
    }
}
