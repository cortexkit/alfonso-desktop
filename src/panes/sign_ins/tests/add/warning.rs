//! A sign-in the vault warns about: Continue shows the warning and sends
//! nothing, and only Sign in anyway starts the sign-in.

use super::*;
use crate::panes::sign_ins::add::warning::{ANYWAY, INSTEAD, RULES};

const CLAUDE: &str = "oauth:anthropic";
const SAYS: &str = "Anthropic doesn't allow this plan in other apps.";
const PAGE: &str = "https://code.claude.com/docs/en/legal-and-compliance";

fn says() -> Value {
    json!({
        "text": SAYS,
        "rules": {"title": "Anthropic's rules", "url": PAGE},
        "instead": "apikey:anthropic",
    })
}

/// The recorded catalog, with `warning` on Claude's sign-in, or without one.
fn catalog_with(warning: Option<Value>) -> Value {
    let mut catalog = catalog();
    let entry = catalog["result"]["providers"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|entry| entry["id"] == CLAUDE)
        .unwrap();
    assert!(entry.get("warning").is_none());
    if let Some(warning) = warning {
        entry["warning"] = warning;
    }
    catalog
}

/// A window whose Add has led to Claude's warning.
fn warned(warning: Value) -> Runtime<App> {
    let rows = vec![];
    let mut rt = window_of_rows(rows, catalog_with(Some(warning)));
    open(&mut rt);
    text(&mut rt, "Claude");
    wait(&mut rt, "typing picked Claude", |rt| {
        picked(rt) == provider(CLAUDE)
    });
    press(&mut rt, add::CONTINUE);
    wait(&mut rt, "the warning took the list's place", |rt| {
        focused(rt).as_deref() == Some(add::BACK)
    });
    assert!(rect_of(&rt, add::SEARCH).is_none(), "the list stayed");
    assert!(writes().is_empty(), "Continue sent before the warning");
    settle_clicks(&mut rt);
    rt
}

/// The vault's list comes again, with `warning` on Claude's sign-in.
fn refreshed(rt: &mut Runtime<App>, warning: Option<Value>) {
    rt.update(move |s, _| {
        let (vault, _) = scenes::inventory_with_catalog(vec![], catalog_with(warning));
        s.panes.sign_ins.vault = vault;
    });
    rt.frame(0.);
}

#[test]
fn a_warned_sign_in_starts_only_after_sign_in_anyway() {
    let mut rt = warned(says());
    assert!(shows(&rt, SAYS));
    assert!(shows(&rt, "Sign in to Claude"));
    press(&mut rt, ANYWAY);
    assert_eq!(started(), [json!(CLAUDE)]);
    let id = last_start();
    reply(
        &mut rt,
        id,
        json!({"session":"one","mode":"loopback","url":"https://sign-in.example.com/one"}),
    );
    wait(&mut rt, "the browser's step is shown", |rt| {
        rect_of(rt, session::PAGE).is_some()
    });
    assert!(!shows(&rt, SAYS), "the warning stayed over the step");

    // Back leads to the list, and the next try is warned again.
    press(&mut rt, add::BACK);
    wait(&mut rt, "the list came back", |rt| {
        focused(rt).as_deref() == Some(add::SEARCH)
    });
    settle_clicks(&mut rt);
    press(&mut rt, add::CONTINUE);
    wait(&mut rt, "the warning came again", |rt| shows(rt, SAYS));
    assert_eq!(started(), [json!(CLAUDE)], "a second start");
}

#[test]
fn an_api_key_instead_goes_to_that_entry_and_sends_nothing() {
    let mut rt = warned(says());
    press(&mut rt, INSTEAD);
    wait(&mut rt, "the list came back on the key", |rt| {
        focused(rt).as_deref() == Some(add::SEARCH) && picked(rt) == provider("apikey:anthropic")
    });
    assert!(writes().is_empty());
    assert!(
        rect_of(&rt, "sign-ins-provider-apikey:anthropic-pick").is_some()
            || element(&rt, add::CONTINUE).is_some(),
        "the key's row isn't in sight"
    );
    settle_clicks(&mut rt);
    press(&mut rt, add::CONTINUE);
    assert_eq!(started(), [json!("apikey:anthropic")]);
}

#[test]
fn the_rules_open_in_the_browser_and_back_and_cancel_send_nothing() {
    let mut rt = warned(says());
    press(&mut rt, RULES);
    let outside = format!("{:?}", rt.state.documents.outside.as_ref().unwrap());
    assert_eq!(outside, format!("[Web({PAGE:?})]"));
    assert!(shows(&rt, SAYS), "reading the rules ended the warning");
    press(&mut rt, add::BACK);
    wait(&mut rt, "the list came back", |rt| {
        focused(rt).as_deref() == Some(add::SEARCH)
    });
    assert_eq!(picked(&rt), provider(CLAUDE));
    settle_clicks(&mut rt);
    press(&mut rt, add::CONTINUE);
    wait(&mut rt, "the warning came again", |rt| shows(rt, SAYS));
    press(&mut rt, add::CANCEL);
    wait(&mut rt, "Cancel closed it", |rt| !shown(rt));
    open(&mut rt);
    assert!(!shows(&rt, SAYS), "a new Add opened on the old warning");
    assert!(writes().is_empty());
}

/// The page always says what the vault's newest list says: other words are
/// shown in place of the old, and without a warning the list is back.
#[test]
fn a_newer_list_changes_the_warning_or_ends_it() {
    let mut rt = warned(says());
    let mut newer = says();
    newer["text"] = json!("Ask your administrator first.");
    refreshed(&mut rt, Some(newer));
    assert!(shows(&rt, "Ask your administrator first.") && !shows(&rt, SAYS));
    refreshed(&mut rt, None);
    assert!(rect_of(&rt, add::SEARCH).is_some() && rect_of(&rt, ANYWAY).is_none());
    assert!(writes().is_empty());
}

#[test]
fn a_warning_that_cant_be_shown_offers_no_way_past_it() {
    let rt = warned(json!({"words": SAYS}));
    assert!(shows(&rt, words::UNREADABLE_WARNING));
    for control in [ANYWAY, INSTEAD, RULES] {
        assert!(rect_of(&rt, control).is_none(), "{control} is offered");
    }
    // Without a key's entry in the list, only that button is left out.
    let mut rt = {
        let mut other = says();
        other["instead"] = json!("apikey:nobody");
        other["rules"]["url"] = json!("http://a.example/");
        drop(rt);
        warned(other)
    };
    assert!(rect_of(&rt, ANYWAY).is_some());
    assert!(rect_of(&rt, INSTEAD).is_none() && rect_of(&rt, RULES).is_none());
    key(&mut rt, Key::Escape);
    wait(&mut rt, "Escape closed it", |rt| !shown(rt));
}

/// The keyboard reaches each control, and Return on Sign in anyway is a
/// press of it.
#[test]
fn the_keyboard_reaches_each_answer() {
    let mut rt = warned(says());
    let mut reached = Vec::new();
    for _ in 0..8 {
        key(&mut rt, Key::Tab);
        reached.extend(focused(&rt));
    }
    for control in [RULES, add::BACK, add::CANCEL, ANYWAY, INSTEAD] {
        assert!(
            reached.iter().any(|key| key == control),
            "Tab never reached {control}: {reached:?}"
        );
    }
    while focused(&rt).as_deref() != Some(ANYWAY) {
        key(&mut rt, Key::Tab);
    }
    key(&mut rt, Key::Enter);
    assert_eq!(started(), [json!(CLAUDE)]);
}

/// Over the vault's own recorded list, each sign-in it warns about shows
/// that warning with all its answers, and the key's entry is one press away.
#[test]
fn the_vaults_recorded_warnings_lead_to_their_keys() {
    let sample: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/login-warning-v1/login-providers.json"
    ))
    .unwrap();
    let catalog = &sample["cases"]["desktop"]["body"];
    for (name, id, key, begins) in [
        (
            "Claude",
            CLAUDE,
            "apikey:anthropic",
            "Anthropic doesn't allow",
        ),
        (
            "Antigravity",
            "antigravity:google",
            "apikey:google",
            "Google doesn't allow",
        ),
    ] {
        let mut rt = window_of_rows(vec![], catalog.clone());
        open(&mut rt);
        text(&mut rt, name);
        wait(&mut rt, "typing picked it", |rt| picked(rt) == provider(id));
        press(&mut rt, add::CONTINUE);
        wait(&mut rt, "its warning is shown", |rt| {
            rt.elements().iter().any(|e| {
                !e.exiting
                    && e.text
                        .as_deref()
                        .is_some_and(|text| text.starts_with(begins))
            })
        });
        assert!(writes().is_empty(), "{name}");
        for control in [RULES, ANYWAY] {
            assert!(rect_of(&rt, control).is_some(), "{name}: no {control}");
        }
        settle_clicks(&mut rt);
        press(&mut rt, INSTEAD);
        wait(&mut rt, "the key's entry is picked", |rt| {
            picked(rt) == provider(key)
        });
        assert!(continue_on(&rt), "{name}: its key can't be added");
        assert!(writes().is_empty(), "{name}");
    }
}
