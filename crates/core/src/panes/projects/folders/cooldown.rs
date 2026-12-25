//! GitHub's requests to wait before the vault reads again (`rate_limited`
//! with `retry_after_ms`). The app holds them in memory, apart from any
//! form, rows or choice, by who asked, which read and which account
//! ([`CooldownKey`]): a wait outlasts a change of computer, and closing and
//! opening the form again.
//!
//! Before its deadline no read with the same key is sent. At the deadline
//! nothing is sent either: the app wakes once ([`Cooldowns::wake`]) so the
//! form's Check again turns on, and only a press of it reads again. The
//! words say how long to wait as GitHub said it, once, and don't count down.

use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

use crate::wire::Op;

/// The vault read a wait holds back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum VaultRead {
    /// `github.installations`: the accounts.
    Accounts,
    /// `github.installation_repositories`: one account's repositories, any
    /// page of them.
    Repositories,
}

impl VaultRead {
    pub fn op(self) -> Op {
        match self {
            Self::Accounts => Op::GithubInstallations,
            Self::Repositories => Op::GithubInstallationRepositories,
        }
    }
}

/// Which reads a wait holds back: those `caller` makes of `read`, for the
/// account `installation` when the read names one.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CooldownKey {
    /// Who the app reads for: the person signed in, as the app names them.
    pub caller: String,
    pub read: VaultRead,
    pub installation: Option<u64>,
}

/// The longest wait held, so a deadline can always be reckoned.
const LONGEST: Duration = Duration::from_secs(7 * 24 * 60 * 60);

#[derive(Clone, Debug, PartialEq, Eq)]
struct Hold {
    until: Instant,
    words: String,
}

/// Every wait GitHub asked for in this app session.
#[derive(Clone, Debug, Default)]
pub struct Cooldowns {
    held: BTreeMap<CooldownKey, Hold>,
}

impl Cooldowns {
    /// GitHub asked `key`'s reads to wait `retry_after` from `now`. A later
    /// deadline already held stays.
    pub fn hold(&mut self, key: CooldownKey, retry_after: Duration, now: Instant) {
        let until = now + retry_after.min(LONGEST);
        let hold = Hold {
            until,
            words: wait_words(retry_after),
        };
        match self.held.get(&key) {
            Some(held) if held.until >= until => {}
            _ => {
                self.held.insert(key, hold);
            }
        }
    }

    /// Whether `key` holds a wait, past its deadline or not. Until Check
    /// again is pressed, nothing reads with that key on its own.
    pub fn held(&self, key: &CooldownKey) -> bool {
        self.held.contains_key(key)
    }

    /// Whether `key`'s deadline is still ahead at `now`: no read with that
    /// key may go, not even on a press.
    pub fn waiting(&self, key: &CooldownKey, now: Instant) -> bool {
        self.held.get(key).is_some_and(|hold| hold.until > now)
    }

    /// The words for `key`'s wait, as said when GitHub asked.
    pub fn words(&self, key: &CooldownKey) -> Option<&str> {
        self.held.get(key).map(|hold| hold.words.as_str())
    }

    /// A press of Check again read with `key` after its deadline: the wait
    /// is over.
    pub fn release(&mut self, key: &CooldownKey) {
        self.held.remove(key);
    }

    /// The one time the app wakes for: the nearest deadline still ahead.
    /// Nothing is read then; Check again turns on.
    pub fn wake(&self, now: Instant) -> Option<Instant> {
        self.held
            .values()
            .map(|hold| hold.until)
            .filter(|until| *until > now)
            .min()
    }
}

/// How long to wait, in the words of a notice: seconds below a minute,
/// otherwise whole minutes rounded up, one in the singular.
pub fn wait_words(wait: Duration) -> String {
    format!("Check again in {}", wait_length(wait))
}

pub(super) fn wait_length(wait: Duration) -> String {
    let millis = wait.as_millis();
    if millis < 60_000 {
        match millis.div_ceil(1_000).max(1) {
            1 => "1 second".into(),
            seconds => format!("{seconds} seconds"),
        }
    } else {
        match millis.div_ceil(60_000) {
            1 => "1 minute".into(),
            minutes => format!("{minutes} minutes"),
        }
    }
}

#[cfg(test)]
mod tests;
