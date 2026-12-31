//! The private personas this computer keeps, as `persona.list` last gave
//! them, for the Catalog's list and its persona cards.
//!
//! An open hire form, and a Fonso's open details, read it too while a private
//! persona is among the personas they offer: only this list says which of its
//! versions is the newest, and what the person called it.
//!
//! The list is read once per connection to this computer while a window
//! shows the Catalog or such a form, and again on each new connection: a list
//! read over an earlier connection is dropped, never shown in its place. It is read once
//! more when a write settled, when the installed version of a Catalog persona
//! changed (the service may then have made new versions of the personas built
//! on it), and when an edit was refused because the list was out of date. Only
//! the newest read may land. A read that failed is made again after a pause that
//! grows while they go on failing, or at once with Try again; until one answers
//! the last list of this connection stands. A window drawn with no connection (a
//! scene, a script) reads nothing.
//!
//! It also counts this computer's connections for every private persona
//! editor and deletion: the link coming up, and the transport's own reports
//! of a connection lost or replaced (`connection::connection_changed`),
//! which come even when the link's label stays the same. Each opening
//! follows the count (`persona_save::source::follow_connection`).

use std::collections::BTreeSet;
use std::time::Instant;

use alfonso_core::panes::catalog::Pick;
use alfonso_core::panes::persona_authoring::WriteOwner;
use alfonso_core::panes::persona_editor::Offers;
use alfonso_core::panes::private_personas::{Known, Versions};
use alfonso_core::wire::persona_authoring::SlotReference;
use alfonso_core::wire::persona_authoring::private::{
    Installed, InstalledSelection, PersonaList, list_params, list_reply,
};
use alfonso_core::wire::{Op, retry_wait};

use super::Data;
use crate::shown::Shown;
use crate::state::{App, WindowId};

pub(crate) mod renewals;
pub(crate) mod watch;

/// What the record of installed packages calls a persona.
const PERSONA: &str = "persona";

/// What the Catalog knows of this computer's private personas.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Reading {
    /// Not asked over this connection yet.
    #[default]
    Unread,
    /// Asked, with no answer yet.
    Out,
    Read(PersonaList),
    /// The service didn't answer with a list.
    Failed,
}

#[derive(Default)]
pub(crate) struct Held {
    pub(crate) reading: Reading,
    /// The last list read over this connection, while a newer read is owed,
    /// out or has failed: shown until one answers, so the card a write was
    /// made from stays.
    before: Option<PersonaList>,
    /// Reads that failed in a row, and when the next one goes.
    failures: u32,
    again_at: Option<Instant>,
    /// The version a window's last save made, picked once the list has it.
    made: Option<(WindowId, SlotReference)>,
    /// Whether the picks still have to follow the newest list.
    unfollowed: bool,
    /// The app's count of connections to this computer: each connection
    /// has its own number, which what a card was drawn over names. A first
    /// connection takes one more; a connection lost or replaced gives up
    /// its number at once, and the connection made after it takes the next
    /// one.
    pub(crate) generation: u64,
    connected: bool,
    /// Whether the connection was lost and hasn't come back. Nothing a
    /// private persona's write rests on is read meanwhile, and no write is
    /// sent.
    down: bool,
    /// The connection, as `generation` and `down`, that the editors' and
    /// deletions' core openings were last brought onto.
    followed: (u64, bool),
    /// The number of the newest read, which alone may land.
    asked: u64,
    /// The one keeper of private persona writes for the running app, across
    /// windows and editor openings: each computer's one write out or
    /// unresolved, and every request key sent. Saves and deletions go out
    /// only through it (`dialog::persona_save`).
    pub(crate) owner: WriteOwner,
    /// Dropping an inventory and then reading identical rows is still a new
    /// selection: a review from before the gap cannot use the new answer.
    selection: Option<(Inventory, InstalledSelection)>,
    selection_revision: u64,
    /// The Catalog personas installed here when the list was last known to
    /// follow them, by name and version, and the count of changes to the
    /// Catalog's state that was last looked at. None before that is known.
    personas: Option<BTreeSet<(String, String)>>,
    catalog_seen: Option<u64>,
    /// The buttons this computer's Agent Coordination can answer for, as the
    /// module catalog last listed its operations over this connection.
    pub(crate) offers: Offers,
    pub(crate) for_fonso: Option<alfonso_core::panes::persona_for_fonso::Method>,
    pub(crate) sets_fonso_persona: bool,
    /// An instructions save can still succeed after its window closed. Keep
    /// its exact receipt lookup and what to show on reopening.
    pub(crate) fonso_receipts: Vec<crate::dialog::persona_for_fonso::Pending>,
    /// Which base's update made each version the service made by itself.
    pub(crate) renewals: renewals::Renewals,
    /// Bookkeeping of `persona.list_watch` on this connection (rules, running
    /// task and queued arrivals). No draw reads it; a draw sees only what a
    /// changed list writes into `reading` or a dialog's opening.
    watch: alfonso_core::panes::persona_authoring::ListWatch,
    watch_run: Option<watch::WatchRun>,
    watch_visit: u64,
    hint_task: Option<tokio::task::JoinHandle<()>>,
    watch_pending: std::collections::VecDeque<(u64, u64, watch::Pending)>,
    /// Stands in for this computer's connection in a test.
    #[cfg(test)]
    pub(crate) calls: Option<super::agent_dialogs::Calls>,
}

impl Held {
    /// The list as last read over the current connection, if one was: the
    /// one from before a write or a failed read too, while it is read again.
    pub(crate) fn list(&self) -> Option<&PersonaList> {
        match &self.reading {
            Reading::Read(list) => Some(list),
            Reading::Unread | Reading::Out | Reading::Failed => self.before.as_ref(),
        }
    }

    /// Whether the person's own personas couldn't be read over this
    /// connection and none are shown, so the page has to say so rather than
    /// look as if there were none.
    pub(crate) fn unread(&self) -> bool {
        self.failures > 0 && self.list().is_none()
    }

    /// Whether the connection was lost and hasn't come back.
    pub(crate) fn is_down(&self) -> bool {
        self.down
    }

    /// The connection was lost, or replaced when `down` is false: what was
    /// read over it backs nothing now, and its number is given up. A loss
    /// heard of twice, by the link and by the transport, gives up one.
    fn lost(&mut self, down: bool) {
        if !self.down {
            self.generation += 1;
        }
        self.down = down;
        self.offers = Offers::default();
        self.for_fonso = None;
        self.sets_fonso_persona = false;
        self.forget();
    }

    /// The link came up: a first connection takes a new number, and one
    /// made again after a loss keeps the number the loss gave it.
    fn came_back(&mut self) {
        if !std::mem::take(&mut self.down) {
            self.generation += 1;
        }
        self.forget();
    }

    /// Drops the list held, and the answer of any read still out.
    fn forget(&mut self) {
        self.stop_watch();
        self.watch.relink();
        self.reading = Reading::Unread;
        self.before = None;
        self.failures = 0;
        self.again_at = None;
        self.renewals.disconnected();
        self.asked += 1;
    }
}

/// What the app knows of the versions of this computer's private personas,
/// for a list to pick a persona from.
pub(crate) fn versions(held: &Held) -> Versions {
    match held.list() {
        Some(list) => Versions::Known(Known::of(list)),
        None if held.unread() => Versions::Unread,
        None => Versions::Reading,
    }
}

/// Whether a dialog open in any window, on top or under another, offers a
/// private persona of this computer or names the one its Fonso runs.
pub(super) fn offered_in_a_dialog(s: &App) -> bool {
    s.windows.ids().into_iter().any(|window| {
        let held = s.windows.get(window);
        let covered = Shown::peek(&held.covered_dialogs)
            .iter()
            .map(|(dialog, _)| dialog);
        Shown::peek(&held.dialog)
            .iter()
            .chain(covered)
            .any(|dialog| match dialog {
                crate::dialog::Dialog::Hire(opened) => opened.offers_private_here(),
                crate::dialog::Dialog::Details(opened) => opened.offers_private_here(s),
                _ => false,
            })
    })
}

/// Follows the connection to this computer and reads the list while the
/// Catalog `wanted` it or an open dialog does, once per connection. True when
/// what is held changed.
pub(crate) fn poll(s: &mut App, wanted: bool) -> bool {
    let read_now = wanted || offered_in_a_dialog(s);
    let connected = s.data.link.is_connected();
    let mut changed = false;
    if connected != Shown::peek(&s.data.persona_list).connected {
        Shown::apply(&mut s.data.persona_list, |held| {
            held.connected = connected;
            // A list read over the connection that ended describes nothing
            // the person can act on now.
            if connected {
                held.came_back();
            } else {
                held.lost(true);
            }
            true
        });
        changed = true;
    }
    changed |= follow_installed(s);
    let held = Shown::peek(&s.data.persona_list);
    if read_now && connected && !held.down {
        match held.reading {
            Reading::Unread => read(s),
            Reading::Failed => read_again(s),
            Reading::Out | Reading::Read(_) => {}
        }
    }
    changed |= watch::poll(s, connected);
    changed |= follow_picks(s);
    if wanted && connected && !down(s) {
        renewals::poll(s);
    }
    // The editors and deletions open in any window follow a connection
    // lost, replaced or made again, whichever report told of it, and a write
    // whose answer the earlier one took with it is looked up.
    changed |= crate::dialog::persona_save::source::follow_connection(s);
    changed | crate::dialog::persona_save::source::check_after_reconnecting(s)
}

/// Has the list read again once the Catalog learned that a persona's
/// installed version here changed, was added or is gone: by an install, an
/// update or a removal from this app, or by its own watch or read. The first
/// answer says what is installed, not that it changed, and a read of it that
/// failed says nothing. True when what is held changed.
fn follow_installed(s: &mut App) -> bool {
    let seen = Some(Shown::version(&s.data.cloud_catalog));
    if Shown::peek(&s.data.persona_list).catalog_seen == seen {
        return false;
    }
    Shown::quiet(&mut s.data.persona_list).catalog_seen = seen;
    let catalog = Shown::peek(&s.data.cloud_catalog);
    let Some(installed) = catalog.installed.as_ref().and_then(|answer| answer.read()) else {
        return false;
    };
    let personas: BTreeSet<(String, String)> = installed
        .iter()
        .filter(|one| one.kind == PERSONA)
        .map(|one| (one.name.clone(), one.version.clone()))
        .collect();
    let held = Shown::quiet(&mut s.data.persona_list);
    if held.personas.as_ref() == Some(&personas) {
        return false;
    }
    if held.personas.replace(personas).is_none() {
        return false;
    }
    reread(s);
    true
}

/// This computer's connection was reported lost, replaced or back, as
/// `connection::connection_changed` works it out from the transport's
/// epochs: `lost` once per loss (a drop, or a new epoch with no drop
/// reported before it), `restored` when the connection is up again.
pub(crate) fn connection_changed(data: &mut Data, lost: bool, restored: bool) {
    let down = Shown::peek(&data.persona_list).down;
    if lost {
        Shown::apply(&mut data.persona_list, |held| {
            held.lost(!restored);
            true
        });
    } else if restored && down {
        Shown::apply(&mut data.persona_list, |held| {
            held.came_back();
            true
        });
    }
}

/// Takes the buttons the newest module catalog allows.
pub(super) fn observe_offers(data: &mut Data, offers: Offers) {
    Shown::apply(&mut data.persona_list, |held| {
        std::mem::replace(&mut held.offers, offers) != offers
    });
}

pub(super) fn observe_for_fonso(
    data: &mut Data,
    method: Option<alfonso_core::panes::persona_for_fonso::Method>,
    sets_persona: bool,
) {
    Shown::apply(&mut data.persona_list, |held| {
        (std::mem::replace(&mut held.for_fonso, method) != method)
            | (std::mem::replace(&mut held.sets_fonso_persona, sets_persona) != sets_persona)
    });
}

/// Whether this computer's connection was lost and hasn't come back.
pub(crate) fn down(s: &App) -> bool {
    Shown::peek(&s.data.persona_list).down
}

/// The connection the editors' and deletions' openings are to be on now,
/// as its number and whether it is down, when it moved since they were
/// last brought onto one; it is then taken as followed.
pub(crate) fn moved(s: &mut App) -> Option<(u64, bool)> {
    let held = Shown::peek(&s.data.persona_list);
    let now = (held.generation, held.down);
    if held.followed == now {
        return None;
    }
    Shown::quiet(&mut s.data.persona_list).followed = now;
    Some(now)
}

/// Whether a write sent now leaves over the connection the window knows
/// of: the transport the client holds is the one its last report named. A
/// replacement the window hasn't heard of yet sends nothing; its report
/// retires what the write rested on.
pub(crate) fn transport_current(s: &App) -> bool {
    let reported = s.data.sign_ins_transport_epoch;
    if reported == Some(0) {
        return false;
    }
    let Some(consumer) = s.live.as_ref().and_then(|live| live.consumer.get()) else {
        return false;
    };
    reported.is_none_or(|reported| reported == consumer.current_epoch())
}

/// Makes a read that failed again once its pause is over, planning that pause
/// when it isn't yet.
fn read_again(s: &mut App) {
    let now = crate::gate::now(s);
    let held = Shown::quiet(&mut s.data.persona_list);
    match held.again_at {
        Some(at) if at <= now => read(s),
        Some(_) => {}
        None => {
            let wait = retry_wait(held.failures);
            held.again_at = Some(now + wait);
            if let Some(live) = s.live.as_ref() {
                live.wake_in(wait);
            }
        }
    }
}

/// Try again: the read that failed goes at once, at the person's press.
pub(crate) fn try_again(s: &mut App) {
    if Shown::peek(&s.data.persona_list).reading == Reading::Failed {
        reread(s);
    }
}

fn read(s: &mut App) {
    let held = Shown::quiet(&mut s.data.persona_list);
    held.asked += 1;
    held.again_at = None;
    held.reading = Reading::Out;
    let (asked, generation) = (held.asked, held.generation);
    #[cfg(test)]
    if let Some(calls) = &mut held.calls {
        let reply = calls(Op::CorePersonaList, list_params());
        land(
            &mut s.data,
            asked,
            generation,
            list_reply(reply.as_deref()).ok(),
        );
        return;
    }
    let Some(live) = s.live.as_ref() else {
        return;
    };
    let Some(conn) = live.here_conn() else {
        return;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let reply = conn
            .call(
                Op::CorePersonaList,
                &list_params(),
                alfonso_core::wire::call_options(),
            )
            .await;
        let list = list_reply(reply.as_deref()).ok();
        out.change(move |data| land(data, asked, generation, list));
    });
}

/// Keeps the answer of read `asked`, made over connection `generation`,
/// when it is still the newest read over the current connection.
fn land(data: &mut Data, asked: u64, generation: u64, list: Option<PersonaList>) {
    let held = Shown::peek(&data.persona_list);
    if held.asked != asked || held.generation != generation {
        return;
    }
    Shown::apply(&mut data.persona_list, |held| {
        held.watch.explicit_read();
        let Some(list) = list else {
            held.failures = held.failures.saturating_add(1);
            held.reading = Reading::Failed;
            return true;
        };
        held.renewals.keep(&list);
        held.reading = Reading::Read(list);
        held.before = None;
        held.failures = 0;
        held.unfollowed = true;
        true
    });
}

/// Puts `list` in place as read over the current connection, for a scene,
/// from a computer that can answer every button.
pub(crate) fn scene(s: &mut App, list: PersonaList) {
    Shown::apply(&mut s.data.persona_list, |held| {
        held.offers = Offers::ALL;
        held.reading = Reading::Read(list);
        true
    });
}

/// Lets this computer answer for every button of the persona editor, as a
/// stand-in in a test can.
#[cfg(test)]
pub(crate) fn offer_all(s: &mut App) {
    observe_offers(&mut s.data, Offers::ALL);
}

/// The list may be out of date: a write to this computer's private personas
/// settled, a persona they can build on changed, or an edit was refused as
/// one of a version that isn't the newest. It is read again once, while a
/// window shows the Catalog, or when one next does.
pub(crate) fn reread(s: &mut App) {
    s.wake_for_poll();
    Shown::apply(&mut s.data.persona_list, |held| {
        let was = std::mem::take(&mut held.reading);
        // A read still out is overtaken: only the newest may land.
        held.asked += 1;
        let changed = was != Reading::Unread;
        if let Reading::Read(list) = was {
            held.before = Some(list);
        }
        changed
    });
}

/// Picks `slot`, the version a save in `window` made, once the list has it.
pub(crate) fn pick_when_listed(s: &mut App, window: WindowId, slot: SlotReference) {
    Shown::quiet(&mut s.data.persona_list).made = Some((window, slot));
}

/// Brings each window's picked private persona onto the newest list. A
/// persona is picked by its version, and a save or a deletion makes another
/// version current: the pick moves to that one, so its card stays open.
fn follow_picks(s: &mut App) -> bool {
    if !Shown::peek(&s.data.persona_list).unfollowed {
        return false;
    }
    let held = Shown::quiet(&mut s.data.persona_list);
    held.unfollowed = false;
    let made = held.made.take();
    let current: Vec<SlotReference> = held
        .list()
        .into_iter()
        .flat_map(PersonaList::rows)
        .filter(|row| row.is_latest())
        .map(|row| row.slot().clone())
        .collect();
    let mut changed = false;
    for window in s.windows.ids() {
        let picked = &s.windows.get(window).panes.catalog.pick;
        let made = made
            .as_ref()
            .filter(|(made_in, _)| *made_in == window)
            .and_then(|(_, made)| current.iter().find(|slot| *slot == made));
        let same = match picked {
            Some(Pick::Private(picked)) => current.iter().find(|slot| slot.slug == picked.slug),
            _ => None,
        };
        let Some(slot) = made.or(same) else {
            continue;
        };
        let pick = Some(Pick::Private(slot.clone()));
        if *picked != pick {
            s.windows.get_mut(window).panes.catalog.pick = pick;
            changed = true;
        }
    }
    changed
}

/// Runs `f` with the app's keeper of private persona writes. It is taken
/// out for the call, so `f` may use the rest of the app; changing it marks
/// nothing to draw again: the dialogs that show a write keep their own
/// state.
pub(crate) fn with_owner<R>(s: &mut App, f: impl FnOnce(&mut App, &mut WriteOwner) -> R) -> R {
    let mut owner = std::mem::take(&mut Shown::quiet(&mut s.data.persona_list).owner);
    let result = f(s, &mut owner);
    Shown::quiet(&mut s.data.persona_list).owner = owner;
    result
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Inventory {
    generation: u64,
    revision: u64,
}

/// Number the selection once for all windows, including the connection and
/// inventory it came from. A repeated delivery without a change keeps its number.
pub(crate) fn selection(s: &mut App, installed: Vec<Installed>) -> Option<InstalledSelection> {
    let revision = super::catalog_reads::persona_inventory(s);
    let held = Shown::quiet(&mut s.data.persona_list);
    let Some(revision) = revision else {
        held.selection = None;
        return None;
    };
    let inventory = Inventory {
        generation: held.generation,
        revision,
    };
    if let Some((origin, given)) = &held.selection
        && *origin == inventory
        && given.installed == installed
    {
        return Some(given.clone());
    }
    held.selection_revision += 1;
    let selection = InstalledSelection {
        revision: held.selection_revision,
        installed,
    };
    held.selection = Some((inventory, selection.clone()));
    Some(selection)
}

#[cfg(test)]
mod stale_read_tests {
    //! The Catalog's list of this computer's private personas takes only
    //! the answer of the newest read asked over the current connection: an
    //! answer to a read asked before the connection was made again, or to
    //! one a newer read overtook, is dropped. The count of connections
    //! follows the transport's reports as well as the link's label.

    use alfonso_core::panes::catalog::Pick;
    use alfonso_core::wire::Link;
    use alfonso_core::wire::persona_authoring::SlotReference;
    use alfonso_core::wire::persona_authoring::private::{PersonaList, list_reply};
    use subc_client_rs::ConnectionState;

    use super::{Reading, land, pick_when_listed, poll, read, reread};
    use crate::shown::Shown;
    use crate::source::connection::connection_changed;
    use crate::state::App;

    fn connected() -> Link {
        Link::Connected {
            modules: 1,
            ready: 1,
        }
    }

    fn reading(s: &App) -> Reading {
        Shown::peek(&s.data.persona_list).reading.clone()
    }

    /// The connection's number, and whether it is down.
    fn count(s: &App) -> (u64, bool) {
        let held = Shown::peek(&s.data.persona_list);
        (held.generation, held.down)
    }

    /// The transport's reports move the count with the link's label never
    /// changing: a drop gives up the connection's number at once, and
    /// nothing is read until it is reported back, when the next number is
    /// kept. A drop and its restore drained together before any poll give
    /// up one number, as does a replacement with no drop reported; a report
    /// of the same transport gives up none, and a loss heard of three
    /// times, by the transport and the label, one.
    #[test]
    fn the_transports_reports_count_connections_with_the_label_unchanged() {
        let mut rt = crate::screen_tests::window();
        rt.update(|s, _| {
            let list = crate::panes::catalog::persona_scenes::private_list();
            assert!(s.live.is_none());
            *s.data.link = connected();
            poll(s, true);
            assert_eq!(reading(s), Reading::Out, "read once connected");
            let (first, _) = count(s);
            let asked = {
                let held = Shown::peek(&s.data.persona_list);
                (held.asked, held.generation)
            };

            connection_changed(&mut s.data, ConnectionState::Dropped);
            assert_eq!(count(s), (first + 1, true), "dropped");
            poll(s, true);
            assert_eq!(reading(s), Reading::Unread, "nothing is read while down");
            connection_changed(&mut s.data, ConnectionState::Restored { epoch: 2 });
            assert_eq!(count(s), (first + 1, false), "back after the drop");
            land(&mut s.data, asked.0, asked.1, Some(list.clone()));
            assert_eq!(reading(s), Reading::Unread, "asked before the drop");
            poll(s, true);
            assert_eq!(reading(s), Reading::Out, "read again once back");

            connection_changed(&mut s.data, ConnectionState::Dropped);
            connection_changed(&mut s.data, ConnectionState::Restored { epoch: 3 });
            assert_eq!(count(s), (first + 2, false), "drained together");
            connection_changed(&mut s.data, ConnectionState::Restored { epoch: 3 });
            assert_eq!(count(s), (first + 2, false), "the same transport");
            connection_changed(&mut s.data, ConnectionState::Restored { epoch: 4 });
            assert_eq!(count(s), (first + 3, false), "replaced with no drop");

            connection_changed(&mut s.data, ConnectionState::Dropped);
            connection_changed(&mut s.data, ConnectionState::Dropped);
            *s.data.link = Link::Connecting;
            poll(s, true);
            assert_eq!(count(s), (first + 4, true), "one loss, heard three times");
        });
    }

    #[test]
    fn a_list_asked_before_a_reconnection_or_overtaken_never_lands() {
        let mut rt = crate::screen_tests::window();
        rt.update(|s, _| {
            let list = crate::panes::catalog::persona_scenes::private_list();
            let connected = || Link::Connected {
                modules: 1,
                ready: 1,
            };
            let reading = |s: &crate::state::App| Shown::peek(&s.data.persona_list).reading.clone();
            let asked = |s: &crate::state::App| {
                let held = Shown::peek(&s.data.persona_list);
                (held.asked, held.generation)
            };
            // A window drawn with no connection: a read asked here never
            // leaves the app, and its answer is handed in below.
            assert!(s.live.is_none());
            *s.data.link = connected();
            poll(s, false);

            // Asked over this connection; the connection drops and is made
            // again before the answer comes.
            read(s);
            let (number, generation) = asked(s);
            *s.data.link = Link::Connecting;
            poll(s, false);
            *s.data.link = connected();
            poll(s, false);
            land(&mut s.data, number, generation, Some(list.clone()));
            assert_eq!(
                reading(s),
                Reading::Unread,
                "asked over the connection before"
            );

            // Asked over this connection, then overtaken by a write's
            // reread before the answer comes.
            read(s);
            let (number, generation) = asked(s);
            reread(s);
            land(&mut s.data, number, generation, Some(list.clone()));
            assert_eq!(reading(s), Reading::Unread, "overtaken by a newer read");

            // The newest read over this connection lands.
            read(s);
            let (number, generation) = asked(s);
            land(&mut s.data, number, generation, Some(list.clone()));
            assert_eq!(reading(s), Reading::Read(list), "the newest read lands");
        });
    }

    /// Each persona's one version, as its slug and what its digest repeats.
    fn listing(personas: &[(&str, &str)]) -> PersonaList {
        let rows: Vec<_> = personas
            .iter()
            .map(|(slug, digest)| {
                let (name, digest) = (format!("local:persona-{slug}"), digest.repeat(32));
                serde_json::json!({
                    "created_at_ms": 0, "updated_at_ms": 0, "description": "A trial.",
                    "digest": digest, "id": name, "name": name, "latest": true,
                    "lineage": "<lineage>", "extends": null, "forked_from": null,
                    "selectable": true, "selector": {"package": name, "version": digest},
                    "slot": format!("{name}@{digest}"),
                    "source": {"digest": digest, "kind": "local"}, "title": slug, "version": 1,
                    "used_by": {"agents": [], "slots": []},
                })
            })
            .collect();
        let reply = serde_json::json!({"result": {"personas": rows}});
        list_reply(Ok(&serde_json::to_vec(&reply).unwrap())).unwrap()
    }

    fn slot(slug: &str, digest: &str) -> SlotReference {
        SlotReference::parse(&format!("local:persona-{slug}@{}", digest.repeat(32))).unwrap()
    }

    /// Lands `list` as the answer of the read the poll sends now, then
    /// polls once more, as the window does.
    fn answered(s: &mut App, list: PersonaList) {
        poll(s, true);
        let held = Shown::peek(&s.data.persona_list);
        let (asked, generation) = (held.asked, held.generation);
        land(&mut s.data, asked, generation, Some(list));
        poll(s, true);
    }

    /// The card a persona was saved from stays while the list is read again
    /// and then shows the version the save made. A persona made in the
    /// window is picked there once it is listed.
    #[test]
    fn a_save_keeps_the_picked_persona_and_a_new_one_is_picked() {
        let mut rt = crate::screen_tests::window();
        rt.update(|s, _| {
            assert!(s.live.is_none());
            *s.data.link = connected();
            let window = s.windows.first_id();
            let pick = |s: &App| s.windows.first().panes.catalog.pick.clone();
            answered(s, listing(&[("notes", "a1"), ("triage", "c3")]));
            s.windows.first_mut().panes.catalog.pick = Some(Pick::Private(slot("notes", "a1")));

            reread(s);
            poll(s, true);
            let shown = Shown::peek(&s.data.persona_list).list();
            assert!(shown.is_some(), "the list stays until it is read again");
            answered(s, listing(&[("notes", "b2"), ("triage", "c3")]));
            assert_eq!(pick(s), Some(Pick::Private(slot("notes", "b2"))));

            pick_when_listed(s, window, slot("mine", "d4"));
            reread(s);
            answered(
                s,
                listing(&[("mine", "d4"), ("notes", "b2"), ("triage", "c3")]),
            );
            assert_eq!(pick(s), Some(Pick::Private(slot("mine", "d4"))));

            reread(s);
            answered(s, listing(&[("notes", "b2"), ("triage", "c3")]));
            assert_eq!(
                pick(s),
                Some(Pick::Private(slot("mine", "d4"))),
                "a deleted persona's pick is left; the pane says to pick one"
            );
        });
    }
}
