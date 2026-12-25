//! A second key for a catalog entry the vault already holds a key for: the
//! Name field starts with a free name and says why, the vault's refusal of
//! a name is said once, under the field, with nothing sent again, and a
//! press after the name changed adds the key under the new name. The vault's
//! side is its recorded samples of a named key
//! (`fixtures/login-labelled-key-v1`).

use alfonso_core::sign_ins::key_name;

use super::*;
use crate::panes::sign_ins::add::NAME_FIELD as NAME;

/// The vault's recorded samples of a key added under a name.
fn sample() -> Value {
    serde_json::from_str(include_str!(
        "../../../../../fixtures/login-labelled-key-v1/login-labelled-key.json"
    ))
    .unwrap()
}

/// The recorded listing: `apikey:openai`, and `apikey:openai:work` beside it.
fn listed() -> Vec<Value> {
    sample()["connectors.list"]["body"]["result"]["rows"]
        .as_array()
        .unwrap()
        .clone()
}

/// The recorded listing's rows whose id is one of `ids`.
fn listed_only(ids: &[&str]) -> Vec<Value> {
    listed()
        .into_iter()
        .filter(|row| ids.contains(&row["id"].as_str().unwrap()))
        .collect()
}

/// The vault's recorded catalog at the setting that doesn't ask whether a
/// new key also serves voice and media, so a start sends exactly the
/// parameters the vault's samples record.
fn no_media_catalog() -> Value {
    let sample: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/vault-safety-settings-v1/vault-safety-settings.json"
    ))
    .unwrap();
    sample["login.providers"]["automatic"]["reply"]["body"].clone()
}

/// The Name field's text.
fn name(rt: &Runtime<App>) -> String {
    rt.state
        .panes
        .sign_ins
        .add
        .as_ref()
        .unwrap()
        .name
        .text
        .clone()
}

/// Picks OpenAI's API key on the list and waits for its Name field.
fn pick_openai(rt: &mut Runtime<App>) {
    open(rt);
    text(rt, "OpenAI (API");
    wait(rt, "OpenAI's key shows its Name field", |rt| {
        rect_of(rt, NAME).is_some()
    });
}

/// Puts the keyboard at the end of the Name field and replaces what it
/// holds with `typed`, as the person would: deleting it, then typing.
pub(super) fn rename(rt: &mut Runtime<App>, typed: &str) {
    press(rt, NAME);
    wait(rt, "the Name field took the keyboard", |rt| {
        focused(rt).as_deref() == Some(NAME)
    });
    for _ in 0..name(rt).chars().count() {
        key(rt, Key::Backspace);
    }
    text(rt, typed);
    let typed = typed.to_owned();
    wait(rt, "the Name field holds the name typed", move |rt| {
        name(rt) == typed
    });
}

/// The line under the Name field while the vault holds a key for the
/// entry, naming the service as the step does.
fn caption(rt: &Runtime<App>) -> String {
    let vault = &rt.state.panes.sign_ins.vault;
    let entry = vault
        .providers()
        .unwrap()
        .iter()
        .find(|entry| entry.id == "apikey:openai")
        .unwrap();
    key_name::caption(
        key_name::Kind::Key,
        vault
            .catalog_name(&entry.provider)
            .unwrap_or(&entry.display_name),
    )
}

/// With no key for the entry, the Name field is empty and says nothing; with
/// one, it starts with the first free name and says why in one line, and
/// Continue adds the key under that name.
#[test]
fn a_second_key_starts_with_a_free_name_and_says_why() {
    let mut rt = window();
    pick_openai(&mut rt);
    assert_eq!(name(&rt), "");
    assert!(!shows(&rt, &caption(&rt)));

    let mut rt = window_of_rows(listed(), no_media_catalog());
    pick_openai(&mut rt);
    assert_eq!(name(&rt), "key-2");
    assert_eq!(lines_reading(&rt, &caption(&rt)), 1);
    assert!(continue_on(&rt));
    press(&mut rt, add::CONTINUE);
    assert_eq!(start_params()["id"], "apikey:openai:key-2");
    assert_eq!(writes(), [WriteKind::Start]);
}

/// A name typed in place of the free one adds the key under it, through the
/// vault's own key step, exactly as the vault recorded it.
#[test]
fn a_renamed_second_key_is_added_under_its_name() {
    let labelled = &sample()["labelled"];
    let mut rt = window_of_rows(listed_only(&["apikey:openai"]), no_media_catalog());
    pick_openai(&mut rt);
    assert_eq!(name(&rt), "key-2");
    rename(&mut rt, "work");
    press(&mut rt, add::CONTINUE);
    assert_eq!(start_params(), labelled["login.start"]["params"]);
    reply(
        &mut rt,
        last_start(),
        labelled["login.start"]["reply"]["body"].clone(),
    );
    wait(&mut rt, "the key field took the keyboard", |rt| {
        focused(rt).as_deref() == Some(session::SECRET)
    });
    rt.paste_content(ClipboardContent::new("sk-test"));
    rt.frame(0.);
    press(&mut rt, session::SUBMIT);
    assert_eq!(writes(), [WriteKind::Start, WriteKind::Complete]);
    for answer in labelled["login.watch"]["replies"].as_array().unwrap() {
        if answer["frame"] == "StreamData" {
            event(&mut rt, answer["body"].clone());
        }
    }
    wait(&mut rt, "the dialog closed once the key was saved", |rt| {
        !shown(rt)
    });
}

/// The vault's `exists` for the name sent brings the list back with one
/// line under the Name field and the keyboard in it, and no Try again:
/// Continue stays off for that name, and a press after the name changed
/// sends the new one. A name the vault won't keep a key under holds
/// Continue back, and the vault's own refusal of a name is said the same
/// way as `exists`.
#[test]
fn a_taken_name_is_said_once_under_the_field_and_a_new_name_sends_again() {
    let sample = sample();
    let mut rt = window_of_rows(listed(), no_media_catalog());
    pick_openai(&mut rt);
    rename(&mut rt, "work");
    press(&mut rt, add::CONTINUE);
    assert_eq!(start_params(), sample["exists"]["params"]);
    reply(
        &mut rt,
        last_start(),
        sample["exists"]["reply"]["body"].clone(),
    );
    let taken = "A key named work already exists. Choose another name.";
    wait(&mut rt, "the Name field took the keyboard", |rt| {
        focused(rt).as_deref() == Some(NAME)
    });
    assert_eq!(lines_reading(&rt, taken), 1, "the refusal isn't one line");
    assert!(!shows(&rt, &caption(&rt)), "the caption stood beside it");
    assert!(!shows(&rt, words::TRY_AGAIN));
    assert!(rt.state.panes.sign_ins.vault.panel().is_none());
    assert!(shown(&rt), "the dialog closed");
    assert!(!continue_on(&rt), "Continue would send the same name");
    key(&mut rt, Key::Enter);
    assert_eq!(writes(), [WriteKind::Start], "the same name was sent again");

    // The name the vault recorded refusing can't be sent from here.
    let words_name = sample["invalid_params"]["params"]["id"]
        .as_str()
        .unwrap()
        .strip_prefix("apikey:openai:")
        .unwrap()
        .to_owned();
    rename(&mut rt, &words_name);
    assert_eq!(
        lines_reading(&rt, "Use a name without spaces, colons or |."),
        1
    );
    assert!(!continue_on(&rt));
    key(&mut rt, Key::Enter);
    assert_eq!(writes(), [WriteKind::Start]);

    rename(&mut rt, "key-3");
    assert!(continue_on(&rt));
    assert!(!shows(&rt, taken));
    settle_clicks(&mut rt);
    press(&mut rt, add::CONTINUE);
    assert_eq!(start_params()["id"], "apikey:openai:key-3");

    // Should the vault's rule for a name ever be stricter than this app's,
    // its refusal is said under the field too.
    reply(
        &mut rt,
        last_start(),
        sample["invalid_params"]["reply"]["body"].clone(),
    );
    wait(&mut rt, "the vault's refusal of the name shows", |rt| {
        shows(rt, key_name::NOT_ALLOWED)
    });
    assert_eq!(lines_reading(&rt, key_name::NOT_ALLOWED), 1);
    assert_eq!(focused(&rt).as_deref(), Some(NAME));
    assert_eq!(writes(), [WriteKind::Start, WriteKind::Start]);
}

/// A Continue drawn while the Name field held one name, pressed after it
/// changed, sends nothing; Continue as drawn now sends the new name.
#[test]
fn a_continue_drawn_for_an_earlier_name_sends_nothing() {
    let mut rt = window_of_rows(listed(), no_media_catalog());
    pick_openai(&mut rt);
    let kept = add::continue_as_drawn(&rt.state).unwrap();
    rename(&mut rt, "personal");
    rt.update(move |s, tx| kept(s, tx));
    rt.frame(0.);
    assert!(writes().is_empty(), "a press for the earlier name sent");

    let now = add::continue_as_drawn(&rt.state).unwrap();
    rt.update(move |s, tx| now(s, tx));
    assert_eq!(start_params()["id"], "apikey:openai:personal");
    assert_eq!(writes(), [WriteKind::Start]);
}
