use serde_json::{Value, json};

use super::super::{self as consent, AnswerDelivery, AnswerRequest, Answered, Card, Item};
use super::Operation;
use crate::wire::conn::{
    CancelWrite, Conn, PairedError, PairedFuture, PairedLink, PairedStream, fake,
};
use crate::wire::{ChangeOrder, Op};
use std::{sync::Arc, time::Duration};

fn cards() -> Value {
    serde_json::from_str(fixture!("folder-choice-v1/cards.json")).unwrap()
}

fn answers() -> Value {
    serde_json::from_str(fixture!("folder-choice-v1/answers.json")).unwrap()
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn get(reply: &Value) -> Card {
    consent::card_from_bytes(&bytes(reply)).unwrap()
}

fn chooser_matches(card: &Card, raw: &Value, filing: &Value) {
    let (operation, chooser) = card.folder_choices().expect("the recorded folder chooser");
    assert_eq!(operation, Operation::Write);
    assert_eq!(raw["operation"], "write");
    let offered = raw["options"].as_array().unwrap();
    let scoped = offered
        .iter()
        .filter(|option| option.get("folder").is_some());
    // The wire lists the narrowest folder first; the path runs from its root.
    let choices: Vec<_> = scoped.clone().rev().collect();
    assert_eq!(chooser.choices.len(), choices.len());
    assert_eq!(
        chooser.choices.len(),
        filing["scopes"].as_array().unwrap().len()
    );
    for (choice, recorded) in chooser.choices.iter().zip(choices) {
        assert_eq!(choice.id, recorded["id"]);
        assert_eq!(choice.folder, recorded["folder"]);
        assert!(card.folder_option(&choice.id).is_some());
    }
    for (option, pattern) in scoped.zip(filing["scopes"].as_array().unwrap()) {
        let pattern = pattern.as_str().unwrap();
        assert_eq!(
            option["folder"],
            pattern
                .strip_suffix("/**")
                .or_else(|| pattern.strip_suffix(r"\**"))
                .unwrap()
        );
    }
    let selected = &chooser.choices[chooser.suggested];
    assert_eq!(selected.id, "allow_scope");
    assert_eq!(raw["pattern"], filing["pattern"]);
    let pattern = raw["pattern"].as_str().unwrap();
    assert_eq!(
        Some(selected.folder.as_str()),
        pattern
            .strip_suffix("/**")
            .or_else(|| pattern.strip_suffix(r"\**"))
    );
    assert_eq!(
        card.options
            .iter()
            .map(|o| o.id.as_str())
            .collect::<Vec<_>>(),
        ["allow_once", "allow_scope", "deny"]
    );
}

fn ordinary_answers_match(card: &Card, raw: &Value) {
    assert!(card.folder_choices().is_none());
    let recorded = raw["options"].as_array().unwrap();
    assert_eq!(card.options.len(), recorded.len());
    for (option, offered) in card.options.iter().zip(recorded) {
        assert_eq!(option.id, offered["id"]);
        assert_eq!(option.label, offered["label"]);
        assert_eq!(option.effect, offered["effect"]);
        assert!(AnswerRequest::new(card, &option.id, Vec::new()).is_ok());
    }
}

#[test]
fn recorded_folder_cards_read_the_same_from_list_get_and_watch() {
    let cards = cards();
    let filing = &cards["six-folders"]["request"]["params"];
    for app in ["desktop", "paired_app", "phone"] {
        for feature in ["with", "without"] {
            let served = &cards[format!("{app}-{feature}")];
            let reply = &served["get"]["reply"];
            let single = get(reply);
            assert_eq!(
                single.id,
                served["get"]["request"]["params"]["elicitationId"]
            );
            let (listed, next, unreadable) =
                consent::page(&bytes(&served["list"]["reply"])).unwrap();
            assert!(next.is_none() && unreadable.is_empty(), "{app}-{feature}");
            assert_eq!(listed, std::slice::from_ref(&single));
            let [reread, changed] = served["watch"]["items"].as_array().unwrap().as_slice() else {
                panic!("a reread followed by a card: {app}-{feature}");
            };
            assert_eq!(consent::item(&bytes(reread)).unwrap(), Item::Reread);
            let Item::Changed { card, cursor, .. } = consent::item(&bytes(changed)).unwrap() else {
                panic!("a changed card: {app}-{feature}");
            };
            assert_eq!(cursor, changed["cursor"]);
            assert_eq!(*card, single);

            let revision = served["list"]["reply"]["result"]["revision"]
                .as_str()
                .unwrap();
            assert_eq!(revision.contains(":folder-choice"), feature == "with");
            if feature == "with" {
                chooser_matches(&single, &reply["result"], filing);
                let (_, chooser) = single.folder_choices().unwrap();
                assert_eq!(chooser.pieces[0].name, "~");
                assert_eq!(chooser.pieces[0].folder, "/Users/alice");
                assert_eq!(
                    chooser.choices[chooser.suggested].button(chooser.operation),
                    "Always allow changes in ~/Work/orchard"
                );
            } else {
                ordinary_answers_match(&single, &reply["result"]);
            }
        }
    }
}

#[test]
fn recorded_folder_cards_keep_the_rtl_name_and_windows_roots() {
    let cards = cards();
    for (story, root, display) in [
        ("rtl-folder", "~", Some("~/Work/מסמכים/notes")),
        ("windows-drive", "C:\\", None),
        ("windows-share", "\\\\server\\share\\", None),
    ] {
        let story = &cards[story];
        let reply = &story["get"]["reply"];
        let card = get(reply);
        assert_eq!(card.id, story["file"]["reply"]["result"]["elicitation_id"]);
        chooser_matches(&card, &reply["result"], &story["file"]["request"]["params"]);
        let (operation, chooser) = card.folder_choices().unwrap();
        let visible = display.unwrap_or_else(|| {
            reply["result"]["options"]
                .as_array()
                .unwrap()
                .iter()
                .find(|option| option["id"] == "allow_scope")
                .unwrap()["folder"]
                .as_str()
                .unwrap()
        });
        assert_eq!(chooser.pieces[0].name, root);
        assert_eq!(
            chooser.choices[chooser.suggested].button(operation),
            format!("Always allow changes in {visible}")
        );
    }
}

#[test]
fn recorded_folder_answers_match_the_requests_and_settled_cards() {
    let cards = cards();
    let pending = get(&cards["desktop-with"]["get"]["reply"]);
    let (_, chooser) = pending.folder_choices().unwrap();
    let answers = answers();
    for (story, selected) in [
        ("narrower", chooser.choices.last().unwrap()),
        ("suggested", &chooser.choices[chooser.suggested]),
        ("wider", &chooser.choices[0]),
    ] {
        let recording = &answers[story];
        let answer = AnswerRequest::new(&pending, &selected.id, Vec::new()).unwrap();
        let sent: Value = serde_json::from_slice(answer.body()).unwrap();
        let mut expected = recording["answer"]["request"].clone();
        let id = expected["params"]["elicitationId"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_eq!(recording["file"]["reply"]["result"]["elicitation_id"], id);
        // The pending list recording was filed separately, so only its
        // elicitationId differs. There is no clock member in these requests.
        // Desktop also keeps declaring option-group so the service sends
        // dangerous options separately from the other answers.
        assert_ne!(id, pending.id);
        expected["params"]["elicitationId"] = json!(pending.id);
        expected["params"]["clientFeatures"]
            .as_array_mut()
            .unwrap()
            .insert(0, json!("option-group"));
        assert_eq!(sent, expected, "{story}");
        assert_eq!(answer.route_parts().2, answer.body());

        let (disposition, answered) =
            consent::answered(&bytes(&recording["answer"]["reply"])).unwrap();
        assert_eq!(disposition, Answered::Taken);
        assert_eq!(answered.unwrap(), get(&recording["app"]["reply"]));
        let raw = &recording["app"]["reply"]["result"];
        assert_eq!(raw["options"][0]["folder"], selected.folder);
        for app in ["app", "old_app"] {
            let reply = &recording[app]["reply"];
            let card = get(reply);
            assert_eq!(card.id, id);
            assert_eq!(card.state, "answered");
            assert!(card.folder_choices().is_none());
            assert_eq!(reply["result"]["answeredChoiceId"], selected.id);
            let label = card.folder_answer_label().or_else(|| {
                card.options
                    .iter()
                    .find(|row| row.id == selected.id)
                    .map(|row| row.label.as_str())
            });
            assert_eq!(label, raw["options"][0]["label"].as_str());
            if story == "narrower" {
                assert!(card.facts.iter().any(|(label, value)| label == "Covers" && value == "~/Work/orchard/plans/2027/may/week-two-inventory-archive and everything in it"));
            }
        }

        // The snake-case replies and notice go to the asking module, not to
        // Desktop. They spell out the same pattern as the selected folder.
        let granted = format!("{}/**", selected.folder);
        for route in ["get", "await", "withdraw"] {
            let outcome = &recording[route]["reply"]["result"];
            assert_eq!(outcome["outcome"], "allow_scope");
            assert_eq!(outcome["granted_pattern"], granted);
            assert_eq!(outcome["elicitation_id"], id);
        }
        let notice = &recording["notice"];
        assert_eq!(notice["purpose"], "settled");
        assert_eq!(notice["elicitation_id"], id);
        assert_eq!(notice["fields"]["outcome"], "allow_scope");
        assert_eq!(notice["fields"]["granted_pattern"], granted);
    }
}

#[test]
fn recorded_folder_answer_refusals_keep_the_card_open() {
    let answers = answers();
    for story in ["not-offered", "missing-feature"] {
        let case = &answers[story];
        let reply = bytes(&case["reply"]);
        assert_eq!(
            case["reply"]["result"]["code"],
            "elicitation_choice_not_offered"
        );
        assert!(matches!(
            consent::classified_answer(&reply),
            AnswerDelivery::NotTaken(reason) if reason == "The answer was not taken."
        ));
        let (answer, card) = consent::answered(&reply).unwrap();
        assert_eq!(answer, Answered::Closed("The answer was not taken.".into()));
        let card = card.unwrap();
        assert_eq!(card.state, "pending");
        assert_eq!(card.id, case["request"]["params"]["elicitationId"]);
        let refused = case["request"]["params"]["choiceId"].as_str().unwrap();
        assert!(AnswerRequest::new(&card, refused, Vec::new()).is_err());
        if story == "missing-feature" {
            ordinary_answers_match(&card, &case["reply"]["result"]["elicitation"]);
        } else {
            assert!(card.folder_choices().is_some());
        }
    }
}

#[tokio::test]
async fn folder_choice_is_declared_on_the_paired_approval_link() {
    let cards = cards();
    let served = &cards["paired_app-with"];
    let answers = answers();
    let answer = &answers["narrower"]["answer"];
    let (_, fake) =
        fake::answers([&served["list"]["reply"], &answer["reply"]].map(|reply| Ok(bytes(reply))));
    let conn = Conn::Paired {
        fingerprint: "paired-a".into(),
        name: None,
        link: Arc::new(PairedRecorder(fake.clone())),
    };
    let id = served["get"]["request"]["params"]["elicitationId"]
        .as_str()
        .unwrap();
    let (listed, _) = consent::recheck_answer(&conn, id, consent::Features::default())
        .await
        .unwrap();
    assert!(listed.expect("the listed card").folder_choices().is_some());
    let params = consent::watch_params(None, consent::Features::default().for_route(true));
    conn.watch(Op::ConsentWatch, &params, Default::default())
        .await
        .unwrap();
    let pending = &answers["not-offered"]["reply"]["result"]["elicitation"];
    let picked = AnswerRequest::new(&get(pending), "allow_scope_1", Vec::new()).unwrap();
    let write = crate::wire::conn::Write::new(conn, Default::default());
    assert!(matches!(
        consent::send_answer_classified(
            &write,
            &picked,
            consent::Features::default().for_route(true)
        )
        .await,
        AnswerDelivery::Settled(Answered::Taken)
    ));

    use fake::Sent;
    let sent = fake.sent.lock().unwrap();
    let [
        Sent::Call {
            body: list_body, ..
        },
        Sent::Watch { method, params, .. },
        Sent::Call {
            body: answer_body, ..
        },
    ] = sent.as_slice()
    else {
        panic!("expected one list, watch and answer on the paired link");
    };
    let decode = |body: &[u8]| serde_json::from_slice::<Value>(body).unwrap();
    assert_eq!(*method, served["watch"]["request"]["method"]);
    for params in [&decode(list_body)["params"], &decode(params)] {
        let features = params["clientFeatures"].as_array().unwrap();
        assert_eq!(features.iter().filter(|f| *f == "folder-choice").count(), 1);
    }
    assert_eq!(decode(answer_body), decode(picked.body()));
    assert_eq!(
        decode(answer_body)["params"]["clientFeatures"],
        json!(["option-group", "folder-choice"])
    );
}

struct PairedRecorder(Arc<fake::Fake>);

impl PairedLink for PairedRecorder {
    fn call(
        &self,
        module: &'static str,
        body: Vec<u8>,
        wait: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        self.0.call(module, body, wait)
    }

    fn watch(
        &self,
        module: &'static str,
        method: &'static str,
        params: Vec<u8>,
        wait: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        self.0.watch(module, method, params, wait)
    }

    fn change<'a>(
        &'a self,
        module: &'static str,
        _: ChangeOrder,
        body: Vec<u8>,
        payload: Option<Vec<u8>>,
        wait: Duration,
        _: &'a CancelWrite,
    ) -> PairedFuture<'a, Result<Vec<u8>, PairedError>> {
        assert!(payload.is_none(), "a file answer sends only its choice id");
        self.0.call(module, body, wait)
    }
}

#[test]
fn folder_choice_leaves_an_ordinary_answer_for_a_service_without_it() {
    let cards = cards();
    let served = &cards["desktop-without"];
    let card = get(&served["get"]["reply"]);
    let ordinary = AnswerRequest::new(&card, "allow_scope", Vec::new()).unwrap();
    let mut sent: Value = serde_json::from_slice(ordinary.body()).unwrap();
    assert_eq!(
        sent["params"]
            .as_object_mut()
            .unwrap()
            .remove("clientFeatures"),
        Some(json!(["option-group"]))
    );
    assert_eq!(
        sent,
        json!({"method":"consent.answer", "params":{"choiceId":"allow_scope", "elicitationId":card.id}})
    );
}

#[test]
fn recorded_folder_filing_refusals_do_not_serve_cards() {
    let refusals: Value = serde_json::from_str(fixture!("folder-choice-v1/refusals.json")).unwrap();
    let refusals = refusals.as_object().unwrap();
    assert_eq!(refusals.len(), 26);
    for (story, case) in refusals {
        assert_eq!(case["request"]["method"], "consent.request", "{story}");
        let reply = &case["reply"];
        assert_eq!(reply["error"]["code"], "invalid_params", "{story}");
        let invalid: Value =
            serde_json::from_str(reply["error"]["message"].as_str().unwrap()).unwrap();
        assert!(
            invalid["field"]
                .as_str()
                .is_some_and(|field| !field.is_empty()),
            "{story}"
        );
        assert!(consent::card_from_bytes(&bytes(reply)).is_err(), "{story}");
    }
}
