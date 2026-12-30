//! Pressing a reviewed personal sign-in through the real input gate, and the
//! vault's recorded answers to what it sent
//! (`fixtures/own-client-start-v1/cases.json`), delivered offline.

use serde_json::{Value, json};

use super::*;
use crate::sign_ins::words;
use crate::wire::login::{Failure, Mode};

/// One recorded case: the request the vault took, its reply and the event
/// that ended its session.
fn recorded(case: &str) -> Value {
    let all: Value =
        serde_json::from_slice(fixture_bytes!("own-client-start-v1/cases.json")).unwrap();
    all["cases"][case].clone()
}

/// The card a recorded start was made from: its provider's need, asking
/// for exactly the recorded permissions, which its connector lists.
fn recorded_card(provider: &str, params: &Value) -> Card {
    let mut card = Card::new(provider);
    card.scopes = params["scopes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|scope| scope.as_str().unwrap().to_owned())
        .collect();
    card.connector = connector(&card.scopes);
    card
}

/// The bytes of the one start a press sent, whose body holds a secret.
fn start_body(effect: &Effect) -> &[u8] {
    match effect {
        Effect::Write {
            kind: WriteKind::Start,
            body: WriteBody::Key((_, _, body)),
            ..
        } => body.as_ref(),
        _ => panic!("a personal press sends one start, its body held as a key"),
    }
}

fn write_id(effect: &Effect) -> WriteId {
    match effect {
        Effect::Write { id, .. } => *id,
        _ => panic!("a press sends a write"),
    }
}

/// The gate choice expected for a review, written out by hand.
fn expected_choice(
    review: &PersonalReview,
    opening: u64,
    origin: &str,
    action: &str,
    provider: &str,
    scopes: &[String],
) -> String {
    let scopes: Vec<String> = scopes.iter().map(|scope| format!("\"{scope}\"")).collect();
    format!(
        "[\"personal-app\",{},{},{opening},1,\"{origin}\",\"{action}\",\"{provider}\",[{}]]",
        review.generation.0,
        review.serial,
        scopes.join(",")
    )
}

impl Vault {
    /// Reviews `facts`, presses them with `client`, and returns the review
    /// and the start sent.
    fn dispatch(
        &mut self,
        facts: PersonalFacts<'_>,
        client: (Option<KeyText>, Option<KeyText>),
    ) -> (PersonalReview, WriteId) {
        let review = self.review(facts).unwrap();
        self.press_with(&review, facts, client.0, client.1, Press::Direct)
            .unwrap();
        (review, write_id(self.sent.last().unwrap()))
    }

    fn start_reply(&mut self, id: WriteId, body: &Value) -> Vec<Effect> {
        self.state
            .start_reply(id, Ok(&serde_json::to_vec(body).unwrap()))
    }

    /// Delivers a reply that opens a session: exactly one watch, and no
    /// browser or clipboard action.
    fn watched(&mut self, id: WriteId, body: &Value) -> SessionWatch {
        let mut effects = self.start_reply(id, body);
        assert_eq!(effects.len(), 1, "one effect for a live start");
        let Some(Effect::WatchSession(watch)) = effects.pop() else {
            panic!("a live start is watched, nothing else");
        };
        watch
    }

    fn event(&mut self, watch: &SessionWatch, body: &Value) {
        self.state
            .session_reply(watch, Ok(&serde_json::to_vec(body).unwrap()));
    }

    fn panel(&self) -> &Panel {
        self.state.panel().expect("a personal panel is open")
    }

    /// Something earlier in Sign-ins & keys that a card's sign-in must not
    /// touch: a row opened, with its done notes.
    fn open_earlier_row(&mut self) {
        self.state.opened_row = Some(KEY_ID.into());
        self.state
            .done
            .insert(KEY_ID.into(), vec!["Earlier".into()]);
    }

    fn earlier_row_untouched(&self) {
        assert_eq!(self.state.opened_row.as_deref(), Some(KEY_ID));
        assert_eq!(self.state.done.len(), 1);
        assert!(self.state.done.contains_key(KEY_ID));
    }
}

#[test]
fn a_personal_add_binds_the_named_account_even_when_the_default_is_taken() {
    let mut vault = Vault::ready(vec![account(GOOGLE_ID, GOOGLE)], entries());
    let named = |label| PersonalFacts {
        origin: PersonalOrigin::Add {
            entry_id: GOOGLE_ID,
            label: Some(label),
        },
        ..add(GOOGLE_ID)
    };
    for bad in ["", "two words", " a", "a:b", "a|b"] {
        vault.refuses(named(bad), ReviewRefusal::Request(PersonalRefusal::EntryId));
    }
    let review = vault.review(named("work")).unwrap();
    assert_eq!(
        personal_operation(&review).target,
        "oauth:google-workspace:work"
    );
    vault.press_refuses(&review, named("other"), ReviewRefusal::Changed);
    assert!(vault.sent.is_empty());
    let fresh = vault.review(named("work")).unwrap();
    vault.press(&fresh, named("work")).unwrap();
    assert_eq!(vault.sent.len(), 1);
    let sent: Value = serde_json::from_slice(start_body(&vault.sent[0])).unwrap();
    assert_eq!(sent["params"]["id"], personal_operation(&fresh).target);
    assert_eq!(sent["params"]["replace"], false);
    let mut vault = Vault::ready(
        vec![account("oauth:google-workspace:work", GOOGLE)],
        entries(),
    );
    vault.refuses(named("work"), ReviewRefusal::IdTaken);
}

#[test]
fn mail_reauth_keeps_the_credential_and_never_offers_to_replace_the_mailbox() {
    for event in [
        json!({"result":{"event":"done", "id":GOOGLE_ID,
            "identity":{"email":"office@example.org"}, "notes":[]}}),
        json!({"result":{"event":"failed", "reason":"account_changed"}}),
    ] {
        let mut vault = Vault::ready(vec![account(GOOGLE_ID, GOOGLE)], entries());
        assert!(vault.state.open_row(GOOGLE_ID));
        let key = vault.state.row_key(GOOGLE_ID).unwrap();
        let effect = vault
            .state
            .start_row(
                &key,
                RowAction::SignInAgain,
                Vault::input(&mut vault.gate, vault.now),
            )
            .unwrap();
        let id = write_id(&effect);
        let Effect::Write {
            body: WriteBody::Plain((_, _, body)),
            ..
        } = effect
        else {
            panic!("a Google renewal sends login.start");
        };
        let sent: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(sent["params"]["id"], GOOGLE_ID);
        assert_eq!(sent["params"]["replace"], true);
        assert!(sent["params"].get("replace_account").is_none());
        assert!(vault.state.hold_mail_sign_in(id, Some(GOOGLE_ID)));
        let watch = vault.watched(id, &recorded("google-workspace_new_id")["reply"]["body"]);
        let (start, answer) = vault
            .state
            .mail_sign_in_reply(&watch, &serde_json::to_vec(&event).unwrap())
            .unwrap();
        assert_eq!(start, id);
        vault.event(&watch, &event);
        if event["result"]["event"] == "done" {
            assert!(matches!(answer, MailAnswer::Mailbox(email) if email == "office@example.org"));
            assert!(vault.state.panel().is_none());
        } else {
            assert!(matches!(answer, MailAnswer::AnotherMailbox));
            assert!(vault.panel().ended());
            assert!(vault.panel().account_question().is_none());
        }
    }
}

#[test]
fn google_add_sends_no_permissions_and_ends_on_its_done_id() {
    let mut vault = Vault::ready(Vec::new(), labelled_entries());
    let review = vault.review(add(GOOGLE_LABELLED)).unwrap();
    assert_eq!(
        personal_operation(&review),
        Operation {
            kind: "login.start",
            target: GOOGLE_LABELLED.into(),
            choice: expected_choice(&review, 3, "add", "new", GOOGLE, &[]),
        }
    );
    vault
        .press(&review, add(GOOGLE_LABELLED))
        .expect("a reviewed add starts");
    assert_eq!(vault.sent.len(), 1);
    assert_eq!(
        std::str::from_utf8(start_body(&vault.sent[0])).unwrap(),
        concat!(
            r#"{"method":"login.start","params":{"provider":"google-workspace","#,
            r#""replace":false,"id":"oauth:google-workspace:own-client-start","#,
            r#""scopes":[],"client_id":"synthetic-workspace-client","#,
            r#""client_secret":"<client-secret>"}}"#
        )
    );
    let id = write_id(&vault.sent[0]);
    let panel = vault.panel();
    assert_eq!(panel.id(), id);
    assert_eq!(panel.phase(), &PanelPhase::Starting);
    assert_eq!(panel.connect(), None);
    assert_eq!(panel.opening(), Some(3));
    assert_eq!(panel.start_again_label(), None);

    // The recorded new Google Workspace account's reply and ending.
    let case = recorded("google-workspace_new_id");
    let watch = vault.watched(id, &case["reply"]["body"]);
    let session = vault.panel().session.as_ref().unwrap();
    assert_eq!(
        session.url.as_deref(),
        case["reply"]["body"]["result"]["url"].as_str(),
        "the sign-in address is kept exactly as the vault gave it"
    );
    assert_eq!(vault.panel().phase(), &PanelPhase::Live(Mode::Loopback));
    vault.event(&watch, &case["terminal"]["body"]);
    assert!(vault.state.panel().is_none());
    assert_eq!(vault.state.opened_row.as_deref(), Some(GOOGLE_LABELLED));
    assert!(vault.state.done.contains_key(GOOGLE_LABELLED));
    assert_eq!(vault.sent.len(), 1, "nothing more is sent");
}

#[test]
fn connect_new_sends_the_recorded_start_for_each_provider() {
    for (case, provider, labelled) in [
        ("google-workspace_new_id", GOOGLE, GOOGLE_LABELLED),
        ("slack_new_id", SLACK, SLACK_LABELLED),
    ] {
        let case = recorded(case);
        let params = &case["request"]["params"];
        let mut vault = Vault::ready(Vec::new(), labelled_entries());
        vault.open_earlier_row();
        vault.state.list_notice = Some("Earlier".into());
        let card = recorded_card(provider, params);
        let client = (
            text(params["client_id"].as_str().unwrap()),
            text(params["client_secret"].as_str().unwrap()),
        );
        let (review, id) = vault.dispatch(card.new_account(labelled), client);
        assert_eq!(
            personal_operation(&review),
            Operation {
                kind: "login.start",
                target: labelled.into(),
                choice: expected_choice(&review, 7, "connect", "new", provider, &card.scopes),
            }
        );
        let sent: Value = serde_json::from_slice(start_body(&vault.sent[0])).unwrap();
        assert_eq!(sent, json!({"method":"login.start","params":params}));
        assert_eq!(vault.panel().connect(), Some(&card.need));
        assert_eq!(vault.panel().opening(), Some(card.opening));
        // A card's sign-in leaves the Sign-ins & keys list's notice alone.
        assert_eq!(vault.state.list_notice(), Some("Earlier"));

        let watch = vault.watched(id, &case["reply"]["body"]);
        vault.event(&watch, &case["terminal"]["body"]);
        assert!(
            vault.state.panel().is_none(),
            "{provider}: the card's panel closes"
        );
        vault.earlier_row_untouched();
        assert_eq!(vault.sent.len(), 1);
    }
}

#[test]
fn connect_replace_sends_the_recorded_start_for_each_provider() {
    for (case, provider, labelled, ending) in [
        (
            "google-workspace_replace_reuse",
            GOOGLE,
            GOOGLE_LABELLED,
            None,
        ),
        ("slack_replace_reuse", SLACK, SLACK_LABELLED, None),
        (
            "google-workspace_scope_not_granted",
            GOOGLE,
            GOOGLE_LABELLED,
            Some(Failure::ScopeNotGranted),
        ),
        (
            "slack_missing_scope",
            SLACK,
            SLACK_LABELLED,
            Some(Failure::ScopeNotGranted),
        ),
    ] {
        let case = recorded(case);
        let params = &case["request"]["params"];
        // The catalog lists only `oauth:google-workspace` and `oauth:slack`;
        // the saved accounts are under labelled ids.
        let mut vault = Vault::ready(vec![account(labelled, provider)], entries());
        vault.open_earlier_row();
        let key = vault.state.row_key(labelled).unwrap();
        let card = recorded_card(provider, params);
        let (review, id) = vault.dispatch(card.again(&key), (None, None));
        assert_eq!(
            personal_operation(&review),
            Operation {
                kind: "login.start",
                target: labelled.into(),
                choice: expected_choice(&review, 7, "connect", "replace", provider, &card.scopes),
            }
        );
        let sent: Value = serde_json::from_slice(start_body(&vault.sent[0])).unwrap();
        assert_eq!(sent, json!({"method":"login.start","params":params}));
        assert_eq!(vault.panel().connect(), Some(&card.need));

        let watch = vault.watched(id, &case["reply"]["body"]);
        vault.event(&watch, &case["terminal"]["body"]);
        match ending {
            None => assert!(vault.state.panel().is_none()),
            Some(reason) => {
                let panel = vault.panel();
                assert!(matches!(panel.phase(), PanelPhase::Failed { .. }));
                assert_eq!(
                    panel.problem(),
                    Some(&*words::failure(reason, Mode::Loopback, &panel.provider))
                );
                // The vault's own list of what was missing isn't shown.
                let missing = case["terminal"]["body"]["missing_scopes"][0]
                    .as_str()
                    .unwrap();
                assert!(!panel.problem().unwrap().contains(missing));
                assert_eq!(panel.start_again_label(), None);
            }
        }
        // The saved account stays listed as it was, and nothing is read
        // again or sent.
        assert_eq!(vault.state.row_key(labelled), Some(key));
        vault.earlier_row_untouched();
        assert_eq!(vault.sent.len(), 1);
    }
}

#[test]
fn a_recorded_client_mismatch_ends_a_legal_watched_start() {
    // The recordings sent app values with an empty permission list on a
    // replacement, which this app can't build; their ending is delivered to
    // a replacement it can.
    for (case, provider, labelled) in [
        ("google-workspace_client_mismatch", GOOGLE, GOOGLE_LABELLED),
        ("slack_different_client", SLACK, SLACK_LABELLED),
    ] {
        let case = recorded(case);
        assert_eq!(case["terminal"]["body"]["reason"], "client_mismatch");
        let mut vault = Vault::ready(vec![account(labelled, provider)], entries());
        let key = vault.state.row_key(labelled).unwrap();
        let card = Card::new(provider);
        let (_, id) = vault.dispatch(card.again(&key), (None, None));
        let watch = vault.watched(id, &case["reply"]["body"]);
        vault.event(&watch, &case["terminal"]["body"]);
        let panel = vault.panel();
        assert_eq!(
            panel.phase(),
            &PanelPhase::Failed {
                mode: Some(Mode::Loopback),
                key_rejected: false
            }
        );
        assert_eq!(
            panel.problem(),
            Some(&*words::failure(
                Failure::ClientMismatch,
                Mode::Loopback,
                &panel.provider
            ))
        );
        // Nothing on the failed panel sends the request again.
        let now = vault.now;
        let again = vault.state.start_again(
            id,
            Input {
                gate: &mut vault.gate,
                press: Press::Direct,
                now,
            },
        );
        assert!(again.is_none());
        assert_eq!(vault.state.row_key(labelled), Some(key));
        assert_eq!(vault.sent.len(), 1);
    }
}

#[test]
fn a_done_naming_another_id_is_an_unknown_ending() {
    let other = json!({"event":"done","id":"oauth:google-workspace:someone-else","notes":[]});
    let reply = recorded("google-workspace_new_id")["reply"]["body"].clone();

    let mut vault = Vault::ready(Vec::new(), labelled_entries());
    let (_, id) = vault.dispatch(add(GOOGLE_LABELLED), client_for(add(GOOGLE_LABELLED)));
    let watch = vault.watched(id, &reply);
    vault.event(&watch, &other);
    assert_eq!(vault.panel().problem(), Some(words::UNKNOWN_ENDING));
    assert!(vault.state.done.is_empty());
    assert_eq!(vault.state.opened_row, None);

    let mut vault = Vault::ready(Vec::new(), labelled_entries());
    vault.open_earlier_row();
    let card = Card::new(GOOGLE);
    let facts = card.new_account(GOOGLE_LABELLED);
    let (_, id) = vault.dispatch(facts, client_for(facts));
    let watch = vault.watched(id, &reply);
    vault.event(&watch, &other);
    assert_eq!(vault.panel().problem(), Some(words::UNKNOWN_ENDING));
    vault.earlier_row_untouched();
}

#[test]
fn an_unknown_mode_gets_no_watch_and_a_reply_is_taken_once() {
    let mut vault = Vault::ready(Vec::new(), entries());
    let card = Card::new(SLACK);
    let facts = card.new_account(SLACK_ID);
    let (_, id) = vault.dispatch(facts, client_for(facts));
    let unknown = json!({"result":{"mode":"carrier","session":"05050505050505050505050505050505"}});
    assert!(vault.start_reply(id, &unknown).is_empty());
    assert_eq!(vault.panel().phase(), &PanelPhase::UnknownMode);
    assert_eq!(vault.panel().start_again_label(), None);

    let mut vault = Vault::ready(Vec::new(), entries());
    let (_, id) = vault.dispatch(facts, client_for(facts));
    let reply = recorded("slack_new_id")["reply"]["body"].clone();
    vault.watched(id, &reply);
    assert!(
        vault.start_reply(id, &reply).is_empty(),
        "a second reply opens no second watch"
    );
    assert_eq!(vault.sent.len(), 1);
}

#[test]
fn a_personal_start_keeps_no_copy_of_what_it_sent() {
    let mut vault = Vault::ready(Vec::new(), labelled_entries());
    let card = Card::new(SLACK);
    let facts = card.new_account(SLACK_LABELLED);
    vault.dispatch(facts, client_for(facts));
    let panel = vault.panel();
    // No plain request to build again, nothing kept for a new key's
    // retry, no secret on the panel.
    assert!(panel.form.request(false).is_none());
    assert!(vault.state.create.is_none());
    assert!(!panel.has_secret());
    assert!(!panel.can_retry);
}

#[test]
fn a_late_completion_changes_nothing() {
    let mut vault = Vault::ready(vec![account(SLACK_LABELLED, SLACK)], entries());
    vault.open_earlier_row();
    let key = vault.state.row_key(SLACK_LABELLED).unwrap();
    let card = Card::new(SLACK);
    let (_, id) = vault.dispatch(card.again(&key), (None, None));
    let case = recorded("slack_replace_reuse");
    let watch = vault.watched(id, &case["reply"]["body"]);
    let now = vault.now;
    let cancel = vault.state.close(
        Close::Panel,
        Input {
            gate: &mut vault.gate,
            press: Press::Direct,
            now,
        },
    );
    assert!(matches!(
        cancel,
        Some(Effect::Write {
            kind: WriteKind::Cancel,
            ..
        })
    ));
    vault.event(&watch, &case["terminal"]["body"]);
    assert!(vault.state.panel().is_none());
    vault.earlier_row_untouched();
    assert!(vault.start_reply(id, &case["reply"]["body"]).is_empty());
}

#[test]
fn a_gate_refusal_sends_nothing_and_leaves_no_review() {
    let card = Card::new(SLACK);
    let facts = card.new_account(SLACK_ID);
    let mut vault = Vault::ready(Vec::new(), entries());
    let review = vault.review(facts).unwrap();
    let (client_id, client_secret) = client_for(facts);
    assert_eq!(
        vault.press_with(&review, facts, client_id, client_secret, Press::Refused),
        Err(ReviewRefusal::Gate(GateRefusal::NotAPress))
    );
    assert!(vault.state.panel().is_none());
    assert_eq!(vault.press(&review, facts), Err(ReviewRefusal::NoReview));

    vault.gate = Gate::just_activated(vault.now);
    let review = vault.review(facts).unwrap();
    assert_eq!(
        vault.press(&review, facts),
        Err(ReviewRefusal::Gate(GateRefusal::TooSoon))
    );
    assert!(vault.state.panel().is_none());
    assert!(vault.sent.is_empty());
}

#[test]
fn missing_or_blank_app_values_are_refused_before_the_gate() {
    // Each press moves its values, so each case makes its own.
    let cases: [(Option<&str>, Option<&str>, PersonalRefusal); 4] = [
        (None, Some(CLIENT_SECRET), PersonalRefusal::MissingClientId),
        (Some(CLIENT_ID), None, PersonalRefusal::MissingClientSecret),
        (
            Some(" "),
            Some(CLIENT_SECRET),
            PersonalRefusal::BlankClientId,
        ),
        (
            Some(CLIENT_ID),
            Some(""),
            PersonalRefusal::BlankClientSecret,
        ),
    ];
    let card = Card::new(SLACK);
    for (client_id, client_secret, refusal) in cases {
        for facts in [add(GOOGLE_ID), card.new_account(SLACK_ID)] {
            let mut vault = Vault::ready(Vec::new(), entries());
            let review = vault.review(facts).unwrap();
            assert_eq!(
                vault.press_with(
                    &review,
                    facts,
                    client_id.and_then(text),
                    client_secret.and_then(text),
                    Press::Direct
                ),
                Err(ReviewRefusal::Request(refusal))
            );
            assert!(vault.state.panel().is_none());
            assert!(vault.sent.is_empty());
        }
    }

    // Signing in again reuses the saved app: any value given is refused.
    let mut vault = Vault::ready(vec![account(SLACK_LABELLED, SLACK)], entries());
    let key = vault.state.row_key(SLACK_LABELLED).unwrap();
    for (client_id, client_secret) in [
        (text(CLIENT_ID), text(CLIENT_SECRET)),
        (None, text(CLIENT_SECRET)),
        (text(CLIENT_ID), None),
    ] {
        let review = vault.review(card.again(&key)).unwrap();
        assert_eq!(
            vault.press_with(
                &review,
                card.again(&key),
                client_id,
                client_secret,
                Press::Direct
            ),
            Err(ReviewRefusal::ClientOnReplace)
        );
        assert!(vault.state.panel().is_none());
    }
    assert!(vault.sent.is_empty());
}

#[test]
fn stale_late_replaced_and_disconnected_presses_send_nothing() {
    let card = Card::new(SLACK);
    let facts = card.new_account(SLACK_ID);

    // A review that a newer one replaced.
    let mut vault = Vault::ready(Vec::new(), entries());
    let stale = vault.review(facts).unwrap();
    vault.review(facts).unwrap();
    assert_eq!(vault.press(&stale, facts), Err(ReviewRefusal::NoReview));

    // A review already pressed, pressed again once its panel is gone.
    let mut vault = Vault::ready(Vec::new(), entries());
    let (review, _) = vault.dispatch(facts, client_for(facts));
    let now = vault.now;
    vault.state.close(
        Close::Panel,
        Input {
            gate: &mut vault.gate,
            press: Press::Direct,
            now,
        },
    );
    assert!(vault.state.panel().is_none());
    assert_eq!(vault.press(&review, facts), Err(ReviewRefusal::NoReview));
    assert_eq!(vault.sent.len(), 1);

    // The card was replaced by another with an equal need.
    let mut vault = Vault::ready(Vec::new(), entries());
    let review = vault.review(facts).unwrap();
    vault.state.invalidate_personal_opening(card.opening);
    let mut successor = Card::new(SLACK);
    successor.opening = card.opening + 1;
    assert_eq!(
        vault.press(&review, successor.new_account(SLACK_ID)),
        Err(ReviewRefusal::NoReview)
    );

    // The link went down after the review.
    let mut vault = Vault::ready(Vec::new(), entries());
    let review = vault.review(facts).unwrap();
    vault.state.route_lost();
    assert_eq!(vault.press(&review, facts), Err(ReviewRefusal::NoReview));
    assert!(vault.sent.is_empty());
    assert!(vault.state.panel().is_none());
}

#[test]
fn a_personal_card_sign_in_ends_on_the_card() {
    let card = Card::new(SLACK);
    let facts = card.new_account(SLACK_ID);
    let earlier = || Some(Cow::Borrowed("Earlier"));

    // Losing the link while it runs writes no list notice.
    let mut vault = Vault::ready(Vec::new(), entries());
    vault.state.list_notice = earlier();
    vault.dispatch(facts, client_for(facts));
    vault.state.route_lost();
    assert_eq!(vault.state.list_notice, earlier());
    assert!(vault.state.row_notice.is_empty());

    // Nor does a cancel the vault refused.
    let mut vault = Vault::ready(Vec::new(), entries());
    vault.state.list_notice = earlier();
    let (_, id) = vault.dispatch(facts, client_for(facts));
    vault.watched(id, &recorded("slack_new_id")["reply"]["body"]);
    let now = vault.now;
    let cancel = vault.state.close(
        Close::Panel,
        Input {
            gate: &mut vault.gate,
            press: Press::Direct,
            now,
        },
    );
    let cancel = write_id(&cancel.expect("a live session is cancelled"));
    let refused = json!({"result":{"error":{"code":"login_session_unknown","class":"permanent"}}});
    vault
        .state
        .cancel_reply(cancel, Ok(&serde_json::to_vec(&refused).unwrap()));
    assert_eq!(vault.state.list_notice, earlier());
    assert!(vault.state.row_notice.is_empty());
}

#[test]
fn a_personal_add_ends_in_the_list_as_an_added_account_does() {
    let mut vault = Vault::ready(Vec::new(), entries());
    vault.state.list_notice = Some("Earlier".into());
    vault.dispatch(add(GOOGLE_ID), client_for(add(GOOGLE_ID)));
    assert_eq!(
        vault.state.list_notice(),
        None,
        "starting clears the notice"
    );
    vault.state.route_lost();
    assert_eq!(
        vault.state.list_notice(),
        Some(&*words::refusal(
            RefusalCode::LoginSessionUnknown,
            "The vault",
            None
        ))
    );
}

#[test]
fn a_plain_card_sign_in_never_replaces_a_personal_one() {
    let card = Card::new(SLACK);
    let facts = card.new_account(SLACK_ID);
    let mut vault = Vault::ready(Vec::new(), entries());
    let (_, id) = vault.dispatch(facts, client_for(facts));
    let case = recorded("slack_missing_scope");
    let watch = vault.watched(id, &case["reply"]["body"]);
    vault.event(&watch, &case["terminal"]["body"]);
    assert!(matches!(vault.panel().phase(), PanelPhase::Failed { .. }));
    // The failed panel answers for the same need, and still doesn't give way.
    assert_eq!(vault.panel().connect(), Some(&card.need));
    let now = vault.now;
    let plain = vault.state.start_connect(
        &card.need,
        "Slack",
        ConnectMethod::SignIn,
        Input {
            gate: &mut vault.gate,
            press: Press::Direct,
            now,
        },
    );
    assert!(plain.is_none());
    assert_eq!(vault.panel().id(), id);
    assert_eq!(vault.panel().opening(), Some(card.opening));
}
