//! The email rule form's offer, read through the app's own driver. This
//! computer and a paired one are recorders standing in for their daemons
//! (`fake::Recorder`), each answering the pinned sender discovery
//! (`fixtures/email-send-v1.2/calls.json`) and a connections overview, and
//! each following its own `connections.watch`, whose frames a test sends.

use std::sync::Arc;
use std::time::Duration;

use alfonso_core::panes::email_rule::{Choice, Field, Form, Shown as Words};
use alfonso_core::wire::conn::{PairedError, PairedFailure};
use alfonso_core::wire::{Link, Op};
use cortexkit_agent_identity::FleetAgentIdentity;
use rune::Runtime;
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

use super::*;
use crate::screen_tests::window_of;
use crate::source::connection::testing::LinkControl;
use crate::source::reach::fake::Recorder;
use crate::state::App;

mod presses;
mod saves;

/// This computer, as the directory names it.
pub(crate) const HERE: &str = "abcdefabcdefabcdefabcdefabcdef01";
pub(crate) const WORKSHOP: &str = "workshop-fingerprint";
pub(crate) const WORKSHOP_BOX: &str = "0123456789abcdef0123456789abcdef";
const SHED: &str = "shed-fingerprint";
const SHED_BOX: &str = "fedcba9876543210fedcba9876543210";
pub(crate) const SENDERS: &str = "connections.email_senders";
pub(crate) const OVERVIEW: &str = "connections.overview";
pub(crate) const WATCH: &str = "connections.watch";
/// A head held on this computer.
pub(crate) const ADA: &str = "agent-ada";
/// A workspace head held on the workshop.
const LIN: &str = "agent-lin";
/// Every email operation a paired computer can share.
const EMAIL: [Op; 6] = [
    Op::ConnectionsEmailSenders,
    Op::ConnectionsOverview,
    Op::ConnectionsWatch,
    Op::ConnectionRuleAdd,
    Op::PermissionsList,
    Op::PermissionsRevoke,
];

pub(crate) fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

/// The pinned unscoped discovery: its request and its bare reply.
fn discovery() -> Value {
    let calls: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/email-send-v1.2/calls.json"
    ))
    .unwrap();
    calls["discovery"].clone()
}

/// One available Gmail sender, as discovery lists it.
pub(crate) fn sender(connection: &str, address: &str) -> Value {
    json!({
        "service": "Gmail",
        "available": true,
        "connection_id": connection,
        "credential_id": format!("credential-{connection}"),
        "account_id": format!("account-{connection}"),
        "address": address,
    })
}

pub(crate) fn senders(rows: &[Value]) -> Vec<u8> {
    bytes(&json!({ "senders": rows }))
}

/// A complete overview naming each `(connection, credential, name)`.
fn overview(rows: &[(&str, &str, &str)]) -> Vec<u8> {
    let connections: Vec<Value> = rows
        .iter()
        .map(|(id, credential, name)| {
            json!({
                "connection_id": id,
                "credential": credential,
                "name": name,
                "state": "active",
            })
        })
        .collect();
    bytes(&json!({"digest": "d", "connections": connections, "bots": [], "search": []}))
}

/// One frame of `connections.watch`, naming `digest`.
pub(crate) fn frame(digest: &str) -> Vec<u8> {
    bytes(&json!({ "digest": digest }))
}

fn identity(id: &str, name: &str, role: &str) -> FleetAgentIdentity {
    serde_json::from_value(json!({
        "agentId": id, "displayName": name, "tag": "", "labels": [], "role": role,
    }))
    .unwrap()
}

/// The place that says `machine` holds the Fonso `agent`: this computer
/// when it is [`HERE`], or a paired one.
pub(crate) fn place(agent: &str, machine: &str) -> alfonso_core::model::Place {
    let status = if machine == HERE {
        "held_here"
    } else {
        "held_elsewhere"
    };
    serde_json::from_value(json!({
        "agent_id": agent, "status": status, "holder_box": machine, "stale": false,
    }))
    .unwrap()
}

/// The window, with this computer's recorder and its link's control.
pub(crate) struct Rig {
    pub(crate) rt: Box<Runtime<App>>,
    pub(crate) here: Arc<Recorder>,
    _link: LinkControl,
}

/// A paired computer: its pairing's fingerprint, its box id and its link.
pub(crate) type Paired<'a> = (&'a str, &'a str, &'a Arc<Recorder>);

fn pair(s: &mut App, computers: &[Paired<'_>]) {
    let entries: Vec<(&str, &str)> = computers
        .iter()
        .map(|(fingerprint, machine, _)| (*fingerprint, *machine))
        .collect();
    let links = computers
        .iter()
        .map(|(fingerprint, _, link)| ((*fingerprint).to_owned(), Some(link.link())));
    s.data.links.stand_in(&entries, links);
}

/// A live window paired with `computers`, whose directory names this
/// computer [`HERE`] and names the shed "Shed". Ada, a head, lives here;
/// Lin, a workspace head, on the workshop.
pub(crate) fn rig(here: Arc<Recorder>, computers: &[Paired<'_>]) -> Rig {
    let mut rt = Box::new(window_of((900., 700.)));
    let (live, link) = LinkControl::start();
    live.stand_in_here(here.conn("this-computer"));
    let computers: Vec<(String, String, Arc<Recorder>)> = computers
        .iter()
        .map(|(fingerprint, machine, link)| {
            ((*fingerprint).into(), (*machine).into(), (*link).clone())
        })
        .collect();
    rt.update(move |s, _| {
        let borrowed: Vec<Paired<'_>> = computers
            .iter()
            .map(|(fingerprint, machine, link)| (fingerprint.as_str(), machine.as_str(), link))
            .collect();
        pair(s, &borrowed);
        s.model.source = alfonso_core::model::Source::Live;
        Shown::quiet(&mut s.data.project_computers).calls = Some(Arc::new(|_| {
            Ok(bytes(&json!({"result": {
                "generation": 1,
                "projects": [],
                "workspaces": [{
                    "workspaceId": "w1",
                    "computers": [{"machine": SHED_BOX, "name": "Shed"}],
                }],
                "thisComputer": HERE,
            }})))
        }));
        s.data.fleet.replace(vec![
            identity(ADA, "Ada", "head"),
            identity(LIN, "Lin", "workspace_head"),
        ]);
        s.data.apply_places(
            vec![(ADA.into(), String::new()), (LIN.into(), String::new())],
            Some(vec![place(ADA, HERE), place(LIN, WORKSHOP_BOX)]),
        );
        // The workshop goes by its name in the paired inventory; this
        // computer has none there, so it is just This computer.
        let inventory = alfonso_core::wire::computers::inventory(&bytes(&json!({
            "self": {"fingerprint": "this-computer"},
            "devices": [{
                "fingerprint": WORKSHOP, "device_class": "computer",
                "tunnel": "established", "name": "Workshop",
            }],
        })))
        .unwrap()
        .0;
        Shown::quiet(&mut s.data.computers).inventory = Some(inventory);
        *s.live = Some(live);
    });
    link.attempt()
        .send(Link::Connected {
            modules: 4,
            ready: 4,
        })
        .unwrap();
    link.wait_for_wake();
    rt.frame(0.);
    Rig {
        rt,
        here,
        _link: link,
    }
}

/// A recorder answering the pinned discovery and an overview naming its
/// connection, whose watch's frames the returned sender delivers.
pub(crate) fn computer() -> (Arc<Recorder>, UnboundedSender<Vec<u8>>) {
    let recorder = Recorder::new();
    recorder.reply(SENDERS, bytes(&discovery()["reply"])).reply(
        OVERVIEW,
        overview(&[("gmail-work", "oauth:google-workspace", "Work mail")]),
    );
    let frames = recorder.live_events(WATCH);
    (recorder, frames)
}

/// The paired workshop, sharing every email operation, with its frames.
pub(crate) fn workshop() -> (Arc<Recorder>, UnboundedSender<Vec<u8>>) {
    let (recorder, frames) = computer();
    recorder.offer(&EMAIL);
    (recorder, frames)
}

/// The first opening of the email rule form in the rig's window.
fn opening(s: &App) -> Opening {
    Opening {
        window: s.windows.first_id(),
        opening: 1,
    }
}

/// Puts `module` behind the two calls a save makes on this computer, and
/// has the module catalog name the rules module a save's route is pinned
/// to: the one running on daemon connection `epoch` as spawn `spawn`. For
/// a test outside this module.
pub(crate) fn stand_in_rules(s: &mut App, module: StandIn, epoch: u64, spawn: u64) {
    s.data.permission_reads.offers.saves.stand_in = Some(module);
    crate::source::module_catalog::tests::publish_rules_pin_for_test(&mut s.data, epoch, spawn);
}

/// Has the module catalog name the rules module anew: the one running on
/// daemon connection `epoch` as spawn `spawn`, as after it restarted. For a
/// test outside this module.
pub(crate) fn republish_rules(s: &mut App, epoch: u64, spawn: u64) {
    crate::source::module_catalog::tests::publish_rules_pin_for_test(&mut s.data, epoch, spawn);
}

/// How many saves were handed to their request call, and how many haven't
/// been answered or stopped yet. For a test outside this module.
pub(crate) fn saves_of(s: &App) -> (usize, usize) {
    let saves = &s.data.permission_reads.offers.saves;
    (saves.handed(), saves.outstanding())
}

impl Rig {
    /// Draws frames until `ready` holds, for at most ten seconds: the reads
    /// run on the connection's own threads.
    pub(crate) fn until(&mut self, what: &str, ready: impl Fn(&App) -> bool) {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            self.rt.frame(0.);
            if ready(&self.rt.state) {
                return;
            }
            assert!(std::time::Instant::now() < deadline, "never saw {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Draws frames for a while, so a read that would go has gone.
    pub(crate) fn idle(&mut self) {
        for _ in 0..30 {
            self.rt.frame(0.);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn pair(&mut self, computers: &[Paired<'_>]) {
        let computers: Vec<(String, String, Arc<Recorder>)> = computers
            .iter()
            .map(|(fingerprint, machine, link)| {
                ((*fingerprint).into(), (*machine).into(), (*link).clone())
            })
            .collect();
        self.rt.update(move |s, _| {
            let borrowed: Vec<Paired<'_>> = computers
                .iter()
                .map(|(fingerprint, machine, link)| (fingerprint.as_str(), machine.as_str(), link))
                .collect();
            pair(s, &borrowed);
        });
    }

    /// The form opens and chooses `machine`.
    fn choose(&mut self, machine: &str) {
        let machine = machine.to_owned();
        self.rt.update(move |s, _| {
            let opening = opening(s);
            s.data.open_email_offer(opening);
            assert!(s.data.choose_email_computer(opening, Some(&machine)));
        });
    }

    fn offer(&self) -> Offer {
        self.rt.state.data.email_offer()
    }

    fn usable(&self, machine: &str) -> bool {
        self.rt.state.data.email_senders_usable(machine)
    }

    /// The senders the offer shows for `machine`.
    fn senders(&self, machine: &str) -> Senders {
        computer_in(&self.offer(), machine).methods[0]
            .senders
            .clone()
    }

    /// Waits until `machine`'s senders can be relied on.
    pub(crate) fn ready(&mut self, machine: &str) {
        let machine = machine.to_owned();
        self.until("senders a press may rely on", move |s| {
            s.data.email_senders_usable(&machine)
        });
    }

    /// This computer's connection drops, as the connection driver says.
    pub(crate) fn drop_connection(&mut self) {
        self.rt.update(|s, _| {
            let dropped = subc_client_rs::ConnectionState::Dropped;
            super::super::connection_changed(&mut s.data, &dropped);
        });
    }

    /// This computer's connection works again, a new one.
    pub(crate) fn connect_again(&mut self) {
        self.rt.update(|s, _| {
            let connected = subc_client_rs::ConnectionState::Restored { epoch: 2 };
            super::super::connection_changed(&mut s.data, &connected);
        });
    }
}

/// The senders the offer shows for `machine` in `s`, once the directory
/// has named this computer and the offer lists `machine`.
fn senders_in(s: &App, machine: &str) -> Option<Senders> {
    s.data
        .email_offer()
        .computers
        .iter()
        .find(|computer| computer.machine_id == machine)
        .map(|computer| computer.methods[0].senders.clone())
}

fn computer_in<'o>(offer: &'o Offer, machine: &str) -> &'o Computer {
    offer
        .computers
        .iter()
        .find(|computer| computer.machine_id == machine)
        .unwrap_or_else(|| panic!("the offer lists {machine}"))
}

/// How many times `recorder` was asked `method`.
fn asked(recorder: &Recorder, method: &str) -> usize {
    recorder
        .asked()
        .into_iter()
        .filter(|asked| asked.method == method)
        .count()
}

/// How many `connections.watch` subscriptions `recorder` was asked for.
fn watches(recorder: &Recorder) -> usize {
    recorder
        .asked()
        .into_iter()
        .filter(|asked| asked.watch && asked.method == WATCH)
        .count()
}

/// The row of `field`'s menu drawn as `words`.
fn row(form: &Form, field: Field, words: &str) -> Choice {
    form.choices(field)
        .into_iter()
        .find(|choice| choice.shown.words == words)
        .unwrap_or_else(|| panic!("{field:?} offers {words}"))
}

/// The form over `offer` with Ada, `computer`, Gmail, the address `from`
/// and Anyone chosen.
fn form(offer: Offer, computer: &str, from: &str) -> Form {
    let mut form = Form::new(offer);
    for (field, words) in [
        (Field::Fonso, "Ada"),
        (Field::Computer, computer),
        (Field::Method, "Gmail"),
        (Field::From, from),
        (Field::To, "Anyone"),
    ] {
        assert!(
            form.pick(&row(&form, field, words)),
            "{field:?} takes {words}"
        );
    }
    form
}

/// The words of every row `form` draws for `field`.
fn words(form: &Form, field: Field) -> Vec<Words> {
    form.choices(field)
        .into_iter()
        .map(|choice| choice.shown)
        .collect()
}

/// Only the fleet's heads and workspace heads whose place says, by machine
/// id, which of these computers holds them are offered: a hire, a role this
/// app doesn't know, a stale claim, an unclaimed Fonso and one held by a
/// computer the app can't tell apart are not. The computers are this one by
/// its Computers name, the workshop by its paired inventory name, the shed
/// by the one name the directory gives it, and none of them with the
/// Projects place's added ID prefixes.
#[test]
fn the_offer_lists_verified_heads_and_computers_by_their_own_names() {
    let (here, _frames) = computer();
    let (workshop, _workshop_frames) = workshop();
    let shed = Recorder::new();
    let mut rig = rig(
        here,
        &[(WORKSHOP, WORKSHOP_BOX, &workshop), (SHED, SHED_BOX, &shed)],
    );
    rig.rt.update(|s, _| {
        let mut fleet = vec![
            identity(ADA, "Ada", "head"),
            identity(LIN, "Lin", "workspace_head"),
            identity("agent-hiree", "Hugo", "hiree"),
            identity("agent-stale", "Sol", "head"),
            identity("agent-free", "Una", "head"),
            identity("agent-far", "Fay", "head"),
            identity("agent-gone", "Gus", "head"),
        ];
        fleet.push(
            serde_json::from_value(json!({
                "agentId": "agent-new", "displayName": "Nia", "tag": "", "labels": [],
                "role": "a_role_from_tomorrow",
            }))
            .unwrap(),
        );
        fleet.push(identity("agent-helper", "Hal", "assistant"));
        s.data.fleet.replace(fleet);
        let mut stale = place("agent-stale", HERE);
        stale.stale = true;
        let mut free = place("agent-free", HERE);
        free.status = "unclaimed".into();
        let rows = vec![
            place("agent-hiree", HERE),
            stale,
            free,
            place("agent-far", "99999999999999999999999999999999"),
            place("agent-new", HERE),
            place("agent-helper", HERE),
        ];
        let asked = rows
            .iter()
            .map(|row| (row.agent_id.clone(), String::new()))
            .collect();
        s.data.apply_places(asked, Some(rows));
        let inventory = alfonso_core::wire::computers::inventory(&bytes(&json!({
            "self": {"fingerprint": "this-computer", "account_name": "Studio"},
            "devices": [{
                "fingerprint": WORKSHOP, "device_class": "computer",
                "tunnel": "established", "name": " Workshop ",
            }],
        })))
        .unwrap()
        .0;
        Shown::quiet(&mut s.data.computers).inventory = Some(inventory);
        s.data.open_email_offer(opening(s));
    });
    rig.until("the directory naming this computer", |s| {
        !s.data.email_offer().computers.is_empty()
    });
    let offer = rig.offer();
    let fonsos: Vec<(&str, &str)> = offer
        .fonsos
        .iter()
        .map(|fonso| (fonso.agent_id.as_str(), fonso.name.as_str()))
        .collect();
    assert_eq!(fonsos, [(ADA, "Ada"), (LIN, "Lin")]);
    let computers: Vec<(&str, bool, Option<&str>)> = offer
        .computers
        .iter()
        .map(|computer| {
            (
                computer.machine_id.as_str(),
                computer.here,
                computer.name.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        computers,
        [
            (HERE, true, Some("Studio")),
            (WORKSHOP_BOX, false, Some("Workshop")),
            (SHED_BOX, false, Some("Shed")),
        ]
    );
    let form = Form::new(offer.clone());
    let menu: Vec<String> = words(&form, Field::Computer)
        .into_iter()
        .map(|shown| {
            assert_eq!(shown.line, None, "no name is shared, so no ID is drawn");
            shown.words
        })
        .collect();
    assert_eq!(menu, ["Studio \u{b7} This computer", "Workshop", "Shed"]);
    // This computer and the workshop share every operation saving takes;
    // the shed shares none, so its row can't be chosen.
    rig.until("the workshop's offers", |s| {
        s.data
            .email_offer()
            .computers
            .iter()
            .any(|computer| computer.machine_id == WORKSHOP_BOX && computer.can_save)
    });
    let form = Form::new(rig.offer());
    let enabled: Vec<bool> = form
        .choices(Field::Computer)
        .iter()
        .map(|choice| choice.enabled)
        .collect();
    assert_eq!(enabled, [true, true, false]);
    // Every computer offers Gmail, and nothing is read for one no form
    // chose.
    for computer in &rig.offer().computers {
        assert_eq!(computer.methods.len(), 1);
        assert_eq!(computer.methods[0].kind, MethodKind::Gmail);
        assert!(computer.methods[0].senders.is_pending());
    }
    assert_eq!(asked(&rig.here, SENDERS), 0);
    assert_eq!(asked(&workshop, SENDERS), 0);
}

/// Names that read alike, trimmed and regardless of case, across this
/// computer and every paired one, are told apart by the start of each
/// computer's machine ID drawn under the name, as is a paired computer
/// with no name at all. The names drawn are the computers' own, never the
/// labels the Projects place makes of them.
#[test]
fn computers_that_read_alike_are_told_apart_by_their_ids() {
    const BARN: &str = "barn-fingerprint";
    const BARN_BOX: &str = "b4e00000000000000000000000000000";
    let (here, _frames) = computer();
    let (workshop, _workshop_frames) = workshop();
    let (shed, barn) = (Recorder::new(), Recorder::new());
    let mut rig = rig(
        here,
        &[
            (WORKSHOP, WORKSHOP_BOX, &workshop),
            (SHED, SHED_BOX, &shed),
            (BARN, BARN_BOX, &barn),
        ],
    );
    rig.rt.update(|s, _| {
        let inventory = alfonso_core::wire::computers::inventory(&bytes(&json!({
            "self": {"fingerprint": "this-computer", "account_name": "Studio"},
            "devices": [{
                "fingerprint": WORKSHOP, "device_class": "computer",
                "tunnel": "established", "name": " studio ",
            }],
        })))
        .unwrap()
        .0;
        Shown::quiet(&mut s.data.computers).inventory = Some(inventory);
        s.data.open_email_offer(opening(s));
    });
    rig.until("every computer", |s| {
        s.data.email_offer().computers.len() == 4
    });
    let rows: Vec<(String, Option<String>)> = words(&Form::new(rig.offer()), Field::Computer)
        .into_iter()
        .map(|shown| (shown.words, shown.line))
        .collect();
    let line = |id: &str| Some(format!("Computer ID: {id}"));
    assert_eq!(
        rows,
        [
            ("Studio \u{b7} This computer".into(), line("abcdefab")),
            ("studio".into(), line("01234567")),
            ("Shed".into(), None),
            ("Another computer".into(), line("b4e00000")),
        ]
    );
}

/// Choosing this computer opens its watch, and only the watch's first
/// frame has the senders read, with the pinned empty request, beside the
/// overview. Before then the offer is pending, never empty. The senders
/// can be relied on once that read answers, and each later frame reads
/// them again, over the same connection; nothing is read from the paired
/// computer.
#[test]
fn a_chosen_computer_is_read_after_its_watch_opens_and_again_at_each_change() {
    let (here, frames) = computer();
    let (workshop, _workshop_frames) = workshop();
    let mut rig = rig(here, &[(WORKSHOP, WORKSHOP_BOX, &workshop)]);
    rig.choose(HERE);
    let here = rig.here.clone();
    rig.until("the watch opening", move |_| here.watching() == 1);
    rig.idle();
    assert_eq!(
        asked(&rig.here, SENDERS),
        0,
        "nothing is read before a frame"
    );
    assert!(rig.senders(HERE).is_pending());
    assert!(!rig.usable(HERE));
    let watches: Vec<Value> = rig
        .here
        .asked()
        .into_iter()
        .filter(|asked| asked.watch && asked.method == WATCH)
        .map(|asked| asked.params)
        .collect();
    assert_eq!(watches, [json!({"digest": ""})]);

    frames.send(frame("first")).unwrap();
    rig.ready(HERE);
    let reads: Vec<Value> = rig
        .here
        .asked()
        .into_iter()
        .filter(|asked| asked.method == SENDERS)
        .map(|asked| json!({"method": asked.method, "params": asked.params}))
        .collect();
    assert_eq!(reads, [discovery()["request"].clone()]);
    assert_eq!(asked(&rig.here, OVERVIEW), 1);
    let list = rig.senders(HERE);
    let list = list.list().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].address(), "fixture@example.test");
    assert_eq!(list[0].name.as_deref(), Some("Work mail"));

    for (at, digest) in ["second", "third"].into_iter().enumerate() {
        frames.send(frame(digest)).unwrap();
        let here = rig.here.clone();
        rig.until("a read for the change", move |_| {
            asked(&here, SENDERS) == at + 2 && asked(&here, OVERVIEW) == at + 2
        });
    }
    rig.idle();
    assert_eq!(asked(&rig.here, SENDERS), 3);
    for method in [SENDERS, OVERVIEW, WATCH] {
        assert_eq!(asked(&workshop, method), 0, "the workshop isn't asked");
    }
    assert!(rig.here.asked().iter().all(|asked| !asked.write));
}

/// A paired computer is followed over its own link, through the email
/// operations its catalog shares, and this computer is asked nothing.
#[test]
fn a_chosen_paired_computer_is_followed_over_its_own_link() {
    let (here, _frames) = computer();
    let (workshop, frames) = workshop();
    let mut rig = rig(here, &[(WORKSHOP, WORKSHOP_BOX, &workshop)]);
    rig.choose(WORKSHOP_BOX);
    let watching = workshop.clone();
    rig.until("the workshop's watch", move |_| watching.watching() == 1);
    frames.send(frame("first")).unwrap();
    rig.ready(WORKSHOP_BOX);
    let read: Vec<Value> = workshop
        .asked()
        .into_iter()
        .filter(|asked| asked.method == SENDERS)
        .map(|asked| asked.params)
        .collect();
    assert_eq!(read, [json!({})]);
    assert_eq!(
        rig.senders(WORKSHOP_BOX).list().unwrap()[0].address(),
        "fixture@example.test"
    );
    frames.send(frame("second")).unwrap();
    let asked_twice = workshop.clone();
    rig.until("a read for the change", move |_| {
        asked(&asked_twice, SENDERS) == 2
    });
    assert!(
        rig.here
            .asked()
            .iter()
            .all(|asked| asked.method != SENDERS && asked.method != WATCH),
        "this computer is asked nothing about the workshop's senders"
    );
}

/// Pending, failed and empty are three different answers, and none of
/// them offers a From row or a sentence: a watch that never opens is the
/// failed read, and a read that found no sender is an empty one.
#[test]
fn pending_failed_and_empty_offers_are_told_apart_and_offer_no_address() {
    // This computer's daemon refuses the watch: nothing is ever read.
    let here = Recorder::new();
    here.reply(SENDERS, bytes(&discovery()["reply"]));
    let (workshop, frames) = workshop();
    workshop.replace_reply_when(SENDERS, json!({}), &senders(&[]));
    let mut rig = rig(here, &[(WORKSHOP, WORKSHOP_BOX, &workshop)]);
    rig.choose(HERE);
    rig.until("the failed watch", |s| {
        senders_in(s, HERE).is_some_and(|senders| senders.is_invalid())
    });
    assert_eq!(asked(&rig.here, SENDERS), 0);
    assert!(!rig.usable(HERE));
    let failed = form_without_from(rig.offer(), "This computer");
    assert!(failed.choices(Field::From).is_empty());
    assert_eq!(failed.summary(""), None);

    rig.choose(WORKSHOP_BOX);
    let opened = workshop.clone();
    rig.until("the workshop's watch", move |_| opened.watching() == 1);
    assert!(rig.senders(WORKSHOP_BOX).is_pending());
    let pending = form_without_from(rig.offer(), "Workshop");
    assert!(pending.choices(Field::From).is_empty());
    assert_eq!(pending.summary(""), None);

    frames.send(frame("first")).unwrap();
    rig.ready(WORKSHOP_BOX);
    let empty = rig.senders(WORKSHOP_BOX);
    assert_eq!(
        empty.list(),
        Some(&[][..]),
        "an empty read, not a failed one"
    );
    let empty = form_without_from(rig.offer(), "Workshop");
    assert!(empty.choices(Field::From).is_empty());
    assert_eq!(empty.summary(""), None);
}

/// The form over `offer` with every field but From chosen.
fn form_without_from(offer: Offer, computer: &str) -> Form {
    let mut form = Form::new(offer);
    for (field, words) in [
        (Field::Fonso, "Ada"),
        (Field::Computer, computer),
        (Field::Method, "Gmail"),
        (Field::To, "Anyone"),
    ] {
        assert!(form.pick(&row(&form, field, words)));
    }
    form
}

/// An overview row that contradicts a sender's credential makes the whole
/// offer a failed one. An overview row about another connection that
/// can't be read only takes the names away, and a failed overview gives
/// no names either: the senders still stand.
#[test]
fn an_overview_conflict_fails_the_offer_and_an_unreadable_row_only_removes_names() {
    let (here, frames) = computer();
    let named = overview(&[("gmail-work", "oauth:google-workspace", "Work mail")]);
    here.replace_reply_when(
        OVERVIEW,
        json!({}),
        &overview(&[("gmail-work", "oauth:another-credential", "Work mail")]),
    );
    let mut rig = rig(here, &[]);
    rig.choose(HERE);
    let watching = rig.here.clone();
    rig.until("the watch", move |_| watching.watching() == 1);
    frames.send(frame("first")).unwrap();
    rig.until("the conflict", |s| {
        senders_in(s, HERE).is_some_and(|senders| senders.is_invalid())
    });
    assert!(!rig.usable(HERE));

    let name = |s: &App| senders_in(s, HERE)?.list().map(|list| list[0].name.clone());
    rig.here.replace_reply_when(OVERVIEW, json!({}), &named);
    frames.send(frame("second")).unwrap();
    rig.until("the name", move |s| {
        name(s) == Some(Some("Work mail".into()))
    });
    assert!(rig.usable(HERE));

    // The connection is named as before, but a row about another one is
    // unreadable: the overview is incomplete, and only the name goes.
    let unreadable = bytes(&json!({
        "digest": "d",
        "connections": [
            {"connection_id": "gmail-work", "credential": "oauth:google-workspace",
             "name": "Work mail", "state": "active"},
            {"connection_id": "other", "credential": "c", "name": 42, "state": "active"},
        ],
        "bots": [], "search": [],
    }));
    rig.here
        .replace_reply_when(OVERVIEW, json!({}), &unreadable);
    frames.send(frame("third")).unwrap();
    rig.until("the name going", move |s| name(s) == Some(None));
    assert!(rig.usable(HERE));

    // A failed overview names nothing either.
    rig.here.replace_reply_when(OVERVIEW, json!({}), &named);
    frames.send(frame("fourth")).unwrap();
    rig.until("the name again", move |s| {
        name(s) == Some(Some("Work mail".into()))
    });
    rig.here.replace_answer(
        OVERVIEW,
        json!({}),
        Err(PairedError::Failed(PairedFailure::CannotBeReached)),
    );
    frames.send(frame("fifth")).unwrap();
    rig.until("the name going again", move |s| name(s) == Some(None));
    assert!(rig.usable(HERE));
}

/// An overview that answers after a newer read began counts for nothing,
/// even with a conflict in it: only the newest read is taken in.
#[test]
fn a_late_overview_from_an_earlier_read_is_ignored() {
    let (here, frames) = computer();
    here.replace_reply_when(
        OVERVIEW,
        json!({}),
        &overview(&[("gmail-work", "oauth:another-credential", "Old")]),
    );
    let late = here.pause_reply(OVERVIEW);
    let mut rig = rig(here, &[]);
    rig.choose(HERE);
    let watching = rig.here.clone();
    rig.until("the watch", move |_| watching.watching() == 1);
    frames.send(frame("first")).unwrap();
    let first = rig.here.clone();
    rig.until("the first read", move |_| asked(&first, OVERVIEW) == 1);
    rig.here.replace_reply_when(
        OVERVIEW,
        json!({}),
        &overview(&[("gmail-work", "oauth:google-workspace", "Work mail")]),
    );
    frames.send(frame("second")).unwrap();
    rig.ready(HERE);
    late.send(()).unwrap();
    rig.idle();
    assert!(
        rig.usable(HERE),
        "the earlier conflict came too late to count"
    );
    assert_eq!(
        rig.senders(HERE).list().unwrap()[0].name.as_deref(),
        Some("Work mail")
    );
}

/// A watch that ends leaves the senders read under it in the form, but no
/// press can rely on them until a new watch opens and a read under it
/// answers. The watch opens again over the same connection.
#[test]
fn a_watch_that_ends_holds_the_senders_back_until_a_new_one_reads_them() {
    let (here, frames) = computer();
    let next = here.next_live_events(WATCH);
    let mut rig = rig(here, &[]);
    rig.choose(HERE);
    let watching = rig.here.clone();
    rig.until("the watch", move |_| watching.watching() == 1);
    frames.send(frame("first")).unwrap();
    rig.ready(HERE);
    let before = rig.senders(HERE);
    drop(frames);
    rig.until("the end of the watch", |s| {
        !s.data.email_senders_usable(HERE)
    });
    assert_eq!(rig.senders(HERE), before, "the senders stay drawn");
    let reopened = rig.here.clone();
    rig.until("a new watch", move |_| watches(&reopened) == 2);
    assert!(!rig.usable(HERE), "a new watch alone isn't enough");
    next.send(frame("again")).unwrap();
    rig.ready(HERE);
    assert_eq!(asked(&rig.here, SENDERS), 2);
}

/// A new connection to this computer starts it over from nothing: the
/// senders are pending, so the form clears From, and they are read again
/// over the new connection once its watch opens.
#[test]
fn a_new_connection_to_this_computer_reads_its_senders_anew() {
    let (here, frames) = computer();
    let next = here.next_live_events(WATCH);
    let mut rig = rig(here, &[]);
    rig.choose(HERE);
    let watching = rig.here.clone();
    rig.until("the watch", move |_| watching.watching() == 1);
    frames.send(frame("first")).unwrap();
    rig.ready(HERE);
    let mut chosen = form(rig.offer(), "This computer", "fixture@example.test");
    assert!(chosen.review("").is_some());

    rig.drop_connection();
    rig.idle();
    assert!(rig.senders(HERE).is_pending());
    assert!(!rig.usable(HERE));
    chosen.refresh(rig.offer());
    assert_eq!(chosen.shown(Field::From), None, "From is chosen again");
    assert!(
        chosen.shown(Field::Computer).is_some(),
        "the computer stays chosen"
    );
    assert!(chosen.shown(Field::Method).is_some(), "so does Gmail");
    rig.connect_again();
    let reopened = rig.here.clone();
    rig.until("a watch over the new connection", move |_| {
        watches(&reopened) == 2
    });
    next.send(frame("again")).unwrap();
    rig.ready(HERE);
    assert_eq!(asked(&rig.here, SENDERS), 2);
}

/// A paired computer that stops sharing an operation saving takes can't be
/// chosen anew, keeps its place as the chosen computer but offers no
/// address, and is read anew once it shares it again: the form chooses
/// From again over that read. One that can no longer be told apart leaves
/// the offer, and the form's computer with it.
#[test]
fn a_withdrawn_offer_or_a_lost_identity_starts_the_paired_computer_over() {
    let (here, _frames) = computer();
    let (workshop, frames) = workshop();
    let next = workshop.next_live_events(WATCH);
    let mut rig = rig(here, &[(WORKSHOP, WORKSHOP_BOX, &workshop)]);
    rig.choose(WORKSHOP_BOX);
    let watching = workshop.clone();
    rig.until("the workshop's watch", move |_| watching.watching() == 1);
    frames.send(frame("first")).unwrap();
    rig.ready(WORKSHOP_BOX);
    let mut chosen = form(rig.offer(), "Workshop", "fixture@example.test");

    workshop.offer(&[
        Op::ConnectionsEmailSenders,
        Op::ConnectionsOverview,
        Op::ConnectionsWatch,
        Op::PermissionsList,
        Op::PermissionsRevoke,
    ]);
    rig.until("the withdrawn save", |s| {
        s.data
            .email_offer()
            .computers
            .iter()
            .any(|computer| computer.machine_id == WORKSHOP_BOX && !computer.can_save)
    });
    rig.idle();
    assert!(!rig.usable(WORKSHOP_BOX));
    assert!(rig.senders(WORKSHOP_BOX).is_pending());
    chosen.refresh(rig.offer());
    assert!(chosen.shown(Field::Computer).is_some());
    assert!(chosen.shown(Field::Method).is_some());
    assert_eq!(chosen.shown(Field::From), None);
    assert!(chosen.choices(Field::From).is_empty());

    workshop.offer(&EMAIL);
    let reopened = workshop.clone();
    rig.until("a new watch", move |_| watches(&reopened) == 2);
    next.send(frame("again")).unwrap();
    rig.ready(WORKSHOP_BOX);
    chosen.refresh(rig.offer());
    assert_eq!(chosen.shown(Field::From), None, "a new review is needed");
    assert!(chosen.pick(&row(&chosen, Field::From, "fixture@example.test")));
    assert!(chosen.review("").is_some());

    rig.pair(&[]);
    rig.until("the workshop leaving the offer", |s| {
        s.data.email_offer().computers.len() == 1
    });
    chosen.refresh(rig.offer());
    assert_eq!(chosen.shown(Field::Computer), None);
    assert!(!rig.usable(WORKSHOP_BOX));
}

/// A form that closes stops following its computer, and a reply still on
/// its way then lands on nothing.
#[test]
fn a_closed_form_lets_its_computer_go() {
    let (here, frames) = computer();
    let mut rig = rig(here, &[]);
    rig.choose(HERE);
    let watching = rig.here.clone();
    rig.until("the watch", move |_| watching.watching() == 1);
    let held = rig.here.pause_reply(SENDERS);
    frames.send(frame("first")).unwrap();
    let reading = rig.here.clone();
    rig.until("the read", move |_| asked(&reading, SENDERS) == 1);
    rig.rt.update(|s, _| {
        let opening = opening(s);
        s.data.forget_email_opening(opening);
    });
    let closed = rig.here.clone();
    rig.until("the watch ending", move |_| closed.watching() == 0);
    held.send(()).unwrap();
    rig.idle();
    assert!(rig.senders(HERE).is_pending());
    assert!(!rig.rt.state.data.permission_reads.offers.wanted());
}
