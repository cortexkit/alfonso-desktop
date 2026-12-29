use std::cell::RefCell;

use alfonso_core::gate::Gate;
use alfonso_core::sign_ins::gateway as rules;
use alfonso_core::sign_ins::state::{Effect, Read, ReadKind, WriteBody, WriteId, WriteKind};
use alfonso_core::sign_ins::uses::Section;
use rune::{ClipboardContent, ElementInfo, Key, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::{App, TITLE, click, focused, key, pane_key, rect_of, row_key, wait, window_of};
use crate::panes::sign_ins::{
    add, create,
    route::{self, Arrival},
    scenes,
};
use crate::screen_tests::settle;
use crate::screen_tests::window_draws::{in_window, two_windows};
use crate::views::place_key;

#[derive(Default)]
struct Recording {
    reads: Vec<Read>,
    writes: Vec<(WriteId, WriteKind, Value)>,
}

thread_local! {
    static ROUTE: RefCell<Recording> = RefCell::new(Recording::default());
}

fn record(effect: Effect) {
    ROUTE.with_borrow_mut(|route| match effect {
        Effect::Read(read) => route.reads.push(read),
        Effect::Write { id, kind, body } => {
            let body = match body {
                WriteBody::Plain((_, _, body)) => serde_json::from_slice(&body).unwrap(),
                WriteBody::Secret((_, _, body)) => serde_json::from_slice(body.as_ref()).unwrap(),
                WriteBody::Key((_, _, body)) => serde_json::from_slice(body.as_ref()).unwrap(),
            };
            route.writes.push((id, kind, body));
        }
        Effect::WatchInventory(_) | Effect::WatchSession(_) => {}
        Effect::AtHome { .. } | Effect::OpenPage(_) | Effect::CopyText(_) => {
            panic!("a window effect went to the route")
        }
    });
}

fn writes() -> Vec<(WriteId, WriteKind, Value)> {
    ROUTE.with_borrow(|route| route.writes.clone())
}

fn samples() -> Value {
    serde_json::from_slice(include_bytes!(
        "../../../../fixtures/desktop-vault-actions-v1/desktop-key-create.json"
    ))
    .unwrap()
}

fn sample(operation: &str, path: &[&str]) -> Vec<u8> {
    let samples = samples();
    let mut at = &samples[operation];
    for step in path {
        at = &at[*step];
    }
    serde_json::to_vec(&at["body"]).unwrap()
}

fn catalog() -> Value {
    let sample: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/vault-access-approval-vectors-v1.1/login-providers.gateway.json"
    ))
    .unwrap();
    sample["body"].clone()
}

/// The place in a settled window, its vault holding `rows` and offering the
/// recorded catalog with its gateway choices, its writes recorded instead
/// of sent.
fn window_with(rows: Vec<Value>) -> Runtime<App> {
    let mut rt = window_of((1250., 1200.));
    rt.use_clipboard(&rune::clipboard::memory());
    ROUTE.with_borrow_mut(|route| *route = Recording::default());
    rt.update(move |s, _| {
        s.show_view_keyed(TITLE);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        let (vault, _) = scenes::inventory_with_catalog(rows, catalog());
        s.panes.sign_ins.vault = vault;
        s.panes.sign_ins.run_effect = Some(|_, effect, _| record(effect));
    });
    wait(&mut rt, "the inventory took focus", |rt| {
        focused(rt) == Some(pane_key(1))
    });
    rt
}

fn window() -> Runtime<App> {
    window_with(Vec::new())
}

fn press(rt: &mut Runtime<App>, control: &str) {
    wait(rt, control, |rt| rect_of(rt, control).is_some());
    let rect = rect_of(rt, control).unwrap();
    click(rt, rect);
}

/// Lets a double click's time pass, on the window's clock and the gate's,
/// so the next click on a button it was just clicked is a press of its own.
fn settle_clicks(rt: &mut Runtime<App>) {
    rt.update(|s, _| s.gate_clock += 1.);
    rt.frame(1.);
}

fn type_at(rt: &mut Runtime<App>, field: &str, words: &str) {
    press(rt, field);
    rt.paste_content(ClipboardContent::new(words));
    rt.frame(0.);
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn element(rt: &Runtime<App>, key: &str) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn reply(rt: &mut Runtime<App>, id: WriteId, body: Result<Vec<u8>, CallError>) {
    rt.update(move |s, tx| {
        route::apply(s, Arrival::Write(id, WriteKind::Create, body), tx);
    });
    rt.frame(0.);
}

fn open_list(rt: &mut Runtime<App>) {
    press(rt, "sign-ins-add");
    wait(rt, "the list of what can be added opened", |rt| {
        rect_of(rt, "sign-ins-add-gateway-pick").is_some()
    });
}

fn open_gateway(rt: &mut Runtime<App>) {
    open_list(rt);
    press(rt, "sign-ins-add-gateway-pick");
    press(rt, "sign-ins-start-add");
    wait(rt, "the gateway's form opened", |rt| {
        rect_of(rt, create::ADDRESS).is_some()
    });
}

/// Picks OpenAI, the eleventh of the vault's vendors, in the Models list:
/// the list opens on its choice, the keyboard moves down it, and Return
/// takes it.
fn pick_openai(rt: &mut Runtime<App>) {
    press(rt, create::MODELS);
    let first = format!("{}-0", create::MODELS);
    wait(rt, "the Models list opened", |rt| {
        focused(rt).as_deref() == Some(first.as_str())
    });
    for _ in 0..10 {
        key(rt, Key::Down);
    }
    let openai = format!("{}-10", create::MODELS);
    wait(rt, "OpenAI has the keyboard", |rt| {
        focused(rt).as_deref() == Some(openai.as_str())
    });
    key(rt, Key::Enter);
    wait(rt, "the Models list closed", |rt| {
        rect_of(rt, &openai).is_none()
    });
}

/// Fills the gateway's form as the sampled gateway row reads back: LiteLLM,
/// its address, OpenAI's models, the name acme, a key and one fixed header.
fn fill_gateway(rt: &mut Runtime<App>, address: &str) {
    type_at(rt, create::ADDRESS, address);
    pick_openai(rt);
    type_at(rt, create::NAME, "acme");
    type_at(rt, create::KEY, "sk-test-key");
    if rect_of(rt, &create::header_key(0)).is_none() {
        press(rt, create::ADD_HEADER);
    }
    type_at(rt, &create::header_key(0), "x-acme-tenant: tenant-1");
}

fn the_sampled_gateway() -> Value {
    // The settings of connectors-v1/gateway.metadata.json's gateway row,
    // whose id gateway.create's success sample answers with.
    json!({"method":"gateway.create", "params":{
        "vendor":"openai", "name":"acme", "base_url":"https://gateway.example.com/v1",
        "auth":{"header":"authorization","scheme":"bearer"},
        "headers":{"x-acme-tenant":"tenant-1"}, "key":"sk-test-key"
    }})
}

fn danger(rt: &Runtime<App>) -> rune::Color {
    rt.state.palette.danger
}

fn marked(rt: &Runtime<App>, field: &str) -> bool {
    element(rt, &create::frame_key(field)).and_then(|e| e.border_color) == Some(danger(rt))
}

/// The two forms stand apart, under the catalog's entries, and are picked
/// only on purpose: a search that finds no provider keeps them but picks
/// neither, so Return opens nothing until a key or a press picks one.
#[test]
fn the_forms_stand_under_the_catalog_and_a_search_that_finds_nothing_picks_neither() {
    let mut rt = window();
    open_list(&mut rt);
    let gateway = rect_of(&rt, "sign-ins-add-gateway-pick").unwrap();
    let plain = rect_of(&rt, "sign-ins-add-plain-pick").unwrap();
    let first = rect_of(&rt, "sign-ins-provider-apikey:302ai-pick").unwrap();
    assert!(first[1] < gateway[1] && gateway[1] < plain[1]);
    let chosen = element(&rt, "sign-ins-add-gateway-pick").unwrap();
    assert_eq!(
        chosen.label.as_deref(),
        Some("Your own gateway or endpoint, Address and key")
    );
    assert!(
        rt.state
            .panes
            .sign_ins
            .add
            .as_ref()
            .is_some_and(|picker| picker.entry.is_none()),
        "nothing is picked when the list opens"
    );

    type_at(&mut rt, add::SEARCH, "acme");
    wait(&mut rt, "the search found no provider", |rt| {
        shows(rt, "No providers match “acme”.")
    });
    assert!(rect_of(&rt, "sign-ins-provider-apikey:302ai-pick").is_none());
    assert!(rect_of(&rt, "sign-ins-add-gateway-pick").is_some());
    assert!(rect_of(&rt, "sign-ins-add-plain-pick").is_some());

    // Return opens nothing while nothing is picked.
    key(&mut rt, Key::Enter);
    assert!(
        rect_of(&rt, create::KIND).is_none(),
        "a form opened by itself"
    );
    // Down picks the gateway's form, and Return opens it.
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Enter);
    wait(&mut rt, "the gateway's form opened", |rt| {
        focused(rt).as_deref() == Some(create::KIND)
    });
    assert!(shows(&rt, rules::TITLE));
    assert!(writes().is_empty(), "opening a form sends nothing");
}

#[test]
fn one_press_on_add_the_gateway_sends_the_sampled_request_once() {
    let mut rt = window();
    open_gateway(&mut rt);
    fill_gateway(&mut rt, "https://gateway.example.com/v1");
    press(&mut rt, create::ADD);
    let sent = writes();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1, WriteKind::Create);
    assert_eq!(sent[0].2, the_sampled_gateway());
    // The key and the header left their fields with the request.
    assert!(matches!(
        &rt.state.panes.sign_ins.create,
        Some(create::Form::Gateway(form)) if form.key.text.is_empty() && form.headers[0].text.is_empty()
    ));
    // Nothing is sent again while it is on its way, by a press or by Return.
    wait(&mut rt, "the button says it is adding", |rt| {
        shows(rt, rules::SENDING)
    });
    press(&mut rt, create::ADD);
    press(&mut rt, create::ADDRESS);
    key(&mut rt, Key::Enter);
    assert!(
        rect_of(&rt, create::ADD).is_some(),
        "Return closed the form"
    );
    assert_eq!(writes().len(), 1);

    reply(
        &mut rt,
        sent[0].0,
        Ok(sample("gateway.create", &["success"])),
    );
    wait(&mut rt, "the form closed", |rt| {
        rect_of(rt, create::ADDRESS).is_none()
    });
    assert!(
        ROUTE.with_borrow(|route| route.reads.iter().any(|read| read.kind == ReadKind::List)),
        "the list is read again"
    );
    assert_eq!(writes().len(), 1);
}

/// A click on a question's notification puts the question over the form, and
/// everything typed is there again once it closes, the key too.
#[test]
fn a_question_over_the_gateways_form_leaves_all_its_fields() {
    let mut rt = window();
    open_gateway(&mut rt);
    fill_gateway(&mut rt, "https://gateway.example.com/v1");
    let at = focused(&rt).expect("the form has the keyboard");
    let asks = rt.state.model.asks.iter();
    let mut asks = asks.filter(|ask| ask.hire.is_none());
    let question = asks.next().expect("the sample has a question").id.clone();
    crate::screen_tests::click_notification(&mut rt, &question);
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(crate::dialog::Dialog::Ask(opened)) if opened.id == question
    ));
    key(&mut rt, Key::Escape);
    settle(&mut rt, 3);
    assert_eq!(focused(&rt), Some(at));
    assert!(matches!(
        &rt.state.panes.sign_ins.create,
        Some(create::Form::Gateway(form)) if form.key.text == "sk-test-key"
            && form.name.text == "acme"
            && form.address.text == "https://gateway.example.com/v1"
            && form.headers[0].text == "x-acme-tenant: tenant-1"
    ));
    settle_clicks(&mut rt);
    press(&mut rt, create::ADD);
    let sent = writes();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].2, the_sampled_gateway());
}

/// The vendors Model Catalog was asked about, in the order asked.
fn asked_vendors() -> Vec<String> {
    ROUTE.with_borrow(|route| {
        let reads = route.reads.iter();
        reads
            .filter_map(|read| match &read.kind {
                ReadKind::GatewayModels(vendor) => Some(vendor.clone()),
                _ => None,
            })
            .collect()
    })
}

/// Model Catalog refuses the last read about `vendor` with `no_coverage`: no
/// model of it can be used through a gateway.
fn refuse_models(rt: &mut Runtime<App>, vendor: &str) {
    let read = ROUTE.with_borrow(|route| {
        let mut reads = route.reads.iter().rev();
        reads
            .find(|read| read.kind == ReadKind::GatewayModels(vendor.into()))
            .expect("the vendor was asked about")
            .clone()
    });
    let refusal = CallError::Module(subc_protocol::ErrorBody::new("no_coverage", "no plane"));
    rt.update(move |s, tx| {
        route::apply(s, Arrival::Read(read, Err(refusal)), tx);
    });
    settle(rt, 2);
}

/// The words of the hint under the Models choice, while it shows.
fn hint(rt: &Runtime<App>) -> Option<String> {
    element(rt, create::NO_MODELS)?.text
}

/// Whether the person can see the form's last line, which says that the
/// vendor's models can be picked. It keeps its room while they can't.
fn says_models_can_be_picked(rt: &Runtime<App>) -> bool {
    rt.elements()
        .iter()
        .find(|e| {
            e.text
                .as_deref()
                .is_some_and(|text| text.starts_with("You can pick"))
        })
        .expect("the line has its room")
        .opacity
        > 0.
}

/// Before the key is typed, the form says that no model of the chosen vendor
/// can use it. Nothing in the form moves for that, and saving stays possible.
#[test]
fn the_form_says_that_no_model_uses_a_gateway_for_the_vendor() {
    let mut rt = window();
    open_gateway(&mut rt);
    settle(&mut rt, 2);
    assert_eq!(asked_vendors(), ["anthropic"], "the vendor chosen at first");
    let below = [create::NAME, create::KEY, create::ADD_HEADER, create::ADD];
    let places = |rt: &Runtime<App>| below.map(|key| rect_of(rt, key).expect(key));
    let before = places(&rt);
    assert_eq!(hint(&rt), None);
    assert!(says_models_can_be_picked(&rt));

    // The arrows pass nine vendors on the way; only the one picked is asked
    // about. The answer about the first one comes too late to say anything.
    pick_openai(&mut rt);
    settle(&mut rt, 2);
    assert_eq!(asked_vendors(), ["anthropic", "openai"]);
    refuse_models(&mut rt, "anthropic");
    assert_eq!(hint(&rt), None);
    assert_eq!(places(&rt), before);

    refuse_models(&mut rt, "openai");
    assert_eq!(
        hint(&rt).as_deref(),
        Some(
            "No model uses a gateway for OpenAI yet. You can save the key, but it has no effect until the model list supports it."
        )
    );
    assert!(!says_models_can_be_picked(&rt));
    assert_eq!(places(&rt), before, "the hint moved the form");
    let words = element(&rt, create::NO_MODELS).unwrap();
    let vendor = rect_of(&rt, create::MODELS).unwrap();
    assert_eq!(words.rect[0], vendor[0], "it lines up with its control");
    assert!(words.rect[1] >= vendor[1] + vendor[3]);
    assert!(words.rect[1] + words.rect[3] <= before[0][1]);
    assert_ne!(words.text_color, Some(danger(&rt)), "it is no error");

    type_at(&mut rt, create::ADDRESS, "https://gateway.example.com/v1");
    type_at(&mut rt, create::NAME, "acme");
    type_at(&mut rt, create::KEY, "sk-test-key");
    assert_eq!(asked_vendors().len(), 2, "the answer is kept");
    assert!(hint(&rt).is_some());
    press(&mut rt, create::ADD);
    assert_eq!(writes().len(), 1, "the key can still be saved");
}

/// The vault says it once more with its answer to the save: the new key's row
/// opens with the note, as other saved keys' rows do.
#[test]
fn a_saved_gateway_no_model_can_use_opens_with_a_note_that_says_so() {
    let mut rt = window();
    open_gateway(&mut rt);
    fill_gateway(&mut rt, "https://gateway.example.com/v1");
    press(&mut rt, create::ADD);
    let mut created: Value =
        serde_json::from_slice(&sample("gateway.create", &["success"])).unwrap();
    created["result"]["gateway_model_coverage"] = json!("none");
    let sent = writes()[0].0;
    reply(&mut rt, sent, Ok(serde_json::to_vec(&created).unwrap()));
    let list = ROUTE.with_borrow_mut(|route| {
        let mut kinds = route.reads.iter();
        let at = kinds.rposition(|read| read.kind == ReadKind::List);
        route.reads.remove(at.expect("the list is read again"))
    });
    let rows = include_bytes!("../../../../fixtures/connectors-v1/gateway.metadata.json");
    rt.update(move |s, tx| {
        route::apply(s, Arrival::Read(list, Ok(rows.to_vec())), tx);
    });
    wait(&mut rt, "the new key's row says it", |rt| {
        shows(
            rt,
            "Saved. No model uses a gateway for OpenAI yet, so it has no effect until the model list supports it.",
        )
    });
    assert!(rect_of(&rt, create::ADDRESS).is_none(), "the form closed");
    assert_eq!(
        rt.state.panes.sign_ins.vault.opened_row(),
        Some("apikey:openai-gw-acme")
    );
}

/// The vault doesn't know what a gateway charges, so its key is asked about
/// like any other: first how it is paid, and routing's page is read for
/// whether Fonsos may use it by themselves. A new key may be shared with the
/// person's other computers from the start, and is asked about the same.
#[test]
fn a_saved_gateways_key_is_asked_about_at_once() {
    for shared in [false, true] {
        asks_about_a_saved_gateways_key(shared);
    }
}

fn asks_about_a_saved_gateways_key(shared: bool) {
    let mut rt = super::after_save::over(window());
    open_gateway(&mut rt);
    fill_gateway(&mut rt, "https://gateway.example.com/v1");
    press(&mut rt, create::ADD);
    let sent = writes();
    let created = sample("gateway.create", &["success"]);
    reply(&mut rt, sent[0].0, Ok(created));
    let list = ROUTE.with_borrow_mut(|route| {
        let at = route
            .reads
            .iter()
            .rposition(|read| read.kind == ReadKind::List);
        route.reads.remove(at.expect("the list is read again"))
    });
    let mut rows: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/connectors-v1/gateway.metadata.json"
    ))
    .unwrap();
    if shared {
        let rows = rows["result"]["rows"].as_array_mut().unwrap();
        let saved = rows.iter_mut().find(|row| row.get("gateway").is_some());
        saved.expect("the gateway's key is listed")["sync"] = json!({"items": [{
            "item_id": "1".repeat(32), "version": 1, "owner": "a".repeat(32),
            "created_at_ms": 1, "in_use": true,
        }]});
    }
    rt.update(move |s, tx| {
        let rows = serde_json::to_vec(&rows).unwrap();
        route::apply(s, Arrival::Read(list, Ok(rows)), tx);
    });
    settle(&mut rt, 4);
    assert!(
        super::after_save::asked_how(&rt).is_some_and(|opened| opened.asks()),
        "how is the gateway's key paid?"
    );
    assert_eq!(super::after_save::calls(&mut rt).len(), 1, "routing's page");
}

#[test]
fn a_press_the_window_doesnt_allow_sends_nothing() {
    let mut rt = window();
    open_gateway(&mut rt);
    fill_gateway(&mut rt, "https://gateway.example.com/v1");
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press(&mut rt, create::ADD);
    assert!(writes().is_empty());
}

#[test]
fn each_refusal_marks_its_field_and_saves_nothing() {
    let mut rt = window();
    open_gateway(&mut rt);
    fill_gateway(&mut rt, "https://gateway.example.com/v1/messages");
    for (at, (path, field, words)) in [
        (
            &["invalid_gateway_settings", "base_url_path"][..],
            create::ADDRESS,
            "The address must be the API’s root, such as https://llm.acme.example/v1, not a path that ends in /messages.",
        ),
        (
            &["invalid_gateway_settings", "credential_id"],
            create::NAME,
            "The vault didn’t accept this name. Use lowercase letters, digits and hyphens, such as acme.",
        ),
        (
            &["invalid_gateway_settings", "auth"],
            create::KIND,
            "The vault didn’t accept how the key is sent. A key header is a header name, such as x-api-key.",
        ),
        (&["empty_key"], create::KEY, "Enter the API key."),
    ]
    .into_iter()
    .enumerate()
    {
        let before = writes().len();
        // The key left its field with the last request.
        if at > 0 {
            type_at(&mut rt, create::KEY, "sk-test-key");
        }
        assert!(
            matches!(
                &rt.state.panes.sign_ins.create,
                Some(create::Form::Gateway(form)) if form.key.text == "sk-test-key"
            ),
            "{field}: the key is typed again"
        );
        // A second click on the same button within a double click's time
        // is not a press of its own: let the time pass.
        settle_clicks(&mut rt);
        press(&mut rt, create::ADD);
        let sent = writes();
        assert_eq!(sent.len(), before + 1, "{field}");
        reply(&mut rt, sent[before].0, Ok(sample("gateway.create", path)));
        wait(&mut rt, words, |rt| shows(rt, words));
        if field == create::KIND {
            let choice = element(&rt, create::KIND).unwrap();
            assert_eq!(choice.border_color, Some(danger(&rt)), "{field}");
        } else {
            assert!(marked(&rt, field), "{field}");
        }
        for other in [create::ADDRESS, create::NAME, create::KEY]
            .into_iter()
            .filter(|other| *other != field)
        {
            assert!(!marked(&rt, other), "{other} is marked for {field}");
        }
        assert!(rect_of(&rt, create::ADDRESS).is_some(), "the form stays open");
    }
    assert!(
        !ROUTE.with_borrow(|route| route.reads.iter().any(|read| read.kind == ReadKind::List)),
        "a refusal reads no list again"
    );
}

#[test]
fn return_presses_add_only_once_the_form_is_complete() {
    let mut rt = window();
    open_gateway(&mut rt);
    press(&mut rt, create::ADDRESS);
    key(&mut rt, Key::Enter);
    assert!(writes().is_empty(), "an incomplete form sent");
    assert!(
        element(&rt, create::ADD).is_some(),
        "the primary button is drawn"
    );
    fill_gateway(&mut rt, "https://gateway.example.com/v1");
    press(&mut rt, create::NAME);
    key(&mut rt, Key::Enter);
    assert_eq!(writes().len(), 1);
    assert_eq!(writes()[0].2, the_sampled_gateway());
}

#[test]
fn a_lost_answer_keeps_the_request_for_try_again() {
    let mut rt = window();
    open_gateway(&mut rt);
    fill_gateway(&mut rt, "https://gateway.example.com/v1");
    press(&mut rt, create::ADD);
    let first = writes()[0].clone();
    reply(
        &mut rt,
        first.0,
        Err(CallError::OutcomeUnknown("lost reply".into())),
    );
    wait(&mut rt, "Try again is offered", |rt| {
        rect_of(rt, create::RETRY).is_some()
    });
    assert_eq!(writes().len(), 1, "nothing was sent again on its own");
    press(&mut rt, create::RETRY);
    let sent = writes();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1].2, first.2, "Try again sends the same request");
    assert_ne!(sent[1].0, first.0);
}

#[test]
fn the_plain_key_sends_its_name_and_a_catalog_service_opens_its_sign_in() {
    let mut rt = window();
    open_list(&mut rt);
    press(&mut rt, "sign-ins-add-plain-pick");
    press(&mut rt, "sign-ins-start-add");
    wait(&mut rt, "the key's form opened", |rt| {
        rect_of(rt, create::SERVICE).is_some()
    });
    type_at(&mut rt, create::SERVICE, "unlisted-service");
    type_at(&mut rt, create::LABEL, "work");
    type_at(&mut rt, create::KEY, "sk-test-key");
    press(&mut rt, create::ADD);
    let sent = writes();
    assert_eq!(
        sent.iter().map(|w| w.2.clone()).collect::<Vec<_>>(),
        [
            json!({"method":"apikey.create", "params":{"name":"unlisted-service:work", "key":"sk-test-key"}})
        ]
    );
    reply(&mut rt, sent[0].0, Ok(sample("apikey.create", &["exists"])));
    wait(&mut rt, "the label is marked", |rt| {
        marked(rt, create::LABEL)
    });
    assert!(!marked(&rt, create::SERVICE));

    // A service the vault's catalog knows is added through its own sign-in,
    // which checks the key. Opening it sends nothing: its Continue does.
    type_at(&mut rt, create::KEY, "sk-test-key");
    settle_clicks(&mut rt);
    press(&mut rt, create::ADD);
    let sent = writes();
    assert_eq!(sent.len(), 2);
    reply(
        &mut rt,
        sent[1].0,
        Ok(sample("apikey.create", &["catalog_provider"])),
    );
    wait(&mut rt, "the list opened on the service", |rt| {
        rect_of(rt, "sign-ins-provider-apikey:openai-pick").is_some()
    });
    assert!(shows(&rt, rules::CATALOG_NOTE));
    let entry = element(&rt, "sign-ins-provider-apikey:openai-pick").unwrap();
    assert_eq!(entry.label.as_deref(), Some("OpenAI (API Key), API key"));
    assert!(rect_of(&rt, create::SERVICE).is_none());
    assert_eq!(writes().len(), 2);
    // Its Continue, a press of its own, starts that sign-in.
    press(&mut rt, "sign-ins-start-add");
    let sent = writes();
    assert_eq!(sent.len(), 3);
    assert_eq!(sent[2].1, WriteKind::Start);
    assert_eq!(
        sent[2].2,
        json!({"method":"login.start", "params":{"provider":"openai", "id":"apikey:openai", "replace":false}})
    );
}

#[test]
fn a_gateways_name_as_a_plain_key_moves_to_the_gateway_form_keeping_it() {
    let mut rt = window();
    open_list(&mut rt);
    press(&mut rt, "sign-ins-add-plain-pick");
    press(&mut rt, "sign-ins-start-add");
    type_at(&mut rt, create::SERVICE, "openai-gw-acme");
    type_at(&mut rt, create::KEY, "sk-test-key");
    press(&mut rt, create::ADD);
    let sent = writes();
    reply(
        &mut rt,
        sent[0].0,
        Ok(sample("apikey.create", &["gateway_name"])),
    );
    wait(&mut rt, "the gateway's form took over", |rt| {
        rect_of(rt, create::ADDRESS).is_some()
    });
    assert!(shows(&rt, rules::GATEWAY_NAME_NOTE));
    let Some(create::Form::Gateway(form)) = &rt.state.panes.sign_ins.create else {
        panic!("the gateway's form is open");
    };
    assert_eq!(form.name.text, "acme");
    assert_eq!(form.vendor, 10, "OpenAI's models are chosen");
    assert_eq!(writes().len(), 1);
}

#[test]
fn a_gateways_row_and_its_opened_view_read_from_the_vaults_row() {
    let list: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/connectors-v1/gateway.metadata.json"
    ))
    .unwrap();
    let rows = list["result"]["rows"].as_array().unwrap().clone();
    let mut rt = window_with(rows);
    let id = "apikey:openai-gw-acme";
    let disclose = format!("{}-disclose", row_key(1, Section::AiModels, id));
    wait(&mut rt, "the gateway's row is drawn", |rt| {
        rect_of(rt, &disclose).is_some()
    });
    let row = element(&rt, &disclose).unwrap();
    assert_eq!(row.label.as_deref(), Some("acme, Gateway, OpenAI models"));
    assert!(shows(&rt, "acme") && shows(&rt, "Gateway") && shows(&rt, "OpenAI models"));
    assert!(
        !shows(&rt, id),
        "the row shows the gateway's name, not its id"
    );

    press(&mut rt, &disclose);
    wait(&mut rt, "the gateway opened", |rt| {
        shows(rt, "https://gateway.example.com/v1")
    });
    for words in [
        "In authorization, after Bearer",
        "x-acme-tenant",
        "OpenAI’s, picked by hand",
        "Remove…",
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    assert!(!shows(&rt, "Replace the key"));
    // The vault sends a fixed header's name only, and the row shows nothing
    // more: no element anywhere reads like a header with its value.
    assert!(
        rt.elements()
            .iter()
            .filter_map(|e| e.text.as_deref())
            .all(|text| !text.starts_with("x-acme-tenant:"))
    );
}

#[test]
fn the_gateways_choices_answer_the_keyboard_and_a_click_lights_no_ring() {
    let mut rt = window();
    open_gateway(&mut rt);
    // A click puts the caret in a field without a ring.
    press(&mut rt, create::ADDRESS);
    let field = element(&rt, create::ADDRESS).unwrap();
    assert!(field.focused && !field.focus_visible);
    // Down on the Models button moves its choice in place.
    press(&mut rt, create::MODELS);
    key(&mut rt, Key::Escape);
    wait(&mut rt, "the list closed back to its button", |rt| {
        focused(rt).as_deref() == Some(create::MODELS)
    });
    key(&mut rt, Key::Down);
    let Some(create::Form::Gateway(form)) = &rt.state.panes.sign_ins.create else {
        panic!("the gateway's form is open");
    };
    assert_eq!(form.vendor, 1);
    // Escape with no list open ends the flow: the dialog closes with its
    // form, and nothing is sent.
    key(&mut rt, Key::Escape);
    wait(&mut rt, "the form closed", |rt| {
        rect_of(rt, create::ADDRESS).is_none()
    });
    assert!(writes().is_empty());
    assert!(rt.state.panes.sign_ins.create.is_none());
}

/// A key typed into Add's form stays while another window leaves the place
/// or closes: the form goes only with the window it is open in.
#[test]
fn the_form_stays_while_another_window_leaves_the_page_or_closes() {
    let (mut rt, b) = two_windows();
    rt.use_clipboard(&rune::clipboard::memory());
    ROUTE.with_borrow_mut(|route| *route = Recording::default());
    rt.update(|s, tx| {
        s.open_view_keyed(TITLE, tx);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        let (vault, _) = scenes::inventory_with_catalog(Vec::new(), catalog());
        s.panes.sign_ins.vault = vault;
        s.panes.sign_ins.run_effect = Some(|_, effect, _| record(effect));
        route::open_for_test(s);
    });
    in_window(&mut rt, &b, |s, tx| s.open_view(place_key(TITLE), tx));
    settle(&mut rt, 3);
    open_gateway(&mut rt);
    fill_gateway(&mut rt, "https://gateway.example.com/v1");
    let stands = |rt: &Runtime<App>, when: &str| {
        let Some(create::Form::Gateway(form)) = &rt.state.panes.sign_ins.create else {
            panic!("the form was thrown away: {when}");
        };
        let typed = [&form.address.text, &form.name.text, &form.key.text];
        assert_eq!(
            typed,
            ["https://gateway.example.com/v1", "acme", "sk-test-key"],
            "{when}"
        );
        assert!(rect_of(rt, create::ADDRESS).is_some(), "{when}");
        assert!(route::is_open(&rt.state), "{when}");
    };
    in_window(&mut rt, &b, |s, tx| s.press_view(place_key("Fleet"), tx));
    settle(&mut rt, 3);
    stands(&rt, "the other window went to another page");
    assert!(rt.request_close_window(&b));
    settle(&mut rt, 3);
    stands(&rt, "the other window closed");

    // It still sends what was typed, and its own window takes it along.
    press(&mut rt, create::ADD);
    let sent = writes();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].2, the_sampled_gateway());
    rt.update(|s, tx| s.press_view(place_key("Fleet"), tx));
    assert!(rt.state.panes.sign_ins.create.is_none());
}

/// The last window that shows a form takes it along, also when another one
/// is open on another page.
#[test]
fn the_form_goes_with_its_own_window() {
    let (mut rt, b) = two_windows();
    rt.use_clipboard(&rune::clipboard::memory());
    ROUTE.with_borrow_mut(|route| *route = Recording::default());
    in_window(&mut rt, &b, |s, tx| {
        s.open_view(place_key(TITLE), tx);
        let (vault, _) = scenes::inventory_with_catalog(Vec::new(), catalog());
        s.panes.sign_ins.vault = vault;
        s.panes.sign_ins.run_effect = Some(|_, effect, _| record(effect));
        route::open_for_test(s);
        add::open(s, tx);
        s.panes.sign_ins.create = Some(create::Form::Gateway(Box::default()));
    });
    assert!(rt.request_close_window(&b));
    assert!(rt.state.panes.sign_ins.create.is_none());
    assert!(rt.state.panes.sign_ins.add.is_none());
}
