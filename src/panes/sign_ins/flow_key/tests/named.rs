//! The name a key is saved under belongs to another key: the form asks for a
//! name, keeps what was typed, and sends one request for each further press,
//! always for the same connection.

use alfonso_core::sign_ins::key_name;

use super::presses::{create, fill};
use super::withdrawn::entry;
use super::*;

const TAKEN: &str = "Another OpenAI (API Key) key is already saved. Give this one a name.";
const NAMED_TAKEN: &str = "A key named key-2 already exists. Choose another name.";

fn labelled() -> Value {
    fixture("login-labelled-key-v1/login-labelled-key.json")
}

fn exists() -> Value {
    labelled()["exists"]["reply"]["body"].clone()
}

/// The vault's recorded list, in which `key-2` is the first free name.
pub(super) fn list() -> Value {
    labelled()["connectors.list"]["body"].clone()
}

/// The same for a key of several values.
fn store_list() -> Value {
    let rows = fixture("token-key-v1.1/desktop-key.json");
    json!({"result": {"rows": [
        rows["connectors.list_row"].clone(), rows["connectors.list_labelled_row"].clone()
    ]}})
}

fn named(name: &str, media: Option<bool>) -> Value {
    let mut body = start(REF, media);
    body["params"]["id"] = format!("apikey:openai:{name}").into();
    body
}

impl Rig {
    pub(super) fn answer_list(&mut self, reply: Result<Value, CallError>) {
        self.answer_read(
            |kind| *kind == ReadKind::KeyIds,
            reply.map(|body| serde_json::to_vec(&body).unwrap()),
        );
    }

    /// What the field keyed `key` holds; none while it is empty.
    fn holds(&self, key: &str) -> Option<String> {
        let drawn = self.elements();
        let field = drawn.iter().find(|e| e.key.as_deref() == Some(key));
        let field = field.unwrap_or_else(|| panic!("{key} is drawn"));
        field.text.clone().filter(|text| !text.is_empty())
    }

    /// `exists` answers a first save, by the session, and the vault's list
    /// then gives a free name.
    pub(super) fn taken(&mut self) {
        self.saved();
        self.ends("exists");
        self.answer_list(Ok(list()));
        assert_eq!(self.holds(draw::NAME).as_deref(), Some("key-2"));
    }

    fn assert_key_not_drawn(&self) {
        assert!(
            self.elements().iter().all(|e| {
                [&e.text, &e.label, &e.key]
                    .into_iter()
                    .flatten()
                    .all(|words| !words.contains(KEY))
            }),
            "the key is never drawn or spoken"
        );
    }
}

/// `exists` before a key was typed: the Name field stands where the key
/// field was, with the first free name once the vault's list gave it.
/// Return starts again under the name, and the key is typed then.
#[test]
fn a_name_taken_at_the_start_asks_for_one_and_starts_again_under_it() {
    let mut rig = Rig::ready(&asks("overview-first-waiting"), "automatic");
    rig.open();
    assert_eq!(rig.sent_one(), start(REF, None));
    rig.reply_with(&exists());
    assert_eq!(rig.focused().as_deref(), Some(draw::NAME));
    assert_eq!(rig.holds(draw::NAME), None, "the list didn't answer yet");
    assert!(rig.shows(TAKEN));
    assert!(rig.shows(key_name::NAME));
    assert!(rect_of(&rig.rt, draw::FIELD).is_none());
    assert!(rig.disabled(draw::CONTINUE));
    rig.key(Key::Enter);
    assert_eq!(rig.sent(), [Value::Null; 0], "a name is needed");

    rig.answer_list(Ok(list()));
    assert_eq!(rig.holds(draw::NAME).as_deref(), Some("key-2"));
    assert_eq!(rig.focused().as_deref(), Some(draw::NAME));
    assert!(rig.shows(TAKEN), "why a name is wanted");
    for next in [draw::LEAVE, draw::CONTINUE] {
        rig.key(Key::Tab);
        assert_eq!(rig.focused().as_deref(), Some(next));
    }
    rig.shift_tab();
    rig.shift_tab();

    // A name the vault wouldn't keep a key under sends nothing.
    rig.type_text(" b");
    assert!(rig.shows("Use a name without spaces, colons or |."));
    assert!(rig.disabled(draw::CONTINUE));
    rig.key(Key::Enter);
    assert_eq!(rig.sent(), [Value::Null; 0]);
    rig.key(Key::Backspace);
    rig.key(Key::Backspace);
    rig.key(Key::Enter);
    assert_eq!(rig.sent_one(), named("key-2", None));
    assert_eq!(rig.focused().as_deref(), Some(draw::FIELD));
    rig.key(Key::Enter);
    rig.vault_opens();
    assert_eq!(
        rig.sent(),
        [Value::Null; 0],
        "the key waits for its own press"
    );
    assert!(rig.disabled(draw::SAVE), "none was typed yet");
    rig.type_text(KEY);
    rig.key(Key::Enter);
    assert_eq!(rig.sent_one(), complete());
    rig.ends("done_without_notes");
    assert!(!rig.is_open());
    rig.assert_ready();
    assert_eq!(rig.asked(), ["connectors.list"], "once");
    assert_eq!(ROUTE.with_borrow(|route| route.lists_watched), 0);
}

/// `exists` after the save, on the session or as the save's reply: the key
/// stays in the form, unseen, and is in its field again once the named
/// session is open. The app sends it on the next press alone.
#[test]
fn a_name_taken_after_the_save_keeps_the_key_for_a_press_of_its_own() {
    for by_reply in [false, true] {
        let mut rig = Rig::ready(&asks("overview-first-waiting"), "automatic");
        rig.saved();
        if by_reply {
            rig.reply_with(&vault_reply(&["login_refusals", "exists"]));
        } else {
            rig.reply_with(&vault_reply(&["login.complete"]));
        }
        rig.ends("exists");
        rig.answer_list(Ok(list()));
        assert_eq!(rig.focused().as_deref(), Some(draw::NAME));
        rig.assert_key_not_drawn();
        rig.press(draw::CONTINUE);
        assert_eq!(rig.sent_one(), named("key-2", None));
        rig.vault_opens();
        assert_eq!(
            rig.sent(),
            [Value::Null; 0],
            "the app never saves by itself"
        );
        assert!(rig.shows("key-2"), "the name it is for");
        assert!(!rig.disabled(draw::SAVE), "the key is in its field again");
        rig.assert_key_not_drawn();
        rig.key(Key::Enter);
        assert_eq!(rig.sent_one(), complete());

        // That name is taken too: the line says so until another is typed.
        rig.ends("exists");
        assert_eq!(rig.holds(draw::NAME).as_deref(), Some("key-2"));
        assert!(rig.shows(NAMED_TAKEN));
        assert!(rig.disabled(draw::CONTINUE));
        rig.key(Key::Enter);
        assert_eq!(rig.sent(), [Value::Null; 0]);
        rig.type_text("b");
        assert!(rig.shows(TAKEN));
        rig.key(Key::Enter);
        assert_eq!(rig.sent_one(), named("key-2b", None));
        rig.vault_opens();
        // The key is the person's to change.
        rig.type_text("+");
        rig.press(draw::SAVE);
        let mut changed = complete();
        changed["params"]["key"] = format!("{KEY}+").into();
        assert_eq!(rig.sent_one(), changed);
        rig.ends("done_without_notes");
        assert!(!rig.is_open());
        assert_eq!(rig.asked(), ["connectors.list"], "once");
    }
}

/// Whatever ends the named session before a save or stops it from opening,
/// the name and the key stay, and Try again starts under the same name. A
/// key the provider refused is typed again.
#[test]
fn the_name_and_the_key_stay_through_another_try() {
    let mut rig = Rig::ready(&asks("overview-first-waiting"), "ask");
    rig.open();
    rig.press(&Of::Flow(1).media_key());
    rig.press(&Of::Flow(1).continue_key());
    assert_eq!(rig.sent_one(), start(REF, Some(true)));
    rig.vault_opens();
    rig.type_text(KEY);
    rig.press(draw::SAVE);
    assert_eq!(rig.sent_one(), complete());
    rig.ends("exists");
    rig.answer_list(Ok(list()));
    rig.press(draw::CONTINUE);
    let again = named("key-2", Some(true));
    assert_eq!(rig.sent_one(), again, "the media answer stays");

    rig.reply_with(&vault_reply(&["login_refusals", "login_session_limit"]));
    let words = "Too many sign-ins are open. Try again in a minute.";
    let shown = [
        "A new key for OpenAI (API Key)",
        "Name",
        "key-2",
        words,
        "Close",
        "Esc",
        "Try again",
    ];
    assert_eq!(rig.form().unwrap(), shown);
    assert_eq!(rig.focused().as_deref(), Some(draw::RETRY));
    rig.press(draw::RETRY);
    assert_eq!(rig.sent_one(), again, "one start for one press");
    rig.vault_opens();
    assert!(!rig.disabled(draw::SAVE));

    // The session ran out while the key stood in its field.
    rig.ends("expired");
    rig.press(draw::RETRY);
    assert_eq!(rig.sent_one(), again);
    rig.vault_opens();
    rig.press(draw::SAVE);
    assert_eq!(rig.sent_one(), complete());

    rig.ends("key_rejected");
    rig.press(draw::RETRY);
    assert_eq!(rig.sent_one(), again);
    rig.vault_opens();
    assert!(rig.disabled(draw::SAVE), "a refused key isn't kept");
    rig.type_text(KEY);
    rig.press(draw::SAVE);
    assert_eq!(rig.sent_one(), complete());

    // The vault doesn't keep keys under every name the app lets through.
    let mut rig = Rig::ready(&asks("overview-first-waiting"), "automatic");
    rig.taken();
    rig.press(draw::CONTINUE);
    rig.sent();
    rig.reply_with(&labelled()["invalid_params"]["reply"]["body"].clone());
    assert!(rig.shows(key_name::NOT_ALLOWED));
    assert_eq!(rig.focused().as_deref(), Some(draw::NAME));
    rig.type_text("b");
    rig.press(draw::CONTINUE);
    assert_eq!(rig.sent_one(), named("key-2b", None));
    rig.vault_opens();
    rig.press(draw::SAVE);
    assert_eq!(rig.sent_one(), complete());
    assert_eq!(rig.asked(), ["connectors.list"]);
}

/// The Name field starts empty when the list can't be read, with the line
/// that says why it is there, and a name typed first is never replaced.
#[test]
fn a_failed_list_or_an_early_name_leaves_the_field_to_the_person() {
    let single = asks("overview-first-waiting");
    for failed in [Err(lost()), Ok(json!({}))] {
        let mut rig = Rig::ready(&single, "automatic");
        rig.saved();
        rig.ends("exists");
        rig.answer_list(failed);
        assert_eq!(rig.holds(draw::NAME), None);
        assert!(rig.shows(TAKEN));
        assert!(rig.disabled(draw::CONTINUE));
        assert_eq!(rig.asked(), ["connectors.list"], "it isn't read again");
        rig.type_text("work");
        rig.key(Key::Enter);
        assert_eq!(rig.sent_one(), named("work", None));
        rig.vault_opens();
        rig.key(Key::Enter);
        assert_eq!(rig.sent_one(), complete());
        rig.ends("exists");
        assert_eq!(rig.asked(), [""; 0], "nor for a second refusal");
    }
    let mut rig = Rig::ready(&single, "automatic");
    rig.saved();
    rig.ends("exists");
    rig.type_text("work");
    rig.answer_list(Ok(list()));
    assert_eq!(rig.holds(draw::NAME).as_deref(), Some("work"));

    // The form of several values, whose Name field is its own.
    let mut rig = Rig::ready(&asking(for_app_store), "automatic");
    rig.open();
    fill(&mut rig);
    let of = Of::Flow(1);
    rig.press(&of.add_key());
    assert_eq!(rig.sent_one(), create(None));
    rig.reply_with(&created("exists"));
    rig.answer_list(Err(lost()));
    assert!(
        rig.shows("Another App Store Connect key is already saved. Give this one a name."),
        "{:?}",
        rig.form()
    );
    assert!(rig.disabled(&of.add_key()));
    rig.type_text("work");
    rig.press(&of.add_key());
    assert_eq!(rig.sent_one(), create(Some("work")));
    assert_eq!(rig.asked(), ["connectors.list"]);
}

/// A key of several values: its values and the file's name stand in their
/// fields again, its own Name field takes the free name, and the next press
/// sends one create with the name as its label. The answer about voice and
/// media was given already.
#[test]
fn a_taken_name_puts_several_values_back_for_one_more_create() {
    let catalog = entry(|row| row["media_choice"] = true.into());
    let mut rig = Rig::with_catalog(&asking(for_app_store), &catalog);
    rig.open();
    fill(&mut rig);
    let of = Of::Flow(1);
    rig.press(&of.media_key());
    rig.press(&of.add_key());
    let sent = |name| {
        let mut body = create(name);
        body["params"]["media"] = true.into();
        body
    };
    assert_eq!(rig.sent_one(), sent(None));
    let back = |rig: &Rig, name: Option<&str>| {
        assert_eq!(rig.holds(&of.field_key(0)).as_deref(), Some("issuer"));
        assert_eq!(rig.holds(&of.field_key(1)).as_deref(), Some("id"));
        assert!(rig.shows("key.p8"), "the file is named again");
        assert_eq!(rig.holds(&of.label_key()).as_deref(), name);
        assert_eq!(rig.focused(), Some(of.label_key()));
        rig.assert_key_not_drawn();
    };
    rig.reply_with(&created("exists"));
    back(&rig, None);
    rig.answer_list(Ok(store_list()));
    back(&rig, Some("key-2"));
    assert!(rig.shows("Another App Store Connect key is already saved. Give this one a name."));
    assert!(rig.disabled(&of.media_key()));
    rig.press(&of.media_key());
    assert_eq!(
        rig.sent(),
        [Value::Null; 0],
        "nothing is sent between presses"
    );
    rig.press(&of.add_key());
    assert_eq!(rig.sent_one(), sent(Some("key-2")));
    rig.reply_with(&created("exists"));
    back(&rig, Some("key-2"));
    assert!(rig.shows(NAMED_TAKEN));
    assert!(rig.disabled(&of.add_key()));

    // Another refusal keeps the values too, for the same reason.
    rig.type_text("b");
    rig.press(&of.add_key());
    assert_eq!(rig.sent_one(), sent(Some("key-2b")));
    rig.reply_with(&created("invalid_key_id"));
    assert!(rig.shows("The vault didn’t accept the Key ID. Check it and try again."));
    assert_eq!(rig.holds(&of.field_key(0)).as_deref(), Some("issuer"));
    rig.press(&of.field_key(1));
    rig.type_text("2");
    rig.press(&of.add_key());
    let mut changed = sent(Some("key-2b"));
    changed["params"]["fields"]["key_id"] = "id2".into();
    assert_eq!(rig.sent_one(), changed);
    // Its answer is lost, and the retry finds that name taken as well.
    rig.reply(Err(lost()));
    rig.press(&of.add_key());
    assert_eq!(rig.sent_one(), changed);
    rig.reply_with(&created("exists"));
    assert_eq!(rig.holds(&of.field_key(1)).as_deref(), Some("id2"));
    assert!(rig.shows("key.p8"));
    rig.press(&of.label_key());
    rig.type_text("c");
    rig.press(&of.add_key());
    changed["params"]["label"] = "key-2bc".into();
    assert_eq!(rig.sent_one(), changed);
    rig.reply_with(&created("create_labelled"));
    assert!(!rig.is_open());
    assert_eq!(rig.asked(), ["connectors.list"], "once");

    // A name typed before the first press stays beside the line about it.
    let mut rig = Rig::ready(&asking(for_app_store), "automatic");
    rig.open();
    fill(&mut rig);
    rig.press(&of.label_key());
    rig.type_text("work");
    rig.press(&of.add_key());
    assert_eq!(rig.sent_one(), create(Some("work")));
    rig.reply_with(&created("exists"));
    rig.answer_list(Ok(store_list()));
    back(&rig, Some("work"));
    assert!(rig.shows("A key named work already exists. Choose another name."));
}

/// What was kept is for this form alone: closed at either step, it is gone.
/// A step that asks for a name has no session to cancel.
#[test]
fn a_kept_key_goes_with_its_form() {
    let mut rig = Rig::ready(&asks("overview-first-waiting"), "automatic");
    for (closes, cancels) in [
        ("cancel the name", false),
        ("esc in the name", false),
        ("esc in the key", true),
        ("done", false),
    ] {
        rig.taken();
        match closes {
            "cancel the name" => rig.press(draw::LEAVE),
            "esc in the name" => rig.key(Key::Escape),
            _ => {
                rig.press(draw::CONTINUE);
                assert_eq!(rig.sent_one(), named("key-2", None));
                rig.vault_opens();
                if cancels {
                    rig.key(Key::Escape);
                } else {
                    rig.press(draw::SAVE);
                    assert_eq!(rig.sent_one(), complete());
                    rig.ends("done_without_notes");
                }
            }
        }
        assert!(!rig.is_open(), "{closes}");
        let expected: &[Value] = if cancels { &[cancel()] } else { &[] };
        assert_eq!(rig.sent(), expected, "{closes}");
        assert_eq!(rig.asked(), ["connectors.list"], "{closes}: once a form");

        rig.open();
        assert_eq!(rig.sent_one(), start(REF, None), "{closes}: no name");
        rig.vault_opens();
        assert!(rig.disabled(draw::SAVE), "{closes}: no key");
        rig.key(Key::Enter);
        assert_eq!(rig.sent(), [Value::Null; 0], "{closes}");
        rig.key(Key::Escape);
        assert_eq!(rig.sent(), [cancel()], "{closes}");
        assert_eq!(rig.asked(), [""; 0], "{closes}: no name, no list");
    }
}
