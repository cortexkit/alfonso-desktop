//! Keeping one value of a secret whose computers disagree, in a window
//! whose Secrets calls are recorded: a held Keep that the computers'
//! renaming made stale sends nothing, and closing and opening the dialog
//! again while Keep waits sends nothing more until the answer.

use alfonso_core::wire::computers::{Candidate, Candidates};

use super::*;
use crate::panes::sign_ins::versions::{CANCEL, KEEP, choice_key};

const LISTING: &str = include_str!("../../../../../fixtures/sync-conflict-listing-v1.2/cases.json");
const LAPTOP: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const STUDIO: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const CHOOSE: &str = "Choose version: 2 versions of";

fn cases() -> Value {
    serde_json::from_str(LISTING).unwrap()
}

/// Answers the one request on its way with `body`.
fn answer(rt: &mut Runtime<App>, method: &str, body: &Value) {
    let (purpose, message) = REQUESTS.with_borrow_mut(|requests| {
        assert_eq!(
            requests.len(),
            1,
            "exactly one request must reach the route"
        );
        requests.pop().unwrap()
    });
    assert_eq!(message["method"], method);
    let body = serde_json::to_vec(body).unwrap();
    rt.update(move |s, tx| driver::receive(s, purpose, Ok(body), tx));
}

fn requests() -> Vec<Value> {
    REQUESTS.with_borrow(|requests| {
        requests
            .iter()
            .map(|(_, message)| message.clone())
            .collect()
    })
}

fn rename(rt: &mut Runtime<App>, studio: &'static str, laptop: &'static str) {
    rt.update(move |s, _| {
        let device = |fingerprint: &str, name: &str| Candidate {
            fingerprint: fingerprint.into(),
            name: name.into(),
            platform: "macos".into(),
            state: "paired".into(),
            online: None,
            last_seen_ms: None,
        };
        s.data.computers.read = Some(Ok(Candidates {
            registry: "synced".into(),
            devices: vec![device(LAPTOP, laptop), device(STUDIO, studio)],
            automatic_shares: None,
        }));
    });
}

/// The Secrets tab listing the recorded secret with a value from Laptop
/// and one from Studio, the dialog open on it and Studio's value chosen.
fn chosen() -> Runtime<App> {
    let mut rt = window(HOME);
    rename(&mut rt, "Studio", "Laptop");
    answer(
        &mut rt,
        "secret.list",
        &cases()["duplicates"][0]["response"],
    );
    wait(&mut rt, "the secret offers its choice", |rt| {
        offered(rt, CHOOSE).is_some()
    });
    let button = offered(&rt, CHOOSE).unwrap();
    click(&mut rt, button);
    wait(&mut rt, "the dialog opened", |rt| {
        has_words(rt, "Choose a version of sync-listing-secret")
    });
    press(&mut rt, &choice_key(1));
    wait(&mut rt, "Studio's value is chosen", |rt| {
        has_words(rt, "Keep version from Studio")
    });
    rt
}

#[test]
fn a_held_secret_keep_sends_nothing_once_the_names_swap_and_a_fresh_one_does() {
    let mut rt = chosen();
    let [x, y, w, h] = rect_of(&rt, KEEP).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rename(&mut rt, "Laptop", "Studio");
    wait(&mut rt, "swapped computer labels", |rt| {
        has_words(rt, "Keep version from Laptop")
    });
    rt.pointer_up(x, y);
    rt.frame(0.);
    quiet("a held Keep sent a different review");
    // A fresh press sends sync.resolve for the versions the chooser now shows.
    press(&mut rt, KEEP);
    wait(&mut rt, "one resolve went", |_| requests().len() == 1);
    assert_eq!(requests()[0], cases()["resolve"][0]["request"]);
}

#[test]
fn closing_and_opening_a_secrets_chooser_again_sends_nothing_more_until_the_answer() {
    let mut rt = chosen();
    press(&mut rt, KEEP);
    wait(&mut rt, "one resolve went", |_| requests().len() == 1);
    press(&mut rt, CANCEL);
    crate::dialog::discard::let_go_if_asked(&mut rt);
    wait(&mut rt, "the dialog closed", |rt| {
        !has_words(rt, "Choose a version of sync-listing-secret")
    });
    let button = offered(&rt, CHOOSE).unwrap();
    click(&mut rt, button);
    wait(&mut rt, "the dialog opened again", |rt| {
        has_words(rt, "Choose a version of sync-listing-secret")
    });
    press(&mut rt, &choice_key(1));
    rt.frame(0.);
    assert!(
        has_words(&rt, "Keep selected version"),
        "nothing was chosen"
    );
    press(&mut rt, KEEP);
    rt.frame(0.);
    assert_eq!(
        requests().len(),
        1,
        "a second resolve went: {:?}",
        requests()
    );
    // The first answer reads the list again and frees this opening.
    answer(
        &mut rt,
        "sync.resolve",
        &cases()["stale_resolve"]["resolve"]["response"],
    );
    wait(&mut rt, "the list is read again", |_| {
        requests()
            .first()
            .is_some_and(|message| message["method"] == "secret.list")
    });
    answer(
        &mut rt,
        "secret.list",
        &cases()["duplicates"][0]["response"],
    );
    // Positive control: this opening keeps, once, once the dialog drew its
    // values for choosing again.
    for _ in 0..10 {
        rt.frame(1. / 60.);
    }
    press(&mut rt, &choice_key(1));
    wait(&mut rt, "Studio's value is chosen", |rt| {
        has_words(rt, "Keep version from Studio")
    });
    // A second click on Keep within a double click's time is no press, so
    // the person's next Keep comes a second after the one refused above.
    for _ in 0..60 {
        rt.frame(1. / 60.);
    }
    press(&mut rt, KEEP);
    wait(&mut rt, "this opening's Keep went", |_| {
        requests().len() == 1
    });
    assert_eq!(requests()[0], cases()["resolve"][0]["request"]);
}
