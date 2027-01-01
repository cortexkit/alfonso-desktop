//! Follows the account's computers and this computer's inventory while the pane is visible.

use std::sync::{
    Arc,
    atomic::{AtomicI64, Ordering},
};

use alfonso_core::{
    model::Source,
    wire::{
        SnapshotEvent,
        computers::{self, Computers, REREAD},
    },
};
use rune::Tx;

use super::{Data, Live};
use crate::shared_clock::Now;
use crate::state::Which;
use crate::{state::App, views::Component};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Demand {
    None,
    /// Only this computer's inventory, with the names of its paired devices.
    Names,
    /// The inventory and the account's list of computers.
    All,
}

impl Demand {
    /// Whether any open window wants the computers read, or the app holds a
    /// paired computer's approval card: such a card is shown with that
    /// computer's name as the Computers list gives it.
    pub(crate) fn in_sight(s: &App) -> Self {
        if s.windows
            .ids()
            .into_iter()
            .any(|window| Self::visible(s, window) == Self::All)
            || (s.model.source == Source::Live
                && (s.data.approvals.holds_elsewhere()
                    || super::computer_add::news::wants_account(s)))
        {
            Self::All
        } else if super::desktop_account::companion::wants_devices(s)
            || super::permission_reads::wants_computer_names(s)
            || crate::panes::settings::computer_permissions::wants_local_network(s)
            || s.panes.computers.account.needs_name()
            // A move waits for a computer that isn't connected, and its page
            // says so before the press.
            || (s.model.source == Source::Live && crate::dialog::details::wants_connections(s))
            || (s.model.source == Source::Live && super::moved_away::wants_computers(s))
            || (s.model.source == Source::Live && crate::panes::sign_ins::wants_computers(s))
            // This computer's own approval key is read by the id its
            // inventory gives. A shared limit is signed with that key, and a
            // card of this computer can only be answered once Alfonso has
            // proved that it was filed here.
            // The vault has to hear of that key as well, whatever page is
            // open, so the regular app asks once at each start.
            || (s.model.source == Source::Live
                && (s.data.approval_keys.reviews_shared()
                    || !s.data.approvals.cards.is_empty()
                    || s.run().desktop(|| s.data.approval_keys.unnamed_here()) == Some(true)))
        {
            Self::Names
        } else {
            Self::None
        }
    }

    pub(crate) fn visible(s: &App, which: impl Which) -> Self {
        if s.model.source == Source::Live
            && (s.shown_panes(which).iter().any(|(_, component)| {
                matches!(component, Component::Computers | Component::Backup)
            }) || crate::panes::sign_ins::wants_home_name(s, which))
        {
            Self::All
        } else {
            Self::None
        }
    }

    fn needs_watch(self, held: &Computers) -> bool {
        self != Self::None && held.note_wanted()
    }

    fn begin_read(self, held: &mut Computers) -> bool {
        if self != Self::All || !held.due() {
            return false;
        }
        held.begin_read();
        true
    }
}

#[derive(Default)]
pub(super) struct Driver {
    candidates: Option<Arc<AtomicI64>>,
    inventory: Option<Arc<AtomicI64>>,
    renew_at: Option<f64>,
}

impl Data {
    pub(crate) fn apply_computer_candidates(
        &mut self,
        event: SnapshotEvent<computers::Candidates>,
    ) {
        crate::shown::Shown::apply(&mut self.computers, |held| held.apply_candidates(event));
    }

    pub(crate) fn apply_computer_devices(&mut self, event: computers::DeviceEvent) {
        if matches!(event, computers::DeviceEvent::Ended(Some(_)))
            && self.computers.inventory.is_none()
            && !*self.computer_inventory_failed
        {
            *self.computer_inventory_failed = true;
        }
        let mut changed = false;
        crate::shown::Shown::apply(&mut self.computers, |held| {
            let mut fresh = false;
            if matches!(event, computers::DeviceEvent::Snapshot(_))
                && held.introduction_epoch.is_some()
            {
                for follow in held
                    .introduced_after_pairing
                    .values_mut()
                    .filter(|follow| !follow.inventory_fresh)
                {
                    follow.inventory_fresh = true;
                    fresh = true;
                }
            }
            changed = held.apply_devices(event);
            changed || fresh
        });
        if changed {
            self.computer_ids_changed();
        }
    }
}

impl Live {
    pub(crate) fn read_computers(
        &mut self,
        data: &mut Data,
        demand: Demand,
        now: Now,
        tx: &mut Tx,
    ) {
        let driver = &mut self.computer_reads;
        if demand == Demand::None {
            if driver.renew_at.take().is_some() {
                // Each watch closes at its next demand check. It will not
                // reconnect while there is no visible Computers pane.
                for wanted in driver.candidates.iter().chain(&driver.inventory) {
                    wanted.store(0, Ordering::Relaxed);
                }
            }
            return;
        }
        let Some(consumer) = self.consumer.get().cloned() else {
            return;
        };
        if demand == Demand::All {
            read_after_pairing(&self.runtime, &self.out, data, &consumer);
        }
        // The candidates watch's state (its receiver, when it was last
        // wanted, its start), like read deadlines, only drives the next
        // requests. The panes read the inventory and list, not these flags.
        if demand == Demand::All {
            let watch = &mut crate::shown::Shown::quiet(&mut data.computers).candidates_watch;
            if let Some(mut incoming) = watch.receiver() {
                let out = self.out.clone();
                self.runtime.spawn(async move {
                    while let Some(event) = incoming.recv().await {
                        if !out.change(move |data| data.apply_computer_candidates(event)) {
                            break;
                        }
                    }
                });
            }
            watch.want();
            if let Some(wanted) = watch.start() {
                driver.candidates = Some(wanted.clone());
                self.runtime.spawn(computers::watch_candidates(
                    consumer.clone(),
                    wanted,
                    watch.sender(),
                ));
            }
        } else if let Some(wanted) = &driver.candidates {
            // A sender label, or whether macOS lets this computer use the
            // local network, doesn't need the list of computers to pair with.
            wanted.store(0, Ordering::Relaxed);
        }

        let now = now.seconds();
        let due = driver.renew_at.is_none_or(|at| at <= now);
        if due {
            driver.renew_at = Some(now + REREAD.as_secs_f64());
            // Renew quiet watches and check whether the account list needs an
            // explicit read, without asking for a frame.
            tx.wake_after(REREAD);
        }
        if demand.needs_watch(&data.computers) && due {
            // The inventory watch sends an Ended event on refusal. Reopen
            // at the pane's poll interval, not in a loop on the refusal.
            let wanted = crate::shown::Shown::quiet(&mut data.computers).start_watching();
            driver.inventory = Some(wanted.clone());
            let (events, mut incoming) = tokio::sync::mpsc::unbounded_channel();
            self.runtime
                .spawn(computers::watch_devices(consumer.clone(), wanted, events));
            let out = self.out.clone();
            self.runtime.spawn(async move {
                while let Some((event, change)) = incoming.recv().await {
                    if !out.change(move |data| {
                        if change {
                            data.companion_watch_change += 1;
                        }
                        data.apply_computer_devices(event);
                    }) {
                        break;
                    }
                }
            });
        }
        if demand == Demand::All
            && data.computers.due()
            && demand.begin_read(crate::shown::Shown::quiet(&mut data.computers))
        {
            let arrivals = data.computers.candidates_watch.sender();
            self.runtime.spawn(async move {
                let _ = arrivals.send(SnapshotEvent::Read(computers::fetch(&consumer).await));
            });
        }
    }
}

/// A devices watch can have delivered its last change before the pairing watch
/// says `paired`. Read once so that the strip can settle in that order too.
fn read_after_pairing(
    runtime: &tokio::runtime::Runtime,
    out: &super::Out,
    data: &mut Data,
    consumer: &Arc<subc_client_rs::SubcConsumer>,
) {
    let epoch = consumer.current_epoch();
    if data.computers.introduction_epoch != Some(epoch) {
        return;
    }
    let scheduled: Vec<_> = crate::shown::Shown::quiet(&mut data.computers)
        .introduced_after_pairing
        .iter_mut()
        .filter(|(_, follow)| {
            !follow.inventory_requested && !follow.inventory_fresh && !follow.promised.is_empty()
        })
        .map(|(peer, follow)| {
            follow.inventory_requested = true;
            (peer.clone(), follow.generation)
        })
        .collect();
    if scheduled.is_empty() {
        return;
    }
    let before = data.computers.inventory.clone();
    let out = out.clone();
    let consumer = consumer.clone();
    runtime.spawn(async move {
        let Some(inventory) = computers::introductions::read(&consumer, epoch).await else {
            return;
        };
        out.change(move |data| {
            crate::shown::Shown::apply(&mut data.computers, |held| {
                if held.introduction_epoch != Some(epoch) || held.inventory != before {
                    return false;
                }
                let mut fresh = false;
                for (peer, generation) in scheduled {
                    if let Some(follow) = held.introduced_after_pairing.get_mut(&peer)
                        && follow.generation == generation
                        && !follow.inventory_fresh
                    {
                        follow.inventory_fresh = true;
                        fresh = true;
                    }
                }
                if fresh {
                    held.apply_devices(computers::DeviceEvent::Snapshot(inventory));
                }
                fresh
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mail_permissions_name_the_sender_without_first_visiting_projects_or_computers() {
        use crate::shown::Shown;
        use alfonso_core::wire::{Op, permissions};

        let recording: serde_json::Value = serde_json::from_str(include_str!(
            "../../fixtures/permissions-email-scope-v1/served-list-new-reader.json"
        ))
        .unwrap();
        let local = "0123456789abcdef0123456789abcdef";
        let peer = "01234567ffffffffffffffffffffffff";
        let mut rt = crate::screen_tests::window();
        rt.update(|s, tx| {
            crate::pane_outside(s, Component::Permissions);
            s.model.source = Source::Live;
            let reply = serde_json::to_vec(&serde_json::json!({"result": {
                "generation": 1, "thisComputer": local, "projects": [], "workspaces": []
            }})).unwrap();
            Shown::quiet(&mut s.data.project_computers).calls = Some(Arc::new(move |call| {
                assert_eq!(call.op(), Op::ProjectComputers);
                Ok(reply.clone())
            }));
            let poll = |s: &mut App, tx: &mut Tx| {
                crate::panes::projects::poll(s, tx);
                let demand = Demand::in_sight(s);
                assert!(!demand.begin_read(&mut s.data.computers), "no pairing search");
                if demand.needs_watch(&s.data.computers) {
                    s.data.computers.start_watching();
                    return true;
                }
                false
            };
            assert!(!poll(s, tx));
            s.data.apply_permission_inventory(permissions::inventory(&recording["reply"]));
            assert_eq!(s.data.permissions.inventory.as_ref().unwrap().grants.len(), 5);
            let names = poll(s, tx);
            assert!(!poll(s, tx), "no duplicate read while waiting");
            assert_eq!(s.data.project_computers.this_computer(), Some(local));
            assert!(names, "device labels are needed too");
            s.data.links.stand_in(&[("paired", peer)], []);
            let (inventory, issues) = computers::inventory(br#"{
                "self":{"account_name":"Desk"},
                "devices":[{"fingerprint":"paired", "name":"Desk", "device_class":"computer", "tunnel":"established"}]
            }"#).unwrap();
            assert!(issues.is_empty());
            s.data.computers.inventory = Some(inventory);
            let labels = crate::panes::projects::computer_labels(s);
            assert_eq!(labels.machine(local), Some("Desk · This computer"));
            assert_eq!(labels.machine(peer), Some("Desk · paired"));
            assert_eq!(labels.machine("paired"), None);
            let overview = serde_json::json!({"result": {
                "digest":"mail-names", "connections":[
                    {"connection_id":"connection-1", "name":"Google Mail"},
                    {"connection_id":"connection-2", "name":"Support"}
                ], "bots":[], "search":[]
            }});
            Shown::quiet(&mut s.data.connections).calls = Some(Arc::new(move |request| {
                let body: serde_json::Value = serde_json::from_slice(&request.2).unwrap();
                assert_eq!(body["method"], "connections.overview");
                Some(Ok(serde_json::to_vec(&overview).unwrap()))
            }));
            for _ in 0..3 {
                crate::source::connections::poll(s);
            }
            assert_eq!(crate::source::connections::waits_for_test(s).len(), 1);
            let held = &s.data.connections;
            assert_eq!(held.overview.as_ref().unwrap().connections.len(), 2);
            s.data.apply_computer_devices(computers::DeviceEvent::Ended(None));
            crate::pane_outside(s, Component::Quotas);
            assert!(!poll(s, tx), "an unseen permission doesn't need device names");
            assert!(s.data.project_computers.current_directory().is_none());
        });
    }

    /// Settings' row about the local network needs what the inventory says of
    /// this computer, and not the account's list.
    #[test]
    fn the_permissions_page_wants_only_the_inventory_and_only_for_its_row() {
        use crate::source::permission_setup::tests::{go_to, on_page, window};
        use alfonso_core::panes::settings::Page;

        let mut rt = window((1280., 800.));
        on_page(&mut rt);
        rt.update(|s, _| {
            let demand = Demand::in_sight(s);
            assert!(demand == Demand::Names);
            assert!(demand.needs_watch(&s.data.computers));
            assert!(!demand.begin_read(&mut s.data.computers));
        });
        go_to(&mut rt, Page::Setup);
        rt.update(|s, _| assert!(Demand::in_sight(s) == Demand::None, "off the page"));
    }

    /// The vault hears this computer's approval key only once Alfonso knows
    /// which computer it is on, and no page may have to be opened for that.
    #[test]
    fn the_regular_app_asks_which_computer_this_is_on_any_page() {
        use crate::instance::Run;

        let mut rt = crate::screen_tests::window();
        rt.update(|s, _| {
            crate::pane_alone(s, Component::Quotas);
            s.model.source = Source::Live;
            s.data.approvals.cards.clear();
            assert!(Demand::in_sight(s) == Demand::None, "a test's window");
            s.set_run(Run::classify(false, false, false, false, false));
            assert!(Demand::in_sight(s) == Demand::Names);
            s.data.approval_keys.name_here_for_test("this-computer");
            assert!(Demand::in_sight(s) == Demand::None, "named once");
            s.data.approval_keys.connection_changed();
            assert!(
                Demand::in_sight(s) == Demand::Names,
                "a new connection is told anew"
            );
        });
    }

    #[test]
    fn the_computer_list_is_asked_once_until_due_and_never_while_hidden() {
        let mut rt = crate::screen_tests::window();
        rt.update(|s, _| {
            crate::pane_alone(s, Component::Computers);
            let demand = Demand::visible(s, crate::state::FIRST);
            assert!(
                !demand.begin_read(&mut s.data.computers),
                "a sample does not read"
            );
            s.model.source = Source::Live;
            let demand = Demand::visible(s, crate::state::FIRST);
            let held = &mut s.data.computers;
            assert!(demand.begin_read(held));
            assert!(!demand.begin_read(held), "only one read in flight");
            held.apply_read(Err("No answer".into()));
            assert!(!demand.begin_read(held), "the interval has not elapsed");
            held.ask_now();
            crate::pane_alone(s, Component::Quotas);
            let demand = Demand::visible(s, crate::state::FIRST);
            assert!(
                !demand.begin_read(&mut s.data.computers),
                "a due list is never asked off screen"
            );
            crate::pane_alone(s, Component::Computers);
            let demand = Demand::visible(s, crate::state::FIRST);
            assert!(demand.begin_read(&mut s.data.computers));
        });
    }
}
