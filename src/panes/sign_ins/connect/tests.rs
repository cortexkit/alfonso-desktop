//! Window tests for install cards' Connect rows: their states drawn
//! from the samples, the vault asked while a card is open, and a row's
//! sign-in and key form going through the input gate.

use std::cell::RefCell;

use alfonso_core::connect::{self, Need};
use alfonso_core::gate::{Gate, Press};
use alfonso_core::sign_ins::state::{
    AddKey, Effect, Input, Owner, SessionWatch, WriteBody, WriteId, WriteKind,
};
use alfonso_core::sign_ins::words;
use alfonso_core::wire::login::Note;
use alfonso_core::wire::login::create::KeyText;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::samples::{self, Look, PROVIDERS, REFERENCE};
use crate::panes::sign_ins::route::{self, Arrival};
use crate::screen_tests::{click, rect_of, settle, top_of, window_of};
use crate::state::App;
use crate::ui::scale::{CONTROL_REGULAR, CONTROL_SMALL};

mod held;

#[derive(Default)]
struct Recording {
    writes: Vec<(WriteId, WriteKind, Value)>,
    session: Option<SessionWatch>,
}

thread_local! {
    static ROUTE: RefCell<Recording> = RefCell::new(Recording::default());
}

fn record(effect: Effect) {
    ROUTE.with_borrow_mut(|route| {
        if let Effect::WatchSession(watch) = &effect {
            route.session = Some(watch.clone());
        }
        if let Effect::Write { id, kind, body } = effect {
            let bytes = match body {
                WriteBody::Plain((_, _, body)) => body,
                WriteBody::Secret((_, _, body)) => body.as_ref().to_vec(),
                WriteBody::Key((_, _, body)) => body.as_ref().to_vec(),
            };
            route
                .writes
                .push((id, kind, serde_json::from_slice(&bytes).unwrap()));
        }
    });
}

fn need(provider: &str) -> Need {
    Need {
        provider: provider.into(),
        connect_ref: REFERENCE.into(),
        resource: None,
    }
}

/// The sample card open over the Asks place, its rows in `look`, with the
/// route standing in for the connection.
fn window(look: Look) -> Runtime<App> {
    let mut rt = window_of((1400., 1300.));
    ROUTE.with_borrow_mut(|route| *route = Recording::default());
    rt.update(move |s, _| {
        samples::rows(s, look);
        let mut card = samples::flow_card(&PROVIDERS, s.model.now + 26 * 60_000);
        card.created_at = s.model.now - 2 * 60_000;
        crate::panes::ask_dialog::connect_scenes::install(s, card);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.panes.sign_ins.run_effect = Some(|_, effect, _| record(effect));
    });
    settle(&mut rt, 3);
    rt
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    top_of(rt, words).is_some()
}

fn press(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    click(rt, rect);
    settle(rt, 3);
}

fn writes() -> Vec<(WriteId, WriteKind, Value)> {
    ROUTE.with_borrow(|route| route.writes.clone())
}

#[test]
fn nothing_connected_yet_shows_its_rows() {
    let rt = window(Look::Rest);
    assert!(rect_of(&rt, super::draw::SECTION).is_some());
    for words in [
        "App Store Connect",
        connect::NEEDS_KEY,
        connect::ADD_KEY,
        "Notion",
        connect::NEEDS_SIGN_IN,
        connect::SIGN_IN,
        "Linear",
        "Signed in as ada@example.com",
        connect::CONNECTED,
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    // A flow install's section leaves out the note that the person can
    // approve before connecting.
    assert!(!shows(&rt, connect::NOTE));
    // The rows' buttons are in the card's Tab order, and the foot names Tab.
    assert!(rect_of(&rt, "connect-hint").is_some());
    let section = rect_of(&rt, super::draw::SECTION).unwrap();
    let what_it_does = rect_of(&rt, "ask-author-2")
        .or_else(|| rect_of(&rt, "ask-author-3"))
        .unwrap();
    assert!(
        section[1] < what_it_does[1],
        "the rows stand before what it does"
    );
    // No request blocks and no paragraph about secrets: the card only
    // connects.
    assert!(!shows(&rt, "Request 1 of 3"));
    assert!(rect_of(&rt, "vault-item-0").is_none());
}

#[test]
fn signing_in_shows_its_rows() {
    let rt = window(Look::Signing);
    assert!(shows(&rt, connect::SIGNING));
    assert!(shows(&rt, connect::WAITING));
    assert!(
        shows(&rt, connect::NEEDS_KEY),
        "the other rows are as they were"
    );
    assert!(shows(&rt, "Signed in as ada@example.com"));
    assert!(rect_of(&rt, &super::button_key(&need("notion"))).is_none());
}

#[test]
fn all_connected_shows_connected_rows() {
    let rt = window(Look::Done);
    assert!(shows(&rt, "Key: testflight"));
    assert_eq!(
        rt.elements()
            .iter()
            .filter(|e| !e.exiting && e.text.as_deref() == Some(connect::CONNECTED))
            .count(),
        3
    );
    assert!(rect_of(&rt, "connect-hint").is_none(), "no button, no hint");
}

/// The panel needs the card reference to show progress on the right row.
/// The browser sign-in request itself must not contain `connect_ref`.
#[test]
fn browser_sign_in_keeps_the_cards_reference_local() {
    let mut rt = window(Look::Rest);
    press(&mut rt, &super::button_key(&need("notion")));
    let starts: Vec<_> = writes()
        .into_iter()
        .filter(|(_, kind, _)| *kind == WriteKind::Start)
        .collect();
    assert_eq!(starts.len(), 1);
    assert_eq!(
        starts[0].2,
        json!({"method": "login.start", "params": {"provider": "notion"}})
    );
    assert_eq!(
        rt.state.panes.sign_ins.vault.panel().unwrap().connect(),
        Some(&need("notion"))
    );
    let id = starts[0].0;
    rt.update(move |s, tx| {
        route::apply(
            s,
            Arrival::Write(
                id,
                WriteKind::Start,
                Ok(
                    serde_json::to_vec(&json!({"result": {"session": "s-1", "mode": "loopback",
                    "url": "https://notion.example/sign-in"}}))
                    .unwrap(),
                ),
            ),
            tx,
        );
    });
    settle(&mut rt, 3);
    assert!(shows(&rt, connect::WAITING));
    assert!(shows(&rt, alfonso_core::sign_ins::words::CALLBACK));
    assert!(shows(&rt, alfonso_core::sign_ins::words::COPY_LINK));
    assert!(shows(&rt, alfonso_core::sign_ins::words::OPEN_PAGE));
}

/// A sign-in the vault answers with a pasted code opens the Sign-ins & keys
/// place's own paste step under the row, whose code goes back on the same
/// session.
#[test]
fn a_paste_sign_in_opens_the_places_own_step_under_the_row() {
    let mut rt = window(Look::Rest);
    press(&mut rt, &super::button_key(&need("notion")));
    let id = writes()
        .into_iter()
        .find(|(_, kind, _)| *kind == WriteKind::Start)
        .unwrap()
        .0;
    rt.update(move |s, tx| {
        route::apply(
            s,
            Arrival::Write(
                id,
                WriteKind::Start,
                Ok(
                    serde_json::to_vec(&json!({"result": {"session": "s-1", "mode": "paste",
                    "url": "https://notion.example/sign-in"}}))
                    .unwrap(),
                ),
            ),
            tx,
        );
    });
    settle(&mut rt, 3);
    assert!(shows(&rt, connect::SIGNING));
    assert!(shows(&rt, alfonso_core::sign_ins::words::CALLBACK));
    assert!(shows(&rt, alfonso_core::sign_ins::words::CONTINUE));
}

/// A window a script drives starts nothing.
#[test]
fn a_look_only_window_starts_no_sign_in() {
    let mut rt = window(Look::Rest);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press(&mut rt, &super::button_key(&need("notion")));
    assert!(writes().is_empty());
}

/// While the card is open the vault is asked about its providers, and asked
/// again when the Sign-ins & keys watch reports a change; the rows appear
/// with the answer, all at once.
#[test]
fn the_vault_is_asked_while_the_card_is_open_and_again_on_a_change() {
    let mut rt = window_of((1400., 1300.));
    rt.update(|s, _| {
        let (vault, _) = crate::panes::sign_ins::scenes::inventory_and_watch(
            samples::inventory(Look::Rest),
            false,
            samples::providers(),
        );
        s.panes.sign_ins.vault = vault;
        s.panes.sign_ins.connect.sent = Some(Vec::new());
        let mut card = samples::flow_card(&PROVIDERS, s.model.now + 26 * 60_000);
        card.created_at = s.model.now - 2 * 60_000;
        crate::panes::ask_dialog::connect_scenes::install(s, card);
    });
    settle(&mut rt, 3);
    let asked = |rt: &Runtime<App>| {
        rt.state
            .panes
            .sign_ins
            .connect
            .sent
            .as_ref()
            .unwrap()
            .iter()
            .map(|read| {
                let (_, _, body) = &read.request;
                (read.id, serde_json::from_slice::<Value>(body).unwrap())
            })
            .collect::<Vec<_>>()
    };
    let first = asked(&rt);
    assert_eq!(first.len(), 1);
    assert_eq!(
        first[0].1,
        json!({"method": "connect.describe", "params": {"providers": ["appstoreconnect", "linear", "notion"]}})
    );
    assert!(rect_of(&rt, super::draw::SECTION).is_some());
    // Before the answer the flow install's section has nothing under its
    // caption, so it draws none.
    assert!(!shows(&rt, &connect::CAPTION.to_uppercase()));
    assert!(!shows(&rt, connect::NOTE));
    assert!(
        !shows(&rt, "App Store Connect"),
        "no rows before the answer"
    );
    let id = first[0].0;
    rt.update(move |s, tx| {
        route::apply(
            s,
            Arrival::Describe(id, Ok(samples::describe_body(Look::Rest))),
            tx,
        );
    });
    settle(&mut rt, 3);
    assert!(shows(&rt, "App Store Connect") && shows(&rt, "Notion") && shows(&rt, "Linear"));
    // The vault's list changed: the vault is asked again.
    rt.update(|s, _| {
        let state = &mut *s.panes.sign_ins;
        // As the watch's report does: the list reads again and the count
        // the rows follow goes up.
        let (vault, watch) = crate::panes::sign_ins::scenes::inventory_and_watch(
            samples::inventory(Look::Done),
            false,
            samples::providers(),
        );
        state.vault = vault;
        let _ = state.vault.inventory_notice(
            watch,
            br#"{"kind":"changed","epoch":"e","seq":2,"version":"1"}"#,
        );
    });
    settle(&mut rt, 3);
    assert_eq!(asked(&rt).len(), 2, "asked again after the change");
    // Closing the card lets go of the answer.
    rt.update(crate::dialog::close);
    settle(&mut rt, 3);
    assert!(rt.state.panes.sign_ins.connect.describe.idle());
}

/// Add key… opens the key form; Add key sends `key.create` with the card's
/// reference once the gate allows the press, and the values leave the form.
#[test]
fn a_key_form_sends_its_fields_with_the_cards_reference() {
    let mut rt = window(Look::Rest);
    let store = need("appstoreconnect");
    press(&mut rt, &super::button_key(&store));
    for words in [
        "Issuer ID",
        "Key ID",
        "Private key (.p8)",
        connect::CHOOSE_FILE,
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    let add = super::draw::add_key(&store);
    press(&mut rt, &add);
    assert!(writes().is_empty(), "Add key waits for every value");
    for (at, value) in [(0, "ISSUER"), (1, "KEY123")] {
        press(&mut rt, &super::draw::field_key(&store, at));
        rt.key(KeyEvent {
            key: Key::Text(value.into()),
            mods: Mods::default(),
        });
        settle(&mut rt, 2);
    }
    let dir = std::env::temp_dir().join(format!("connect-key-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let pem = dir.join("AuthKey.p8");
    std::fs::write(
        &pem,
        "-----BEGIN PRIVATE KEY-----\nKEY\n-----END PRIVATE KEY-----\n",
    )
    .unwrap();
    let big = dir.join("big.p8");
    std::fs::write(&big, vec![b'a'; 5000]).unwrap();
    let chosen = store.clone();
    rt.update(move |s, _| super::chosen(s, &chosen, 2, &big));
    settle(&mut rt, 2);
    assert!(shows(&rt, "This file is larger than 4 KB."));
    let chosen = store.clone();
    let path = pem.clone();
    rt.update(move |s, _| super::chosen(s, &chosen, 2, &path));
    settle(&mut rt, 2);
    assert!(shows(&rt, "AuthKey.p8"));
    assert!(!shows(&rt, "This file is larger than 4 KB."));
    press(&mut rt, &add);
    let creates: Vec<_> = writes()
        .into_iter()
        .filter(|(_, kind, _)| *kind == WriteKind::Create)
        .collect();
    assert_eq!(creates.len(), 1);
    assert_eq!(
        creates[0].2,
        json!({"method": "key.create", "params": {
            "provider": "appstoreconnect",
            "connect_ref": REFERENCE,
            "fields": {
                "issuer_id": "ISSUER",
                "key_id": "KEY123",
                "private_key": "-----BEGIN PRIVATE KEY-----\nKEY\n-----END PRIVATE KEY-----\n",
            },
        }})
    );
    // A refusal names the field, and the form stays for another try.
    let id = creates[0].0;
    let refused = json!({"result": {"error": {"class": "permanent", "code": "invalid_field", "field": "private_key"}}});
    rt.update(move |s, tx| {
        route::apply(
            s,
            Arrival::Write(
                id,
                WriteKind::Create,
                Ok(serde_json::to_vec(&refused).unwrap()),
            ),
            tx,
        );
    });
    settle(&mut rt, 3);
    assert!(shows(
        &rt,
        "The vault didn\u{2019}t accept the Private key (.p8). Check it and try again."
    ));
    // Cancel closes the form and gives the keyboard back to the row's button.
    press(
        &mut rt,
        &format!("connect-appstoreconnect-{REFERENCE}-cancel"),
    );
    assert!(!shows(&rt, "Issuer ID"));
    assert!(rect_of(&rt, &super::button_key(&store)).is_some());
    std::fs::remove_dir_all(&dir).ok();
}

/// The row's Add key… is a compact command, and Return on it presses it as
/// Space does. In its form, Choose file… stays compact beside its field.
/// Cancel and Add key end the form at the form height, and Add key stays
/// dimmed until every value is in.
#[test]
fn a_key_forms_commands_take_the_shared_face_at_their_heights() {
    let mut rt = window(Look::Rest);
    let p = *rt.state.palette;
    let store = need("appstoreconnect");
    let element = |rt: &Runtime<App>, key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("{key} is drawn"))
    };
    let row = super::button_key(&store);
    let shown = element(&rt, &row);
    assert_eq!(shown.rect[3], CONTROL_SMALL, "the row's Add key…");
    assert_eq!(shown.border_color, Some(p.action_rule));
    let focus = row.clone();
    rt.update(move |_, tx| tx.focus(focus.clone(), true));
    settle(&mut rt, 2);
    assert_eq!(focused(&rt), Some(row));
    key(&mut rt, Key::Enter);
    assert!(shows(&rt, "Issuer ID"), "Return pressed Add key…");
    let choose = element(&rt, &super::draw::field_key(&store, 2));
    assert_eq!(
        choose.label.as_deref(),
        Some("Private key (.p8): Choose file…"),
        "a screen reader hears which field the file is for"
    );
    assert_eq!(choose.rect[3], CONTROL_SMALL, "Choose file…");
    assert_eq!(choose.border_color, Some(p.action_rule));
    let cancel = element(&rt, &format!("connect-appstoreconnect-{REFERENCE}-cancel"));
    assert_eq!(cancel.rect[3], CONTROL_REGULAR, "Cancel");
    let add = element(&rt, &super::draw::add_key(&store));
    assert_eq!(add.label.as_deref(), Some(connect::ADD));
    assert_eq!(add.rect[3], CONTROL_REGULAR, "Add key");
    assert!(add.disabled, "Add key waits for every value");
    assert_eq!(add.fill, p.rule_2, "a waiting Add key is dimmed");
    assert!(writes().is_empty());
}

fn connect_media() -> Value {
    serde_json::from_slice(include_bytes!(
        "../../../../fixtures/connect-media-v1/connect-media.json"
    ))
    .unwrap()
}

/// A card needing OpenAI and App Store Connect under `reference`, open over
/// the Asks place, with the vault's `login.providers` reply `catalog`.
fn media_window(reference: &str, catalog: &Value) -> Runtime<App> {
    let mut rt = window_of((1400., 1300.));
    ROUTE.with_borrow_mut(|route| *route = Recording::default());
    let (reference, catalog) = (reference.to_owned(), catalog.clone());
    rt.update(move |s, _| {
        samples::media_rows(s, &reference, catalog.clone());
        let mut card = samples::flow_card_under(
            &samples::MEDIA_PROVIDERS,
            &reference,
            s.model.now + 26 * 60_000,
        );
        card.created_at = s.model.now - 2 * 60_000;
        crate::panes::ask_dialog::connect_scenes::install(s, card);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.panes.sign_ins.run_effect = Some(|_, effect, _| record(effect));
    });
    settle(&mut rt, 3);
    rt
}

/// The recorded catalog at "ask", with App Store Connect's token-key row
/// marked as asking about voice and media, as no vault marks it today.
fn catalog_asking_for_token_keys() -> Value {
    let mut catalog = samples::safety_catalog("ask");
    catalog["result"]["providers"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["id"] == "tokenkey:appstoreconnect")
        .unwrap()["media_choice"] = json!(true);
    catalog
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
    settle(rt, 3);
}

fn type_text(rt: &mut Runtime<App>, text: &str) {
    rt.key(KeyEvent {
        key: Key::Text(text.into()),
        mods: Mods::default(),
    });
    settle(rt, 2);
}

fn sent(kind: WriteKind) -> Vec<(WriteId, Value)> {
    writes()
        .into_iter()
        .filter(|(_, written, _)| *written == kind)
        .map(|(id, _, body)| (id, body))
        .collect()
}

/// Where the vault asks whether a new key also serves voice and media, Add
/// key… on a single key's row asks it first, in the Sign-ins & keys list's
/// words, and sends nothing. The answer goes with the card's reference as
/// recorded, whether given with the mouse (the switch, then Continue) or
/// with the keyboard (Return on the switch); the vault's own key step
/// follows. When the answer was no, the vault reports that it left the key
/// out of voice and media (`media_dropped`); the card adds no line for it,
/// since the person chose it.
#[test]
fn a_single_keys_row_asks_about_voice_and_media_before_the_vaults_step() {
    let samples = connect_media();
    let dropped = words::done_notes(&[Note::MediaDropped], "OpenAI (API Key)");
    assert_eq!(dropped.len(), 1);
    for (case, by_keys) in [("media_true", false), ("media_false", true)] {
        let session = &samples["key_session"][case];
        let start = &session["login.start"];
        let reference = start["params"]["connect_ref"].as_str().unwrap();
        let openai = Need {
            provider: "openai".into(),
            connect_ref: reference.into(),
            resource: None,
        };
        let switch = super::draw::media_key(&openai);
        let mut rt = media_window(reference, &samples::safety_catalog("ask"));
        assert!(!shows(&rt, words::MEDIA_SWITCH), "{case}");
        press(&mut rt, &super::button_key(&openai));
        assert!(writes().is_empty(), "{case}: the question comes first");
        assert!(shows(&rt, words::MEDIA_SWITCH), "{case}");
        assert!(shows(&rt, words::MEDIA_NOTE), "{case}");
        assert!(shows(&rt, words::CONTINUE), "{case}");
        assert_eq!(focused(&rt).as_deref(), Some(switch.as_str()), "{case}");
        assert!(
            rect_of(&rt, &super::button_key(&openai)).is_none(),
            "{case}: the step's buttons stand in for the row's"
        );
        if by_keys {
            // Return on the switch turns it on and off again, as Space
            // does, and continues only on Continue.
            key(&mut rt, Key::Enter);
            key(&mut rt, Key::Enter);
            assert!(sent(WriteKind::Start).is_empty(), "{case}");
            let to = super::draw::continue_key(&openai);
            for _ in 0..4 {
                if focused(&rt).as_deref() != Some(to.as_str()) {
                    key(&mut rt, Key::Tab);
                }
            }
            assert_eq!(focused(&rt).as_deref(), Some(to.as_str()), "{case}");
            key(&mut rt, Key::Enter);
        } else {
            press(&mut rt, &switch);
            press(&mut rt, &super::draw::continue_key(&openai));
        }
        let starts = sent(WriteKind::Start);
        assert_eq!(starts.len(), 1, "{case}");
        assert_eq!(
            starts[0].1,
            json!({"method": "login.start", "params": start["params"]}),
            "{case}"
        );
        assert!(rect_of(&rt, &switch).is_none(), "{case}: the step gave way");

        // The vault answers with its own key step, under the row.
        let id = starts[0].0;
        let reply = serde_json::to_vec(&start["reply"]["body"]).unwrap();
        rt.update(move |s, tx| {
            route::apply(s, Arrival::Write(id, WriteKind::Start, Ok(reply)), tx);
        });
        settle(&mut rt, 3);
        let secret = super::super::session::SECRET;
        press(&mut rt, secret);
        let complete = &session["login.complete"];
        type_text(&mut rt, complete["params"]["key"].as_str().unwrap());
        press(&mut rt, super::super::session::SUBMIT);
        let completes = sent(WriteKind::Complete);
        assert_eq!(
            completes.iter().map(|(_, body)| body).collect::<Vec<_>>(),
            [&json!({"method": "login.complete", "params": complete["params"]})],
            "{case}"
        );

        // The watch's recorded events end the sign-in on the card.
        let watch =
            ROUTE.with_borrow(|route| route.session.clone().expect("the session is watched"));
        for reply in session["login.watch"]["replies"].as_array().unwrap() {
            let watch = watch.clone();
            let arrival = if reply["frame"] == "StreamData" {
                Arrival::Session(watch, Ok(serde_json::to_vec(&reply["body"]).unwrap()))
            } else {
                Arrival::SessionEnded(watch)
            };
            rt.update(move |s, tx| {
                route::apply(s, arrival, tx);
            });
            settle(&mut rt, 2);
        }
        assert!(rect_of(&rt, secret).is_none(), "{case}");
        assert!(rt.state.panes.sign_ins.vault.panel().is_none(), "{case}");
        for line in &dropped {
            assert!(!shows(&rt, line), "{case}: {line}");
        }
    }
}

/// Esc anywhere in the step, or its Cancel, closes it with nothing sent and
/// gives the row's button the keyboard again; the card stays open.
#[test]
fn the_voice_and_media_step_closes_on_esc_or_cancel_with_nothing_sent() {
    let mut rt = media_window(REFERENCE, &samples::safety_catalog("ask"));
    let openai = need("openai");
    let button = super::button_key(&openai);
    press(&mut rt, &button);
    assert!(shows(&rt, words::MEDIA_SWITCH));
    key(&mut rt, Key::Escape);
    assert!(!shows(&rt, words::MEDIA_SWITCH));
    assert_eq!(focused(&rt).as_deref(), Some(button.as_str()));
    assert!(
        rect_of(&rt, super::draw::SECTION).is_some(),
        "the card stays"
    );
    press(&mut rt, &button);
    // Space turns the switch; it doesn't continue.
    type_text(&mut rt, " ");
    assert!(shows(&rt, words::MEDIA_SWITCH));
    press(&mut rt, &format!("connect-openai-{REFERENCE}-cancel"));
    assert!(!shows(&rt, words::MEDIA_SWITCH));
    assert_eq!(focused(&rt).as_deref(), Some(button.as_str()));
    assert!(writes().is_empty());
}

#[test]
fn a_press_for_the_other_method_or_an_old_card_starts_neither_method() {
    let mut rt = media_window(REFERENCE, &samples::safety_catalog("automatic"));
    rt.update(|s, tx| {
        let openai = need("openai");
        super::pressed(s, &openai, &connect::End::SignIn, tx);
        let mut old = openai;
        old.connect_ref = "previous-card".into();
        super::pressed(
            s,
            &old,
            &connect::End::AddKey {
                fields: vec![],
                media: false,
            },
            tx,
        );
    });
    assert!(sent(WriteKind::Start).is_empty());
    assert!(rt.state.panes.sign_ins.vault.panel().is_none());
    press(&mut rt, &super::button_key(&need("openai")));
    assert_eq!(sent(WriteKind::Start).len(), 1);
}

/// While the vault decides by itself, Add key… on a single key's row asks
/// nothing and starts the vault's step at once, as before.
#[test]
fn a_single_keys_row_asks_nothing_while_the_vault_decides() {
    let mut rt = media_window(REFERENCE, &samples::safety_catalog("automatic"));
    press(&mut rt, &super::button_key(&need("openai")));
    assert!(!shows(&rt, words::MEDIA_SWITCH));
    let starts = sent(WriteKind::Start);
    assert_eq!(
        starts.iter().map(|(_, body)| body).collect::<Vec<_>>(),
        [
            &json!({"method": "login.start", "params": {"provider": "openai", "id":"apikey:openai", "replace":false, "connect_ref": REFERENCE}})
        ]
    );
}

/// Fills App Store Connect's open key form with the recorded `fields`, the
/// private key from a file, and presses Add key with the switch at `on`
/// when the form shows one.
fn send_store_key(rt: &mut Runtime<App>, store: &Need, fields: &Value, on: bool) {
    for (at, name) in ["issuer_id", "key_id"].iter().enumerate() {
        press(rt, &super::draw::field_key(store, at));
        type_text(rt, fields[name].as_str().unwrap());
    }
    let dir = std::env::temp_dir().join(format!(
        "connect-media-{}-{}",
        std::process::id(),
        store.connect_ref.replace(':', "-")
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let pem = dir.join("AuthKey.p8");
    std::fs::write(&pem, fields["private_key"].as_str().unwrap()).unwrap();
    let chosen = store.clone();
    rt.update(move |s, _| super::chosen(s, &chosen, 2, &pem));
    settle(rt, 2);
    std::fs::remove_dir_all(&dir).ok();
    if on {
        press(rt, &super::draw::media_key(store));
    }
    press(rt, &super::draw::add_key(store));
}

/// App Store Connect's key row never asks about voice and media, so its key
/// form shows no switch and sends no answer. A token-key row that asked
/// would have the switch in its form, and the form sends its position with
/// the card's reference, as recorded for a no.
#[test]
fn a_key_form_asks_about_voice_and_media_only_where_its_key_row_does() {
    let samples = connect_media();
    let sample = &samples["key.create"]["media_false"];
    let params = &sample["params"];
    let reference = params["connect_ref"].as_str().unwrap();
    let store = Need {
        provider: "appstoreconnect".into(),
        connect_ref: reference.into(),
        resource: None,
    };
    let switch = super::draw::media_key(&store);

    let mut rt = media_window(reference, &samples::safety_catalog("ask"));
    press(&mut rt, &super::button_key(&store));
    assert!(shows(&rt, "Issuer ID"));
    assert!(rect_of(&rt, &switch).is_none());
    assert!(!shows(&rt, words::MEDIA_SWITCH));
    send_store_key(&mut rt, &store, &params["fields"], false);
    let mut unasked = params.clone();
    unasked.as_object_mut().unwrap().remove("media");
    assert_eq!(
        sent(WriteKind::Create)
            .iter()
            .map(|(_, body)| body)
            .collect::<Vec<_>>(),
        [&json!({"method": "key.create", "params": unasked})]
    );

    for on in [false, true] {
        let mut rt = media_window(reference, &catalog_asking_for_token_keys());
        press(&mut rt, &super::button_key(&store));
        assert!(rect_of(&rt, &switch).is_some(), "{on}");
        assert!(shows(&rt, words::MEDIA_SWITCH), "{on}");
        assert!(shows(&rt, words::MEDIA_NOTE), "{on}");
        send_store_key(&mut rt, &store, &params["fields"], on);
        let mut expected = params.clone();
        expected["media"] = json!(on);
        let creates = sent(WriteKind::Create);
        assert_eq!(
            creates.iter().map(|(_, body)| body).collect::<Vec<_>>(),
            [&json!({"method": "key.create", "params": expected})],
            "{on}"
        );
        // The recorded answer keeps the key: the form closes on the card.
        let id = creates[0].0;
        let reply = serde_json::to_vec(&sample["reply"]["body"]).unwrap();
        rt.update(move |s, tx| {
            route::apply(s, Arrival::Write(id, WriteKind::Create, Ok(reply)), tx);
        });
        settle(&mut rt, 3);
        assert!(!shows(&rt, "Issuer ID"), "{on}");
    }
}

/// A card's Try again sends only the write its own form made. While the
/// vault holds another form's lost write (here the Add dialog's, for the
/// same service), Try again on the card's form, or on a card under another
/// reference, sends nothing, and closing another row's form lets nothing
/// go. Each press is the press the button's handler makes, called as a key
/// press calls it, so it passes the gate: the last one sends the card's own
/// lost write again, unchanged.
#[test]
fn a_cards_try_again_sends_only_its_own_lost_write() {
    let mut rt = window(Look::Rest);
    let store = need("appstoreconnect");
    press(&mut rt, &super::button_key(&store));
    assert!(shows(&rt, "Issuer ID"));
    let added = Owner::Added(7);
    rt.update(|s, tx| {
        let now = crate::gate::now(s);
        let mut gate = Gate::settled(now);
        let vault = &mut s.panes.sign_ins.vault;
        let entry = vault
            .providers()
            .unwrap()
            .iter()
            .find(|entry| entry.id == "tokenkey:appstoreconnect")
            .unwrap()
            .clone();
        let opened = AddKey {
            entry: &entry,
            form: 7,
            generation: vault.generation(),
            name: "",
            this_computer_only: false,
        };
        let effect = vault
            .create_key(
                &opened,
                false,
                || vec![("issuer_id".into(), KeyText::new("ISSUER".into()))],
                Input {
                    gate: &mut gate,
                    press: Press::Direct,
                    now,
                },
            )
            .expect("the dialog's write goes");
        record(effect);
        let id = writes().pop().unwrap().0;
        route::apply(
            s,
            Arrival::Write(
                id,
                WriteKind::Create,
                Err(CallError::OutcomeUnknown("lost reply".into())),
            ),
            tx,
        );
    });
    settle(&mut rt, 2);
    let held = |rt: &Runtime<App>| {
        rt.state
            .panes
            .sign_ins
            .vault
            .creation_of(added)
            .is_some_and(|creation| creation.lost())
    };
    assert!(held(&rt));
    let elsewhere = Need {
        provider: "appstoreconnect".into(),
        connect_ref: "install-card:02".into(),
        resource: None,
    };
    for other in [&store, &elsewhere] {
        let pressed = other.clone();
        rt.update(move |s, tx| super::retry_key(s, &pressed, tx));
        assert_eq!(sent(WriteKind::Create).len(), 1, "{other:?}");
        assert!(held(&rt), "{other:?}");
    }
    let notion = need("notion");
    rt.update(move |s, tx| super::close_form(s, &notion, tx));
    assert!(held(&rt), "closing another row's form let the write go");

    // The dialog lets its write go; the card's own write, lost, goes again
    // on the card's Try again. Time passes between presses on the same
    // button, so none is read as the second click of a double click.
    rt.update(move |s, _| s.panes.sign_ins.vault.drop_creation_of(added));
    let pause = |rt: &mut Runtime<App>| {
        rt.update(|s, _| s.gate_clock += 1.);
        rt.frame(1.);
    };
    pause(&mut rt);
    send_store_key(
        &mut rt,
        &store,
        &json!({"issuer_id": "ISSUER", "key_id": "KEY123", "private_key": "MADEUP\n"}),
        false,
    );
    let creates = sent(WriteKind::Create);
    assert_eq!(creates.len(), 2);
    let (id, first) = creates[1].clone();
    rt.update(move |s, tx| {
        route::apply(
            s,
            Arrival::Write(
                id,
                WriteKind::Create,
                Err(CallError::OutcomeUnknown("lost reply".into())),
            ),
            tx,
        );
    });
    settle(&mut rt, 2);
    rt.update(move |s, tx| super::retry_key(s, &elsewhere, tx));
    assert_eq!(
        sent(WriteKind::Create).len(),
        2,
        "another reference's Try again"
    );
    pause(&mut rt);
    let own = store.clone();
    rt.update(move |s, tx| super::retry_key(s, &own, tx));
    let creates = sent(WriteKind::Create);
    assert_eq!(creates.len(), 3);
    assert_eq!(creates[2].1, first, "the card's own write went again");
}

/// A generic MCP server row on an install card in Approvals takes the title
/// in the card's heading (never "MCP server" or "mcp").
#[test]
fn an_mcp_row_on_an_approval_card_names_what_its_heading_names() {
    let mut rt = window_of((1400., 1300.));
    rt.update(|s, _| {
        samples::rows(s, Look::Rest);
        let mut card = samples::flow_card(&["mcp"], s.model.now + 26 * 60_000);
        card.created_at = s.model.now - 2 * 60_000;
        card.title = "Airtable bases".into();
        card.prompt = "Connect Airtable to your flows?".into();
        crate::panes::ask_dialog::connect_scenes::install(s, card);
        let needs = super::window_needs(s, s.windows.first_id());
        assert_eq!(needs.len(), 1);
        assert_eq!(needs[0].provider, "mcp");
        let body = serde_json::to_vec(&serde_json::json!({
            "result": {"providers": {"mcp": {"display_name": "MCP server", "mode": "browser"}}}
        }))
        .unwrap();
        samples::described_as(s, &needs, &body);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 3);

    let window = rt.state.windows.first_id();
    let need = super::window_needs(&rt.state, window)[0].clone();
    let row = super::row_of(&rt.state, window, &need).expect("a row for the server need");
    let heading = crate::panes::ask_dialog::approval_view::heading_prompt(
        &rt.state,
        match &*rt.state.windows.get(window).dialog {
            Some(crate::dialog::Dialog::Ask(opened)) => opened,
            _ => panic!("approval dialog open"),
        },
    )
    .expect("heading words");
    assert_eq!(row.name, heading, "row takes the page's heading title");
    assert_eq!(row.name, "Connect Airtable to your flows?");
    assert_ne!(row.name, "MCP server");
    assert_ne!(row.name.to_lowercase(), "mcp");
    assert_eq!(row.initial, "C");
    assert_eq!(row.line.as_deref(), Some(connect::CANT_CONNECT));
    assert_eq!(row.end, alfonso_core::connect::End::Nothing);
    assert!(rt.state.windows.get(window).dialog.is_some());
    // The same words stand in the drawn heading and in the row's spoken label.
    assert!(rt.elements().iter().any(|e| {
        !e.exiting
            && e.key.as_deref() == Some("approval-prompt")
            && e.text.as_deref() == Some(row.name.as_str())
    }));
    assert!(rt.elements().iter().any(|e| {
        !e.exiting
            && e.role == "group"
            && e.label
                .as_deref()
                .is_some_and(|label| label.starts_with(&row.name))
    }));
}

fn disabled(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is drawn"))
        .disabled
}

fn lines(rt: &Runtime<App>) -> usize {
    rt.elements()
        .iter()
        .filter(|e| !e.exiting && e.text.as_deref() == Some(words::ANOTHER_OPEN))
        .count()
}

/// While a sign-in begun elsewhere is open, a row, its key form and its
/// voice-and-media step say so, and their buttons wait. Once it failed they
/// start their own.
#[test]
fn a_row_its_form_and_its_step_wait_for_another_sign_in() {
    use crate::panes::sign_ins::scenes::goes_on;

    let mut rt = window(Look::Rest);
    let notion = super::button_key(&need("notion"));
    assert_eq!(lines(&rt), 0);
    let mut watch = None;
    rt.update(|s, _| watch = Some(goes_on::another(s)));
    settle(&mut rt, 3);
    assert_eq!(lines(&rt), 2, "one for each row with a button");
    assert!(disabled(&rt, &notion));
    press(&mut rt, &notion);
    rt.update(|s, _| samples::open_key_form(s));
    settle(&mut rt, 3);
    assert_eq!(lines(&rt), 2, "the form says it in its row's place");
    assert!(rect_of(&rt, &super::draw::waits_key(&need(PROVIDERS[0]))).is_some());
    press(&mut rt, &super::draw::add_key(&need(PROVIDERS[0])));
    assert!(writes().is_empty());

    let watch = watch.unwrap();
    rt.update(move |s, _| goes_on::expires(s, &watch));
    settle(&mut rt, 3);
    assert_eq!(lines(&rt), 0);
    press(&mut rt, &notion);
    assert_eq!(sent(WriteKind::Start).len(), 1);

    let openai = need("openai");
    let mut rt = media_window(REFERENCE, &samples::safety_catalog("ask"));
    press(&mut rt, &super::button_key(&openai));
    rt.update(|s, _| {
        goes_on::another(s);
    });
    settle(&mut rt, 3);
    let go_on = super::draw::continue_key(&openai);
    assert!(rect_of(&rt, &super::draw::waits_key(&openai)).is_some());
    assert!(disabled(&rt, &go_on));
    press(&mut rt, &go_on);
    assert!(writes().is_empty());
}

/// A row's sign-in in the browser goes on when its card closes, and stands in
/// Sign-ins & keys. One whose page wasn't opened yet goes with the card, and
/// so does one that failed in sight.
#[test]
fn a_rows_sign_in_in_the_browser_outlasts_its_card() {
    use crate::panes::sign_ins::{TITLE, scenes::goes_on, session};

    for (opened, fails) in [(true, false), (false, false), (true, true)] {
        let mut rt = window(Look::Rest);
        rt.update(|s, _| route::open_for_test(s));
        press(&mut rt, &super::button_key(&need("notion")));
        let id = sent(WriteKind::Start)[0].0;
        rt.update(move |s, tx| {
            let body = json!({"result": {"session": "s-1", "mode": "loopback",
                "url": "https://notion.example/sign-in"}});
            let body = Ok(serde_json::to_vec(&body).unwrap());
            route::apply(s, Arrival::Write(id, WriteKind::Start, body), tx);
        });
        settle(&mut rt, 3);
        if opened {
            press(&mut rt, session::PAGE);
        }
        if fails {
            let watch = ROUTE.with_borrow(|route| route.session.clone().unwrap());
            rt.update(move |s, _| goes_on::expires(s, &watch));
            settle(&mut rt, 3);
        }
        key(&mut rt, Key::Escape);
        assert!(rt.state.windows.first().dialog.is_none(), "the card closed");
        settle(&mut rt, 3);
        let on = opened && !fails;
        let what = format!("opened: {opened}, fails: {fails}");
        assert_eq!(route::is_open(&rt.state), on, "{what}");
        assert_eq!(
            rt.state.panes.sign_ins.vault.panel().is_some(),
            on,
            "{what}"
        );
        assert!(sent(WriteKind::Cancel).is_empty(), "{what}");
        if on {
            rt.update(|s, tx| s.press_view(crate::views::place_key(TITLE), tx));
            settle(&mut rt, 3);
            assert!(shows(&rt, words::OPEN_PAGE) && shows(&rt, words::CANCEL));
        }
    }
}
