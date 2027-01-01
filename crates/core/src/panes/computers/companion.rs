//! Admission for the app enrollment and pairings covered by adding a computer.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

pub const SIGNED_OUT_FILE: &str = "desktop-signed-out";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mark {
    SignedOut,
    Removed,
    ComputerLeft,
}

impl Mark {
    fn bytes(self) -> &'static [u8] {
        match self {
            Self::SignedOut => b"signed out\n",
            Self::Removed => b"removed\n",
            Self::ComputerLeft => b"computer left\n",
        }
    }

    fn read(bytes: &[u8]) -> Option<Self> {
        [Self::SignedOut, Self::Removed, Self::ComputerLeft]
            .into_iter()
            .find(|mark| mark.bytes() == bytes)
    }
}

use crate::wire::companion::{Membership, Readiness, should_ask};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReturnToAccount {
    Wait,
    RememberDeparture,
    CleanUp,
}

/// A lost account reply doesn't prove departure, and departure alone never
/// authorizes deleting what remains of the old app sign-in.
pub fn when_computer_account_is_read(
    mark: Mark,
    membership: &Membership,
    readiness: Readiness,
) -> ReturnToAccount {
    match (mark, membership) {
        (Mark::Removed, Membership::None) => ReturnToAccount::RememberDeparture,
        (Mark::ComputerLeft, Membership::Account(_)) if should_ask(readiness) => {
            ReturnToAccount::CleanUp
        }
        _ => ReturnToAccount::Wait,
    }
}

/// Only an absent file means the app can be enrolled automatically. A file
/// that can't be opened or read must not undo the person's sign-out.
pub fn saved_mark(folder: &Path) -> Option<Mark> {
    let path = folder.join(SIGNED_OUT_FILE);
    match std::fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.is_file() => Some(
            std::fs::read(path)
                .ok()
                .and_then(|bytes| Mark::read(&bytes))
                .unwrap_or(Mark::SignedOut),
        ),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        _ => Some(Mark::SignedOut),
    }
}

pub fn save_mark(folder: &Path, mark: Mark) -> io::Result<()> {
    crate::saved_copies::write_private(folder, SIGNED_OUT_FILE, mark.bytes())?;
    sync_folder(folder)
}

pub fn clear_mark(folder: &Path) -> io::Result<()> {
    match std::fs::remove_file(folder.join(SIGNED_OUT_FILE)) {
        Ok(()) => sync_folder(folder),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn sync_folder(folder: &Path) -> io::Result<()> {
    #[cfg(unix)]
    std::fs::File::open(folder)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = folder;
    Ok(())
}

#[derive(Default)]
pub struct Enrollment {
    last: HashMap<String, AuthorizationAttempt>,
    ordinary: HashSet<String>,
    waiting: Option<String>,
}

struct AuthorizationAttempt {
    change: u64,
    tries: usize,
    retry: Option<Instant>,
    not_before: Option<(Instant, Duration)>,
}

const AUTHORIZATION_PAUSES: [Duration; 3] = [
    Duration::from_secs(10),
    Duration::from_secs(60),
    Duration::from_secs(300),
];

#[derive(Clone, Copy)]
pub enum Authorization {
    WaitForContinue,
    OrdinarySignIn,
    Unknown,
    AskAgain(Option<Duration>),
    Authorized,
}

impl Enrollment {
    /// Once the computer leaves, a new addition by code can give the same
    /// account a fresh approval. Keep the saved app identity, not the refusal.
    pub fn computer_left(&mut self) {
        *self = Self::default();
    }

    /// An actual watch update may grant another attempt, as can a due retry;
    /// reconnecting or revisiting the Computers page does not grant one.
    pub fn claim(&mut self, account: &str, change: u64, now: Instant) -> bool {
        if self.ordinary.contains(account) {
            return false;
        }
        let last = self
            .last
            .entry(account.into())
            .or_insert(AuthorizationAttempt {
                change,
                tries: 0,
                retry: None,
                not_before: None,
            });
        if last
            .not_before
            .is_some_and(|(since, delay)| now.saturating_duration_since(since) < delay)
        {
            return false;
        }
        if last.change != change {
            last.change = change;
            last.tries = 0;
        }
        if last.tries != 0 && last.retry.is_none_or(|after| now < after) {
            return false;
        }
        last.retry = None;
        last.not_before = None;
        last.tries += 1;
        true
    }

    pub fn answered(&mut self, account: &str, answer: Authorization, now: Instant) {
        match answer {
            Authorization::WaitForContinue => self.waiting = Some(account.into()),
            Authorization::OrdinarySignIn => {
                self.ordinary.insert(account.into());
                self.waiting = None;
            }
            Authorization::Authorized => self.waiting = None,
            Authorization::Unknown => {}
            Authorization::AskAgain(retry_after) => {
                if let Some(last) = self.last.get_mut(account) {
                    last.not_before = retry_after.map(|delay| (now, delay));
                    last.retry = AUTHORIZATION_PAUSES
                        .get(last.tries - 1)
                        .and_then(|delay| now.checked_add(*delay));
                }
            }
        }
    }

    pub fn next_retry(&self, account: &str, change: u64) -> Option<Instant> {
        if self.ordinary.contains(account) {
            return None;
        }
        let last = self.last.get(account)?;
        let not_before = match last.not_before {
            Some((since, delay)) => Some(since.checked_add(delay)?),
            None => None,
        };
        if last.change == change {
            last.retry
                .map(|after| not_before.map_or(after, |due| due.max(after)))
        } else {
            not_before
        }
    }

    pub fn waiting(&self, account: Option<&str>) -> bool {
        account.is_some() && self.waiting.as_deref() == account
    }
}

#[derive(Default)]
pub struct Pairings {
    active: Option<String>,
    attempted: HashMap<String, Attempt>,
}

enum Attempt {
    AskAgain {
        saw_offline: bool,
        after: Instant,
        delay: Duration,
    },
    Finished,
}

#[derive(Clone, Copy)]
pub enum PairingAnswer {
    AskAgain,
    Finished,
}

impl Pairings {
    pub fn active(&self) -> Option<&str> {
        self.active.as_deref()
    }

    /// Keep a refusal only while the same computer is listed.
    pub fn retain(&mut self, listed: impl Fn(&str) -> bool) {
        self.attempted.retain(|peer, _| listed(peer));
        if self.active.as_deref().is_some_and(|peer| !listed(peer)) {
            self.active = None;
        }
    }

    pub fn saw(&mut self, peer: &str, online: bool) {
        if !online && let Some(Attempt::AskAgain { saw_offline, .. }) = self.attempted.get_mut(peer)
        {
            *saw_offline = true;
        }
    }

    pub fn claim<'a>(
        &mut self,
        now: Instant,
        peers: impl IntoIterator<Item = (&'a str, bool)>,
    ) -> Option<String> {
        let mut next = None;
        for (peer, online) in peers {
            self.saw(peer, online);
            let due = match self.attempted.get(peer) {
                Some(Attempt::AskAgain {
                    saw_offline, after, ..
                }) => online && (*saw_offline || now >= *after),
                Some(Attempt::Finished) => false,
                None => online,
            };
            if due && next.is_none() {
                next = Some(peer);
            }
        }
        if self.active.is_some() {
            return None;
        }
        let peer = next?.to_owned();
        self.active = Some(peer.clone());
        Some(peer)
    }

    /// A brief connection change can go unseen; ask again after a
    /// pause if the last row still says connected. Offline rows never wake us.
    pub fn next_retry<'a>(
        &self,
        peers: impl IntoIterator<Item = (&'a str, bool)>,
    ) -> Option<Instant> {
        if self.active.is_some() {
            return None;
        }
        peers
            .into_iter()
            .filter_map(|(id, online)| match self.attempted.get(id)? {
                Attempt::AskAgain { after, .. } if online => Some(*after),
                _ => None,
            })
            .min()
    }

    pub fn answered(&mut self, answer: PairingAnswer, online: bool, now: Instant) {
        if let Some(peer) = self.active.take() {
            let delay = match self.attempted.get(&peer) {
                Some(Attempt::AskAgain { delay, .. }) => (*delay * 2).min(Duration::from_secs(60)),
                _ => Duration::from_secs(5),
            };
            self.attempted.insert(
                peer,
                match answer {
                    PairingAnswer::AskAgain => Attempt::AskAgain {
                        saw_offline: !online,
                        after: now + delay,
                        delay,
                    },
                    PairingAnswer::Finished => Attempt::Finished,
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn companion_authorizes_once_per_change_not_again_on_a_lost_reply_or_reconnect() {
        let mut state = Enrollment::default();
        let now = Instant::now();
        assert!(state.claim("account", 0, now));
        state.answered("account", Authorization::AskAgain(None), now);
        assert!(!state.claim("account", 0, now));
        assert!(!state.waiting(Some("account")));
        assert!(state.claim("account", 1, now));
        state.answered("account", Authorization::WaitForContinue, now);
        assert!(state.waiting(Some("account")));
        assert!(!state.waiting(Some("other")));
        let later = now + Duration::from_secs(600);
        assert!(!state.claim("account", 1, later));
        assert!(state.claim("account", 2, later));
        state.answered("account", Authorization::OrdinarySignIn, later);
        assert!(!state.waiting(Some("account")));
        assert!(!state.claim("account", 3, later));
        assert!(state.claim("other", 3, later));
    }

    #[test]
    fn companion_can_ask_the_same_account_after_the_computer_leaves_it() {
        let mut state = Enrollment::default();
        let now = Instant::now();
        assert!(state.claim("account", 0, now));
        state.answered("account", Authorization::OrdinarySignIn, now);
        assert!(!state.claim("account", 1, now));
        state.computer_left();
        assert!(state.claim("account", 2, now));
        assert!(!state.claim("account", 2, now));
    }

    #[test]
    fn companion_authorization_gets_three_retries_then_waits_for_a_change() {
        let mut state = Enrollment::default();
        let mut now = Instant::now();
        assert!(state.claim("account", 0, now));
        for seconds in [10, 60, 300] {
            state.answered("account", Authorization::AskAgain(None), now);
            let after = now + Duration::from_secs(seconds);
            assert_eq!(state.next_retry("account", 0), Some(after));
            assert!(!state.claim("account", 0, after - Duration::from_millis(1)));
            assert!(state.claim("account", 0, after));
            now = after;
        }
        state.answered("account", Authorization::AskAgain(None), now);
        assert_eq!(state.next_retry("account", 0), None);
        assert!(!state.claim("account", 0, now + Duration::from_secs(300)));
        assert!(state.claim("account", 1, now));
    }

    #[test]
    fn companion_authorization_rate_limit_survives_a_watch_change_but_a_refusal_stops() {
        let mut state = Enrollment::default();
        let now = Instant::now();
        let delay = Duration::from_secs(90);
        let after = now + delay;
        assert!(state.claim("account", 0, now));
        state.answered("account", Authorization::AskAgain(Some(delay)), now);
        assert_eq!(state.next_retry("account", 0), Some(after));
        assert_eq!(state.next_retry("account", 1), Some(after));
        assert!(!state.claim("account", 1, after - Duration::from_millis(1)));
        assert!(state.claim("account", 1, after));
        state.answered("account", Authorization::OrdinarySignIn, after);
        assert_eq!(state.next_retry("account", 2), None);
        assert!(!state.claim("account", 2, after + delay));
    }

    #[test]
    fn companion_pairs_the_online_computer_and_then_the_other_without_retrying_a_refusal() {
        let mut pairs = Pairings::default();
        let now = Instant::now();
        assert_eq!(
            pairs.claim(now, [("off", false), ("on", true)]).as_deref(),
            Some("on")
        );
        assert_eq!(pairs.claim(now, [("off", true), ("on", true)]), None);
        pairs.answered(PairingAnswer::Finished, true, now);
        assert_eq!(
            pairs.claim(now, [("off", true), ("on", true)]).as_deref(),
            Some("off")
        );
        pairs.answered(PairingAnswer::AskAgain, true, now);
        assert_eq!(pairs.claim(now, [("off", true), ("on", true)]), None);
        assert_eq!(pairs.claim(now, [("off", false), ("on", true)]), None);
        assert_eq!(pairs.next_retry([("off", false), ("on", true)]), None);
        assert_eq!(
            pairs.claim(now, [("off", true), ("on", true)]).as_deref(),
            Some("off")
        );
        pairs.answered(PairingAnswer::Finished, true, now);
        assert_eq!(
            pairs.claim(now + Duration::from_secs(60), [("off", true), ("on", true)]),
            None
        );
        pairs.retain(|id| id != "off");
        assert_eq!(
            pairs.claim(now, [("off", true), ("on", true)]).as_deref(),
            Some("off")
        );
    }

    #[test]
    fn companion_retries_a_flicker_the_watch_did_not_see_with_a_capped_pause() {
        let mut pairs = Pairings::default();
        let mut now = Instant::now();
        let online = [("peer", true)];
        assert_eq!(pairs.claim(now, online).as_deref(), Some("peer"));
        for seconds in [5, 10, 20, 40, 60, 60] {
            pairs.answered(PairingAnswer::AskAgain, true, now);
            let after = now + Duration::from_secs(seconds);
            assert_eq!(pairs.next_retry(online), Some(after));
            assert_eq!(pairs.claim(after - Duration::from_millis(1), online), None);
            assert_eq!(pairs.claim(after, online).as_deref(), Some("peer"));
            now = after;
        }
        pairs.answered(PairingAnswer::Finished, true, now);
        assert_eq!(pairs.next_retry(online), None);
        assert_eq!(pairs.claim(now + Duration::from_secs(60), online), None);
    }

    #[test]
    fn companion_mark_distinguishes_signing_out_app_removal_and_computer_departure() {
        use Mark::*;
        use Readiness::*;
        use ReturnToAccount::*;

        let account = Membership::Account("account".into());
        for (mark, membership, readiness, expected) in [
            (SignedOut, &account, Ready, Wait),
            (SignedOut, &Membership::None, Unavailable, Wait),
            (Removed, &account, Ready, Wait),
            (Removed, &Membership::None, Ready, RememberDeparture),
            (Removed, &Membership::Unknown, Unavailable, Wait),
            (ComputerLeft, &Membership::None, Ready, Wait),
            (ComputerLeft, &account, Unavailable, Wait),
            (ComputerLeft, &account, Continue, Wait),
            (ComputerLeft, &account, Ready, CleanUp),
        ] {
            assert_eq!(
                when_computer_account_is_read(mark, membership, readiness),
                expected
            );
        }
    }
}
#[test]
fn companion_signed_out_mark_survives_a_restart_and_unreadable_counts_as_signed_out() {
    let folder =
        std::env::temp_dir().join(format!("alfonso-companion-mark-{}", std::process::id()));
    std::fs::create_dir(&folder).unwrap();
    assert_eq!(saved_mark(&folder), None);
    for mark in [Mark::SignedOut, Mark::Removed, Mark::ComputerLeft] {
        save_mark(&folder, mark).unwrap();
        assert_eq!(saved_mark(&folder), Some(mark));
        clear_mark(&folder).unwrap();
        assert_eq!(saved_mark(&folder), None);
    }
    std::fs::write(folder.join(SIGNED_OUT_FILE), b"not a mark").unwrap();
    assert_eq!(saved_mark(&folder), Some(Mark::SignedOut));
    clear_mark(&folder).unwrap();
    std::fs::create_dir(folder.join(SIGNED_OUT_FILE)).unwrap();
    assert_eq!(saved_mark(&folder), Some(Mark::SignedOut));
    std::fs::remove_dir_all(&folder).unwrap();
}
