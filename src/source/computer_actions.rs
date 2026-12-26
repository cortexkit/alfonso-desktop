//! The Computers place's requests to Callosum, run on the connection's
//! runtime: its changes (renaming this computer, unpair, sharing, adding a
//! device, permissions, vault use), the read of the device chooser and the
//! watch of an attempt to pair a phone or app.
//!
//! Nothing here decides whether a change may go out. The callers in
//! `panes/computers/actions.rs` call these only after `App::allows_press`
//! (or a finished hold) said yes for exactly that change: a real press on
//! the control, in a window that has been active and unmoved long enough,
//! good for one send. A change is sent once; the app never sends it again.

use alfonso_core::panes::computers::introductions as rules;
use alfonso_core::wire::{Op, computer_name, computers, remote_pairing as pairing};
use computers::introductions;
use pairing::{Failure, Notice, RemotePairing, Write, WriteReply};
use tokio::sync::mpsc;
use tokio::task::AbortHandle;

use super::{Data, Live};
use crate::state::App;

/// Takes the connection whose catalog lists introductions, or none.
pub(super) fn observe_introductions(data: &mut Data, served: Option<u64>) {
    if data.computers.introduction_epoch != served {
        data.computers.introduction_epoch = served;
    }
}

/// A press sends exactly the pair and names it was drawn with, on the connection
/// that offered introductions. The service, not Alfonso, asks for verification.
pub(crate) fn introduce(s: &mut App, shown: &rules::Review, control: &str, tx: &rune::Tx) {
    let Some(pair) = rules::press(&s.data.computers, shown) else {
        return;
    };
    let Some(epoch) = s.data.computers.introduction_epoch else {
        return;
    };
    #[cfg(test)]
    if s.computer_call.is_some() {
        if !s.allows(control, &shown.operation(), tx) {
            return;
        }
        let before = begin_introduction(&mut s.data, &pair);
        let Some(transport) = s.computer_call.as_mut() else {
            return;
        };
        let answer = recorded(introductions::send_using(&pair, |op, params, options| {
            reply(transport(op, request(op, &params), Some(options.timeout)))
        }));
        if let Some(answer) = answer {
            finish_introduction(&mut s.data, epoch, pair, shown.names(), before, answer);
        }
        return;
    }
    let Some(live) = &*s.live else { return };
    let Some(consumer) = live
        .consumer
        .get()
        .filter(|link| link.current_epoch() == epoch)
        .cloned()
    else {
        return;
    };
    let runtime = live.runtime.handle().clone();
    let out = live.out.clone();
    if !s.allows(control, &shown.operation(), tx) {
        return;
    }
    let before = begin_introduction(&mut s.data, &pair);
    let names = shown.names();
    runtime.spawn(async move {
        let answer = introductions::send(&consumer, epoch, &pair).await;
        let current = consumer.current_epoch() == epoch;
        out.change(move |data| {
            if current {
                finish_introduction(data, epoch, pair, names, before, answer);
            } else if data.computers.introduction.sending.as_ref() == Some(&pair) {
                data.computers.introduction.sending = None;
            }
        });
    });
}

/// Records the introduction of `pair` as on its way, and gives what the page
/// knew of the computers then.
fn begin_introduction(data: &mut Data, pair: &introductions::Pair) -> Option<computers::Inventory> {
    let held = &mut *data.computers;
    held.introduction.sending = Some(pair.clone());
    held.introduction.failed = None;
    held.inventory.clone()
}

/// Applies how the introduction of `pair` went. `before` is what the page knew
/// of the computers when it was sent.
fn finish_introduction(
    data: &mut Data,
    epoch: u64,
    pair: introductions::Pair,
    names: [String; 2],
    before: Option<computers::Inventory>,
    answer: introductions::Answer,
) {
    let held = &mut *data.computers;
    if held.introduction.sending.as_ref() != Some(&pair) {
        return;
    }
    held.introduction.sending = None;
    if held.introduction_epoch != Some(epoch) {
        return;
    }
    held.introduction.failed = answer.result.err().map(|failure| (pair, names, failure));
    // The watch can already have given the page a newer inventory.
    if held.inventory == before
        && let Some(inventory) = answer.inventory
    {
        held.apply_devices(computers::DeviceEvent::Snapshot(inventory));
    }
}

#[derive(Default)]
pub(crate) struct Watch {
    due: bool,
    task: Option<AbortHandle>,
}

impl Watch {
    fn stop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

pub(crate) fn put_away(data: &mut Data) {
    data.computer_watch.stop();
    data.computer_watch.due = false;
    data.remote_pairing.put_away();
}

pub(crate) fn check_again(data: &mut Data) {
    data.computer_watch.due = true;
}

pub(crate) fn poll(s: &mut App, chooser_due: bool, show_attempt: bool) -> bool {
    let mut changed = false;
    if chooser_due && !s.data.remote_pairing.candidates_loading {
        read_candidates(s);
        changed = true;
    }
    if !show_attempt {
        if s.data.remote_pairing.watching() {
            s.data.computer_watch.stop();
            s.data.remote_pairing.stop_watch();
            s.data.computer_watch.due = true;
        }
    } else if std::mem::take(&mut s.data.computer_watch.due) {
        watch(s);
        changed = true;
    }
    changed
}

pub(crate) fn share(s: &mut App, fingerprint: String, share: computers::Share, enabled: bool) {
    #[cfg(test)]
    if let Some(transport) = s.computer_call.as_mut() {
        s.data
            .computers
            .begin_share(&fingerprint, &share.module, &share.share);
        let result = recorded(computers::send_share_using(
            &fingerprint,
            &share.module,
            &share.share,
            enabled,
            async |op, params| reply(transport(op, request(op, &params), None)).await,
        ));
        if let Some(result) = result {
            s.data.computers.apply_share(fingerprint, result);
        }
        return;
    }
    let Some(live) = &*s.live else {
        s.data.computers.sharing_failed = Some((fingerprint, NO_LINK.into()));
        return;
    };
    let Some(consumer) = live.consumer.get().cloned() else {
        s.data.computers.sharing_failed = Some((fingerprint, NO_LINK.into()));
        return;
    };
    s.data
        .computers
        .begin_share(&fingerprint, &share.module, &share.share);
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let result = computers::send_share(
            &consumer,
            &fingerprint,
            &share.module,
            &share.share,
            enabled,
        )
        .await;
        out.change(move |data| data.computers.apply_share(fingerprint, result));
    });
}

const NO_LINK: &str = concat!(alfonso_core::no_link!(), " Nothing changed.");

/// Sends `name` as this computer's new name, unless an earlier rename hasn't
/// been answered.
pub(crate) fn rename(s: &mut App, name: String) {
    if !s.data.computers.rename.begin(&name) {
        alfonso_core::log_line!("computers: a rename not sent: the last one hasn't been answered");
        return;
    }
    #[cfg(test)]
    if let Some(transport) = s.computer_call.as_mut() {
        let result = recorded(computer_name::send_using(&name, async |op, params| {
            reply(transport(op, request(op, &params), None)).await
        }));
        if let Some(result) = result {
            s.data.computers.apply_rename(result);
        }
        return;
    }
    let unanswered = || Err(computer_name::Refusal::Unanswered(NO_LINK.into()));
    let Some(live) = &*s.live else {
        s.data.computers.apply_rename(unanswered());
        return;
    };
    let Some(consumer) = live.consumer.get().cloned() else {
        s.data.computers.apply_rename(unanswered());
        return;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let result = computer_name::send(&consumer, &name).await;
        out.change(move |data| data.computers.apply_rename(result));
    });
}

pub(crate) fn unpair(s: &mut App, fingerprint: String) {
    #[cfg(test)]
    if let Some(transport) = s.computer_call.as_mut() {
        s.data.computers.begin_unpair(&fingerprint);
        let result = recorded(computers::send_unpair_using(
            &fingerprint,
            async |op, params| reply(transport(op, request(op, &params), None)).await,
        ));
        if let Some(result) = result {
            s.data.computers.apply_unpair(fingerprint, result);
        }
        return;
    }
    let Some(live) = &*s.live else { return };
    let Some(consumer) = live.consumer.get().cloned() else {
        return;
    };
    s.data.computers.begin_unpair(&fingerprint);
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let result = computers::send_unpair(&consumer, &fingerprint).await;
        out.change(move |data| data.computers.apply_unpair(fingerprint, result));
    });
}

/// Unpairs the computer `computer`, if one is named, and once that went
/// through each of `added`, phones and apps it had added here. The runtime
/// carries it on whatever the window does meanwhile. With no link to send it
/// on, it says so where each would have said how it went.
pub(crate) fn unpair_together(s: &mut App, computer: Option<String>, added: Vec<String>) {
    match &computer {
        Some(computer) => s.data.computers.begin_unpair_with(computer, added.clone()),
        None => s.data.computers.begin_unpair_added(None, added.clone()),
    }
    #[cfg(test)]
    if let Some(transport) = s.computer_call.as_mut() {
        let mut answers = Vec::new();
        let transport = std::cell::RefCell::new(transport);
        let transport = &transport;
        // A call the test doesn't answer leaves the rest unsent.
        let _ = recorded(computers::unpair_together(
            computer,
            added,
            |device| async move {
                computers::send_unpair_or_gone_using(&device, async |op, params| {
                    let answer = transport.borrow_mut()(op, request(op, &params), None);
                    reply(answer).await
                })
                .await
            },
            |answer| answers.push(answer),
        ));
        for answer in answers {
            s.data.computers.apply_unpaired(answer);
        }
        return;
    }
    let live = s.live.as_ref();
    let link = live.and_then(|live| Some((live, live.consumer.get().cloned()?)));
    let Some((live, consumer)) = link else {
        let refused = || Err(NO_LINK.to_owned());
        if let Some(computer) = computer {
            s.data
                .computers
                .apply_unpaired(computers::Unpaired::Computer(computer, refused()));
        } else {
            for device in added {
                s.data
                    .computers
                    .apply_unpaired(computers::Unpaired::Added(device, refused()));
            }
        }
        return;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let send = |device: String| {
            let consumer = consumer.clone();
            async move { computers::send_unpair_or_gone(&consumer, &device).await }
        };
        computers::unpair_together(computer, added, send, |answer| {
            out.change(move |data| data.computers.apply_unpaired(answer));
        })
        .await;
    });
}

pub(crate) fn send(s: &mut App, write: Write) {
    let changes_computers = matches!(
        &write,
        Write::PermissionSet {
            computer: Some(_),
            ..
        }
    );
    let epoch = s
        .data
        .computers
        .introduction_epoch
        .filter(|_| changes_computers);
    if changes_computers && epoch.is_none() {
        return;
    }
    let op = write.op();
    if !s.data.remote_pairing.begin_write(write.clone()) {
        alfonso_core::log_line!("computers: {op:?} not sent: the last one hasn't been answered");
        return;
    }
    #[cfg(test)]
    if let Some(transport) = s.computer_call.as_mut() {
        if let Some(result) = recorded(pairing::send_using(
            &write,
            async |op, params, options: subc_client_rs::CallOptions| {
                reply(transport(op, request(op, &params), Some(options.timeout))).await
            },
        )) {
            finish_write(&mut s.data, op, result);
        }
        return;
    }
    if let Some(live) = &*s.live
        && live.send_computer_action(write, epoch)
    {
        return;
    }
    finish_write(&mut s.data, op, Err(Failure::Unavailable));
}

fn finish_write(data: &mut Data, op: Op, result: Result<WriteReply, Failure>) {
    match &result {
        Ok(WriteReply::Opened(opened)) => {
            alfonso_core::log_line!("computers: {op:?} opened attempt {}", opened.attempt_id)
        }
        Ok(WriteReply::Acknowledged) => alfonso_core::log_line!("computers: {op:?} answered"),
        Err(failure) => alfonso_core::log_line!("computers: {op:?} failed: {failure:?}"),
    }
    if let Some(id) = data.remote_pairing.finish_write(op, result) {
        data.remote_pairing.attempt_id = Some(id);
        data.computer_watch.due = true;
    }
}

fn read_candidates(s: &mut App) {
    s.data.remote_pairing.begin_candidates();
    #[cfg(test)]
    if let Some(transport) = s.computer_call.as_mut() {
        if let Some(result) = recorded(pairing::read_candidates_using(async |op, params| {
            reply(transport(op, request(op, &params), None)).await
        })) {
            s.data.remote_pairing.finish_candidates(result);
        }
        return;
    }
    if let Some(live) = &*s.live
        && live.read_pairing_candidates()
    {
        return;
    }
    s.data
        .remote_pairing
        .finish_candidates(Err(Failure::Unavailable));
}

fn apply_notice(
    state: &mut RemotePairing,
    generation: u64,
    expected: Option<&str>,
    notice: Notice,
) {
    if pairing::notice_belongs_to_attempt(expected, &notice) {
        let before = state.notice.as_ref().map(|held| held.state.clone());
        let (now, reason) = (notice.state.clone(), notice.reason.clone());
        state.apply_notice(generation, expected, notice);
        if state.notice.as_ref().map(|held| &held.state) == Some(&now)
            && before.as_ref() != Some(&now)
        {
            alfonso_core::log_line!(
                "computers: attempt {} is {}{}",
                expected.unwrap_or_default(),
                logged(&now),
                reason
                    .map(|reason| format!(" ({reason})"))
                    .unwrap_or_default()
            );
        }
    }
}

/// An attempt's state as the log names it: never the code it shows.
fn logged(state: &pairing::State) -> String {
    match state {
        pairing::State::Code { .. } => "showing a code to compare".into(),
        pairing::State::Other(word) => word.clone(),
        other => format!("{other:?}").to_lowercase(),
    }
}

fn watch(s: &mut App) {
    let state = &mut s.data.remote_pairing;
    if state.watching() {
        return;
    }
    let expected = state.attempt_id.clone();
    let generation = state.begin_watch(None);
    s.data.computer_watch.stop();
    #[cfg(test)]
    if let Some(transport) = s.computer_subscription.as_mut() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let result = recorded(pairing::watch_using(
            tx,
            |op, params| std::future::ready(transport(request(op, &params))),
            async |sub: &mut TestSubscription| match sub.notices.pop_front() {
                None if !sub.ends => std::future::pending().await,
                next => next,
            },
            async |_| Ok(()),
        ));
        while let Ok(notice) = rx.try_recv() {
            apply_notice(state, generation, expected.as_deref(), notice);
        }
        if let Some(result) = result {
            state.finish_watch(generation, result);
        }
        return;
    }
    if let Some(task) = s
        .live
        .as_ref()
        .and_then(|live| live.watch_computer_attempt(generation, expected))
    {
        s.data.computer_watch.task = Some(task);
    } else {
        state.finish_watch(generation, Err(Failure::Unavailable));
    }
}

impl Live {
    fn send_computer_action(&self, write: Write, epoch: Option<u64>) -> bool {
        let Some(consumer) = self.consumer.get().cloned() else {
            return false;
        };
        let op = write.op();
        let call = self.runtime.spawn(async move {
            if epoch.is_some_and(|epoch| consumer.current_epoch() != epoch) {
                return Err(Failure::Unavailable);
            }
            pairing::send(&consumer, &write).await
        });
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let result = call.await.unwrap_or(Err(Failure::OutcomeUnknown));
            out.change(move |data| finish_write(data, op, result));
        });
        true
    }

    fn read_pairing_candidates(&self) -> bool {
        let Some(consumer) = self.consumer.get().cloned() else {
            return false;
        };
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let result = pairing::read_candidates(&consumer).await;
            out.change(move |data| data.remote_pairing.finish_candidates(result));
        });
        true
    }

    fn watch_computer_attempt(
        &self,
        generation: u64,
        expected: Option<String>,
    ) -> Option<AbortHandle> {
        let consumer = self.consumer.get().cloned()?;
        let out = self.out.clone();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let task = self
            .runtime
            .spawn(async move { pairing::watch(&consumer, tx).await });
        let abort = task.abort_handle();
        self.runtime.spawn(async move {
            while let Some(notice) = rx.recv().await {
                let expected = expected.clone();
                if !out.change(move |data| {
                    apply_notice(
                        &mut data.remote_pairing,
                        generation,
                        expected.as_deref(),
                        notice,
                    )
                }) {
                    break;
                }
            }
            drop(rx);
            let result = task.await.unwrap_or(Err(Failure::Unavailable));
            if let Err(failure) = &result {
                alfonso_core::log_line!("computers: updates on the attempt stopped: {failure:?}");
            }
            out.change(move |data| data.remote_pairing.finish_watch(generation, result));
        });
        Some(abort)
    }
}

#[cfg(test)]
pub(super) type Outcome = Result<Vec<u8>, subc_client_rs::CallError>;

#[cfg(test)]
pub(crate) type Calls = Box<dyn FnMut(Op, Vec<u8>, Option<std::time::Duration>) -> Option<Outcome>>;

#[cfg(test)]
pub(crate) struct TestSubscription {
    pub notices: std::collections::VecDeque<Vec<u8>>,
    pub ends: bool,
}

#[cfg(test)]
pub(crate) type Subscriptions =
    Box<dyn FnMut(Vec<u8>) -> Result<TestSubscription, subc_client_rs::CallError>>;

#[cfg(test)]
pub(super) fn request(op: Op, params: &serde_json::Value) -> Vec<u8> {
    alfonso_core::wire::request(op, params).2
}

#[cfg(test)]
pub(super) async fn reply(result: Option<Outcome>) -> Outcome {
    match result {
        Some(answer) => answer,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
pub(super) fn recorded<F: std::future::Future>(future: F) -> Option<F::Output> {
    use std::task::{Context, Poll, Waker};
    match std::pin::pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(result) => Some(result),
        Poll::Pending => None,
    }
}
