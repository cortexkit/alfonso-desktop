//! Which Fonsos live on another computer whose chat this app can't reach.
//! The chat then shows a notice in place of its message box, the panes about
//! its session say where it is, and nothing is sent for it from here
//! (`alfonso_core::panes::moved_away` has the words).
//!
//! The poll works this out and keeps it in a cell of its own, by Fonso: what
//! it depends on (places, links, the list of paired devices, the chat itself)
//! changes far more often than the answer, and only a pane of a Fonso whose
//! answer changed is built again.

use std::collections::{BTreeSet, HashMap};
use std::time::Duration;

use alfonso_core::clock::Zone;
use alfonso_core::panes::computers;
use alfonso_core::panes::moved_away::Why;
use alfonso_core::wire::bindings::LinkAnswer;
use alfonso_core::wire::places::remote_box;
use alfonso_core::wire::reconnect::outage::KEPT_FOR;
use rune::Tx;

pub(crate) use alfonso_core::panes::moved_away::MovedAway;

use super::{Data, reach::Away};
use crate::shown::{Change, Shown, ShownBy};
use crate::state::App;

impl Data {
    pub(crate) fn archived_place(&self, agent: &str) -> Option<&alfonso_core::model::Place> {
        self.place_of(agent).filter(|place| place.is_archived())
    }

    /// A receiver can already see a Fonso whose old computer still holds the
    /// chat. That is not a request to connect back to the old computer.
    pub(crate) fn arriving(&self, agent: &str) -> Option<&alfonso_core::model::Moving> {
        self.place_of(agent)?
            .moving
            .as_ref()
            .filter(|moving| moving.side == "receiver")
    }

    pub(crate) fn arrival_note(&self, agent: &str) -> Option<String> {
        let moving = self.arriving(agent)?;
        let name = self.machines().label(
            moving.peer.as_deref().unwrap_or_default(),
            moving.peer_name.as_deref(),
        );
        let from = name.as_deref().unwrap_or("another computer");
        Some(format!(
            "Moving from {from}. You can send when the move finishes."
        ))
    }

    /// Where the Fonso went, while its chat can't be reached there.
    pub(crate) fn moved_away(&self, agent: &str) -> Option<&MovedAway> {
        ShownBy::of(&self.moved_away, agent).get(agent)
    }

    /// Whether nothing the person does here can reach the Fonso now: its
    /// computer's link is waited for, or there is none.
    pub(crate) fn out_of_hand(&self, agent: &str) -> bool {
        self.waiting_to_write(agent) || self.moved_away(agent).is_some()
    }

    /// Whether the Fonso's chat is being read now, wherever that is.
    fn chat_is_reached(&self, agent: &str) -> bool {
        let Some(chat) = self.chat_of(agent) else {
            return false;
        };
        let fails = |chat| {
            let list = self.held_chat_list(chat);
            list.is_none_or(|list| list.refused().or(list.trouble()).is_some())
        };
        !fails(&chat) && !self.chat_stands_still(&chat)
    }

    /// Why the Fonso's chat can't be reached on the computer that holds it;
    /// none while it can, or while the app doesn't know yet. `on_screen` says
    /// that a window shows the Fonso, so its chat is asked for. An answer that
    /// is `Off` still has to last for a moment ([`KEPT_FOR`]).
    fn why_not_reached(&self, agent: &str, on_screen: bool) -> Option<Why> {
        let place = ShownBy::peek(&self.places).by_agent.get(agent)?;
        if place.status != "held_elsewhere" || self.arriving(agent).is_some() {
            return None;
        }
        let opening = self.links.opening();
        if !opening && self.ended_for(place).is_some() {
            return Some(Why::PairingEnded);
        }
        if place.stale {
            return None;
        }
        if remote_box(place).is_none() {
            return Some(Why::Unconfirmed);
        }
        if opening {
            return None;
        }
        let off = || Why::Off { heard: None };
        match self.away(agent) {
            Some(Away::Waiting) => Some(off()),
            // The account gives a link also to a computer that is off, so the
            // chat that isn't read has to agree with what Connected Devices
            // last heard of the computer.
            Some(Away::Paired) => {
                let computer = self.read_from(agent)?;
                let is_off = self.heard_off(computer, 0, Zone::default()).is_some();
                (on_screen && is_off && !self.chat_is_reached(agent)).then(off)
            }
            None => {
                let holder = self.links.holder(Some(place));
                let will_link = holder.is_some_and(|holder| {
                    !matches!(self.links.link_for(&holder), LinkAnswer::NoLink)
                });
                (!will_link).then_some(Why::NotLinked)
            }
        }
    }

    fn ended_for(&self, place: &alfonso_core::model::Place) -> Option<&str> {
        let machine = remote_box(place)?;
        self.links.ended_on(machine, self.machines().id_of(machine))
    }

    /// While Connected Devices says that `computer` isn't connected: when it
    /// was last heard from, where that is known.
    fn heard_off(&self, computer: &str, now: i64, zone: Zone) -> Option<Option<String>> {
        let inventory = Shown::peek(&self.computers).inventory.as_ref();
        let device = computers::details(inventory, computer);
        computers::not_connected(device, now, zone).map(|(_, heard)| heard)
    }

    /// The Fonso's chat here, which stays on screen when no list names its
    /// session any more.
    pub(super) fn chat_left_here(&self, agent: &str) -> Option<super::Key> {
        self.moved_away(agent)?;
        self.chats_here.get(agent).cloned()
    }
}

/// The computer the pictures and the tests put a Fonso on: its machine id, the
/// id of its pairing key and its name.
pub(crate) const BIRCH: [&str; 3] = [
    "b1c40000000000000000000000000001",
    "4d6f7665640000000000000000000002",
    "Birch",
];

impl Data {
    /// For a picture and a test: Connected Devices knows this computer as
    /// Willow and Birch as paired with it, by both of their ids.
    pub(crate) fn scene_birch(&mut self, name: Option<&str>) {
        use alfonso_core::wire::computer_ids::{Ids, Row};
        let row = |machine: &str, fingerprint: &str, name: Option<&str>| Row {
            machine: machine.into(),
            fingerprint: fingerprint.into(),
            name: name.map(str::to_owned),
        };
        let ids = Ids {
            here: Some(row(
                "a1110000000000000000000000000001",
                "57696c6c6f7700000000000000000002",
                Some("Willow"),
            )),
            paired: vec![row(BIRCH[0], BIRCH[1], name)],
        };
        self.apply_computer_ids(Ok((ids, Vec::new())));
    }

    /// What a Fonso's place says once it lives on Birch, where Agents and
    /// Projects has no name for it.
    pub(crate) fn scene_on_birch(&mut self, agent: &str) -> alfonso_core::model::Place {
        let place = alfonso_core::model::Place {
            agent_id: agent.to_owned(),
            status: "held_elsewhere".into(),
            holder_name: None,
            holder_box: Some(BIRCH[0].into()),
            archive_id: None,
            archived_on: None,
            archived_on_name: None,
            stale: false,
            moving: None,
        };
        self.places.by_agent.insert(agent.to_owned(), place.clone());
        place
    }

    /// For a picture: the app is connected to Birch, which is off and was last
    /// heard from at `heard`.
    pub(crate) fn scene_birch_off(&mut self, agent: &str, heard: i64) {
        use alfonso_core::wire::computers::{Device, DeviceEvent, Inventory};
        self.links.scene(&[(BIRCH[1], BIRCH[0], false)]);
        self.decide(agent);
        self.apply_computer_devices(DeviceEvent::Snapshot(Inventory {
            name: Some("Willow".into()),
            devices: vec![Device {
                fingerprint: BIRCH[1].into(),
                name: Some(BIRCH[2].into()),
                class: "computer".into(),
                trust: Some("verified".into()),
                tunnel: "closed:not_running".into(),
                last_seen: Some(heard),
                ..Device::default()
            }],
            ..Inventory::default()
        }));
    }
}

/// The Fonsos a window shows.
fn on_screen(s: &App) -> BTreeSet<String> {
    s.windows
        .ids()
        .into_iter()
        .flat_map(|window| {
            let chats = s.shown_chat_panes(window).into_iter();
            let focus = s.windows.get(window).focus.to_string();
            chats
                .map(|(_, agent, _)| agent.to_owned())
                .chain((!focus.is_empty()).then_some(focus))
        })
        .collect()
}

/// Whether a window shows a Fonso whose computer's name and connection are
/// said there, so that Connected Devices has to be followed.
pub(crate) fn wants_computers(s: &App) -> bool {
    on_screen(s).iter().any(|agent| {
        let data = &s.data;
        ShownBy::peek(&data.moved_away).contains_key(agent)
            || match data.away(agent) {
                Some(Away::Waiting) => true,
                Some(Away::Paired) => !data.chat_is_reached(agent),
                None => false,
            }
    })
}

/// Works out the answer for every Fonso held elsewhere. Returns whether any
/// changed.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let shown = on_screen(s);
    for agent in &shown {
        if s.data.away(agent).is_none()
            && let Some(chat) = s.data.residence_chat(agent)
            && s.data.chats_here.get(agent) != Some(&chat)
        {
            s.data.chats_here.insert(agent.clone(), chat);
        }
    }
    let now = crate::gate::now(s);
    let (sample, clock, zone) = (s.sample(), s.fleet_model().now, s.zone());
    let mut waits = std::mem::take(&mut s.data.moved_away_waits);
    let mut next: Option<Duration> = None;
    let mut found = HashMap::new();
    for agent in ShownBy::peek(&s.data.places).by_agent.keys() {
        let Some(mut why) = s.data.why_not_reached(agent, shown.contains(agent)) else {
            waits.remove(agent);
            continue;
        };
        let place = &ShownBy::peek(&s.data.places).by_agent[agent];
        let Some(machine) = remote_box(place) else {
            waits.remove(agent);
            found.insert(
                agent.clone(),
                MovedAway {
                    computer: None,
                    row: None,
                    why,
                },
            );
            continue;
        };
        let machines = s.data.machines();
        let row = s
            .data
            .ended_for(place)
            .or_else(|| machines.id_of(machine))
            .map(str::to_owned);
        if let Why::Off { heard } = &mut why {
            // A link that comes and goes in a moment changes nothing in sight.
            let since = *waits.entry(agent.clone()).or_insert(now);
            let left = (since + KEPT_FOR).saturating_duration_since(now);
            if !left.is_zero() && !sample {
                next = Some(next.map_or(left, |next| next.min(left)));
                continue;
            }
            let said = row.as_deref();
            *heard = said.and_then(|row| s.data.heard_off(row, clock, zone)?);
        } else {
            waits.remove(agent);
        }
        let computer = machines.label(machine, place.holder_name.as_deref());
        found.insert(agent.clone(), MovedAway { computer, row, why });
    }
    s.data.moved_away_waits = waits;
    if let Some(next) = next {
        tx.wake_after(next);
    }
    let held = ShownBy::peek(&s.data.moved_away);
    let changed: Vec<String> = held
        .keys()
        .chain(found.keys().filter(|agent| !held.contains_key(*agent)))
        .filter(|agent| held.get(*agent) != found.get(*agent))
        .cloned()
        .collect();
    let left: Vec<String> = changed
        .iter()
        .filter(|agent| !held.contains_key(*agent))
        .cloned()
        .collect();
    if changed.is_empty() {
        return false;
    }
    ShownBy::apply(&mut s.data.moved_away, |held| {
        *held = found;
        Change::Keys(changed)
    });
    for agent in left {
        crate::voice::box_gone(s, &agent);
    }
    true
}
