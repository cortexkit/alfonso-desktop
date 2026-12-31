//! A permission filed on a computer without a key store, whose approval key
//! the Credential Vault keeps. The vault makes it without a question.

use alfonso_core::approval_registration::local::vault_kept::switch_signing;
use alfonso_core::wire::consent::ON_YOUR_PHONE;

use super::service::{CREATE, HOLDS, SIGN, refused};
use super::*;

const NOTE: &str = "permission-setup-note";

/// A window with the review of this computer's own card open, on a computer
/// without a key store.
fn opened() -> (Window, Service, Prompt, tokio::runtime::Runtime) {
    let mut w = input::window();
    let runtime = daemon_runtime();
    let (memory, _) = reset_store(&mut w, true);
    memory.have_no_store(true).unwrap();
    w.rt.update(|s, _| s.data.approval_keys.test_look());
    let prompt = prompt(&mut w);
    let service = Service::install(&mut w, &runtime, vec![card(ID)]);
    let body = list_of(&card(ID));
    let mut id = String::new();
    w.rt.update(|s, _| id = list_reply(s, None, &body));
    w.open(&id);
    (w, service, prompt, runtime)
}

/// Were the vault's signature switched off: the review offers no Allow and no
/// set-up, before the key is made and after, and still takes Decline.
#[test]
fn the_review_leaves_the_answer_to_the_phone() {
    for made in [false, true] {
        let _on = switch(true);
        let _off = switch_signing(false);
        let (mut w, service, _prompt, _runtime) = opened();
        if made {
            w.until("the set-up", |s| {
                keys(s).registration.prepare_local_setup().is_some()
            });
            w.rt.update(|s, _| {
                let which = s.windows.first_id();
                let prepared = keys(s).registration.prepare_local_setup().unwrap();
                assert!(crate::source::approval_key::presence_ui::authorize(
                    s,
                    which,
                    "row",
                    &prepared.operation(),
                    alfonso_core::gate::Press::Direct
                ));
                let now = crate::gate::now(s);
                let keys = &mut s.data.approval_keys;
                let gate = &mut s.windows.get_mut(which).gate;
                let action = keys.registration.start_local(prepared, gate, now).unwrap();
                keys.plan_local(Some(action));
            });
            w.until("this computer set up", |s| {
                keys(s).registration.local_state() == Some(LocalState::On)
            });
        }
        w.until("Decline", |s| {
            drawn(s).is_some_and(|drawn| drawn.decline.is_some())
        });
        for _ in 0..20 {
            w.rt.frame(0.);
            thread::sleep(Duration::from_millis(2));
        }
        let note = element(&w, NOTE).expect("where to answer").label;
        assert_eq!(note.as_deref(), Some(ON_YOUR_PHONE), "made: {made}");
        for key in [ALLOW, SET_UP, LINE, "permission-answer-status"] {
            assert!(element(&w, key).is_none(), "{key} with made: {made}");
        }
        service.forget_calls();
        settle_gate(&mut w);
        press(&mut w, DECLINE);
        w.until("declined", |s| opened_serial(s) == 0);
        assert_eq!(service.params(ANSWER), vec![decline_params()]);
        assert_eq!(service.count(SIGN), 0);
    }
}

/// The first Allow on that computer, up to where the vault asks the person,
/// whose answer the test then gives.
fn pressed() -> (
    Window,
    Service,
    Prompt,
    tokio::runtime::Runtime,
    tokio::sync::oneshot::Sender<Say>,
) {
    use crate::source::approval_key::grant::First;
    let (mut w, service, prompt, runtime) = opened();
    w.until("the review’s own Allow painted", |s| {
        input::button_key(s, Some(RowAction::SetUp)).is_some()
    });
    settle_gate(&mut w);
    w.rt.frame(1.);
    assert!(element(&w, LINE).is_none(), "one question needs no line");
    assert!(element(&w, NOTE).is_none());
    let own = element(&w, ALLOW).expect("the review's own Allow");
    assert!(own.label.unwrap().starts_with("Allow, "));
    let _ = crate::gate::take_authorized();
    service.forget_calls();
    let create = service.holds(CREATE);
    let signature = service.holds(SIGN);
    press(&mut w, ALLOW);
    let runs = |line: &'static str| {
        move |s: &App| {
            drawn(s).is_some_and(
                |drawn| matches!(drawn.first, Some(First::Running(step)) if step.line() == line),
            )
        }
    };
    w.until("the key being made", runs(MOMENT));
    let _ = create.send(Say::Usual);
    w.until("the vault asked to sign", |_| service.count(SIGN) == 1);
    w.rt.frame(0.);
    let line = element(&w, LINE).and_then(|line| line.label);
    assert!(
        line.as_deref().is_some_and(|line| !line.contains(" of 2")),
        "one question isn't numbered: {line:?}"
    );
    assert_eq!(service.count(ANSWER), 0);
    (w, service, prompt, runtime, signature)
}

/// One press makes the key, which asks nothing, has the vault ask about the
/// request, and answers it.
#[test]
fn a_first_allow_asks_one_question_where_the_vault_keeps_the_key() {
    let _on = switch(true);
    let (mut w, service, prompt, _runtime, signature) = pressed();
    let _ = signature.send(Say::Usual);
    w.until("the accepted answer closes the review", |s| {
        opened_serial(s) == 0
    });
    assert_eq!(service.calls(), [CREATE, LOCAL, HOLDS, LIST, SIGN, ANSWER]);
    assert_eq!(prompt.asked(), 0, "this app asks nothing itself");
    let used = crate::gate::take_authorized();
    assert_eq!(used.len(), 1, "one press: {used:?}");
    assert_eq!(used[0].kind, "approval_key.first_allow");
}

/// Saying no to that question keeps the key and sends nothing.
#[test]
fn saying_no_to_the_vaults_question_keeps_the_key() {
    let _on = switch(true);
    let (mut w, service, _prompt, _runtime, signature) = pressed();
    let _ = signature.send(Say::Body(refused("permanent", "operator_declined")));
    w.until("the ordinary answers", |s| {
        drawn(s).is_some_and(|drawn| drawn.allow.is_some() && drawn.decline.is_some())
    });
    w.rt.frame(0.);
    let line = element(&w, LINE).and_then(|line| line.label);
    assert_eq!(line.as_deref(), Some(NOT_CONFIRMED));
    assert!(service.registered());
    assert_eq!(service.count(ANSWER), 0);
    assert_eq!(service.count(SIGN), 1, "never asked again by itself");
}
