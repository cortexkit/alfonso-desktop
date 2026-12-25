//! The page that asks before a saved sign-in gets another account, in a
//! window: shown from the vault's recorded failure in the place of the
//! sign-in's steps, answered by pointer and by key, and gone when the row
//! is another sign-in.

use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::{
    App, ROUTE, Section, TITLE, WriteId, WriteKind, click, drawn, event, focused, key, last_start,
    place_rows, press, rect_of, refresh, reply, row_key, scenes, session, start_row, wait, window,
    writes,
};
use crate::panes::sign_ins::other_account::{KEEP, REPLACE};

const TITLE_LINE: &str = "You signed in with a different account";
const SAVED: &str =
    "Alfonso keeps the sign-in of person@example.com. Replace it with the account you just used?";
const ORDINARY: &str = "You signed in to a different account. Nothing was changed.";

/// The vault's recorded answers to the start `id`, which end it because
/// the person used another account.
pub(super) fn used_another_account(rt: &mut Runtime<App>, id: WriteId) {
    let (started, events) = scenes::other_account::recorded();
    reply(rt, id, started);
    for frame in events {
        event(rt, frame);
    }
}

/// The page under ChatGPT's row, its Keep holding the keyboard.
fn asked() -> Runtime<App> {
    let mut rt = window();
    let id = start_row(&mut rt, "test-account", "sign-in-again");
    used_another_account(&mut rt, id);
    wait(&mut rt, "Keep has the keyboard", |rt| {
        focused(rt).as_deref() == Some(KEEP)
    });
    rt
}

/// Whether the control keyed `key` is drawn whole, no part of it cut off.
fn whole(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements().iter().any(|e| {
        !e.exiting
            && e.key.as_deref() == Some(key)
            && e.visible[3] > 0.
            && e.visible[3] >= e.rect[3] - 0.5
    })
}

fn starts() -> Vec<Value> {
    ROUTE.with_borrow(|route| {
        route
            .writes
            .iter()
            .filter(|(_, kind, _)| *kind == WriteKind::Start)
            .map(|(_, _, body)| body.clone().unwrap()["params"].clone())
            .collect()
    })
}

/// The page is gone, the row shows as it did before the sign-in, nothing
/// is said about it, and nothing was sent but the first start.
fn back_to_the_list(rt: &mut Runtime<App>) {
    wait(rt, "the page went", |rt| rect_of(rt, KEEP).is_none());
    assert!(!drawn(rt, TITLE_LINE));
    let vault = &rt.state.panes.sign_ins.vault;
    assert!(vault.panel().is_none());
    assert_eq!(vault.row_notice("test-account"), None);
    assert_eq!(vault.list_notice(), None);
    assert_eq!(writes(), [WriteKind::Start]);
}

#[test]
fn other_account_is_asked_in_the_place_of_the_failed_sign_in() {
    let rt = asked();
    for line in [
        TITLE_LINE,
        SAVED,
        "What your Fonsos may do with this sign-in stays allowed, and then counts for the new account.",
        "You sign in once more in the browser, because nothing of the last sign-in was kept.",
        "Keep person@example.com",
        "Replace and sign in",
    ] {
        assert!(drawn(&rt, line), "{line}");
    }
    assert!(!drawn(&rt, ORDINARY));
    assert!(!drawn(&rt, super::words::FAILURE_TITLE));
    assert!(rect_of(&rt, session::RETRY).is_none());
    assert!(rect_of(&rt, session::CLOSE).is_none());
    let row = rect_of(&rt, &row_key(1, Section::AiModels, "test-account")).unwrap();
    let keep = rect_of(&rt, KEEP).unwrap();
    let replace = rect_of(&rt, REPLACE).unwrap();
    for [x, y, w, h] in [keep, replace] {
        assert!(x >= row[0] && x + w <= row[0] + row[2] && y > row[1]);
        assert!(h > 0.);
    }
    assert!(keep[0] < replace[0], "Keep stands first");
    assert_eq!(writes(), [WriteKind::Start]);
}

#[test]
fn other_account_keep_by_pointer_return_and_escape_changes_nothing() {
    let mut rt = asked();
    press(&mut rt, KEEP);
    back_to_the_list(&mut rt);

    let mut rt = asked();
    key(&mut rt, Key::Enter);
    back_to_the_list(&mut rt);

    let mut rt = asked();
    key(&mut rt, Key::Escape);
    back_to_the_list(&mut rt);

    // Also with the keyboard on the other answer.
    let mut rt = asked();
    key(&mut rt, Key::Tab);
    assert_eq!(focused(&rt).as_deref(), Some(REPLACE));
    key(&mut rt, Key::Escape);
    back_to_the_list(&mut rt);
}

#[test]
fn other_account_replace_starts_one_session_with_the_yes_and_its_waiting_page() {
    let mut rt = asked();
    let rect = rect_of(&rt, REPLACE).unwrap();
    click(&mut rt, rect);
    click(&mut rt, rect);
    let first = json!({"id": "test-account", "replace": true});
    let allowed = json!({"id": "test-account", "replace": true, "replace_account": true});
    assert_eq!(starts(), [first.clone(), allowed.clone()]);
    assert!(rect_of(&rt, REPLACE).is_none());

    let (started, _) = scenes::other_account::recorded();
    reply(&mut rt, last_start(), started);
    wait(&mut rt, "the waiting page is the ordinary one", |rt| {
        rect_of(rt, session::PAGE).is_some() && rect_of(rt, session::CLOSE).is_some()
    });
    key(&mut rt, Key::Escape);
    assert_eq!(
        writes(),
        [WriteKind::Start, WriteKind::Start, WriteKind::Cancel]
    );

    // By key: Return on Replace, held down, starts one session too.
    let mut rt = asked();
    key(&mut rt, Key::Tab);
    key(&mut rt, Key::Enter);
    rt.repeat_key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(0.);
    assert_eq!(starts(), [first, allowed]);
}

#[test]
fn other_account_after_a_yes_shows_the_ordinary_failure_and_no_second_page() {
    let mut rt = asked();
    press(&mut rt, REPLACE);
    used_another_account(&mut rt, last_start());
    wait(&mut rt, "the ordinary failure", |rt| drawn(rt, ORDINARY));
    assert!(!drawn(&rt, TITLE_LINE));
    assert!(rect_of(&rt, KEEP).is_none());
    assert_eq!(starts().len(), 2, "nothing starts by itself");
    press(&mut rt, session::RETRY);
    assert!(starts()[2].get("replace_account").is_none());
}

#[test]
fn other_account_page_goes_when_the_row_under_it_is_another_sign_in() {
    let other = |field: &str, value: Value| {
        let mut rows = place_rows();
        rows[0][field] = value;
        rows
    };
    for rows in [
        other("identity", json!("someone-else@example.com")),
        other("incarnation", json!("another")),
        place_rows()[1..].to_vec(),
    ] {
        let mut rt = asked();
        refresh(&mut rt, json!({"rows": rows}));
        back_to_the_list(&mut rt);
    }
    // A list that says the same leaves the page and its keyboard alone.
    let mut rt = asked();
    refresh(&mut rt, json!({"rows": place_rows()}));
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
    assert!(drawn(&rt, SAVED));
    assert_eq!(focused(&rt).as_deref(), Some(KEEP));
}

#[test]
fn other_account_without_a_name_keeps_the_saved_one() {
    let mut rt = window();
    let mut rows = place_rows();
    rows[0]["identity"] = Value::Null;
    refresh(&mut rt, json!({"rows": rows}));
    let id = start_row(&mut rt, "test-account", "sign-in-again");
    used_another_account(&mut rt, id);
    wait(&mut rt, "the unnamed page", |rt| {
        drawn(rt, "Keep the saved one")
    });
    assert!(drawn(
        &rt,
        "Alfonso keeps another account’s sign-in. Replace it with the account you just used?"
    ));
    assert_eq!(rt.state.view_of(crate::state::FIRST).template_name(), TITLE);
}

/// Under a Catalog review's row the page takes the keyboard in the review's
/// dialog, so Return answers it and never presses the dialog's own button.
/// The review stays open. In a window of ordinary height the row stands low
/// in the dialog, and the page comes into sight whole.
#[test]
fn other_account_under_a_reviews_row_has_the_dialogs_keyboard() {
    use crate::panes::sign_ins::{connect_rescope_keys::continue_key, connect_samples};

    ROUTE.with_borrow_mut(|route| *route = Default::default());
    let mut rt = super::super::mount_scene("catalog-plugin-rescope-picked", (1280., 800.));
    rt.update(|s, _| {
        *s.windows.first_mut().gate = super::Gate::settled(crate::gate::now(s));
        s.panes.sign_ins.run_effect = Some(|_, effect, _| super::record(effect));
    });
    let need = connect_samples::open_review_needs(&rt.state)
        .into_iter()
        .find(|need| need.provider == "google-workspace")
        .unwrap();
    let go_on = |rt: &mut Runtime<App>| {
        let control = continue_key(&need);
        rt.update(move |_, tx| {
            tx.scroll_into_view(control.clone());
            tx.focus(control, true);
        });
        rt.frame(1.);
        key(rt, Key::Enter);
        used_another_account(rt, last_start());
        wait(rt, "Keep has the dialog's keyboard, in sight", |rt| {
            focused(rt).as_deref() == Some(KEEP) && [KEEP, REPLACE].iter().all(|key| whole(rt, key))
        });
    };
    go_on(&mut rt);
    key(&mut rt, Key::Tab);
    assert_eq!(focused(&rt).as_deref(), Some(REPLACE));
    key(&mut rt, Key::Escape);
    wait(&mut rt, "the row offers its accounts again", |rt| {
        rect_of(rt, KEEP).is_none() && rect_of(rt, &continue_key(&need)).is_some()
    });

    go_on(&mut rt);
    key(&mut rt, Key::Enter);
    wait(&mut rt, "Return kept the saved account", |rt| {
        rect_of(rt, KEEP).is_none() && rect_of(rt, &continue_key(&need)).is_some()
    });
    assert_eq!(starts().len(), 2);
    assert!(
        starts()
            .iter()
            .all(|params| params.get("replace_account").is_none())
    );
}
