//! Sends the request that has the Credential Vault here file the card about
//! giving AI Model Routing its keys back, opens that card, and has the lists
//! of models read again once it was answered. What a request is, how far it
//! is and what each answer means is decided in
//! [`alfonso_core::panes::keys_withheld`]; its button is
//! [`crate::ui::keys_withheld`].
//!
//! Nothing is sent without a press that the input gate let through, and
//! nothing is sent again by the app. The card opens by itself only for the
//! window that was pressed, while that still shows what it showed then.

use std::collections::BTreeMap;
use std::mem::Discriminant;
use std::path::{Path, PathBuf};
use std::time::Instant;

use alfonso_core::panes::keys_withheld::{ARRIVES_WITHIN, Act, Face, Requests};
use alfonso_core::vault_access_view::access;
use alfonso_core::wire::access_request::{self as wire, Answer, Keys, Permission};
use alfonso_core::wire::outbox;
use rune::Tx;

use super::Data;
use crate::dialog::Dialog;
use crate::dialog::one_holder::{AskKey, Held as HeldDialog};
use crate::shown::Shown;
use crate::snapshot_writer::{Queued, Saves};
use crate::state::{App, WindowId};

/// The requests, for every window.
#[derive(Default)]
pub(crate) struct Held {
    requests: Requests,
    /// Where the keys of requests without an answer are kept over a start of
    /// the app. None in a test and in an app that only draws a picture or that
    /// a script drives, which save nothing.
    file: Option<(Saves, PathBuf)>,
    /// The window that shows the card once it arrives.
    opens: Option<Opens>,
    /// Which lists of cards were last looked through.
    cards_seen: Option<u64>,
    /// How many times the lists of models were to be read again, as last
    /// done.
    looks_done: u64,
    /// In a test, the requests that would have left, in order. None leaves.
    #[cfg(test)]
    pub(crate) sent: Option<Vec<(Permission, String)>>,
}

/// A press whose card is still to open.
struct Opens {
    permission: Permission,
    window: WindowId,
    shows: Shows,
    until: Instant,
}

/// What a window shows, as far as a card that opens there by itself depends
/// on it: its page, how often it left one or opened a dialog, and which kind
/// of dialog is open.
#[derive(PartialEq)]
struct Shows {
    view: String,
    departures: u64,
    dialog: Option<Discriminant<Dialog>>,
}

impl Shows {
    fn now(s: &App, window: WindowId) -> Self {
        let shown = s.windows.get(window);
        let dialog = Shown::peek(&shown.dialog).as_ref();
        Self {
            view: s.view_of(window).id.clone(),
            departures: shown.departures,
            dialog: dialog.map(std::mem::discriminant),
        }
    }
}

impl Held {
    /// Goes on with the keys that an earlier run of the app kept in `folder`.
    pub(crate) fn open(&mut self, folder: &Path, saves: &Saves) {
        let path = folder.join(wire::FILE);
        match std::fs::read(&path) {
            Ok(bytes) => self.requests.keep(Keys::read(&bytes)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                alfonso_core::log_line!("{} could not be read: {error}", path.display());
            }
        }
        self.file = Some((saves.clone(), path));
    }

    /// Changes the requests, and saves the keys where that changed them.
    fn change<R>(&mut self, change: impl FnOnce(&mut Requests) -> R) -> R {
        let before = self.requests.keys().clone();
        let result = change(&mut self.requests);
        if let Some((saves, path)) = &self.file
            && before != *self.requests.keys()
        {
            saves.save(path, self.requests.keys().file());
        }
        result
    }

    /// On a retry the key may be unchanged, even if the previous save failed
    /// or the file was read at startup before this writer existed.
    fn save_request(&self) -> Option<Queued> {
        let (saves, path) = self.file.as_ref()?;
        saves.save(path, self.requests.keys().file());
        saves.queued(path)
    }
}

/// The button under the sentence about `groups` of this computer's keys.
pub(crate) fn face(s: &App, groups: &[String]) -> Face {
    let served = s
        .data
        .local_vault
        .takes_access_requests(s.data.sign_ins_transport_epoch);
    s.data.vault_access.requests.face(groups, served)
}

/// The press on the button `control`, which was drawn for `act` under the
/// sentence about `groups`.
pub(crate) fn press(s: &mut App, control: &str, groups: &[String], act: &Act, tx: &mut Tx) {
    let now = face(s, groups);
    if !now.live || now.act.as_ref() != Some(act) {
        return;
    }
    match act {
        Act::Open(_, card) => {
            if !tx.key_repeat() {
                crate::panes::ask_dialog::open_from_outside(s, card, tx);
                tx.instant();
            }
        }
        Act::Allow(permission) => {
            if s.allows(control, &permission.request(), tx) {
                let window = s.windows.id_of(tx.window_key());
                send(s, window, *permission);
                tx.instant();
            }
        }
    }
}

/// Asks the vault once, for a press the input gate let through.
fn send(s: &mut App, window: WindowId, permission: Permission) {
    let now_ms = s.app_clock_ms();
    let mut key = None;
    Shown::apply(&mut s.data.vault_access, |held| {
        key = held.requests.asked(permission, now_ms, outbox::new_id);
        key.is_some()
    });
    let Some(key) = key else {
        return;
    };
    let opens = Opens {
        permission,
        window,
        shows: Shows::now(s, window),
        until: crate::gate::now(s) + ARRIVES_WITHIN,
    };
    let held = Shown::quiet(&mut s.data.vault_access);
    held.opens = Some(opens);
    #[cfg(test)]
    if let Some(sent) = &mut held.sent {
        sent.push((permission, key));
        return;
    }
    let queued = held.save_request();
    let started = Shown::peek(&s.live).as_ref().and_then(|live| {
        let consumer = live.consumer.get()?.clone();
        let out = live.out.clone();
        live.runtime.spawn(async move {
            let answer = if let Some(queued) = queued
                && queued.saved_before_request().await
            {
                wire::ask(&consumer, permission, &key).await
            } else {
                Answer::NotSent("Alfonso couldn’t save the request, so nothing was sent.".into())
            };
            out.change(move |data| answered(data, permission, answer, Instant::now()));
        });
        Some(())
    });
    if started.is_none() {
        let answer = Answer::of(Err(alfonso_core::wire::no_link()));
        let now = crate::gate::now(s);
        answered(&mut s.data, permission, answer, now);
        s.wake_for_poll();
    }
}

/// Takes the vault's answer. `no_approver` means that this computer can't ask
/// the person and no phone can either. Whether this computer can ask by now, or
/// can be set up to, is then read again.
pub(crate) fn answered(data: &mut Data, permission: Permission, answer: Answer, now: Instant) {
    let cannot_ask = matches!(&answer, Answer::Refused { code, .. } if code == "no_approver");
    data.vault_access
        .change(|requests| requests.answered(permission, answer, now));
    data.operator_prompt_after_refusal(cannot_ask);
}

pub(super) fn connection_changed(data: &mut Data) {
    Shown::apply(&mut data.vault_access, |held| {
        held.requests.connection_changed()
    });
}

/// Follows the cards on this computer's list, opens the one a press waits for
/// and has the lists of models read again when it is time. Returns whether
/// anything shown may have changed.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let now = crate::gate::now(s);
    let mut changed = follow_cards(s, now);
    let mut due = None;
    Shown::apply(&mut s.data.vault_access, |held| {
        let (moved, next) = held.requests.tick(now);
        due = next;
        changed |= moved;
        moved
    });
    if let Some(wait) = due {
        tx.wake_after(wait);
    }
    let held = Shown::quiet(&mut s.data.vault_access);
    if held.looks_done != held.requests.looks() {
        held.looks_done = held.requests.looks();
        read_again(s, now);
        changed = true;
    }
    changed | open_arrived(s, now, tx)
}

fn follow_cards(s: &mut App, now: Instant) -> bool {
    let version = Shown::version(&s.data.approvals);
    if Shown::peek(&s.data.vault_access).cards_seen == Some(version) {
        return false;
    }
    let approvals = Shown::peek(&s.data.approvals);
    let cards: BTreeMap<Permission, String> = approvals
        .cards
        .values()
        // Another computer's vault gives nothing to the routing here.
        .filter(|card| card.state == "pending" && approvals.computer_of(&card.id).is_none())
        .filter_map(|card| {
            let permission = Permission::of_card(access(card.vault.as_ref())?)?;
            Some((permission, card.id.clone()))
        })
        .collect();
    let mut changed = false;
    Shown::apply(&mut s.data.vault_access, |held| {
        held.cards_seen = Some(version);
        changed = held.change(|requests| requests.cards_are(cards, now));
        changed
    });
    changed
}

/// Opens the card that the press in this window asked for, once it is listed.
/// The person may have gone on to something else meanwhile: then it stays
/// closed, and the button opens it.
fn open_arrived(s: &mut App, now: Instant, tx: &mut Tx) -> bool {
    let held = Shown::peek(&s.data.vault_access);
    let Some(opens) = &held.opens else {
        return false;
    };
    let window = opens.window;
    let gone = !s.windows.has(window);
    if !gone && s.windows.id_of(tx.window_key()) != window {
        return false;
    }
    let card = held.requests.card(opens.permission).map(str::to_owned);
    let waits = card.is_some() || held.requests.awaits(opens.permission);
    if gone
        || !waits
        || now >= opens.until
        || opens.shows != Shows::now(s, window)
        || !*Shown::peek(&s.windows.get(window).window_active)
    {
        Shown::quiet(&mut s.data.vault_access).opens = None;
        return false;
    }
    // The model of the waiting cards is made from the list a moment later.
    let Some(card) = card.filter(|card| s.model.asks.iter().any(|ask| ask.id == *card)) else {
        return false;
    };
    Shown::quiet(&mut s.data.vault_access).opens = None;
    let held = HeldDialog::Ask(AskKey {
        issuer: None,
        id: card.clone(),
    });
    // A window that shows it already keeps it, and isn't brought forward.
    if s.windows
        .ids()
        .into_iter()
        .any(|one| s.window_holds(&held, one))
    {
        return false;
    }
    let opened = crate::panes::ask_dialog::open_from_outside(s, &card, tx);
    if opened {
        // A press meant for the button or the list that stood there a moment
        // before must not answer the card.
        crate::gate::rest_again(s, window);
        tx.instant();
    }
    opened
}

/// Has everything read again that says in some window that keys are withheld:
/// what routing may see can be different now.
fn read_again(s: &mut App, now: Instant) {
    super::routing_page::keys_answered(&mut s.data);
    super::model_lists::keys_answered(&mut s.data);
    super::quick_sessions::forms::keys_answered(&mut s.data);
    super::import049::keys_answered(s);
    for window in s.windows.ids() {
        let state = &mut *s.windows.get_mut(window);
        let covered = state.covered_dialogs.iter_mut().map(|(dialog, _)| dialog);
        for dialog in state.dialog.iter_mut().chain(covered) {
            match dialog {
                Dialog::Model(opened) => opened.keys_answered(now),
                Dialog::Hire(opened) => opened.keys_answered(),
                Dialog::Details(opened) => opened.keys_answered(&s.data, now),
                _ => {}
            }
        }
    }
    s.wake_for_poll();
}

/// For a scene: the vault here takes requests over the connection there is.
pub(crate) fn sample(data: &mut Data) {
    let op = alfonso_core::wire::Op::VaultAccessRequest;
    let catalog = serde_json::json!({"generation": 1, "modules": [{
        "module_id": op.module(),
        "control_ops": [],
        "roles": [{
            "role": "management_surface",
            "operations": [{"name": op.name(), "kind": "mutate"}],
            "config_schema": {}, "observability": [], "identity_scope": [],
        }],
    }]});
    let catalog = serde_json::from_value(catalog).expect("a sample catalog");
    let link = *data.sign_ins_transport_epoch.get_or_insert(1);
    Shown::apply(&mut data.local_vault, |held| {
        held.observe(link, Some(&catalog))
    });
}

/// For a scene, after [`sample`]: the card that asks to let routing see the
/// keys of `group` waits on this computer's list.
pub(crate) fn sample_waiting(s: &mut App, group: &str) {
    sample(&mut s.data);
    let record = crate::panes::ask_dialog::vault_access_scenes::routing_record(group);
    let card = alfonso_core::wire::consent::card(&record).expect("the sample card reads");
    let id = card.id.clone();
    s.data
        .approvals
        .apply(alfonso_core::wire::consent::Update::Changed(Box::new(card)));
    // Beside what the sample fleet asks already.
    let asks = super::model(&s.data, s.model.now).asks;
    s.model
        .asks
        .extend(asks.into_iter().filter(|ask| ask.id == id));
    let now = crate::gate::now(s);
    follow_cards(s, now);
}

/// For a scene: the vault refused the request for `group` with `code`.
pub(crate) fn sample_refused(s: &mut App, group: &str, code: &str) {
    sample(&mut s.data);
    let Some(permission) = Permission::offered("striatum", group) else {
        return;
    };
    let now = crate::gate::now(s);
    Shown::apply(&mut s.data.vault_access, |held| {
        let requests = &mut held.requests;
        requests.asked(permission, 0, outbox::new_id);
        let refused = Answer::Refused {
            code: code.into(),
            later: false,
        };
        requests.answered(permission, refused, now);
        true
    });
}
