//! Registration reads over a private daemon and recorded paired links. The
//! window opens real dialogs on synthetic consent listings.

use std::{
    cell::Cell,
    fmt,
    rc::Rc,
    sync::Arc,
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};

use alfonso_approval_key::{GuardKind, KeyForm, memory::MemoryStore};
use alfonso_core::{
    approval_registration::{DeviceFailure, GrantBinding, Slot},
    gate::Gate,
    panes::approval_key::System,
    wire::{
        Op,
        bindings::ComputerBindings,
        call_options,
        computers::Inventory,
        conn::Conn,
        consent::{self, Update, observation::ReadKind},
    },
};
use rune::Runtime;
use serde_json::{Value, json};
use subc_client_rs::{CallError, ConnectionState};

use super::super::{Busy, Computer, StatusReply, TEST_DEVICE_FINGERPRINT, TEST_DEVICE_KEY, store};
use super::*;
use crate::{
    dialog::one_holder::By,
    panes::ask_dialog,
    screen_tests::window_of,
    source::{
        connection::connection_changed, desktop_account::AccountKey, reach::fake::Recorder,
        settings_reads::shared::StatusService,
    },
};

const HERE: &str = "c0ffee00c0ffee00c0ffee00c0ffee00";
const A: &str = "a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0";
const B: &str = "b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0";
const PAIRING: &str = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:1";
const LOCAL: &str = "callosum.local_approval_key_status";
/// Which computer this is: an open card asks for it when nothing else has.
const DEVICES: &str = "callosum.devices_watch";
/// Says how this computer is called.
const COMPUTERS: &str = "callosum.computers_read";
const PAIRED: &str = "callosum.consent_key_status";
const WATCH: &str = "callosum.presence_watch";
const CONSENT_WATCH: &str = "consent.watch_pending";
pub(super) const LIST: &str = "consent.list_pending";
const REFUSAL: &[u8] = br#"{"code":"fed_busy","message":"busy"}"#;
const NOW: i64 = 1_800_000_000_000;
const ID: &str = "permission-review";
const SECOND: &str = "another-review";

mod decline_evidence;
mod flow_key_pictures_tests;
mod flow_key_window_tests;
mod flow_keys;
mod grant_answers;
mod list_tests;
mod lost_answer;
mod recovery_transfer;
mod runtime_lists;

#[derive(Clone, PartialEq)]
struct Proof(GrantBinding);

impl fmt::Debug for Proof {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "binding at revision {:?}", self.0.revision_numbers())
    }
}

fn keys(s: &App) -> &ApprovalKeys {
    &s.data.approval_keys
}

fn held<'a>(s: &'a App, computer: &str) -> &'a Computer {
    &keys(s).computers[computer]
}

fn proof(s: &App, origin: Option<&str>) -> Option<Proof> {
    let data = &s.data;
    let device = keys(s).current_device();
    let routes = s.live.as_ref()?.routes(
        &data.sign_ins_transport_epoch,
        Shown::peek(&data.computers),
        Shown::peek(&data.computer_bindings),
        device.as_ref(),
    );
    let route = match origin {
        Some(computer) => routes.paired(computer),
        None => routes.here(),
    }?;
    keys(s)
        .registration
        .grant_binding(&route, &routes)
        .map(Proof)
}

fn card(id: &str) -> Value {
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/grant-card-v2.3/cases.json"
    ))
    .unwrap();
    let mut record = vectors["cases"][2]["get"]["reply"]["result"].clone();
    record["elicitationId"] = json!(id);
    record
}

fn decode(record: &Value) -> consent::Card {
    consent::card_from_bytes(&serde_json::to_vec(record).unwrap()).unwrap()
}

fn display(s: &mut App, origin: Option<&str>, records: Vec<consent::Card>) {
    match origin {
        Some(computer) => s.data.approvals.apply_there(computer, Update::All(records)),
        None => s.data.approvals.apply(Update::All(records)),
    };
    sync_asks(s);
}

fn sync_asks(s: &mut App) {
    s.model.asks = crate::source::model(&s.data, s.model.now).asks;
}

fn listing(s: &mut App, origin: Option<&str>, ids: &[&str]) {
    let data = &mut s.data;
    let keys = &data.approval_keys;
    let device = keys.current_device();
    let routes = s.live.as_ref().unwrap().routes(
        &data.sign_ins_transport_epoch,
        Shown::peek(&data.computers),
        Shown::peek(&data.computer_bindings),
        device.as_ref(),
    );
    let route = match origin {
        Some(computer) => routes.paired(computer),
        None => routes.here(),
    }
    .expect("a current route for the listing");
    let conn = route.conn().unwrap();
    let start = data
        .approvals
        .begin_read(&route, conn, ReadKind::List, &routes, &keys.registration)
        .unwrap();
    let records: Vec<_> = ids.iter().map(|id| card(id)).collect();
    let body = serde_json::to_vec(&json!({"result": {"records": records}})).unwrap();
    let parsed = start.parse_list(&[&body]).unwrap();
    assert!(
        data.approvals
            .apply_observed(&route, conn, start, parsed, &routes, &keys.registration)
            .is_some()
    );
    for id in ids {
        assert_eq!(data.approvals.computer_of(id), origin);
        assert!(
            data.approvals
                .observed_grant(&route, id, &routes, &keys.registration)
                .is_some()
        );
    }
    sync_asks(s);
}

fn known() -> AccountKey {
    AccountKey::Known(hex::encode(TEST_DEVICE_KEY))
}

fn paired_status(key: &str, static_key: &str, pairing: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "state": "registered",
        "computer": static_key,
        "device_fingerprint": TEST_DEVICE_FINGERPRINT,
        "pairing_id": pairing,
        "fingerprint": key,
        "fleet_records": true,
        "fleet_since_ms": 100
    }))
    .unwrap()
}

fn positive(key: &str) -> Vec<u8> {
    paired_status(key, &"01".repeat(32), PAIRING)
}

fn paired(key: &str) -> Arc<Recorder> {
    let link = recorder();
    link.reply(PAIRED, positive(key));
    link
}

fn recorder() -> Arc<Recorder> {
    let link = Recorder::new();
    // Keep the ordinary watch open without sending another listing in the
    // middle of a test. We apply grant listings through the typed reader.
    link.events(CONSENT_WATCH, vec![]);
    link
}

fn reads(link: &Recorder) -> usize {
    link.asked()
        .iter()
        .filter(|call| call.method == PAIRED)
        .count()
}

pub(super) fn list_calls(link: &Recorder) -> usize {
    link.asked()
        .iter()
        .filter(|call| call.method == LIST)
        .count()
}

pub(super) fn assert_read_only_transcript(link: &Recorder, listed: usize) {
    assert_paired_transcript(link, &vec![paired_params(None); listed]);
}

fn paired_params(continuation: Option<Value>) -> Value {
    let mut params = list_params(continuation);
    params["clientFeatures"]
        .as_array_mut()
        .unwrap()
        .extend([json!("config-plan"), json!("config-plan-files")]);
    params
}

/// What a list page asks for, including the features for fleet cards only
/// while the app answers those cards.
/// The app reads these lists on threads of its own, which see only that
/// setting, never what a test set for its own thread.
fn list_params(continuation: Option<Value>) -> Value {
    let features = if alfonso_core::fleet_secret_card::allow_enabled() {
        json!([
            "option-group",
            "secret-use-approval",
            "sandbox-escape-approval",
            "vault-access-approval",
            "sandbox-escape-always",
            "transient-preview",
            "transient-preview-once",
            "option-presence",
            "vault-recovery-passkey",
            "grant-card",
            "grant-card-groups",
            "grant-card-secrets",
            "grant-card-batch",
            "flow-install-grants",
            "flow-install-entry-statements",
            "flow-install-fleet-statements",
            "served-time",
            "secret-rule-port",
            "secret-use-envelope",
            "grant-card-alternatives",
            "secret-hour",
            "grant-hour",
            "secret-sign-in",
            "secret-program-input",
            "folder-choice",
            "grant-card-batch-64",
            "option-grant"
        ])
    } else {
        json!([
            "option-group",
            "secret-use-approval",
            "sandbox-escape-approval",
            "vault-access-approval",
            "sandbox-escape-always",
            "transient-preview",
            "transient-preview-once",
            "option-presence",
            "vault-recovery-passkey",
            "grant-card",
            "grant-card-groups",
            "grant-card-secrets",
            "grant-card-batch",
            "flow-install-grants",
            "flow-install-entry-statements",
            "flow-install-fleet-statements",
            "served-time",
            "secret-rule-port",
            "folder-choice",
            "grant-card-batch-64",
            "option-grant"
        ])
    };
    let mut params = json!({"clientFeatures": features});
    if let Some(next) = continuation {
        params["continuation"] = next;
    }
    params
}

/// What the list of an app in no account declares: no shared choices.
fn here_only_params() -> Value {
    let mut params = list_params(None);
    params["clientFeatures"]
        .as_array_mut()
        .unwrap()
        .retain(|feature| feature != alfonso_core::permission_sign::answer::FEATURE);
    params
}

fn assert_paired_transcript(link: &Recorder, expected_lists: &[Value]) {
    let asked = link.asked();
    let features = paired_params(None)["clientFeatures"].clone();
    assert!(
        asked.iter().all(|call| {
            !call.write
                && match (call.method.as_str(), call.watch) {
                    (PAIRED, false) | (WATCH | "ask.watch_pending_for_user", true) => true,
                    (CONSENT_WATCH, true) => call.params["clientFeatures"] == features,
                    (LIST, false) => true,
                    // An opened row says which chat programs that computer has.
                    ("harness.status", false) => true,
                    _ => false,
                }
        }),
        "unexpected paired call: {asked:?}"
    );
    assert_eq!(
        asked
            .into_iter()
            .filter(|call| call.method == LIST)
            .map(|call| call.params)
            .collect::<Vec<_>>(),
        expected_lists,
        "pending list requests on this link"
    );
}

fn links(s: &mut App, a: &Arc<Recorder>, b: Option<&Arc<Recorder>>) {
    let mut computers = vec![(A, "box-a")];
    let mut links = vec![(A.to_owned(), Some(a.link()))];
    if let Some(b) = b {
        computers.push((B, "box-b"));
        links.push((B.to_owned(), Some(b.link())));
    }
    s.data.links.stand_in(&computers, links);
}

fn number(s: &App, computer: &str) -> u64 {
    s.data.computer_bindings.get(computer).unwrap().number
}

fn settled(s: &App, computer: &str) -> bool {
    keys(s).computers.get(computer).is_some_and(|held| {
        held.reading.is_none()
            && held.read_for
                == s.data
                    .computer_bindings
                    .get(computer)
                    .map(|bound| bound.number)
            && held.read_for.is_some()
    })
}

struct Window {
    rt: Runtime<App>,
    approval: String,
    arrivals: Arc<AtomicUsize>,
}

impl Window {
    fn new() -> Self {
        Self::over(window_of((1200., 900.)))
    }

    fn over(mut rt: Runtime<App>) -> Self {
        let memory = MemoryStore::default();
        memory
            .open(KeyForm::P256, GuardKind::BiometryOrPassword)
            .make_approval_if_absent(&store::slot())
            .unwrap();
        memory
            .open(KeyForm::P256, GuardKind::BiometryOrPassword)
            .make_deposit_if_absent(&store::slot())
            .unwrap();
        let opener = store::Opener::Memory(memory, KeyForm::P256, GuardKind::BiometryOrPassword);
        let (found, _) = store::look(&store::Store::default(), &opener);
        let Slot::Found(key) = found.approval else {
            panic!("the approval key in memory")
        };
        let arrivals = Arc::new(AtomicUsize::new(0));
        let posted = arrivals.clone();
        rt.update(move |s, _| {
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
            s.test_clock = Some(Rc::new(Cell::new(NOW)));
            s.panes.computers.account.key_for_test = Some(known());
            let keys = &mut s.data.approval_keys;
            keys.system = System::Mac;
            keys.opener = opener;
            keys.test_look();
            *s.live = Some(Live::for_avatar_benchmark(Arc::new(move || {
                posted.fetch_add(1, Ordering::SeqCst);
            })));
        });
        Self {
            rt,
            approval: hex::encode(key.fingerprint()),
            arrivals,
        }
    }

    fn paired(two: bool) -> (Self, Arc<Recorder>, Option<Arc<Recorder>>) {
        let mut w = Self::new();
        let a = paired(&w.approval);
        let b = two.then(|| {
            let link = recorder();
            link.reply(
                PAIRED,
                paired_status(
                    &w.approval,
                    &"02".repeat(32),
                    "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:2",
                ),
            );
            link
        });
        w.rt.update(|s, _| links(s, &a, b.as_ref()));
        w.until("ordinary paired status", |s| {
            settled(s, A) && (!two || settled(s, B))
        });
        assert_eq!(proof(w.state(), Some(A)), None);
        assert_eq!(reads(&a), 1);
        if let Some(b) = &b {
            assert_eq!(reads(b), 1);
        }
        (w, a, b)
    }

    /// The window has its connection. Without one the page that says so takes
    /// the whole window once two seconds of its clock have passed. With one it
    /// also makes all its ordinary reads, so a test that counts those can't
    /// use this.
    fn linked(&mut self) {
        self.rt.update(|s, _| {
            *s.data.link = alfonso_core::wire::Link::Connected {
                modules: 2,
                ready: 2,
            };
        });
    }

    fn state(&self) -> &App {
        &self.rt.state
    }

    #[track_caller]
    fn until(&mut self, what: &str, ready: impl Fn(&App) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            self.rt.frame(0.);
            if ready(self.state()) {
                return;
            }
            assert!(Instant::now() < deadline, "never saw {what}");
            thread::sleep(Duration::from_millis(2));
        }
    }

    fn list(&mut self, origin: Option<&str>, ids: &[&str]) {
        self.rt.update(|s, _| listing(s, origin, ids));
    }

    fn open(&mut self, id: &str) {
        self.rt
            .update(|s, tx| assert!(ask_dialog::open(s, By::Press(tx), id)));
    }

    fn close(&mut self) {
        self.rt.update(|s, _| s.close_dialog(s.windows.first_id()));
    }

    fn open_other(&mut self, id: &str) {
        const OTHER: &str = "second-review-window";
        self.rt.update(|s, _| {
            s.open_test_window(OTHER);
            let which = s.windows.id_of(Some(OTHER));
            let now = crate::gate::now(s);
            let other = s.windows.get_mut(which);
            other.on_screen = true;
            *other.gate = Gate::settled(now);
            assert!(ask_dialog::open(s, By::Itself(which), id));
        });
    }

    fn want_row(&mut self) {
        self.rt
            .update(|s, _| s.data.approval_keys.computers.get_mut(A).unwrap().wanted = true);
    }

    fn cover(&mut self) {
        self.rt.update(|s, _| {
            s.cover_with_reader(
                s.windows.first_id(),
                Dialog::SettingsProtection("cover".into()),
                None,
            )
        });
    }

    #[track_caller]
    fn await_proof(&mut self, origin: Option<&str>) -> Proof {
        self.until("the current route to vouch for registration", |s| {
            proof(s, origin).is_some()
        });
        proof(self.state(), origin).unwrap()
    }

    #[track_caller]
    fn no_card_read(&mut self, link: &Recorder, baseline: usize) {
        for _ in 0..3 {
            self.rt.frame(0.);
            assert!(!keys(self.state()).card_read_out(A));
            assert_eq!(reads(link), baseline);
        }
    }

    fn noncorroborating_visits(&mut self, link: &Recorder, baseline: usize) {
        assert_eq!(list_calls(link), 0);
        assert!(self.state().data.approvals.grant_eligible(Some(A), ID, NOW));
        for reply in [false, true] {
            if reply {
                link.reply(LIST, br#"{"result":{"records":[]}}"#.to_vec());
            }
            let count = usize::from(reply) + 1;
            self.open(ID);
            self.until("the one pending list to settle without proof", |s| {
                list_calls(link) == count && keys(s).grant_lists.is_empty()
            });
            self.no_card_read(link, baseline);
            assert_read_only_transcript(link, count);
            self.close();
        }
    }
}

/// The serial of the dialog open in the first window, or 0 for none.
fn opened_serial(s: &App) -> u64 {
    match Shown::peek(&s.windows.first().dialog) {
        Some(Dialog::Ask(opened)) => opened.serial(),
        _ => 0,
    }
}

fn daemon_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

fn local_daemon(runtime: &tokio::runtime::Runtime, key: &str) -> StatusService {
    StatusService::start(
        runtime,
        json!({
            "registered": true, "fingerprint": key, "registered_at_ms": 100
        }),
    )
}

fn install_local(s: &mut App, daemon: &StatusService) {
    let live = Live::for_avatar_benchmark(Arc::new(|| {}));
    assert!(live.consumer.set(daemon.consumer.clone()).is_ok());
    s.data.computers.inventory = Some(Inventory {
        fingerprint: Some(HERE.into()),
        name: None,
        devices: vec![],
        unpaired_hub: None,
        local_network_refused: false,
        ..Inventory::default()
    });
    *s.live = Some(live);
}

fn report(s: &mut App, epoch: u64) {
    connection_changed(&mut s.data, ConnectionState::Restored { epoch });
}

fn local_status_only(daemon: &StatusService, count: usize) {
    assert_eq!(daemon.asked(LOCAL), count);
    let operations = daemon.operations();
    assert!(
        operations.iter().all(|op| matches!(
            op.as_str(),
            LOCAL | "route.open" | "server.describe" | DEVICES | COMPUTERS
        )),
        "unexpected local operations: {operations:?}"
    );
}

#[test]
fn local_review_uses_the_reported_consumer_without_a_paired_computer() {
    let runtime = daemon_runtime();
    let mut w = Window::new();
    let daemon = local_daemon(&runtime, &w.approval);
    daemon.hold();
    w.rt.update(|s, _| {
        install_local(s, &daemon);
        s.panes.computers.account.key_for_test = Some(AccountKey::Gone);
        s.data.computers.inventory.as_mut().unwrap().fingerprint = None;
    });
    w.rt.frame(0.);
    assert_eq!(keys(w.state()).registration.local_state(), None);
    assert_eq!(proof(w.state(), None), None);
    local_status_only(&daemon, 0);
    w.rt.update(|s, _| {
        s.data.computers.inventory.as_mut().unwrap().fingerprint = Some(HERE.into())
    });
    w.until("the first unbound read", |_| daemon.asked(LOCAL) == 1);
    assert_eq!(proof(w.state(), None), None);

    let epoch = daemon.consumer.current_epoch();
    w.rt.update(|s, _| report(s, epoch + 1));
    w.rt.frame(0.);
    assert_eq!(
        proof(w.state(), None),
        None,
        "an epoch that conflicts is not evidence"
    );
    local_status_only(&daemon, 1);

    w.rt.update(|s, _| report(s, epoch));
    w.until("the promoted bound read", |_| daemon.asked(LOCAL) == 2);
    daemon.release(1);
    let first = w.await_proof(None);
    let taken = keys(w.state()).test_local_answers();
    daemon.release(0);
    w.until("the older unbound reply taken after the bound one", |s| {
        keys(s).test_local_answers() == taken + 1
    });
    assert_eq!(proof(w.state(), None), Some(first.clone()));

    // Check again is an ordinary, unbound read, not evidence for the card.
    w.rt.update(|s, _| {
        let keys = &mut s.data.approval_keys;
        let action = keys.registration_changed(|rules| rules.check_local_again());
        assert!(action.is_some());
        keys.plan_local(action);
    });
    w.until("the ordinary local read", |_| daemon.asked(LOCAL) == 3);
    daemon.release(2);
    w.until("Check again’s reply taken", |s| {
        keys(s).test_local_answers() == taken + 2
    });
    assert_eq!(
        keys(w.state()).registration.local_state(),
        Some(LocalState::On)
    );
    assert_eq!(proof(w.state(), None), None);
    assert!(keys(w.state()).computers.is_empty());
    assert!(keys(w.state()).current_device().is_none());

    w.list(None, &[ID]);
    w.open(ID);
    local_status_only(&daemon, 3);
    w.until("a local read caused by the opening", |s| {
        keys(s).local_card_read.is_some() && daemon.asked(LOCAL) == 4
    });
    assert_eq!(proof(w.state(), None), None);
    daemon.release(3);
    let fresh = w.await_proof(None);
    assert_ne!(fresh, first);
    local_status_only(&daemon, 4);

    // Both connections report the same epoch. The new daemon still has to
    // vouch for the registration itself.
    let replacement = local_daemon(&runtime, &w.approval);
    replacement.hold();
    assert_eq!(replacement.consumer.current_epoch(), epoch);
    w.rt.update(|s, _| install_local(s, &replacement));
    w.until("the replacement consumer’s own initial read", |_| {
        replacement.asked(LOCAL) == 1
    });
    assert_eq!(proof(w.state(), None), None);
    replacement.release(0);
    assert_ne!(w.await_proof(None), fresh);
    local_status_only(&replacement, 1);
    local_status_only(&daemon, 4);

    // A dropped report is disconnected even while the client's epoch stays set.
    w.rt.update(|s, _| connection_changed(&mut s.data, ConnectionState::Dropped));
    w.rt.frame(0.);
    assert_eq!(replacement.consumer.current_epoch(), epoch);
    assert_eq!(proof(w.state(), None), None);
    w.close();
    w.rt.update(|s, _| display(s, None, vec![decode(&card(ID))]));
    w.open(ID);
    w.rt.frame(0.);
    assert!(keys(w.state()).local_card_read.is_none());
    local_status_only(&replacement, 1);

    // Prove the allowlist would catch an attempted write even if it is refused.
    let remove = runtime.block_on(Conn::Here(replacement.consumer.clone()).call(
        Op::CallosumLocalApprovalKeyRemove,
        &json!({}),
        call_options(),
    ));
    assert!(matches!(remove, Err(CallError::Module(_))));
    assert_eq!(
        replacement.operations().last().unwrap(),
        "callosum.local_approval_key_remove"
    );
}

/// A fleet card's Decline lost on this computer's own connection, over a
/// real client and the offline daemon: the answer goes there once, with
/// both fleet features, and its route ends without a reply. One read of the
/// pending list then follows over the same connection, declaring exactly
/// what every list read declares, and nothing is sent again. The daemon
/// serves no list, so the read tells nothing and the card stays.
#[test]
fn a_fleet_decline_lost_here_is_read_back_once_over_this_computers_own_connection() {
    const ANSWER: &str = "consent.answer";
    let runtime = daemon_runtime();
    let mut w = Window::new();
    let daemon = StatusService::with_gets(&runtime, json!({"registered": false}), Vec::new());
    let epoch = daemon.consumer.current_epoch();
    let served: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/secret-use-fleet-statements-v1.9/local-desktop-v4-get.json"
    ))
    .unwrap();
    let card = decode(&served["reply"]["result"]);
    let id = card.id.clone();
    w.rt.update(|s, _| {
        install_local(s, &daemon);
        report(s, epoch);
        let at = card.created_at + 60_000;
        s.test_clock.as_ref().unwrap().set(at);
        s.model.now = at;
        s.data
            .approvals
            .apply_served(None, Some(epoch), Update::All(vec![card]));
        sync_asks(s);
    });
    w.open(&id);
    for _ in 0..2 {
        w.rt.key(rune::KeyEvent::from(rune::Key::Text("2".into())));
        w.rt.frame(0.);
    }
    w.until("the Decline at the daemon", |_| daemon.asked(ANSWER) == 1);
    assert_eq!(daemon.asked(LIST), 0, "nothing read before the loss");
    daemon.lose_answer();
    w.until("the list read back", |_| daemon.asked(LIST) == 1);
    for _ in 0..3 {
        thread::sleep(Duration::from_millis(20));
        w.rt.frame(0.);
    }
    assert_eq!(daemon.params(LIST), [here_only_params()]);
    assert_eq!(
        daemon.params(ANSWER),
        [json!({
            "choiceId": "decline",
            "clientFeatures": ["secret-use-approval", "secret-use-envelope"],
            "elicitationId": id,
        })]
    );
    assert!(w.state().data.approvals.cards.contains_key(&id));
}

#[derive(Debug, PartialEq)]
struct SavedRead {
    status: Option<StatusReply>,
    replay: Option<u64>,
    read_for: Option<u64>,
    retry: Option<(i64, Duration)>,
    wanted: bool,
    permission: Option<Permission>,
    devices: Option<ConnectedDevices>,
}

fn saved(s: &App) -> SavedRead {
    let held = held(s, A);
    SavedRead {
        status: held.last_status.clone(),
        replay: held.replay,
        read_for: held.read_for,
        retry: held.status_retry,
        wanted: held.wanted,
        permission: keys(s).registration.permission(A),
        devices: keys(s).registration.connected_devices(A),
    }
}

#[test]
fn a_same_drain_loss_and_reverse_replies_preserve_the_exact_fresh_proof() {
    use crate::source::desktop_account::Driver;
    use alfonso_fed::{PairedComputer, RuntimeState};

    let joined = || RuntimeState::Joined {
        device_list_revision: 0,
        pairing: None,
    };
    let listed = |fingerprint: &str| PairedComputer {
        fingerprint: fingerprint.into(),
        box_id: Some(if fingerprint == A { "box-a" } else { "box-b" }.into()),
    };
    let (mut w, a, b) = Window::paired(true);
    let b = b.unwrap();
    w.rt.update(|s, _| {
        let mut driver = Driver::for_test(joined());
        driver.key_for_test = Some(known());
        driver.queue_states_for_test(vec![(joined(), vec![listed(A), listed(B)])]);
        s.panes.computers.account = driver;
    });
    w.rt.frame(0.);
    w.list(Some(B), &[SECOND]);
    w.open(SECOND);
    let other = w.await_proof(Some(B));
    w.close();

    w.list(Some(A), &[ID]);
    w.open(ID);
    let first = w.await_proof(Some(A));
    w.close();
    let baseline = reads(&a);
    let other_count = reads(&b);
    w.want_row();
    w.until("the unbound row refresh", |s| {
        reads(&a) == baseline + 1 && settled(s, A)
    });
    assert_eq!(proof(w.state(), Some(A)), None);

    a.replace_reply_when(PAIRED, json!({}), &positive(&"02".repeat(32)));
    let late = a.pause_reply(PAIRED);
    w.open(ID);
    w.until("the intervening negative response held at the link", |s| {
        keys(s).card_read_out(A) && reads(&a) == baseline + 2
    });
    let old = held(w.state(), A).rules_read.clone().unwrap();
    let at = number(w.state(), A);
    a.replace_reply_when(PAIRED, json!({}), &positive(&w.approval));
    w.rt.update(|s, _| {
        s.panes.computers.account.queue_states_for_test(vec![
            (joined(), vec![listed(B)]),
            (joined(), vec![listed(A), listed(B)]),
        ])
    });
    w.rt.frame(0.);
    assert_eq!(number(w.state(), A), at);
    assert_eq!(proof(w.state(), Some(B)), Some(other.clone()));
    assert!(!keys(w.state()).registration.is_out(&old));
    w.until("the ordinary read after the observed loss", |s| {
        reads(&a) == baseline + 3 && settled(s, A)
    });
    assert_eq!(proof(w.state(), Some(A)), None);
    w.close();
    w.list(Some(A), &[ID]);
    w.open(ID);
    let fresh = w.await_proof(Some(A));
    assert_ne!(fresh, first);
    assert_eq!(reads(&a), baseline + 4);
    let current = saved(w.state());
    let taken = keys(w.state()).paired_answers_taken;
    late.send(()).unwrap();
    w.until("the stale negative was taken by the poll", |s| {
        keys(s).paired_answers_taken == taken + 1
    });
    assert_eq!(proof(w.state(), Some(A)), Some(fresh));
    assert_eq!(proof(w.state(), Some(B)), Some(other));
    assert_eq!(saved(w.state()), current);
    assert_eq!(reads(&a), baseline + 4);
    assert_eq!(reads(&b), other_count);
    assert_read_only_transcript(&a, 0);
    assert_read_only_transcript(&b, 0);
}

fn replacement_trace(
    with_review: bool,
    equal_number: bool,
) -> (Vec<super::super::View>, [usize; 3]) {
    let (mut w, old, _) = Window::paired(false);
    let old_count = reads(&old);
    let number_before = number(w.state(), A);
    old.replace_reply_when(PAIRED, json!({}), &positive(&"02".repeat(32)));
    let queued = old.pause_reply(PAIRED);
    w.want_row();
    w.until("the ordinary read held over the old link", |s| {
        keys(s).background_read_out(A) && reads(&old) == old_count + 1
    });
    if with_review {
        w.list(Some(A), &[ID]);
        w.open(ID);
    }
    w.no_card_read(&old, old_count + 1);
    let before = keys(w.state()).view(A);
    if with_review {
        w.cover();
    }

    let new = paired(&w.approval);
    let release = new.pause_reply(PAIRED);
    w.rt.update(|s, _| {
        links(s, &new, None);
        if equal_number {
            // Resetting ComputerBindings starts link numbering over.
            *s.data.computer_bindings = ComputerBindings::default();
        }
    });
    w.until("the replacement’s held ordinary read", |s| {
        keys(s).background_read_out(A) && reads(&new) == 1
    });
    assert_eq!(number(w.state(), A) == number_before, equal_number);
    assert_eq!(proof(w.state(), Some(A)), None);
    let pending = keys(w.state()).view(A);
    if with_review {
        if equal_number {
            // Both the card and the displayed binding stayed byte-for-byte
            // the same. Only their link allocation and authority changed.
            w.list(Some(A), &[ID]);
        }
        w.close();
    }
    w.no_card_read(&new, 1);
    let taken = keys(w.state()).background_answers_taken;
    queued.send(()).unwrap();
    w.until(
        "the old read’s negative reply taken after the replacement",
        |s| keys(s).background_answers_taken == taken + 1,
    );
    assert!(
        keys(w.state()).background_read_out(A),
        "the old reply cannot clear the new read"
    );
    assert_eq!(keys(w.state()).view(A), pending);
    release.send(()).unwrap();
    w.until("the replacement’s ordinary status settled", |s| {
        settled(s, A)
    });
    w.no_card_read(&new, 1);
    assert_eq!(proof(w.state(), Some(A)), None);
    let after = keys(w.state()).view(A);

    w.rt.update(|s, _| {
        let keys = &mut s.data.approval_keys;
        let check = keys.registration_changed(|rules| rules.check_again(A));
        assert!(check.is_some(), "the old flight must not block Check again");
        keys.plan(check);
    });
    w.until("Check again settled on the replacement", |s| {
        reads(&new) == 2 && !keys(s).rules_read_waiting(A)
    });
    let deltas = [reads(&old) - old_count, reads(&new) - 1, reads(&new)];

    if with_review {
        w.close();
        if !equal_number {
            w.noncorroborating_visits(&new, 2);
        }
        w.list(Some(A), &[ID]);
        w.open(ID);
        w.await_proof(Some(A));
        assert_eq!(
            reads(&new),
            3,
            "only the new opening on the fresh listing reads"
        );
    }
    assert_read_only_transcript(&old, 0);
    assert_read_only_transcript(&new, if with_review && !equal_number { 2 } else { 0 });
    (vec![before, pending, after], deltas)
}

#[test]
fn replacement_while_an_ordinary_read_is_held_is_the_same_with_and_without_a_review() {
    for equal_number in [true, false] {
        let baseline = replacement_trace(false, equal_number);
        assert_eq!(replacement_trace(true, equal_number), baseline);
        assert_eq!(baseline.1, [1, 1, 2]);
    }
}

#[test]
fn a_row_opened_during_a_card_flight_shares_success_but_gets_its_own_read_otherwise() {
    use alfonso_fed::LinkError;

    for (outcome, shared) in [
        ("success", true),
        ("refused", false),
        ("failed", false),
        ("stale", false),
    ] {
        let (mut w, link, _) = Window::paired(false);
        let baseline = reads(&link);
        match outcome {
            "refused" => link.replace_with_refusal(PAIRED, json!({}), REFUSAL),
            "stale" => link.replace_reply_when(
                PAIRED,
                json!({}),
                &paired_status(&w.approval, &"03".repeat(32), PAIRING),
            ),
            "failed" => link.replace_answer(
                PAIRED,
                json!({}),
                Err(crate::source::fed_link::paired_error(LinkError::TimedOut)),
            ),
            _ => {}
        }
        let card_reply = link.pause_reply(PAIRED);
        w.list(Some(A), &[ID]);
        w.open(ID);
        w.until("the card’s held read", |s| {
            keys(s).card_read_out(A) && reads(&link) == baseline + 1
        });
        assert_eq!(
            keys(w.state()).registration.permission(A),
            Some(Permission::Eligible)
        );
        w.rt.update(|s, tx| {
            use alfonso_core::wire::computers::{Candidate, Candidates};
            s.data.computers.read = Some(Ok(Candidates {
                registry: "synced".into(),
                devices: vec![Candidate {
                    fingerprint: A.into(),
                    name: "Other computer".into(),
                    platform: "macos".into(),
                    state: "paired".into(),
                    online: None,
                    last_seen_ms: None,
                }],
                automatic_shares: None,
            }));
            crate::panes::computers::open_on(s, A, tx);
        });
        w.until("the paired row in sight", |s| {
            keys(s).rows_shown.contains(A)
        });
        assert!(
            held(w.state(), A).wanted,
            "{outcome}: a row still needs this read"
        );
        assert!(
            !keys(w.state()).background_read_out(A),
            "{outcome}: no overlapping read"
        );

        link.replace_reply_when(PAIRED, json!({}), &positive(&w.approval));
        card_reply.send(()).unwrap();
        let count = baseline + if shared { 1 } else { 2 };
        w.until("the card result and any ordinary row read settled", |s| {
            settled(s, A)
                && !held(s, A).wanted
                && !keys(s).card_read_out(A)
                && reads(&link) == count
        });
        assert_eq!(proof(w.state(), Some(A)).is_some(), shared, "{outcome}");
        w.no_card_read(&link, count);
        if !shared {
            w.close();
            w.open(ID);
            w.await_proof(Some(A));
            assert_eq!(
                reads(&link),
                count + 1,
                "{outcome}: a fresh visit can recover"
            );
        }
        assert_read_only_transcript(&link, 0);
    }
}

#[test]
fn a_card_reply_from_the_replaced_link_cannot_consume_the_current_row_read() {
    let (mut w, old, _) = Window::paired(false);
    old.replace_reply_when(PAIRED, json!({}), &positive(&"02".repeat(32)));
    let old_reply = old.pause_reply(PAIRED);
    w.list(Some(A), &[ID]);
    w.open(ID);
    w.until("the card request on the original link", |s| {
        keys(s).card_read_out(A) && reads(&old) == 2
    });
    let card = held(w.state(), A).rules_read.clone().unwrap();
    w.want_row();
    w.rt.frame(0.);
    assert!(held(w.state(), A).wanted);
    assert!(!keys(w.state()).background_read_out(A));

    let replacement = paired(&w.approval);
    let new_reply = replacement.pause_reply(PAIRED);
    let at = number(w.state(), A);
    w.rt.update(|s, _| {
        links(s, &replacement, None);
        *s.data.computer_bindings = ComputerBindings::default();
    });
    w.until("the replacement being read for the row", |s| {
        keys(s).background_read_out(A) && reads(&replacement) == 1
    });
    assert_eq!(number(w.state(), A), at);
    assert!(!keys(w.state()).registration.is_out(&card));
    let before = saved(w.state());
    let taken = keys(w.state()).paired_answers_taken;
    old_reply.send(()).unwrap();
    w.until("the original card’s answer taken", |s| {
        keys(s).paired_answers_taken == taken + 1
    });
    assert!(keys(w.state()).background_read_out(A));
    assert_eq!(saved(w.state()), before);
    new_reply.send(()).unwrap();
    w.until("the ordinary read of the replacement settled", |s| {
        settled(s, A)
    });
    assert_eq!(proof(w.state(), Some(A)), None);
    w.no_card_read(&replacement, 1);
    w.close();
    w.noncorroborating_visits(&replacement, 1);
    w.list(Some(A), &[ID]);
    w.open(ID);
    w.await_proof(Some(A));
    assert_eq!(reads(&replacement), 2);
    assert_read_only_transcript(&old, 0);
    assert_read_only_transcript(&replacement, 2);
}

#[test]
fn only_visible_observed_reviews_share_a_read_and_registration_does_not_make_them_answerable() {
    use crate::screen_tests::rect_of;

    let (mut w, a, b) = Window::paired(true);
    let b = b.unwrap();
    let baseline = reads(&a);
    let other_count = reads(&b);
    let no_read = |w: &mut Window, reason: &str| {
        for _ in 0..3 {
            w.rt.frame(0.);
            assert!(!keys(w.state()).card_read_out(A), "{reason}");
        }
        assert_eq!(reads(&a), baseline, "{reason}");
        assert_eq!(reads(&b), other_count, "{reason}");
        assert_eq!(proof(w.state(), Some(A)), None, "{reason}");
    };

    w.rt.update(|s, _| display(s, Some(A), vec![decode(&card(ID))]));
    // Display alone does not qualify for a status read; neither a failed
    // request nor an empty answer to the visit's list supplies that proof.
    w.noncorroborating_visits(&a, baseline);
    no_read(&mut w, "display-only listing");
    let normal: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/basal-flow-install-cards-served-v1.2/phone-list-pending.json"
    ))
    .unwrap();
    let mut normal = normal["result"]["records"][0].clone();
    normal["elicitationId"] = json!(ID);
    let normal = decode(&normal);
    assert!(!normal.is_grant());
    w.rt.update(|s, _| display(s, Some(A), vec![normal]));
    w.open(ID);
    no_read(&mut w, "ordinary approval");
    w.close();

    w.list(Some(A), &[ID]);
    no_read(&mut w, "listed but not open");
    w.open(ID);
    w.rt.update(|s, _| {
        // Headless frames report the viewport as visible; exercise the poll
        // with the window state a native hide event would have left.
        s.windows.first_mut().on_screen = false;
        super::poll(s, NOW);
        assert!(!keys(s).card_read_out(A), "hidden window");
    });
    assert_eq!(reads(&a), baseline, "hidden window");
    w.rt.update(|s, _| {
        let window = s.windows.first_mut();
        window.on_screen = true;
        window.gate.look_only();
    });
    no_read(&mut w, "look-only window");
    w.rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    w.cover();
    no_read(&mut w, "covered opening");

    let mut changed = card(ID);
    changed["round"] = json!(decode(&changed).round + 1);
    w.rt.update(|s, _| display(s, Some(A), vec![decode(&changed)]));
    w.close();
    no_read(&mut w, "replaced card uncovered");
    w.close();
    w.list(Some(A), &[ID, SECOND]);

    w.rt.update(|s, _| {
        s.panes.computers.account.key_for_test = Some(AccountKey::Known("malformed".into()))
    });
    w.open(ID);
    no_read(&mut w, "malformed device identity");
    assert!(keys(w.state()).current_device().is_none());
    w.close();
    w.rt.update(|s, _| s.panes.computers.account.key_for_test = Some(known()));
    w.rt.frame(0.);
    w.list(Some(A), &[ID, SECOND]);

    let release = a.pause_reply(PAIRED);
    w.open(ID);
    // Draw the same eligible window with the app view but without a poll hook.
    let draw = rune::AppSpec::new("Review", (1200., 900.), App::new, crate::view);
    let mut draw = rune::App::new(draw).headless_runtime((1200., 900.), rune::Env::new(false, 1.));
    std::mem::swap(&mut draw.state, &mut w.rt.state);
    draw.frame(0.);
    let drew_review = rect_of(&draw, "permission-body").is_some();
    std::mem::swap(&mut draw.state, &mut w.rt.state);
    assert!(drew_review, "the draw-only runtime rendered the review");
    assert!(!keys(w.state()).card_read_out(A));
    assert_eq!(reads(&a), baseline, "drawing the review never sends");

    w.open_other(SECOND);
    assert_eq!(reads(&a), baseline, "opening dialogs does not send");
    w.until("the one shared read is held", |s| {
        keys(s).card_read_out(A) && reads(&a) == baseline + 1
    });

    // The grant driver offers Decline for a listed filing it can check, and
    // Allow only once registration is proven. Neither offer comes from the
    // registration read itself, and no press here is the person's own, so
    // nothing is answered.
    let readonly = |w: &Window, both: bool, note: Option<&str>| {
        let status =
            w.rt.elements()
                .into_iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some("permission-status"))
                .and_then(|e| e.text);
        if both {
            assert_eq!(status.as_deref(), note, "both choices stand");
        } else {
            // While the review's own registration read is out, the footer
            // says so in its setup note rather than that approval isn't
            // available.
            let drawn = w
                .state()
                .data
                .approval_keys
                .grant_drawn(
                    w.state().windows.number(w.state().windows.first_id()),
                    opened_serial(w.state()),
                )
                .cloned();
            assert_eq!(
                drawn.and_then(|drawn| drawn.setup),
                Some(super::super::grant::Setup::Checking)
            );
            assert_eq!(status, None);
            let note =
                w.rt.elements()
                    .into_iter()
                    .filter(|e| {
                        !e.exiting
                            && e.path
                                .split('/')
                                .any(|part| part == "permission-setup-note")
                    })
                    .find_map(|e| e.text);
            assert_eq!(
                note.as_deref(),
                Some(alfonso_core::panes::approval_key::READING)
            );
        }
        assert!(rect_of(&w.rt, "permission-answer-2").is_some(), "Decline");
        let allow =
            w.rt.elements()
                .into_iter()
                .find(|row| !row.exiting && row.key.as_deref() == Some("permission-answer-1"))
                .expect("Allow keeps its place while registration is read");
        assert_eq!((allow.disabled, allow.focusable), (!both, both));
        assert!(rect_of(&w.rt, "option-1").is_none());
        assert!(rect_of(&w.rt, "option-2").is_none());
        let shown = &w.state().data.approvals.cards[ID];
        assert!(consent::AnswerRequest::new(shown, "allow", vec![]).is_err());
        assert!(consent::AnswerRequest::new(shown, "decline", vec![]).is_err());
        assert_eq!(shown.state, "pending");
        (shown.expires_at, shown.grant_review().unwrap().clone())
    };
    let review = readonly(&w, false, None);
    assert_eq!(proof(w.state(), Some(A)), None);
    release.send(()).unwrap();
    w.await_proof(Some(A));
    w.until("Allow offered once registration is proven", |s| {
        s.data
            .approval_keys
            .grant_drawn(s.windows.number(s.windows.first_id()), opened_serial(s))
            .is_some_and(|drawn| drawn.allow.is_some())
    });
    // The frame that receives the proof must already show the new choices.
    assert_eq!(
        readonly(&w, true, None),
        review,
        "the checked review and deadline did not come from registration"
    );
    // Number keys with no physical key behind them ask the computer check
    // first, which this window has no connection to ask: nothing is sent,
    // and the review says so with both choices offered again.
    for digit in ["1", "2"] {
        w.rt.key(rune::KeyEvent::from(rune::Key::Text(digit.into())));
    }
    w.until("the review saying nothing was sent", |s| {
        s.data
            .approval_keys
            .grant_drawn(s.windows.number(s.windows.first_id()), opened_serial(s))
            .is_some_and(|drawn| {
                drawn.allow.is_some()
                    && drawn.decline.is_some()
                    && drawn.status == Some(super::super::grant::Status::NotSent)
            })
    });
    w.rt.frame(0.);
    let not_sent = super::super::grant::Status::NotSent.words();
    assert_eq!(readonly(&w, true, Some(not_sent)), review);
    w.no_card_read(&a, baseline + 1);
    assert_eq!(
        reads(&b),
        other_count,
        "no card request to another computer"
    );
    w.want_row();
    w.until("an ordinary refresh invalidates the proof", |s| {
        reads(&a) == baseline + 2 && settled(s, A)
    });
    assert_eq!(proof(w.state(), Some(A)), None);
    w.no_card_read(&a, baseline + 2); // Both openings already shared the read.
    assert_read_only_transcript(&a, 2);
    assert_read_only_transcript(&b, 0);
}

fn row(s: &App) -> alfonso_core::panes::approval_key::Row {
    let view = keys(s).row_view(A);
    alfonso_core::panes::approval_key::paired_row(
        &view.facts("Other computer", "This computer", System::Mac),
        &view.permit(),
    )
}

#[test]
fn a_current_card_refusal_differs_from_background_and_keeps_that_reads_retry() {
    use super::super::{owner, presses};
    use alfonso_core::{gate::Press, panes::approval_key};

    let mut w = Window::new();
    let link = paired(&w.approval);
    let _events = link.live_events(WATCH);
    let vault = decode(&ask_dialog::vault_access_scenes::record("grant"));
    let vault_id = vault.id.clone();
    w.rt.update(|s, _| links(s, &link, None));
    w.until("initial registration and a running presence watch", |s| {
        settled(s, A) && link.watching() == 2 && link.watching_method(WATCH)
    });
    w.rt.update(|s, _| {
        let seat = owner::Seat {
            window: s.windows.first_id(),
            surface: owner::Surface::Row(1),
            control: "row".into(),
        };
        // Establish an already set-up vault with a recorded setup reply.
        // The queued write is removed before the runtime can send it.
        presses::set_up(s, seat, A, Press::Direct);
        s.data.approval_keys.test_vault_stored();
        assert!(keys(s).registration.vault_binding(A).is_some());
    });
    w.want_row();
    w.until(
        "positive ordinary permission status after vault setup",
        |s| settled(s, A) && reads(&link) == 2,
    );
    assert_eq!(row(w.state()).status, approval_key::READY);
    let baseline = reads(&link);

    link.replace_with_refusal(PAIRED, json!({}), REFUSAL);
    w.want_row();
    w.until("the ordinary refusal and its backoff", |s| {
        held(s, A).status_retry.is_some()
    });
    let retry = held(w.state(), A).status_retry.unwrap();
    let read_for = held(w.state(), A).read_for;
    let ordinary = row(w.state());
    assert_eq!(ordinary.status, approval_key::CHECK_FAILED);
    assert!(ordinary.refusal.is_none());
    assert!(ordinary.turn_off);
    let vault_words = |w: &Window, text: &str| {
        w.rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some(text))
    };
    w.rt.update(|s, _| {
        display(s, Some(A), vec![vault.clone()]);
        assert!(keys(s).registration.presence_binding(A).is_some());
    });
    w.open(&vault_id);
    w.rt.frame(0.);
    assert!(vault_words(&w, alfonso_core::vault_access_view::APPROVE));
    w.close();

    let reply = link.pause_reply(PAIRED);
    w.list(Some(A), &[ID]);
    w.open(ID);
    w.until("the card status during ordinary retry backoff", |s| {
        keys(s).card_read_out(A) && reads(&link) == baseline + 2
    });
    assert_eq!(
        row(w.state()),
        ordinary,
        "a card flight must not show Reading"
    );
    assert_eq!(
        keys(w.state()).view(A).busy,
        Some(Busy::Checking),
        "other surfaces must still see that a status read is out"
    );
    reply.send(()).unwrap();
    w.until("the current typed refusal", |s| {
        matches!(
            keys(s).registration.connected_devices(A),
            Some(ConnectedDevices::Failed(DeviceFailure::ReadStatus(_)))
        )
    });
    let card_row = row(w.state());
    assert_eq!(card_row.status, approval_key::CHECK_FAILED);
    assert!(card_row.refusal.is_some());
    assert!(!card_row.turn_off);
    assert_eq!(held(w.state(), A).status_retry, Some(retry));
    assert_eq!(held(w.state(), A).read_for, read_for);
    assert!(held(w.state(), A).replay.is_none());
    w.no_card_read(&link, baseline + 2);
    assert_eq!(
        link.watching(),
        2,
        "the presence watch is still attached to its link"
    );
    assert!(
        keys(w.state()).registration.presence_binding(A).is_none(),
        "its requests are no longer answerable"
    );
    assert!(keys(w.state()).registration.vault_binding(A).is_none());
    w.close();
    w.rt.update(|s, _| display(s, Some(A), vec![vault]));
    w.open(&vault_id);
    w.rt.frame(0.);
    assert!(!vault_words(&w, alfonso_core::vault_access_view::APPROVE));
    assert!(vault_words(&w, approval_key::SET_UP_APPROVALS));
    w.close();

    link.replace_reply_when(PAIRED, json!({}), &positive(&w.approval));
    w.rt.update(|s, _| s.test_clock.as_ref().unwrap().set(retry.0 - 1));
    w.no_card_read(&link, baseline + 2);
    w.rt.update(|s, _| s.test_clock.as_ref().unwrap().set(retry.0));
    w.until("one ordinary retry at its original deadline", |s| {
        held(s, A).status_retry.is_none()
    });
    assert_eq!(
        proof(w.state(), Some(A)),
        None,
        "a later background success is not a bound read"
    );
    w.no_card_read(&link, baseline + 3);
    assert_read_only_transcript(&link, 0);
}

#[test]
fn a_conflicting_pairing_does_not_seed_replay_but_a_matching_negative_does() {
    let (mut w, link, _) = Window::paired(false);
    let initial = saved(w.state());
    let baseline = reads(&link);
    for (offset, conflicting) in [
        paired_status(
            &w.approval,
            &"01".repeat(32),
            "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:2",
        ),
        paired_status(&w.approval, &"03".repeat(32), PAIRING),
    ]
    .into_iter()
    .enumerate()
    {
        link.replace_reply_when(PAIRED, json!({}), &conflicting);
        w.list(Some(A), &[ID]);
        w.open(ID);
        let taken = keys(w.state()).paired_answers_taken;
        w.until("the contradictory reply retired without completion", |s| {
            keys(s).paired_answers_taken == taken + 1
        });
        assert_eq!(saved(w.state()), initial);
        assert_eq!(proof(w.state(), Some(A)), None);
        w.rt.update(|s, _| s.data.approval_keys.test_look());
        assert_eq!(
            saved(w.state()),
            initial,
            "a key refresh must not replay the contradictory pairing"
        );
        assert_eq!(proof(w.state(), Some(A)), None);
        w.no_card_read(&link, baseline + offset + 1);
        w.close();
    }

    let other_key = "02".repeat(32);
    link.replace_reply_when(PAIRED, json!({}), &positive(&other_key));
    w.open(ID);
    w.until("a negative about the current pairing", |s| {
        keys(s).registration.permission(A) == Some(Permission::RegisteredElsewhere)
    });
    let after = saved(w.state());
    assert_eq!(
        after.devices,
        Some(ConnectedDevices::RegisteredElsewhere(other_key.clone()))
    );
    assert_eq!(after.replay, after.read_for);
    assert!(
        matches!(after.status, Some(StatusReply::Registered(facts)) if facts.approval_key_fingerprint == other_key)
    );
    assert_eq!(proof(w.state(), Some(A)), None);
    w.no_card_read(&link, baseline + 3);
    assert_read_only_transcript(&link, 0);
}
