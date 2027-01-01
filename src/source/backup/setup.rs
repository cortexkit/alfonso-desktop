//! Turning on backup for a computer, for the Backup & Restore place's card
//! and dialog: the person's press goes out once, after it passed the input
//! gate, to the computer the card is about and to no other. What an answer,
//! a refusal or a lost answer means is core's
//! ([`alfonso_core::panes::backup::attempt`]); here its calls go out, and the
//! overview is read once where an answer owes that. Nothing is sent again by
//! itself.
//!
//! While the place is in sight, each paired computer with a link has one
//! watch of its own overview, of which only the setup is used. A computer
//! that turns the watch down isn't asked again until its link is replaced.

use std::collections::BTreeMap;
use std::time::Instant;

use alfonso_core::panes::backup::attempt::{Call, Press, Read, Standing};
use alfonso_core::panes::backup::setup::{self as rules, Setup};
use alfonso_core::wire::backup::{self, Failure, Overview};
use alfonso_core::wire::conn::{Conn, Write};
use alfonso_core::wire::{REOPEN_AFTER, call_options, operation_options, outbox, retry_wait};
use subc_client_rs::{CallError, SubscribeOptions};
use tokio::task::AbortHandle;

use super::{Event, Held, call, deliver, replace};
use crate::shown::Shown;
use crate::source::Out;
use crate::source::computer_lists::paired_conn;
use crate::state::App;

/// A paired computer whose engram can turn on backup there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peer {
    /// The fleet's id for the computer, by which its row among the
    /// account's backed-up computers is found.
    pub machine: Option<String>,
    pub name: String,
    /// It has a link now. Without one its last state is old, but what was
    /// started there goes on.
    pub reachable: bool,
    pub standing: Standing,
}

/// The watch of one paired computer's overview, over one link.
pub(super) struct Followed {
    /// The link's number among all of this run: what arrives under another
    /// is dropped.
    number: u64,
    /// None once the computer turned the watch down.
    watch: Option<AbortHandle>,
}

/// The watches of the paired computers, by fingerprint. No pane draws them.
pub(super) type Links = BTreeMap<String, Followed>;

/// What a paired computer is called before its name is known.
const ANOTHER_COMPUTER: &str = "Another computer";

/// The paired computers, by the fingerprint of their pairing.
pub type Peers = BTreeMap<String, Peer>;

/// How turning on backup stands on `computer`: a paired one's fingerprint,
/// or none for this computer.
fn standing_mut<'a>(held: &'a mut Held, computer: Option<&str>) -> Option<&'a mut Standing> {
    match computer {
        None => Some(&mut held.setup),
        Some(computer) => held.peers.get_mut(computer).map(|peer| &mut peer.standing),
    }
}

/// The link of the paired computer `computer` now.
fn conn_to(s: &App, computer: &str) -> Option<Conn> {
    let binding = Shown::peek(&s.data.computer_bindings).get(computer)?;
    paired_conn(&s.data, binding)
}

/// Whether a press about `computer` can go out now.
pub fn can_reach(s: &App, computer: Option<&str>) -> bool {
    match computer {
        None => super::can_call(s),
        Some(computer) => s.live.is_some() && conn_to(s, computer).is_some(),
    }
}

/// Sends what `press` starts or stops on `computer`, once, unless a call to
/// that computer is still out. The caller has let exactly this press through
/// the input gate.
pub fn setup_press(s: &mut App, computer: Option<String>, press: Press) {
    let now = crate::gate::now(s);
    let Some(sent) = standing_mut(&mut s.data.backup, computer.as_deref())
        .and_then(|standing| standing.press_at(press, now, outbox::new_id))
    else {
        return;
    };
    let request = sent.request();
    send(s, computer.clone(), request, true, move |result| {
        Event::Setup(computer, sent, backup::setup_answer(result))
    });
}

/// Reads the overview each answer owes, once.
pub(super) fn read_owed(s: &mut App) {
    let owed = std::mem::take(&mut Shown::quiet(&mut s.data.backup).owed_reads);
    for (computer, read) in owed {
        send(
            s,
            computer.clone(),
            backup::overview(),
            false,
            move |result| Event::SetupRead(computer, read, backup::answer(result, "overview")),
        );
    }
}

/// Sends `request` to `computer`: over the app's own connection for this
/// one, and for a paired one over that computer's link and nowhere else. One
/// whose link is gone answers at once that nothing was sent. `changes` says
/// that it is a write, which a paired link carries once.
fn send(
    s: &mut App,
    computer: Option<String>,
    request: backup::Request,
    changes: bool,
    answer: impl FnOnce(Result<Vec<u8>, CallError>) -> Event + Send + 'static,
) {
    let Some(computer) = computer else {
        return call(s, request, answer);
    };
    let conn = conn_to(s, &computer);
    let (Some(conn), Some(live)) = (conn, s.live.as_ref()) else {
        let unsent = Err(CallError::NotSent("the paired computer has no link".into()));
        Shown::quiet(&mut s.data.backup).events.push(answer(unsent));
        s.wake_for_poll();
        return;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let (op, params) = request;
        let options = operation_options(op, call_options(), None);
        let result = if changes {
            Write::new(conn, Default::default())
                .call(op, &params, options)
                .await
        } else {
            conn.call(op, &params, options).await
        };
        deliver(&out, answer(result));
    });
}

/// Follows each paired computer that has a link while the place is in
/// sight, and keeps what its row and dialog say of the computer itself.
/// True when a window draws something new.
pub(super) fn follow(s: &mut App, visible: bool) -> bool {
    let links: BTreeMap<String, u64> = Shown::peek(&s.data.computer_bindings)
        .iter()
        .map(|(computer, binding)| (computer.to_owned(), binding.number))
        .collect();
    Shown::quiet(&mut s.data.backup)
        .links
        .retain(|computer, held| {
            let current = links.get(computer) == Some(&held.number);
            // One that turned the watch down is remembered for as long as
            // its link stays, so the next visit doesn't ask it again.
            let keep = current && (visible || held.watch.is_none());
            if !keep && let Some(watch) = &held.watch {
                watch.abort();
            }
            keep
        });
    // A scene's paired computers have no link and stay as they are drawn.
    let Some(live) = s.live.as_ref() else {
        return false;
    };
    if visible {
        let mut opened = Vec::new();
        for (computer, &number) in &links {
            if Shown::peek(&s.data.backup).links.contains_key(computer) {
                continue;
            }
            let Some(conn) = conn_to(s, computer) else {
                continue;
            };
            let task = watch(conn, live.out.clone(), computer.clone(), number);
            let watch = Some(live.runtime.spawn(task).abort_handle());
            opened.push((computer.clone(), Followed { number, watch }));
        }
        Shown::quiet(&mut s.data.backup).links.extend(opened);
    }
    if Shown::peek(&s.data.backup).peers.is_empty() {
        return false;
    }
    // Each paired computer's id in the fleet and its name.
    let known: BTreeMap<String, (Option<String>, Option<String>)> = s
        .data
        .links
        .paired_entries()
        .into_iter()
        .map(|paired| {
            let name = s.data.computer_label(paired.fingerprint);
            (
                paired.fingerprint.to_owned(),
                (paired.box_id.map(str::to_owned), name.map(str::to_owned)),
            )
        })
        .collect();
    let mut changed = false;
    Shown::apply(&mut s.data.backup, |held| {
        let count = held.peers.len();
        held.peers
            .retain(|computer, _| known.contains_key(computer));
        changed = held.peers.len() != count;
        for (computer, peer) in &mut held.peers {
            let (machine, name) = known[computer].clone();
            let next = Peer {
                machine,
                name: name.unwrap_or_else(|| peer.name.clone()),
                reachable: links.contains_key(computer),
                standing: peer.standing.clone(),
            };
            if *peer != next {
                *peer = next;
                changed = true;
            }
        }
        changed
    });
    changed
}

/// Watches one paired computer's overview until the place leaves sight, its
/// link is replaced, or it turns the watch down.
async fn watch(conn: Conn, out: Out, computer: String, number: u64) {
    let mut failures = 0u32;
    loop {
        let (op, params) = backup::overview_watch();
        let ended = match conn.watch(op, &params, SubscribeOptions::default()).await {
            Ok(mut watch) => {
                while let Some(bytes) = watch.next().await {
                    // One this app can't read is logged and skipped: the
                    // next one says the whole overview again.
                    if let Ok(overview) = backup::body::<Overview>(&bytes, "overview") {
                        failures = 0;
                        deliver(
                            &out,
                            Event::PeerOverview(computer.clone(), number, overview),
                        );
                    }
                }
                watch.ended().await
            }
            Err(error) => Err(error),
        };
        let pause = match ended {
            Ok(()) => REOPEN_AFTER,
            Err(error) if backup::declines_watch(&error) => {
                deliver(&out, Event::PeerDeclined(computer, number));
                return;
            }
            Err(_) => {
                failures = failures.saturating_add(1);
                retry_wait(failures)
            }
        };
        tokio::time::sleep(pause).await;
    }
}

/// A paired computer's watch gave its overview; true when what a window
/// draws changed. One from a link since replaced is dropped.
pub(super) fn peer_overview(
    held: &mut Held,
    computer: String,
    number: u64,
    overview: Overview,
    now: Instant,
) -> bool {
    if held.links.get(&computer).map(|link| link.number) != Some(number) {
        return false;
    }
    let setup = rules::shown(overview.setup);
    if let Some(peer) = held.peers.get_mut(&computer) {
        return peer.standing.notice_at(setup, now);
    }
    // An engram that can't turn on backup has nothing to show here.
    if setup.is_none() {
        return false;
    }
    let mut standing = Standing::default();
    standing.notice_at(setup, now);
    held.peers.insert(
        computer,
        Peer {
            machine: None,
            name: ANOTHER_COMPUTER.into(),
            reachable: true,
            standing,
        },
    );
    true
}

/// A paired computer turned its watch down; true when what a window draws
/// changed.
pub(super) fn peer_declined(held: &mut Held, computer: &str, number: u64) -> bool {
    match held.links.get_mut(computer) {
        Some(followed) if followed.number == number => followed.watch = None,
        _ => return false,
    }
    held.peers.remove(computer).is_some()
}

/// The computers whose backup this app saw turned on.
pub(super) fn turned_on(held: &Held) -> usize {
    std::iter::once(&held.setup)
        .chain(held.peers.values().map(|peer| &peer.standing))
        .filter(|standing| standing.turned_on())
        .count()
}

/// One of the three calls answered; true when what a window draws changed.
pub(super) fn answered(
    held: &mut Held,
    computer: Option<String>,
    sent: Call,
    result: Result<Setup, Failure>,
    now: Instant,
) -> bool {
    let Some(standing) = standing_mut(held, computer.as_deref()) else {
        return false;
    };
    let before = standing.clone();
    let read = standing.answered_at(&sent, result, now);
    let changed = *standing != before;
    held.owed_reads.extend(read.map(|read| (computer, read)));
    changed
}

/// The overview read after an answer that owed it; true when what a window
/// draws changed.
pub(super) fn read(
    held: &mut Held,
    computer: Option<String>,
    read: Read,
    result: Result<Overview, Failure>,
    now: Instant,
) -> bool {
    let setup = result
        .as_ref()
        .map(|overview| overview.setup.clone())
        .map_err(Clone::clone);
    let Some(standing) = standing_mut(held, computer.as_deref()) else {
        return false;
    };
    let before = standing.clone();
    standing.read_at(read, setup, now);
    let changed = *standing != before;
    match result {
        // The rest of this computer's overview is as new as its setup.
        Ok(overview) if computer.is_none() => {
            let cleared = held.overview_failure.take().is_some();
            let healed = held.overview_damage.take().is_some();
            replace(&mut held.overview, overview) || changed || healed || cleared
        }
        _ => changed,
    }
}

/// Hands a test's `overview` to the next poll, as this computer's watch
/// would.
#[cfg(any(test, feature = "test-support"))]
pub fn notice(s: &mut App, overview: serde_json::Value) {
    let overview = serde_json::from_value(overview).expect("the overview reads");
    Shown::quiet(&mut s.data.backup)
        .events
        .push(Event::Overview(overview));
    s.wake_for_poll();
}
