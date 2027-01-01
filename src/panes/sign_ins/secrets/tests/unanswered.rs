//! What the Secrets page does where nobody tells it how something went: a
//! write whose answer never came, one that waits for the person, and a
//! computer that is still catching up with the others.

use alfonso_core::panes::computer_check;
use alfonso_core::sign_ins::secrets as rules;
use alfonso_core::wire::secrets::Failure;

use super::*;

/// Answers the one waiting request, `method`, as a call that ran out of time.
pub(super) fn unanswered(rt: &mut Runtime<App>, method: &str) {
    let (purpose, message) = REQUESTS.with_borrow_mut(|requests| {
        assert_eq!(requests.len(), 1, "exactly one request waits");
        requests.pop().unwrap()
    });
    assert_eq!(message["method"], method);
    rt.update(move |s, tx| driver::receive(s, purpose, Err(Failure::Unanswered), tx));
}

fn asked() -> usize {
    REQUESTS.with_borrow(Vec::len)
}

/// The vault may have kept the secret although its answer was lost: the list
/// is read again and the form doesn't ask for the same secret once more.
#[test]
fn secrets_window_a_store_without_an_answer_says_to_look_at_the_list_first() {
    let mut rt = local_window();
    press(&mut rt, draw::ADD_KEY);
    type_at(&mut rt, form::NAME, "travel");
    type_at(&mut rt, "secrets-host-0", "x.test");
    type_at(&mut rt, form::VALUE, "desktop-store-test-value");
    key(&mut rt, Key::Enter);
    wait(&mut rt, "the Store question opened", |rt| {
        has_words(rt, "Store travel?")
    });
    press(&mut rt, draw::CONFIRM);
    unanswered(&mut rt, "operator.op");
    reply(&mut rt, "secret.list", LIST);
    wait(&mut rt, "the form says what to do", |rt| {
        has_words(rt, rules::STORE_UNANSWERED)
    });
    assert!(
        !rt.elements().iter().any(|e| e
            .text
            .as_deref()
            .is_some_and(|text| text.contains("type it again"))),
        "nothing asks for the secret a second time"
    );
    quiet("a store is never sent again by itself");
}

/// The page says that it waits for the person while the vault may be asking
/// them, and where the answer was lost it points at the list it read again.
#[test]
fn secrets_window_a_delete_waits_for_the_person_and_reads_the_list_when_unanswered() {
    let mut rt = local_window();
    press(&mut rt, "secrets-1-disclose-desktop-key");
    press(&mut rt, "secrets-delete");
    reply(&mut rt, "secret.delete", DELETE_PREVIEW);
    wait(&mut rt, "Delete asks first", |rt| {
        has_words(rt, "Delete desktop-key?")
    });
    assert!(!has_words(&rt, computer_check::WAITING));
    press(&mut rt, draw::CONFIRM);
    wait(&mut rt, "the confirmation says it’s deleting", |rt| {
        has_words(rt, "Deleting…")
    });
    REQUESTS.with_borrow(|requests| {
        let (purpose, _) = &requests[0];
        assert_eq!(
            purpose.options().timeout.as_secs(),
            300,
            "the vault may wait 290 seconds for the person"
        );
    });
    unanswered(&mut rt, "secret.delete");
    wait(&mut rt, "the page says that it can't tell", |rt| {
        has_words(
            rt,
            "Couldn’t tell whether desktop-key was deleted. Look at the list before trying again.",
        )
    });
    assert!(!has_words(&rt, computer_check::WAITING));
    assert!(!has_words(&rt, "Deleting…"));
    reply(&mut rt, "secret.list", LIST);
    quiet("a delete is never sent again by itself");
}

/// The list of a computer still catching up with the others, as the vault
/// recorded it.
fn catching_up(rt: &mut Runtime<App>) {
    let listed = serde_json::json!({"reply": fleet_scenes::case("catch_up_incomplete")});
    reply(rt, "secret.list", &listed.to_string());
}

/// Nobody tells the page when this computer has caught up, so it asks again
/// by itself, further apart each time, until the list says so.
#[test]
fn secrets_window_reads_the_list_again_while_this_computer_catches_up() {
    let mut rt = window(HOME);
    catching_up(&mut rt);
    let catching = rules::fleet::CATCHING_UP;
    wait(&mut rt, "the page says it is catching up", |rt| {
        has_words(rt, catching)
    });
    let later = |rt: &mut Runtime<App>, seconds: f64| {
        rt.frame(seconds);
        for _ in 0..5 {
            rt.frame(1. / 60.);
        }
    };
    later(&mut rt, 29.);
    assert_eq!(asked(), 0, "not yet");
    later(&mut rt, 2.);
    assert_eq!(asked(), 1, "asked again after half a minute");
    catching_up(&mut rt);
    later(&mut rt, 31.);
    assert_eq!(asked(), 0, "further apart the second time");
    later(&mut rt, 31.);
    reply(&mut rt, "secret.list", LIST);
    wait(&mut rt, "caught up", |rt| !has_words(rt, catching));
    later(&mut rt, 1_000.);
    quiet("a list that is caught up is left alone");
}

/// The vault reports nothing to an open page, so what changed elsewhere shows
/// once the person comes back to a window that shows it.
#[test]
fn secrets_window_reads_the_list_when_the_person_comes_back_to_it() {
    let mut rt = local_window();
    let focus = |rt: &mut Runtime<App>, focused: bool| {
        rt.window_focus(focused);
        for _ in 0..5 {
            rt.frame(1. / 60.);
        }
    };
    focus(&mut rt, false);
    quiet("nothing is read for a window behind others");
    focus(&mut rt, true);
    reply(&mut rt, "secret.list", LIST);
    focus(&mut rt, true);
    quiet("once for each return");
}

/// The connection the page's requests went over goes.
fn disconnect(rt: &mut Runtime<App>) {
    // A test's page has no connection, so holding a number of one that isn't
    // there is what a page holds whose connection has just gone.
    rt.update(|s, _| s.panes.sign_ins.secrets.driver.epoch = Some(1));
    for _ in 0..5 {
        rt.frame(1. / 60.);
    }
    assert!(!rt.state.panes.sign_ins.secrets.busy);
    // Its answer comes too late to say anything.
    REQUESTS.with_borrow_mut(Vec::clear);
}

/// Reads the page again, as once a connection is back.
fn back(rt: &mut Runtime<App>) {
    rt.update(driver::refresh);
    reply(rt, "secret.home", HOME);
    reply(rt, "secret.list", LIST);
    rt.frame(1. / 60.);
}

const DELETE_UNSURE: &str =
    "Couldn’t tell whether desktop-key was deleted. Look at the list before trying again.";

/// Types the secret `travel` into the form and confirms its Store.
fn store(rt: &mut Runtime<App>) {
    press(rt, draw::ADD_KEY);
    type_at(rt, form::NAME, "travel");
    type_at(rt, "secrets-host-0", "x.test");
    type_at(rt, form::VALUE, "desktop-store-test-value");
    key(rt, Key::Enter);
    wait(rt, "the Store question opened", |rt| {
        has_words(rt, "Store travel?")
    });
    press(rt, draw::CONFIRM);
}

/// Confirms deleting `desktop-key`, up to the vault's own check.
fn delete(rt: &mut Runtime<App>) {
    if rect_of(rt, "secrets-delete").is_none() {
        press(rt, "secrets-1-disclose-desktop-key");
    }
    press(rt, "secrets-delete");
    reply(rt, "secret.delete", DELETE_PREVIEW);
    wait(rt, "Delete asks first", |rt| {
        has_words(rt, "Delete desktop-key?")
    });
    press(rt, draw::CONFIRM);
}

#[test]
fn a_storage_error_after_saving_reads_the_list_without_requesting_the_secret_again() {
    for transport in [false, true] {
        let mut rt = local_window();
        store(&mut rt);
        if transport {
            let (purpose, message) = REQUESTS.with_borrow_mut(|calls| calls.pop().unwrap());
            assert_eq!(message["params"]["op"], "admin.secret_put");
            let failure = Failure::Refused {
                code: "store_error".into(),
                remedy_member: None,
                key_unusable: None,
            };
            rt.update(|s, tx| driver::receive(s, purpose, Err(failure), tx));
        } else {
            reply(
                &mut rt,
                "operator.op",
                r#"{"reply":{"result":{"error":{"code":"store_error","class":"transient"}}}}"#,
            );
        }
        assert_eq!(asked(), 1, "a storage error must refresh the list");
        reply(&mut rt, "secret.list", LIST);
        wait(&mut rt, "no proof of rollback", |rt| {
            has_words(rt, rules::STORE_UNANSWERED)
        });
        assert!(!rt.elements().iter().any(|e| {
            e.text
                .as_deref()
                .is_some_and(|t| t.contains("Nothing changed") || t.contains("type it again"))
        }));
        quiet("a new list cannot trigger a second save");
        disconnect(&mut rt);
        back(&mut rt);
        assert!(has_words(&rt, rules::STORE_UNANSWERED));
    }
}

/// A save whose connection goes closes the form, as a save that went through
/// does: the page says that it may not have, also when the failed call is
/// heard of before the connection is seen to go.
#[test]
fn secrets_window_a_store_lost_with_its_connection_is_named() {
    for heard_first in [false, true] {
        let mut rt = local_window();
        store(&mut rt);
        if heard_first {
            unanswered(&mut rt, "operator.op");
        }
        disconnect(&mut rt);
        assert!(rt.state.panes.sign_ins.secrets.add.is_none());
        back(&mut rt);
        assert!(has_words(&rt, rules::STORE_UNANSWERED), "{heard_first}");
    }
}

#[test]
fn a_storage_error_on_the_preview_never_initiates_a_deletion() {
    let mut rt = local_window();
    press(&mut rt, "secrets-1-disclose-desktop-key");
    press(&mut rt, "secrets-delete");
    reply(
        &mut rt,
        "secret.delete",
        r#"{"reply":{"result":{"error":{"code":"store_error"}}}}"#,
    );
    let page = &rt.state.panes.sign_ins.secrets;
    assert!(page.question.is_none());
    assert!(page.notice.is_some());
    assert_ne!(page.notice.as_deref(), Some(DELETE_UNSURE));
    quiet("a preview cannot issue the deletion");
}

#[test]
fn a_storage_error_after_delete_confirmation_does_not_prove_rollback() {
    let mut rt = local_window();
    delete(&mut rt);
    reply(
        &mut rt,
        "secret.delete",
        r#"{"reply":{"result":{"error":{"code":"store_error"}}}}"#,
    );
    reply(&mut rt, "secret.list", LIST);
    assert_eq!(
        rt.state.panes.sign_ins.secrets.notice.as_deref(),
        Some(DELETE_UNSURE)
    );
    quiet("read the list once without reissuing the deletion");
    disconnect(&mut rt);
    back(&mut rt);
    assert!(has_words(&rt, DELETE_UNSURE));
}

/// The line of an earlier delete never stands for one whose answer was lost.
#[test]
fn secrets_window_a_delete_lost_with_its_connection_is_named() {
    for heard_first in [false, true] {
        let mut rt = local_window();
        rt.update(|s, _| s.panes.sign_ins.secrets.notice = Some("Deleted github.".into()));
        delete(&mut rt);
        if heard_first {
            unanswered(&mut rt, "secret.delete");
        }
        disconnect(&mut rt);
        back(&mut rt);
        assert!(has_words(&rt, DELETE_UNSURE), "{heard_first}");
        assert!(!has_words(&rt, "Deleted github."), "{heard_first}");
    }
}

/// What the page said of a finished write goes with the next write, and once
/// the person leaves the tab.
#[test]
fn secrets_window_old_news_goes_with_the_next_write_and_on_leaving() {
    let deleted = "Deleted desktop-key.";
    let mut rt = local_window();
    delete(&mut rt);
    reply(&mut rt, "secret.delete", DELETED);
    reply(&mut rt, "secret.list", LIST);
    wait(&mut rt, "the page says so", |rt| has_words(rt, deleted));
    store(&mut rt);
    reply(&mut rt, "operator.op", STORED);
    reply(&mut rt, "secret.list", LIST);
    wait(&mut rt, "the form closed", |rt| {
        rt.state.panes.sign_ins.secrets.add.is_none()
    });
    assert!(!has_words(&rt, deleted), "the secret may be back by now");

    let mut rt = local_window();
    rt.update(|s, _| s.panes.sign_ins.secrets.notice = Some(deleted.into()));
    wait(&mut rt, "the line", |rt| has_words(rt, deleted));
    rt.update(|s, tx| super::super::select(s, false, tx));
    rt.frame(1. / 60.);
    assert!(rt.state.panes.sign_ins.secrets.notice.is_none());
}
