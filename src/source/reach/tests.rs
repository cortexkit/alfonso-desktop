use std::time::Instant;

use alfonso_core::model::Place;
use alfonso_core::wire::Link;
use alfonso_core::wire::context::SessionRef;
use alfonso_core::wire::transcript::Key;
use serde_json::json;

use super::fake::Recorder;
use super::*;
use crate::source::Data;

pub(crate) const WORKSHOP: &str = "workshop-fingerprint";
pub(crate) const WORKSHOP_BOX: &str = "0123456789abcdef0123456789abcdef";

fn row(agent: &str) -> alfonso_core::wire::residence::Residence {
    serde_json::from_value(json!({
        "agentId": agent, "activity": "idle",
        "residence": {"harness": "broca", "session": format!("ses_{agent}"), "state": "active"},
    }))
    .unwrap()
}

pub(crate) fn elsewhere(agent: &str, box_id: &str, name: &str) -> Place {
    Place {
        agent_id: agent.into(),
        status: "held_elsewhere".into(),
        holder_name: Some(name.into()),
        holder_box: Some(box_id.into()),
        archive_id: None,
        archived_on: None,
        archived_on_name: None,
        stale: false,
        moving: None,
    }
}

fn key(agent: &str) -> Key {
    ("broca".into(), format!("ses_{agent}"))
}

fn session(agent: &str) -> SessionRef {
    SessionRef {
        harness: "broca".into(),
        runner: "broca".into(),
        session: format!("ses_{agent}"),
    }
}

/// Two Alfonsos read from this computer, each with something kept in
/// every store a rebinding forgets.
fn two() -> Data {
    let mut data = Data::new(Link::Connecting);
    for agent in ["planner", "scout"] {
        data.residences.rows.insert(agent.into(), row(agent));
        data.boards
            .by_agent
            .insert(agent.into(), Default::default());
        data.apply_agent_details(agent.into(), Err(("refused".into(), false)));
        let key = key(agent);
        data.runners
            .answered(key.clone(), Ok(None), None, Instant::now());
        let session = session(agent);
        data.breakdowns.set_asked(&session);
        data.breakdowns.apply(&session, Err("breakdown".into()));
        data.metas.set_asked(&session);
        data.metas.apply(&session, Err("meta".into()));
        data.summarizers.set_asked(&session);
        data.summarizers.apply(&session, Err("summarizer".into()));
        data.stops.insert(key.clone(), Default::default());
        data.work_facts.begin(&key, 1, Instant::now());
        // A pane drew each of these, so each keyed cell holds a key.
        let _ = data.breakdown(&session);
        let _ = data.meta(&session);
        let _ = data.summarizer(&session);
        let _ = data.details_of(agent);
        let _ = ShownBy::of(&data.boards, agent);
    }
    data
}

fn holds(data: &Data, agent: &str) -> Vec<&'static str> {
    let key = key(agent);
    let session = session(agent);
    [
        ("board", data.boards.by_agent.contains_key(agent)),
        ("details", data.details.failed.contains_key(agent)),
        ("runner", data.runners.holds(&key)),
        ("breakdown", data.breakdowns.has_session(&session)),
        ("meta", data.metas.has_session(&session)),
        ("summarizer", data.summarizers.has_session(&session)),
        ("stop", data.stops.contains_key(&key)),
        ("work facts", data.work_facts.holds(&key)),
    ]
    .into_iter()
    .filter_map(|(store, held)| held.then_some(store))
    .collect()
}

const EVERY_STORE: [&str; 8] = [
    "board",
    "details",
    "runner",
    "breakdown",
    "meta",
    "summarizer",
    "stop",
    "work facts",
];

fn keyed(data: &Data) -> Vec<&'static str> {
    let mut names: Vec<_> = data.keyed_cell_names().map(|(_, name)| name).collect();
    names.sort_unstable();
    names
}

/// Its chat isn't among them: the rows stand until the other computer has answered
/// with its own list.
#[test]
fn forgetting_an_alfonso_empties_every_store_of_it_and_leaves_the_other_alone() {
    let mut data = two();
    assert_eq!(holds(&data, "planner"), EVERY_STORE);
    let keys_before = keyed(&data);
    let forgotten = data.forget_alfonso("planner");
    assert!(forgotten.contains(&key("planner")));
    assert_eq!(holds(&data, "planner"), Vec::<&str>::new());
    assert_eq!(holds(&data, "scout"), EVERY_STORE);
    // Each keyed cell dropped the planner's key and kept the scout's.
    let keys_after = keyed(&data);
    for cell in [
        "Data::boards",
        "Data::details",
        "Data::breakdowns",
        "Data::metas",
        "Data::summarizers",
    ] {
        let before = keys_before.iter().filter(|name| **name == cell).count();
        let after = keys_after.iter().filter(|name| **name == cell).count();
        assert_eq!((before, after), (2, 1), "{cell}");
    }
}

#[test]
fn an_alfonso_held_on_a_paired_computer_is_bound_to_its_link_and_a_waiting_one_to_none() {
    let mut data = two();
    let workshop = Recorder::new();
    data.links.stand_in(
        &[(WORKSHOP, WORKSHOP_BOX)],
        [(WORKSHOP.into(), Some(workshop.link()))],
    );
    assert!(data.rebind().is_empty());
    assert_eq!(data.away("planner"), None);

    data.places.by_agent.insert(
        "planner".into(),
        elsewhere("planner", WORKSHOP_BOX, "Workshop"),
    );
    assert_eq!(data.rebind(), [Rebound::Moved("planner".into())]);
    assert_eq!(data.away("planner"), Some(Away::Paired));
    assert!(data.elsewhere("planner"));
    assert_eq!(data.away("scout"), None);
    // Nothing changed: deciding again replaces nothing.
    assert!(data.rebind().is_empty());

    data.links
        .stand_in(&[(WORKSHOP, WORKSHOP_BOX)], [(WORKSHOP.into(), None)]);
    assert_eq!(data.rebind(), [Rebound::Lost("planner".into())]);
    assert_eq!(data.away("planner"), Some(Away::Waiting));
}

/// What is held came from one computer. Only another computer's link, or
/// this computer taking the Fonso back, makes it wrong.
#[test]
fn only_another_computer_makes_what_was_read_wrong() {
    let mut data = two();
    let links = |data: &mut Data, workshop: Option<&Arc<Recorder>>, shed: &Arc<Recorder>| {
        data.links.stand_in(
            &[(WORKSHOP, WORKSHOP_BOX), ("shed", "shed-box")],
            [
                (WORKSHOP.into(), workshop.map(Recorder::link)),
                ("shed".into(), Some(shed.link())),
            ],
        );
    };
    let (first, second, shed) = (Recorder::new(), Recorder::new(), Recorder::new());
    let planner = || "planner".to_owned();
    let held_on = |data: &mut Data, computer: &str, name: &str| {
        let place = elsewhere("planner", computer, name);
        data.places.by_agent.insert(planner(), place);
    };
    links(&mut data, Some(&first), &shed);
    data.rebind();
    held_on(&mut data, WORKSHOP_BOX, "Workshop");
    assert_eq!(data.rebind(), [Rebound::Moved(planner())]);

    // The same computer over another link, straight away or after a while.
    links(&mut data, Some(&second), &shed);
    assert_eq!(data.rebind(), [Rebound::Relinked(planner())]);
    links(&mut data, None, &shed);
    assert_eq!(data.rebind(), [Rebound::Lost(planner())]);
    assert!(data.rebind().is_empty());
    links(&mut data, Some(&first), &shed);
    assert_eq!(data.rebind(), [Rebound::Relinked(planner())]);

    // Moved to another computer, and moved while its computer had no link.
    held_on(&mut data, "shed-box", "Shed");
    assert_eq!(data.rebind(), [Rebound::Moved(planner())]);
    held_on(&mut data, WORKSHOP_BOX, "Workshop");
    data.rebind();
    links(&mut data, None, &shed);
    assert_eq!(data.rebind(), [Rebound::Lost(planner())]);
    held_on(&mut data, "shed-box", "Shed");
    assert_eq!(data.rebind(), [Rebound::Moved(planner())]);
}

#[test]
fn only_the_holders_new_head_retires_a_paired_chat_model() {
    let mut data = two();
    let workshop = Recorder::new();
    data.links.stand_in(
        &[(WORKSHOP, WORKSHOP_BOX)],
        [(WORKSHOP.into(), Some(workshop.link()))],
    );
    data.places.by_agent.insert(
        "planner".into(),
        elsewhere("planner", WORKSHOP_BOX, "Workshop"),
    );
    data.rebind();
    assert_eq!(data.away("planner"), Some(Away::Paired));
    for id in ["planner", "scout"] {
        data.scene_head(id, &key(id));
        let (read, _) = data.details.ask(id, 17).unwrap();
        data.scene_head(id, &key(id));
        assert!(data.details.current_read(id, read));
        data.scene_head(id, &("antigravity".into(), "new-head".into()));
        assert_eq!(data.details.current_read(id, read), id == "scout");
    }
}

#[test]
fn moved_model_paired_head_ends_a_read_from_the_gap() {
    let mut data = two();
    let workshop = Recorder::new();
    data.links.stand_in(
        &[(WORKSHOP, WORKSHOP_BOX)],
        [(WORKSHOP.into(), Some(workshop.link()))],
    );
    data.places.by_agent.insert(
        "planner".into(),
        elsewhere("planner", WORKSHOP_BOX, "Workshop"),
    );
    data.rebind();
    let agent = "planner";
    assert_eq!(data.away(agent), Some(Away::Paired));
    data.scene_head(agent, &key(agent));
    data.apply_context_sessions(
        agent,
        alfonso_core::wire::SnapshotEvent::Notice(
            alfonso_core::wire::sessions::Notice::Resync {
                sessions: Some(Vec::new()),
            },
            Vec::new(),
        ),
    );
    assert!(data.chat_of(agent).is_none());
    let (between, _) = data.details.ask(agent, 17).unwrap();
    data.scene_head(agent, &("broca".into(), "new-head".into()));
    assert!(!data.details.current_read(agent, between));
    assert!(data.details.wants(agent, 17));
}

#[test]
fn an_answer_asked_on_a_replaced_binding_is_no_longer_current() {
    let mut data = two();
    let workshop = Recorder::new();
    data.links.stand_in(
        &[(WORKSHOP, WORKSHOP_BOX)],
        [(WORKSHOP.into(), Some(workshop.link()))],
    );
    data.rebind();
    let BindingState::Bound(binding) = ShownBy::peek(&data.bindings).binding("planner") else {
        panic!("the planner is bound");
    };
    let asked = Reached {
        conn: workshop.conn(WORKSHOP),
        guard: Some(("planner".into(), binding.number)),
        quick: None,
    };
    assert!(asked.current(&data));
    data.places.by_agent.insert(
        "planner".into(),
        elsewhere("planner", WORKSHOP_BOX, "Workshop"),
    );
    data.rebind();
    assert!(!asked.current(&data));
    let unowned = Reached {
        conn: workshop.conn(WORKSHOP),
        guard: None,
        quick: None,
    };
    assert!(unowned.current(&data));
}

/// A chat's lines name the computer that serves it: this one, or the paired
/// one its Alfonso is held on, also while the app waits for that link. A
/// name that isn't known, or is only the pairing's fingerprint, gives a
/// plain description instead.
#[test]
fn a_chats_lines_name_the_computer_that_serves_it() {
    let mut data = two();
    assert_eq!(data.serving_label("planner"), "This computer");
    *data.this_computer = Some("Studio".into());
    assert_eq!(data.serving_label("planner"), "Studio");
    let within = |data: &Data| data.serving_within("planner");
    let home = key("planner");
    for read in [true, false] {
        data.scene_away("planner", "Laptop", read, &home);
        assert_eq!(data.serving_label("planner"), "Laptop", "linked: {read}");
        assert_eq!(within(&data).as_deref(), Some("Laptop"));
        // A message that went to this computer before still names this one.
        assert_eq!(
            data.serving_name("planner", None).as_deref(),
            Some("Studio")
        );
        assert_eq!(data.serving_name("planner", Some("another")), None);
    }
    data.scene_away("planner", "scene-computer", true, &home);
    assert_eq!(data.serving_label("planner"), "The other computer");
    assert_eq!(within(&data).as_deref(), Some("the other computer"));
    assert_eq!(data.serving_label("scout"), "Studio");
}
