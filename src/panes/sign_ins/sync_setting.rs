//! The vault's `secrets_sync` setting: whether it keeps saved keys and
//! secrets in step across the person's computers. Both tabs of the place
//! follow it: the Secrets tab's opening lines, and the button that keeps a
//! key or secret on this computer alone, which shows, and sends, only while
//! a read proved it on.
//!
//! One read serves both tabs: `config.show` of the Credential Vault, asked
//! while the place shows. What it found holds only while nothing since may
//! have changed it: the same connection, the place still shown since the
//! read was asked, and no change to the vault's settings, nor a lapse of
//! the settings watch that would report one
//! ([`crate::source::settings_reads::vault_settings_seen`]). Anything else
//! sets it aside at once, and the place asks again: one read at a time,
//! and an answer to a read asked before is dropped. A question opened over
//! one read loses its authority when that read is set aside, even if the
//! next read says the same ([`proof`]).

use alfonso_core::sign_ins::secrets as rules;
use alfonso_core::wire;
use rune::Tx;
use tokio::sync::mpsc;

use crate::shown::Shown;
use crate::source::settings_reads::vault_settings_seen;
use crate::state::App;

type Inbox = (
    mpsc::UnboundedSender<(u64, Option<bool>)>,
    mpsc::UnboundedReceiver<(u64, Option<bool>)>,
);

#[derive(Default)]
pub(super) struct Read {
    /// The connection the current read belongs to.
    epoch: Option<u64>,
    /// The settings count ([`vault_settings_seen`]) it belongs to.
    seen: u64,
    /// Whether the place showed at the last poll.
    showing: bool,
    /// Counts the reads set aside; an answer carries the count it was
    /// asked under, and one asked under another count is dropped.
    generation: u64,
    /// The current generation has asked, or a picture stands for its answer.
    asked: bool,
    /// The generation of the read on its way, perhaps one set aside since.
    /// No other is asked until that read answers, and only its own answer
    /// frees the slot: a late answer to an earlier read never does.
    outstanding: Option<u64>,
    inbox: Option<Inbox>,
    /// The setting as the current generation read it. None until a read
    /// answers, and when it couldn't be read.
    value: Option<bool>,
    /// What the last read said, for the page's words alone: they stay as they
    /// are while the setting is read again. No press goes by it.
    known: Option<bool>,
    #[cfg(test)]
    pub(super) asks: Option<Vec<u64>>,
}

impl Read {
    #[cfg(test)]
    pub(super) fn value(&self) -> Option<bool> {
        self.value
    }

    pub(super) fn known(&self) -> Option<bool> {
        self.known
    }
}

/// For a test: the reads so far were made over a connection that has since
/// been replaced, as when the link drops and comes back.
#[cfg(test)]
pub(super) fn connection_replaced(s: &mut App) {
    s.panes.sign_ins.sync.epoch = Some(u64::MAX);
}

/// Whether keys and secrets sync, as a read that still holds proved it.
/// It is checked at each press, so a change to the vault's settings the
/// app has taken in, or a new connection, counts even before the next poll.
pub(super) fn on(s: &App) -> bool {
    let read = &Shown::peek(&s.panes.sign_ins).sync;
    read.value == Some(true)
        && read.seen == vault_settings_seen(&s.data)
        && read.epoch == super::route::consumer(s).map(|(_, epoch)| epoch)
}

/// The read that proves keys and secrets sync now, by its generation; None
/// while nothing proves it. A question opened under one proof keeps its
/// authority only while that same proof stands: one set aside and read
/// again, even as on, is another.
pub(super) fn proof(s: &App) -> Option<u64> {
    on(s).then(|| Shown::peek(&s.panes.sign_ins).sync.generation)
}

/// The setting a picture or a test stands for, as if the current read had
/// answered it.
pub(super) fn picture(s: &mut App, value: Option<bool>) {
    let seen = vault_settings_seen(&s.data);
    let epoch = super::route::consumer(s).map(|(_, epoch)| epoch);
    let read = &mut s.panes.sign_ins.sync;
    read.epoch = epoch;
    read.seen = seen;
    read.asked = true;
    read.value = value;
    read.known = value;
}

#[cfg(not(test))]
fn reads_early(_: &App) -> bool {
    true
}

/// The stand-in services of this crate's tests list every call they get, so
/// there only a test that answers this read itself has it asked early.
#[cfg(test)]
fn reads_early(s: &App) -> bool {
    Shown::peek(&s.panes.sign_ins).sync.asks.is_some()
}

/// Sets aside what was read when it may no longer hold, takes answers, and
/// asks again while the place shows. True when what the place shows may
/// have changed.
pub(super) fn poll(s: &mut App, _: &mut Tx) -> bool {
    let epoch = super::route::consumer(s).map(|(_, epoch)| epoch);
    let seen = vault_settings_seen(&s.data);
    let showing = !super::windows_showing(s).is_empty();
    let mut changed = false;
    let read = Shown::peek(&s.panes.sign_ins).sync.clone_state();
    let left = read.showing && !showing;
    if read.epoch != epoch || read.seen != seen || left {
        let read = &mut s.panes.sign_ins.sync;
        changed = read.value.is_some();
        if read.epoch != epoch {
            // A read over the connection replaced may never answer: the
            // slot goes to the next read. Its answer, if one comes, is
            // dropped as asked before and frees nothing.
            read.outstanding = None;
        }
        read.epoch = epoch;
        read.seen = seen;
        read.generation += 1;
        read.asked = false;
        read.value = None;
    }
    if read.showing != showing {
        Shown::quiet(&mut s.panes.sign_ins).sync.showing = showing;
    }
    while let Some((generation, value)) = Shown::quiet(&mut s.panes.sign_ins)
        .sync
        .inbox
        .as_mut()
        .and_then(|(_, inbox)| inbox.try_recv().ok())
    {
        changed |= receive(s, generation, value);
    }
    let view = Shown::peek(&s.panes.sign_ins);
    // A picture's window holds no connection; its setting is the scene's.
    let pictured = view.preview.is_some() || view.secrets.pictured();
    // Before the place is first opened, too, so that its words are there.
    let wanted = showing || (view.sync.known.is_none() && reads_early(s));
    if wanted && !view.sync.asked && view.sync.outstanding.is_none() && !pictured {
        ask(s);
    }
    changed
}

/// Takes the answer to the read asked under `generation`: it frees the slot
/// only if it is the read on its way, and is kept only when no read has
/// been set aside since. True when it changed the setting.
pub(super) fn receive(s: &mut App, generation: u64, value: Option<bool>) -> bool {
    let read = Shown::peek(&s.panes.sign_ins).sync.clone_state();
    if read.outstanding == Some(generation) {
        Shown::quiet(&mut s.panes.sign_ins).sync.outstanding = None;
    }
    let known = Shown::peek(&s.panes.sign_ins).sync.known;
    if read.generation != generation || (read.value, known) == (value, value) {
        return false;
    }
    let read = &mut s.panes.sign_ins.sync;
    read.value = value;
    read.known = value;
    true
}

/// What [`poll`] compares, copied out so the state can be changed after.
struct Copied {
    epoch: Option<u64>,
    seen: u64,
    showing: bool,
    generation: u64,
    outstanding: Option<u64>,
    value: Option<bool>,
}

impl Read {
    fn clone_state(&self) -> Copied {
        Copied {
            epoch: self.epoch,
            seen: self.seen,
            showing: self.showing,
            generation: self.generation,
            outstanding: self.outstanding,
            value: self.value,
        }
    }
}

fn ask(s: &mut App) {
    #[cfg(test)]
    if s.panes.sign_ins.sync.asks.is_some() {
        // A test answers the read itself, through `receive`.
        let read = &mut s.panes.sign_ins.sync;
        let generation = read.generation;
        read.asks.get_or_insert_with(Vec::new).push(generation);
        read.asked = true;
        read.outstanding = Some(generation);
        return;
    }
    let Some((consumer, epoch)) = super::route::consumer(s) else {
        return;
    };
    let Some(live) = s.live.as_ref() else {
        return;
    };
    let wake = live.poll_waker();
    let read = &mut s.panes.sign_ins.sync;
    if read.epoch != Some(epoch) {
        return;
    }
    read.asked = true;
    let generation = read.generation;
    read.outstanding = Some(generation);
    let send = read
        .inbox
        .get_or_insert_with(mpsc::unbounded_channel)
        .0
        .clone();
    live.launch(async move {
        let value = match consumer
            .config_show(rules::VAULT_MODULE.to_owned(), None, None)
            .await
        {
            Ok(reply) => match wire::settings::show_of(reply) {
                Ok(show) => serde_json::to_vec(&show.effective)
                    .ok()
                    .and_then(|effective| rules::sync_setting(&effective)),
                Err(error) => {
                    alfonso_core::log_line!("sign-ins: unreadable vault settings: {error}");
                    None
                }
            },
            Err(error) => {
                alfonso_core::log_line!("sign-ins: reading the vault's sync setting: {error}");
                None
            }
        };
        if send.send((generation, value)).is_ok() {
            wake();
        }
    });
}
