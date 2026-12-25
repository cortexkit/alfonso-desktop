//! Work on an answer whose task is lost on the connection's runtime: the
//! link's task for the answer, or for the card read that follows a lost
//! answer, panics after its first poll, with no reply of any kind. The app
//! still hears of each task once, wakes, and settles on what the card's
//! slot says, with nothing sent again by itself.

use std::future::Future;
use std::sync::atomic::AtomicUsize;

use alfonso_core::grant_approval::SlotPhase;
use alfonso_core::wire::conn::{
    CancelWrite, PairedCatalogWatch, PairedError, PairedFuture, PairedLink, PairedStream,
};

use super::lost::{
    CHECK_AGAIN, GET, get_params, gets, lose_answers, offered, phase, still_pending,
};
use super::served::{idle, writes};
use super::*;

/// The recorded link to computer A, except that the next `left` requests
/// of `method` are lost: each is asked of the link, then its task panics
/// the second time it is polled, so the first poll, made while the answer
/// is handed over, still waits.
struct Losing {
    link: Arc<Recorder>,
    method: &'static str,
    left: AtomicUsize,
}

impl Losing {
    fn loses(&self, body: &[u8]) -> bool {
        let named =
            serde_json::from_slice::<Value>(body).is_ok_and(|body| body["method"] == self.method);
        named
            && self
                .left
                .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
                .is_ok()
    }

    fn lost<'a, T: Send + 'a>(request: impl Future<Output = T> + Send + 'a) -> PairedFuture<'a, T> {
        Box::pin(async move {
            drop(request);
            tokio::task::yield_now().await;
            panic!("the link's task was lost");
        })
    }
}

impl PairedLink for Losing {
    fn details_catalog(&self) -> Option<Box<dyn PairedCatalogWatch>> {
        self.link.details_catalog()
    }

    fn question_catalog(&self) -> Option<Box<dyn PairedCatalogWatch>> {
        self.link.question_catalog()
    }

    fn history_catalog(&self) -> Option<Box<dyn PairedCatalogWatch>> {
        self.link.history_catalog()
    }

    fn call(
        &self,
        module: &'static str,
        body: Vec<u8>,
        deadline: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        let loses = self.loses(&body);
        let request = self.link.call(module, body, deadline);
        if loses { Self::lost(request) } else { request }
    }

    fn change<'a>(
        &'a self,
        module: &'static str,
        order: alfonso_core::wire::ChangeOrder,
        head: Vec<u8>,
        payload: Option<Vec<u8>>,
        deadline: Duration,
        cancel: &'a CancelWrite,
    ) -> PairedFuture<'a, Result<Vec<u8>, PairedError>> {
        let loses = self.loses(&head);
        let request = self
            .link
            .change(module, order, head, payload, deadline, cancel);
        if loses { Self::lost(request) } else { request }
    }

    fn watch(
        &self,
        module: &'static str,
        method: &'static str,
        params: Vec<u8>,
        deadline: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        self.link.watch(module, method, params, deadline)
    }
}

/// A window reviewing the card listed on computer A, whose link loses the
/// first `method` request it is asked, with a gate ready for a press.
fn losing(method: &'static str) -> (Window, Arc<Recorder>) {
    let mut w = Window::new();
    let a = paired(&w.approval);
    let link: Arc<dyn PairedLink> = Arc::new(Losing {
        link: a.clone(),
        method,
        left: AtomicUsize::new(1),
    });
    w.rt.update(|s, _| {
        s.data
            .links
            .stand_in(&[(A, "box-a")], vec![(A.to_owned(), Some(link))])
    });
    w.until("ordinary paired status", |s| settled(s, A));
    w.list(Some(A), &[ID]);
    w.open(ID);
    w.until("Decline offered", |s| {
        drawn(s).is_some_and(|drawn| drawn.decline.is_some())
    });
    super::served::settle_gate(&mut w);
    let _ = crate::gate::take_authorized();
    (w, a)
}

#[test]
fn an_answer_whose_task_is_lost_after_it_went_is_followed_by_its_one_card_read() {
    let (mut w, a) = losing(ANSWER);
    a.reply_when(GET, json!({}), still_pending());
    let before = drawn(w.state()).unwrap().decline.unwrap();
    press(&mut w, "permission-answer-2");
    // With no reply and no further input, the answer is uncertain, its one
    // card read goes out, and the card it finds still waiting is free for
    // a press under a binding no earlier press had.
    w.until("a fresh Decline after the card read", |s| {
        drawn(s).is_some_and(|d| {
            d.status != Some(Status::Checking) && d.decline.is_some_and(|b| b != before)
        })
    });
    idle(&mut w);
    assert_eq!(phase(w.state()), Some(SlotPhase::Free));
    assert_eq!(gets(&a), vec![get_params()], "one read by itself");
    assert_eq!(writes(&a), [ANSWER], "the answer went once");
    assert_eq!(answers(&a), vec![decline_params()]);
    assert_ne!(opened_serial(w.state()), 0, "not closed as answered");
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

#[test]
fn a_card_read_whose_task_is_lost_uses_up_the_one_read_and_offers_check_again() {
    let (mut w, a) = losing(GET);
    lose_answers(&a);
    press(&mut w, "permission-answer-2");
    let first = offered(&mut w);
    assert_eq!(phase(w.state()), Some(SlotPhase::Unconfirmed));
    assert_eq!(status(&w).as_deref(), Some(Status::Unconfirmed.words()));
    idle(&mut w);
    assert_eq!(gets(&a), vec![get_params()], "no second read by itself");
    assert_eq!(writes(&a), [ANSWER]);

    // Check again reads once more over the same link, which answers now.
    a.reply_when(GET, json!({}), still_pending());
    let _ = crate::gate::take_authorized();
    press(&mut w, CHECK_AGAIN);
    w.until("the card free again after Check again's read", |s| {
        phase(s) == Some(SlotPhase::Free)
            && drawn(s).is_some_and(|d| d.decline.is_some() && d.check_again.is_none())
    });
    idle(&mut w);
    assert_eq!(gets(&a), vec![get_params(); 2]);
    assert_eq!(writes(&a), [ANSWER], "nothing is sent again");
    assert!(crate::gate::take_authorized().is_empty());
    assert_ne!(drawn(w.state()).unwrap().check_again, Some(first));
}
