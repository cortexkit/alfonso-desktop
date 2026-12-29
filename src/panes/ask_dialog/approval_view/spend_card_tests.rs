use alfonso_core::live::tests_approval;
use alfonso_core::panes::ask_dialog::approval::sheet::{Foot, Question};
use alfonso_core::wire::consent::{self, AnswerRequest, Approvals, Card, Item, Spending, Update};
use serde_json::{Value, json};

use super::{App, Opened, rows};

const ID: &str = "el_1";
const PAIRED: &str = "example-paired-computer";
const CASES: [(&str, &[u8], &str, &str); 3] = [
    (
        "remaining",
        include_bytes!("../../../../fixtures/spend-card-run-v1-preview/remaining.json"),
        "allow_run",
        "Allow up to $5.00 extra",
    ),
    (
        "over",
        include_bytes!("../../../../fixtures/spend-card-run-v1-preview/over.json"),
        "allow_run",
        "Allow up to $1.00 extra",
    ),
    (
        "once",
        include_bytes!("../../../../fixtures/spend-card-run-v1-preview/once.json"),
        "allow_once",
        "Allow once",
    ),
];

fn filing(bytes: &[u8]) -> Value {
    let mut request: Value = serde_json::from_slice(bytes).unwrap();
    assert_eq!(request["method"], "consent.request");
    request["params"].take()
}

// The producer recorded filings, not replies. Supply Approvals' own fields
// and spell the filed presence and fallback fields as a served card does.
fn served(filed: &Value) -> Value {
    json!({
        "elicitationId": ID,
        "state": "pending",
        "createdAtMs": 10000,
        "expiresAtMs": 10000 + filed["expires_in_ms"].as_u64().unwrap(),
        "requesterLabel": "reserved:astrocyte",
        "requesterName": "Spending Tracker",
        "subject": {"label": "reserved:astrocyte"},
        "kind": filed["kind"],
        "target": filed["target"],
        "scope": filed["scope"],
        "title": filed["title"],
        "prompt": filed["prompt"],
        "options": filed["options"],
        "facts": filed["facts"],
        "default": filed["default"],
        "noAnswer": filed["no_answer"],
        "requirePresence": filed["require_presence"],
    })
}

fn get(record: &Value) -> Card {
    consent::card_from_bytes(&serde_json::to_vec(&json!({"result": record})).unwrap()).unwrap()
}

fn assert_card(card: &Card, filed: &Value, id: &str, label: &str, context: &str) {
    assert_eq!(card.id, ID, "{context}");
    assert_eq!(card.title, filed["title"], "{context}");
    assert_eq!(card.prompt, filed["prompt"], "{context}");
    assert_eq!(card.default.as_deref(), Some("deny"), "{context}");
    assert_eq!(card.require_presence, Some(true), "{context}");
    let scope = card.spend_scope.as_ref().expect(context);
    assert_eq!(scope.kind, Spending::Limit("overall".into()), "{context}");
    assert_eq!(scope.agent_id.as_deref(), Some("sage"), "{context}");

    let [grant, deny] = card.options.as_slice() else {
        panic!("{context}: expected exactly one grant and one decline");
    };
    for (choice, id, label, effect, presence) in [
        (grant, id, label, "grant", true),
        (deny, "deny", "Don't allow", "decline", false),
    ] {
        assert_eq!(choice.id, id, "{context}");
        assert_eq!(choice.label, label, "{context}");
        assert_eq!(choice.effect, effect, "{context}");
        assert_eq!(choice.detail, None, "{context}: no added scope wording");
        assert_eq!(card.runs_check(choice), presence, "{context}");
    }
}

#[test]
fn synthetic_spend_cards_keep_filed_terms_on_ordinary_and_paired_reads() {
    for (name, bytes, id, label) in CASES {
        let filed = filing(bytes);
        let record = served(&filed);
        assert_card(&get(&record), &filed, id, label, &format!("{name} get"));

        // The two routes share decoders, but store the records against
        // different computers. Start fresh for each copy of the same id.
        for computer in [None, Some(PAIRED)] {
            let mut held = Approvals::default();
            let apply = |held: &mut Approvals, update| match computer {
                Some(computer) => held.apply_there(computer, update),
                None => held.apply(update),
            };
            let list = json!({"result": {"records": [&record]}});
            let (cards, more, unreadable) =
                consent::page(&serde_json::to_vec(&list).unwrap()).unwrap();
            let context = format!("{name} {computer:?} list");
            assert!(more.is_none() && unreadable.is_empty(), "{context}");
            assert_eq!(cards.len(), 1, "{context}");
            apply(&mut held, Update::All(cards));
            assert_eq!(held.computer_of(ID), computer, "{context}");
            assert_card(&held.cards[ID], &filed, id, label, &context);

            let change = json!({
                "type": "changed", "card": &record,
                "cursor": {"instance": "0123456789abcdef0123456789abcdef", "version": 1}
            });
            let context = format!("{name} {computer:?} watch");
            let Item::Changed { card, .. } =
                consent::item(&serde_json::to_vec(&change).unwrap()).unwrap()
            else {
                panic!("{context}: expected a changed card");
            };
            let mut held = Approvals::default();
            apply(&mut held, Update::Changed(card));
            assert_eq!(held.computer_of(ID), computer, "{context}");
            assert_card(&held.cards[ID], &filed, id, label, &context);
        }
    }
}

fn assert_question(question: &Question<'_>, filed: &Value, name: &str) {
    let prompt = filed["prompt"].as_str().unwrap();
    if let Some(body) = question.body {
        assert_eq!(question.prompt, filed["title"], "{name}");
        assert_eq!(body, prompt, "{name}");
    } else {
        assert_eq!(question.prompt, prompt, "{name}");
    }
}

fn control_terms<'a>(foot: &'a Foot<'_>, card: &Card, name: &str) -> Vec<(String, &'a str)> {
    assert!(foot.danger.is_none() && foot.durations.is_empty(), "{name}");
    foot.ordinary
        .iter()
        .map(|row| {
            let id = row.option.id.as_deref().expect(name);
            assert_eq!(id, card.options[row.index].id, "{name}: control index");
            assert_eq!(row.option.detail, None, "{name}: no added scope wording");
            assert!(row.lasting.is_none(), "{name}: no added scope controls");
            assert_eq!(row.check.is_some(), id != "deny", "{name}: {id}");

            // Build the ordinary answer in memory without pressing or sending.
            let answer = AnswerRequest::new(card, id, Vec::new()).expect(name);
            let request: Value = serde_json::from_slice(answer.body()).unwrap();
            assert_eq!(
                request["params"],
                json!({"elicitationId": ID, "choiceId": id, "clientFeatures": ["option-group"]}),
                "{name}: only the filed choice, with no added scope"
            );
            (id.to_owned(), row.label.as_ref())
        })
        .collect()
}

#[test]
fn synthetic_spend_cards_keep_filed_terms_in_ordinary_controls() {
    let app = App::with_config(Default::default(), None, true);
    let window = app.last_used_window();
    for (name, bytes, id, label) in CASES {
        let filed = filing(bytes);
        let card = get(&served(&filed));
        let ask = tests_approval(&card);
        assert_eq!(ask.label.as_deref(), filed["title"].as_str(), "{name}");
        assert_eq!(ask.q, filed["prompt"], "{name}");
        assert_eq!(ask.default.as_deref(), Some("Don't allow"), "{name}");
        assert!(ask.scope.is_none(), "{name}: no added single-step scope");

        let opened = Opened::new(ID, ask.clone(), None, None);
        *opened.approval_card.borrow_mut() = Some(card.clone());
        let mut sheet =
            rows::sheet_for(&app, window, &opened, &ask, Some(&card), false, None, None);
        rows::settle(&app, window, &opened, &ask, false, &mut sheet.foot);

        assert_question(&sheet.question, &filed, name);
        assert_eq!(
            control_terms(&sheet.foot, &card, name),
            [(id.to_owned(), label), ("deny".into(), "Don't allow")],
            "{name} ordinary control labels and choice ids"
        );
    }
}

#[test]
fn synthetic_spend_cards_keep_filed_labels_in_ready_paired_controls() {
    use alfonso_core::panes::approval_key::{self, CardStage};

    let mut actual = Vec::new();
    let mut expected = Vec::new();
    for (name, bytes, id, label) in CASES {
        let mut app = App::with_config(Default::default(), None, true);
        let window = app.last_used_window();
        let filed = filing(bytes);
        let card = get(&served(&filed));
        app.data
            .approvals
            .apply_there(PAIRED, Update::All(vec![card.clone()]));
        let ask = tests_approval(&card);
        assert_eq!(ask.label.as_deref(), filed["title"].as_str(), "{name}");
        assert_eq!(ask.q, filed["prompt"], "{name}");
        assert_eq!(ask.default.as_deref(), Some("Don't allow"), "{name}");
        assert!(ask.scope.is_none(), "{name}: no added single-step scope");

        let opened = Opened::new(ID, ask.clone(), None, None);
        *opened.approval_card.borrow_mut() = Some(card.clone());
        // Stand in for a setup that has already finished, without making
        // a pairing, a key, or a request for the person's check.
        let keys = &app.data.approval_keys;
        let view = keys.view(PAIRED);
        let stage = CardStage::Ready;
        let face = approval_key::card(
            &view.facts(PAIRED, "This computer", keys.system),
            stage,
            true,
        );
        *opened.paired_target.borrow_mut() =
            Some(super::Target::new(&app, PAIRED.into(), stage, face));

        let mut sheet = rows::sheet_for(
            &app,
            window,
            &opened,
            &ask,
            Some(&card),
            false,
            None,
            Some(PAIRED),
        );
        rows::settle(&app, window, &opened, &ask, false, &mut sheet.foot);

        assert_question(&sheet.question, &filed, name);
        actual.push((
            name,
            control_terms(&sheet.foot, &card, name)
                .into_iter()
                .map(|(id, label)| (id, label.to_owned()))
                .collect::<Vec<_>>(),
        ));
        expected.push((
            name,
            vec![
                (id.to_owned(), label.to_owned()),
                ("deny".into(), "Don't allow".into()),
            ],
        ));
    }
    assert_eq!(
        actual, expected,
        "ready paired control labels and choice ids"
    );
}
