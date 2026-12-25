//! Following one chat's live watch ([`super::live_watch_params`]) over the
//! connection that reaches the chat, this computer's or a paired one's.
//!
//! The watch only passes each frame on as it comes. What a frame asks the
//! open page to read again is decided by the page's own opening
//! (`alfonso_core::panes::call_dialog::page::refresh::Opening`), never here: an
//! end, a refusal or a stop only reopens the watch, so the one read again
//! after a reopen is the catch-up its opening frame asks for.

use std::time::Duration;

use subc_client_rs::SubscribeOptions;
use tokio::sync::watch;

use super::live_watch_params;
use crate::wire::{Op, REOPEN_AFTER, conn::Conn, transcript::Key};

/// The longest pause before a watch that keeps being refused is asked for
/// again.
const LONGEST_PAUSE: Duration = Duration::from_secs(60);

/// How long the watch waits before it opens again. After a clean end it is
/// [`REOPEN_AFTER`], so a watch that ends at once cannot spin. After a
/// refusal, or a failure to open or to go on, it is longer each time in a
/// row: one second, then twice the one before, up to a minute. A
/// subscription that passed a frame on starts those over.
#[derive(Default)]
pub struct LivePause {
    refusals: u32,
}

impl LivePause {
    /// The pause after a subscription ended as `end` says; `heard` is
    /// whether it passed any frame on.
    pub fn after(&mut self, end: &Result<(), String>, heard: bool) -> Duration {
        if heard {
            self.refusals = 0;
        }
        if end.is_ok() {
            return REOPEN_AFTER;
        }
        self.refusals = self.refusals.saturating_add(1);
        let doubled = 1u64 << (self.refusals - 1).min(6);
        Duration::from_secs(doubled).min(LONGEST_PAUSE)
    }
}

/// How one subscription ended.
enum Outcome {
    /// `heard` refused the frame: whoever followed the watch is gone.
    Gone,
    /// It ended cleanly or with why, and whether it passed a frame on.
    Ended(Result<(), String>, bool),
}

/// Follows chat `key`'s live watch over `conn`, passing each frame to
/// `heard` as it comes, until `stop` turns true (or its sender is dropped)
/// or `heard` returns false. A stop drops the subscription at once, even
/// while its stream stays open and quiet. After each end the watch asks
/// for itself again, after the pause [`LivePause`] gives; it asks for
/// nothing else.
pub async fn follow_live(
    conn: Conn,
    key: Key,
    mut stop: watch::Receiver<bool>,
    mut heard: impl FnMut(Vec<u8>) -> bool,
) {
    let mut pause = LivePause::default();
    let mut last_failure: Option<String> = None;
    loop {
        let outcome = tokio::select! {
            biased;
            () = stopped(&mut stop) => return,
            outcome = subscribe(&conn, &key, &mut heard) => outcome,
        };
        let (end, delivered) = match outcome {
            Outcome::Gone => return,
            Outcome::Ended(end, delivered) => (end, delivered),
        };
        match &end {
            Err(reason) if last_failure.as_ref() != Some(reason) => {
                crate::log_line!("tool live watch: {}: {reason}", key.1);
                last_failure = Some(reason.clone());
            }
            Ok(()) => last_failure = None,
            Err(_) => {}
        }
        let wait = pause.after(&end, delivered);
        tokio::select! {
            biased;
            () = stopped(&mut stop) => return,
            () = tokio::time::sleep(wait) => {}
        }
    }
}

/// Waits until the watch is no longer wanted.
async fn stopped(stop: &mut watch::Receiver<bool>) {
    let _ = stop.wait_for(|stopped| *stopped).await;
}

/// Opens one subscription and passes its frames on until it ends, then
/// asks how it ended: a refusal comes only as the end of the stream.
async fn subscribe(conn: &Conn, key: &Key, heard: &mut impl FnMut(Vec<u8>) -> bool) -> Outcome {
    let params = live_watch_params(key);
    let mut watch = match conn
        .watch(
            Op::OccipitalToolRecordsWatch,
            &params,
            SubscribeOptions::default(),
        )
        .await
    {
        Ok(watch) => watch,
        Err(error) => return Outcome::Ended(Err(error.to_string()), false),
    };
    let mut delivered = false;
    while let Some(frame) = watch.next().await {
        delivered = true;
        if !heard(frame) {
            return Outcome::Gone;
        }
    }
    Outcome::Ended(
        watch.ended().await.map_err(|error| error.to_string()),
        delivered,
    )
}

#[cfg(test)]
#[path = "live_watch_tests.rs"]
mod tests;
