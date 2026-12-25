//! Google's two browser sign-ins, Antigravity and Gemini, driven through
//! the Add dialog and a row's Sign in again over the vault's recorded
//! replies (`fixtures/login-google-v1`). Each Google client signs in
//! through one fixed port on this computer, which the vault may find busy;
//! the callback address pasted from the browser completes a sign-in too.
//! A second Antigravity account signs in under a name of its own.

use alfonso_core::sign_ins::key_name::{self, Kind};
use alfonso_core::wire::connectors::RefusalCode;

use super::*;

/// The vault's recorded Google sign-ins.
pub(super) fn sample() -> Value {
    serde_json::from_str(include_str!(
        "../../../../../fixtures/login-google-v1/desktop.json"
    ))
    .unwrap()
}

/// The vault's recorded catalog at the setting that doesn't ask whether a
/// new key also serves voice and media. It lists Google's two rows exactly
/// as the Google sign-in samples record them.
fn catalog() -> Value {
    let sample: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/vault-safety-settings-v1/vault-safety-settings.json"
    ))
    .unwrap();
    let catalog = sample["login.providers"]["automatic"]["reply"]["body"].clone();
    let providers = catalog["result"]["providers"].as_array().unwrap();
    for row in self::sample()["login_providers_rows"].as_array().unwrap() {
        let listed: Vec<_> = providers
            .iter()
            .filter(|entry| entry["id"] == row["id"])
            .collect();
        assert_eq!(listed, [row], "the catalog's {} row", row["id"]);
    }
    catalog
}

pub(super) const ANTIGRAVITY: &str = "antigravity:google";
const GEMINI: &str = "oauth:google";

thread_local! {
    /// Each sealed `login.complete` body sent, as the vault would read it.
    static SEALED: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
}

/// Records `effect` as the Add dialog's tests do, keeping a sealed
/// `login.complete` body readable as well, so a test can see the callback
/// address a press sent.
fn record_sealed(effect: Effect) {
    if let Effect::Write {
        body: WriteBody::Secret((_, _, sealed)),
        ..
    } = &effect
    {
        let sent = serde_json::from_slice(sealed.as_ref()).unwrap();
        SEALED.with_borrow_mut(|bodies| bodies.push(sent));
    }
    record(effect);
}

/// Sign-ins & keys over `rows` and the catalog with Google's rows, every
/// write recorded, sealed bodies included.
pub(super) fn google_window(rows: Vec<Value>) -> Runtime<App> {
    let mut rt = window_of_rows(rows, catalog());
    SEALED.with_borrow_mut(Vec::clear);
    rt.update(|s, _| {
        s.panes.sign_ins.run_effect = Some(|_, effect, _| record_sealed(effect));
    });
    rt
}

/// The row that picks the catalog entry `id`.
fn pick_key(id: &str) -> String {
    format!("sign-ins-provider-{id}-pick")
}

/// Types `query` into the Add dialog's empty search field and waits for
/// the entry `id` to be offered, then presses it.
pub(super) fn find_and_pick(rt: &mut Runtime<App>, query: &str, id: &str) {
    text(rt, query);
    let row = pick_key(id);
    wait(rt, "the search offered the entry", |rt| {
        rect_of(rt, &row).is_some()
    });
    press(rt, &row);
    let id = id.to_owned();
    wait(rt, "the entry was picked", move |rt| {
        picked(rt) == provider(&id)
    });
}

/// The answer to the last `login.complete` sent, as the route hands it
/// over.
fn complete_reply(rt: &mut Runtime<App>, payload: Value) {
    let id = ROUTE.with_borrow(|route| {
        route
            .writes
            .iter()
            .rfind(|(_, kind, _)| *kind == WriteKind::Complete)
            .unwrap()
            .0
    });
    rt.update(move |s, tx| {
        route::apply(
            s,
            Arrival::Write(
                id,
                WriteKind::Complete,
                Ok(serde_json::to_vec(&payload).unwrap()),
            ),
            tx,
        );
    });
    rt.frame(0.);
}

/// Plays the recorded watch frames that carry an event.
pub(super) fn watch(rt: &mut Runtime<App>, frames: &Value) {
    for frame in frames.as_array().unwrap() {
        if frame["frame"] == "StreamData" {
            event(rt, frame["body"].clone());
        }
    }
}

/// Both Google rows the vault serves stand in Add's list, each worded as
/// a browser sign-in, and a search for "ant" finds Antigravity.
#[test]
fn both_google_sign_ins_are_listed_and_ant_finds_antigravity() {
    let mut rt = google_window(place_rows());
    open(&mut rt);
    let option = |rt: &Runtime<App>, id: &str| element(rt, &pick_key(id)).and_then(|e| e.label);

    text(&mut rt, "ant");
    wait(&mut rt, "the search found Antigravity", |rt| {
        rect_of(rt, &pick_key(ANTIGRAVITY)).is_some()
    });
    assert_eq!(
        option(&rt, ANTIGRAVITY).as_deref(),
        Some("Antigravity, Browser")
    );
    assert!(rect_of(&rt, &pick_key(GEMINI)).is_none());

    press(&mut rt, "sign-ins-provider-clear");
    text(&mut rt, "Gemini");
    wait(&mut rt, "the search found Gemini", |rt| {
        rect_of(rt, &pick_key(GEMINI)).is_some()
    });
    assert_eq!(option(&rt, GEMINI).as_deref(), Some("Gemini, Browser"));
    assert_eq!(picked(&rt), provider(GEMINI));
    assert!(
        rect_of(&rt, "sign-ins-use-code").is_none(),
        "a code was offered where the vault offers only the browser"
    );
    assert!(
        rect_of(&rt, add::NAME_FIELD).is_none(),
        "a browser sign-in showed the key's Name field"
    );
    assert!(writes().is_empty());
}

/// Antigravity picked from the list starts once with its catalog id; the
/// browser step shows, and the vault's report that the browser finished
/// at this computer's port closes the dialog. Gemini goes the same way.
#[test]
fn a_google_sign_in_starts_and_its_watch_closes_the_dialog() {
    let sample = sample();
    for (id, provider, query, recorded, name) in [
        (
            ANTIGRAVITY,
            "antigravity",
            "ant",
            &sample["antigravity"],
            "Antigravity",
        ),
        (GEMINI, "google", "Gemini", &sample["gemini"], "Gemini"),
    ] {
        let first = &recorded["first_sign_in"];
        let mut rt = google_window(place_rows());
        open(&mut rt);
        find_and_pick(&mut rt, query, id);
        press(&mut rt, add::CONTINUE);
        assert_eq!(
            start_params(),
            json!({"provider": provider, "id": id, "replace": false})
        );
        reply(&mut rt, last_start(), first["start"]["body"].clone());
        let title = words::add_step_title(false, name);
        wait(&mut rt, "the browser step", |rt| shows(rt, &title));
        assert!(rect_of(&rt, session::PAGE).is_some());
        assert!(rect_of(&rt, session::SECRET).is_some());
        watch(&mut rt, &first["watch"]);
        wait(&mut rt, "the dialog closed once signed in", |rt| !shown(rt));
        assert!(rt.state.panes.sign_ins.vault.panel().is_none());
        assert_eq!(writes(), [WriteKind::Start], "{name}");
    }
}

/// The callback address pasted from the browser completes Antigravity's
/// sign-in: the press sends it, sealed, with the session the vault gave,
/// once; the vault's answer and its watch close the dialog.
#[test]
fn a_pasted_callback_completes_the_antigravity_sign_in() {
    let first = &sample()["antigravity"]["first_sign_in"];
    let mut rt = google_window(place_rows());
    open(&mut rt);
    find_and_pick(&mut rt, "ant", ANTIGRAVITY);
    press(&mut rt, add::CONTINUE);
    reply(&mut rt, last_start(), first["start"]["body"].clone());
    press(&mut rt, session::SECRET);
    wait(&mut rt, "the callback field took the keyboard", |rt| {
        focused(rt).as_deref() == Some(session::SECRET)
    });
    let callback =
        "http://127.0.0.1:51121/callback?code=fixture-code&state=00000000000000000000000000000000";
    rt.paste_content(ClipboardContent::new(callback));
    rt.frame(0.);
    press(&mut rt, session::SUBMIT);
    assert_eq!(writes(), [WriteKind::Start, WriteKind::Complete]);
    let session = first["start"]["body"]["result"]["session"].clone();
    assert_eq!(
        SEALED.with_borrow(Clone::clone),
        [json!({"method": "login.complete", "params": {"session": session, "callback": callback}})]
    );
    assert!(rt.state.panes.sign_ins.secret.empty(), "the address stayed");
    complete_reply(&mut rt, first["complete"]["body"].clone());
    watch(&mut rt, &first["watch"]);
    wait(&mut rt, "the dialog closed once signed in", |rt| !shown(rt));
    assert_eq!(writes(), [WriteKind::Start, WriteKind::Complete]);
}

/// A port the vault finds busy says the sentence the app already has for
/// it, once, with Try again; nothing is sent again on its own.
#[test]
fn a_busy_login_port_says_its_sentence_once() {
    let sample = sample();
    for (id, query, refusal) in [
        (ANTIGRAVITY, "ant", "start_port_busy_antigravity"),
        (GEMINI, "Gemini", "start_port_busy_google"),
    ] {
        let mut rt = google_window(place_rows());
        open(&mut rt);
        find_and_pick(&mut rt, query, id);
        press(&mut rt, add::CONTINUE);
        reply(
            &mut rt,
            last_start(),
            sample["refusals"][refusal]["body"].clone(),
        );
        let busy = words::refusal(RefusalCode::LoginPortBusy, "", None);
        wait(&mut rt, "the busy port's sentence shows", |rt| {
            shows(rt, &busy)
        });
        assert_eq!(lines_reading(&rt, &busy), 1, "{refusal}");
        assert!(shows(&rt, words::TRY_AGAIN));
        assert_eq!(writes(), [WriteKind::Start], "{refusal}");
    }
}

/// Sign in again on an Antigravity row the vault holds sends only its id
/// and `replace`; the browser finishing at this computer's port ends the
/// sign-in with nothing else sent.
#[test]
fn sign_in_again_on_an_antigravity_row_sends_its_id_with_replace() {
    let again = &sample()["antigravity"]["sign_in_again_by_id"];
    let mut rows = place_rows();
    rows.push(scenes::connector(
        ANTIGRAVITY,
        "Antigravity",
        "ai_models",
        "needs_sign_in",
        Some("google"),
        false,
    ));
    let mut rt = google_window(rows);
    let row = row_key(1, super::super::Section::AiModels, ANTIGRAVITY);
    press(&mut rt, &format!("{row}-sign-in-again"));
    assert_eq!(start_params(), json!({"id": ANTIGRAVITY, "replace": true}));
    reply(&mut rt, last_start(), again["start"]["body"].clone());
    wait(&mut rt, "the browser step shows on the row", |rt| {
        rect_of(rt, session::PAGE).is_some()
    });
    watch(&mut rt, &again["watch"]);
    wait(&mut rt, "the sign-in ended", |rt| {
        rt.state.panes.sign_ins.vault.panel().is_none()
    });
    assert_eq!(writes(), [WriteKind::Start]);
    assert!(SEALED.with_borrow(Vec::is_empty));
}

/// The place's rows with a first Antigravity account added to them, made
/// the way the vault lists a signed-in account.
fn with_antigravity_account() -> Vec<Value> {
    let mut rows = place_rows();
    rows.push(scenes::connector(
        ANTIGRAVITY,
        "Antigravity",
        "ai_models",
        "ok",
        Some("google"),
        false,
    ));
    rows
}

/// The Name field's text.
fn name_typed(rt: &Runtime<App>) -> String {
    let picker = rt.state.panes.sign_ins.add.as_ref().unwrap();
    picker.name.text.clone()
}

/// The line under the Name field while the vault holds an Antigravity
/// account, naming the service as the list does.
fn account_caption(rt: &Runtime<App>) -> String {
    let vault = &rt.state.panes.sign_ins.vault;
    let entry = vault
        .providers()
        .unwrap()
        .iter()
        .find(|entry| entry.id == ANTIGRAVITY)
        .unwrap();
    key_name::caption(
        Kind::Account,
        vault
            .catalog_name(&entry.provider)
            .unwrap_or(&entry.display_name),
    )
}

/// With no Antigravity account in the vault's list, Antigravity shows no
/// Name field. With one, the field starts with `account-2` and says why in
/// one line, and Continue starts the second account under that name, once,
/// with nothing else; Gemini, Google's other sign-in, still shows none.
#[test]
fn a_second_antigravity_account_starts_under_account_2() {
    let mut rt = google_window(place_rows());
    open(&mut rt);
    find_and_pick(&mut rt, "ant", ANTIGRAVITY);
    assert!(
        rect_of(&rt, add::NAME_FIELD).is_none(),
        "a first account asked for a name"
    );

    let mut rt = google_window(with_antigravity_account());
    open(&mut rt);
    find_and_pick(&mut rt, "Gemini", GEMINI);
    assert!(
        rect_of(&rt, add::NAME_FIELD).is_none(),
        "Gemini asked for a name beside Antigravity's account"
    );
    press(&mut rt, "sign-ins-provider-clear");
    find_and_pick(&mut rt, "ant", ANTIGRAVITY);
    wait(&mut rt, "Antigravity shows its Name field", |rt| {
        rect_of(rt, add::NAME_FIELD).is_some()
    });
    assert_eq!(name_typed(&rt), "account-2");
    assert_eq!(lines_reading(&rt, &account_caption(&rt)), 1);
    assert!(continue_on(&rt));
    press(&mut rt, add::CONTINUE);
    assert_eq!(
        start_params(),
        json!({"provider": "antigravity", "id": "antigravity:google:account-2", "replace": false})
    );
    assert_eq!(writes(), [WriteKind::Start]);
}

/// The vault's `exists` for the account's name brings the list back with
/// one line under the Name field, and nothing is sent again.
#[test]
fn a_taken_account_name_is_said_once_under_the_field() {
    let mut rt = google_window(with_antigravity_account());
    open(&mut rt);
    find_and_pick(&mut rt, "ant", ANTIGRAVITY);
    wait(&mut rt, "Antigravity shows its Name field", |rt| {
        rect_of(rt, add::NAME_FIELD).is_some()
    });
    press(&mut rt, add::CONTINUE);
    reply(
        &mut rt,
        last_start(),
        sample()["antigravity"]["start_exists"]["body"].clone(),
    );
    let taken = key_name::taken(Kind::Account, Some("account-2"), "Antigravity");
    assert_eq!(taken, "An account with this name is already signed in.");
    wait(&mut rt, "the taken name's line shows", |rt| {
        shows(rt, &taken)
    });
    assert_eq!(lines_reading(&rt, &taken), 1);
    assert!(!continue_on(&rt), "the refused name may be sent again");
    assert_eq!(writes(), [WriteKind::Start]);
}

/// The vault's recording of a second Antigravity account, added under the
/// name `work` beside the account it already held.
fn second_account() -> Value {
    sample()["antigravity_second_account"].clone()
}

/// The place's rows with the rows of the vault's listing after the second
/// account signed in whose id is one of `ids`.
fn second_listing(ids: &[&str]) -> Vec<Value> {
    let mut rows = place_rows();
    rows.extend(
        second_account()["connectors_list"]["body"]["result"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| ids.contains(&row["id"].as_str().unwrap()))
            .cloned(),
    );
    rows
}

/// The name the vault recorded a start for in `case`: what its id holds
/// after Antigravity's own id and a colon.
fn recorded_name(case: &Value) -> String {
    case["params"]["id"]
        .as_str()
        .unwrap()
        .strip_prefix("antigravity:google:")
        .unwrap()
        .to_owned()
}

/// The vault's recorded second Antigravity account, replayed through Add
/// over its listing of the first account: the name typed in place of
/// `account-2` sends the recorded `login.start`, once; the recorded start
/// opens the browser step, and its watch, ending at this computer's port,
/// closes the dialog with nothing else sent.
#[test]
fn the_recorded_second_antigravity_account_signs_in_under_its_name() {
    let recorded = second_account();
    let signed = &recorded["labelled_sign_in"];
    let mut rt = google_window(second_listing(&[ANTIGRAVITY]));
    open(&mut rt);
    find_and_pick(&mut rt, "ant", ANTIGRAVITY);
    wait(&mut rt, "Antigravity shows its Name field", |rt| {
        rect_of(rt, add::NAME_FIELD).is_some()
    });
    assert_eq!(name_typed(&rt), "account-2");
    super::second_key::rename(&mut rt, &recorded_name(signed));
    assert!(continue_on(&rt));
    press(&mut rt, add::CONTINUE);
    assert_eq!(start_params(), signed["params"]);
    assert_eq!(writes(), [WriteKind::Start]);

    let wire = &signed["wire"];
    reply(&mut rt, last_start(), wire["start"]["body"].clone());
    let title = words::add_step_title(false, "Antigravity");
    wait(&mut rt, "the browser step", |rt| shows(rt, &title));
    assert!(rect_of(&rt, session::PAGE).is_some());
    watch(&mut rt, &wire["watch"]);
    wait(&mut rt, "the dialog closed once signed in", |rt| !shown(rt));
    assert!(rt.state.panes.sign_ins.vault.panel().is_none());
    assert_eq!(writes(), [WriteKind::Start]);
    assert!(SEALED.with_borrow(Vec::is_empty));
}

/// Over the vault's listing after the second account signed in, both
/// Antigravity accounts stand in the list and the next free name is still
/// `account-2`. The vault's recorded `exists` for `work` is said once under
/// the Name field; the name it recorded refusing as invalid is held back
/// here, with nothing sent.
#[test]
fn the_recorded_listing_of_two_antigravity_accounts_reads_and_refuses_a_taken_name() {
    use alfonso_core::sign_ins::uses::Section;

    let recorded = second_account();
    let labelled = "antigravity:google:work";
    let mut rt = google_window(second_listing(&[ANTIGRAVITY, labelled]));
    for id in [ANTIGRAVITY, labelled] {
        let row = row_key(1, Section::AiModels, id);
        wait(&mut rt, "both Antigravity accounts are listed", |rt| {
            rect_of(rt, &row).is_some()
        });
    }
    open(&mut rt);
    find_and_pick(&mut rt, "ant", ANTIGRAVITY);
    wait(&mut rt, "Antigravity shows its Name field", |rt| {
        rect_of(rt, add::NAME_FIELD).is_some()
    });
    assert_eq!(name_typed(&rt), "account-2");

    let exists = &recorded["start_exists"];
    super::second_key::rename(&mut rt, &recorded_name(exists));
    press(&mut rt, add::CONTINUE);
    assert_eq!(start_params(), exists["params"]);
    reply(&mut rt, last_start(), exists["reply"]["body"].clone());
    let taken = key_name::taken(Kind::Account, Some("work"), "Antigravity");
    wait(&mut rt, "the taken name's line shows", |rt| {
        shows(rt, &taken)
    });
    assert_eq!(lines_reading(&rt, &taken), 1);
    assert!(!continue_on(&rt), "the refused name may be sent again");

    let invalid = &recorded["start_invalid_label"];
    super::second_key::rename(&mut rt, &recorded_name(invalid));
    assert_eq!(
        lines_reading(&rt, "Use a name without spaces, colons or |."),
        1
    );
    assert!(!continue_on(&rt));
    key(&mut rt, Key::Enter);
    assert_eq!(writes(), [WriteKind::Start]);
}
