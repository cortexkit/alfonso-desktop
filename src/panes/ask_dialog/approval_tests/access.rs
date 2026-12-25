use std::collections::VecDeque;

use alfonso_core::vault_access_view as words;
use alfonso_core::wire::Op;
use alfonso_core::wire::vault_cards::home;
use subc_client_rs::CallError;
use tokio::sync::oneshot;

use super::*;
use crate::panes::ask_dialog::vault_access_scenes::{
    CONFIRMED_HOME, SCENES, home_reply, install, record,
};
use crate::source::VaultHomeReply;

const FIRST: &str = "option-1";
const SECOND: &str = "option-2";
const ALLOWED: &[u8] = include_bytes!(
    "../../../../fixtures/vault-access-cards-served-v1/answer-phone-allow-reply.json"
);
const DECLINED: &[u8] = include_bytes!(
    "../../../../fixtures/vault-access-cards-served-v1/answer-desktop-decline-reply.json"
);

type VaultResult = Result<Vec<u8>, CallError>;
type VaultLog = Rc<RefCell<Vec<(Op, Vec<u8>)>>>;

fn until(rt: &mut Runtime<App>, waiting: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..80 {
        if ready(rt) {
            return;
        }
        rt.frame(0.025);
    }
    panic!("timed out waiting for {waiting}");
}

fn access_window(
    which: &str,
    expired: bool,
    replies: Vec<VaultResult>,
) -> (Runtime<App>, String, Wire, VaultLog) {
    access_window_with_home(which, expired, replies, Some(CONFIRMED_HOME.to_vec()))
}

fn access_window_with_home(
    which: &str,
    expired: bool,
    replies: Vec<VaultResult>,
    home: Option<Vec<u8>>,
) -> (Runtime<App>, String, Wire, VaultLog) {
    let mut rt = window_of((1440., 900.));
    let ordinary = Wire::default();
    let vault = VaultLog::default();
    let read = ordinary.clone();
    let send = vault.clone();
    let card = alfonso_core::wire::consent::card(&record(which)).unwrap();
    let id = card.id.clone();
    rt.update(move |s, _| {
        install(s, card, expired);
        s.model.source = Source::Live;
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.panes.ask_dialog.vault_home_read = Some(Box::new(move |serial| {
            home.as_deref().map(|bytes| VaultHomeReply {
                serial,
                home: home::decode(bytes),
            })
        }));
        let replies = RefCell::new(VecDeque::from(replies));
        s.panes.ask_dialog.vault_wire = Some(Rc::new(move |op, bytes| {
            let (sender, receiver) = oneshot::channel();
            send.borrow_mut().push((op, bytes));
            if let Some(reply) = replies.borrow_mut().pop_front() {
                sender.send(reply).unwrap();
            }
            receiver
        }));
        s.panes.ask_dialog.approval_wire = Some(Box::new(move |request| {
            read.borrow_mut().push(request.clone());
            None
        }));
    });
    until(&mut rt, "the vault sheet", |rt| {
        rect_of(rt, FIRST).is_some()
            && !matches!(
                opened(rt).vault_home,
                crate::panes::ask_dialog::vault_home::Read::Due
            )
    });
    let _ = crate::gate::take_authorized();
    (rt, id, ordinary, vault)
}

fn approved_grant() -> Vec<u8> {
    let vectors: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/vault-access-approval-vectors-v1.1/cases.json"
    ))
    .unwrap();
    let reply = vectors["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "approve_phone_identical_resend_after_window")
        .unwrap();
    serde_json::to_vec(&reply["body"]).unwrap()
}

/// A vault that says it is on the computer the card names, and `approval`
/// about approvals from there.
fn saying(approval: &str) -> Vec<u8> {
    format!(
        r#"{{"result":{{"home":true,"home_member_id":"fed-computer:5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a"{approval}}}}}"#
    )
    .into_bytes()
}

/// Approve stands on an access card only where the vault asks the person
/// here to confirm, and one press of it sends one request. Whatever else the
/// vault says about approvals from this computer, the card offers Decline
/// alone and says that approving here is off.
#[test]
fn vault_access_is_approved_only_where_the_vault_confirms() {
    let zeros = "0".repeat(32);
    for (what, home) in [
        (
            "off",
            saying(r#","desktop_approval":{"mode":"off","device_fingerprint":null}"#),
        ),
        (
            "a mode vaults no longer have",
            saying(&format!(
                r#","desktop_approval":{{"mode":"development","device_fingerprint":"{zeros}"}}"#
            )),
        ),
        ("unreadable", saying(r#","desktop_approval":{}"#)),
        ("unsaid", saying("")),
    ] {
        let (mut rt, _, ordinary, vault) =
            access_window_with_home("grant", false, vec![], Some(home));
        until(&mut rt, "the vault's answer", |rt| {
            opened(rt).vault_home.settled().is_some()
        });
        assert!(top_of(&rt, words::APPROVE).is_none(), "{what}");
        assert!(top_of(&rt, words::DECLINE).is_some(), "{what}");
        assert!(rect_of(&rt, "approval-status").is_none(), "{what}");
        assert!(
            top_of(&rt, approval::grants::APPROVING_OFF).is_some(),
            "{what}"
        );
        assert!(top_of(&rt, words::NOT_VAULT_HOME).is_none(), "{what}");
        number(&mut rt, "2");
        assert!(vault.borrow().is_empty(), "{what}: the vault was asked");
        assert!(ordinary.borrow().is_empty(), "{what}: the card answered");
    }

    let (mut rt, id, ordinary, vault) = access_window(
        "grant",
        false,
        vec![Ok(approved_grant()), Ok(ALLOWED.to_vec())],
    );
    assert!(top_of(&rt, words::APPROVE).is_some());
    assert!(top_of(&rt, words::DECLINE).is_some());
    assert!(top_of(&rt, approval::grants::APPROVING_OFF).is_none());
    number(&mut rt, "1");
    until(&mut rt, "the approved line", |rt| {
        top_of(rt, "Approved. It can use this access now.").is_some()
    });
    assert!(ordinary.borrow().is_empty());
    assert_eq!(
        vault.borrow().iter().map(|(op, _)| *op).collect::<Vec<_>>(),
        [Op::VaultAccessApprove, Op::ConsentAnswer]
    );
    assert_eq!(
        crate::gate::take_authorized(),
        [approval::operation(&id, words::APPROVE)]
    );
    assert!(!rt.state.data.approvals.cards.contains_key(&id));
    assert_eq!(rt.state.panes.ask_dialog.next_vault_home, 1);
}

/// While the vault hasn't answered, the card offers no Approve and refuses
/// nothing. Its answer brings Approve, and the one press made then sends one
/// request.
#[test]
fn a_late_vault_answer_brings_approve_and_one_press_sends_once() {
    let (mut rt, id, ordinary, vault) = access_window_with_home(
        "grant",
        false,
        vec![Ok(approved_grant()), Ok(ALLOWED.to_vec())],
        None,
    );
    let crate::panes::ask_dialog::vault_home::Read::Asked(serial) = opened(&rt).vault_home else {
        panic!("the vault isn't being asked")
    };
    assert!(top_of(&rt, words::APPROVE).is_none());
    assert!(rect_of(&rt, "approval-status").is_none());
    assert!(top_of(&rt, words::NOT_VAULT_HOME).is_none());
    number(&mut rt, "2");
    assert!(vault.borrow().is_empty() && ordinary.borrow().is_empty());

    rt.update(move |s, _| {
        s.data.vault_home_replies.push(VaultHomeReply {
            serial,
            home: home::decode(CONFIRMED_HOME),
        });
    });
    until(&mut rt, "Approve", |rt| {
        top_of(rt, words::APPROVE).is_some()
    });
    assert!(vault.borrow().is_empty(), "nothing goes without a press");
    number(&mut rt, "1");
    until(&mut rt, "the approved line", |rt| {
        top_of(rt, "Approved. It can use this access now.").is_some()
    });
    number(&mut rt, "1");
    assert_eq!(
        vault.borrow().iter().map(|(op, _)| *op).collect::<Vec<_>>(),
        [Op::VaultAccessApprove, Op::ConsentAnswer],
        "one request to the vault, then the card's answer"
    );
    assert!(ordinary.borrow().is_empty());
    assert_eq!(
        crate::gate::take_authorized(),
        [approval::operation(&id, words::APPROVE)]
    );
}

#[test]
fn vault_approval_hides_approve_on_a_home_member_mismatch() {
    let (rt, _, _, _) =
        access_window_with_home("four", false, vec![], Some(home_reply("home.self.named")));
    assert_no_home_approval(&rt);
}

#[test]
fn vault_approval_hides_approve_when_this_computer_is_not_home() {
    let (rt, _, _, _) =
        access_window_with_home("four", false, vec![], Some(home_reply("home.remote.named")));
    assert_no_home_approval(&rt);
}

#[test]
fn vault_approval_hides_approve_when_home_read_is_refused() {
    let (rt, _, _, _) = access_window_with_home(
        "four",
        false,
        vec![],
        Some(home_reply("home.refused.not_phone_route")),
    );
    assert_no_home_approval(&rt);
}

#[test]
fn vault_approval_declines_while_home_read_is_pending() {
    let (mut rt, _, ordinary, vault) = access_window_with_home("four", false, vec![], None);
    assert!(matches!(
        opened(&rt).vault_home,
        crate::panes::ask_dialog::vault_home::Read::Asked(_)
    ));
    assert!(top_of(&rt, words::APPROVE).is_none());
    assert!(
        top_of(&rt, words::NOT_VAULT_HOME).is_none(),
        "a pending home read must not show the home notice"
    );
    assert!(top_of(&rt, words::DECLINE).is_some());
    number(&mut rt, "1");
    until(&mut rt, "the Decline answer while home is unproven", |_| {
        !ordinary.borrow().is_empty()
    });
    assert_eq!(sent(&ordinary)["params"]["choiceId"], "decline");
    assert!(vault.borrow().is_empty());
}

fn assert_no_home_approval(rt: &Runtime<App>) {
    assert!(
        top_of(rt, words::APPROVE).is_none(),
        "unproven vault home must hide Approve"
    );
    assert!(top_of(rt, words::NOT_VAULT_HOME).is_some());
    assert!(top_of(rt, words::DECLINE).is_some());
}

#[test]
fn vault_approval_draws_an_isolated_escape_and_reveals_a_long_selector() {
    let sample = |name| SCENES.iter().find(|(scene, _)| *scene == name).unwrap().1;
    let mut rt = window_of((1440., 900.));
    rt.update(move |s, _| sample("vault-access-bidi-selector")(s));
    let escaped = "See that \u{2068}apikey:before⟨U+202E⟩after\u{2069} exists, without reading it";
    until(&mut rt, "the isolated escape", |rt| {
        top_of(rt, escaped).is_some()
    });
    rt.update(move |s, _| sample("vault-access-long-selector")(s));
    let phrase = |length| {
        format!(
            "See that \u{2068}apikey:{}\u{2069} exists, without reading it",
            &"orchard".repeat(28)[..length]
        )
    };
    let preview = phrase(113);
    let full = phrase(193);
    until(&mut rt, "the 120-character selector", |rt| {
        top_of(rt, &preview).is_some()
    });
    assert!(top_of(&rt, &full).is_none());
    hit(&mut rt, "access-grant-1-show-all", 0.);
    until(&mut rt, "the full selector", |rt| {
        top_of(rt, &full).is_some()
    });
    assert!(rect_of(&rt, "access-grant-1-show-all").is_none());
}

#[test]
fn vault_access_decline_is_one_press_and_never_asks_the_vault() {
    let (mut rt, id, ordinary, vault) = access_window("zero", false, vec![]);
    hit(&mut rt, SECOND, 0.);
    until(&mut rt, "the Decline answer", |_| {
        !ordinary.borrow().is_empty()
    });
    let taken: Value = serde_json::from_slice(DECLINED).unwrap();
    assert_eq!(
        sent(&ordinary)["params"]["choiceId"],
        taken["result"]["elicitation"]["answeredChoiceId"]
    );
    assert_eq!(sent(&ordinary)["params"]["elicitationId"], id);
    assert!(vault.borrow().is_empty());
    assert_eq!(
        crate::gate::take_authorized(),
        [approval::operation(&id, words::DECLINE)]
    );
    reply(&mut rt, &ordinary, Ok(Answered::Taken));
    until(&mut rt, "the card to close", |rt| {
        rt.state.windows.first().dialog.is_none()
    });
}

#[test]
fn vault_access_unreadable_offers_decline_only() {
    let (mut rt, id, ordinary, vault) = access_window_with_home(
        "unreadable",
        false,
        vec![],
        Some(home_reply("home.refused.not_phone_route")),
    );
    assert!(top_of(&rt, words::UNREADABLE).is_some());
    assert!(top_of(&rt, words::APPROVE).is_none());
    assert!(
        top_of(&rt, words::NOT_VAULT_HOME).is_none(),
        "an unreadable card must not show the home notice"
    );
    assert!(top_of(&rt, "Four Grants Plugin").is_none());
    assert!(rect_of(&rt, SECOND).is_none());
    number(&mut rt, "1");
    until(&mut rt, "the unreadable card's Decline answer", |_| {
        !ordinary.borrow().is_empty()
    });
    assert_eq!(sent(&ordinary)["params"]["choiceId"], "decline");
    assert_eq!(
        crate::gate::take_authorized(),
        [approval::operation(&id, words::DECLINE)]
    );
    assert!(vault.borrow().is_empty());
}

#[test]
fn vault_access_clock_expired_decline_closes_without_sending() {
    let (mut rt, id, ordinary, vault) = access_window("four", true, vec![]);
    assert!(top_of(&rt, words::EXPIRED).is_some());
    assert!(top_of(&rt, words::APPROVE).is_none());
    assert!(rect_of(&rt, "approval-deadline").is_none());
    number(&mut rt, "1");
    assert!(
        ordinary.borrow().is_empty() && vault.borrow().is_empty(),
        "expired Decline must not write"
    );
    until(&mut rt, "the expired card to close", |rt| {
        rt.state.windows.first().dialog.is_none()
    });
    assert_eq!(
        crate::gate::take_authorized(),
        [approval::operation(&id, words::DECLINE)]
    );
    assert!(
        rt.state.data.approvals.cards.contains_key(&id),
        "the list follows Cingulate's next read"
    );
}

#[test]
fn vault_access_lost_reply_try_again_sends_same_bytes() {
    let lost = Err(CallError::OutcomeUnknown("test lost reply".into()));
    let (mut rt, id, ordinary, vault) = access_window(
        "grant",
        false,
        vec![lost, Ok(approved_grant()), Ok(ALLOWED.to_vec())],
    );
    number(&mut rt, "1");
    until(&mut rt, "Try again", |rt| top_of(rt, "Try again").is_some());
    assert!(top_of(&rt, words::LOST).is_some());
    assert!(top_of(&rt, words::DECLINE).is_none());
    assert_eq!(vault.borrow().len(), 1, "nothing is retried by itself");
    number(&mut rt, "1");
    until(&mut rt, "the approved line", |rt| {
        top_of(rt, "Approved. It can use this access now.").is_some()
    });
    let log = vault.borrow();
    assert_eq!(log.len(), 3);
    assert_eq!(
        log[0], log[1],
        "Try again must replay the original vault request bytes"
    );
    assert_eq!(log[2].0, Op::ConsentAnswer);
    assert!(ordinary.borrow().is_empty());
    assert_eq!(
        crate::gate::take_authorized(),
        [
            approval::operation(&id, words::APPROVE),
            approval::operation(&id, words::APPROVE)
        ]
    );
}

/// Approve on the vault access card pressed by `press`: the requests that
/// went to the vault, how many ordinary answers went, the operations the
/// window's gate passed, and whether the card is still listed.
fn approve_by(press: impl Fn(&mut Runtime<App>)) -> (Vec<Op>, usize, Vec<Operation>, bool) {
    let (mut rt, id, ordinary, vault) = access_window(
        "grant",
        false,
        vec![Ok(approved_grant()), Ok(ALLOWED.to_vec())],
    );
    press(&mut rt);
    for _ in 0..40 {
        rt.frame(0.025);
    }
    let ops = vault.borrow().iter().map(|(op, _)| *op).collect();
    (
        ops,
        ordinary.borrow().len(),
        crate::gate::take_authorized(),
        rt.state.data.approvals.cards.contains_key(&id),
    )
}

#[test]
fn return_on_a_focused_approve_answers_as_its_number_key_does() {
    use super::return_keys::{physical_number, return_on};
    let by_number = approve_by(|rt| physical_number(rt, '1'));
    assert_eq!(by_number.0, [Op::VaultAccessApprove, Op::ConsentAnswer]);
    assert_eq!(by_number.2.len(), 1, "one press passes the gate");
    let by_return = approve_by(|rt| return_on(rt, FIRST));
    assert_eq!(by_return, by_number, "Return on the focused Approve");
}
