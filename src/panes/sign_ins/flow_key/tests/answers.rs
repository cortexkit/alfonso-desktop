//! What each answer of the vault's shows, and what the presses after it send:
//! the pages a form ends on, the refusals it words, and answers that were
//! lost.

use super::presses::{create, fill};
use super::*;

/// Try again after a lost answer is refused like a second key, and the key
/// the connection has may then be the one the first try saved.
const MAY_BE_SAVED: &str = "This connection already has a key. It may be the one you just saved.";
const TOO_MANY: &str = "Too many sign-ins are open. Try again in a minute.";
const OUT_OF_TIME: &str = "The vault didn’t answer in time.";
const UNSURE: &str = "The vault didn’t answer, so it may not have saved the key.";

/// The whole of a form that has only words, Close and, before it, what
/// `offers` names.
fn page(service: &str, words: &str, offers: &[&str]) -> Vec<String> {
    let title = format!("A new key for {service}");
    let mut page = vec![title.as_str(), words];
    page.extend(["Close", "Esc"]);
    page.extend(offers);
    page.into_iter().map(str::to_owned).collect()
}

/// A connection that already has its key ends the form wherever the vault
/// says so: Close is all there is, also once the overview dropped the line,
/// and neither the list nor anything else is asked for.
#[test]
fn a_connection_that_has_its_key_ends_the_form_on_its_final_page() {
    let single = asks("overview-first-waiting");
    let store = asking(for_app_store);
    type Refuse = fn(&mut Rig);
    let ways: [(&str, &Value, Refuse); 6] = [
        ("the start's reply", &single, |rig| {
            rig.open();
            assert_eq!(rig.sent_one(), start(REF, None));
            rig.reply_with(&bound::reply("login.start"));
        }),
        ("the session, before a save", &single, |rig| {
            rig.typed();
            rig.event(&bound::event());
        }),
        ("the save's reply", &single, |rig| {
            rig.saved();
            rig.reply_with(&bound::reply("login.start"));
            // The session says the same, too late to matter.
            rig.event(&bound::event());
        }),
        ("the session, before the save's reply", &single, |rig| {
            rig.saved();
            rig.event(&bound::event());
            rig.reply_with(&vault_reply(&["login.complete"]));
        }),
        ("the session, after the save's reply", &single, |rig| {
            rig.saved();
            rig.reply_with(&vault_reply(&["login.complete"]));
            assert!(!rig.shows(HAS_KEY), "the acknowledgment decides nothing");
            rig.event(&bound::event());
        }),
        ("the create's reply", &store, |rig| {
            rig.open();
            fill(rig);
            rig.press(&Of::Flow(1).add_key());
            assert_eq!(rig.sent_one(), create(None));
            rig.reply_with(&bound::reply("key.create"));
        }),
    ];
    for (what, reply, refuse) in ways {
        let mut rig = Rig::ready(reply, "automatic");
        refuse(&mut rig);
        let service = if reply == &store {
            "App Store Connect"
        } else {
            OPENAI
        };
        let expected = page(service, HAS_KEY, &[]);
        assert_eq!(rig.form().unwrap(), expected, "{what}");
        assert_eq!(rig.buttons(), [], "{what}");
        let mut without = reply.clone();
        without["flows"][0]["connect_needed"] = json!([]);
        rig.now_reads(&without);
        assert_eq!(rig.lines(), [""; 0], "{what}");
        assert_eq!(rig.form().unwrap(), expected, "{what}: without its line");
        rig.press(draw::LEAVE);
        assert!(!rig.is_open(), "{what}");
        assert_eq!(rig.sent(), [Value::Null; 0], "{what}");
        assert_eq!(rig.asked(), [""; 0], "{what}");
    }
}

/// Too many sign-ins open on a first press: the words stand in the form's
/// place, with one start for each press on Try again.
#[test]
fn too_many_open_sign_ins_offer_one_start_for_each_press() {
    let limit = vault_reply(&["login_refusals", "login_session_limit"]);
    let mut rig = Rig::ready(&asks("overview-first-waiting"), "automatic");
    rig.open();
    assert_eq!(rig.sent_one(), start(REF, None));
    for _ in 0..2 {
        rig.reply_with(&limit);
        let shown = page(OPENAI, TOO_MANY, &["Try again"]);
        assert_eq!(rig.form().unwrap(), shown, "nothing was typed yet");
        assert_eq!(rig.focused().as_deref(), Some(draw::RETRY));
        assert_eq!(rig.sent(), [Value::Null; 0], "nothing by itself");
        rig.press(draw::RETRY);
        assert_eq!(rig.sent_one(), start(REF, None), "one start for one press");
        assert_eq!(rig.focused().as_deref(), Some(draw::FIELD));
    }
    rig.vault_opens();
    rig.type_text(KEY);
    rig.key(Key::Enter);
    assert_eq!(rig.sent_one(), complete());

    // The answer to the media question goes with each try.
    let mut rig = Rig::ready(&asks("overview-first-waiting"), "ask");
    rig.open();
    rig.press(&Of::Flow(1).media_key());
    rig.press(&Of::Flow(1).continue_key());
    assert_eq!(rig.sent_one(), start(REF, Some(true)));
    rig.reply_with(&limit);
    rig.press(draw::RETRY);
    assert_eq!(rig.sent_one(), start(REF, Some(true)));
    assert_eq!(rig.asked(), [""; 0]);
}

/// Any other refusal shows the words other forms have for it. A single key
/// is tried again by a start; the fields of several values stay to be filled
/// in again.
#[test]
fn other_refusals_show_the_words_they_always_had() {
    for (case, words) in [
        (
            "provider_error",
            "OpenAI (API Key) didn’t start the sign-in. Try again.",
        ),
        ("invalid_params", "The vault didn’t accept this request."),
    ] {
        let mut rig = Rig::ready(&asks("overview-first-waiting"), "automatic");
        rig.open();
        rig.sent();
        rig.reply_with(&vault_reply(&["login_refusals", case]));
        assert_eq!(
            rig.form().unwrap(),
            page(OPENAI, words, &["Try again"]),
            "{case}"
        );
    }
    for (case, words) in [
        (
            "key_rejected",
            "OpenAI (API Key) refused this key, so nothing was saved. Check the key and try again.",
        ),
        (
            "store_error",
            "The vault couldn’t save it. Nothing was changed. Try again.",
        ),
    ] {
        let mut rig = Rig::ready(&asks("overview-first-waiting"), "automatic");
        rig.saved();
        rig.ends(case);
        assert_eq!(
            rig.form().unwrap(),
            page(OPENAI, words, &["Try again"]),
            "{case}"
        );
        rig.press(draw::RETRY);
        assert_eq!(rig.sent_one(), start(REF, None), "{case}");
        rig.vault_opens();
        rig.key(Key::Enter);
        assert_eq!(
            rig.sent(),
            [Value::Null; 0],
            "{case}: the key is typed again"
        );
        assert_eq!(rig.asked(), [""; 0], "{case}");
    }

    let mut rig = Rig::ready(&asking(for_app_store), "automatic");
    rig.open();
    fill(&mut rig);
    let of = Of::Flow(1);
    rig.press(&of.add_key());
    assert_eq!(rig.sent_one(), create(None));
    rig.reply_with(&created("invalid_key_id"));
    assert!(rig.shows("The vault didn’t accept the Key ID. Check it and try again."));
    assert!(!rig.shows("Try again"));
    assert!(rig.disabled(&of.add_key()));
    fill(&mut rig);
    rig.press(&of.add_key());
    assert_eq!(rig.sent_one(), create(None));
    assert_eq!(rig.asked(), [""; 0]);
}

/// The save's own answer is lost: the form says so with Close alone, and
/// what the session still says decides. A watch that ends without a word is
/// a lost answer too.
#[test]
fn after_a_lost_save_only_the_session_decides() {
    let single = asks("overview-first-waiting");
    let lose = || {
        let mut rig = Rig::ready(&single, "automatic");
        rig.saved();
        rig.reply(Err(lost()));
        assert_eq!(rig.form().unwrap(), page(OPENAI, OUT_OF_TIME, &[]));
        assert_eq!(rig.focused().as_deref(), Some(draw::LEAVE));
        assert_eq!(rig.sent(), [Value::Null; 0], "nothing by itself");
        rig
    };
    let mut rig = lose();
    rig.ends("done_without_notes");
    assert!(!rig.is_open());
    rig.assert_ready();

    let mut rig = lose();
    rig.ends("store_error");
    let words = "The vault couldn’t save it. Nothing was changed. Try again.";
    assert_eq!(rig.form().unwrap(), page(OPENAI, words, &["Try again"]));
    let mut rig = lose();
    rig.event(&bound::event());
    assert_eq!(rig.form().unwrap(), page(OPENAI, HAS_KEY, &[]));

    let mut rig = lose();
    let watch = rig.watch();
    rig.land(Arrival::SessionEnded(watch));
    assert_eq!(rig.form().unwrap(), page(OPENAI, OUT_OF_TIME, &[]));
    assert_eq!(rig.sent(), [Value::Null; 0]);

    // The session's own answer can come before the save's is lost.
    let mut rig = Rig::ready(&single, "automatic");
    rig.saved();
    rig.ends("done_without_notes");
    rig.reply(Err(lost()));
    assert!(!rig.is_open());
    // The save was only acknowledged, and then the watch ended.
    let mut rig = Rig::ready(&single, "automatic");
    rig.saved();
    rig.reply_with(&vault_reply(&["login.complete"]));
    let watch = rig.watch();
    rig.land(Arrival::Session(watch, Err(lost())));
    assert_eq!(rig.form().unwrap(), page(OPENAI, UNSURE, &[]));
    assert_eq!(rig.sent(), [Value::Null; 0]);
    assert_eq!(rig.asked(), [""; 0]);
}

/// Close lets a lost save go. The next press starts anew and learns that the
/// key had arrived; what the first session still says changes nothing, at
/// any step of the newer form.
#[test]
fn after_a_lost_save_and_close_a_new_press_learns_that_the_key_arrived() {
    let mut rig = Rig::ready(&asks("overview-first-waiting"), "automatic");
    rig.saved();
    rig.reply(Err(lost()));
    let old = rig.watch();
    rig.press(draw::LEAVE);
    assert!(!rig.is_open());
    assert_eq!(rig.sent(), [Value::Null; 0], "a save is let go");
    rig.assert_ready();
    let late = |rig: &mut Rig, what: &str| {
        let before = rig.form();
        for case in ["exists", "key_rejected", "done_without_notes"] {
            let event = vault_reply(&["login.watch", case, "1"]);
            let body = serde_json::to_vec(&event).unwrap();
            rig.land(Arrival::Session(old.clone(), Ok(body)));
            rig.land(Arrival::SessionEnded(old.clone()));
            assert_eq!(rig.form(), before, "{what}: {case}");
        }
        assert_eq!(rig.sent(), [Value::Null; 0], "{what}");
    };
    late(&mut rig, "no form");
    rig.open();
    assert_eq!(rig.sent_one(), start(REF, None));
    late(&mut rig, "starting");
    rig.reply_with(&bound::reply("login.start"));
    assert_eq!(rig.form().unwrap(), page(OPENAI, HAS_KEY, &[]));
    late(&mut rig, "the final page");
    rig.press(draw::LEAVE);
    rig.assert_ready();

    // The recorded sessions share one id; a newer one is still its own.
    rig.open();
    rig.vault_opens();
    rig.sent();
    late(&mut rig, "the key field");
    assert_eq!(rig.asked(), [""; 0]);
}

/// A lost create: Try again sends the very same request, and may learn that
/// the key had arrived; Close drops the request, and a new form learns it.
#[test]
fn a_lost_create_is_sent_again_unchanged_or_dropped() {
    let store = asking(for_app_store);
    let of = Of::Flow(1);
    let lose = || {
        let mut rig = Rig::ready(&store, "automatic");
        rig.open();
        fill(&mut rig);
        rig.press(&of.label_key());
        rig.type_text("work");
        rig.press(&of.add_key());
        let sent = rig.sent_one();
        assert_eq!(sent, create(Some("work")));
        rig.reply(Err(lost()));
        assert!(rig.shows(OUT_OF_TIME));
        assert!(rig.shows("Try again") && rig.shows("Close"));
        assert_eq!(rig.sent(), [Value::Null; 0], "nothing by itself");
        rig
    };
    let mut rig = lose();
    // Lost once more: the same request, on each press.
    rig.press(&of.add_key());
    assert_eq!(rig.sent_one(), create(Some("work")));
    rig.reply_with(&json!({}));
    rig.press(&of.add_key());
    assert_eq!(rig.sent_one(), create(Some("work")));
    rig.reply_with(&created("create_labelled"));
    assert!(!rig.is_open());

    let mut rig = lose();
    rig.press(&of.add_key());
    assert_eq!(rig.sent_one(), create(Some("work")));
    rig.reply_with(&bound::reply("key.create"));
    let ended = page("App Store Connect", MAY_BE_SAVED, &[]);
    assert_eq!(rig.form().unwrap(), ended);

    let mut rig = lose();
    rig.press(&of.cancel_key());
    assert!(!rig.is_open());
    assert_eq!(rig.sent(), [Value::Null; 0]);
    rig.open();
    assert_eq!(rig.sent(), [Value::Null; 0]);
    assert!(!rig.shows("Try again"), "Close dropped the request");
    fill(&mut rig);
    rig.press(&Of::Flow(2).add_key());
    assert_eq!(rig.sent_one(), create(None));
    rig.reply_with(&bound::reply("key.create"));
    let ended = page("App Store Connect", HAS_KEY, &[]);
    assert_eq!(rig.form().unwrap(), ended);
    assert_eq!(rig.asked(), [""; 0]);
}
