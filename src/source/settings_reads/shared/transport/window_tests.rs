use std::{sync::Mutex, thread, time::Instant};

use alfonso_approval_key::{ApprovalPublic, CheckOutcome, GuardKind, KeyForm, memory::MemoryStore};
use alfonso_core::{
    approval_registration::{LocalAction, LocalTarget, Rules, Slot},
    gate::Gate,
    panes::{
        approval_key::System,
        settings::shared::{Cause, ReviewState},
        spending::settings as limits,
    },
    wire::{
        Link,
        paired_approval::local::{LocalRegistration, LocalStatus},
        settings,
    },
};
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime, accesskit};
use serde_json::json;
use subc_client_rs::{AppConfirmAction, AppConfirmTargets};

use super::{
    super::{Frame, install_control_pair, published, view},
    *,
};
use crate::{
    panes::settings::{SpendingPicture, spending_scene},
    screen_tests::{click, rect_of, window_of},
    source::{
        connection::testing::LinkControl,
        settings_reads::{Request, Transport},
    },
};

tests_in! { settings_reads: mod day_start; }
tests_in! { settings_reads: mod first_apply; }
tests_in! { settings_reads: mod first_read; }
tests_in! { settings_reads: mod races; }
tests_in! { settings_reads: mod reconnect; }
tests_in! { settings_reads: mod renewal; }
tests_in! { settings_reads: mod results; }
tests_in! { settings_reads: mod retry; }
mod samples;
// Render the actual review over recorded replies. A look-only window
// deliberately has no Apply button, so it cannot model these controls.
tests_in! { settings_reads:
    #[path = "../../../../panes/analytics/budget_shared_scenes.rs"]
    mod scenes;
}
pub(in crate::source) mod service;
pub(in crate::source::settings_reads::shared) mod status;
tests_in! { settings_reads: mod units; }

use samples::{DAY, MACHINE, REGISTERED, Samples};
use service::Service;

const SUMMARY: &str = "Set the shared daily limit for all paid usage to $20.00";
const LOCAL_TARGET: &str = "test-device-registration";

struct Window {
    service: Service,
    rt: Runtime<App>,
    samples: Samples,
    prompts: Arc<Mutex<Vec<AppConfirmAction>>>,
    public: ApprovalPublic,
    fingerprint: String,
    epoch: u64,
    before_review: usize,
}

#[track_caller]
fn until(rt: &mut Runtime<App>, expected: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if ready(rt) {
            return;
        }
        assert!(Instant::now() < deadline, "did not see {expected}");
        rt.frame(1. / 60.);
        thread::sleep(Duration::from_millis(2));
    }
}

fn element(rt: &Runtime<App>, matches: impl Fn(&ElementInfo) -> bool) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && matches(e))
}

fn control(rt: &mut Runtime<App>, prefix: &str) -> ElementInfo {
    let find = |rt: &Runtime<App>| {
        element(rt, |e| {
            e.key.as_deref().is_some_and(|k| k.starts_with(prefix))
        })
    };
    until(rt, prefix, |rt| find(rt).is_some());
    find(rt).unwrap()
}

fn key(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    let event = KeyEvent { key, mods };
    rt.key(event.clone());
    rt.key_up(event);
    rt.frame(0.);
}

fn button(rt: &mut Runtime<App>, prefix: &str) {
    let e = control(rt, prefix);
    click(rt, e.rect);
}

fn click_control(rt: &mut Runtime<App>, e: ElementInfo) {
    let mut bounds = e.rect;
    if e.visible[3] < e.rect[3] {
        let key = e.key.unwrap();
        rt.update(|_, tx| tx.scroll_into_view(key.clone()));
        until(rt, "the revealed budget control", |rt| {
            element(rt, |e| {
                e.key.as_deref() == Some(&key) && e.visible[3] >= e.rect[3]
            })
            .is_some()
        });
        bounds = rect_of(rt, &key).unwrap();
    }
    click(rt, bounds);
}

fn show_shared(rt: &mut Runtime<App>) {
    pick_shared(rt);
    use crate::source::settings_reads::shared::delivery;
    until(rt, "the All computers page's delivery status", |rt| {
        delivery::page_link(&rt.state) == delivery::Link::Open
    });
}

fn pick_shared(rt: &mut Runtime<App>) {
    let mut pane = None;
    rt.update(|s, tx| {
        let id = s.windows.id_of(tx.window_key());
        pane = crate::panes::analytics::budget_edit::pane_of(s, id);
        let now = crate::gate::now(s);
        *s.windows.get_mut(id).gate = Gate::settled(now);
    });
    button(rt, &format!("budget-scope-{}-true", pane.unwrap()));
}

fn stage(rt: &mut Runtime<App>) {
    set_day(rt, "20");
}

fn set_day(rt: &mut Runtime<App>, amount: &str) {
    set_amount(rt, "Overall", "Daily limit in dollars", amount);
}

fn set_amount(rt: &mut Runtime<App>, scope: &str, label: &str, amount: &str) {
    let edit = |rt: &Runtime<App>| {
        element(rt, |e| {
            e.key.as_deref().is_some_and(|key| {
                key.starts_with("budget-shared-edit-") && key.contains(&format!("-{scope}-"))
            })
        })
    };
    until(rt, "Edit budget on the requested row", |rt| {
        edit(rt).is_some()
    });
    click_control(rt, edit(rt).unwrap());
    let field = |rt: &Runtime<App>| {
        element(rt, |e| {
            e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("budget-shared-field-"))
                && e.label.as_deref() == Some(label)
        })
    };
    until(rt, label, |rt| field(rt).is_some());
    let field = field(rt).unwrap();
    click_control(rt, field);
    key(
        rt,
        Key::Command('a'),
        Mods {
            cmd: true,
            ..Mods::default()
        },
    );
    key(rt, Key::Backspace, Mods::default());
    if !amount.is_empty() {
        key(rt, Key::Text(amount.into()), Mods::default());
    }
    let done = control(rt, "budget-shared-done-");
    click_control(rt, done);
}

fn review(rt: &mut Runtime<App>) {
    button(rt, "budget-shared-review-");
}

fn ready(rt: &mut Runtime<App>, service: &Service) -> String {
    approvable(
        rt,
        service,
        alfonso_core::panes::spending::shared::Change::Set(2_000),
    )
}

fn approvable(
    rt: &mut Runtime<App>,
    service: &Service,
    change: alfonso_core::panes::spending::shared::Change,
) -> String {
    until(rt, "the approvable shared review", |rt| {
        if let Some(active) = rt
            .state
            .data
            .approval_keys
            .shared_reviews
            .active
            .values()
            .next()
            && let Some(Opening::Reviewed(review)) = &active.opening
        {
            assert_eq!(active.draft.limit().unwrap().change(), change);
            assert!(
                !matches!(review.state(), ReviewState::NotApprovable { .. }),
                "review was rejected: {:?}; calls: {:?}",
                review.state(),
                service
                    .calls()
                    .iter()
                    .map(service::Request::operation)
                    .collect::<Vec<_>>()
            );
        }
        frame(&rt.state, Frame::Approvable)
    });
    let e = control(rt, "budget-shared-action-");
    assert_eq!(e.label.as_deref(), Some("Apply"));
    e.key.unwrap()
}

fn has_text(rt: &Runtime<App>, words: &str) -> bool {
    element(rt, |e| e.text.as_deref() == Some(words)).is_some()
}

fn dialog_elements(rt: &Runtime<App>) -> Vec<ElementInfo> {
    let Some(surface) = element(rt, |e| e.key.as_deref() == Some(crate::dialog::SURFACE)) else {
        return Vec::new();
    };
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && under(&e.path, &surface.path))
        .collect()
}

fn under(child: &str, parent: &str) -> bool {
    child
        .strip_prefix(parent)
        .is_some_and(|tail| tail.starts_with('/'))
}

fn dialog_words(rt: &Runtime<App>, words: &str) -> bool {
    dialog_elements(rt)
        .iter()
        .any(|e| e.text.as_deref() == Some(words))
}

#[track_caller]
fn text(rt: &mut Runtime<App>, words: &str) {
    until(rt, words, |rt| has_text(rt, words));
}

fn owner(s: &App) -> Option<Owner> {
    s.data
        .approval_keys
        .shared_reviews
        .active
        .values()
        .next()
        .map(|active| active.owner)
}

fn frame(s: &App, expected: Frame) -> bool {
    owner(s)
        .and_then(|owner| view(s, owner))
        .is_some_and(|view| view.frame == expected)
}

fn registration(
    s: &mut App,
    epoch: u64,
    outcome: CheckOutcome,
) -> (ApprovalPublic, String, Arc<Mutex<Vec<AppConfirmAction>>>) {
    registration_with_guard(s, epoch, outcome, GuardKind::PasswordOnly)
}

fn registration_with_guard(
    s: &mut App,
    epoch: u64,
    outcome: CheckOutcome,
    guard: GuardKind,
) -> (ApprovalPublic, String, Arc<Mutex<Vec<AppConfirmAction>>>) {
    let memory = MemoryStore::default();
    let form = KeyForm::P256;
    let key = memory
        .open(form, guard)
        .make_approval_if_absent(&store::slot())
        .unwrap();
    let keys = &mut s.data.approval_keys;
    keys.opener = store::Opener::Memory(memory, form, guard);
    keys.store = store::Store::default();
    keys.system = System::Linux;
    keys.manual_replies = true;
    let prompts = Arc::new(Mutex::new(Vec::new()));
    let seen = prompts.clone();
    keys.store.check_in_memory = Some(Arc::new(move |action| {
        seen.lock().unwrap().push(action);
        outcome
    }));
    let (found, _) = store::look(&keys.store, &keys.opener);
    let Slot::Found(approval) = &found.approval else {
        panic!("the synthetic device key is missing")
    };
    let fingerprint = hex::encode(approval.fingerprint());
    let mut rules = Rules::new(found);
    rules.observe_local_target(Some(LocalTarget {
        computer: LOCAL_TARGET.into(),
        epoch,
    }));
    rules.observe_local_check(true);
    let Some(LocalAction::Status(ticket, _)) = rules.read_local_status() else {
        panic!("expected a registration read")
    };
    rules.local_status_finished(
        &ticket,
        Ok(LocalStatus::Registered(LocalRegistration {
            fingerprint: fingerprint.clone(),
            registered_at_ms: REGISTERED,
            computer: None,
        })),
    );
    keys.registration = rules;
    keys.shared_description(Some((epoch, MACHINE.into())));
    (key.public().clone(), fingerprint, prompts)
}

fn begin_registration_read(
    data: &mut crate::source::Data,
) -> alfonso_core::approval_registration::Ticket {
    let keys = &mut data.approval_keys;
    let Some(LocalAction::Status(ticket, _)) = keys.registration.read_local_status() else {
        panic!("expected a registration recheck");
    };
    keys.shared_reviews.observe_registration(&keys.registration);
    ticket
}

fn finish_registration_read(
    data: &mut crate::source::Data,
    ticket: &alfonso_core::approval_registration::Ticket,
    fingerprint: String,
) {
    let keys = &mut data.approval_keys;
    keys.registration.local_status_finished(
        ticket,
        Ok(LocalStatus::Registered(LocalRegistration {
            fingerprint,
            registered_at_ms: REGISTERED,
            computer: None,
        })),
    );
    keys.shared_reviews.observe_registration(&keys.registration);
}

impl Window {
    fn new(outcome: CheckOutcome) -> Self {
        Self::with_reply(outcome, Samples::new())
    }

    fn with_reply(outcome: CheckOutcome, samples: Samples) -> Self {
        Self::with_cached_pair(outcome, samples, false)
    }

    fn with_cached_pair(outcome: CheckOutcome, samples: Samples, replacing: bool) -> Self {
        Self::start_at(
            outcome,
            samples,
            replacing,
            (1440., 900.),
            GuardKind::PasswordOnly,
        )
    }

    fn at_size(outcome: CheckOutcome, samples: Samples, size: (f32, f32)) -> Self {
        Self::start_at(outcome, samples, false, size, GuardKind::PasswordOnly)
    }

    fn start_at(
        outcome: CheckOutcome,
        samples: Samples,
        replacing: bool,
        size: (f32, f32),
        guard: GuardKind,
    ) -> Self {
        let mut rt = window_of(size);
        let link = Link::Connected {
            modules: 5,
            ready: 5,
        };
        rt.update(|s, _| {
            spending_scene(s, SpendingPicture::Set);
            s.settings_reads.calls = Some(Vec::new());
            s.settings_reads.now = Some(Instant::now());
            *s.data.link = link.clone();
        });
        until(
            &mut rt,
            "the budget page's initial Show pair request",
            |rt| {
                rt.state
                    .settings_reads
                    .calls
                    .as_ref()
                    .unwrap()
                    .iter()
                    .any(|r| matches!(r, Request::Shows(read) if *read.key() == limits::key()))
            },
        );
        let (live, control) = LinkControl::start();
        let service = Service::start(&live.runtime, samples.clone());
        let epoch = service.consumer.current_epoch();
        live.stand_in_here(wire::conn::Conn::Here(service.consumer.clone()));
        control.attempt().send(link).unwrap();
        control.wait_for_wake();
        let mut registered = None;
        rt.update(|s, tx| {
            let now = crate::gate::now(s);
            *s.windows.get_mut(tx.window_key()).gate = Gate::settled(now);
            install_pair(s, epoch, &samples);
            if replacing {
                Shown::apply(&mut s.data.settings_reads, |inbox| {
                    inbox.levels.due.insert(limits::key())
                });
            }
            registered = Some(registration_with_guard(s, epoch, outcome, guard));
            *s.live = Some(live);
        });
        let (public, fingerprint, prompts) = registered.unwrap();
        Self {
            service,
            rt,
            samples,
            prompts,
            public,
            fingerprint,
            epoch,
            before_review: 0,
        }
    }

    fn open_review(&mut self) -> String {
        show_shared(&mut self.rt);
        self.capture_delivery_baseline(1);
        stage(&mut self.rt);
        review(&mut self.rt);
        ready(&mut self.rt, &self.service)
    }

    fn capture_delivery_baseline(&mut self, windows: usize) {
        until(
            &mut self.rt,
            "delivery status requested for the visible pages",
            |_| self.service.calls().len() >= windows,
        );
        let calls = self.service.calls();
        assert_eq!(calls.len(), windows);
        assert!(
            calls
                .iter()
                .all(|r| r.body == json!({"op":"config.fleet_status"}))
        );
        self.before_review = calls.len();
    }

    fn no_confirmation(&self) {
        assert!(
            self.prompts.lock().unwrap().is_empty(),
            "a prompt ran without a press"
        );
        assert!(
            self.service
                .calls()
                .iter()
                .all(|r| r.body["method"] != "fleet.setting_publish")
        );
    }

    fn publishes(&self) -> Vec<service::Request> {
        publications(&self.service).collect()
    }

    #[track_caller]
    fn await_publish(&mut self, expected: &str) {
        let service = &self.service;
        until(&mut self.rt, expected, |_| {
            publications(service).count() == 1
        });
    }

    fn check_prompt(&self) {
        assert_eq!(
            *self.prompts.lock().unwrap(),
            [AppConfirmAction::ApproveGrant {
                targets: AppConfirmTargets::EveryComputer,
                summary: SUMMARY.into(),
            }]
        );
    }
}

fn publications(service: &Service) -> impl Iterator<Item = service::Request> {
    service
        .calls()
        .into_iter()
        .filter(|r| r.operation() == "fleet.setting_publish")
}

fn install_pair(s: &mut App, epoch: u64, samples: &Samples) {
    let pair = settings::ShowPair {
        shown: settings::decode_show(samples.here.to_string().as_bytes()).unwrap(),
        above: settings::decode_show(samples.fleet.to_string().as_bytes()).unwrap(),
    };
    let schema = settings::decode_schema(samples.schema.to_string().as_bytes()).unwrap();
    install_control_pair(&mut s.data, &limits::key(), schema, pair);
    s.data.sign_ins_transport_epoch = Some(epoch);
    Shown::quiet(&mut s.data.settings_reads).transport = Transport::Restored(epoch);
}

#[derive(Clone, Copy)]
enum Input {
    Keyboard,
    Pointer,
    Assistive,
}

impl Input {
    fn press(self, rt: &mut Runtime<App>, button: &str) {
        match self {
            Self::Keyboard => {
                assert!(rt.accessibility_action(button, accesskit::Action::Focus, None));
                key(rt, Key::Enter, Mods::default());
            }
            Self::Pointer => click(rt, rect_of(rt, button).unwrap()),
            Self::Assistive => {
                assert!(rt.accessibility_action(button, accesskit::Action::Click, None));
                rt.frame(0.);
            }
        }
    }
}

fn assert_prepared(w: &Window) {
    let transcript = w.service.calls();
    let calls = &transcript[w.before_review..];
    assert_eq!(
        calls.len(),
        6,
        "expected six comparison calls, got {:?}",
        calls
            .iter()
            .map(service::Request::operation)
            .collect::<Vec<_>>()
    );
    assert!(calls.iter().all(|r| r.channel == 0));
    // The schema, local show, and through-fleet show can run concurrently;
    // all must precede the unfiltered status reads that bracket the plan.
    let pair = &calls[..3];
    for expected in [
        json!({"op":"config.schema", "module_id":limits::MODULE}),
        json!({"op":"config.show", "module_id":limits::MODULE}),
        json!({"op":"config.show", "module_id":limits::MODULE, "through":"fleet"}),
    ] {
        assert_eq!(pair.iter().filter(|r| r.body == expected).count(), 1);
    }
    for read in [&calls[3], &calls[5]] {
        assert_eq!(read.body, json!({"op":"config.fleet_status"}));
    }
    assert!(
        calls[4].body
            == json!({"op":"config.plan", "base_generations":{(limits::MODULE):2},
        "edits":[{"module_id":limits::MODULE, "path":DAY, "layer":"fleet", "set":20}]}),
        "expected one fleet daily limit set on the checked generation"
    );
}

#[test]
fn shared_budget_window_sends_one_confirmed_publication_for_each_input() {
    for input in [Input::Pointer, Input::Keyboard, Input::Assistive] {
        let mut w = Window::new(CheckOutcome::Approved);
        let apply = w.open_review();
        w.no_confirmation();
        assert_prepared(&w);

        input.press(&mut w.rt, &apply);
        until(&mut w.rt, "a routed publication", |_| {
            w.service.calls().len() >= w.before_review + 8
        });
        w.check_prompt();
        let transcript = w.service.calls();
        let calls = &transcript[w.before_review..];
        assert_eq!(calls.len(), 8);
        assert_eq!(calls[6].body["op"], "route.open");
        assert_eq!(calls[6].channel, 0);
        assert_eq!(
            calls[6].body["target"],
            json!({"kind":"management_surface","module_id":"cingulate"})
        );
        w.samples
            .check_publish(&calls[7], &w.public, &w.fingerprint);
        let own = owner(&w.rt.state).unwrap();
        assert!(frame(&w.rt.state, Frame::Saving));
        assert!(
            published(&w.rt.state, own).is_none(),
            "a reply with another correlation settled the review"
        );
        w.service.answer_publish();
        until(&mut w.rt, "the published record", |rt| {
            published(&rt.state, own).is_some()
        });
        assert_eq!(published(&w.rt.state, own).unwrap().key, w.samples.key);
        assert_eq!(
            w.service
                .calls()
                .iter()
                .filter(|r| r.operation() == "fleet.setting_publish")
                .count(),
            1,
            "the app sent another publication after success"
        );
        w.check_prompt();
    }
}

#[test]
fn shared_budget_window_declined_or_unavailable_check_gives_no_handoff() {
    for (outcome, expected) in [
        (CheckOutcome::CancelledOrDeclined, Cause::SignerCancelled),
        (CheckOutcome::Unavailable, Cause::SignerFailed),
    ] {
        let mut w = Window::new(outcome);
        let apply = w.open_review();
        w.no_confirmation();
        Input::Assistive.press(&mut w.rt, &apply);
        until(&mut w.rt, "the refused confirmation", |rt| {
            let Some(active) = rt
                .state
                .data
                .approval_keys
                .shared_reviews
                .active
                .values()
                .next()
            else {
                return false;
            };
            matches!(&active.opening, Some(Opening::Reviewed(review)) if matches!(review.state(),
                ReviewState::NotApprovable { cause } if std::mem::discriminant(cause) == std::mem::discriminant(&expected)))
        });
        w.check_prompt();
        assert_prepared(&w);
    }
}

#[test]
fn shared_budget_window_wrong_record_reply_does_not_publish_or_retry_on_its_own() {
    let mut samples = Samples::new();
    samples.published["result"]["record_id"] = json!("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
    let mut w = Window::with_reply(CheckOutcome::Approved, samples);
    let apply = w.open_review();
    Input::Keyboard.press(&mut w.rt, &apply);
    until(&mut w.rt, "a routed publication", |_| {
        w.service.calls().len() >= w.before_review + 8
    });
    w.service.answer_publish();
    until(
        &mut w.rt,
        "an unconfirmed publication and a proof read",
        |rt| frame(&rt.state, Frame::Unknown) && w.service.calls().len() >= w.before_review + 9,
    );
    let own = owner(&w.rt.state).unwrap();
    assert!(published(&w.rt.state, own).is_none());
    w.service.answer_proof();
    until(
        &mut w.rt,
        "a publication proved by the status reply",
        |rt| published(&rt.state, own).is_some(),
    );
    assert_eq!(published(&w.rt.state, own).unwrap().key, w.samples.key);
    let calls = w.service.calls();
    assert_eq!(
        calls[w.before_review + 8].body,
        json!({"op":"config.fleet_status"})
    );
    assert_eq!(
        calls
            .iter()
            .filter(|r| r.body["method"] == "fleet.setting_publish")
            .count(),
        1
    );
    w.check_prompt();
}

#[test]
fn shared_budget_window_cannot_call_with_an_absent_or_mismatched_epoch_report() {
    for missing in [true, false] {
        let mut w = Window::new(CheckOutcome::Approved);
        show_shared(&mut w.rt);
        w.capture_delivery_baseline(1);
        stage(&mut w.rt);
        let live = w.rt.state.live.as_ref().unwrap();
        assert!(
            live.shared_consumer(&w.rt.state.data).is_some(),
            "the test consumer must first admit calls"
        );
        w.rt.update(|s, _| {
            s.data.sign_ins_transport_epoch = (!missing).then_some(w.epoch + 1);
        });
        review(&mut w.rt);
        // It waits ten seconds for this computer's approvals before it says so.
        for _ in 0..11 {
            w.rt.frame(1.);
        }
        until(&mut w.rt, "an unavailable review", |rt| {
            owner(&rt.state)
                .and_then(|own| view(&rt.state, own))
                .is_some_and(|v| matches!(v.frame, Frame::Offline(_, _)))
        });
        assert!(
            w.rt.state.live.as_ref().unwrap().here_conn().is_some(),
            "this is not a disconnected-window test"
        );
        assert!(
            w.rt.state
                .live
                .as_ref()
                .unwrap()
                .shared_consumer(&w.rt.state.data)
                .is_none()
        );
        w.no_confirmation();
        assert_eq!(
            w.service.calls().len(),
            w.before_review,
            "the unchecked link got another shared call"
        );
    }
}

#[test]
fn shared_budget_publication_not_given_to_the_connection_is_notsent() {
    let (live, _link) = LinkControl::start();
    let service = Service::start(&live.runtime, Samples::new());
    let stale = (
        service.consumer.current_epoch() + 1,
        service.consumer.clone(),
    );
    let request = wire::request(wire::Op::FleetSettingPublish, &json!({}));
    let result = live.runtime.block_on(publish_once(Some(&stale), request));
    assert!(matches!(result, Err(CallError::NotSent(_))));
    assert!(
        service.calls().is_empty(),
        "the stale handoff opened a route"
    );
}

#[test]
fn shared_budget_window_that_only_looks_never_confirms_or_publishes() {
    let mut w = Window::new(CheckOutcome::Approved);
    let apply = w.open_review();
    let rect = rect_of(&w.rt, &apply).unwrap();
    w.rt.update(|s, tx| s.windows.get_mut(tx.window_key()).gate.look_only());
    // A window that has become look-only must refuse Apply even if the UI
    // hasn't removed the old control yet.
    let _ =
        w.rt.accessibility_action(&apply, accesskit::Action::Click, None);
    click(&mut w.rt, rect);
    until(&mut w.rt, "Apply retired from the look-only review", |rt| {
        rect_of(rt, &apply).is_none()
    });
    assert!(
        !w.rt
            .accessibility_action(&apply, accesskit::Action::Click, None)
    );
    key(&mut w.rt, Key::Enter, Mods::default());
    w.no_confirmation();
    assert_prepared(&w);
}

#[test]
fn the_opening_catalog_identifies_the_live_connection_without_a_reconnect() {
    use crate::source::{Data, connection, module_catalog};

    let (live, link) = LinkControl::start();
    let service = Service::start(&live.runtime, Samples::new());
    let consumer = &service.consumer;
    let events = connection::watch(consumer);
    let epoch = consumer.current_epoch();
    assert!(live.consumer.set(consumer.clone()).is_ok());
    let mut data = Data::new(Link::Connecting);
    let mut files = Shown::<crate::chat::files::Files>::default();
    link.attempt()
        .send(Link::Connected {
            modules: 0,
            ready: 0,
        })
        .unwrap();
    link.wait_for_wake();
    live.take(&mut data, &mut files);
    assert!(live.shared_consumer(&data).is_none());

    // Let the opening catalog establish the connection for both readers.
    let catalog = serde_json::from_value(json!({"generation": 1, "modules": []})).unwrap();
    let watch = live.runtime.spawn(module_catalog::follow(
        consumer.clone(),
        live.out.clone(),
        events,
        epoch,
        catalog,
        crate::source::approval_key::operator_local::Readiness::for_run(true),
        None,
    ));
    while data.app_confirm_advertised.is_none() {
        link.wait_for_wake();
        live.take(&mut data, &mut files);
    }
    watch.abort();
    assert_eq!(data.sign_ins_transport_epoch, Some(epoch));
    assert!(data.settings_reads.transport == Transport::Restored(epoch));
    let (current, owner) = live.shared_consumer(&data).unwrap();
    assert_eq!(current, epoch);
    assert!(Arc::ptr_eq(&owner, consumer));
    assert!(!data.profile_restored, "startup is not a reconnect");
    assert_eq!(publications(&service).count(), 0);
}

#[test]
fn shared_budget_service_supplies_the_same_pair_the_editor_holds() {
    let (live, _link) = LinkControl::start();
    let samples = Samples::new();
    let service = Service::start(&live.runtime, samples.clone());
    let client = &service.consumer;
    live.runtime.block_on(async {
        let schema = client
            .config_schema(limits::MODULE)
            .await
            .expect("typed schema response");
        let here = client
            .config_show(limits::MODULE, None, None)
            .await
            .expect("typed local show response");
        let fleet = client
            .config_show(limits::MODULE, None, Some(ConfigThrough::Fleet))
            .await
            .expect("typed fleet show response");
        assert!(
            settings::schema_of(schema).unwrap()
                == settings::decode_schema(samples.schema.to_string().as_bytes()).unwrap()
        );
        assert!(
            settings::show_of(here).unwrap()
                == settings::decode_show(samples.here.to_string().as_bytes()).unwrap()
        );
        assert!(
            settings::show_of(fleet).unwrap()
                == settings::decode_show(samples.fleet.to_string().as_bytes()).unwrap()
        );
    });
}

#[test]
fn shared_budget_second_window_raises_the_owner_without_opening_a_review_in_either_order() {
    for secondary_owns in [false, true] {
        let mut w = Window::new(CheckOutcome::Approved);
        crate::windows::let_tests_open_windows();
        w.rt.update(crate::windows::new_window);
        w.rt.frame(0.);
        let keys = w.rt.shared_window_keys();
        assert_eq!(keys.len(), 1);
        let secondary = Some(keys[0].to_owned());
        in_window(&mut w.rt, secondary.as_deref(), |rt| {
            rt.update(|s, tx| s.open_view("Analytics", tx));
        });
        let (first, second) = if secondary_owns {
            (secondary.as_deref(), None)
        } else {
            (None, secondary.as_deref())
        };
        in_window(&mut w.rt, first, |rt| {
            show_shared(rt);
            stage(rt);
        });
        let owner_window = w.rt.state.windows.id_of(first.or(crate::state::FIRST));
        let owner_key = w.rt.state.windows.key(owner_window).to_owned();
        in_window(&mut w.rt, second, show_shared);
        w.capture_delivery_baseline(2);
        crate::dialog::one_holder::take_raised();
        in_window(&mut w.rt, second, review);
        assert_eq!(
            crate::dialog::one_holder::take_raised().as_slice(),
            [owner_key.as_str()]
        );
        let id = w.rt.state.windows.id_of(second.or(crate::state::FIRST));
        assert!(w.rt.state.windows.get(id).dialog.is_none());
        assert!(
            owner(&w.rt.state).is_none(),
            "a second window opened a review for the first window's draft"
        );

        in_window(&mut w.rt, first, |rt| {
            review(rt);
            ready(rt, &w.service);
        });
        let own = owner(&w.rt.state).unwrap();
        assert_eq!(own.window, owner_window);

        in_window(&mut w.rt, second, |rt| {
            let review = control(rt, "budget-shared-review-").key.unwrap();
            Input::Assistive.press(rt, &review);
        });
        assert_eq!(crate::dialog::one_holder::take_raised(), [owner_key]);
        assert!(w.rt.state.windows.get(id).dialog.is_none());
        assert_eq!(owner(&w.rt.state), Some(own));
        w.no_confirmation();
        assert_prepared(&w);
    }
}

fn in_window(rt: &mut Runtime<App>, window: Option<&str>, f: impl FnOnce(&mut Runtime<App>)) {
    if let Some(window) = window {
        rt.with_window(window, f)
            .expect("the shared window is open");
    } else {
        f(rt);
    }
}
