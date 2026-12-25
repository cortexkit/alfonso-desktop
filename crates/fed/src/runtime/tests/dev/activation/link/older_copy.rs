//! A person can bring an older copy of the app's database back, for example
//! from a backup. The app then counts its changes on from a number it had
//! used already, and the paired computer still remembers that change.

use std::{collections::HashMap, convert::Infallible};

use fed_core::frame::EffectRef;

use super::*;

const UPLOADS: &str = "occipital";

/// What a real computer keeps of the changes it ran, over all sessions: a
/// change it has seen isn't run again, and its first answer is given again.
#[derive(Default)]
struct Ledger {
    answers: HashMap<(String, u64), Vec<u8>>,
    ran: Vec<(EffectRef, Vec<u8>)>,
}

impl Ledger {
    async fn serve(&mut self, far: &mut Session) -> Infallible {
        loop {
            match far.next().await {
                Inbound::Call(call) => {
                    let id = (call.effect.incarnation.clone(), call.effect.seq);
                    let answer = self.answers.entry(id).or_insert_with(|| {
                        self.ran.push((call.effect.clone(), call.body.clone()));
                        format!("answer {}", self.ran.len()).into_bytes()
                    });
                    far.respond(&call, answer).await;
                }
                Inbound::Asked(effect) => {
                    let id = (effect.incarnation.clone(), effect.seq);
                    let answer = self.answers.get(&id).map(Vec::as_slice);
                    far.outcome(&effect, answer).await;
                }
                Inbound::Catalog { .. } | Inbound::Other(_) => {}
                other => panic!("unexpected: {other:?}"),
            }
        }
    }
}

fn change_body(what: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({"method": "session.stop", "params": what})).unwrap()
}

async fn change(link: &Link, far: &mut Session, ledger: &mut Ledger, what: &str) -> Vec<u8> {
    let sent = link.change(
        UPLOADS,
        ChangeOrder::InTurn,
        change_body(what),
        None,
        LONG,
        std::future::pending(),
    );
    tokio::select! {
        answer = within(sent) => answer.unwrap(),
        never = ledger.serve(far) => match never {},
    }
}

async fn session(world: &mut World, generation: u64) -> (Link, Session) {
    let link = world.link().await;
    let far = world.peer.session().await;
    let offered = json!({"modules": [{
        "module_id": UPLOADS,
        "module_version": "1",
        "management": {"operations": [{"name": "session.stop", "kind": "mutate"}]},
    }]});
    far.send_catalog_body(generation, &offered).await;
    (link, far)
}

#[tokio::test]
async fn a_change_after_an_older_copy_came_back_is_new_to_the_computer() {
    let mut world = World::with_peer(|own| {
        let peer = Peer::new(own);
        peer.hold_catalog();
        peer.offer_effects();
        peer
    })
    .await;
    let mut ledger = Ledger::default();
    let older = world.fixture._dir.path().join("older.sqlite");

    let (link, mut far) = session(&mut world, 1).await;
    let first = change(&link, &mut far, &mut ledger, "first").await;
    assert_eq!(first, b"answer 1");
    world
        .fixture
        .store
        .read(|conn| {
            conn.execute("VACUUM INTO ?1", [older.to_str().unwrap()])
                .map_err(crate::store::backend)
        })
        .unwrap();
    let second = change(&link, &mut far, &mut ledger, "after the copy").await;
    assert_eq!(second, b"answer 2");
    drop(link);
    within(world.runtime.shutdown()).await;

    world.fixture.store = Arc::new(FedStore::open(&older).unwrap());
    world.runtime = world.fixture.runtime(&world.rdv);
    world.control = hello(&mut world.rdv).await;
    let rows = [
        row(world.own, "This desktop", &[], vec![]),
        world.row(&[&world.address]),
    ];
    snapshot(&mut world.control, &rows).await;
    assert_revision(&world.runtime, 1).await;
    let (link, mut far) = session(&mut world, 2).await;
    let third = change(&link, &mut far, &mut ledger, "after it came back").await;

    assert_eq!(third, b"answer 3", "the answer of an earlier change");
    let bodies: Vec<_> = ledger.ran.iter().map(|(_, body)| body.clone()).collect();
    assert_eq!(
        bodies,
        ["first", "after the copy", "after it came back"].map(change_body)
    );
    let [_, (lost, _), (new, _)] = &ledger.ran[..] else {
        unreachable!()
    };
    assert_eq!(new.seq, lost.seq, "the copy counts on from its own number");
    assert_ne!(new.incarnation, lost.incarnation);
    drop(link);
    within(world.runtime.shutdown()).await;
}
