use alfonso_core::wire::{Link, connectors, consent};

use super::*;
use crate::shown::Shown as Cell;
use crate::source::settings_reads::{self, Driver, Request};

const CREDENTIAL: &str = "apikey:openai";
const NAME: &str = "OpenAI (API Key)";
const ROW: &str = "approval-spend-limit";
const DENY: &str = "option-2";

fn keys() -> Vec<connectors::Connector> {
    connectors::decode_list(include_bytes!(
        "../../../../../fixtures/connectors-v1/inventory.json"
    ))
    .unwrap()
}

fn connect(s: &mut App) {
    s.model.source = Source::Live;
    *s.data.link = Link::Connected {
        modules: 1,
        ready: 1,
    };
    *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    Cell::quiet(&mut s.settings_reads).calls = Some(Vec::new());
}

fn reads(rt: &Runtime<App>) -> usize {
    let driver: &Driver = Cell::peek(&rt.state.settings_reads);
    driver
        .calls
        .as_ref()
        .unwrap()
        .iter()
        .filter(|r| **r == Request::Connectors)
        .count()
}

fn card(credential: Option<&str>, media: bool) -> Value {
    let mut reply = if media {
        Case::OrdinaryLimitOnly.reply()
    } else {
        serde_json::from_slice(include_bytes!(
            "../../../../../fixtures/consent-requester-astrocyte-media-v1.2/alfonso-limit-desktop-get-reply.json"
        ))
        .unwrap()
    };
    let scope = &mut reply["result"]["scope"];
    if let Some(id) = credential {
        scope["credential_id"] = json!(id);
    }
    if media {
        let limit = &mut scope["media"]["limits"][0];
        limit["scope"] = json!("sign_in");
        if let Some(id) = credential {
            limit["id"] = json!(id);
        }
    } else {
        scope["limit"] = json!("sign_in");
    }
    reply
}

fn approval(credential: Option<&'static str>, media: bool, paired: bool) -> (Runtime<App>, Wire) {
    let mut rt = window_of((1280., 800.));
    let wire = Wire::default();
    let recorder = wire.clone();
    rt.update(move |s, _| {
        connect(s);
        s.panes.ask_dialog.approval_wire = Some(Box::new(move |request| {
            recorder.borrow_mut().push(request.clone());
            None
        }));
        let mut reply = card(credential, media);
        media_scenes::bind(s, &mut reply);
        let card = media_scenes::card(s, reply);
        s.data.approvals.cards.clear();
        let update = consent::Update::All(vec![card]);
        if paired {
            s.data.approvals.apply_there(
                crate::panes::analytics::budgets_scenes::WORKSHOP_DESK,
                update,
            );
        } else {
            s.data.approvals.apply(update);
        }
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
        s.show_view_keyed(crate::views::NEEDS_PLACE);
    });
    settle(&mut rt, 3);
    assert_eq!(reads(&rt), 0, "a card in the list does not need a name");
    open_in_dialog(&mut rt, "el_1");
    wait(&mut rt, "the approval dialog", |rt| {
        rect_of(rt, "approval-dialog").is_some()
    });
    (rt, wire)
}

#[test]
fn spending_sign_in_name_arrives_without_moving_a_held_answer() {
    let (mut rt, wire) = approval(Some(CREDENTIAL), false, false);
    wait(&mut rt, "the vault read", |rt| reads(rt) == 1);
    let empty = keyed(&rt, ROW);
    assert!(empty.label.is_none());
    assert!(drawn(&rt, NAME).is_none());
    number(&mut rt, "2");
    assert!(
        wire.borrow().is_empty(),
        "the first press only readies the answer"
    );
    let answer = keyed(&rt, DENY).rect;
    let [x, y, w, h] = answer;
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_down(x, y);
    settle(&mut rt, 2);
    rt.update(|s, _| settings_reads::take_connectors(&mut s.data, Ok(keys())));
    wait(&mut rt, "the sign-in name", |rt| drawn(rt, NAME).is_some());
    assert_eq!(keyed(&rt, ROW).rect[3], empty.rect[3]);
    assert_eq!(keyed(&rt, DENY).rect, answer);
    assert!(wire.borrow().is_empty(), "the answer goes only on release");
    rt.pointer_up(x, y);
    wait(&mut rt, "the answer", |_| !wire.borrow().is_empty());
    assert_eq!(wire.borrow().len(), 1);
    assert_eq!(sent(&wire)["params"]["choiceId"], "deny");
    settle(&mut rt, 10);
    assert_eq!(reads(&rt), 1);
}

#[test]
fn spending_sign_in_failed_read_does_not_repeat_or_block_the_answer() {
    let (mut rt, wire) = approval(Some(CREDENTIAL), false, false);
    wait(&mut rt, "the vault read", |rt| reads(rt) == 1);
    let height = keyed(&rt, ROW).rect[3];
    rt.update(|s, _| settings_reads::take_connectors(&mut s.data, Err(())));
    settle(&mut rt, 20);
    assert_eq!(reads(&rt), 1);
    assert_eq!(keyed(&rt, ROW).rect[3], height);
    assert!(drawn(&rt, NAME).is_none());
    number(&mut rt, "2");
    number(&mut rt, "2");
    assert_eq!(wire.borrow().len(), 1);
    assert_eq!(sent(&wire)["params"]["choiceId"], "deny");
}

#[test]
fn spending_sign_in_cards_without_a_local_credential_do_not_read_or_show_a_name() {
    for (credential, paired) in [(None, false), (Some(CREDENTIAL), true)] {
        for media in [false, true] {
            let (mut rt, _) = approval(credential, media, paired);
            settle(&mut rt, 10);
            assert_eq!(reads(&rt), 0, "paired: {paired}; media: {media}");
            assert!(rect_of(&rt, ROW).is_none());
            // Even the same id in the held local list can't name a paired key.
            rt.update(|s, _| settings_reads::take_connectors(&mut s.data, Ok(keys())));
            settle(&mut rt, 3);
            assert!(rect_of(&rt, ROW).is_none());
            assert!(
                in_card(&rt)
                    .iter()
                    .all(|e| { e.text.as_deref().is_none_or(|text| !text.contains(NAME)) })
            );
        }
    }
}

#[test]
fn spending_sign_in_media_uses_the_same_read_for_its_limit() {
    let (mut rt, _) = approval(Some(CREDENTIAL), true, false);
    wait(&mut rt, "the vault read", |rt| reads(rt) == 1);
    assert!(in_card(&rt).iter().any(|e| {
        e.text
            .as_deref()
            .is_some_and(|text| text.starts_with("Unknown sign-in:"))
    }));
    rt.update(|s, _| settings_reads::take_connectors(&mut s.data, Ok(keys())));
    wait(&mut rt, "the named limit", |rt| {
        in_card(rt)
            .iter()
            .any(|e| e.text.as_deref().is_some_and(|text| text.starts_with(NAME)))
    });
    settle(&mut rt, 10);
    assert_eq!(reads(&rt), 1);
}

#[test]
fn spending_sign_in_paused_chat_reads_once_and_names_the_sign_in_whose_limit_was_reached() {
    for (scope, id, expected) in [
        ("sign_in", Some(CREDENTIAL), 1),
        ("sign_in", None, 0),
        ("project", Some("example-project"), 0),
    ] {
        let mut rt = window_of((1280., 800.));
        rt.update(move |s, _| {
            use crate::chat::scenes;

            let agent = scenes::show(s).expect("the sample Fonso");
            let key = scenes::running_session(s, &agent);
            let mut page = scenes::reply(include_bytes!(
                "../../../../../fixtures/phone-reader-say-v3/04-newest-page-without-say.json"
            ));
            let run = scenes::reply(include_bytes!(
                "../../../../../fixtures/phone-reader-spend-limit-v1/02-last-run-paused-no-card.json"
            ));
            page["lastRun"] = run["lastRun"].clone();
            page["lastRun"]["spendLimit"]["scope"] = json!(scope);
            page["lastRun"]["spendLimit"]["id"] = json!(id);
            scenes::hold_page(s, &key, &page);
            s.project_recorded_chat();
            connect(s);
        });
        if expected != 0 {
            wait(&mut rt, "the paused chat's vault read", |rt| {
                reads(rt) == expected
            });
        }
        settle(&mut rt, 10);
        assert_eq!(reads(&rt), expected, "scope: {scope}, id: {id:?}");
        assert!(rect_of(&rt, "approval-dialog").is_none());
        let named = format!("the sign-in “{NAME}”");
        let says = |rt: &Runtime<App>| {
            (rt.elements().iter()).any(|e| e.text.as_deref().is_some_and(|t| t.contains(&named)))
        };
        assert!(!says(&rt), "the name isn't read yet");
        rt.update(|s, _| settings_reads::take_connectors(&mut s.data, Ok(keys())));
        if expected != 0 {
            wait(&mut rt, "the sign-in's name in the chat", |rt| says(rt));
        }
        settle(&mut rt, 3);
        assert_eq!(says(&rt), expected != 0, "scope: {scope}, id: {id:?}");
    }
}
