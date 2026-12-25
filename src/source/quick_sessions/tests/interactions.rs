use std::fs;

use alfonso_core::wire::{Op, call_options, conn::Write};

use super::super::readiness::{entry_ready, ready_for};
use super::super::recorders::{Archive, StandIn};
use super::*;
use crate::state::FIRST;

mod replay;

/// A read at the interaction boundary, before any session chat is wired up.
/// Both the route and the destination for the reply come from readiness.
fn probe(rig: &Rig, owner: &OwnerKey, request: &Value, name: &str) -> Option<Vec<u8>> {
    let s = &rig.rt.state;
    let ready = ready_for(s, owner)?;
    let live = s.live.as_ref().unwrap();
    let reply = live
        .runtime
        .block_on(ready.binding.conn.call(
            Op::OccipitalSessionDetails,
            &request["params"],
            call_options(),
        ))
        .unwrap();
    fs::write(rig.interaction_cache().unwrap().join(name), &reply).unwrap();
    Some(reply)
}

#[test]
fn recorded_interactions_stay_out_of_unregistered_links_rails_and_caches() {
    let mut rig = Rig::with_service();
    rig.show_sessions(1, true);
    let recorder = rig.pair("fa", A);
    let live = rig.service().script.clone();
    live.set_rows(vec![row(HERE, "Here", "live-row")]);
    recorder
        .script
        .set_rows(vec![row(A, "Recorder", "test-row")]);
    rig.until("isolated and ordinary rail rows", |rig| {
        rig.rows(1, HERE) == ["live-row"] && rig.rows(1, A) == ["test-row"]
    });
    let owner = key(A);
    assert!(ready_for(&rig.rt.state, &owner).is_none());
    assert!(
        rig.rt
            .state
            .data
            .quick_sessions
            .bindings
            .iter()
            .any(|b| b.owner == key(HERE))
    );
    assert!(ready_for(&rig.rt.state, &key(HERE)).is_none());

    rig.rt.update(|s, _| {
        s.windows.get_mut(FIRST).quick_sessions.offered = false;
        assert!(
            s.data
                .quick_sessions
                .register_recording(&owner, StandIn::Paired(&recorder))
        );
    });
    assert!(
        !entry_ready(&rig.rt.state, FIRST),
        "entry also requires the list offer"
    );
    rig.rt
        .update(|s, _| s.windows.get_mut(FIRST).quick_sessions.offered = true);
    assert!(entry_ready(&rig.rt.state, FIRST));

    let request = recorder
        .script
        .queue_reply(Archive::ChatV1, "model-runner-02-details");
    let original = probe(&rig, &owner, &request, "details").expect("isolated reply");
    let (generation, cache) = {
        let ready = ready_for(&rig.rt.state, &owner).unwrap();
        (
            ready.binding.generation,
            rig.interaction_cache().unwrap().to_path_buf(),
        )
    };
    assert_eq!(fs::read(cache.join("details")).unwrap(), original);
    assert_eq!(
        serde_json::from_slice::<Value>(&original).unwrap()["result"]["sender"]["interrupt"],
        true
    );
    assert!(
        recorder
            .take_captured()
            .iter()
            .any(|got| got.body == serde_json::to_vec(&request).unwrap())
    );

    let outsider = Recorder::new();
    let foreign = outsider
        .script
        .queue_reply(Archive::ChatV1, "opencode2-02-details");
    rig.link("fa", Some(&outsider));
    assert!(
        ready_for(&rig.rt.state, &owner).is_none(),
        "a changed account link is not current"
    );
    // Keep the pairing, owner and old generation to isolate the transport
    // check from the generation check. No real link is used by this test.
    rig.rt.update(|s, _| {
        let binding = s
            .data
            .quick_sessions
            .bindings
            .iter_mut()
            .find(|b| b.owner == owner)
            .unwrap();
        binding.conn = outsider.conn("fa");
    });
    let refused = probe(&rig, &owner, &foreign, "foreign");
    assert!(
        outsider.take_captured().is_empty(),
        "request went outside the registered recorder"
    );
    assert!(
        refused.is_none(),
        "a foreign link yielded a reply and cache destination"
    );
    assert!(!cache.join("foreign").exists());
    assert_eq!(
        rig.rows(1, HERE),
        ["live-row"],
        "the ordinary rail kept its own row"
    );
    assert_eq!(
        rig.rows(1, A),
        ["test-row"],
        "a recorded chat reply cannot change rail rows"
    );
    assert!(
        !rig.service()
            .received()
            .iter()
            .any(|r| r.op == "session.details")
    );

    // Even the same transport cannot use a registration from before a
    // binding change. A fresh registration makes that same link usable.
    rig.link("fa", Some(&recorder));
    rig.rt.update(|s, _| {
        let binding = s
            .data
            .quick_sessions
            .bindings
            .iter_mut()
            .find(|b| b.owner == owner)
            .unwrap();
        binding.conn = recorder.conn("fa");
        binding.generation = generation + 1;
    });
    assert!(probe(&rig, &owner, &request, "stale").is_none());
    assert!(!cache.join("stale").exists());
    rig.rt.update(|s, _| {
        assert!(
            s.data
                .quick_sessions
                .register_recording(&owner, StandIn::Paired(&recorder))
        );
    });
    recorder
        .script
        .queue_reply(Archive::ChatV1, "model-runner-02-details");
    assert_eq!(probe(&rig, &owner, &request, "details"), Some(original));
    drop(rig);
    assert!(!cache.exists(), "isolated cache is removed with the app");
}

#[test]
fn local_recording_readiness_is_bound_to_the_socket_and_its_epoch() {
    let mut rig = Rig::with_service();
    rig.show_sessions(1, true);
    rig.until("ordinary local read", |rig| {
        rig.status(1, HERE) == Some(ScopeStatus::Complete)
    });
    let owner = key(HERE);
    let service = rig.service.take().unwrap();
    rig.rt.update(|s, _| {
        assert!(
            s.data
                .quick_sessions
                .register_recording(&owner, StandIn::Local(&service))
        );
    });
    let request = service
        .script
        .queue_reply(Archive::ChatV1, "model-runner-02-details");
    assert!(probe(&rig, &owner, &request, "local").is_some());
    assert!(
        service
            .received()
            .iter()
            .any(|got| got.op == "session.details")
    );

    let epoch = service.consumer.current_epoch();
    service.disconnect();
    let live = rig.rt.state.live.as_ref().unwrap();
    live.queue_for_test(|data| connection::connection_changed(data, ConnectionState::Dropped));
    rig.until("binding drops", |rig| rig.sequence(HERE).is_none());
    service.reconnect();
    rig.until("socket reconnects", |_| {
        service.consumer.current_epoch() != epoch
    });
    let epoch = service.consumer.current_epoch();
    let live = rig.rt.state.live.as_ref().unwrap();
    live.queue_for_test(move |data| {
        connection::connection_changed(data, ConnectionState::Restored { epoch })
    });
    rig.until("binding restored", |rig| rig.sequence(HERE).is_some());
    assert!(ready_for(&rig.rt.state, &owner).is_none());
    rig.rt.update(|s, _| {
        assert!(
            s.data
                .quick_sessions
                .register_recording(&owner, StandIn::Local(&service))
        );
    });
    assert!(ready_for(&rig.rt.state, &owner).is_some());
}

/// The module catalog of a daemon whose Agent Coordination lists `ops`.
fn catalog(ops: &[&str]) -> subc_client_rs::CatalogList {
    let operations: Vec<Value> = ops
        .iter()
        .map(|name| json!({"name": name, "kind": "query"}))
        .collect();
    serde_json::from_value(json!({
        "generation": 1,
        "modules": [{
            "module_id": "prefrontal",
            "control_ops": [],
            "roles": [{
                "role": "management_surface", "operations": operations,
                "config_schema": {}, "observability": [], "identity_scope": [],
            }],
        }],
    }))
    .unwrap()
}

/// Every operation of Agent Coordination a quick session needs.
const SERVED: [&str; 6] = [
    "session.list",
    "session.watch",
    "session.open",
    "session.personas",
    "session.set_personas",
    "session.delete",
];

/// In a `sessions-preview` build this computer is ready while the catalog of
/// its connection now lists every operation a quick session needs, and only
/// then; in an ordinary build it never is.
#[test]
fn this_computer_is_ready_only_while_its_own_catalog_lists_every_operation() {
    use super::super::readiness::{forget_served, observe_served};

    let preview = cfg!(feature = "sessions-preview");
    let mut rig = Rig::with_service();
    rig.show_sessions(1, true);
    rig.service()
        .script
        .set_rows(vec![row(HERE, "Here", "live-row")]);
    rig.until("this computer's row", |rig| {
        rig.rows(1, HERE) == ["live-row"]
    });
    let here = key(HERE);
    let epoch = match &rig.host().binding(&here).unwrap().conn {
        Conn::Here(consumer) => consumer.current_epoch(),
        Conn::Paired { .. } => unreachable!("this computer is read over its own client"),
    };
    assert!(ready_for(&rig.rt.state, &here).is_none(), "no catalog yet");

    for (at, missing) in SERVED.iter().enumerate() {
        let mut some = SERVED.to_vec();
        some.remove(at);
        rig.rt
            .update(|s, _| observe_served(&mut s.data, epoch, &catalog(&some)));
        rig.frames(3);
        assert!(
            !rig.host().interactions.serves(),
            "enough without {missing}"
        );
        assert!(
            ready_for(&rig.rt.state, &here).is_none(),
            "ready without {missing}"
        );
    }
    rig.rt
        .update(|s, _| observe_served(&mut s.data, epoch + 1, &catalog(&SERVED)));
    rig.frames(3);
    assert!(
        ready_for(&rig.rt.state, &here).is_none(),
        "ready by another connection's catalog"
    );

    rig.rt
        .update(|s, _| observe_served(&mut s.data, epoch, &catalog(&SERVED)));
    rig.frames(3);
    assert!(rig.host().interactions.serves());
    assert_eq!(ready_for(&rig.rt.state, &here).is_some(), preview);
    assert_eq!(entry_ready(&rig.rt.state, FIRST), preview);

    rig.rt.update(|s, _| forget_served(&mut s.data));
    rig.frames(3);
    assert!(ready_for(&rig.rt.state, &here).is_none(), "catalog gone");
}

/// Change personas… goes from a form once this computer's catalog no longer
/// lists the change it asks for, whatever else it lists. In an ordinary
/// build no real computer has a form to offer it in.
#[test]
fn change_personas_is_offered_only_where_the_change_is_served() {
    use super::super::readiness::observe_served;
    use super::super::{area, forms, saves};

    let mut rig = Rig::with_service();
    rig.show_sessions(1, true);
    rig.rt
        .update(|s, _| s.windows.get_mut(FIRST).quick_sessions.offered = true);
    rig.until("this computer bound", |rig| {
        rig.host().binding(&key(HERE)).is_some()
    });
    let epoch = rig.service().consumer.current_epoch();
    let without: Vec<&str> = SERVED
        .into_iter()
        .filter(|op| *op != "session.set_personas")
        .collect();
    rig.rt
        .update(|s, _| observe_served(&mut s.data, epoch, &catalog(&SERVED)));
    rig.frames(3);
    assert!(rig.host().interactions.serves());
    let mut id = None;
    rig.rt.update(|s, _| id = area::open_new(s, FIRST));
    assert_eq!(id.is_some(), cfg!(feature = "sessions-preview"));
    if let Some(id) = id {
        rig.until("the personas read", |rig| {
            forms::slots(&rig.rt.state, id).is_some_and(|(_, now)| now)
        });
        assert!(saves::offered(&rig.rt.state, id));
    }

    rig.rt
        .update(|s, _| observe_served(&mut s.data, epoch, &catalog(&without)));
    rig.frames(3);
    assert!(!rig.host().interactions.serves());
    if let Some(id) = id {
        assert!(!saves::offered(&rig.rt.state, id));
        rig.rt.update(|s, tx| saves::open(s, id, tx));
        assert!(rig.rt.state.windows.first().dialog.is_none());
    }
}
