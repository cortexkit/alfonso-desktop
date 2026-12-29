//! What the pictures of quick sessions stand on: the sample computers with
//! their links, sessions, personas and lists, put where the pass puts what
//! the computers answer. Everything goes through the same decoders and
//! rules as an answer does. A picture has no connection, and the links here
//! carry nothing, so nothing in one can be sent.

use std::sync::Arc;

use alfonso_core::panes::quick_sessions::{Generation, OpenDraftId, OwnerKey, ReadOutcome, RowKey};
use alfonso_core::wire::Op;
use alfonso_core::wire::bindings::LinkAnswer;
use alfonso_core::wire::conn::{Conn, PairedLink};
use alfonso_core::wire::harness_switch::choices_reply;
use alfonso_core::wire::projects::{self as projects, computers::Locations};
use alfonso_core::wire::quick_sessions::described;
use alfonso_core::wire::quick_sessions::driver::Binding;
use serde_json::{Value, json};

use super::{App, Change, Held, Rail, Shown, ShownBy, area, forms, project};
use crate::source::agent_dialogs::details::offers;
use crate::source::{project_computers, reach};

/// How a paired computer of a picture stands.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stands {
    Ready,
    NoLink,
    /// Its Agent Coordination has no quick sessions yet.
    Lacks,
    /// It hasn't said yet what it has.
    Asked,
}

/// A paired computer of a picture. Its machine id is also its pairing's
/// fingerprint: both only tell it apart here.
pub(crate) struct Peer {
    pub(crate) id: &'static str,
    pub(crate) stands: Stands,
}

/// Pairs the picture's computer `here` with `peers`, whose names its list of
/// computers gives. Every computer that is ready has the three starter
/// personas and says that a session there needs no project.
pub(crate) fn computers(s: &mut App, here: &str, peers: &[Peer]) {
    let locations = Locations {
        generation: 1,
        this_computer: Some(here.to_owned()),
        projects: Default::default(),
        workspaces: Default::default(),
        skipped: 0,
    };
    project_computers::scene(s, locations, &[], []);
    s.data.links.scene_over(peers.iter().map(|peer| {
        let link: Option<Arc<dyn PairedLink>> = match peer.stands {
            Stands::Ready => Some(offers::scene_link()),
            Stands::NoLink => None,
            Stands::Lacks => Some(offers::scene_link_without(Op::CoreSessionOpen)),
            Stands::Asked => Some(reach::scene_link()),
        };
        (peer.id, peer.id, link)
    }));
    let links: Vec<(String, Arc<dyn PairedLink>)> = peers
        .iter()
        .filter_map(|peer| match s.data.links.link_for(peer.id) {
            LinkAnswer::Ready(link) => Some((peer.id.to_owned(), link)),
            LinkAnswer::NotYet | LinkAnswer::NoLink => None,
        })
        .collect();
    Shown::apply(&mut s.data.computer_bindings, |held| {
        !held.resolve(links).is_empty()
    });
    for peer in peers {
        if matches!(peer.stands, Stands::Ready | Stands::Lacks) {
            offers::scene_catalog(&mut s.data, peer.id);
        }
    }

    let ready = peers
        .iter()
        .filter(|peer| peer.stands == Stands::Ready)
        .map(|peer| peer.id);
    let bindings: Vec<Binding> = std::iter::once(here)
        .chain(ready)
        .map(|id| Binding {
            owner: OwnerKey::new(id),
            generation: 1,
            conn: Conn::Paired {
                fingerprint: id.to_owned(),
                name: None,
                link: offers::scene_link(),
            },
        })
        .collect();
    let host = &mut s.data.quick_sessions;
    for binding in &bindings {
        host.engine.connect(&binding.owner, Generation::new(1));
        let read = host.engine.request_personas(&binding.owner);
        let outcome = read.and_then(|(ticket, _)| {
            host.engine
                .personas_reply(&ticket, Ok(&personas(true, false)))
        });
        assert_eq!(outcome, Some(ReadOutcome::Applied), "sample personas");
    }
    host.register_scene(bindings);
    let window = s.windows.scene_mut();
    window.quick_sessions.sessions = true;
}

/// Has computer `owner` say that a session there needs a project, as one with
/// an older Agent Coordination does.
pub(crate) fn needs_project(s: &mut App, owner: &str) {
    let engine = &mut s.data.quick_sessions.engine;
    if let Some((ticket, _)) = engine.request_personas(&OwnerKey::new(owner)) {
        engine.personas_reply(&ticket, Ok(&personas(false, false)));
    }
}

/// Has computer `owner` say that it changes the model of a session that runs
/// there, and give the models of `reply` for Model Runner.
pub(crate) fn changes_models(s: &mut App, owner: &str, reply: &Value) {
    let owner = OwnerKey::new(owner);
    let engine = &mut s.data.quick_sessions.engine;
    if let Some((ticket, _)) = engine.request_personas(&owner) {
        engine.personas_reply(&ticket, Ok(&personas(true, true)));
    }
    let Some(route) = s.data.quick_sessions.binding(&owner).cloned() else {
        return;
    };
    let none = json!({"result": {"projects": [], "workspaces": []}});
    let none = projects::listing(&bytes(&none)).expect("an empty project list");
    let models = choices_reply(Ok(bytes(reply))).expect("a sample model list");
    forms::scene_lists(s, &route, &none, models);
}

/// The three starters, as a computer gives them that opens sessions without
/// a project where `without_project`, and changes the model of one that runs
/// where `changes_models`.
fn personas(without_project: bool, changes_models: bool) -> Vec<u8> {
    let starters = [
        (
            "@cortexkit/persona-session-chat",
            "Chat",
            "A plain conversation. No tools, no memory of other chats.",
        ),
        (
            "@cortexkit/persona-session-code",
            "Code",
            "Reads, searches and edits files in the project folder, and runs commands.",
        ),
        (
            "@cortexkit/persona-session-code-web",
            "Code and web",
            "Everything in Code, plus web search and public code search.",
        ),
    ];
    let with = |member: &str, value: Value| -> Vec<Value> {
        starters
            .iter()
            .map(|(persona, title, description)| {
                let mut item = json!({"persona": persona, "title": title,
                    "description": description, "version": "1.0.0"});
                item[member] = value.clone();
                item
            })
            .collect()
    };
    let mut result = json!({
        "slots": with("state", json!("ready")),
        "candidates": with("eligible", json!(true)),
    });
    if without_project {
        described::offers_without_project(&mut result);
    }
    if changes_models {
        described::changes_models(&mut result);
    }
    bytes(&json!({ "result": result }))
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).expect("sample data encodes")
}

/// The folder a sample session works in.
#[derive(Clone, Copy)]
pub(crate) enum Place {
    /// In a project, in this folder.
    Project(&'static str),
    /// Without a project, in an empty folder of its own.
    Own,
    /// Without a project, in a folder the person picked.
    Picked,
}

/// A session of a picture's Sessions list.
pub(crate) struct Session {
    pub(crate) id: &'static str,
    /// The computer it is on, and its name.
    pub(crate) computer: (&'static str, &'static str),
    pub(crate) title: Option<&'static str>,
    pub(crate) folder: Place,
    pub(crate) minutes_old: u64,
    /// The run state and how many minutes ago it last changed.
    pub(crate) run: Option<(&'static str, u64)>,
    /// Minutes since the last failure and the number of failures in a row.
    pub(crate) failure: Option<(u64, u64)>,
}

impl Session {
    fn row(&self, now: u64) -> Value {
        let (id, name) = self.computer;
        let mut row = json!({
            "id": self.id,
            "session": format!("sample-{}", self.id),
            "computer": {"id": id, "name": name},
            "project_id": "sample-project",
            "runner": "broca",
            "harness": "broca",
            "model": {"provider": "anthropic", "model": "claude-opus-4-7"},
            "persona": "@cortexkit/persona-session-chat",
            "persona_version": "1.0.0",
            "persona_incarnation": "1.0.0",
            "created_at_ms": now.saturating_sub(self.minutes_old * 60_000),
            "open_request_key": format!("open-{}", self.id),
        });
        if let Some(title) = self.title {
            row["title"] = json!(title);
        }
        if let Some((activity, minutes)) = self.run {
            row["activity"] = json!(activity);
            row["last_activity_at_ms"] = json!(now.saturating_sub(minutes * 60_000));
        }
        if let Some((minutes, in_a_row)) = self.failure {
            row["last_turn_failed"] = json!({
                "at_ms": now.saturating_sub(minutes * 60_000),
                "in_a_row": in_a_row,
                "code": "request_invalid",
                "message": "The request is invalid.",
            });
        }
        match self.folder {
            Place::Project(folder) => row["folder"] = json!(folder),
            Place::Own => described::without_project(&mut row),
            Place::Picked => described::in_picked_folder(&mut row),
        }
        row
    }
}

/// Fills the rail's Sessions list with `sessions`, as each computer's own
/// list gives them.
pub(crate) fn sessions(s: &mut App, sessions: &[Session], offline: Option<&str>) {
    let now = u64::try_from(s.model.now).unwrap_or_default();
    let number = s.windows.number(s.windows.first_id());
    let host = &mut s.data.quick_sessions;
    let owners: Vec<OwnerKey> = host
        .bindings
        .iter()
        .map(|binding| binding.owner.clone())
        .collect();
    let here = owners.first().cloned();
    let mut rail = Rail {
        identified: true,
        ready: true,
        ..Rail::default()
    };
    for owner in owners {
        let engine = &mut host.engine;
        let consumer = engine.acquire(&owner, None);
        let demand = engine
            .subscribe_demand()
            .find(|demand| demand.owner() == &owner);
        if let Some((watch, _)) = demand.and_then(|demand| engine.take_subscribe(&demand)) {
            engine.watch_notice(&watch, br#"{"version":0,"changed":[]}"#);
        }
        let demand = engine
            .list_demand()
            .find(|demand| demand.watch().owner() == &owner);
        if let Some((ticket, _)) = demand.and_then(|demand| engine.take_list(&demand)) {
            let rows: Vec<Value> = sessions
                .iter()
                .filter(|session| session.computer.0 == owner.as_str())
                .map(|session| session.row(now))
                .collect();
            let page = bytes(&json!({"result": {"sessions": rows}}));
            engine.list_reply(&ticket, Ok(&page));
        }
        let bound = offline != Some(owner.as_str());
        if !bound {
            // The computer listed its sessions before its link went away.
            engine.link_lost(&owner, Generation::new(1));
        }
        let held = Held {
            consumer,
            bound,
            status: engine.status(consumer),
            needs_update: false,
        };
        rail.owners.insert(owner, held);
    }
    let consumers: Vec<_> = rail.owners.values().map(|held| held.consumer).collect();
    let mut rows = project(&host.engine, &consumers, &host.owners);
    // A picture reads no directory of computers. The first one is this one.
    for row in &mut rows {
        row.here = Some(&row.key.owner) == here.as_ref();
    }
    rail.rows = Arc::new(rows);
    ShownBy::apply(&mut s.data.quick_session_rails, |rails| {
        rails.insert(number, rail);
        Change::Keys(vec![number])
    });
}

/// Shows the rail after this computer reports that it doesn't recognize
/// the operation that reads sessions.
/// No link is registered or contacted by the picture.
pub(crate) fn needs_update(s: &mut App) {
    *s.data.link = alfonso_core::wire::Link::Connected {
        modules: 1,
        ready: 1,
    };
    let number = s.windows.number(s.windows.first_id());
    s.windows.scene_mut().quick_sessions.sessions = true;
    let owner = OwnerKey::new("11111111111111111111111111111111");
    let engine = &mut s.data.quick_sessions.engine;
    let consumer = engine.acquire(&owner, None);
    let held = Held {
        consumer,
        bound: true,
        status: engine.status(consumer),
        needs_update: true,
    };
    ShownBy::apply(&mut s.data.quick_session_rails, |rails| {
        rails.insert(
            number,
            Rail {
                identified: true,
                owners: [(owner, held)].into(),
                ..Rail::default()
            },
        );
        Change::Keys(vec![number])
    });
}

/// A new form in the picture's window, on this computer, with its lists read.
pub(crate) fn form(s: &mut App, words: &str) -> Option<OpenDraftId> {
    form_with_models(s, words, None)
}

pub(crate) fn form_with_models(
    s: &mut App,
    words: &str,
    reason: Option<&str>,
) -> Option<OpenDraftId> {
    let window = s.windows.first_id();
    let id = area::open_new(s, window)?;
    let owner = s.data.quick_sessions.bindings.first()?.owner.clone();
    read_models(s, id, owner.as_str(), reason);
    if let Some(held) = forms::words_mut(s, id) {
        *held = rune::TextEdit::new(words);
    }
    forms::edited(s, id);
    Some(id)
}

/// Has form `id` hold the lists of computer `owner`.
pub(crate) fn read(s: &mut App, id: OpenDraftId, owner: &str) {
    read_models(s, id, owner, None);
}

/// The same with a list of models that is empty for `reason`.
pub(crate) fn read_without_models(s: &mut App, id: OpenDraftId, owner: &str, reason: &str) {
    read_models(s, id, owner, Some(reason));
}

fn read_models(s: &mut App, id: OpenDraftId, owner: &str, reason: Option<&str>) {
    let owner = OwnerKey::new(owner);
    let Some(route) = s.data.quick_sessions.binding(&owner).cloned() else {
        return;
    };
    let listing = json!({"result": {
        "projects": [
            {"projectId": "p-bakery-orders", "name": "bakery-orders", "workspaceId": "bakehouse",
             "roots": ["/Users/ada/Work/bakery-orders"],
             "rootRecords": [{"root": "/Users/ada/Work/bakery-orders",
                "approval": {"state": "approved"}}]},
            {"projectId": "p-trail-club", "name": "trail-club", "workspaceId": "bakehouse",
             "roots": ["/Users/ada/Work/trail-club"],
             "rootRecords": [{"root": "/Users/ada/Work/trail-club",
                "approval": {"state": "approved"}}]},
        ],
        "workspaces": [{"workspaceId": "bakehouse", "name": "Bakehouse", "root": null}],
    }});
    let listing = projects::listing(&bytes(&listing)).expect("a sample project list");
    let mut models = json!({"result": {"catalog_version": "41", "runner_module": "broca", "models": [
        {"provider": "anthropic", "model": "claude-opus-4-7", "service_tiers": ["standard"],
         "billing": "subscription"},
    ]}});
    if let Some(reason) = reason {
        models["result"]["models"] = json!([]);
        models["result"]["empty"] = json!({"reason": reason});
        if reason == "keys_withheld" {
            models["result"]["empty"]["categories"] = json!(["llm-gateway"]);
        }
    }
    let models = choices_reply(Ok(bytes(&models))).expect("a sample model list");
    forms::scene(s, id, &route, &listing, models);
}

/// Shows the chat of session `id` on computer `owner` in the picture's
/// window.
pub(crate) fn open(s: &mut App, owner: &str, id: &str) {
    let window = s.windows.first_id();
    let row = RowKey {
        owner: OwnerKey::new(owner),
        id: id.to_owned(),
    };
    super::select(s, window, &row);
    area::open_chat(s, window, &row);
    super::proof::learn(s, window);
    super::look::refresh(s);
}
