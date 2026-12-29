//! The Add dialog driven as the person drives it, over a vault whose
//! catalog is the recorded `login.providers` reply and whose route is
//! played back: what each control sends, once, and what it never sends.

use std::cell::RefCell;

use alfonso_core::gate::Gate;
use alfonso_core::one_holder::Activation;
use alfonso_core::sign_ins::state::{
    Effect, PanelPhase, SessionWatch, WriteBody, WriteId, WriteKind,
};
use alfonso_core::sign_ins::words;
use rune::{ClipboardContent, ElementInfo, Key, Runtime};
use serde_json::{Value, json};

use super::{App, TITLE, click, focused, key, rect_of, row_key, text, wait, window_of};
use crate::dialog::one_holder::{answer_raises, take_raised};
use crate::dialog::{Dialog, FOOT, SURFACE};
use crate::holder::pane_key;
use crate::panes::sign_ins::{
    add::{self, Pick},
    create,
    route::{self, Arrival},
    scenes, session,
};
use crate::screen_tests::window_draws::{in_window, two_windows};

#[derive(Default)]
struct Recording {
    writes: Vec<(WriteId, WriteKind, Option<Value>)>,
    session: Option<SessionWatch>,
}

thread_local! {
    static ROUTE: RefCell<Recording> = RefCell::new(Recording::default());
}

fn record(effect: Effect) {
    ROUTE.with_borrow_mut(|route| match effect {
        Effect::Read(_) | Effect::WatchInventory(_) => {}
        Effect::WatchSession(watch) => route.session = Some(watch),
        Effect::Write { id, kind, body } => {
            let body = match body {
                WriteBody::Plain((_, _, body)) => Some(serde_json::from_slice(&body).unwrap()),
                WriteBody::Secret(_) | WriteBody::Key(_) => None,
            };
            route.writes.push((id, kind, body));
        }
        Effect::AtHome { .. } | Effect::OpenPage(_) | Effect::CopyText(_) => {
            panic!("a window effect went to the route")
        }
    });
}

fn writes() -> Vec<WriteKind> {
    ROUTE.with_borrow(|route| route.writes.iter().map(|(_, kind, _)| *kind).collect())
}

/// The catalog ids each sign-in start sent, in order.
fn started() -> Vec<Value> {
    ROUTE.with_borrow(|route| {
        route
            .writes
            .iter()
            .filter(|(_, kind, _)| *kind == WriteKind::Start)
            .map(|(_, _, body)| body.as_ref().unwrap()["params"]["id"].clone())
            .collect()
    })
}

fn start_params() -> Value {
    ROUTE.with_borrow(|route| {
        route
            .writes
            .iter()
            .rfind(|(_, kind, _)| *kind == WriteKind::Start)
            .and_then(|(_, _, body)| body.clone())
            .unwrap()["params"]
            .clone()
    })
}

fn last_start() -> WriteId {
    ROUTE.with_borrow(|route| {
        route
            .writes
            .iter()
            .rfind(|(_, kind, _)| *kind == WriteKind::Start)
            .unwrap()
            .0
    })
}

/// The vault's recorded catalog at the setting that asks whether a new
/// key also serves voice and media. It offers the gateway form's choices,
/// so the two other ways to add a key stand under its entries.
fn catalog() -> Value {
    let sample: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/vault-safety-settings-v1/vault-safety-settings.json"
    ))
    .unwrap();
    sample["login.providers"]["ask"]["reply"]["body"].clone()
}

fn place_rows() -> Vec<Value> {
    vec![
        scenes::connector(
            "claude",
            "Claude",
            "ai_models",
            "ok",
            Some("anthropic"),
            false,
        ),
        scenes::connector("brave", "Brave Search", "search", "ok", None, true),
    ]
}

/// Sign-ins & keys in a settled 980-by-640 window with `catalog` and a
/// recorder in place of the vault.
fn window_with(catalog: Value) -> Runtime<App> {
    window_of_rows(place_rows(), catalog)
}

/// As [`window_with`], over the vault's list `rows`.
fn window_of_rows(rows: Vec<Value>, catalog: Value) -> Runtime<App> {
    let mut rt = window_of((980., 640.));
    rt.use_clipboard(&rune::clipboard::memory());
    ROUTE.with_borrow_mut(|route| *route = Recording::default());
    rt.update(move |s, _| {
        s.show_view_keyed(TITLE);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.documents.outside = Some(Vec::new());
        let (vault, _) = scenes::inventory_with_catalog(rows, catalog);
        s.panes.sign_ins.vault = vault;
        s.panes.sign_ins.run_effect = Some(|_, effect, _| record(effect));
    });
    wait(&mut rt, "the inventory took focus", |rt| {
        focused(rt) == Some(pane_key(1))
    });
    rt
}

fn window() -> Runtime<App> {
    window_with(catalog())
}

fn press(rt: &mut Runtime<App>, control: &str) {
    wait(rt, control, |rt| rect_of(rt, control).is_some());
    let rect = rect_of(rt, control).unwrap();
    click(rt, rect);
}

/// Lets a double click's time pass, so the next click on a control just
/// clicked is a press of its own.
fn settle_clicks(rt: &mut Runtime<App>) {
    rt.update(|s, _| s.gate_clock += 1.);
    rt.frame(1.);
}

fn element(rt: &Runtime<App>, key: &str) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

/// Presses Add and waits for the dialog, its search field holding the
/// keyboard.
fn open(rt: &mut Runtime<App>) {
    press(rt, "sign-ins-add");
    wait(rt, "the dialog opened on its search field", |rt| {
        focused(rt).as_deref() == Some(add::SEARCH)
    });
}

fn shown(rt: &Runtime<App>) -> bool {
    matches!(
        rt.state.windows.first().dialog.as_ref(),
        Some(Dialog::AddSignIn(_))
    )
}

fn picked(rt: &Runtime<App>) -> Option<Pick> {
    rt.state.panes.sign_ins.add.as_ref()?.entry.clone()
}

fn provider(id: &str) -> Option<Pick> {
    Some(Pick::Provider(id.into()))
}

fn continue_on(rt: &Runtime<App>) -> bool {
    element(rt, add::CONTINUE).is_some_and(|button| !button.disabled)
}

fn reply(rt: &mut Runtime<App>, id: WriteId, payload: Value) {
    rt.update(move |s, tx| {
        route::apply(
            s,
            Arrival::Write(
                id,
                WriteKind::Start,
                Ok(serde_json::to_vec(&payload).unwrap()),
            ),
            tx,
        );
    });
    rt.frame(0.);
}

fn event(rt: &mut Runtime<App>, payload: Value) {
    let watch = ROUTE.with_borrow(|route| route.session.clone().expect("the session was watched"));
    rt.update(move |s, tx| {
        route::apply(
            s,
            Arrival::Session(watch, Ok(serde_json::to_vec(&payload).unwrap())),
            tx,
        );
    });
    rt.frame(0.);
}

/// Where the dialog's frame, its search field and its foot stand, top and
/// height: the field narrows by its Clear button once something is typed.
fn frame(rt: &Runtime<App>) -> [[f32; 2]; 3] {
    [SURFACE, add::SEARCH, FOOT].map(|key| {
        let [_, y, _, h] = rect_of(rt, key).unwrap();
        [y, h]
    })
}

/// Add opens one dialog, 560 points wide and as tall as six rows of the
/// catalog need, in the middle of the window over the page, which stays
/// where it was and takes no press: one outside the dialog closes it.
#[test]
fn add_opens_one_centred_dialog_over_the_page_with_nothing_picked() {
    let mut rt = window();
    let row = format!("{}-disclose", row_key(1, super::Section::Search, "brave"));
    let before = rect_of(&rt, &row).unwrap();
    open(&mut rt);
    assert!(shown(&rt));
    let [x, y, w, h] = rect_of(&rt, SURFACE).unwrap();
    assert_eq!(w, 560.);
    assert!((h - 549.).abs() < 1., "the dialog stands {h} high");
    assert!(
        (x - (980. - w) / 2.).abs() < 1. && (y - (640. - h) / 2.).abs() < 1.,
        "the dialog stands at {x}, {y}"
    );
    assert_eq!(rect_of(&rt, &row), Some(before), "the page under it moved");
    assert_eq!(picked(&rt), None, "nothing is picked as the list opens");
    assert!(!continue_on(&rt), "Continue waits for a pick");
    let list = rect_of(&rt, "sign-ins-providers").unwrap();
    assert!(
        list[3] >= 6. * 38. + 8. - 0.5,
        "the list shows six whole rows: {list:?}"
    );
    assert!(shows(&rt, &words::OTHER_WAYS.to_uppercase()));
    assert!(rect_of(&rt, "sign-ins-add-gateway-pick").is_some());
    assert!(rect_of(&rt, "sign-ins-add-plain-pick").is_some());

    // A press on the row beside the dialog only closes the dialog.
    let [rx, ry, rw, rh] = before;
    click(&mut rt, [rx + rw - 20., ry, 10., rh]);
    wait(&mut rt, "a press outside closed the dialog", |rt| {
        !shown(rt)
    });
    assert_eq!(rt.state.panes.sign_ins.vault.opened_row(), None);
    assert!(rt.state.panes.sign_ins.add.is_none());
    assert!(writes().is_empty());
}

/// Typing picks the first provider the search finds, whatever the letters'
/// case, without moving the dialog, its search or its foot; Return then
/// starts that provider's sign-in once, rather than opening a gateway form.
#[test]
fn typing_picks_the_first_provider_found_and_return_starts_it() {
    let mut rt = window();
    open(&mut rt);
    let at_rest = frame(&rt);
    text(&mut rt, "deePseeK");
    wait(&mut rt, "typing picked DeepSeek", |rt| {
        picked(rt) == provider("apikey:deepseek")
    });
    assert_eq!(frame(&rt), at_rest, "the search moved the dialog's frame");
    assert!(continue_on(&rt));
    key(&mut rt, Key::Enter);
    assert_eq!(started(), [json!("apikey:deepseek")]);
    assert!(
        rt.state.panes.sign_ins.create.is_none(),
        "Return opened a form"
    );
    wait(&mut rt, "the step for DeepSeek's key", |rt| {
        shows(rt, "Add a key for DeepSeek")
    });
    assert_eq!(writes(), [WriteKind::Start]);
}

/// A search that finds no provider says so and picks nothing: Continue is
/// off and Return opens nothing. The two forms are picked only by the
/// arrows or a press.
#[test]
fn a_search_that_finds_nothing_picks_nothing_until_an_arrow_picks_a_form() {
    let mut rt = window();
    open(&mut rt);
    let at_rest = frame(&rt);
    text(&mut rt, "acme");
    wait(&mut rt, "the search found nothing", |rt| {
        shows(rt, "No providers match “acme”.")
    });
    assert_eq!(frame(&rt), at_rest);
    assert_eq!(picked(&rt), None);
    assert!(!continue_on(&rt));
    key(&mut rt, Key::Enter);
    assert!(
        rt.state.panes.sign_ins.create.is_none(),
        "Return after a search that found nothing opened a form"
    );
    assert!(shown(&rt));
    key(&mut rt, Key::Down);
    assert_eq!(picked(&rt), Some(Pick::Gateway));
    key(&mut rt, Key::Down);
    assert_eq!(picked(&rt), Some(Pick::Plain));
    key(&mut rt, Key::Up);
    assert_eq!(picked(&rt), Some(Pick::Gateway));
    key(&mut rt, Key::Enter);
    wait(&mut rt, "Return opened the gateway's form", |rt| {
        focused(rt).as_deref() == Some(create::KIND)
    });
    assert!(shows(&rt, "Your own gateway or endpoint"));
    assert!(writes().is_empty(), "opening a form sends nothing");
}

/// A new search forgets the options picked for the entry before it: the
/// way to sign in, and the account typed.
#[test]
fn a_new_search_forgets_the_options_picked_before_it() {
    let mut rt = window();
    open(&mut rt);
    text(&mut rt, "ChatGPT");
    wait(&mut rt, "typing picked ChatGPT", |rt| {
        picked(rt) == provider("chatgpt:openai")
    });
    press(&mut rt, "sign-ins-use-code");
    assert!(rt.state.panes.sign_ins.add.as_ref().unwrap().device);
    press(&mut rt, add::SEARCH);
    text(&mut rt, " ");
    assert_eq!(picked(&rt), provider("chatgpt:openai"));
    assert!(
        !rt.state.panes.sign_ins.add.as_ref().unwrap().device,
        "the code stayed picked after a new search"
    );

    press(&mut rt, "sign-ins-provider-clear");
    text(&mut rt, "Cloudflare");
    wait(&mut rt, "typing picked Cloudflare's key", |rt| {
        picked(rt) == provider("apikey:cloudflare-workers-ai")
    });
    assert!(!continue_on(&rt), "Continue waits for the account");
    press(&mut rt, "sign-ins-account-id");
    text(&mut rt, "acct");
    assert!(continue_on(&rt));
    press(&mut rt, add::SEARCH);
    text(&mut rt, "x");
    assert_eq!(picked(&rt), None);
    assert!(
        rt.state
            .panes
            .sign_ins
            .add
            .as_ref()
            .unwrap()
            .account
            .text
            .is_empty(),
        "the account stayed after a new search"
    );
    assert!(writes().is_empty());
}

/// Back leaves a sign-in through the cancel a sign-in's Cancel sends,
/// through the window's gate, and shows the list as it was left, without
/// the key typed. The first sign-in's late answer lands in no later one.
#[test]
fn back_cancels_the_sign_in_and_a_late_answer_lands_in_no_later_one() {
    let mut rt = window();
    open(&mut rt);
    text(&mut rt, "DeepSeek");
    key(&mut rt, Key::Enter);
    let first = last_start();
    reply(&mut rt, first, json!({"session":"one","mode":"key"}));
    wait(&mut rt, "the key field took the keyboard", |rt| {
        focused(rt).as_deref() == Some(session::SECRET)
    });
    rt.paste_content(ClipboardContent::new("sk-not-kept"));
    rt.frame(0.);
    assert!(!rt.state.panes.sign_ins.secret.empty());
    press(&mut rt, add::BACK);
    assert_eq!(writes(), [WriteKind::Start, WriteKind::Cancel]);
    assert!(rt.state.panes.sign_ins.secret.empty(), "the key stayed");
    assert!(rt.state.panes.sign_ins.vault.panel().is_none());
    wait(&mut rt, "the list came back on its search", |rt| {
        focused(rt).as_deref() == Some(add::SEARCH)
    });
    let picker = rt.state.panes.sign_ins.add.as_ref().unwrap();
    assert_eq!(picker.query.text, "DeepSeek");
    assert_eq!(picked(&rt), provider("apikey:deepseek"));

    key(&mut rt, Key::Enter);
    let second = last_start();
    assert_ne!(first, second);
    reply(&mut rt, first, json!({"session":"late","mode":"key"}));
    assert_eq!(
        rt.state
            .panes
            .sign_ins
            .vault
            .panel()
            .map(|panel| panel.phase().clone()),
        Some(PanelPhase::Starting),
        "the first sign-in's answer landed in the second"
    );
    reply(&mut rt, second, json!({"session":"two","mode":"key"}));
    wait(&mut rt, "the second sign-in asks for its key", |rt| {
        focused(rt).as_deref() == Some(session::SECRET)
    });
    assert!(rt.state.panes.sign_ins.secret.empty());
    assert_eq!(
        writes(),
        [WriteKind::Start, WriteKind::Cancel, WriteKind::Start]
    );
}

/// Back from a form shows the list with the form still picked, and the key
/// typed into the form is gone: the form opens again empty.
#[test]
fn back_from_a_form_returns_to_the_list_and_erases_its_key() {
    let mut rt = window();
    open(&mut rt);
    press(&mut rt, "sign-ins-add-gateway-pick");
    assert_eq!(picked(&rt), Some(Pick::Gateway));
    press(&mut rt, add::CONTINUE);
    wait(&mut rt, "the gateway's form opened", |rt| {
        rect_of(rt, create::KEY).is_some()
    });
    press(&mut rt, create::KEY);
    rt.paste_content(ClipboardContent::new("sk-not-kept"));
    rt.frame(0.);
    press(&mut rt, add::BACK);
    wait(&mut rt, "the list came back", |rt| {
        rect_of(rt, add::SEARCH).is_some()
    });
    assert!(rt.state.panes.sign_ins.create.is_none());
    assert_eq!(picked(&rt), Some(Pick::Gateway));
    settle_clicks(&mut rt);
    press(&mut rt, add::CONTINUE);
    wait(&mut rt, "the gateway's form opened again", |rt| {
        rect_of(rt, create::KEY).is_some()
    });
    assert!(matches!(
        &rt.state.panes.sign_ins.create,
        Some(create::Form::Gateway(form)) if form.key.text.is_empty()
    ));
    assert!(writes().is_empty());
}

/// Cancel, the close button and Escape end the flow from any step,
/// cancelling a sign-in through the gate; one the gate won't cancel yet
/// keeps the dialog, and the key typed is cleared either way.
#[test]
fn cancel_close_and_escape_end_the_flow_through_the_gate() {
    let mut rt = window();
    open(&mut rt);
    key(&mut rt, Key::Escape);
    wait(&mut rt, "Escape closed the list", |rt| !shown(rt));
    assert!(rt.state.panes.sign_ins.add.is_none());

    open(&mut rt);
    press(&mut rt, "sign-ins-add-plain-pick");
    press(&mut rt, add::CONTINUE);
    wait(&mut rt, "the key's form opened", |rt| {
        rect_of(rt, create::SERVICE).is_some()
    });
    press(&mut rt, add::CANCEL);
    wait(&mut rt, "Cancel closed the form", |rt| !shown(rt));
    assert!(rt.state.panes.sign_ins.create.is_none());

    open(&mut rt);
    text(&mut rt, "DeepSeek");
    key(&mut rt, Key::Enter);
    reply(&mut rt, last_start(), json!({"session":"one","mode":"key"}));
    wait(&mut rt, "the key field took the keyboard", |rt| {
        focused(rt).as_deref() == Some(session::SECRET)
    });
    text(&mut rt, "not kept");
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::just_activated(crate::gate::now(s)));
    key(&mut rt, Key::Escape);
    // The key typed is asked about before the sign-in is.
    crate::dialog::discard::let_go(&mut rt);
    assert!(
        shown(&rt),
        "the dialog closed on a sign-in it couldn't cancel"
    );
    assert!(rt.state.panes.sign_ins.vault.panel().is_some());
    assert!(rt.state.panes.sign_ins.secret.empty(), "the key stayed");
    assert_eq!(writes(), [WriteKind::Start]);

    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    press(&mut rt, crate::dialog::CLOSE_BUTTON);
    wait(&mut rt, "the close button closed the step", |rt| !shown(rt));
    assert!(rt.state.panes.sign_ins.vault.panel().is_none());
    assert_eq!(writes(), [WriteKind::Start, WriteKind::Cancel]);
}

/// One window shows Add at a time: a second window's Add brings the first
/// forward and opens nothing, and sends nothing.
#[test]
fn a_second_windows_add_brings_the_first_forward_and_opens_nothing() {
    let (mut rt, b) = two_windows();
    ROUTE.with_borrow_mut(|route| *route = Recording::default());
    rt.update(|s, tx| {
        s.open_view_keyed(TITLE, tx);
        let (vault, _) = scenes::inventory_with_catalog(place_rows(), catalog());
        s.panes.sign_ins.vault = vault;
        s.panes.sign_ins.run_effect = Some(|_, effect, _| record(effect));
    });
    in_window(&mut rt, &b, |s, tx| s.open_view_keyed(TITLE, tx));
    crate::screen_tests::settle(&mut rt, 2);
    rt.update(add::open);
    let main_shows = |rt: &Runtime<App>| {
        matches!(
            rt.state.windows.get(None::<&str>).dialog.as_ref(),
            Some(Dialog::AddSignIn(_))
        )
    };
    let b_shows = |rt: &Runtime<App>, b: &str| rt.state.windows.get(Some(b)).dialog.is_some();
    assert!(main_shows(&rt));
    for activation in [Activation::Activated, Activation::Unsupported] {
        answer_raises(activation);
        take_raised();
        in_window(&mut rt, &b, add::open);
        assert_eq!(take_raised(), ["main"], "the main window was asked forward");
        assert!(!b_shows(&rt, &b), "the second window opened Add too");
        assert!(main_shows(&rt), "the main window lost its dialog");
    }
    // Once the main window's dialog closes, the second opens Add itself.
    rt.update(crate::dialog::close);
    in_window(&mut rt, &b, add::open);
    assert!(b_shows(&rt, &b));
    assert!(writes().is_empty());
}

/// The other window can collect the vault's reply. The key field still
/// takes focus in the window where the person started the sign-in.
#[test]
fn the_other_windows_frame_can_take_the_reply_to_add() {
    let (mut rt, b) = two_windows();
    ROUTE.with_borrow_mut(|route| *route = Recording::default());
    rt.update(|s, tx| {
        s.open_view_keyed(TITLE, tx);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        let (vault, _) = scenes::inventory_with_catalog(place_rows(), catalog());
        s.panes.sign_ins.vault = vault;
        s.panes.sign_ins.run_effect = Some(|_, effect, _| record(effect));
    });
    in_window(&mut rt, &b, |s, tx| s.open_view_keyed(TITLE, tx));
    crate::screen_tests::settle(&mut rt, 3);
    rt.update(add::open);
    wait(&mut rt, "the search field", |rt| {
        focused(rt).as_deref() == Some(add::SEARCH)
    });
    text(&mut rt, "DeepSeek");
    wait(&mut rt, "the chosen provider", |rt| {
        picked(rt) == provider("apikey:deepseek")
    });
    key(&mut rt, Key::Enter);
    assert_eq!(started(), [json!("apikey:deepseek")]);
    assert_eq!(rt.state.last_used_window(), rt.state.windows.first_id());
    let id = last_start();
    in_window(&mut rt, &b, |s, tx| {
        route::apply(
            s,
            Arrival::Write(
                id,
                WriteKind::Start,
                Ok(serde_json::to_vec(&json!({"session":"one","mode":"key"})).unwrap()),
            ),
            tx,
        );
        assert!(s.windows.first().sign_ins_due);
    });
    wait(&mut rt, "the holder's key field", |rt| {
        focused(rt).as_deref() == Some(session::SECRET)
    });
    rt.with_window(&b, |window| {
        crate::screen_tests::settle(window, 2);
        assert!(rect_of(window, session::SECRET).is_none());
        assert!(window.state.windows.get(Some(b.as_str())).dialog.is_none());
        assert!(
            !window
                .elements()
                .iter()
                .any(|e| !e.exiting && e.role == "dialog")
        );
    })
    .unwrap();
    assert!(shown(&rt), "the original window still holds Add");
    assert_eq!(writes(), [WriteKind::Start]);
}

/// A window a script drives may open Add and move through it, but nothing
/// it does sends.
#[test]
fn a_look_only_window_moves_through_add_and_sends_nothing() {
    let mut rt = window();
    rt.update(|s, _| {
        s.windows.first_mut().gate.look_only();
        s.panes.sign_ins.run_effect = Some(|_, _, _| panic!("a look-only window sent"));
    });
    open(&mut rt);
    text(&mut rt, "DeepSeek");
    key(&mut rt, Key::Enter);
    press(&mut rt, add::CONTINUE);
    assert!(rt.state.panes.sign_ins.vault.panel().is_none());
    key(&mut rt, Key::Escape);
    wait(&mut rt, "Escape closed it", |rt| !shown(rt));
}

/// A read of the catalog while an entry is picked never moves Continue to
/// another entry: a new entry found first is not picked in its place, and
/// once the picked entry is gone, Continue is off.
#[test]
fn a_refreshed_catalog_never_moves_continue_to_another_entry() {
    let mut rt = window();
    open(&mut rt);
    text(&mut rt, "DeepSeek");
    wait(&mut rt, "typing picked DeepSeek", |rt| {
        picked(rt) == provider("apikey:deepseek")
    });
    let refreshed = |providers: Vec<Value>| {
        let mut catalog = catalog();
        catalog["result"]["providers"] = Value::Array(providers);
        move |s: &mut App, _: &mut rune::Tx| {
            let (vault, _) = scenes::inventory_with_catalog(place_rows(), catalog);
            s.panes.sign_ins.vault = vault;
        }
    };
    let mut providers = catalog()["result"]["providers"].as_array().unwrap().clone();
    providers.insert(
        0,
        json!({"id":"apikey:deepseek-two","provider":"deepseek-two","display_name":"DeepSeek Two",
            "mode":"key","account_id":"none","device_option":false}),
    );
    rt.update(refreshed(providers.clone()));
    rt.frame(0.);
    assert_eq!(picked(&rt), provider("apikey:deepseek"));
    press(&mut rt, add::CONTINUE);
    assert_eq!(started(), [json!("apikey:deepseek")]);
    key(&mut rt, Key::Escape);
    wait(&mut rt, "Escape ended the sign-in", |rt| !shown(rt));

    open(&mut rt);
    text(&mut rt, "DeepSeek");
    wait(&mut rt, "typing picked the first DeepSeek", |rt| {
        picked(rt) == provider("apikey:deepseek-two")
    });
    providers.retain(|entry| entry["id"] != "apikey:deepseek-two");
    rt.update(refreshed(providers));
    rt.frame(0.);
    assert!(!continue_on(&rt), "Continue stayed on for an entry gone");
    key(&mut rt, Key::Enter);
    assert_eq!(started(), [json!("apikey:deepseek")], "a second start");
}

/// The keyboard reaches every control, and each says what it is.
#[test]
fn the_keyboard_reaches_every_control_and_each_says_what_it_is() {
    let mut rt = window();
    open(&mut rt);
    let named = |rt: &Runtime<App>, role: &str, label: &str| {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.role == role && e.label.as_deref() == Some(label))
    };
    assert!(named(&rt, "dialog", words::ADD_TITLE));
    assert!(named(&rt, "listbox", words::PROVIDERS));
    assert!(named(&rt, "listbox", words::OTHER_WAYS));
    assert_eq!(
        element(&rt, add::SEARCH).unwrap().label.as_deref(),
        Some(words::ADD_SEARCH)
    );
    text(&mut rt, "ChatGPT");
    wait(&mut rt, "ChatGPT is offered", |rt| {
        named(rt, "option", "ChatGPT, Browser")
    });
    assert!(named(&rt, "radiogroup", words::SIGN_IN_WITH));
    let mut reached = Vec::new();
    for _ in 0..12 {
        key(&mut rt, Key::Tab);
        reached.extend(focused(&rt));
    }
    for control in [
        "sign-ins-provider-clear",
        "sign-ins-use-browser",
        "sign-ins-use-code",
        add::CANCEL,
        add::CONTINUE,
        crate::dialog::CLOSE_BUTTON,
    ] {
        assert!(
            reached.iter().any(|key| key == control),
            "Tab never reached {control}: {reached:?}"
        );
    }
    assert!(
        reached.iter().all(|key| !key.ends_with("-pick")),
        "Tab stopped on a row of the list: {reached:?}"
    );
    assert!(writes().is_empty());
}

/// Each way the catalog adds an entry sends what was picked: a key, the
/// browser, a code, a key with its account, and a key that also serves
/// voice and media; and each step shows what to do next.
#[test]
fn each_way_to_add_sends_what_was_picked_and_shows_its_step() {
    // A key: the step asks for it, and Save the key sends it once.
    let mut rt = window();
    open(&mut rt);
    text(&mut rt, "DeepSeek");
    key(&mut rt, Key::Enter);
    assert_eq!(start_params()["id"], "apikey:deepseek");
    reply(&mut rt, last_start(), json!({"session":"key","mode":"key"}));
    wait(&mut rt, "the key field took the keyboard", |rt| {
        focused(rt).as_deref() == Some(session::SECRET)
    });
    assert!(shows(
        &rt,
        "The vault asks DeepSeek whether the key works before it saves it."
    ));
    rt.paste_content(ClipboardContent::new("sk-test"));
    rt.frame(0.);
    press(&mut rt, session::SUBMIT);
    assert_eq!(writes(), [WriteKind::Start, WriteKind::Complete]);
    event(
        &mut rt,
        json!({"event":"done","id":"new-key","identity":{},"notes":[]}),
    );
    wait(&mut rt, "the dialog closed once the key was saved", |rt| {
        !shown(rt)
    });

    // Only the explicit press opens a browser. Copying is independent.
    let mut rt = window();
    open(&mut rt);
    text(&mut rt, "ChatGPT");
    key(&mut rt, Key::Enter);
    assert_ne!(start_params()["device"], true);
    reply(
        &mut rt,
        last_start(),
        json!({"session":"web","mode":"loopback","url":"https://auth.example/"}),
    );
    wait(&mut rt, "the browser step", |rt| {
        shows(rt, "Sign in to ChatGPT")
    });
    assert!(rt.state.documents.outside.as_ref().unwrap().is_empty());
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    press(&mut rt, session::COPY_LINK);
    assert_eq!(clipboard.content().unwrap().text(), "https://auth.example/");
    assert!(rt.state.documents.outside.as_ref().unwrap().is_empty());
    press(&mut rt, session::PAGE);
    assert_eq!(rt.state.documents.outside.as_ref().unwrap().len(), 1);
    assert!(rect_of(&rt, session::SECRET).is_some());
    assert!(rect_of(&rt, session::PAGE).is_some());

    // A code: the step shows it, to copy.
    let mut rt = window();
    open(&mut rt);
    text(&mut rt, "ChatGPT");
    press(&mut rt, "sign-ins-use-code");
    press(&mut rt, add::CONTINUE);
    assert_eq!(start_params()["device"], true);
    reply(
        &mut rt,
        last_start(),
        json!({"session":"code","mode":"device","user_code":"WDJB-MJHT","url":"https://device.example/"}),
    );
    wait(&mut rt, "the code step", |rt| shows(rt, "WDJB-MJHT"));
    assert!(shows(&rt, "https://device.example/"));
    rt.use_clipboard(&clipboard);
    press(&mut rt, session::COPY_LINK);
    assert_eq!(
        clipboard.content().unwrap().text(),
        "https://device.example/"
    );
    press(&mut rt, session::COPY);
    assert_eq!(clipboard.content().unwrap().text(), "WDJB-MJHT");
    assert!(rt.state.documents.outside.as_ref().unwrap().is_empty());
    assert!(rect_of(&rt, session::COPY).is_some());

    // A key with its account.
    let mut rt = window();
    open(&mut rt);
    text(&mut rt, "Cloudflare");
    press(&mut rt, "sign-ins-account-id");
    text(&mut rt, " acct ");
    key(&mut rt, Key::Enter);
    assert_eq!(start_params()["account_id"], "acct");

    // A key that also serves voice and media.
    let mut rt = window();
    open(&mut rt);
    text(&mut rt, "OpenAI (API");
    wait(&mut rt, "the switch shows for OpenAI's key", |rt| {
        rect_of(rt, add::MEDIA).is_some()
    });
    press(&mut rt, add::MEDIA);
    press(&mut rt, add::CONTINUE);
    assert_eq!(start_params()["id"], "apikey:openai");
    assert_eq!(start_params()["media"], true);
    assert_eq!(writes(), [WriteKind::Start]);
}

/// The vault's recorded refusal of `login.start` under `code`, as the
/// route hands it over: wrapped in `{"result": …}`.
fn recorded_refusal(code: &str) -> Value {
    let sample: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/desktop-vault-actions-v1/desktop-vault-actions.json"
    ))
    .unwrap();
    sample["login_refusals"][code]["body"].clone()
}

/// How many lines on screen read exactly `words`.
fn lines_reading(rt: &Runtime<App>, words: &str) -> usize {
    rt.elements()
        .iter()
        .filter(|e| !e.exiting && e.text.as_deref() == Some(words))
        .count()
}

/// A sign-in the vault refuses as it starts says why in one line, not the
/// same sentence twice, and offers Try again beside Close.
#[test]
fn a_refused_start_says_why_in_one_line() {
    let mut rt = window();
    open(&mut rt);
    text(&mut rt, "DeepSeek");
    key(&mut rt, Key::Enter);
    reply(
        &mut rt,
        last_start(),
        recorded_refusal("login_session_limit"),
    );
    let refused = words::refusal(
        alfonso_core::wire::connectors::RefusalCode::LoginSessionLimit,
        "DeepSeek",
        None,
    );
    wait(&mut rt, "the refusal shows", |rt| shows(rt, &refused));
    assert_eq!(lines_reading(&rt, &refused), 1, "the refusal shows twice");
    assert!(shows(&rt, words::TRY_AGAIN));
    assert!(shows(&rt, words::CLOSE));
    assert_eq!(writes(), [WriteKind::Start]);
}

mod get_key;
mod google;
mod note;
mod program;
mod second_key;
mod warning;
