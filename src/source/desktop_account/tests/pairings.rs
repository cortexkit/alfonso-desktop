use std::{path::PathBuf, sync::Arc, time::Duration};

use alfonso_core::wire::{bindings::LinkAnswer, outbox};
use alfonso_fed::{FedStore, Link, LinkError, PairedComputer, PairingLoss, PublicKey};
use rune::Runtime;

use super::{Driver, Event, joined, window_of};
use crate::{
    source::desktop_account::{Connection, Out},
    state::App,
};

struct Pairing {
    store: Arc<FedStore>,
    peer: PublicKey,
    listed: PairedComputer,
    tasks: tokio::runtime::Runtime,
    window: Runtime<App>,
    _directory: Directory,
}

struct Directory(PathBuf);

impl Directory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("alfonso-pairing-{}", outbox::new_id()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Pairing {
    fn new() -> Self {
        let directory = Directory::new();
        let store = Arc::new(FedStore::open(directory.0.join("fed.db")).unwrap());
        let peer = PublicKey::from_hex(&"11".repeat(32)).unwrap();
        let listed = PairedComputer {
            fingerprint: peer.fingerprint(),
            box_id: Some("0123456789abcdef0123456789abcdef".into()),
        };
        let tasks = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let (send, incoming) = std::sync::mpsc::channel();
        let mut driver = Driver::for_test(joined());
        // Only the inbox is connected. The test supplies link replies in
        // place of an account runtime, and no call can leave the window.
        driver.connection = Some(Connection {
            runtime: tasks.handle().clone(),
            consumer: Default::default(),
            out: Out(send, Arc::new(|| {})),
            incoming,
        });
        let mut window = window_of((1200., 900.));
        window.update(|s, _| s.panes.computers.account = driver);
        let mut pairing = Self {
            _directory: directory,
            store,
            peer,
            listed,
            tasks,
            window,
        };
        pairing.states([true]);
        pairing
    }

    fn states(&mut self, listed: impl IntoIterator<Item = bool>) {
        let states = listed
            .into_iter()
            .map(|there| {
                (
                    joined(),
                    if there {
                        vec![self.listed.clone()]
                    } else {
                        Vec::new()
                    },
                )
            })
            .collect();
        self.window
            .update(|s, _| s.panes.computers.account.queue_states_for_test(states));
        self.window.frame(0.);
    }

    fn link(&self) -> Link {
        Link::offline_for_test(self.store.clone(), self.peer)
    }

    fn answer(&mut self, link: Link) {
        let id = self.listed.fingerprint.clone();
        self.window.update(|s, _| {
            let driver = &mut s.panes.computers.account;
            driver.asking.insert(id.clone());
            driver
                .queued
                .get_mut()
                .push_back(Event::Link(driver.link_generation, id, Some(link)));
        });
        self.window.frame(0.);
    }

    fn lookup(&self) -> LinkAnswer {
        self.window
            .state
            .data
            .links
            .link_for(&self.listed.fingerprint)
    }

    fn ended(&self) -> bool {
        self.window
            .state
            .panes
            .computers
            .account
            .pairings_ended
            .contains(&self.listed.fingerprint)
    }
}

#[test]
fn desktop_account_a_local_pairing_loss_and_return_in_one_drain_wants_a_new_link() {
    let mut pairing = Pairing::new();
    let old = pairing.link();
    pairing.answer(old.clone());
    let LinkAnswer::Ready(first) = pairing.lookup() else {
        panic!("the first link should be ready")
    };
    let queued = first.call(
        "projects",
        br#"{"method":"list"}"#.to_vec(),
        Duration::from_secs(5),
    );

    pairing.states([false, true]);
    assert!(!pairing.ended(), "a later inventory restored the pairing");
    assert_eq!(
        *old.pairing_ended().borrow(),
        Some(PairingLoss::LeftLocalList)
    );
    assert!(matches!(pairing.lookup(), LinkAnswer::NotYet));
    assert_eq!(
        pairing.window.state.data.links.account.wanted(),
        [pairing.listed.fingerprint.clone()]
    );

    pairing.answer(pairing.link());
    let LinkAnswer::Ready(fresh) = pairing.lookup() else {
        panic!("the fresh link should be ready")
    };
    assert!(!Arc::ptr_eq(&first, &fresh));
    assert!(pairing.tasks.block_on(queued).is_err());
    assert_eq!(
        pairing
            .tasks
            .block_on(old.call("projects", Vec::new(), Duration::from_secs(5))),
        Err(LinkError::CannotBeReached)
    );
}

#[test]
fn desktop_account_a_peer_ended_pairing_stays_ended_on_repeated_and_restored_inventories() {
    let mut pairing = Pairing::new();
    let ended = pairing.link();
    pairing.answer(ended.clone());
    ended.removed_by_computer_for_test();
    pairing.states([true]);
    assert!(pairing.ended());
    assert!(matches!(pairing.lookup(), LinkAnswer::NotYet));

    pairing.states([false, true]);
    assert!(
        pairing.ended(),
        "the inventory alone cannot restore the link"
    );
    pairing.answer(ended.clone());
    assert!(
        pairing.ended(),
        "a listed pin cannot override the peer's removal notice"
    );
    assert_eq!(
        *ended.pairing_ended().borrow(),
        Some(PairingLoss::RemovedByComputer)
    );
    assert!(matches!(pairing.lookup(), LinkAnswer::NotYet));

    pairing.answer(pairing.link());
    assert!(
        !pairing.ended(),
        "the new pairing gave a different, live link"
    );
    assert!(matches!(pairing.lookup(), LinkAnswer::Ready(_)));
}
