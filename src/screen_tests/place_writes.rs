use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use alfonso_core::gate::Gate;
use alfonso_core::panes::quotas;
use alfonso_core::wire::Op;
use alfonso_core::wire::saved_reset::Target;
use rune::accesskit::Action;
use rune::{Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::{click, rect_of, settle, top_of, window_of};
use crate::dialog::{Dialog, usage_account::reset_key};
use crate::holder::pane_key;
use crate::panes::quotas::row_key;
use crate::source::place_writes::Calls;
use crate::state::{App, Options};
use crate::views::Component;

mod check_arrivals;
mod check_retry;
mod check_seats;
mod check_times;
mod check_windows;
mod checks;
mod flow_toggle;

const FLOW: &str = "flow-phone-owned";
const CODEX: &str = "synthetic-codex-id";
const RESET: &[u8] = include_bytes!("../../fixtures/quota-wire-v2/success-reset.json");
const UNINSTALLED: &[u8] = include_bytes!("../../fixtures/flows-phone-v1/uninstall.json");
const REFUSED: &[u8] = include_bytes!("../../fixtures/quota-wire-v2/error-provider_refused.json");

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "alfonso-resets-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self) -> PathBuf {
        self.0.join("saved-resets.json")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Clone, Default)]
struct Recorded(Rc<RefCell<Vec<(Op, Value)>>>);

impl Recorded {
    fn sender(
        &self,
        mut answer: impl FnMut(Op, &Value) -> Option<Result<Vec<u8>, CallError>> + 'static,
    ) -> Calls {
        let calls = self.clone();
        Box::new(move |op, params| {
            calls.0.borrow_mut().push((op, params.clone()));
            answer(op, &params)
        })
    }

    fn requests(&self) -> Vec<(Op, Value)> {
        self.0.borrow().clone()
    }

    fn ids(&self) -> Vec<String> {
        self.0
            .borrow()
            .iter()
            .map(|(op, entry)| {
                assert_eq!(*op, Op::InsulaUseSavedReset);
                entry["request_id"].as_str().unwrap().to_owned()
            })
            .collect()
    }
}

fn window(
    folder: &Folder,
    pane: Component,
    size: (f32, f32),
    calls: Calls,
    script: bool,
) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, tx| {
        *s = App::with_config(
            Options {
                sample: true,
                ..Options::default()
            },
            Some(&folder.0),
            script,
        );
        match pane {
            Component::Quotas => crate::live_quotas_scene(s),
            Component::FlowDetails => {
                crate::live_flows_readings(s);
                s.show_view_keyed("Flows");
            }
            _ => unreachable!(),
        }
        s.place_write_calls = Some(calls);
        tx.focus(pane_key(pane_id(s, pane)), false);
    });
    rt.window_focus(true);
    rt.update(|s, _| {
        if script {
            s.windows.first_mut().gate.look_only();
        } else {
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        }
    });
    settle(&mut rt, 4);
    rt
}

fn pane_id(s: &App, component: Component) -> u64 {
    s.shown_panes(crate::state::FIRST)
        .into_iter()
        .find(|(_, kind)| *kind == component)
        .unwrap()
        .0
}

fn flow_window(folder: &Folder, calls: Calls, script: bool) -> Runtime<App> {
    window(
        folder,
        Component::FlowDetails,
        (1728., 1080.),
        calls,
        script,
    )
}

fn quota_window(folder: &Folder, calls: Calls, script: bool) -> Runtime<App> {
    let mut rt = window(folder, Component::Quotas, (1728., 1080.), calls, script);
    pick_reset(&mut rt, &target());
    rt
}

fn key(key: Key) -> KeyEvent {
    KeyEvent {
        key,
        mods: Mods::default(),
    }
}

fn tap(rt: &mut Runtime<App>, which: Key) {
    rt.key(key(which.clone()));
    rt.frame(0.);
    rt.key_up(key(which));
    rt.frame(0.);
}

pub(super) fn physical(rt: &mut Runtime<App>, letter: char, pressed: bool, repeat: bool) {
    let code = match letter {
        'x' => PhysicalKeyCode::KeyX,
        '\n' => PhysicalKeyCode::Enter,
        _ => unreachable!(),
    };
    rt.physical_key_input(
        PhysicalInput::Key {
            key: code,
            mods: Mods::default(),
            text: None,
            consumed_mods: Mods::default(),
            pressed,
            repeat,
        },
        key(if letter == '\n' {
            Key::Enter
        } else {
            Key::Text(letter.to_string())
        }),
        (letter != '\n').then_some(letter),
    );
    rt.frame(0.);
}

fn button(rt: &Runtime<App>) -> [f32; 4] {
    rect_of(
        rt,
        &format!(
            "flow-{}-uninstall",
            pane_id(&rt.state, Component::FlowDetails)
        ),
    )
    .unwrap()
}

fn click_uninstall(rt: &mut Runtime<App>) {
    click(rt, button(rt));
}

fn click_uninstall_edge(rt: &mut Runtime<App>, left: bool) {
    let [x, y, w, h] = button(rt);
    click(rt, [x + if left { 8. } else { w - 8. }, y, 0., h]);
}

fn wait(rt: &mut Runtime<App>, seconds: f64) {
    let frames = (seconds * 100.).round() as u64;
    for _ in 0..frames {
        rt.frame(0.01);
    }
}

fn wrapped_uninstall(_: Op, _: &Value) -> Option<Result<Vec<u8>, CallError>> {
    Some(Ok(serde_json::to_vec(
        &json!({"result": serde_json::from_slice::<Value>(UNINSTALLED).unwrap()}),
    )
    .unwrap()))
}

#[test]
fn the_computer_check_precedes_a_screen_reader_write_not_its_first_arming_press() {
    for mode in ["physical", "pointer", "screen reader", "logical"] {
        let folder = Folder::new();
        let calls = Recorded::default();
        let mut rt = flow_window(&folder, calls.sender(wrapped_uninstall), false);
        checks::record_checks(&mut rt);
        let button = checks::uninstall_key(&rt);
        for confirmed in [false, true] {
            match mode {
                "physical" => {
                    physical(&mut rt, 'x', true, false);
                    physical(&mut rt, 'x', false, false);
                }
                "pointer" => click_uninstall_edge(&mut rt, confirmed),
                "logical" => tap(&mut rt, Key::Text("x".into())),
                _ => {
                    assert!(rt.accessibility_action(&button, Action::Click, None));
                    rt.frame(0.);
                }
            }
            if !confirmed {
                assert!(checks::asks(&mut rt).is_empty());
                assert!(calls.requests().is_empty());
                assert!(rt.state.data.flows.armed.is_some());
            }
        }
        if matches!(mode, "physical" | "pointer") {
            assert!(checks::asks(&mut rt).is_empty());
            assert_eq!(
                calls.requests(),
                [(Op::BasalFlowUninstall, json!({"flow_id": FLOW}))]
            );
        } else {
            assert!(
                calls.requests().is_empty(),
                "{mode} sent before confirmation"
            );
            assert_eq!(
                checks::summaries(&mut rt),
                [(checks::SUMMARY.to_owned(), false)]
            );
            assert!(checks::answer(&mut rt, 0, checks::confirmed()));
            settle(&mut rt, 5);
            assert_eq!(
                calls.requests(),
                [(Op::BasalFlowUninstall, json!({"flow_id": FLOW}))]
            );
        }
    }
}

#[test]
fn the_computer_check_waits_for_the_original_window_to_settle_not_a_different_window() {
    for mode in ["returned", "late", "another window", "moved", "new page"] {
        let folder = Folder::new();
        let calls = Recorded::default();
        let mut rt = flow_window(&folder, calls.sender(wrapped_uninstall), false);
        checks::record_checks(&mut rt);
        checks::open_check(&mut rt);
        rt.update(|s, tx| {
            s.windows.first_mut().gate.unsettle();
            crate::gate::focus(s, false, tx);
        });
        rt.frame(12.);
        assert!(checks::answer(&mut rt, 0, checks::confirmed()));
        rt.frame(0.);
        assert!(calls.requests().is_empty(), "the prompt still has focus");
        match mode {
            "late" => {
                rt.frame(11.);
            }
            "another window" => {
                crate::windows::let_tests_open_windows();
                rt.update(crate::windows::new_window);
                settle(&mut rt, 2);
                let keys = rt.shared_window_keys();
                assert_eq!(keys.len(), 1);
                let other = keys[0].to_owned();
                super::window_draws::in_window(&mut rt, &other, |s, tx| {
                    crate::gate::focus(s, true, tx)
                });
            }
            "moved" => rt.update(|s, _| {
                crate::gate::placed(s, crate::state::FIRST, [10., 10., 1728., 1080.]);
                crate::gate::placed(s, crate::state::FIRST, [11., 10., 1728., 1080.]);
            }),
            "new page" => rt.update(|s, _| s.show_view_keyed("Rooms")),
            _ => {}
        }
        rt.update(|s, tx| crate::gate::focus(s, true, tx));
        rt.frame(0.25);
        assert!(calls.requests().is_empty(), "{mode}: too soon");
        rt.frame(0.4);
        settle(&mut rt, 4);
        assert_eq!(
            calls.requests().len(),
            usize::from(mode == "returned"),
            "{mode}"
        );
    }
}

#[test]
fn a_screen_reader_answer_cannot_be_used_after_the_flow_or_connection_changes() {
    use subc_client_rs::AppConfirmScreenReaderOutcome as Outcome;
    for stop in [
        "another flow",
        "another connection",
        "too late",
        "declined",
        "look-only",
        "reuse",
    ] {
        let folder = Folder::new();
        let calls = Recorded::default();
        let mut rt = flow_window(&folder, calls.sender(wrapped_uninstall), false);
        checks::record_checks(&mut rt);
        checks::open_check(&mut rt);
        let mut outcome = checks::confirmed();
        match stop {
            "another flow" => alfonso_core::panes::flows::pick(
                &mut rt.state.data.flows,
                "flow-phone-other".into(),
            ),
            "another connection" => rt.state.data.sign_ins_transport_epoch = Some(9),
            "too late" => {
                rt.frame(291.);
                assert!(checks::asks(&mut rt)[0].closed());
                assert!(calls.requests().is_empty());
                continue;
            }
            "declined" => {
                outcome = Outcome::Declined {
                    reason: "person".into(),
                    retry_after_ms: None,
                }
            }
            "look-only" => rt.state.windows.first_mut().gate.look_only(),
            "reuse" => outcome = Outcome::Confirmed { window_ms: 900_000 },
            _ => unreachable!(),
        }
        checks::answer(&mut rt, 0, outcome);
        settle(&mut rt, 6);
        assert!(calls.requests().is_empty(), "{stop} sent");
        assert_eq!(checks::asks(&mut rt).len(), 1, "{stop} asked again");
    }
}

#[test]
fn a_held_click_only_uninstalls_the_flow_version_it_started_on() {
    for changed in [false, true] {
        let folder = Folder::new();
        let calls = Recorded::default();
        let mut rt = flow_window(&folder, calls.sender(wrapped_uninstall), false);
        let replace = |rt: &mut Runtime<App>, version| {
            rt.update(|s, _| {
                let list = s.data.flows.lists.get_mut(&None).unwrap().as_mut().unwrap();
                let row = list.flows.iter_mut().find(|f| f.id == FLOW).unwrap();
                row.version = Some(version);
            });
            settle(rt, 4);
        };
        replace(&mut rt, 1);
        click_uninstall_edge(&mut rt, true);
        wait(&mut rt, 0.6);
        assert!(rt.state.data.flows.armed.is_some());
        crate::gate::take_attempted();
        let [x, y, w, h] = button(&rt);
        let (x, y) = (x + w - 8., y + h / 2.);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.frame(0.);
        assert!(calls.requests().is_empty());
        replace(&mut rt, if changed { 2 } else { 1 });
        let [a, b, width, height] = button(&rt);
        assert!((a..a + width).contains(&x) && (b..b + height).contains(&y));
        rt.pointer_up(x, y);
        rt.frame(0.);
        if changed {
            assert!(
                calls.requests().is_empty(),
                "the replacement was removed: {:?}",
                calls.requests()
            );
            assert!(crate::gate::take_attempted().is_empty());
            wait(&mut rt, 0.6);
            click_uninstall_edge(&mut rt, false);
        }
        assert_eq!(
            calls.requests(),
            [(Op::BasalFlowUninstall, json!({"flow_id": FLOW}))]
        );
    }
}

#[test]
fn uninstall_clicks_arm_then_send_once_but_expiry_and_a_new_pick_cancel() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = flow_window(&folder, calls.sender(wrapped_uninstall), false);
    click_uninstall_edge(&mut rt, false);
    assert!(calls.requests().is_empty());
    assert!(rt.state.data.flows.armed.is_some());
    wait(&mut rt, 5.1);
    assert!(rt.state.data.flows.armed.is_none());
    click_uninstall_edge(&mut rt, true);
    assert!(calls.requests().is_empty());
    let list = pane_id(&rt.state, Component::Flows);
    for id in ["other", "owned"] {
        let row = rect_of(&rt, &format!("flow-{list}-flow-phone-{id}")).unwrap();
        click(&mut rt, row);
        assert!(rt.state.data.flows.armed.is_none());
    }
    wait(&mut rt, 0.6);
    click_uninstall_edge(&mut rt, false);
    assert!(calls.requests().is_empty());
    wait(&mut rt, 0.6);
    click_uninstall_edge(&mut rt, true);
    assert_eq!(
        calls.requests(),
        [(Op::BasalFlowUninstall, json!({"flow_id": FLOW}))]
    );
    wait(&mut rt, 6.);
    assert_eq!(calls.requests().len(), 1);
}

/// Frames over `seconds` of the window's clock, a tenth of a second each,
/// each building the window again as any change elsewhere would.
fn kept_frames(rt: &mut Runtime<App>, seconds: f64) {
    for _ in 0..(seconds * 10.).round() as usize {
        rt.invalidate();
        rt.frame(0.1);
    }
}

/// A readied Uninstall reads as readied until the poll lets it go at its
/// time, and as Uninstall from that frame, with the pane kept in between.
#[test]
fn a_readied_uninstall_stays_on_a_kept_pane_until_the_poll_lets_it_go() {
    use alfonso_core::panes::flows::ARMED_FOR;
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = flow_window(&folder, calls.sender(wrapped_uninstall), false);
    assert!(top_of(&rt, "Uninstall").is_some());
    click_uninstall_edge(&mut rt, false);
    assert!(top_of(&rt, "Press again to uninstall").is_some());
    let pane = pane_id(&rt.state, Component::FlowDetails);
    let built = super::pane_cells::builds_of(pane);
    kept_frames(&mut rt, ARMED_FOR.as_secs_f64() - 0.1);
    assert_eq!(
        super::pane_cells::builds_of(pane),
        built,
        "the pane was built while its Uninstall waited"
    );
    assert!(
        top_of(&rt, "Press again to uninstall").is_some(),
        "the readied Uninstall went before its time"
    );
    rt.frame(0.2);
    assert!(top_of(&rt, "Press again to uninstall").is_none());
    assert!(top_of(&rt, "Uninstall").is_some());
    assert!(calls.requests().is_empty());
}

#[test]
fn uninstall_second_press_needs_the_gates_pass() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = flow_window(&folder, calls.sender(wrapped_uninstall), false);
    let x = Key::Text("x".into());
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::just_activated(crate::gate::now(s)));
    click_uninstall(&mut rt);
    tap(&mut rt, x.clone());
    assert!(
        rt.state.data.flows.armed.is_none(),
        "neither button nor x can arm inside the dwell"
    );
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    tap(&mut rt, x.clone());
    assert!(rt.state.data.flows.armed.is_some());
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::just_activated(crate::gate::now(s)));
    tap(&mut rt, x);
    assert!(
        calls.requests().is_empty(),
        "a readied uninstall sent without the gate's pass"
    );
}

#[test]
fn uninstall_does_not_confirm_on_a_double_click_or_repeating_x() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = flow_window(&folder, calls.sender(wrapped_uninstall), false);
    let rect = button(&rt);
    click(&mut rt, rect);
    click(&mut rt, rect);
    assert!(calls.requests().is_empty());
    assert!(rt.state.data.flows.armed.is_some());
    wait(&mut rt, 5.1);
    physical(&mut rt, 'x', true, false);
    assert!(rt.state.data.flows.armed.is_some());
    physical(&mut rt, 'x', true, true);
    assert!(calls.requests().is_empty());
    physical(&mut rt, 'x', false, false);
    physical(&mut rt, 'x', true, false);
    physical(&mut rt, 'x', false, false);
    assert_eq!(calls.requests().len(), 1);
}

#[test]
fn uninstall_failure_draws_the_reason_without_resending() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = flow_window(
        &folder,
        calls.sender(|_, _| {
            Some(Err(CallError::Module(
                serde_json::from_value(json!({
                    "code": "managed_by_core", "message": "pinned management refusal"
                }))
                .unwrap(),
            )))
        }),
        false,
    );
    for (which, code) in [
        (Key::Delete, PhysicalKeyCode::Delete),
        (Key::Backspace, PhysicalKeyCode::Backspace),
    ] {
        rt.key_with(key(which.clone()), code, None);
        rt.frame(0.);
        rt.key_up(key(which));
        rt.frame(0.);
    }
    assert!(
        top_of(
            &rt,
            "Agent Coordination manages this automation, so it can’t be uninstalled here."
        )
        .is_some()
    );
    wait(&mut rt, 6.);
    assert_eq!(
        calls.requests(),
        [(Op::BasalFlowUninstall, json!({"flow_id": FLOW}))]
    );
}

fn target() -> Target {
    Target {
        provider: "codex".into(),
        account: CODEX.into(),
        person: None,
        kind: None,
    }
}

fn reset_button(rt: &Runtime<App>, target: &Target) -> String {
    reset_key(pane_id(&rt.state, Component::Quotas), target)
}

fn reset_label(rt: &Runtime<App>, target: &Target) -> String {
    let key = reset_button(rt, target);
    rt.accessibility_tree()
        .nodes
        .into_iter()
        .find(|(_, node)| node.author_id() == Some(&key))
        .expect("saved reset is in the accessibility tree")
        .1
        .label()
        .expect("saved reset has an accessible label")
        .to_owned()
}

fn assistive_reset(rt: &mut Runtime<App>, target: &Target) {
    let key = reset_button(rt, target);
    assert!(rt.accessibility_action(&key, Action::Click, None));
    rt.frame(0.);
}

fn reset_targets(rt: &Runtime<App>) -> Vec<Target> {
    let s = &rt.state;
    quotas::account_rows(&s.data.quotas)
        .into_iter()
        .filter_map(|id| {
            quotas::account_dialog(
                &s.data.quotas,
                &id,
                &Default::default(),
                s.fleet_model().now,
                s.zone(),
            )
        })
        .flat_map(|dialog| {
            dialog
                .saved
                .into_iter()
                .filter_map(|block| block.control.map(|control| control.target))
        })
        .collect()
}

fn point(rt: &Runtime<App>, target: &Target) -> (f32, f32) {
    let [x, y, w, h] = rect_of(rt, &reset_button(rt, target)).unwrap();
    (x + w / 2., y + h / 2.)
}

fn pointer_down(rt: &mut Runtime<App>, target: &Target) -> (f32, f32) {
    let (x, y) = point(rt, target);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    (x, y)
}

fn pointer_up(rt: &mut Runtime<App>, at: (f32, f32)) {
    rt.pointer_up(at.0, at.1);
    rt.frame(0.);
}

fn pick_reset(rt: &mut Runtime<App>, wanted: &Target) {
    let id = account_id(wanted);
    if !matches!(rt.state.windows.first().dialog.as_ref(), Some(Dialog::UsageAccount(opened)) if opened.id == id)
    {
        if rt.state.windows.first().dialog.is_some() {
            tap(rt, Key::Escape);
        }
        press_account(rt, &id);
    }
    let button = reset_button(rt, wanted);
    rt.update(|_, tx| tx.focus_when_shown(&button, true));
    until(rt, "saved reset button receives focus", |rt| {
        focus(rt, &button)
    });
}

fn account_id(target: &Target) -> quotas::AccountId {
    quotas::AccountId::named(&target.provider, &target.account)
}

fn account_row(rt: &Runtime<App>, id: &quotas::AccountId) -> String {
    row_key(pane_id(&rt.state, Component::Quotas), id)
}

fn press_account(rt: &mut Runtime<App>, id: &quotas::AccountId) {
    let key = account_row(rt, id);
    let rect = rect_of(rt, &key).expect("account row is mounted");
    click(rt, rect);
    until(
        rt,
        "account dialog opens",
        |rt| matches!(rt.state.windows.first().dialog.as_ref(), Some(Dialog::UsageAccount(opened)) if &opened.id == id),
    );
}

fn until(rt: &mut Runtime<App>, waiting_for: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..24 {
        if ready(rt) {
            return;
        }
        rt.frame(0.01);
    }
    assert!(ready(rt), "waiting for {waiting_for}");
}

fn focus(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|element| element.key.as_deref() == Some(key) && element.focused)
}

fn account_row_gets_keys_back(rt: &mut Runtime<App>) {
    if rt.state.windows.first().dialog.is_some() {
        tap(rt, Key::Escape);
    }
    let id = account_id(&target());
    let row = account_row(rt, &id);
    until(rt, "the account row gets its keys back", |rt| {
        focus(rt, &row)
    });
    let rows = quotas::account_rows(&rt.state.data.quotas);
    let next = account_row(rt, quotas::step(&rows, Some(&id), 1).unwrap());
    tap(rt, Key::Down);
    assert!(
        rt.elements()
            .iter()
            .any(|element| element.key.as_deref() == Some(&next) && element.item_selected),
        "the pane's navigation no longer picks an account"
    );
}

#[test]
fn usage_account_opens_with_return_and_focuses_first_hold_button() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = window(
        &folder,
        Component::Quotas,
        (1728., 1080.),
        calls.sender(reset_answer),
        false,
    );
    let id = account_id(&target());
    let rows = quotas::account_rows(&rt.state.data.quotas);
    let index = rows.iter().position(|row| row == &id).unwrap();
    for _ in 0..index {
        tap(&mut rt, Key::Down);
    }
    tap(&mut rt, Key::Enter);
    until(
        &mut rt,
        "the Codex account opens",
        |rt| matches!(rt.state.windows.first().dialog.as_ref(), Some(Dialog::UsageAccount(opened)) if opened.id == id),
    );
    let first = reset_button(&rt, &target());
    until(&mut rt, "the first hold button has keyboard focus", |rt| {
        focus(rt, &first)
    });
    assert!(
        !rt.state.windows.first().holds.is_holding(),
        "opening Return also started a hold"
    );
    assert!(calls.requests().is_empty());
    account_row_gets_keys_back(&mut rt);
}

#[test]
fn usage_account_with_no_reading_still_opens_from_a_press() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = window(
        &folder,
        Component::Quotas,
        (1728., 1080.),
        calls.sender(reset_answer),
        false,
    );
    let unread = rt
        .state
        .data
        .quotas
        .entries
        .iter()
        .find(|row| {
            row.provider == "codex" && row.error_class.as_deref() == Some("credential_rejected")
        })
        .expect("a Codex account with no reading");
    let id = quotas::AccountId::from(unread);
    press_account(&mut rt, &id);
    until(&mut rt, "the no-reading note is drawn", |rt| {
        top_of(rt, "No reading: the sign-in was refused").is_some()
    });
    tap(&mut rt, Key::Escape);
    let row = account_row(&rt, &id);
    until(&mut rt, "Escape restores the unread account row", |rt| {
        focus(rt, &row)
    });
    assert!(calls.requests().is_empty());
}

/// Whether the element keyed `key` holds the keyboard with its ring showing.
fn ringed(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|element| element.key.as_deref() == Some(key) && element.focus_visible)
}

#[test]
fn usage_account_opened_by_a_click_shows_no_ring_and_by_return_shows_it() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = window(
        &folder,
        Component::Quotas,
        (1728., 1080.),
        calls.sender(reset_answer),
        false,
    );
    let id = account_id(&target());
    press_account(&mut rt, &id);
    let first = reset_button(&rt, &target());
    until(&mut rt, "the first hold button has keyboard focus", |rt| {
        focus(rt, &first)
    });
    assert!(
        !ringed(&rt, &first),
        "the dialog a click opened drew a ring"
    );

    tap(&mut rt, Key::Escape);
    let row = account_row(&rt, &id);
    until(&mut rt, "Escape gives the account row the keyboard", |rt| {
        focus(rt, &row)
    });
    tap(&mut rt, Key::Enter);
    until(&mut rt, "Return opens the account again", |rt| {
        focus(rt, &reset_button(rt, &target()))
    });
    assert!(
        ringed(&rt, &reset_button(&rt, &target())),
        "the dialog Return opened drew no ring"
    );
    assert!(calls.requests().is_empty());
}

fn reset_answer(_: Op, _: &Value) -> Option<Result<Vec<u8>, CallError>> {
    Some(Ok(RESET.to_vec()))
}

#[test]
fn a_saved_reset_needs_a_full_hold_by_pointer_or_return_and_repeats_do_not_restart_it() {
    for by_key in [false, true] {
        let folder = Folder::new();
        let calls = Recorded::default();
        let mut rt = quota_window(&folder, calls.sender(reset_answer), false);
        pick_reset(&mut rt, &target());
        let pointer = if by_key {
            physical(&mut rt, '\n', true, false);
            assert!(focus(&rt, &reset_button(&rt, &target())));
            None
        } else {
            Some(pointer_down(&mut rt, &target()))
        };
        assert!(rt.state.windows.first().holds.is_holding());
        wait(&mut rt, 1.25);
        if by_key {
            let progress = rt
                .state
                .windows
                .first()
                .holds
                .progress(&target().hold_key());
            physical(&mut rt, '\n', true, true);
            assert_eq!(
                rt.state
                    .windows
                    .first()
                    .holds
                    .progress(&target().hold_key()),
                progress
            );
        }
        wait(&mut rt, 0.24);
        assert!(calls.requests().is_empty());
        assert!(
            !folder.file().exists(),
            "the hold has not made a decision yet"
        );
        wait(&mut rt, 0.13);
        let request = calls.requests();
        assert_eq!(request.len(), 1);
        assert_eq!(request[0].0, Op::InsulaUseSavedReset);
        assert_eq!(request[0].1["provider"], "codex");
        assert_eq!(request[0].1["account"], CODEX);
        assert!(top_of(&rt, "Reset. This account’s usage starts over now.").is_some());
        if let Some(pointer) = pointer {
            pointer_up(&mut rt, pointer);
        } else {
            account_row_gets_keys_back(&mut rt);
            physical(&mut rt, '\n', false, false);
        }
        assert!(!rt.state.windows.first().holds.is_holding());
    }
}

#[test]
fn same_frame_polls_do_not_finish_a_saved_reset_at_its_deadline() {
    thread_local! {
        static POLLS: std::cell::RefCell<Vec<(f64, bool)>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    for release in [false, true] {
        let folder = Folder::new();
        let calls = Recorded::default();
        let mut rt = quota_window(&folder, calls.sender(reset_answer), false);
        let at = pointer_down(&mut rt, &target());
        let mut started = 0.;
        rt.update_if(|_, tx| {
            started = tx.clock();
            false
        });
        assert!(rt.state.windows.first().holds.is_holding());
        wait(&mut rt, 1.49);
        assert!(calls.requests().is_empty());
        rt.poll = Some(|s, _, tx| {
            let changed = s.poll(tx);
            let first = POLLS.with_borrow_mut(|polls| {
                let first = polls.last().is_none_or(|&(at, _)| at != tx.clock());
                polls.push((tx.clock(), tx.input_waiting()));
                first
            });
            if first {
                tx.request_poll();
            }
            changed
        });
        POLLS.take();
        if release {
            rt.pointer_up(at.0, at.1);
        }
        // Stop at the deadline. Stepping past it can also draw the next
        // frame, when a hold that wasn't released should already act.
        rt.frame(0.01);
        let polls = POLLS.take();
        // A wake just short of the deadline can also poll as time advances
        // to this frame. Count only the polls that actually saw the deadline.
        let at_deadline: Vec<_> = polls
            .iter()
            .copied()
            .filter(|&(at, _)| at >= started + 1.5)
            .collect();
        assert!(
            at_deadline.len() >= 2,
            "Rune polled again before the deadline frame ended: {polls:?}"
        );
        assert!(
            at_deadline.iter().all(|&(at, _)| at == at_deadline[0].0),
            "the deadline polls were in one frame: {polls:?}"
        );
        if !release {
            assert!(
                at_deadline.iter().all(|&(_, pending)| !pending),
                "with no release queued, time alone must defer the reset: {polls:?}"
            );
        }
        assert!(
            calls.requests().is_empty(),
            "a poll in the deadline frame sent a reset"
        );
        assert_eq!(rt.state.windows.first().holds.is_holding(), !release);
        rt.frame(0.01);
        assert_eq!(calls.requests().len(), usize::from(!release));
        assert!(!rt.state.windows.first().holds.is_holding());
        rt.frame(0.01);
        assert_eq!(calls.requests().len(), usize::from(!release));
    }
}

#[test]
fn a_return_hold_needs_its_button_to_keep_focus_from_the_start() {
    for keeps_focus in [true, false] {
        let folder = Folder::new();
        let calls = Recorded::default();
        let mut rt = quota_window(&folder, calls.sender(reset_answer), false);
        pick_reset(&mut rt, &target());
        if !keeps_focus {
            rt.poll = Some(|s, _, tx| {
                let changed = s.poll(tx);
                if s.windows.get(tx.window_key()).holds.is_holding() {
                    // Move to another control before the next hold tick.
                    tx.focus(crate::dialog::CLOSE_BUTTON, true);
                }
                changed
            });
        }
        physical(&mut rt, '\n', true, false);
        if keeps_focus {
            assert!(rt.state.windows.first().holds.is_holding());
            assert!(focus(&rt, &reset_button(&rt, &target())));
        } else {
            until(&mut rt, "Close holds focus and the reset lets go", |rt| {
                focus(rt, crate::dialog::CLOSE_BUTTON)
                    && !rt.state.windows.first().holds.is_holding()
            });
            wait(&mut rt, 3.1);
        }
        assert!(calls.requests().is_empty());
    }
}

#[test]
fn releasing_the_pointer_early_sends_no_saved_reset() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = quota_window(&folder, calls.sender(reset_answer), false);
    let at = pointer_down(&mut rt, &target());
    assert!(rt.state.windows.first().holds.is_holding());
    wait(&mut rt, 0.25);
    pointer_up(&mut rt, at);
    wait(&mut rt, 3.1);
    assert!(
        calls.requests().is_empty(),
        "the early pointer release let a reset through"
    );
    assert!(!rt.state.windows.first().holds.is_holding());
    assert!(!folder.file().exists());
}

#[test]
fn release_escape_movement_focus_loss_and_hiding_cancel_a_return_hold() {
    for why in [
        "release",
        "escape",
        "movement",
        "focus loss",
        "physical focus loss",
        "hidden",
    ] {
        let folder = Folder::new();
        let calls = Recorded::default();
        let mut rt = quota_window(&folder, calls.sender(reset_answer), false);
        rt.update(|s, _| crate::gate::placed(s, crate::state::FIRST, [0., 0., 1728., 1080.]));
        pick_reset(&mut rt, &target());
        physical(&mut rt, '\n', true, false);
        assert!(
            rt.state.windows.first().holds.is_holding(),
            "{why}: never started"
        );
        wait(&mut rt, 0.25);
        match why {
            "release" => physical(&mut rt, '\n', false, false),
            "escape" => tap(&mut rt, Key::Escape),
            "movement" => rt.update(|s, _| {
                crate::gate::placed(s, crate::state::FIRST, [20., 30., 1728., 1080.])
            }),
            "focus loss" => rt.window_focus(false),
            "physical focus loss" => rt.physical_input(PhysicalInput::FocusLost),
            "hidden" => rt.set_live_visible(false),
            _ => unreachable!(),
        }
        wait(&mut rt, 3.1);
        assert!(calls.requests().is_empty(), "{why} let a reset through");
        assert!(
            !rt.state.windows.first().holds.is_holding(),
            "{why} left the hold on"
        );
        assert!(!folder.file().exists());
        rt.set_live_visible(true);
        rt.window_focus(true);
        account_row_gets_keys_back(&mut rt);
    }
}

#[test]
fn a_missing_button_cannot_hold_return_and_leaving_usage_cancels_the_hold() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut small = window(
        &folder,
        Component::Quotas,
        (760., 140.),
        calls.sender(reset_answer),
        false,
    );
    physical(&mut small, '\n', true, false);
    assert!(!small.state.windows.first().holds.is_holding());
    let mut rt = quota_window(&folder, calls.sender(reset_answer), false);
    pick_reset(&mut rt, &target());
    physical(&mut rt, '\n', true, false);
    assert!(rt.state.windows.first().holds.is_holding());
    rt.update(|s, _| s.show_view_keyed("Flows"));
    wait(&mut rt, 3.2);
    assert!(!rt.state.windows.first().holds.is_holding());
    assert!(calls.requests().is_empty());
}

fn hold_key(rt: &mut Runtime<App>) {
    physical(rt, '\n', true, false);
    assert!(rt.state.windows.first().holds.is_holding());
    wait(rt, 3.12);
    physical(rt, '\n', false, false);
}

#[test]
fn confirmed_assistive_activations_send_the_same_saved_reset_as_a_hold() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let target = target();
    // A lost reply keeps the same request ID for the hold, so all bytes can match.
    let mut rt = quota_window(
        &folder,
        calls.sender(|_, _| Some(Err(CallError::OutcomeUnknown("recorded lost reset".into())))),
        false,
    );
    pick_reset(&mut rt, &target);
    assert_eq!(reset_label(&rt, &target), "Hold to reset now");
    assistive_reset(&mut rt, &target);
    assert!(
        calls.requests().is_empty(),
        "first activation sent a saved reset"
    );
    assert!(
        !folder.file().exists(),
        "first activation saved a request ID"
    );
    assert_eq!(reset_label(&rt, &target), quotas::RESET_READY_LABEL);
    assert!(top_of(&rt, "Hold to reset now").is_some());
    assert!(top_of(&rt, quotas::RESET_READY_LABEL).is_none());

    // At the second the computer asks the person, and the one after that
    // spends the reset.
    crate::source::screen_reader::played::person_agrees(&mut rt);
    assistive_reset(&mut rt, &target);
    assert!(calls.requests().is_empty(), "sent before it was confirmed");
    assistive_reset(&mut rt, &target);
    let assistive = calls.requests();
    assert_eq!(assistive.len(), 1);
    assert_eq!(assistive[0].0, Op::InsulaUseSavedReset);
    assert_eq!(assistive[0].1["provider"], target.provider);
    assert_eq!(assistive[0].1["account"], target.account);
    assert_eq!(reset_label(&rt, &target), "Hold to reset now");

    hold_key(&mut rt);
    let both = calls.requests();
    assert_eq!(both.len(), 2);
    assert_eq!(both[1].0, assistive[0].0);
    assert_eq!(
        serde_json::to_vec(&both[1].1).unwrap(),
        serde_json::to_vec(&assistive[0].1).unwrap()
    );
}

#[test]
fn a_saved_reset_confirmation_expires_without_input_and_the_next_click_readies_again() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = quota_window(&folder, calls.sender(reset_answer), false);
    let target = target();
    assert!(rt.wake_deadline().is_none());
    assistive_reset(&mut rt, &target);
    assert!(
        rt.wake_deadline().is_some(),
        "readiness must wake an idle window"
    );
    rt.frame(quotas::RESET_READY_FOR.as_secs_f64() - 0.1);
    assert_eq!(reset_label(&rt, &target), quotas::RESET_READY_LABEL);
    rt.frame(0.2);
    assert_eq!(reset_label(&rt, &target), "Hold to reset now");
    assert!(rt.wake_deadline().is_none());

    assistive_reset(&mut rt, &target);
    assert!(calls.requests().is_empty());
    assert_eq!(reset_label(&rt, &target), quotas::RESET_READY_LABEL);
}

/// A readied saved reset keeps its "activate again" name until the poll
/// lets it go at its time, with the pane kept in between.
#[test]
fn a_readied_saved_reset_keeps_its_name_on_a_kept_pane_until_the_poll_lets_it_go() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = quota_window(&folder, calls.sender(reset_answer), false);
    let target = target();
    assistive_reset(&mut rt, &target);
    assert_eq!(reset_label(&rt, &target), quotas::RESET_READY_LABEL);
    let pane = pane_id(&rt.state, Component::Quotas);
    let built = super::pane_cells::builds_of(pane);
    kept_frames(&mut rt, quotas::RESET_READY_FOR.as_secs_f64() - 0.1);
    assert_eq!(
        super::pane_cells::builds_of(pane),
        built,
        "the pane was built while its reset waited"
    );
    assert_eq!(reset_label(&rt, &target), quotas::RESET_READY_LABEL);
    rt.frame(0.2);
    assert_eq!(reset_label(&rt, &target), "Hold to reset now");
    assert!(calls.requests().is_empty());
}

#[test]
fn closing_an_account_cancels_its_saved_reset_confirmation() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = quota_window(&folder, calls.sender(reset_answer), false);
    let first = target();
    let other = reset_targets(&rt)
        .into_iter()
        .find(|target| target.provider == "claude")
        .unwrap();
    assistive_reset(&mut rt, &first);
    assert_eq!(reset_label(&rt, &first), quotas::RESET_READY_LABEL);
    pick_reset(&mut rt, &other);
    assistive_reset(&mut rt, &other);
    assert!(calls.requests().is_empty());
    assert_eq!(reset_label(&rt, &other), quotas::RESET_READY_LABEL);
    pick_reset(&mut rt, &first);
    assert_eq!(reset_label(&rt, &first), "Hold to reset now");
    assistive_reset(&mut rt, &first);
    assert!(calls.requests().is_empty());
    assert_eq!(reset_label(&rt, &first), quotas::RESET_READY_LABEL);
}

#[test]
fn pointer_space_and_return_never_ready_a_saved_reset() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = quota_window(&folder, calls.sender(reset_answer), false);
    let target = target();
    let button = reset_button(&rt, &target);
    let rect = rect_of(&rt, &button).unwrap();
    click(&mut rt, rect);
    assert_eq!(
        reset_label(&rt, &target),
        "Hold to reset now",
        "pointer click readied the reset"
    );
    assert!(!rt.state.windows.first().holds.is_holding());

    rt.update(|_, tx| tx.focus(&button, false));
    rt.frame(0.);
    assert!(focus(&rt, &button));
    for (key, name) in [(Key::Text(" ".into()), "Space"), (Key::Enter, "Return")] {
        tap(&mut rt, key);
        assert_eq!(
            reset_label(&rt, &target),
            "Hold to reset now",
            "{name} readied the reset"
        );
    }
    assert!(calls.requests().is_empty());
}

#[test]
fn a_running_hold_blocks_assistive_reset_and_completion_clears_readiness() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = quota_window(&folder, calls.sender(reset_answer), false);
    let (target, other) = claude_targets(&rt);
    pick_reset(&mut rt, &target);
    let normal_label = reset_label(&rt, &target);
    let other_label = reset_label(&rt, &other);
    assistive_reset(&mut rt, &target);
    let at = pointer_down(&mut rt, &target);
    assert!(rt.state.windows.first().holds.is_holding());
    assistive_reset(&mut rt, &other);
    assistive_reset(&mut rt, &target);
    assert!(calls.requests().is_empty());
    assert_eq!(reset_label(&rt, &other), other_label);
    assert_eq!(reset_label(&rt, &target), quotas::RESET_READY_LABEL);

    wait(&mut rt, 3.12);
    pointer_up(&mut rt, at);
    assert_eq!(calls.requests().len(), 1, "the hold lost its authorization");
    assert_eq!(reset_label(&rt, &target), normal_label);
    assistive_reset(&mut rt, &target);
    assert_eq!(calls.requests().len(), 1);
    assert_eq!(reset_label(&rt, &target), quotas::RESET_READY_LABEL);
}

#[test]
fn the_sender_sees_the_chosen_id_on_disk_and_a_definite_outcome_closes_it() {
    let folder = Folder::new();
    let path = folder.file();
    let attempts_file = path.clone();
    let calls = Recorded::default();
    let mut rt = quota_window(
        &folder,
        calls.sender(move |_, params| {
            let disk: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            let entry = &disk[&target().key()];
            assert_eq!(entry["id"], params["request_id"]);
            assert_eq!(entry["first_pressed_ms"], check_retry::FIRST);
            reset_answer(Op::InsulaUseSavedReset, params)
        }),
        false,
    );
    check_retry::clock(&mut rt, check_retry::FIRST);
    pick_reset(&mut rt, &target());
    hold_key(&mut rt);
    assert_eq!(calls.requests().len(), 1);
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(attempts_file).unwrap()).unwrap(),
        json!({})
    );
}

#[cfg(target_os = "linux")]
#[test]
fn a_write_failure_sends_no_saved_reset() {
    use std::os::unix::ffi::OsStrExt;

    let folder = Folder::new();
    // Linux accepts the final pathname, but cannot create the longer sibling
    // used to replace it atomically. This works even for a privileged test user.
    let mut deep = folder.0.clone();
    while deep.as_os_str().as_bytes().len() < 3800 {
        deep.push("d".repeat(180));
    }
    let remaining = 4070 - deep.join("saved-resets.json").as_os_str().as_bytes().len();
    deep.push("d".repeat(remaining - 1));
    fs::create_dir_all(&deep).unwrap();
    let calls = Recorded::default();
    let mut rt = quota_window(&folder, calls.sender(reset_answer), false);
    rt.update(|s, _| *s.reset_files = Some(crate::source::place_writes::reset_files(&deep)));
    pick_reset(&mut rt, &target());
    hold_key(&mut rt);
    assert!(
        calls.requests().is_empty(),
        "the sender was called without an id on disk"
    );
    assert!(rt.elements().iter().any(|e| {
        e.text
            .as_ref()
            .is_some_and(|t| t.contains("nothing was sent"))
    }));
}

#[test]
fn a_lost_reset_reuses_its_id_on_the_next_hold_and_after_reopening_the_window() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let lost = |_, _: &Value| Some(Err(CallError::OutcomeUnknown("recorded lost reset".into())));
    let mut rt = quota_window(&folder, calls.sender(lost), false);
    let time = check_retry::clock(&mut rt, check_retry::FIRST);
    pick_reset(&mut rt, &target());
    hold_key(&mut rt);
    assert!(rt.elements().iter().any(|e| {
        e.text
            .as_ref()
            .is_some_and(|t| t.starts_with("The reply was lost"))
    }));
    assert_eq!(calls.ids().len(), 1);
    wait(&mut rt, 10.);
    assert_eq!(
        calls.ids().len(),
        1,
        "a lost reply must not resend on its own"
    );
    time.set(check_retry::FIRST + check_retry::DAY - 2);
    hold_key(&mut rt);
    assert_eq!(calls.ids().len(), 2);
    assert_eq!(calls.ids()[0], calls.ids()[1]);
    drop(rt);
    let mut restarted = quota_window(&folder, calls.sender(reset_answer), false);
    check_retry::clock(&mut restarted, check_retry::FIRST + check_retry::DAY - 1);
    assert_eq!(calls.ids().len(), 2, "opening the window must not resend");
    pick_reset(&mut restarted, &target());
    hold_key(&mut restarted);
    assert_eq!(calls.ids().len(), 3);
    assert_eq!(calls.ids()[0], calls.ids()[2]);
}

#[test]
fn a_hold_does_not_reuse_a_settled_reset_id() {
    let folder = Folder::new();
    let key = target().key();
    fs::write(
        folder.file(),
        json!({&key: {"id": "open-id", "first_pressed_ms": check_retry::FIRST}}).to_string(),
    )
    .unwrap();
    let calls = Recorded::default();
    let mut rt = quota_window(&folder, calls.sender(reset_answer), false);
    check_retry::clock(&mut rt, check_retry::FIRST);
    pick_reset(&mut rt, &target());
    hold_key(&mut rt);
    assert_eq!(calls.ids(), ["open-id"]);
    drop(rt);
    let mut rt = quota_window(&folder, calls.sender(reset_answer), false);
    check_retry::clock(&mut rt, check_retry::FIRST);
    pick_reset(&mut rt, &target());
    hold_key(&mut rt);
    assert_eq!(calls.ids().len(), 2);
    assert!(calls.ids()[1].starts_with("desk-"));
}

#[test]
fn a_reset_in_flight_blocks_a_hold_on_another_kind_of_the_same_account() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = quota_window(&folder, calls.sender(|_, _| None), false);
    let (first, other) = claude_targets(&rt);
    pick_reset(&mut rt, &first);
    hold_key(&mut rt);
    assert!(top_of(&rt, "Resetting…").is_some());
    let at = pointer_down(&mut rt, &other);
    wait(&mut rt, 3.2);
    pointer_up(&mut rt, at);
    assert!(!rt.state.windows.first().holds.is_holding());
    assert_eq!(calls.ids().len(), 1);
}

#[test]
fn an_in_flight_reset_refuses_assistive_activation_for_the_entire_account() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = quota_window(&folder, calls.sender(|_, _| None), false);
    let (first, other) = claude_targets(&rt);
    pick_reset(&mut rt, &first);
    let (first, other) = (&first, &other);
    let other_label = reset_label(&rt, other);
    crate::source::screen_reader::played::person_agrees(&mut rt);
    assistive_reset(&mut rt, first);
    assistive_reset(&mut rt, first);
    let first_key = reset_button(&rt, first);
    let other_key = reset_button(&rt, other);
    assert!(rt.accessibility_action(&first_key, Action::Click, None));
    // Queue another activation before the next draw can disable the buttons.
    assert!(rt.accessibility_action(&other_key, Action::Click, None));
    rt.frame(0.);
    assert!(top_of(&rt, "Resetting…").is_some());
    assert_eq!(reset_label(&rt, other), other_label);
    for key in [first_key, other_key] {
        assert!(!rt.accessibility_action(&key, Action::Click, None));
    }
    rt.frame(0.);
    assert_eq!(calls.ids().len(), 1);
}

fn claude_targets(rt: &Runtime<App>) -> (Target, Target) {
    let mut targets = reset_targets(rt)
        .into_iter()
        .filter(|target| target.provider == "claude");
    let first = targets.next().expect("Claude offers resets");
    let other = targets
        .find(|target| target.account == first.account)
        .expect("Claude offers two kinds");
    (first, other)
}

#[test]
fn a_script_window_neither_uninstalls_nor_saves_or_sends_a_reset() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut flows = flow_window(&folder, calls.sender(wrapped_uninstall), true);
    click_uninstall(&mut flows);
    tap(&mut flows, Key::Text("x".into()));
    assert!(flows.state.data.flows.armed.is_none());
    let mut quotas = quota_window(&folder, calls.sender(reset_answer), true);
    for _ in 0..2 {
        assistive_reset(&mut quotas, &target());
        assert_eq!(reset_label(&quotas, &target()), "Hold to reset now");
    }
    let at = pointer_down(&mut quotas, &target());
    wait(&mut quotas, 3.2);
    pointer_up(&mut quotas, at);
    pick_reset(&mut quotas, &target());
    physical(&mut quotas, '\n', true, false);
    wait(&mut quotas, 3.2);
    assert!(calls.requests().is_empty());
    assert!(!quotas.state.windows.first().holds.is_holding());
    assert!(!folder.file().exists());
}

#[test]
fn usage_at_rest_and_after_release_has_no_wake_and_the_hold_only_wakes_for_ticks() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = quota_window(&folder, calls.sender(reset_answer), false);
    assert!(rt.wake_deadline().is_none());
    let at = pointer_down(&mut rt, &target());
    let first = rt.wake_deadline().expect("a hold tick");
    wait(&mut rt, 0.1);
    let later = rt.wake_deadline().expect("the next hold tick");
    assert!((0.09..=0.16).contains(&(later - first)));
    pointer_up(&mut rt, at);
    wait(&mut rt, 0.1);
    assert!(rt.wake_deadline().is_none());
}

#[test]
fn a_definite_reset_refusal_draws_cores_failed_tone() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = quota_window(
        &folder,
        calls.sender(|_, _| {
            Some(Err(CallError::Module(
                serde_json::from_slice(REFUSED).unwrap(),
            )))
        }),
        false,
    );
    pick_reset(&mut rt, &target());
    hold_key(&mut rt);
    let reason = rt
        .elements()
        .into_iter()
        .find(|element| {
            element.text.as_deref()
                == Some("OpenAI refused the reset: “synthetic provider refusal”")
        })
        .unwrap();
    assert_eq!(reason.text_color, Some(rt.state.palette.danger));
}

#[test]
fn a_screen_reader_can_confirm_uninstall_but_leaving_the_details_cancels_it() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = flow_window(&folder, calls.sender(|_, _| None), false);
    checks::record_checks(&mut rt);
    let button = checks::uninstall_key(&rt);
    assert!(rt.accessibility_action(&button, Action::Click, None));
    rt.frame(0.);
    assert!(rt.state.data.flows.armed.is_some());
    rt.update(|s, _| s.show_view_keyed("Rooms"));
    settle(&mut rt, 2);
    assert!(rt.state.data.flows.armed.is_none());
    rt.update(|s, _| s.show_view_keyed("Flows"));
    settle(&mut rt, 2);
    assert!(rt.accessibility_action(&button, Action::Click, None));
    rt.frame(0.);
    assert!(calls.requests().is_empty());
    assert!(rt.accessibility_action(&button, Action::Click, None));
    rt.frame(0.);
    assert!(calls.requests().is_empty());
    assert_eq!(checks::asks(&mut rt).len(), 1);
    assert!(checks::answer(&mut rt, 0, checks::confirmed()));
    settle(&mut rt, 2);
    assert_eq!(calls.requests().len(), 1);
    assert!(top_of(&rt, "Uninstalling…").is_some());
}

#[test]
fn a_reset_release_queued_on_the_deadline_wins_and_a_screen_reader_cannot_start_a_hold() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = quota_window(&folder, calls.sender(reset_answer), false);
    assistive_reset(&mut rt, &target());
    wait(&mut rt, 3.1);
    assert!(calls.requests().is_empty());
    assert!(!rt.state.windows.first().holds.is_holding());
    let (x, y) = pointer_down(&mut rt, &target());
    assert!(rt.state.windows.first().holds.is_holding());
    wait(&mut rt, 1.49);
    rt.pointer_up(x, y);
    // Advance less than one frame so Rune delivers the queued release in
    // the same poll as the deadline, rather than splitting the step in two.
    rt.frame(0.011);
    wait(&mut rt, 0.1);
    assert!(
        calls.requests().is_empty(),
        "the timer beat the release in its own frame"
    );
    assert!(!rt.state.windows.first().holds.is_holding());
}

#[test]
fn a_reset_hold_does_not_take_focus_back_after_the_keyboard_has_left_its_button() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = quota_window(&folder, calls.sender(reset_answer), false);
    let (first, next) = claude_targets(&rt);
    pick_reset(&mut rt, &first);
    physical(&mut rt, '\n', true, false);
    assert!(focus(&rt, &reset_button(&rt, &first)));
    tap(&mut rt, Key::Tab);
    let next = reset_button(&rt, &next);
    until(&mut rt, "Tab moves to the next hold button", |rt| {
        focus(rt, &next)
    });
    wait(&mut rt, 3.2);
    assert!(calls.requests().is_empty());
    assert!(!rt.state.windows.first().holds.is_holding());
    assert!(focus(&rt, &next));
}

/// The pinned usage read the Usage place starts from (`live_quota_readings`),
/// with `edit` applied to its rows, landed as a read lands.
fn quota_read(s: &mut App, edit: impl FnOnce(&mut [Value])) {
    use alfonso_core::wire::quota::{Event, reply};
    let mut usage: Value = serde_json::from_slice(include_bytes!(
        "../../fixtures/quota-wire-v1/usage-get.json"
    ))
    .unwrap();
    let rows = usage["result"].as_array_mut().unwrap();
    let claude = rows
        .iter_mut()
        .find(|row| row["provider"] == "claude")
        .unwrap();
    claude["savedResets"] = serde_json::from_slice(include_bytes!(
        "../../fixtures/quota-wire-v3/usage-get-row-saved-resets.json"
    ))
    .unwrap();
    rows.insert(
        3,
        serde_json::from_slice(include_bytes!(
            "../../fixtures/quota-wire-v2/usage-get-row-before.json"
        ))
        .unwrap(),
    );
    edit(rows);
    usage["completeProviders"] = json!(["codex"]);
    s.data.quotas.apply(Event::Read(
        reply(&serde_json::to_vec(&usage).unwrap()).unwrap(),
    ));
}

/// The pinned flow list (`live_flows_readings`) with `edit` applied to its
/// flows, landed as a list read lands.
fn flows_read(s: &mut App, edit: impl FnOnce(&mut Vec<Value>)) {
    use alfonso_core::wire::flows;
    let mut overview: Value =
        serde_json::from_str(include_str!("../../fixtures/flows-phone-v1/overview.json")).unwrap();
    edit(overview["flows"].as_array_mut().unwrap());
    s.data
        .flows
        .apply_list(None, Ok(flows::overview(&overview).unwrap()));
}

/// Settles the window until it is at rest, applies `change` as a read
/// lands, and checks that the frame after it built pane `component` again,
/// so its controls act on what it shows after the change. Drops what the
/// gate passed until then.
fn change_under(rt: &mut Runtime<App>, component: Component, change: impl FnOnce(&mut App)) {
    use super::pane_cells::{after_change, assert_kept};
    assert_kept(rt);
    let pane = pane_id(&rt.state, component);
    let built = after_change(rt, change);
    assert!(
        built.contains(&pane),
        "the change did not build the pane again: {built:?}"
    );
    crate::gate::take_authorized();
}

fn press_at(rt: &mut Runtime<App>, (x, y): (f32, f32)) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
}

#[test]
fn uninstall_readied_on_a_flow_a_read_then_removed_sends_nothing() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = flow_window(&folder, calls.sender(wrapped_uninstall), false);
    click_uninstall_edge(&mut rt, false);
    assert!(rt.state.data.flows.armed.is_some());
    let at = button(&rt);
    change_under(&mut rt, Component::FlowDetails, |s| {
        flows_read(s, |flows| {
            for flow in flows.iter_mut().filter(|flow| flow["flow_id"] == FLOW) {
                flow["state"] = "removed".into();
            }
        })
    });
    wait(&mut rt, 0.6);
    click(&mut rt, [at[0] + 8., at[1], 0., at[3]]);
    wait(&mut rt, 0.6);
    click(&mut rt, [at[0] + at[2] - 8., at[1], 0., at[3]]);
    assert_eq!(calls.requests(), []);
    assert_eq!(crate::gate::take_authorized(), []);
}

#[test]
fn uninstall_after_a_read_changed_the_flow_uninstalls_the_flow_shown() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = flow_window(&folder, calls.sender(wrapped_uninstall), false);
    click_uninstall_edge(&mut rt, false);
    change_under(&mut rt, Component::FlowDetails, |s| {
        flows_read(s, |flows| {
            for flow in flows.iter_mut().filter(|flow| flow["flow_id"] == FLOW) {
                flow["state"] = "disabled".into();
            }
        })
    });
    assert!(
        rt.state.data.flows.armed.is_some(),
        "the read kept it readied"
    );
    wait(&mut rt, 0.6);
    click_uninstall_edge(&mut rt, true);
    assert_eq!(
        calls.requests(),
        [(Op::BasalFlowUninstall, json!({"flow_id": FLOW}))]
    );
    assert_eq!(
        crate::gate::take_authorized(),
        [alfonso_core::panes::flows::uninstall_operation(FLOW)]
    );
}

/// The Codex account the saved reset stands for is another account in the
/// read that lands, at the same place.
fn codex_moves(rows: &mut [Value]) {
    for row in rows.iter_mut().filter(|row| row["account"] == CODEX) {
        row["account"] = "synthetic-codex-moved".into();
    }
}

fn moved() -> Target {
    Target {
        account: "synthetic-codex-moved".into(),
        ..target()
    }
}

#[test]
fn a_saved_reset_held_after_a_new_read_still_resets_the_open_account() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = quota_window(&folder, calls.sender(reset_answer), false);
    pick_reset(&mut rt, &target());
    let at = point(&rt, &target());
    change_under(&mut rt, Component::Quotas, |s| {
        quota_read(s, |rows| {
            let index = rows.iter().position(|row| row["account"] == CODEX).unwrap();
            rows[index]["accountInfo"]["email"] = "updated@example.com".into();
            rows.rotate_left(index);
        })
    });
    until(
        &mut rt,
        "the new reading is drawn in the open dialog",
        |rt| {
            rt.accessibility_tree().nodes.iter().any(|(_, node)| {
                node.author_id() == Some(crate::dialog::SURFACE)
                    && node.label() == Some("updated@example.com")
            })
        },
    );
    let updated = point(&rt, &target());
    assert_eq!(at, updated);
    press_at(&mut rt, updated);
    let passed = crate::gate::take_authorized();
    wait(&mut rt, 3.15);
    pointer_up(&mut rt, at);
    let request = calls.requests();
    assert_eq!(request.len(), 1, "{request:?}");
    assert_eq!(request[0].0, Op::InsulaUseSavedReset);
    assert_eq!(request[0].1["provider"], "codex");
    assert_eq!(request[0].1["account"], CODEX);
    assert_eq!(passed, [target().operation()], "the hold's operation");
}

#[test]
fn a_saved_reset_held_after_a_read_took_it_away_sends_nothing() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = quota_window(&folder, calls.sender(reset_answer), false);
    pick_reset(&mut rt, &target());
    let at = point(&rt, &target());
    change_under(&mut rt, Component::Quotas, |s| {
        quota_read(s, |rows| {
            for row in rows.iter_mut().filter(|row| row["account"] == CODEX) {
                row["savedResets"] = json!({"availableCount": 0, "credits": []});
            }
        })
    });
    assert!(rect_of(&rt, &reset_button(&rt, &target())).is_none());
    press_at(&mut rt, at);
    wait(&mut rt, 3.15);
    pointer_up(&mut rt, at);
    assert_eq!(calls.requests(), []);
    assert_eq!(crate::gate::take_authorized(), []);
}

#[test]
fn the_account_dialog_closes_after_a_read_removes_its_account() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = quota_window(
        &folder,
        calls.sender(|_, _| Some(Err(CallError::OutcomeUnknown("recorded lost reset".into())))),
        false,
    );
    pick_reset(&mut rt, &target());
    // The first activation readies the account shown before the read.
    assistive_reset(&mut rt, &target());
    assert_eq!(reset_label(&rt, &target()), quotas::RESET_READY_LABEL);
    change_under(&mut rt, Component::Quotas, |s| quota_read(s, codex_moves));
    until(
        &mut rt,
        "the account dialog closes and explains why",
        |rt| {
            rt.state.windows.first().dialog.is_none()
                && top_of(rt, "This account is no longer available.").is_some()
        },
    );
    pick_reset(&mut rt, &moved());
    // The new account was never readied: this activation sends nothing.
    assistive_reset(&mut rt, &moved());
    assert_eq!(
        calls.requests(),
        [],
        "an activation sent for an account not readied"
    );
    crate::source::screen_reader::played::person_agrees(&mut rt);
    assistive_reset(&mut rt, &moved());
    assert_eq!(calls.requests(), [], "sent before it was confirmed");
    assistive_reset(&mut rt, &moved());
    let request = calls.requests();
    assert_eq!(request.len(), 1, "{request:?}");
    assert_eq!(request[0].0, Op::InsulaUseSavedReset);
    assert_eq!(request[0].1["account"], "synthetic-codex-moved");
}
