//! The Sessions list's shared pass in the real app: its poll, its windows
//! and its connection runtime, with recording links standing in for the
//! paired computers and, where this computer's own link matters, a stand-in
//! daemon a real client connects to. Each test counts the quick-session
//! requests every link carried.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use alfonso_core::panes::quick_sessions::RowKey;
use alfonso_core::wire::conn::PairedLink;
use rune::Runtime;
use serde_json::{Value, json};
use subc_client_rs::ConnectionState;

use super::recorders::{Recorder, Service, page, row};
use super::*;
use crate::source::connection;

mod accounts;
mod chats;
mod interactions;
mod links;
mod listing;
mod local;
mod proof;
mod windows;

/// This computer's id, as the directory gives it.
pub(crate) const HERE: &str = "11111111111111111111111111111111";
pub(crate) const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
pub(crate) const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
pub(crate) const C: &str = "cccccccccccccccccccccccccccccccc";

pub(crate) fn key(id: &str) -> OwnerKey {
    OwnerKey::new(id)
}

/// The directory reply naming this computer `id`.
fn directory(id: Option<&str>) -> Vec<u8> {
    serde_json::to_vec(&json!({"result": {
        "generation": 1,
        "projects": [],
        "workspaces": [],
        "thisComputer": id,
    }}))
    .unwrap()
}

/// The app with its connection runtime, recording links for its paired
/// computers, and the windows the test opens.
pub(crate) struct Rig {
    pub(crate) rt: Runtime<App>,
    /// The link each paired fingerprint has now, or `None` while it is
    /// still being made.
    links: BTreeMap<&'static str, Option<Arc<Recorder>>>,
    paired: Vec<(&'static str, Option<&'static str>)>,
    /// The id the test directory gives for this computer.
    here: Arc<std::sync::Mutex<Option<&'static str>>>,
    /// How many times the connection runtime woke the window.
    pub(crate) wakes: Arc<AtomicUsize>,
    /// This computer's stand-in daemon, when the test has one.
    pub(crate) service: Option<Service>,
}

impl Rig {
    /// The app with no paired computer, whose directory names this
    /// computer `HERE` once something asks for it, read over a test link
    /// that stands in for this computer's connection.
    pub(crate) fn new() -> Self {
        Self::sized((1200., 800.))
    }

    /// [`Rig::new`] in a window `size` points wide and high.
    pub(crate) fn sized(size: (f32, f32)) -> Self {
        let wakes = Arc::new(AtomicUsize::new(0));
        let counted = wakes.clone();
        let live = Live::for_avatar_benchmark(Arc::new(move || {
            counted.fetch_add(1, Ordering::SeqCst);
        }));
        let here = Arc::new(std::sync::Mutex::new(Some(HERE)));
        let answer = here.clone();
        let mut rt = crate::screen_tests::window_of(size);
        rt.update(|s, _| {
            Shown::quiet(&mut s.data.project_computers).calls =
                Some(Arc::new(move |_| Ok(directory(*answer.lock().unwrap()))));
            s.data.links.stand_in_entries(&[], []);
            *s.live = Some(live);
        });
        let mut rig = Self {
            rt,
            links: BTreeMap::new(),
            paired: Vec::new(),
            here,
            wakes,
            service: None,
        };
        rig.frames(2);
        rig
    }

    /// The app whose own connection reaches a stand-in daemon that names
    /// this computer `HERE`. The same client is this computer's connection
    /// for every reader, and the app is told of its epoch as the connection
    /// watch would tell it.
    pub(crate) fn with_service() -> Self {
        Self::with_service_sized((1200., 800.))
    }

    /// [`Rig::with_service`] in a window `size` points wide and high.
    pub(crate) fn with_service_sized(size: (f32, f32)) -> Self {
        Self::with_saved_drafts(size, None)
    }

    pub(crate) fn with_saved_drafts(size: (f32, f32), config: Option<&std::path::Path>) -> Self {
        let wakes = Arc::new(AtomicUsize::new(0));
        let counted = wakes.clone();
        let live = Live::for_avatar_benchmark(Arc::new(move || {
            counted.fetch_add(1, Ordering::SeqCst);
        }));
        let service = Service::start(live.runtime.handle(), HERE);
        let consumer = service.consumer.clone();
        live.stand_in_here(Conn::Here(consumer.clone()));
        assert!(live.consumer.set(consumer.clone()).is_ok());
        let epoch = consumer.current_epoch();
        live.queue_for_test(move |data| {
            connection::connection_changed(data, ConnectionState::Restored { epoch });
        });
        let mut rt = if let Some(config) = config {
            let config = config.to_owned();
            let options = crate::state::Options {
                sample: true,
                ..Default::default()
            };
            let _ = crate::state::OPTIONS.set(options.clone());
            crate::app()
                .init(move || App::with_config(options.clone(), Some(&config), false))
                .headless_runtime(size, rune::Env::new(false, 1.))
        } else {
            crate::screen_tests::window_of(size)
        };
        rt.update(|s, _| {
            s.data.links.stand_in_entries(&[], []);
            *s.live = Some(live);
        });
        let mut rig = Self {
            rt,
            links: BTreeMap::new(),
            paired: Vec::new(),
            here: Arc::new(std::sync::Mutex::new(Some(HERE))),
            wakes,
            service: Some(service),
        };
        rig.frames(2);
        rig
    }

    pub(crate) fn service(&self) -> &Service {
        self.service.as_ref().expect("a stand-in daemon")
    }

    /// Advertise a local operation through the same catalog reader as a live connection.
    pub(crate) fn advertise_local(&mut self, op: alfonso_core::wire::Op) {
        let epoch = self.service().consumer.current_epoch();
        let catalog = serde_json::from_value(json!({
            "generation": 1,
            "modules": [{
                "module_id": op.module(), "control_ops": [],
                "roles": [{
                    "role": "management_surface", "operations": [{"name": op.name(), "kind": "mutate"}],
                    "config_schema": {}, "observability": [], "identity_scope": [],
                }],
            }],
        })).unwrap();
        self.rt
            .update(move |s, _| readiness::observe_served(&mut s.data, epoch, &catalog));
    }

    /// Pairs `fingerprint` as computer `machine` over a new recording link.
    pub(crate) fn pair(
        &mut self,
        fingerprint: &'static str,
        machine: &'static str,
    ) -> Arc<Recorder> {
        let link = Recorder::new();
        self.paired.push((fingerprint, Some(machine)));
        self.links.insert(fingerprint, Some(link.clone()));
        self.publish();
        link
    }

    /// Replaces the account's whole paired inventory.
    pub(crate) fn inventory(&mut self, paired: &[(&'static str, Option<&'static str>)]) {
        self.paired = paired.to_vec();
        self.publish();
    }

    /// Gives `fingerprint` the link `link`, or none yet.
    pub(crate) fn link(&mut self, fingerprint: &'static str, link: Option<&Arc<Recorder>>) {
        self.links.insert(fingerprint, link.cloned());
        self.publish();
    }

    /// Hands the account's inventory and links to the app's lookup, as the
    /// account does between two polls.
    fn publish(&mut self) {
        let paired = self.paired.clone();
        let links: Vec<(String, Option<Arc<dyn PairedLink>>)> = self
            .links
            .iter()
            .map(|(fingerprint, link)| {
                ((*fingerprint).to_owned(), link.as_ref().map(Recorder::link))
            })
            .collect();
        self.rt
            .update(move |s, _| s.data.links.stand_in_entries(&paired, links));
    }

    /// The test directory names this computer `id` from its next read.
    pub(crate) fn directory_names(&self, id: Option<&'static str>) {
        *self.here.lock().unwrap() = id;
    }

    /// Sets whether window `number` shows the Sessions list without pressing
    /// the switch.
    pub(crate) fn show_sessions(&mut self, number: u64, shown: bool) {
        self.rt.update(|s, _| {
            let id = s.windows.numbered_id(number).expect("an open window");
            s.windows.get_mut(id).quick_sessions.sessions = shown;
        });
    }

    /// Lets this computer's stand-in daemon take quick-session interactions,
    /// as only a test can, once the pass has bound this computer to it.
    pub(crate) fn ready_here(&mut self) {
        self.until("this computer bound", |rig| {
            rig.host().binding(&key(HERE)).is_some()
        });
        let service = self.service.as_ref().expect("a stand-in daemon");
        self.rt.update(|s, _| {
            crate::source::programs::observe(
                &mut s.data,
                Some((service.consumer.current_epoch(), false)),
            );
            assert!(
                s.data
                    .quick_sessions
                    .register_recording(&key(HERE), super::recorders::StandIn::Local(service))
            );
        });
    }

    /// Lets paired computer `id`'s recording link take quick-session
    /// interactions, as only a test can, once the pass has bound `id` to it.
    pub(crate) fn ready_paired(&mut self, id: &'static str, recorder: &Arc<Recorder>) {
        self.until("the computer bound", |rig| {
            rig.host().binding(&key(id)).is_some()
        });
        self.rt.update(|s, _| {
            assert!(
                s.data
                    .quick_sessions
                    .register_recording(&key(id), super::recorders::StandIn::Paired(recorder))
            );
            catalog_of(s, id);
        });
    }

    /// [`Rig::ready_paired`] for a computer paired again: waits until the
    /// pass has bound this very link in place of the last one.
    #[track_caller]
    pub(crate) fn ready_again(&mut self, id: &'static str, recorder: &Arc<Recorder>) {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let mut registered = false;
        while !registered {
            assert!(
                std::time::Instant::now() < deadline,
                "the computer's new link was never bound"
            );
            self.frames(1);
            thread::sleep(Duration::from_millis(2));
            self.rt.update(|s, _| {
                registered = s
                    .data
                    .quick_sessions
                    .register_recording(&key(id), super::recorders::StandIn::Paired(recorder));
                if registered {
                    catalog_of(s, id);
                }
            });
        }
    }

    pub(crate) fn frames(&mut self, count: usize) {
        for _ in 0..count {
            self.rt.frame(1. / 60.);
        }
    }

    /// Polls until `ready` holds, within a few seconds.
    #[track_caller]
    pub(crate) fn until(&mut self, what: &str, ready: impl Fn(&Rig) -> bool) {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !ready(self) {
            assert!(std::time::Instant::now() < deadline, "did not see {what}");
            self.rt.frame(1. / 60.);
            thread::sleep(Duration::from_millis(2));
        }
    }

    /// Polls a while longer, for a test that checks nothing more is sent.
    pub(crate) fn settle(&mut self) {
        for _ in 0..20 {
            self.rt.frame(1. / 60.);
            thread::sleep(Duration::from_millis(2));
        }
    }

    pub(crate) fn host(&self) -> &Host {
        &self.rt.state.data.quick_sessions
    }

    /// The isolated cache folder interactions were registered with.
    pub(crate) fn interaction_cache(&self) -> Option<&std::path::Path> {
        self.host().interactions.cache()
    }

    /// Runs `change` on the engine, for a test that drives its persona
    /// choices as a computer's answers would.
    pub(crate) fn with_engine(&mut self, change: impl FnOnce(&mut Sessions)) {
        self.rt
            .update(move |s, _| change(&mut s.data.quick_sessions.engine));
    }

    /// The sequence number the driver holds for computer `id`'s link.
    pub(crate) fn sequence(&self, id: &str) -> Option<u64> {
        self.host().owners.sequence_of(&key(id))
    }

    /// How computer `id` stood after each pass that changed it.
    pub(crate) fn record(&self, id: &str) -> Vec<Standing> {
        self.host()
            .record
            .get(&key(id))
            .cloned()
            .unwrap_or_default()
    }

    /// What window `number`'s Sessions list holds.
    pub(crate) fn rail(&self, number: u64) -> Option<Rail> {
        ShownBy::peek(&self.rt.state.data.quick_session_rails)
            .get(&number)
            .cloned()
    }

    /// The scope status of window `number`'s hold on computer `id`.
    pub(crate) fn status(&self, number: u64, id: &str) -> Option<ScopeStatus> {
        self.rail(number)?.owners.get(&key(id))?.status
    }

    /// The row ids window `number` holds of computer `id`, in id order.
    pub(crate) fn rows(&self, number: u64, id: &str) -> Vec<String> {
        let Some(held) = self
            .rail(number)
            .and_then(|rail| rail.owners.get(&key(id)).cloned())
        else {
            return Vec::new();
        };
        self.host()
            .engine
            .projection(held.consumer)
            .map(|row| row.id.clone())
            .collect()
    }

    /// How many consumers every window holds, together.
    pub(crate) fn consumers(&self) -> usize {
        ShownBy::peek(&self.rt.state.data.quick_session_rails)
            .values()
            .map(|rail| rail.owners.len())
            .sum()
    }

    /// Asks for computer `id`'s persona choices, as a first-message editor
    /// would, and once more if `refresh`.
    pub(crate) fn want_personas(&mut self, ids: &[&str], refresh: &[&str]) {
        let personas: BTreeSet<OwnerKey> = ids.iter().map(|id| key(id)).collect();
        let refresh: BTreeSet<OwnerKey> = refresh.iter().map(|id| key(id)).collect();
        self.rt.update(move |s, _| {
            let host = &mut s.data.quick_sessions;
            host.personas = personas;
            host.refresh.extend(refresh);
        });
    }
}

fn catalog_of(s: &mut App, id: &str) {
    // Registering the first recording ends live catalog observation. Let
    // it release its old answer before giving the recording its own list.
    crate::dialog::details::remote::observe_offers(s);
    let fingerprint = s
        .data
        .quick_sessions
        .binding(&key(id))
        .unwrap()
        .conn
        .paired_fingerprint()
        .unwrap()
        .to_owned();
    crate::source::agent_dialogs::details::offers::earlier_programs(&mut s.data, &fingerprint);
    assert_eq!(
        crate::source::project_computers::offer_now(
            &s.data,
            &fingerprint,
            alfonso_core::wire::Op::CoreChatHosts
        ),
        alfonso_core::panes::details_dialog::remote_actions::Offer::Absent
    );
}

impl Rig {
    /// Keeps the driver's answers back from the next pass on, instead of
    /// delivering them.
    pub(crate) fn stash(&mut self) {
        self.rt
            .update(|s, _| s.data.quick_sessions.stash = Some(Vec::new()));
    }

    /// How many answers are kept back.
    pub(crate) fn stashed(&self) -> usize {
        self.host().stash.as_ref().map_or(0, Vec::len)
    }

    /// Stops keeping answers back and hands over those kept.
    pub(crate) fn take_stash(&mut self) -> Vec<Event> {
        let mut taken = Vec::new();
        self.rt.update(|s, _| {
            taken = s.data.quick_sessions.stash.take().unwrap_or_default();
        });
        taken
    }

    /// Queues answers kept back earlier for the next pass, as if they had
    /// only now arrived.
    pub(crate) fn restage(&mut self, events: Vec<Event>) {
        self.rt
            .update(move |s, _| s.data.quick_sessions.staged.extend(events));
    }

    /// Runs the shared pass once outside a frame and gives its result.
    pub(crate) fn poll_once(&mut self) -> bool {
        let mut redraw = false;
        self.rt.update(|s, tx| redraw = poll(s, tx));
        redraw
    }
}

/// A list page of computer `id`'s rows `ids`, named `name`.
pub(crate) fn rows_of(id: &str, name: &str, ids: &[&str]) -> Value {
    let rows: Vec<Value> = ids.iter().map(|row_id| row(id, name, row_id)).collect();
    page(&rows, None)
}

/// The key of computer `id`'s row `row`.
pub(crate) fn row_key(id: &str, row: &str) -> RowKey {
    RowKey {
        owner: key(id),
        id: row.to_owned(),
    }
}
