//! A message that waits for a paired computer goes again by itself over the
//! link that computer has then, and never anywhere the person didn't send it.

use alfonso_core::wire::outbox::{CHAT_CHANGED_SINCE, MOVED_SINCE, SavedMessage, Sent};
use alfonso_core::wire::unsent::{CLOSED_WHILE_SENDING, COULDNT_BE_SENT};

use super::*;
use crate::state::chat_unsent::Onward;

fn asleep() -> Arc<Recorder> {
    let computer = computer(&[&focus_agent()]);
    computer.answer_when(
        SEND,
        json!({}),
        Err(PairedError::NotSent(PairedFailure::CannotBeReached)),
    );
    computer
}

fn awake() -> Arc<Recorder> {
    let computer = computer(&[&focus_agent()]);
    computer.reply(SEND, TAKEN);
    computer
}

fn message(rt: &Runtime<App>) -> Option<&Sent> {
    rt.state.data.outbox.sent.last()
}

fn waits(rt: &Runtime<App>) -> bool {
    message(rt).is_some_and(Sent::resends)
}

/// Sends the words to the workshop, which can't be reached, and returns the
/// request that never got there.
fn sent_to_sleep(w: &mut Paired, workshop: &Recorder) -> Value {
    draft(w);
    press(w, "send");
    w.until("the waiting message", waits);
    assert_only_paired(w, workshop, SEND)
}

/// Lets the message's wait run out as often as `tries`, with the answers of
/// the computers' own threads in between.
fn let_it_try(w: &mut Paired, tries: usize) {
    for _ in 0..tries {
        w.rt.frame(6.);
        w.idle();
    }
}

fn hold_at(w: &mut Paired, computer: (&str, &str, &str), link: &Arc<Recorder>) {
    let agent = w.agent.clone();
    let (fingerprint, box_id, name) = computer;
    w.hold_elsewhere(&agent, &[(fingerprint, box_id, Some(link))], (box_id, name));
}

/// The window as it opens after a restart: the message as the drafts file
/// kept it, and the Fonso on `computer`.
fn reopened(
    kept: &[SavedMessage],
    computer: (&str, &str, &str),
    link: Option<&Arc<Recorder>>,
) -> Paired {
    let (fingerprint, box_id, name) = computer;
    window_with(|s, agent| {
        place_elsewhere(s, agent, &[(fingerprint, box_id, link)], (box_id, name));
        s.data
            .outbox
            .restore_kept(agent, kept, CLOSED_WHILE_SENDING);
    })
}

fn kept(w: &Paired) -> Vec<SavedMessage> {
    let kept = w.rt.state.data.outbox.kept();
    let file = serde_json::to_string(&kept[&w.agent]).unwrap();
    serde_json::from_str(&file).unwrap()
}

fn settle_gate(w: &mut Paired) {
    w.rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
}

const AT_THE_WORKSHOP: (&str, &str, &str) = (WORKSHOP, WORKSHOP_BOX, "Workshop");
const AT_THE_SHED: (&str, &str, &str) = (SHED, SHED_BOX, "Shed");

#[test]
fn a_waiting_message_goes_over_a_new_link_to_the_same_computer() {
    let before = asleep();
    let mut w = linked(&before);
    let request = sent_to_sleep(&mut w, &before);
    let link = message(&w.rt).unwrap().binding;
    crate::gate::take_authorized();

    let after = awake();
    hold_at(&mut w, AT_THE_WORKSHOP, &after);
    let home = remote_home(&w.agent);
    let agent = w.agent.clone();
    w.until("the Fonso's chat over the new link", |rt| {
        rt.state.data.chat_of(&agent) == Some(home.clone())
    });
    assert_ne!(w.rt.state.data.chat_at(&agent).place.number(), link);
    let_it_try(&mut w, 2);
    w.until("the receipt", |rt| {
        message(rt).is_some_and(|sent| sent.state == SendState::Taken)
    });
    assert_eq!(assert_only_paired(&w, &after, SEND), request);
    assert!(
        crate::gate::take_authorized().is_empty(),
        "the app's own try passed for a press"
    );
}

/// The first try after a reconnect can come before the new link has listed the
/// chats. Who runs them isn't known then, which is no reason to give up.
#[test]
fn a_new_link_that_hasnt_listed_the_chats_keeps_the_message_waiting() {
    let before = asleep();
    let mut w = linked(&before);
    sent_to_sleep(&mut w, &before);
    let home = remote_home(&w.agent);
    let agent = w.agent.clone();
    hold_at(&mut w, AT_THE_WORKSHOP, &awake());
    let link = message(&w.rt).unwrap().binding;
    w.until("the new link", |rt| {
        rt.state.data.chat_at(&agent).place.number() != link
            && rt.state.data.chat_of(&agent) == Some(home.clone())
    });
    w.rt.update(|s, _| {
        s.data.sessions_unanswered(&agent);
        let sent = s.data.outbox.sent.last().unwrap().clone();
        assert_eq!(s.data.chat_of(&agent), Some(home.clone()));
        assert!(matches!(s.data.onward(&sent), Onward::Unknown));
    });
}

#[test]
fn a_waiting_message_to_another_computer_goes_after_a_restart() {
    let before = asleep();
    let mut w = linked(&before);
    let request = sent_to_sleep(&mut w, &before);
    let kept = kept(&w);
    drop(w);

    // The other computer still sleeps when the app opens again.
    let after = awake();
    let mut w = reopened(&kept, AT_THE_WORKSHOP, None);
    settle_gate(&mut w);
    let_it_try(&mut w, 2);
    assert!(waits(&w.rt), "it gave up on a computer that sleeps");
    assert!(writes(&after, SEND).is_empty());

    hold_at(&mut w, AT_THE_WORKSHOP, &after);
    let home = remote_home(&w.agent);
    let agent = w.agent.clone();
    w.until("the Fonso's chat", |rt| {
        rt.state.data.chat_of(&agent) == Some(home.clone())
    });
    let_it_try(&mut w, 2);
    w.until("the receipt", |rt| {
        message(rt).is_some_and(|sent| sent.state == SendState::Taken)
    });
    assert_eq!(assert_only_paired(&w, &after, SEND), request);
}

/// It stays in its chat, says why, and leaves both computers alone.
fn stays(w: &mut Paired, why: &str, computers: &[&Recorder]) {
    let_it_try(w, 3);
    assert_eq!(
        message(&w.rt).unwrap().state,
        SendState::NotSent(why.into())
    );
    for computer in computers {
        assert!(writes(computer, SEND).is_empty(), "it went by itself");
    }
    assert!(writes(&w.here, SEND).is_empty(), "it went to this computer");
}

#[test]
fn a_waiting_message_never_follows_a_fonso_that_moved_to_another_computer() {
    let before = asleep();
    let mut w = linked(&before);
    sent_to_sleep(&mut w, &before);
    let kept = kept(&w);

    let shed = awake();
    hold_at(&mut w, AT_THE_SHED, &shed);
    stays(&mut w, MOVED_SINCE, &[&shed]);
    let agent = w.agent.clone();
    w.rt.update(|s, _| s.show_alone(agent.clone()));
    w.rt.update(|s, tx| tx.scroll_to_bottom_instant(chat_area(s, 2)));
    w.until("why it stayed", |rt| {
        drawn(rt, COULDNT_BE_SENT) && drawn(rt, MOVED_SINCE)
    });
    drop(w);

    // The same when it moved while the app was closed.
    let shed = awake();
    let mut w = reopened(&kept, AT_THE_SHED, Some(&shed));
    settle_gate(&mut w);
    stays(&mut w, MOVED_SINCE, &[&shed]);
}

#[test]
fn a_waiting_message_never_goes_to_another_chat_of_the_same_fonso() {
    let before = asleep();
    let mut w = linked(&before);
    sent_to_sleep(&mut w, &before);

    let after = computer_with_home(&[&focus_agent()], "later");
    after.reply(SEND, TAKEN);
    hold_at(&mut w, AT_THE_WORKSHOP, &after);
    let later = home_on(&w.agent, "later");
    let agent = w.agent.clone();
    w.until("the Fonso's new chat", |rt| {
        rt.state.data.chat_of(&agent) == Some(later.clone())
    });
    stays(&mut w, CHAT_CHANGED_SINCE, &[&after]);
}
