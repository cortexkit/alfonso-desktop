//! The model the frame draws, built by the shared data layer, and built
//! again only when something it is made from changed.
//!
//! The window's poll asks for a new model whenever anything at all arrived.
//! Most arrivals are words of a reply being written, which the model doesn't
//! hold, so it is asked first whether what the model is made from is still
//! what it was.

use alfonso_core::live::{self, Sources};
use alfonso_core::model::{Model, Source};

use super::Data;
use crate::shown::{Shown, ShownBy};

/// What the last build left for the next.
#[derive(Default)]
pub(crate) struct Built {
    kept: live::Kept,
    from: Option<MadeFrom>,
    /// Every cell the last build read, by Rune's own record of it.
    #[cfg(test)]
    reads: rune::Reads,
}

/// Which state of everything the model reads it was made from. Every cell
/// [`model`] reads is here, and so is what gives the creatures drawn from the
/// model: one left out would leave old rows on screen.
#[derive(PartialEq)]
struct MadeFrom {
    now: i64,
    cells: [(u64, u64); 16],
    links: u64,
}

impl MadeFrom {
    fn of(data: &Data, now: i64) -> Self {
        Self {
            now,
            cells: [
                Shown::stamp(&data.fleet),
                ShownBy::stamp(&data.residences),
                ShownBy::stamp(&data.places),
                Shown::stamp(&data.this_computer),
                Shown::stamp(&data.steps),
                Shown::stamp(&data.stored_steps),
                Shown::stamp(&data.remote_steps),
                ShownBy::stamp(&data.boards),
                Shown::stamp(&data.asks),
                Shown::stamp(&data.approvals),
                Shown::stamp(&data.module_names),
                ShownBy::stamp(&data.details),
                // The names in places and on approval cards.
                data.computer_names_stamp(),
                // Which computer an Alfonso is read from, and its home there.
                ShownBy::stamp(&data.bindings),
                ShownBy::stamp(&data.sessions),
                Shown::stamp(&data.genomes),
            ],
            links: data.links.revision(),
        }
    }
}

impl Built {
    /// The model at `now`, or none when it would be `held`, the one built
    /// last. The design sample the app starts with is always replaced.
    pub(crate) fn again(&mut self, data: &Data, now: i64, held: &Model) -> Option<Model> {
        let from = MadeFrom::of(data, now);
        if self.from.as_ref() == Some(&from) && held.source == Source::Live && held.now == now {
            #[cfg(test)]
            assert!(
                !self.reads.changed(),
                "the model reads a cell that `MadeFrom` leaves out"
            );
            return None;
        }
        self.from = Some(from);
        #[cfg(test)]
        {
            let (model, reads) = rune::tracked_reads(|| built(&mut self.kept, data, now));
            self.reads = reads;
            Some(model)
        }
        #[cfg(not(test))]
        Some(built(&mut self.kept, data, now))
    }
}

/// The model the frame draws, built whole: for a scene, which fills the data
/// itself.
pub(crate) fn model(data: &Data, now: i64) -> Model {
    built(&mut live::Kept::default(), data, now)
}

/// This computer's machine id, from a place it holds itself. The directory of
/// computers names it, too, but changes far more often than the model.
fn this_machine(data: &Data) -> Option<&str> {
    alfonso_core::panes::details_dialog::computer::this_member(data.places.by_agent.values())
}

fn built(kept: &mut live::Kept, data: &Data, now: i64) -> Model {
    // The same name the rest of a paired computer's approval cards show it
    // by, for the fleet cards that say which computer's list holds them.
    let approvals = &data.approvals;
    let paired_names = approvals
        .cards
        .values()
        .filter(|card| card.fleet.is_some())
        .filter_map(|card| approvals.computer_of(&card.id))
        .map(|computer| (computer.to_owned(), data.approval_computer_name(computer)))
        .collect();
    live::build_again(
        kept,
        &Sources {
            fleet: &data.fleet,
            residences: &data.residences,
            places: &data.places,
            steps: &data.steps,
            stored_steps: &data.stored_steps,
            boards: &data.boards,
            asks: &data.asks,
            approvals: &data.approvals,
            module_names: &data.module_names,
            details: &data.details,
            this_computer: data.this_label(),
            paired_names: &paired_names,
            machines: &data.machines_with(this_machine(data)),
            holder: &|place| data.links.holder(Some(place)),
            read_elsewhere: &data.read_elsewhere(),
        },
        now,
    )
}

#[cfg(all(test, tests_in = "source"))]
mod tests {
    use alfonso_core::wire::Link;
    use serde_json::json;

    use super::*;

    const NOW: i64 = 1_760_000_000_000;

    fn data() -> Data {
        let mut data = Data::new(Link::Connecting);
        for agent in ["planner", "scout"] {
            let row = json!({
                "agentId": agent, "activity": "busy",
                "residence": {"harness": "broca", "session": format!("ses_{agent}"), "state": "active"},
            });
            data.residences
                .rows
                .insert(agent.into(), serde_json::from_value(row).unwrap());
        }
        data
    }

    fn step(number: u64, agent: &str) -> alfonso_core::wire::steps::Event {
        let reply = json!({"through": format!("c{number}"), "rows": [{
            "cursor": format!("c{number}"), "harness": "broca", "source": "runner",
            "step_ref": format!("attempt-{number}"), "session": format!("ses_{agent}"),
            "occurred_at_ms": NOW as u64 + number, "prompt": 100, "cache_read": 90,
            "verdict": "stable", "prompt_dropped": false
        }]});
        alfonso_core::wire::steps::Event::Reply(serde_json::from_value(reply).unwrap())
    }

    /// A reply being written is no part of the model: its words build
    /// nothing, whichever chat they are in.
    #[test]
    fn words_of_a_reply_build_no_model() {
        let mut data = data();
        let mut built = Built::default();
        let held = built.again(&data, NOW, &Model::sample(NOW)).unwrap();
        assert!(built.again(&data, NOW, &held).is_none(), "nothing changed");
        let key = ("broca".to_owned(), "ses_planner".to_owned());
        let before = crate::shown::write_stamp();
        data.hold_chat_page(&key, &json!({"messages": []}));
        data.chat_writes(
            &key,
            &json!({"messageId": "m1", "role": "assistant", "parts": [{"type": "text", "text": "Yes"}]}),
        );
        assert_ne!(crate::shown::write_stamp(), before, "the chat changed");
        assert!(built.again(&data, NOW, &held).is_none());
        assert!(
            built.again(&data, NOW + 60_000, &held).is_some(),
            "the minute moves the ages"
        );
    }

    /// An archived Fonso's computer is named by the model, so a rename there
    /// makes the model again, with nothing else read. A read of the list that
    /// changes no name doesn't.
    #[test]
    fn a_rename_names_an_archived_fonsos_computer_anew() {
        use alfonso_core::model::Place;
        use alfonso_core::wire::computers::{Device, DeviceEvent, Inventory};

        const STUDIO: &str = "9f72ea0cf49536e3c66c787f705186df";
        let mut data = data();
        let planner = serde_json::from_value(json!({
            "agentId": "planner", "displayName": "Planner", "tag": "", "labels": [], "role": "head",
        }))
        .unwrap();
        data.fleet.agents.insert("planner".into(), planner);
        let place = Place {
            agent_id: "planner".into(),
            status: "archived".into(),
            holder_name: None,
            holder_box: None,
            archive_id: Some("file".into()),
            archived_on: Some(STUDIO.into()),
            archived_on_name: Some("The name it had then".into()),
            stale: false,
            moving: None,
        };
        crate::shown::ShownBy::quiet(&mut data.places)
            .by_agent
            .insert("planner".into(), place);
        let list = |data: &mut Data, name: &str, tunnel: &str| {
            data.apply_computer_devices(DeviceEvent::Snapshot(Inventory {
                fingerprint: Some("a94e3b17c0d258f671ab9e04d3c5620f".into()),
                name: Some("Desk".into()),
                devices: vec![Device {
                    fingerprint: STUDIO.into(),
                    name: Some(name.into()),
                    class: "computer".into(),
                    trust: Some("verified".into()),
                    tunnel: tunnel.into(),
                    ..Device::default()
                }],
                ..Inventory::default()
            }));
            data.follow_computer_names()
        };
        let named = |model: &Model| {
            let place = model.agent("planner").unwrap().place.clone();
            place.unwrap().archived_on_name.unwrap()
        };
        let mut built = Built::default();
        assert!(list(&mut data, "Studio", "dormant"));
        let first = built.again(&data, NOW, &Model::sample(NOW)).unwrap();
        assert_eq!(named(&first), "Studio");
        assert!(!list(&mut data, "Studio", "established"), "no name changed");
        assert!(built.again(&data, NOW, &first).is_none());
        assert!(list(&mut data, "desk", "established"));
        let second = built.again(&data, NOW, &first).unwrap();
        assert_eq!(named(&second), "desk \u{b7} 9f72ea0c");
    }

    #[test]
    fn one_fonsos_step_makes_only_its_own_turns_again() {
        let mut data = data();
        data.receive_step(step(1, "planner"));
        data.receive_step(step(2, "scout"));
        data.publish_steps();
        let mut built = Built::default();
        let first = built.again(&data, NOW, &Model::sample(NOW)).unwrap();
        data.receive_step(step(3, "scout"));
        data.publish_steps();
        let second = built.again(&data, NOW, &first).unwrap();
        assert!(second.cache["planner"].same(&first.cache["planner"]));
        assert_eq!(second.turns("scout").len(), 2);
        let changed = second.changes_from(&first);
        assert_eq!(changed, (["scout".to_owned()].into(), false));
        assert!(model(&data, NOW).same_contents(&second), "as built whole");
    }
}
