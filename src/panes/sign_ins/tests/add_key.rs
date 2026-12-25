//! The Add dialog for a catalog key that is several values, such as App
//! Store Connect's issuer, key id and private key: Continue opens the same
//! fields an install card's key form shows instead of starting a sign-in,
//! and only the form's own Add key sends, once, through the window's gate.
//! The vault's catalog row and replies are the recorded token-key samples,
//! the route is played back, and every value typed or chosen is made up.

use std::cell::RefCell;

use alfonso_core::gate::{Gate, Press};
use alfonso_core::sign_ins::state::{
    Effect, Input, Owner, ReadKind, WriteBody, WriteId, WriteKind,
};
use alfonso_core::wire::login::create::KeyText;
use rune::{Key, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::{App, TITLE, click, focused, key, rect_of, text, wait, window_of};
use crate::dialog::Dialog;
use crate::holder::pane_key;
use crate::panes::sign_ins::{
    add::{self, Pick},
    create,
    route::{self, Arrival},
    scenes,
};
use crate::screen_tests::window_draws::{in_window, two_windows};

/// Every write the route was handed, with its body as JSON, and every read.
/// A key's body is read here only to check the request: it holds made-up
/// values.
#[derive(Default)]
struct Recording {
    writes: Vec<(WriteId, WriteKind, Value)>,
    reads: Vec<ReadKind>,
    list: Option<alfonso_core::sign_ins::state::Read>,
}

thread_local! {
    static ROUTE: RefCell<Recording> = RefCell::new(Recording::default());
}

fn record(effect: Effect) {
    ROUTE.with_borrow_mut(|route| match effect {
        Effect::Write { id, kind, body } => {
            let bytes = match body {
                WriteBody::Plain((_, _, body)) => body,
                WriteBody::Secret((_, _, body)) => body.as_ref().to_vec(),
                WriteBody::Key((_, _, body)) => body.as_ref().to_vec(),
            };
            route
                .writes
                .push((id, kind, serde_json::from_slice(&bytes).unwrap()));
        }
        Effect::Read(read) => {
            if read.kind == ReadKind::List {
                route.list = Some(read.clone());
            }
            route.reads.push(read.kind);
        }
        _ => {}
    });
}

fn writes() -> Vec<(WriteId, WriteKind, Value)> {
    ROUTE.with_borrow(|route| route.writes.clone())
}

/// The vault's recorded token-key samples.
fn token_key() -> Value {
    serde_json::from_str(include_str!(
        "../../../../fixtures/token-key-v1/desktop-key.json"
    ))
    .unwrap()
}

/// The vault's recorded catalog, which offers the gateway form's choices,
/// with App Store Connect's row exactly as the token-key samples record it.
fn catalog() -> Value {
    let sample: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/vault-safety-settings-v1/vault-safety-settings.json"
    ))
    .unwrap();
    let mut catalog = sample["login.providers"]["automatic"]["reply"]["body"].clone();
    let row = token_key()["login.providers_row"].clone();
    let providers = catalog["result"]["providers"].as_array_mut().unwrap();
    providers.retain(|entry| entry["id"] != row["id"]);
    providers.push(row);
    catalog
}

/// Sign-ins & keys in a settled 980-by-640 window over `catalog`, with a
/// recorder in place of the vault.
fn window_with(catalog: Value) -> Runtime<App> {
    let mut rt = window_of((980., 640.));
    ROUTE.with_borrow_mut(|route| *route = Recording::default());
    rt.update(move |s, _| {
        support(s, true);
        s.show_view_keyed(TITLE);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.documents.outside = Some(Vec::new());
        let (vault, _) = scenes::inventory_with_catalog(Vec::new(), catalog);
        s.panes.sign_ins.vault = vault;
        s.panes.sign_ins.run_effect = Some(|_, effect, _| record(effect));
    });
    wait(&mut rt, "the inventory took focus", |rt| {
        focused(rt) == Some(pane_key(1))
    });
    rt
}

pub(super) fn window() -> Runtime<App> {
    window_with(catalog())
}

fn support(s: &mut App, enabled: bool) {
    let provides = if enabled {
        vec!["token-key-local-create/v1"]
    } else {
        Vec::new()
    };
    let catalog = serde_json::from_value(json!({"generation":3,"modules":[{
        "module_id":"claustrum", "roles":[], "control_ops":[], "ready":true,"nonce_verified":true,
        "capabilities":{"provides":provides, "requires":[],"must_never_reach":[]}
    }]}))
    .unwrap();
    s.data
        .apply_module_names(alfonso_core::wire::health::ModuleNames::from_catalog(
            &catalog,
        ));
    assert_eq!(s.data.module_names.local_token_keys(), enabled);
}

pub(super) fn local_row() -> Value {
    let mut row = token_key()["connectors.list_row"].clone();
    row["this_computer_only"] = json!(true);
    row
}

pub(super) fn listed(rt: &mut Runtime<App>, rows: Vec<Value>) {
    let read = ROUTE.with_borrow_mut(|r| r.list.take().unwrap());
    rt.update(move |s, tx| {
        route::apply(
            s,
            Arrival::Read(
                read,
                Ok(serde_json::to_vec(&json!({"result":{"rows":rows}})).unwrap()),
            ),
            tx,
        );
    });
    rt.frame(0.);
    rt.frame(0.);
}

#[test]
fn local_key_waits_for_support_and_never_downgrades_on_refusal() {
    let folder = Folder::new("support");
    let file = folder.file("made-up.p8", PEM.as_bytes());
    let mut rt = window();
    rt.update(|s, _| support(s, false));
    open_form(&mut rt);
    assert!(shows(&rt, "This computer only"));
    type_ids(&mut rt);
    choose(&mut rt, &file);
    assert!(!add_key_on(&rt));
    press(&mut rt, create::ADD);
    press(&mut rt, create::NAME_FIELD);
    key(&mut rt, Key::Enter);
    assert!(writes().is_empty());
    rt.update(|s, _| support(s, true));
    wait(&mut rt, "support enabled Add key", add_key_on);
    settle_clicks(&mut rt);
    press(&mut rt, create::ADD);
    let (id, request) = creates().remove(0);
    assert_eq!(request, sent(None));
    answer(&mut rt, id, Ok(recorded("unexpected_member")));
    assert!(dialog_shown(&rt));
    assert!(!add_key_on(&rt));
    assert_eq!(writes().len(), 1);
    assert_eq!(std::fs::read(file).unwrap(), PEM.as_bytes());
}

#[test]
fn only_an_explicit_opt_out_omits_the_local_key_field() {
    let folder = Folder::new("opt-out");
    let file = folder.file("made-up.p8", PEM.as_bytes());
    let mut rt = window();
    open_form(&mut rt);
    type_ids(&mut rt);
    choose(&mut rt, &file);
    wait(&mut rt, "the local button is enabled", add_key_on);
    press(&mut rt, create::NAME_FIELD);
    key(&mut rt, Key::Tab);
    assert_eq!(focused(&rt).as_deref(), Some(create::LOCAL_KEY));
    key(&mut rt, Key::Text(" ".into()));
    wait(&mut rt, "explicit shared choice", |rt| {
        element(rt, create::ADD_SHARED).is_some_and(|e| !e.disabled)
    });
    assert!(writes().is_empty());
    press(&mut rt, create::ADD_SHARED);
    let mut expected = sent(None);
    expected["params"]
        .as_object_mut()
        .unwrap()
        .remove("this_computer_only");
    let calls = creates();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].1, expected);
    answer(&mut rt, calls[0].0, Ok(recorded("create")));
    wait(&mut rt, "normal save closes the dialog", |rt| {
        !dialog_shown(rt)
    });
}

#[test]
fn local_key_success_needs_the_new_incarnation_and_positive_storage_mark() {
    let folder = Folder::new("inventory");
    let file = folder.file("made-up.p8", PEM.as_bytes());
    let good = local_row();
    let mut previous = good.clone();
    previous["incarnation"] = json!("previous");
    for (rows, confirmed) in [
        (vec![good.clone()], true),
        (vec![previous], false),
        (vec![token_key()["connectors.list_row"].clone()], false),
        (vec![good.clone(), good], false),
        (vec![], false),
    ] {
        let mut rt = window();
        open_form(&mut rt);
        type_ids(&mut rt);
        choose(&mut rt, &file);
        press(&mut rt, create::ADD);
        let (id, request) = creates().remove(0);
        assert_eq!(request, sent(None));
        answer(&mut rt, id, Ok(recorded("create")));
        assert!(dialog_shown(&rt) && !add_key_on(&rt));
        listed(&mut rt, rows);
        assert_eq!(dialog_shown(&rt), !confirmed);
        if !confirmed {
            assert!(shows(
                &rt,
                "The vault reported a save, but Alfonso couldn’t confirm that the key stayed on this computer only."
            ));
            assert!(!add_key_on(&rt));
            assert!(element(&rt, create::RETRY).is_none());
        }
        assert_eq!(writes().len(), 1);
    }
}

pub(super) fn press(rt: &mut Runtime<App>, control: &str) {
    wait(rt, control, |rt| rect_of(rt, control).is_some());
    let rect = rect_of(rt, control).unwrap();
    click(rt, rect);
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

/// Opens Add and picks App Store Connect by typing part of its name.
fn pick_store(rt: &mut Runtime<App>) {
    press(rt, "sign-ins-add");
    wait(rt, "the dialog opened on its search field", |rt| {
        focused(rt).as_deref() == Some(add::SEARCH)
    });
    text(rt, "App Store");
    wait(rt, "typing picked App Store Connect", |rt| {
        rt.state
            .panes
            .sign_ins
            .add
            .as_ref()
            .and_then(|picker| picker.entry.clone())
            == Some(Pick::Provider("tokenkey:appstoreconnect".into()))
    });
}

/// Continue on a catalog key of several values opens its fields in the
/// dialog. Nothing is sent: the vault takes such a key only through
/// `key.create`, and refuses `login.start` for it.
#[test]
fn continue_on_a_key_of_several_values_opens_its_form_and_sends_nothing() {
    let mut rt = window();
    pick_store(&mut rt);
    press(&mut rt, add::CONTINUE);
    rt.frame(0.);
    assert_eq!(
        writes()
            .iter()
            .map(|(_, kind, body)| (*kind, body["method"].clone()))
            .collect::<Vec<_>>(),
        [],
        "Continue sent a request"
    );
    wait(&mut rt, "the key's fields", |rt| {
        ["Issuer ID", "Key ID", "Private key (.p8)"]
            .iter()
            .all(|words| shows(rt, words))
    });
    // The dialog's own title, the vault's labels, the Name row and the
    // line under it.
    for words in [
        "Add a key for App Store Connect",
        alfonso_core::connect::CHOOSE_FILE,
        alfonso_core::sign_ins::gateway::NAME,
        alfonso_core::sign_ins::key_fields::NOTE,
        alfonso_core::connect::ADD,
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    assert!(!add_key_on(&rt), "Add key waits for every value");
    wait(&mut rt, "the first field took the keyboard", |rt| {
        focused(rt) == Some(create::value_key(0))
    });
    assert!(writes().is_empty());
}

/// Synthetic values only: made-up words in the text fields, and a made-up
/// file in a folder of the test's own.
const ISSUER: &str = "made-up-issuer";
const KEY_ID: &str = "MADEUP1234";
pub(super) const PEM: &str = "-----BEGIN PRIVATE KEY-----\nMADEUP\n-----END PRIVATE KEY-----\n";

fn add_key_on(rt: &Runtime<App>) -> bool {
    element(rt, create::ADD).is_some_and(|button| !button.disabled)
}

fn element(rt: &Runtime<App>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn dialog_shown(rt: &Runtime<App>) -> bool {
    matches!(
        rt.state.windows.first().dialog.as_ref(),
        Some(Dialog::AddSignIn(_))
    )
}

/// Lets a double click's time pass, so the next click on a control just
/// clicked is a press of its own.
fn settle_clicks(rt: &mut Runtime<App>) {
    rt.update(|s, _| s.gate_clock += 1.);
    rt.frame(1.);
}

/// A folder of the test's own for made-up files, removed when dropped.
pub(super) struct Folder(std::path::PathBuf);

impl Folder {
    pub(super) fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("add-key-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    pub(super) fn file(&self, name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

/// Picks App Store Connect and opens its form with Continue.
pub(super) fn open_form(rt: &mut Runtime<App>) {
    pick_store(rt);
    press(rt, add::CONTINUE);
    wait(rt, "the form took the keyboard", |rt| {
        focused(rt) == Some(create::value_key(0))
    });
}

/// Types the issuer and key id into their fields with the pointer.
pub(super) fn type_ids(rt: &mut Runtime<App>) {
    for (at, value) in [(0, ISSUER), (1, KEY_ID)] {
        press(rt, &create::value_key(at));
        wait(rt, "the field took the keyboard", |rt| {
            focused(rt) == Some(create::value_key(at))
        });
        text(rt, value);
    }
}

/// Choose file… with the pointer, answered with `path` by the system's
/// chooser.
pub(super) fn choose(rt: &mut Runtime<App>, path: &std::path::Path) {
    press(rt, &create::value_key(2));
    rt.frame(0.);
    assert!(rt.file_dialog().is_some(), "Choose file… opens the chooser");
    rt.resolve_file_dialog(Some(path.to_owned())).unwrap();
    rt.frame(0.);
    rt.frame(0.);
}

pub(super) fn creates() -> Vec<(WriteId, Value)> {
    writes()
        .into_iter()
        .filter(|(_, kind, _)| *kind == WriteKind::Create)
        .map(|(id, _, body)| (id, body))
        .collect()
}

pub(super) fn answer(rt: &mut Runtime<App>, id: WriteId, body: Result<Vec<u8>, CallError>) {
    rt.update(move |s, tx| {
        route::apply(s, Arrival::Write(id, WriteKind::Create, body), tx);
    });
    rt.frame(0.);
    rt.frame(0.);
}

pub(super) fn recorded(case: &str) -> Vec<u8> {
    serde_json::to_vec(&token_key()["key.create"][case]["body"]).unwrap()
}

fn sent(name: Option<&str>) -> Value {
    let mut params = json!({
        "provider": "appstoreconnect",
        "this_computer_only": true,
        "fields": {"issuer_id": ISSUER, "key_id": KEY_ID, "private_key": PEM},
    });
    if let Some(name) = name {
        params["label"] = json!(name);
    }
    json!({"method": "key.create", "params": params})
}

/// With the pointer: the values typed and chosen, a name, and Add key send
/// exactly one `key.create` with no card reference and no `replace`, and
/// nothing else is ever sent. The vault's answer closes the dialog and
/// reads the list again.
#[test]
fn add_key_by_pointer_sends_one_key_create_and_success_closes_the_dialog() {
    let folder = Folder::new("pointer");
    let file = folder.file("made-up.p8", PEM.as_bytes());
    let mut rt = window();
    open_form(&mut rt);
    type_ids(&mut rt);
    assert!(!add_key_on(&rt), "the file is still missing");
    choose(&mut rt, &file);
    wait(&mut rt, "the chosen file is named", |rt| {
        shows(rt, "made-up.p8")
    });
    assert!(add_key_on(&rt), "the name may be left out");
    press(&mut rt, create::NAME_FIELD);
    text(&mut rt, "work");
    assert!(add_key_on(&rt));
    assert!(writes().is_empty(), "filling the form sends nothing");
    press(&mut rt, create::ADD);
    rt.frame(0.);
    let sent_now = creates();
    assert_eq!(
        sent_now.iter().map(|(_, body)| body).collect::<Vec<_>>(),
        [&sent(Some("work"))]
    );
    assert_eq!(writes().len(), 1, "nothing but the one key.create");
    // The values left the form with the press.
    assert!(!shows(&rt, ISSUER) && !shows(&rt, "made-up.p8"));
    assert!(!add_key_on(&rt), "nothing more goes while it is on its way");
    let reads = ROUTE.with_borrow(|route| route.reads.len());
    answer(&mut rt, sent_now[0].0, Ok(recorded("create_labelled")));
    assert!(dialog_shown(&rt) && !add_key_on(&rt));
    let mut row = local_row();
    row["id"] = json!("tokenkey:appstoreconnect:work");
    row["label"] = json!("work");
    listed(&mut rt, vec![row]);
    wait(&mut rt, "the dialog closed", |rt| !dialog_shown(rt));
    assert!(rt.state.panes.sign_ins.create.is_none());
    assert!(rt.state.panes.sign_ins.add.is_none());
    assert_eq!(
        ROUTE.with_borrow(|route| route.reads[reads..].to_vec()),
        [ReadKind::List],
        "the list is read again"
    );
    assert_eq!(writes().len(), 1);
}

#[test]
fn a_bad_key_name_explains_the_edit_without_losing_the_other_fields() {
    let folder = Folder::new("name");
    let file = folder.file("made-up.p8", PEM.as_bytes());
    let mut rt = window();
    open_form(&mut rt);
    type_ids(&mut rt);
    choose(&mut rt, &file);
    wait(&mut rt, "the key is ready", add_key_on);
    press(&mut rt, create::NAME_FIELD);
    for (name, reason) in [
        (
            "Alfonso Crash Watcher",
            "Use a hyphen instead of a space in the name.",
        ),
        (
            "team/key",
            "Use only A–Z, a–z, 0–9, dots, hyphens and underscores in the name.",
        ),
        (&"a".repeat(65), "Use 64 characters or fewer for the name."),
    ] {
        text(&mut rt, name);
        assert!(!add_key_on(&rt));
        assert!(shows(&rt, reason), "missing explanation: {reason}");
        key(&mut rt, Key::Enter);
        assert!(writes().is_empty());
        for _ in name.chars() {
            key(&mut rt, Key::Backspace);
        }
        assert!(!shows(&rt, reason));
        assert!(add_key_on(&rt));
    }
    text(&mut rt, "Alfonso-Crash-Watcher");
    key(&mut rt, Key::Enter);
    let recorded = creates();
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].1, sent(Some("Alfonso-Crash-Watcher")));
}

/// With the keyboard alone: Return continues from the search, Tab walks
/// the fields, Return on Choose file… opens the chooser, and Return in a
/// field of the complete form presses Add key, once. A held Return that
/// repeats sends nothing more.
#[test]
fn add_key_by_keyboard_reaches_every_field_and_sends_once() {
    let folder = Folder::new("keyboard");
    let file = folder.file("made-up.p8", PEM.as_bytes());
    let mut rt = window();
    pick_store(&mut rt);
    key(&mut rt, Key::Enter);
    wait(&mut rt, "Return opened the form", |rt| {
        focused(rt) == Some(create::value_key(0))
    });
    assert!(writes().is_empty());
    text(&mut rt, ISSUER);
    key(&mut rt, Key::Tab);
    assert_eq!(focused(&rt), Some(create::value_key(1)));
    text(&mut rt, KEY_ID);
    key(&mut rt, Key::Tab);
    assert_eq!(focused(&rt), Some(create::value_key(2)));
    key(&mut rt, Key::Enter);
    rt.frame(0.);
    assert!(
        rt.file_dialog().is_some(),
        "Return on Choose file… opens it"
    );
    rt.resolve_file_dialog(Some(file.clone())).unwrap();
    rt.frame(0.);
    wait(&mut rt, "the chosen file is named", |rt| {
        shows(rt, "made-up.p8")
    });
    key(&mut rt, Key::Tab);
    assert_eq!(focused(&rt).as_deref(), Some(create::NAME_FIELD));
    // A name the vault doesn't keep keys under holds Add key back.
    text(&mut rt, "my key");
    assert!(!add_key_on(&rt));
    key(&mut rt, Key::Enter);
    assert!(writes().is_empty(), "Return with a bad name sends nothing");
    for _ in 0.."my key".len() {
        key(&mut rt, Key::Backspace);
    }
    assert!(add_key_on(&rt), "an empty name is no name");
    rt.repeat_key(rune::KeyEvent {
        key: Key::Enter,
        mods: rune::Mods::default(),
    });
    rt.frame(0.);
    assert!(writes().is_empty(), "a repeating Return sends nothing");
    key(&mut rt, Key::Enter);
    assert_eq!(
        creates()
            .into_iter()
            .map(|(_, body)| body)
            .collect::<Vec<_>>(),
        [sent(None)]
    );
    key(&mut rt, Key::Enter);
    assert_eq!(writes().len(), 1, "Return again sends nothing more");
}

/// The vault refuses: a name it already has is never replaced, and a value
/// it refuses is named by its label. The form stays, and nothing is sent
/// again until the person presses Add key again.
#[test]
fn a_refused_key_stays_in_the_form_and_nothing_is_sent_again() {
    let folder = Folder::new("refused");
    let file = folder.file("made-up.p8", PEM.as_bytes());
    let mut rt = window();
    open_form(&mut rt);
    type_ids(&mut rt);
    choose(&mut rt, &file);
    press(&mut rt, create::NAME_FIELD);
    text(&mut rt, "work");
    press(&mut rt, create::ADD);
    rt.frame(0.);
    let (id, _) = creates().remove(0);
    answer(&mut rt, id, Ok(recorded("exists")));
    wait(&mut rt, "the refusal is shown", |rt| {
        shows(
            rt,
            "The vault already has a key with this name. Type a different name.",
        )
    });
    assert!(dialog_shown(&rt), "the form stays");
    assert_eq!(writes().len(), 1, "nothing is sent again by itself");
    // Filled again, a press sends one more, which the vault refuses for
    // its private key.
    type_ids(&mut rt);
    choose(&mut rt, &file);
    settle_clicks(&mut rt);
    press(&mut rt, create::ADD);
    rt.frame(0.);
    let all = creates();
    assert_eq!(all.len(), 2);
    assert_eq!(all[1].1, sent(Some("work")));
    answer(&mut rt, all[1].0, Ok(recorded("invalid_pem")));
    wait(&mut rt, "the refused value is named", |rt| {
        shows(
            rt,
            "The vault didn’t accept the Private key (.p8). Check it and try again.",
        )
    });
    assert_eq!(writes().len(), 2);
}

/// A lost answer offers Try again, which sends the same request once on a
/// press, never by itself.
#[test]
fn a_lost_answer_is_tried_again_only_on_a_press_and_unchanged() {
    let folder = Folder::new("lost");
    let file = folder.file("made-up.p8", PEM.as_bytes());
    let mut rt = window();
    open_form(&mut rt);
    type_ids(&mut rt);
    choose(&mut rt, &file);
    press(&mut rt, create::ADD);
    rt.frame(0.);
    let (id, first) = creates().remove(0);
    answer(
        &mut rt,
        id,
        Err(CallError::OutcomeUnknown("lost reply".into())),
    );
    wait(&mut rt, "Try again is offered", |rt| {
        shows(rt, alfonso_core::sign_ins::words::TRY_AGAIN)
    });
    for _ in 0..5 {
        rt.frame(1.);
    }
    assert_eq!(writes().len(), 1, "nothing goes by itself");
    assert_eq!(first, sent(None));
    rt.update(|s, _| support(s, false));
    rt.frame(0.);
    assert!(element(&rt, create::RETRY).unwrap().disabled);
    press(&mut rt, create::RETRY);
    assert_eq!(writes().len(), 1);
    rt.update(|s, _| support(s, true));
    rt.frame(0.);
    settle_clicks(&mut rt);
    press(&mut rt, create::RETRY);
    rt.frame(0.);
    let all = creates();
    assert_eq!(all.len(), 2);
    assert_eq!(all[1].1, first, "Try again sends the same request");
}

/// An answer that comes after Back, Cancel or a new opening of the form is
/// shown nowhere, and opens nothing; a chooser's answer that comes after
/// the form closed, or after Back and Continue opened it again, fills
/// nothing.
#[test]
fn late_answers_and_a_delayed_chooser_land_in_no_later_form() {
    let folder = Folder::new("late");
    let file = folder.file("made-up.p8", PEM.as_bytes());
    for leave in [add::BACK, add::CANCEL] {
        ROUTE.with_borrow_mut(|route| *route = Recording::default());
        let mut rt = window();
        open_form(&mut rt);
        type_ids(&mut rt);
        choose(&mut rt, &file);
        press(&mut rt, create::ADD);
        rt.frame(0.);
        let (id, _) = creates().remove(0);
        press(&mut rt, leave);
        rt.frame(0.);
        answer(&mut rt, id, Ok(recorded("exists")));
        assert!(
            !shows(
                &rt,
                "The vault already has a key with this name. Type a different name."
            ),
            "{leave}"
        );
        assert!(
            rt.state.panes.sign_ins.vault.creation().is_none(),
            "{leave}"
        );
        if leave == add::BACK {
            // Continue opens a fresh form, which holds nothing of the last.
            press(&mut rt, add::CONTINUE);
            wait(&mut rt, "the form opened again", |rt| {
                focused(rt) == Some(create::value_key(0))
            });
            assert!(!shows(&rt, ISSUER) && !add_key_on(&rt));
        } else {
            assert!(!dialog_shown(&rt));
        }
        assert_eq!(writes().len(), 1, "{leave}");
    }

    // The chooser opened, then Back and Continue opened the form again:
    // the earlier chooser's answer fills nothing in the new form.
    ROUTE.with_borrow_mut(|route| *route = Recording::default());
    let mut rt = window();
    open_form(&mut rt);
    press(&mut rt, &create::value_key(2));
    rt.frame(0.);
    assert!(rt.file_dialog().is_some());
    press(&mut rt, add::BACK);
    press(&mut rt, add::CONTINUE);
    wait(&mut rt, "the form opened again", |rt| {
        focused(rt) == Some(create::value_key(0))
    });
    rt.resolve_file_dialog(Some(file.clone())).unwrap();
    rt.frame(0.);
    rt.frame(0.);
    assert!(
        !shows(&rt, "made-up.p8"),
        "the earlier chooser filled nothing"
    );
    // Nor does an answer for the form while the window shows no dialog.
    rt.update(crate::dialog::close);
    rt.frame(0.);
    let window = rt.state.windows.ids()[0];
    let path = file.clone();
    let mut filled = true;
    rt.update(|s, _| filled = create::chosen_file(s, window, 2, 2, &path));
    assert!(!filled);
    assert!(writes().is_empty());
}

/// A file that is too large, a folder, or bytes that aren't text are never
/// kept: the form says a file is too large, and keeps nothing either way.
#[test]
fn a_large_or_non_text_file_is_not_kept() {
    let folder = Folder::new("files");
    let large = folder.file("large.p8", &[b'a'; 4097]);
    let binary = folder.file("binary.p8", &[0x2d, 0xff, 0xfe, 0x2d]);
    let good = folder.file("made-up.p8", PEM.as_bytes());
    let mut rt = window();
    open_form(&mut rt);
    type_ids(&mut rt);
    choose(&mut rt, &large);
    wait(&mut rt, "the size is named", |rt| {
        shows(rt, "This file is larger than 4 KB.")
    });
    assert!(!add_key_on(&rt));
    settle_clicks(&mut rt);
    choose(&mut rt, &good);
    wait(&mut rt, "the good file is named", |rt| {
        shows(rt, "made-up.p8")
    });
    assert!(add_key_on(&rt));
    for refused in [&binary, &folder.0] {
        settle_clicks(&mut rt);
        choose(&mut rt, refused);
        assert!(!shows(&rt, "made-up.p8"), "the last file was let go");
        assert!(!add_key_on(&rt), "{refused:?} was kept");
    }
    assert!(writes().is_empty());
}

/// A field list the form can't fill in (here, a kind this app doesn't
/// know) offers no Continue, and nothing falls back to a sign-in.
#[test]
fn an_entry_with_fields_the_form_cant_fill_offers_nothing() {
    let mut catalog = catalog();
    let store = catalog["result"]["providers"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|entry| entry["id"] == "tokenkey:appstoreconnect")
        .unwrap();
    store["fields"][1]["kind"] = json!("secret");
    let mut rt = window_with(catalog);
    pick_store(&mut rt);
    assert!(
        element(&rt, add::CONTINUE).is_some_and(|button| button.disabled),
        "Continue is off"
    );
    press(&mut rt, add::CONTINUE);
    key(&mut rt, Key::Enter);
    rt.frame(0.);
    assert!(rt.state.panes.sign_ins.create.is_none());
    assert!(writes().is_empty());
}

/// A window that only looks opens the form but sends nothing and opens no
/// chooser.
#[test]
fn a_look_only_window_sends_nothing_and_opens_no_chooser() {
    let folder = Folder::new("look");
    let file = folder.file("made-up.p8", PEM.as_bytes());
    let mut rt = window();
    open_form(&mut rt);
    type_ids(&mut rt);
    choose(&mut rt, &file);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    settle_clicks(&mut rt);
    press(&mut rt, &create::value_key(2));
    rt.frame(0.);
    assert!(rt.file_dialog().is_none(), "no chooser opens");
    press(&mut rt, create::ADD);
    rt.frame(0.);
    assert!(writes().is_empty());
}

/// The window that holds the dialog is the only one whose presses and
/// chooser answers reach the form.
#[test]
fn another_windows_press_or_chooser_answer_reaches_nothing() {
    let folder = Folder::new("windows");
    let file = folder.file("made-up.p8", PEM.as_bytes());
    let (mut rt, b) = two_windows();
    ROUTE.with_borrow_mut(|route| *route = Recording::default());
    rt.update(|s, tx| {
        s.open_view_keyed(TITLE, tx);
        let (vault, _) = scenes::inventory_with_catalog(Vec::new(), catalog());
        s.panes.sign_ins.vault = vault;
        s.panes.sign_ins.run_effect = Some(|_, effect, _| record(effect));
    });
    in_window(&mut rt, &b, |s, tx| s.open_view_keyed(TITLE, tx));
    crate::screen_tests::settle(&mut rt, 2);
    rt.update(add::open);
    rt.update(|s, tx| {
        if let Some(picker) = s.panes.sign_ins.add.as_mut() {
            picker.entry = Some(Pick::Provider("tokenkey:appstoreconnect".into()));
        }
        create::open_fields(s, "tokenkey:appstoreconnect", false, tx);
    });
    crate::screen_tests::settle(&mut rt, 2);
    assert!(rt.state.panes.sign_ins.create.is_some());
    let other = rt.state.windows.id_of(Some(b.as_str()));
    let path = file.clone();
    let mut filled = true;
    in_window(&mut rt, &b, |s, _| {
        filled = create::chosen_file(s, other, 1, 2, &path);
    });
    assert!(!filled, "a window without the dialog filled the form");
    in_window(&mut rt, &b, create::press);
    assert!(writes().is_empty());
}

/// A single key and a browser sign-in still start their sign-ins, exactly
/// as before, beside App Store Connect's form.
#[test]
fn single_keys_and_browser_sign_ins_still_start_their_sign_ins() {
    for (search, id, params) in [
        (
            "DeepSeek",
            "apikey:deepseek",
            json!({"provider": "deepseek", "id": "apikey:deepseek", "replace": false}),
        ),
        (
            "Linear",
            "oauth:linear",
            json!({"provider": "linear", "id": "oauth:linear", "replace": false}),
        ),
    ] {
        ROUTE.with_borrow_mut(|route| *route = Recording::default());
        let mut rt = window();
        press(&mut rt, "sign-ins-add");
        wait(&mut rt, "the dialog opened", |rt| {
            focused(rt).as_deref() == Some(add::SEARCH)
        });
        text(&mut rt, search);
        wait(&mut rt, "typing picked the entry", |rt| {
            rt.state
                .panes
                .sign_ins
                .add
                .as_ref()
                .and_then(|picker| picker.entry.clone())
                == Some(Pick::Provider(id.into()))
        });
        key(&mut rt, Key::Enter);
        rt.frame(0.);
        assert_eq!(
            writes()
                .into_iter()
                .map(|(_, kind, body)| (kind, body))
                .collect::<Vec<_>>(),
            [(
                WriteKind::Start,
                json!({"method": "login.start", "params": params})
            )],
            "{search}"
        );
        assert!(rt.state.panes.sign_ins.create.is_none(), "{search}");
    }
}

/// Each control of the form says what it is, and no spoken label holds a
/// value typed or read.
#[test]
fn each_control_says_what_it_is_and_no_label_holds_a_value() {
    let folder = Folder::new("labels");
    let file = folder.file("made-up.p8", PEM.as_bytes());
    let mut rt = window();
    open_form(&mut rt);
    type_ids(&mut rt);
    choose(&mut rt, &file);
    let spoken = |rt: &Runtime<App>, key: &str| element(rt, key).and_then(|e| e.label);
    assert_eq!(
        spoken(&rt, &create::value_key(0)).as_deref(),
        Some("Issuer ID")
    );
    assert_eq!(
        spoken(&rt, &create::value_key(1)).as_deref(),
        Some("Key ID")
    );
    assert_eq!(
        spoken(&rt, &create::value_key(2)).as_deref(),
        Some("Private key (.p8): Choose file…")
    );
    assert_eq!(
        spoken(&rt, create::NAME_FIELD).as_deref(),
        Some(alfonso_core::sign_ins::gateway::NAME)
    );
    assert!(
        rt.elements().iter().all(|e| e
            .label
            .as_deref()
            .is_none_or(|label| !label.contains(ISSUER)
                && !label.contains(KEY_ID)
                && !label.contains("MADEUP\n"))),
        "a spoken label holds a value"
    );
}

/// The install card's form for App Store Connect under `install-card:01`,
/// as the vault knows the writes it makes.
const CARD: Owner<'static> = Owner::Card {
    provider: "appstoreconnect",
    connect_ref: "install-card:01",
};

/// Puts an install card's write for App Store Connect in the vault, as if
/// the card's Add key had sent it, with its answer lost. The write goes to
/// the recorder, made-up values only; the card itself isn't drawn here.
fn card_write_lost(rt: &mut Runtime<App>) {
    rt.update(|s, tx| {
        let now = crate::gate::now(s);
        let mut gate = Gate::settled(now);
        let effect = s
            .panes
            .sign_ins
            .vault
            .create_fields(
                "appstoreconnect",
                "install-card:01",
                "",
                Vec::new(),
                false,
                || vec![("issuer_id".into(), KeyText::new(ISSUER.into()))],
                Input {
                    gate: &mut gate,
                    press: Press::Direct,
                    now,
                },
            )
            .expect("the card's write goes");
        record(effect);
        let (id, _, _) = writes().pop().unwrap();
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
    rt.frame(0.);
}

fn card_write_held(rt: &Runtime<App>) -> bool {
    rt.state
        .panes
        .sign_ins
        .vault
        .creation_of(CARD)
        .is_some_and(|creation| creation.lost())
}

/// An install card's write whose answer was lost belongs to the card. None
/// of the Add dialog's forms tries it again or lets it go: not when one
/// opens, not on its primary button's press, not on Back, not when the
/// dialog closes. Each press here is the press the button's handler makes,
/// called as a key press would call it, so it passes the gate; the last
/// one shows such a press does send the dialog's own lost write again.
#[test]
fn the_dialogs_forms_never_try_again_or_let_go_a_cards_lost_write() {
    let folder = Folder::new("owners");
    let file = folder.file("made-up.p8", PEM.as_bytes());
    let mut rt = window();
    card_write_lost(&mut rt);
    assert_eq!(writes().len(), 1);
    press(&mut rt, "sign-ins-add");
    wait(&mut rt, "the dialog opened", dialog_shown);
    let opens: [fn(&mut App, &mut rune::Tx); 3] =
        [create::open_gateway, create::open_plain, |s, tx| {
            create::open_fields(s, "tokenkey:appstoreconnect", false, tx)
        }];
    for open in opens {
        rt.update(open);
        rt.frame(0.);
        assert!(rt.state.panes.sign_ins.create.is_some());
        assert!(
            card_write_held(&rt),
            "opening a form let the card's write go"
        );
        assert!(
            !add_key_on(&rt),
            "the card's write holds the vault's one write"
        );
        rt.update(create::press);
        assert_eq!(
            writes().len(),
            1,
            "a form of the dialog tried the card's write again"
        );
        settle_clicks(&mut rt);
        press(&mut rt, add::BACK);
        wait(&mut rt, "Back showed the list", |rt| {
            rt.state.panes.sign_ins.create.is_none()
        });
        assert!(card_write_held(&rt), "Back let the card's write go");
    }
    rt.update(crate::dialog::close);
    rt.frame(0.);
    assert!(
        card_write_held(&rt),
        "closing the dialog let the card's write go"
    );
    assert_eq!(writes().len(), 1);

    // The card lets its own write go; the dialog's form then sends and,
    // its answer lost, tries its own write again on the same press.
    rt.update(|s, _| s.panes.sign_ins.vault.drop_creation_of(CARD));
    open_form(&mut rt);
    type_ids(&mut rt);
    choose(&mut rt, &file);
    press(&mut rt, create::ADD);
    rt.frame(0.);
    let (id, first) = creates().pop().unwrap();
    answer(
        &mut rt,
        id,
        Err(CallError::OutcomeUnknown("lost reply".into())),
    );
    rt.update(create::press);
    let all = creates();
    assert_eq!(all.len(), 3);
    assert_eq!(all[2].1, first, "the form's own write went again");
}

/// A form replaced by a new opening before its press acts, as a press
/// drawn for the earlier one lands after Back and Continue: the new form's
/// press never tries the earlier form's lost write again, and the earlier
/// write stays the earlier form's.
#[test]
fn a_press_for_a_replaced_form_never_tries_the_earlier_forms_write_again() {
    let folder = Folder::new("replaced");
    let file = folder.file("made-up.p8", PEM.as_bytes());
    let mut rt = window();
    open_form(&mut rt);
    type_ids(&mut rt);
    choose(&mut rt, &file);
    press(&mut rt, create::ADD);
    rt.frame(0.);
    let (id, _) = creates().pop().unwrap();
    answer(
        &mut rt,
        id,
        Err(CallError::OutcomeUnknown("lost reply".into())),
    );
    assert!(shows(&rt, alfonso_core::sign_ins::words::TRY_AGAIN));
    rt.update(|s, tx| create::open_fields(s, "tokenkey:appstoreconnect", false, tx));
    rt.update(create::press);
    assert_eq!(
        creates().len(),
        1,
        "the new form tried the earlier write again"
    );
    let earlier = rt
        .state
        .panes
        .sign_ins
        .vault
        .creation()
        .and_then(|creation| creation.added_from());
    assert_eq!(earlier, Some(1), "the earlier form's write stays its own");
}
