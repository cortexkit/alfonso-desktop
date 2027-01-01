use std::cell::RefCell;
use std::rc::Rc;

use alfonso_core::gate::{DWELL, Gate, ModelPick, Operation, Press};
use alfonso_core::wire::{Link, Op, head_model, model_change, model_names, stop_all};
use rune::accesskit::Action;
use rune::{ElementInfo, Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime};
use serde_json::{Value, json};
use subc_client_rs::{AppConfirmScreenReaderOutcome as Outcome, CallError};

use super::{Dialog, agent_scenes, model, stop_everything};
use crate::screen_tests::window_draws::in_window;
use crate::screen_tests::{click, let_pass, rect_of, settle, window_of};
use crate::source::agent_dialogs::{ChoiceRead, Reply};
use crate::source::screen_reader::Recorder;
use crate::state::App;
use alfonso_core::panes::stop_all as stop_rules;

const STOP_REPLY: &str = include_str!("../../fixtures/phone-reader-stop-all-v1/03-partial.json");
const MODEL_REPLY: &str = include_str!("../../fixtures/runner-head-set-model-v1/changed.json");
const CHANGE: &str = "change-model";

mod model_moment;
mod quota;

#[test]
fn holding_change_across_a_replacement_pick_sends_neither_model() {
    let (mut rt, id, calls) = window(true, ChangeReply::Refused, StopReply::Partial);
    open_model(&mut rt, &id);
    person(&mut rt);
    press(&mut rt, Key::Up);
    assert!(change_enabled(&rt));
    let [x, y, w, h] = find(&rt, CHANGE).rect;
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    rt.update(|s, _| {
        let Some(Dialog::Model(opened)) = &mut *s.windows.first_mut().dialog else {
            panic!()
        };
        let before = opened.panel.picker.selection().unwrap();
        opened.panel.picker.pick_option(
            alfonso_core::panes::model_dialog::Options::Speed,
            "standard",
        );
        assert_ne!(before, opened.panel.picker.selection().unwrap());
    });
    settle(&mut rt, 3);
    assert!(change_enabled(&rt));
    rt.pointer_up(x, y);
    settle(&mut rt, 4);
    assert!(
        calls.of(Op::CoreRunnerHeadSetModel).is_empty(),
        "held Change sent a replacement speed"
    );
    for _ in 0..15 {
        rt.frame(0.05);
    }
    press_on(&mut rt, CHANGE);
    settle(&mut rt, 4);
    assert_eq!(
        calls.of(Op::CoreRunnerHeadSetModel),
        [
            json!({"agent_id":id,"model":{"provider":"openai","model":"a-head","variant":"medium","service_tier":"standard"}})
        ]
    );
}

#[derive(Clone, Default)]
struct Calls(Rc<RefCell<Vec<(Op, Value)>>>);

impl Calls {
    fn of(&self, op: Op) -> Vec<Value> {
        self.0
            .borrow()
            .iter()
            .filter(|(sent, _)| *sent == op)
            .map(|(_, p)| p.clone())
            .collect()
    }
}

enum ChangeReply {
    Applied,
    Refused,
}
enum StopReply {
    Partial,
    LostThenPartial,
}

fn costs_not_offered() -> CallError {
    CallError::Module(
        serde_json::from_value(json!({
            "code":"unknown_method", "message":"the recorded service predates cost reads"
        }))
        .unwrap(),
    )
}

fn window(hosted: bool, change: ChangeReply, stop: StopReply) -> (Runtime<App>, String, Calls) {
    let mut rt = window_of((1200., 820.));
    let calls = Calls::default();
    let record = calls.clone();
    rt.update(|s, _| {
        let id = agent_scenes::agent(s, hosted);
        s.data.model_names.insert(
            model_names::id("a-head", Some("openai")),
            Some(model_names::ModelName {
                name: "A Head".into(),
                provider: None,
                variant: None,
            }),
        );
        hold_facts(s, &id, |_| ());
        *s.windows.first_mut().focus = id.clone();
        s.show_alone(id);
        let mut stops = 0;
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            record.0.borrow_mut().push((op, params.clone()));
            let response = match op {
                Op::RoutingHeadChoices => {
                    agent_scenes::value(agent_scenes::CHOICES)["reply"].clone()
                }
                Op::CoreRunnerHeadModelChangeCosts => return Err(costs_not_offered()),
                Op::CoreRunnerHeadSetModel => match change {
                    ChangeReply::Refused => {
                        let refusal = agent_scenes::value(agent_scenes::REFUSAL)["reply"].clone();
                        return Err(CallError::Module(serde_json::from_value(refusal).unwrap()));
                    }
                    ChangeReply::Applied => {
                        json!({"result": agent_scenes::value(MODEL_REPLY)["reply"]})
                    }
                },
                Op::OccipitalStopAll => {
                    stops += 1;
                    if matches!(stop, StopReply::LostThenPartial) && stops == 1 {
                        return Err(CallError::OutcomeUnknown(
                            std::io::Error::other("recorded lost answer").into(),
                        ));
                    }
                    agent_scenes::value(STOP_REPLY)
                }
                other => panic!("unexpected request: {}", other.name()),
            };
            Ok(serde_json::to_vec(&response).unwrap())
        }));
    });
    settle(&mut rt, 3);
    let id = rt.state.windows.first().focus.clone();
    (rt, id, calls)
}

/// Holds the recorded chat whose turn runs, with what `more` changes in its page.
fn hold_facts(s: &mut App, agent: &str, more: impl FnOnce(&mut serde_json::Value)) {
    let key = s.data.chat_of(agent).expect("the sample's session");
    let mut page = crate::chat::scenes::reply(include_bytes!(
        "../../fixtures/phone-session-facts-v4/newest-page-model.json"
    ));
    more(&mut page);
    crate::chat::scenes::hold_page(s, &key, &page);
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

fn type_text(rt: &mut Runtime<App>, text: &str) {
    press(rt, Key::Text(text.into()));
}

fn find(rt: &Runtime<App>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("missing element {key}"))
}

fn press_on(rt: &mut Runtime<App>, key: &str) {
    let rect = find(rt, key).rect;
    click(rt, rect);
}

fn line(rt: &Runtime<App>, words: &str) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn model_button(rt: &Runtime<App>, label: &str) {
    assert_eq!(find(rt, CHANGE).label.as_deref(), Some(label));
}

/// Whether the Change model button takes a press: only for a pick, shown
/// in the list, that differs from what the Alfonso uses.
fn change_enabled(rt: &Runtime<App>) -> bool {
    let button = find(rt, CHANGE);
    assert_eq!(button.label.as_deref(), Some("Change model"));
    !button.disabled
}

fn open_model(rt: &mut Runtime<App>, id: &str) {
    rt.update(|s, tx| model::open(s, id, tx));
    settle(rt, 4);
    assert!(
        find(rt, model::SEARCH).focused,
        "typing should find a model at once"
    );
}

fn open_stop(rt: &mut Runtime<App>, id: &str) {
    rt.update(|s, _| {
        stop_everything::open(s, super::one_holder::By::Itself(s.windows.first_id()), id)
    });
    settle(rt, 3);
    assert!(matches!(
        *rt.state.windows.first().dialog,
        Some(Dialog::StopEverything(_))
    ));
}

fn person(rt: &mut Runtime<App>) {
    // These positive checks use a recording sender and the gate's settled
    // test window, not the read-only mode of a window driven for pictures.
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
}

/// What the computer check is asked for a press on Change, and the lines a
/// window says when a check ends without sending.
const SUMMARY: &str = "Change Clio’s model to A Head";
const UNAVAILABLE: &str =
    "This computer can\u{2019}t confirm the action right now. Nothing was sent.";
const CANCELLED: &str = "Action cancelled.";
const ALREADY_OPEN: &str = alfonso_core::panes::computer_check::ALREADY_OPEN;

/// Has the window's computer checks go to a recorded connection, linked
/// and on epoch 8, as they go to the system's in a connected app.
fn record_checks(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        *s.data.link = Link::Connected {
            modules: 4,
            ready: 4,
        };
        s.data.sign_ins_transport_epoch = Some(8);
        s.screen_reader.recorded = Some(Recorder::new(8));
    });
    settle(rt, 2);
}

fn recorder(rt: &mut Runtime<App>) -> &mut Recorder {
    rt.state
        .screen_reader
        .recorded
        .as_mut()
        .expect("the window's checks are recorded")
}

/// Each check asked: its words, and whether its answer may stand for a
/// later action.
fn summaries(rt: &mut Runtime<App>) -> Vec<(String, bool)> {
    recorder(rt)
        .asks
        .iter()
        .map(|asked| (asked.summary.clone(), asked.reuse))
        .collect()
}

/// The lines the window said for its checks, in order.
fn spoken(rt: &mut Runtime<App>) -> Vec<&'static str> {
    recorder(rt)
        .spoken
        .iter()
        .map(|(_, words)| *words)
        .collect()
}

/// The kind of each press the gate let a write through for since the last
/// call.
fn admitted(rt: &mut Runtime<App>) -> Vec<Press> {
    std::mem::take(&mut recorder(rt).admitted)
}

/// Answers check `at` now, by the gate's clock. Whether the window still
/// waited for that answer.
fn answer(rt: &mut Runtime<App>, at: usize, outcome: Outcome) -> bool {
    let now = crate::gate::now(&rt.state);
    recorder(rt).asks[at].answer(outcome, now)
}

/// The computer check takes the keyboard while it asks, and confirms check
/// `at`; the window then comes back and waits out the gate's dwell before
/// it may send. Whether the window still waited for the answer.
fn confirm(rt: &mut Runtime<App>, at: usize) -> bool {
    rt.update(|s, tx| {
        s.windows.first_mut().gate.unsettle();
        crate::gate::focus(s, false, tx);
    });
    let waiting = answer(rt, at, Outcome::Confirmed { window_ms: 0 });
    rt.frame(0.);
    rt.update(|s, tx| crate::gate::focus(s, true, tx));
    rt.frame(DWELL.as_secs_f64() + 0.1);
    settle(rt, 3);
    waiting
}

fn stop_down(rt: &mut Runtime<App>) -> (f32, f32) {
    let [x, y, w, h] = rect_of(rt, stop_everything::BUTTON).unwrap();
    let at = (x + w / 2., y + h / 2.);
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    rt.frame(0.);
    at
}

fn stop_up(rt: &mut Runtime<App>, at: (f32, f32)) {
    rt.pointer_up(at.0, at.1);
    rt.frame(0.);
}

fn seconds(rt: &mut Runtime<App>, seconds: f64) {
    for _ in 0..(seconds * 20.).round() as usize {
        rt.frame(0.05);
    }
}

fn stop_calls(calls: &Calls) -> Vec<Value> {
    calls.of(Op::OccipitalStopAll)
}

/// A hold on Stop everything is timed by the window it started in, and
/// stops what that window's dialog asks: another window's frames neither
/// move it on nor finish it.
#[test]
fn stop_everything_held_in_one_window_finishes_only_there() {
    let (mut rt, id, calls) = window(true, ChangeReply::Refused, StopReply::Partial);
    crate::windows::let_tests_open_windows();
    rt.key(KeyEvent {
        key: Key::Command('n'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    settle(&mut rt, 2);
    let b = rt.shared_window_keys()[0].to_owned();
    let at = rt
        .with_window(&b, |window| {
            window.update(move |s, tx| {
                *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
                stop_everything::open(s, super::one_holder::By::Press(tx), &id);
            });
            settle(window, 3);
            stop_down(window)
        })
        .expect("the second window is open");
    assert!(
        rt.state.windows.get(Some(b.as_str())).holds.is_holding(),
        "B holds Stop everything"
    );
    // A's frames, for longer than the hold, leave B's hold where it was.
    seconds(&mut rt, 4.);
    assert!(
        stop_calls(&calls).is_empty(),
        "A's frames stopped everything"
    );
    assert!(rt.state.windows.get(Some(b.as_str())).holds.is_holding());
    // B's own frames finish it, and stop what B's dialog asked.
    rt.with_window(&b, |window| seconds(window, 4.))
        .expect("the second window is open");
    assert_eq!(
        stop_calls(&calls).len(),
        1,
        "B's hold stopped everything once"
    );
    rt.with_window(&b, |window| stop_up(window, at))
        .expect("the second window is open");
}

#[test]
fn the_chat_model_control_and_transcript_commands_follow_the_focused_alfonso() {
    for hosted in [true, false] {
        let (mut rt, id, calls) = window(hosted, ChangeReply::Refused, StopReply::Partial);
        rt.update(|s, _| {
            let agent = s.model.agents.iter_mut().find(|a| a.id == id).unwrap();
            agent.model = "A model from the fleet".into();
        });
        settle(&mut rt, 2);
        let button = find(&rt, "model");
        assert_eq!(button.role == "button", hosted);
        click(&mut rt, button.rect);
        settle(&mut rt, 3);
        assert_eq!(
            matches!(*rt.state.windows.first().dialog, Some(Dialog::Model(_))),
            hosted
        );
        assert_eq!(calls.of(Op::RoutingHeadChoices).len(), usize::from(hosted));
        press(&mut rt, Key::Escape);
        assert!(rt.state.windows.first().dialog.is_none());
        rt.update(|_, tx| tx.focus(crate::holder::pane_key(2), false));
        settle(&mut rt, 2);
        // After a click the letters go into the message box; Escape makes them
        // the pane's commands again.
        press(&mut rt, Key::Escape);
        type_text(&mut rt, "m");
        assert_eq!(
            matches!(*rt.state.windows.first().dialog, Some(Dialog::Model(_))),
            hosted
        );
        press(&mut rt, Key::Escape);

        // These two rows belong to the live command list, not the built-in sample's
        // list. Stop everything is offered even if there is no runner that can change
        // the Alfonso's model.
        rt.update(|s, _| {
            s.model.source = alfonso_core::model::Source::Live;
            crate::panes::commands::open(s, crate::state::FIRST);
        });
        settle(&mut rt, 3);
        let name = &rt.state.agent(&id).unwrap().name;
        let model = format!("Change {name}’s model…");
        let stop = format!("Stop everything {name} started…");
        type_text(&mut rt, "model");
        assert_eq!(line(&rt, &model).is_some(), hosted);
        if hosted {
            press(&mut rt, Key::Enter);
            assert!(matches!(
                *rt.state.windows.first().dialog,
                Some(Dialog::Model(_))
            ));
            press(&mut rt, Key::Escape);
            rt.update(|s, _| crate::panes::commands::open(s, crate::state::FIRST));
            settle(&mut rt, 3);
        } else {
            press(&mut rt, Key::Escape);
        }
        type_text(&mut rt, "stop everything");
        assert!(line(&rt, &stop).is_some());
        press(&mut rt, Key::Enter);
        assert!(matches!(
            *rt.state.windows.first().dialog,
            Some(Dialog::StopEverything(_))
        ));
        assert!(stop_calls(&calls).is_empty(), "opening is not a stop");
    }
}

/// While another model answers for the plan's, the line names that model,
/// and a press still opens the plan's own picker: it starts on the plan's
/// model, marks it in use, and nothing is changed or sent.
#[test]
fn a_press_on_the_fallback_line_opens_the_plans_picker_and_changes_nothing() {
    let (mut rt, id, calls) = window(true, ChangeReply::Applied, StopReply::Partial);
    let agent = id.clone();
    rt.update(move |s, _| {
        hold_facts(s, &agent, |page| {
            page["fallback"] = json!({
                "requested": "openai/pinned", "answered": "openai/a-head",
                "sinceMs": 1_790_000_000_000_i64, "until": "probe", "remainingReplies": 1,
            });
        });
    });
    settle(&mut rt, 3);
    let button = find(&rt, "model");
    assert_eq!(
        button.label.as_deref(),
        Some("Fallback: A Head. Choose the plan\u{2019}s model.")
    );
    assert_eq!(find(&rt, "model-words").text.as_deref(), Some("A Head"));
    let plan = rt.state.data.details.by_agent[&id].head.clone();
    click(&mut rt, button.rect);
    settle(&mut rt, 4);
    let Some(Dialog::Model(opened)) = &*rt.state.windows.first().dialog else {
        panic!("the press opens the model picker");
    };
    let picked = opened.panel.picker.selection().expect("the list is read");
    assert_eq!(
        (picked.provider.as_str(), picked.model.as_str()),
        ("openai", "pinned"),
        "the pick starts on the plan's model"
    );
    assert!(!opened.panel.picker.differs(), "nothing to change yet");
    let plan_path = find(&rt, &model::choice_key("openai", "pinned")).path;
    let answer_path = find(&rt, &model::choice_key("openai", "a-head")).path;
    assert!(
        rt.elements()
            .into_iter()
            .any(|e| e.path.starts_with(&plan_path) && e.text.as_deref() == Some("In use")),
        "the plan's model is the one in use"
    );
    assert!(
        !rt.elements()
            .into_iter()
            .any(|e| e.path.starts_with(&answer_path) && e.text.as_deref() == Some("In use")),
        "the model answering for now is not"
    );
    assert_eq!(rt.state.data.details.by_agent[&id].head, plan);
    assert!(calls.of(Op::CoreRunnerHeadSetModel).is_empty());
}

#[test]
fn model_choices_read_on_open_mark_the_model_in_use_and_search_in_list_order() {
    let (mut rt, id, calls) = window(true, ChangeReply::Refused, StopReply::Partial);
    open_model(&mut rt, &id);
    assert_eq!(
        calls.of(Op::RoutingHeadChoices),
        [json!({"runner_module":"thalamus-harness", "harness":"opencode2"})]
    );
    let a_head = model::choice_key("openai", "a-head");
    let pinned = model::choice_key("openai", "pinned");
    let a = find(&rt, &a_head);
    let b = find(&rt, &pinned);
    assert!(a.rect[1] < b.rect[1]);
    assert_eq!(a.label.as_deref(), Some("A Head, OpenAI, Subscription"));
    assert_eq!(
        b.label.as_deref(),
        Some("Pinned, OpenAI, Subscription, in use")
    );
    assert_eq!(b.description.as_deref(), Some("openai / pinned"));
    assert!(
        rt.elements()
            .into_iter()
            .any(|e| e.path.contains(&pinned) && e.text.as_deref() == Some("In use"))
    );
    type_text(&mut rt, "OPENAI Head");
    assert_eq!(find(&rt, &a_head).label, a.label);
    assert!(rect_of(&rt, &pinned).is_none());
    type_text(&mut rt, " zzz");
    assert!(line(&rt, "No models match").is_some());
    assert!(line(&rt, "Try a different name or provider.").is_some());
    assert_eq!(calls.of(Op::RoutingHeadChoices).len(), 1);

    // Esc empties the search first, and closes the dialog once it is empty.
    press(&mut rt, Key::Escape);
    assert!(matches!(
        *rt.state.windows.first().dialog,
        Some(Dialog::Model(_))
    ));
    assert!(rect_of(&rt, &pinned).is_some(), "the search was emptied");
    press(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
    rt.update(|s, tx| {
        model::open(s, &id, tx);
        assert!(
            matches!(&*s.windows.get(tx.window_key()).dialog, Some(Dialog::Model(opened)) if opened.panel.picker.rows() == [0, 1])
        );
    });
    settle(&mut rt, 3);
    assert_eq!(
        calls.of(Op::RoutingHeadChoices).len(),
        2,
        "cached choices show before the new read"
    );
}

#[test]
fn a_model_effort_or_speed_pick_changes_the_button_until_the_picks_match_again() {
    let (mut rt, id, calls) = window(true, ChangeReply::Refused, StopReply::Partial);
    open_model(&mut rt, &id);
    assert!(!change_enabled(&rt), "the model in use, as it runs");
    press(&mut rt, Key::Up);
    assert!(change_enabled(&rt));
    press(&mut rt, Key::Down);
    assert!(!change_enabled(&rt));
    press_on(&mut rt, "model-effort-3");
    assert!(change_enabled(&rt));
    assert_eq!(
        find(&rt, "model-effort-3").label.as_deref(),
        Some("Extra high")
    );
    rt.update(|_, tx| tx.focus("model-effort", true));
    settle(&mut rt, 2);
    press(&mut rt, Key::Left);
    press(&mut rt, Key::Left);
    assert!(!change_enabled(&rt));
    press_on(&mut rt, "model-speed-0");
    assert!(change_enabled(&rt));
    rt.update(|_, tx| tx.focus("model-speed", true));
    settle(&mut rt, 2);
    press(&mut rt, Key::Right);
    assert!(!change_enabled(&rt));
    assert!(calls.of(Op::CoreRunnerHeadSetModel).is_empty());
}

#[test]
fn changing_model_sends_nothing_without_the_gate_pass() {
    let (mut rt, id, calls) = window(true, ChangeReply::Refused, StopReply::Partial);
    open_model(&mut rt, &id);
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::just_activated(crate::gate::now(s)));
    press(&mut rt, Key::Up);
    press_on(&mut rt, CHANGE);
    assert!(
        calls.of(Op::CoreRunnerHeadSetModel).is_empty(),
        "an unsettled window sent a model change"
    );
}

#[test]
fn a_real_change_press_names_the_pick_once_but_in_use_double_click_and_repeat_do_not_send() {
    let (mut rt, id, calls) = window(true, ChangeReply::Refused, StopReply::Partial);
    open_model(&mut rt, &id);
    person(&mut rt);
    record_checks(&mut rt);
    press(&mut rt, Key::Enter);
    press_on(&mut rt, CHANGE);
    assert!(
        calls.of(Op::CoreRunnerHeadSetModel).is_empty(),
        "the unchanged pick sent a change"
    );
    press(&mut rt, Key::Up);
    rt.physical_key_input(
        PhysicalInput::Key {
            key: PhysicalKeyCode::Enter,
            mods: Mods::default(),
            text: None,
            consumed_mods: Mods::default(),
            pressed: true,
            repeat: true,
        },
        KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        },
        None,
    );
    settle(&mut rt, 3);
    assert!(
        calls.of(Op::CoreRunnerHeadSetModel).is_empty(),
        "a held Return sent a change"
    );
    let expected = change_operation(&rt, &id, "fast");
    crate::gate::take_authorized();
    rt.state.data.agent_dialogs.held_model_replies = Some(Vec::new());
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(0.);
    // A Return with no physical key behind it asks the computer check, and
    // the change goes once that is confirmed and the window is back.
    assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)]);
    assert!(confirm(&mut rt, 0));
    assert_eq!(crate::gate::take_authorized(), [expected]);
    model_button(&rt, "Changing…");
    let inbox = &mut *rt.state.data.agent_dialogs;
    inbox
        .replies
        .extend(inbox.held_model_replies.take().unwrap());
    settle(&mut rt, 2);
    assert_eq!(calls.of(Op::CoreRunnerHeadSetModel).len(), 1);
    model_button(&rt, "Change model");
    // Press the moved button in the foot, not Return in the search field.
    let button = find(&rt, CHANGE);
    assert!(
        button
            .path
            .starts_with(&(find(&rt, super::FOOT).path + "/"))
    );
    let at = button.rect;
    click(&mut rt, at);
    settle(&mut rt, 2);
    assert_eq!(find(&rt, CHANGE).rect, at);
    click(&mut rt, at);
    settle(&mut rt, 3);
    let request = json!({"agent_id": id,
        "model": {"provider":"openai", "model":"a-head", "variant":"medium", "service_tier":"fast"}});
    assert_eq!(
        calls.of(Op::CoreRunnerHeadSetModel),
        [request.clone(), request],
        "the repeated pointer press sent a third request"
    );
}

#[test]
fn a_refusal_is_shown_and_an_applied_change_updates_the_chat_without_a_new_call() {
    for applied in [false, true] {
        let reply = if applied {
            ChangeReply::Applied
        } else {
            ChangeReply::Refused
        };
        let (mut rt, id, calls) = window(true, reply, StopReply::Partial);
        open_model(&mut rt, &id);
        person(&mut rt);
        record_checks(&mut rt);
        press(&mut rt, Key::Up);
        press(&mut rt, Key::Enter);
        // The Return has no physical key behind it: it sends once the
        // computer check it asks is confirmed and the window is back.
        assert!(confirm(&mut rt, 0));
        assert_eq!(
            calls
                .0
                .borrow()
                .iter()
                .map(|(op, _)| *op)
                .collect::<Vec<_>>(),
            [
                Op::RoutingHeadChoices,
                Op::CoreRunnerHeadModelChangeCosts,
                Op::CoreRunnerHeadSetModel
            ],
            "read the choices and costs, then send one change"
        );
        if applied {
            assert!(rt.state.windows.first().dialog.is_none());
            let named = rt
                .elements()
                .into_iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some("model-words"))
                .and_then(|e| e.text);
            assert!(
                named
                    .as_deref()
                    .is_some_and(|words| words.starts_with("Claude Opus 5.5")),
                "show the model the reply named, not the proposal: {named:?}"
            );
        } else {
            assert!(line(&rt, "The model was not changed: this computer refused.").is_some());
            assert!(matches!(
                *rt.state.windows.first().dialog,
                Some(Dialog::Model(_))
            ));
        }
    }
}

#[test]
fn a_stop_press_let_go_early_sends_nothing() {
    let (mut rt, id, calls) = window(true, ChangeReply::Refused, StopReply::Partial);
    open_stop(&mut rt, &id);
    person(&mut rt);
    let at = stop_down(&mut rt);
    assert!(rt.state.windows.first().holds.is_holding());
    seconds(&mut rt, 1.3);
    assert!(stop_calls(&calls).is_empty());
    stop_up(&mut rt, (at.0 - 260., at.1));
    seconds(&mut rt, 0.5);
    assert!(
        stop_calls(&calls).is_empty(),
        "the early release sent a stop"
    );
    assert!(!rt.state.windows.first().holds.is_holding());
}

#[test]
fn a_full_stop_hold_sends_once_and_draws_core_s_partial_answer() {
    let (mut rt, id, calls) = window(true, ChangeReply::Refused, StopReply::Partial);
    open_stop(&mut rt, &id);
    person(&mut rt);
    let at = stop_down(&mut rt);
    seconds(&mut rt, 1.45);
    assert!(
        stop_calls(&calls).is_empty(),
        "a stop left before 1.5 seconds"
    );
    assert!(line(&rt, "Keep holding…").is_some());
    seconds(&mut rt, 0.25);
    let sent = stop_calls(&calls);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["session"], "head-session");
    assert_eq!(sent[0]["harness"], "opencode2");
    assert_eq!(sent[0]["runId"], "r1");
    assert!(sent[0]["clientRequestId"].as_str().is_some());
    stop_up(&mut rt, at);
    seconds(&mut rt, 3.2);
    assert_eq!(
        stop_calls(&calls),
        sent,
        "not sent again on release or at rest"
    );
    assert!(!rt.state.windows.first().holds.is_holding());
    assert!(line(&rt, "Some of it may still be running.").is_some());
    let answer = stop_all::reply(STOP_REPLY.as_bytes()).unwrap();
    let mut y = 0.;
    for (tone, words) in answer.lines() {
        let drawn = line(&rt, &words).expect(&words);
        assert!(drawn.rect[1] > y, "the order in core's answer");
        y = drawn.rect[1];
        assert_eq!(
            drawn.text_color,
            Some(match tone {
                stop_all::Tone::StillRunning => rt.state.palette.danger,
                _ => rt.state.palette.ink_2,
            })
        );
    }
}

#[test]
fn escape_movement_and_window_focus_loss_cancel_the_stop_hold() {
    for reason in ["escape", "movement", "focus loss"] {
        let (mut rt, id, calls) = window(true, ChangeReply::Refused, StopReply::Partial);
        rt.window_focus(true);
        rt.update(|s, _| crate::gate::placed(s, crate::state::FIRST, [30., 50., 1200., 820.]));
        open_stop(&mut rt, &id);
        person(&mut rt);
        let at = stop_down(&mut rt);
        assert!(rt.state.windows.first().holds.is_holding());
        seconds(&mut rt, 0.25);
        match reason {
            "escape" => press(&mut rt, Key::Escape),
            "movement" => rt.update(|s, _| {
                crate::gate::placed(s, crate::state::FIRST, [100., 90., 1200., 820.])
            }),
            "focus loss" => rt.window_focus(false),
            other => panic!("{other}"),
        }
        settle(&mut rt, 2);
        assert!(
            !rt.state.windows.first().holds.is_holding(),
            "{reason} left the hold on"
        );
        seconds(&mut rt, 3.3);
        assert!(stop_calls(&calls).is_empty(), "{reason} let a stop through");
        stop_up(&mut rt, at);
    }
}

#[test]
fn the_stop_key_can_be_released_or_lose_focus_and_only_a_full_hold_sends() {
    let (mut rt, id, calls) = window(true, ChangeReply::Refused, StopReply::Partial);
    open_stop(&mut rt, &id);
    person(&mut rt);
    let key = |key| KeyEvent {
        key,
        mods: Mods::default(),
    };
    assert!(find(&rt, stop_everything::BUTTON).focused);
    press(&mut rt, Key::Enter);
    assert!(rt.state.windows.first().holds.is_holding());
    seconds(&mut rt, 0.25);
    rt.key_up(key(Key::Enter));
    settle(&mut rt, 2);
    assert!(!rt.state.windows.first().holds.is_holding());
    seconds(&mut rt, 3.3);
    assert!(stop_calls(&calls).is_empty());

    press(&mut rt, Key::Text(" ".into()));
    assert!(rt.state.windows.first().holds.is_holding());
    press(&mut rt, Key::Tab);
    assert!(
        !rt.state.windows.first().holds.is_holding(),
        "the control no longer has the keyboard"
    );
    seconds(&mut rt, 3.3);
    assert!(stop_calls(&calls).is_empty());

    rt.update(|_, tx| tx.focus(stop_everything::BUTTON, true));
    settle(&mut rt, 2);
    press(&mut rt, Key::Text(" ".into()));
    seconds(&mut rt, 3.25);
    rt.key_up(key(Key::Text(" ".into())));
    assert_eq!(stop_calls(&calls).len(), 1);
}

#[test]
fn a_lost_stop_reply_draws_the_retry_and_a_new_hold_reuses_the_id() {
    let (mut rt, id, calls) = window(true, ChangeReply::Refused, StopReply::LostThenPartial);
    open_stop(&mut rt, &id);
    person(&mut rt);
    let at = stop_down(&mut rt);
    seconds(&mut rt, 3.25);
    stop_up(&mut rt, at);
    assert!(line(&rt, "No answer came back. It may have been stopped. Asking again is safe: it asks the same stop.").is_some());
    assert!(line(&rt, "Hold to ask again").is_some());
    let first = stop_calls(&calls);
    assert_eq!(first.len(), 1);
    let at = stop_down(&mut rt);
    seconds(&mut rt, 3.25);
    stop_up(&mut rt, at);
    let second = stop_calls(&calls);
    assert_eq!(
        second,
        [first[0].clone(), first[0].clone()],
        "the retry asks the same stop"
    );
    assert!(line(&rt, "Some of it may still be running.").is_some());
}

/// The turn the lost stop named is over, and another one runs: the dialog says
/// that the stop's turn has ended and offers a new stop, which goes under
/// another id and names the turn that runs now.
#[test]
fn a_lost_stop_whose_turn_ended_offers_a_new_stop_of_the_turn_that_runs() {
    let (mut rt, id, calls) = window(true, ChangeReply::Refused, StopReply::LostThenPartial);
    open_stop(&mut rt, &id);
    person(&mut rt);
    let hold = |rt: &mut Runtime<App>| {
        let at = stop_down(rt);
        seconds(rt, 3.25);
        stop_up(rt, at);
    };
    hold(&mut rt);
    assert!(line(&rt, "Hold to ask again").is_some());
    rt.update(|s, _| {
        let key = s.data.chat_of(&id).unwrap();
        let next = json!({"lastRun": {"runId": "r2", "state": "active"}});
        s.data.chat_stands_now(&key, next);
    });
    settle(&mut rt, 3);
    assert!(line(&rt, "What this stop was for has ended.").is_some());
    assert!(line(&rt, "Hold to ask again").is_none());
    assert!(line(&rt, "Hold to stop everything").is_some());
    assert_eq!(stop_calls(&calls).len(), 1, "nothing goes by itself");
    hold(&mut rt);
    let sent = stop_calls(&calls);
    assert_eq!(sent.len(), 2);
    assert_eq!([&sent[0]["runId"], &sent[1]["runId"]], ["r1", "r2"]);
    assert_ne!(sent[0]["clientRequestId"], sent[1]["clientRequestId"]);
}

#[test]
fn a_script_window_reads_model_choices_but_cannot_change_the_model() {
    let (mut rt, id, calls) = window(true, ChangeReply::Refused, StopReply::Partial);
    person(&mut rt);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    open_model(&mut rt, &id);
    assert_eq!(calls.of(Op::RoutingHeadChoices).len(), 1);
    press(&mut rt, Key::Up);
    press_on(&mut rt, CHANGE);
    press(&mut rt, Key::Enter);
    assert!(calls.of(Op::CoreRunnerHeadSetModel).is_empty());
}

/// With older Chat Views, Model Runner refuses this stop. The question says
/// so before anybody holds a button that would do nothing.
#[test]
fn on_model_runner_the_question_says_what_goes_on_and_offers_no_hold() {
    let (mut rt, id, calls) = window(true, ChangeReply::Refused, StopReply::Partial);
    person(&mut rt);
    let agent = id.clone();
    rt.update(move |s, _| {
        let row = s.data.residences.rows.get_mut(&agent).unwrap();
        row.residence.as_mut().unwrap().harness = "broca".into();
        hold_facts(s, &agent, |_| ());
    });
    open_stop(&mut rt, &id);
    let name = rt.state.agent(&id).unwrap().name.clone();
    let says = |words: &str| crate::screen_tests::top_of(&rt, words).is_some();
    let sender = alfonso_core::wire::transcript::Sender {
        interrupt: true,
        ..Default::default()
    };
    assert!(says(&stop_rules::cannot(&name, "broca", Some(&sender))));
    assert!(!says(stop_rules::EXPLANATION));
    assert!(rect_of(&rt, stop_everything::BUTTON).is_none());
    press(&mut rt, Key::Enter);
    seconds(&mut rt, 3.3);
    assert!(stop_calls(&calls).is_empty());
}

#[test]
fn stop_everything_follows_the_chat_and_losing_the_offer_ends_a_hold() {
    let (mut rt, id, calls) = window(true, ChangeReply::Refused, StopReply::Partial);
    person(&mut rt);
    let offer = |rt: &mut Runtime<App>, offered: bool| {
        rt.update(|s, _| {
            hold_facts(s, &id, |page| page["sender"]["stopAll"] = json!(offered));
        });
        settle(rt, 3);
    };
    offer(&mut rt, false);
    open_stop(&mut rt, &id);
    assert!(rect_of(&rt, stop_everything::BUTTON).is_none());
    offer(&mut rt, true);
    let at = stop_down(&mut rt);
    assert!(rt.state.windows.first().holds.is_holding());
    offer(&mut rt, false);
    assert!(!rt.state.windows.first().holds.is_holding());
    offer(&mut rt, true);
    seconds(&mut rt, 3.3);
    stop_up(&mut rt, at);
    assert!(stop_calls(&calls).is_empty());
    let at = stop_down(&mut rt);
    seconds(&mut rt, 3.3);
    stop_up(&mut rt, at);
    assert_eq!(stop_calls(&calls).len(), 1);
}

#[test]
fn a_script_window_cannot_stop_everything() {
    let (mut rt, id, calls) = window(true, ChangeReply::Refused, StopReply::Partial);
    person(&mut rt);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    open_stop(&mut rt, &id);
    let at = stop_down(&mut rt);
    seconds(&mut rt, 3.3);
    stop_up(&mut rt, at);
    press(&mut rt, Key::Enter);
    seconds(&mut rt, 3.3);
    assert!(
        stop_calls(&calls).is_empty(),
        "a scripted hold stopped everything"
    );
    assert!(!rt.state.windows.first().holds.is_holding());
}

#[test]
fn at_rest_neither_dialog_schedules_a_frame_and_only_the_hold_keeps_ticking() {
    let (mut rt, id, _) = window(true, ChangeReply::Refused, StopReply::Partial);
    crate::screen_tests::quiet_motion(&mut rt);
    open_model(&mut rt, &id);
    // The dialog's first readings arrive over some frames.
    for _ in 0..40 {
        if rt.wake_deadline().is_none() {
            break;
        }
        rt.frame(0.25);
    }
    assert!(rt.wake_deadline().is_none(), "the model dialog is at rest");
    press(&mut rt, Key::Escape);
    open_stop(&mut rt, &id);
    assert!(rt.wake_deadline().is_none(), "Stop everything is at rest");
    person(&mut rt);
    let at = stop_down(&mut rt);
    let next = rt.wake_deadline().expect("the hold needs its first tick");
    seconds(&mut rt, 0.10);
    let later = rt.wake_deadline().expect("the hold needs its next tick");
    assert!((0.05..=0.16).contains(&(later - next)));
    stop_up(&mut rt, at);
    seconds(&mut rt, 0.10);
    assert!(
        rt.wake_deadline().is_none(),
        "a released button needs no more ticks"
    );
}

/// The model picker over routing's pinned plan models and, marked paid for
/// by the token, the models API keys reach. The window's input gate, which
/// admits each press that writes, is settled as a person's window is, so a
/// Return that reached the Change button would send a change.
fn paid_window() -> (Runtime<App>, String, Calls) {
    let (mut rt, id, calls) = window(true, ChangeReply::Refused, StopReply::Partial);
    let record = calls.clone();
    rt.update(|s, _| {
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            record.0.borrow_mut().push((op, params));
            assert_eq!(op, Op::RoutingHeadChoices, "only routing's list is read");
            let mut reply = agent_scenes::value(agent_scenes::CHOICES)["reply"].clone();
            reply["result"]["models"]
                .as_array_mut()
                .unwrap()
                .extend(agent_scenes::paid_models());
            Ok(serde_json::to_vec(&reply).unwrap())
        }));
    });
    person(&mut rt);
    (rt, id, calls)
}

/// The heading inside the group line keyed `group`.
fn heading(rt: &Runtime<App>, group: &str) -> ElementInfo {
    let line = find(rt, group).path;
    rt.elements()
        .into_iter()
        .find(|e| {
            !e.exiting
                && e.key.as_deref() == Some(model::HEADING)
                && e.path.starts_with(&format!("{line}/"))
        })
        .unwrap_or_else(|| panic!("no heading in {group}"))
}

fn paid_shown(rt: &Runtime<App>) -> bool {
    matches!(&*rt.state.windows.first().dialog,
        Some(Dialog::Model(opened)) if opened.panel.picker.paid_shown())
}

fn picked(rt: &Runtime<App>) -> Option<(String, String)> {
    match &*rt.state.windows.first().dialog {
        Some(Dialog::Model(opened)) => opened
            .panel
            .picker
            .selection()
            .map(|to| (to.provider, to.model)),
        _ => None,
    }
}

/// The models paid for by the token hide behind the switch while a plan's
/// model is in use. A press on the switch, a press on its words and Space
/// on the switch each show or hide them, in groups of their own under
/// their billing, and send nothing: the pick in use stays, and the button
/// takes no press. The arrows reach a paid model once it shows.
#[test]
fn models_paid_by_the_token_show_only_while_the_switch_is_on() {
    let (mut rt, id, calls) = paid_window();
    open_model(&mut rt, &id);
    let qwen = model::choice_key("openrouter", "qwen/qwen3-coder");
    let pinned = model::choice_key("openai", "pinned");
    assert!(!paid_shown(&rt));
    assert!(rect_of(&rt, &qwen).is_none());
    assert!(rect_of(&rt, &model::provider_key(Some("openrouter"))).is_none());
    assert_eq!(
        find(&rt, &model::provider_key(None)).label.as_deref(),
        Some("All providers, 2 models")
    );

    press_on(&mut rt, model::PAID);
    assert!(paid_shown(&rt));
    assert_eq!(
        find(&rt, &model::provider_key(None)).label.as_deref(),
        Some("All providers, 8 models")
    );
    let paid_group = heading(&rt, "model-group-openrouter+Pay%20per%20token");
    assert_eq!(
        paid_group.label.as_deref(),
        Some("OpenRouter, Pay per token")
    );
    assert!(find(&rt, &pinned).rect[1] < paid_group.rect[1]);
    assert_eq!(picked(&rt), Some(("openai".into(), "pinned".into())));
    assert!(!change_enabled(&rt));

    // Space on the focused switch hides them again; its words show them.
    rt.update(|_, tx| tx.focus(model::PAID, true));
    settle(&mut rt, 2);
    press(&mut rt, Key::Text(" ".into()));
    assert!(!paid_shown(&rt));
    assert!(rect_of(&rt, &qwen).is_none());
    let words = line(&rt, "Show pay-per-token models").expect("the switch's words");
    click(&mut rt, words.rect);
    settle(&mut rt, 2);
    assert!(paid_shown(&rt));

    // The arrows reach the paid models after the plan's.
    rt.update(|_, tx| tx.focus(model::SEARCH, true));
    settle(&mut rt, 2);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Down);
    assert!(picked(&rt).is_some_and(|(provider, _)| provider == "openrouter"));
    assert!(change_enabled(&rt));
    assert!(
        calls.of(Op::CoreRunnerHeadSetModel).is_empty(),
        "the switch or the arrows sent a change"
    );
}

/// A paid model in use turns the switch on by itself, so its row shows
/// checked; an all-paid list does too.
#[test]
fn a_paid_model_in_use_turns_the_switch_on_and_shows_checked() {
    let (mut rt, id, _) = paid_window();
    rt.update(|s, _| {
        if let Some((_, selection)) = s
            .data
            .details
            .by_agent
            .get_mut(&id)
            .and_then(|read| read.head.as_mut())
        {
            selection.provider = "openrouter".into();
            selection.model = "qwen/qwen3-coder".into();
        }
    });
    open_model(&mut rt, &id);
    assert!(paid_shown(&rt));
    let qwen = find(&rt, &model::choice_key("openrouter", "qwen/qwen3-coder"));
    assert_eq!(
        qwen.label.as_deref(),
        Some("Qwen3 Coder, OpenRouter, Pay per token, in use")
    );
    assert!(
        rt.elements()
            .into_iter()
            .any(|e| e.path.starts_with(&qwen.path) && e.fill == rt.state.palette.picked_wash),
        "the paid model in use is the pick"
    );
}

/// A search that finds models only among those the switch hides says so,
/// offers the button that shows them, and blocks the change: neither Return
/// nor a press sends anything until a model shows.
#[test]
fn a_search_finding_only_hidden_paid_models_offers_to_show_them_and_blocks_change() {
    let (mut rt, id, calls) = paid_window();
    open_model(&mut rt, &id);
    press(&mut rt, Key::Up);
    assert!(
        change_enabled(&rt),
        "a plan model other than the one in use"
    );
    type_text(&mut rt, "kimi");
    assert!(line(&rt, "Only pay-per-token models match").is_some());
    assert!(!change_enabled(&rt));
    press(&mut rt, Key::Enter);
    press_on(&mut rt, CHANGE);
    assert!(calls.of(Op::CoreRunnerHeadSetModel).is_empty());
    assert_eq!(picked(&rt), None, "nothing in sight to send");

    press_on(&mut rt, model::SHOW_PAID);
    assert!(paid_shown(&rt));
    assert_eq!(
        picked(&rt),
        Some((
            "fireworks".into(),
            "accounts/fireworks/models/kimi-k2-instruct".into()
        )),
        "the first model the search shows"
    );
    assert!(change_enabled(&rt));
    assert!(calls.of(Op::CoreRunnerHeadSetModel).is_empty());
}

fn a_head(tier: &str) -> head_model::Selection {
    head_model::Selection {
        variant: Some("medium".into()),
        service_tier: Some(tier.into()),
        ..head_model::Selection::plain("openai", "a-head")
    }
}

fn change_operation(rt: &Runtime<App>, id: &str, tier: &str) -> Operation {
    let destination = crate::source::reach::ChatDestination::of(&rt.state.data, id);
    ModelPick::new(
        format!("{destination:?}"),
        model_change::Target::Fonso(id),
        a_head(tier),
    )
    .operation(&model_change::Moment::Unspecified)
}

/// How many model changes went out.
fn changes(calls: &Calls) -> usize {
    calls.of(Op::CoreRunnerHeadSetModel).len()
}

/// Whether the dialog shows the recorded refusal, as it does once a change
/// has gone out in these windows.
fn refused(rt: &Runtime<App>) -> bool {
    line(rt, "The model was not changed: this computer refused.").is_some()
}

/// The model dialog in a person's window whose computer checks go to a
/// recorded connection, with openai's a-head picked over the model in use,
/// so Change would send a change. The gate's record starts empty. Its
/// effort choices run Low, Medium, High, Extra high, so `model-effort-1`
/// is the one picked; its speeds run Standard, then Fast, the one picked.
fn checked() -> (Runtime<App>, String, Calls) {
    let (mut rt, id, calls) = window(true, ChangeReply::Refused, StopReply::Partial);
    record_checks(&mut rt);
    open_model(&mut rt, &id);
    person(&mut rt);
    press(&mut rt, Key::Up);
    model_button(&rt, "Change model");
    crate::gate::take_attempted();
    crate::gate::take_authorized();
    (rt, id, calls)
}

/// The ways a press reaches Change.
#[derive(Clone, Copy, Debug)]
enum Way {
    /// The person's pointer, on the button.
    Pointer,
    /// The person's Return, its physical key known, in the search field.
    PhysicalKey,
    /// A screen reader's press on the button.
    ScreenReader,
    /// A Return with no physical key behind it, in the search field.
    LogicalKey,
}

impl Way {
    /// Whether the press is the person's own, which sends at once.
    fn direct(self) -> bool {
        matches!(self, Self::Pointer | Self::PhysicalKey)
    }
}

/// Return on the person's keyboard: pressed, let go, or held.
fn physical_return(rt: &mut Runtime<App>, pressed: bool, repeat: bool) {
    rt.physical_key_input(
        PhysicalInput::Key {
            key: PhysicalKeyCode::Enter,
            mods: Mods::default(),
            text: None,
            consumed_mods: Mods::default(),
            pressed,
            repeat,
        },
        KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        },
        None,
    );
    rt.frame(0.);
}

fn focus_search(rt: &mut Runtime<App>) {
    rt.update(|_, tx| tx.focus(model::SEARCH, false));
    settle(rt, 2);
}

/// A press on Change made `way`, and the frames after it.
fn press_change(rt: &mut Runtime<App>, way: Way) {
    match way {
        Way::Pointer => press_on(rt, CHANGE),
        Way::PhysicalKey => {
            focus_search(rt);
            physical_return(rt, true, false);
            physical_return(rt, false, false);
        }
        Way::ScreenReader => {
            assert!(rt.accessibility_action(CHANGE, Action::Click, None));
            rt.frame(0.);
        }
        Way::LogicalKey => {
            focus_search(rt);
            press(rt, Key::Enter);
        }
    }
    settle(rt, 3);
}

/// Queues a click in the middle of `key`. The window processes queued
/// input after its next poll, so two clicks queued here can change a
/// selection and restore it between polls.
fn queue_click(rt: &mut Runtime<App>, key: &str) {
    let [x, y, w, h] = find(rt, key).rect;
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

fn queue_key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
}

/// Routing answers the dialog's read again, with `edit` applied to the
/// models of its pinned list.
fn routing_answers(rt: &mut Runtime<App>, id: &str, edit: impl FnOnce(&mut Vec<Value>)) {
    let mut reply = agent_scenes::value(agent_scenes::CHOICES)["reply"].clone();
    edit(
        reply["result"]["models"]
            .as_array_mut()
            .expect("the pinned list"),
    );
    let choices = head_model::choices(reply.to_string().as_bytes()).expect("the edited list reads");
    let agent = id.to_owned();
    rt.update(move |s, _| {
        let Some(Dialog::Model(opened)) = &*s.windows.first().dialog else {
            panic!("the model dialog is open")
        };
        let read = ChoiceRead {
            opening: opened.opening().to_owned(),
            agent,
            runner: "thalamus-harness".into(),
            harness: Some("opencode2".into()),
        };
        s.data
            .agent_dialogs
            .replies
            .push(Reply::Choices(read, Ok(choices)));
    });
    settle(rt, 3);
}

/// The person's own pointer or keyboard sends the change at once, as
/// before. A screen reader's press, or a Return with no physical key behind
/// it, first asks the person to verify their identity. The prompt names the
/// Fonso and model, and the gate admits nothing before the person confirms.
/// Once the window has been back long enough to accept input, the gate
/// admits the assistive press once. Later frames send nothing more.
#[test]
fn each_kind_of_change_press_sends_at_once_or_after_one_confirmed_check() {
    for way in [
        Way::Pointer,
        Way::PhysicalKey,
        Way::ScreenReader,
        Way::LogicalKey,
    ] {
        let (mut rt, id, calls) = checked();
        press_change(&mut rt, way);
        if way.direct() {
            assert_eq!(summaries(&mut rt), [], "{way:?} asked");
            assert_eq!(admitted(&mut rt), [Press::Direct], "{way:?}");
        } else {
            assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)], "{way:?}");
            assert_eq!(crate::gate::take_attempted(), [], "{way:?} asked the gate");
            assert_eq!(changes(&calls), 0, "{way:?} sent before the answer");
            assert!(!refused(&rt), "{way:?}");
            assert!(confirm(&mut rt, 0), "{way:?}");
            assert_eq!(admitted(&mut rt), [Press::Assistive], "{way:?}");
        }
        assert_eq!(
            crate::gate::take_authorized(),
            [change_operation(&rt, &id, "fast")],
            "{way:?}"
        );
        assert_eq!(changes(&calls), 1, "{way:?}");
        assert!(refused(&rt), "{way:?}: the change's answer is not shown");
        settle(&mut rt, 10);
        rt.frame(1.);
        settle(&mut rt, 3);
        assert_eq!(changes(&calls), 1, "{way:?} sent again");
        assert_eq!(crate::gate::take_authorized(), [], "{way:?}");
        assert_eq!(admitted(&mut rt), [], "{way:?}");
        assert_eq!(spoken(&mut rt), Vec::<&str>::new(), "{way:?}");
    }
}

/// A held Return's repeats, in the search field or on the focused button,
/// and every press in a window a script drives ask no check, pass nothing
/// at the gate and send nothing.
#[test]
fn a_held_return_or_a_scripted_window_asks_nothing_and_sends_nothing() {
    for case in [
        "physical repeat",
        "logical repeat",
        "repeat on the button",
        "script pointer",
        "script key",
        "script screen reader",
    ] {
        let (mut rt, _, calls) = checked();
        match case {
            "physical repeat" => {
                focus_search(&mut rt);
                physical_return(&mut rt, true, true);
            }
            "logical repeat" => {
                focus_search(&mut rt);
                rt.repeat_key(KeyEvent {
                    key: Key::Enter,
                    mods: Mods::default(),
                });
                rt.frame(0.);
            }
            "repeat on the button" => {
                rt.update(|_, tx| tx.focus(CHANGE, true));
                settle(&mut rt, 2);
                physical_return(&mut rt, true, true);
            }
            script => {
                rt.update(|s, _| s.windows.first_mut().gate.look_only());
                press_change(
                    &mut rt,
                    match script {
                        "script pointer" => Way::Pointer,
                        "script key" => Way::LogicalKey,
                        _ => Way::ScreenReader,
                    },
                );
            }
        }
        settle(&mut rt, 4);
        assert_eq!(summaries(&mut rt), [], "{case} asked");
        assert_eq!(crate::gate::take_authorized(), [], "{case}");
        assert_eq!(changes(&calls), 0, "{case} sent");
        assert_eq!(spoken(&mut rt), Vec::<&str>::new(), "{case}");
    }
}

/// A check declined, lost, answered in a way that can't confirm, or not
/// answered within its wait sends nothing. The dialog stays open with the
/// pick and with no line of its own under it, and the window says once
/// why nothing was sent.
#[test]
fn a_check_that_is_not_confirmed_keeps_the_dialog_and_its_pick_and_sends_nothing() {
    for (case, said) in [
        ("declined", CANCELLED),
        ("lost", UNAVAILABLE),
        ("unavailable", UNAVAILABLE),
        ("reusable", UNAVAILABLE),
        ("no answer within the wait", UNAVAILABLE),
    ] {
        let (mut rt, _, calls) = checked();
        press_change(&mut rt, Way::ScreenReader);
        match case {
            "declined" => assert!(answer(
                &mut rt,
                0,
                Outcome::Declined {
                    reason: "person".into(),
                    retry_after_ms: None,
                }
            )),
            "lost" => recorder(&mut rt).asks[0].lose(),
            "unavailable" => assert!(answer(
                &mut rt,
                0,
                Outcome::Unavailable {
                    reason: "busy".into()
                }
            )),
            "reusable" => assert!(answer(
                &mut rt,
                0,
                Outcome::Confirmed { window_ms: 900_000 }
            )),
            _ => {
                let_pass(&mut rt, 291.);
            }
        }
        settle(&mut rt, 4);
        assert_eq!(spoken(&mut rt), [said], "{case}");
        assert!(recorder(&mut rt).asks[0].closed(), "{case}: still waits");
        assert_eq!(crate::gate::take_authorized(), [], "{case}");
        assert_eq!(changes(&calls), 0, "{case} sent");
        let Some(Dialog::Model(opened)) = &*rt.state.windows.first().dialog else {
            panic!("{case} closed the dialog")
        };
        assert_eq!(
            opened.panel.picker.selection(),
            Some(a_head("fast")),
            "{case} changed the pick"
        );
        assert_eq!(opened.panel.picker.note(), None, "{case}");
        model_button(&rt, "Change model");
        settle(&mut rt, 6);
        rt.frame(1.);
        assert_eq!(spoken(&mut rt), [said], "{case}: said again");
        assert_eq!(changes(&calls), 0, "{case} sent later");
    }
}

/// A second press that would need the check, while one waits, asks
/// nothing more and is told a check is already open; the first check still
/// sends once when confirmed.
#[test]
fn a_second_checked_press_while_one_waits_asks_nothing_more() {
    let (mut rt, id, calls) = checked();
    press_change(&mut rt, Way::ScreenReader);
    press_change(&mut rt, Way::LogicalKey);
    press_change(&mut rt, Way::ScreenReader);
    assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)]);
    assert_eq!(spoken(&mut rt), [ALREADY_OPEN, ALREADY_OPEN]);
    assert_eq!(crate::gate::take_attempted(), []);
    assert_eq!(changes(&calls), 0);
    assert!(confirm(&mut rt, 0));
    assert_eq!(admitted(&mut rt), [Press::Assistive]);
    assert_eq!(
        crate::gate::take_authorized(),
        [change_operation(&rt, &id, "fast")]
    );
    assert_eq!(changes(&calls), 1);
}

/// The person's own press while a check waits sends the change once, at
/// once, and ends the check: its answer then has nothing to send.
#[test]
fn a_direct_press_while_a_check_waits_sends_once_and_the_answer_does_nothing() {
    for way in [Way::Pointer, Way::PhysicalKey] {
        let (mut rt, id, calls) = checked();
        press_change(&mut rt, Way::ScreenReader);
        press_change(&mut rt, way);
        assert_eq!(admitted(&mut rt), [Press::Direct], "{way:?}");
        assert_eq!(
            crate::gate::take_authorized(),
            [change_operation(&rt, &id, "fast")],
            "{way:?}"
        );
        assert_eq!(changes(&calls), 1, "{way:?}");
        assert!(recorder(&mut rt).asks[0].cancelled(), "{way:?}");
        assert!(!confirm(&mut rt, 0), "{way:?}: the check still waited");
        assert_eq!(admitted(&mut rt), [], "{way:?}");
        assert_eq!(crate::gate::take_authorized(), [], "{way:?}");
        assert_eq!(changes(&calls), 1, "{way:?} sent again");
        assert_eq!(spoken(&mut rt), Vec::<&str>::new(), "{way:?}");
    }
}

/// Closing the dialog before the answer, or closing it and opening it
/// again with the same pick, leaves the answer nothing to send; the new
/// opening sends only after a press of its own and that press's check.
#[test]
fn closing_or_reopening_the_dialog_leaves_its_check_nothing_to_send() {
    for reopen in [false, true] {
        let (mut rt, id, calls) = checked();
        press_change(&mut rt, Way::ScreenReader);
        if reopen {
            rt.update(|s, tx| {
                super::close_now(s, tx);
                model::open(s, &id, tx);
            });
            settle(&mut rt, 4);
            press(&mut rt, Key::Up);
            model_button(&rt, "Change model");
        } else {
            // The model picked and not sent is asked about first.
            press(&mut rt, Key::Escape);
            press_on(&mut rt, super::discard::DISCARD);
            assert!(rt.state.windows.first().dialog.is_none());
        }
        assert!(!confirm(&mut rt, 0), "reopened {reopen}: the check waited");
        assert_eq!(crate::gate::take_authorized(), [], "reopened {reopen}");
        assert_eq!(changes(&calls), 0, "reopened {reopen}: sent");
        assert_eq!(spoken(&mut rt), Vec::<&str>::new(), "reopened {reopen}");
        if reopen {
            press_change(&mut rt, Way::ScreenReader);
            assert_eq!(summaries(&mut rt).len(), 2, "the new press asks its own");
            assert!(confirm(&mut rt, 1));
            assert_eq!(admitted(&mut rt), [Press::Assistive]);
            assert_eq!(
                crate::gate::take_authorized(),
                [change_operation(&rt, &id, "fast")]
            );
            assert_eq!(changes(&calls), 1);
        }
    }
}

/// Anything that changes the change Change would send, while its check
/// waits, leaves the answer nothing to send: the model the runner holds,
/// another model, effort or speed picked, a search that moves the pick, a
/// routing list that drops or changes it. So does a pick moved away and
/// back, a search that hides the pick and shows it again, and an effort
/// picked and put back, each between two polls of the window, so the
/// window never sees the change.
#[test]
fn a_change_of_what_change_would_send_while_its_check_waits_sends_nothing() {
    for case in [
        "the runner's model",
        "another model",
        "another effort",
        "another speed",
        "a search that moves the pick",
        "a list without the pick",
        "a list that changes the pick",
        "a model away and back between polls",
        "a row away and back between polls",
        "an effort away and back between polls",
        "a search hiding the pick and back between polls",
    ] {
        let (mut rt, id, calls) = checked();
        press_change(&mut rt, Way::ScreenReader);
        match case {
            "the runner's model" => rt.update(|s, _| {
                let read = s.data.details.by_agent.get_mut(&id).unwrap();
                read.head.as_mut().unwrap().1.variant = Some("high".into());
            }),
            "another model" => {
                focus_search(&mut rt);
                press(&mut rt, Key::Down);
            }
            "another effort" => press_on(&mut rt, "model-effort-0"),
            "another speed" => press_on(&mut rt, "model-speed-0"),
            "a search that moves the pick" => {
                focus_search(&mut rt);
                type_text(&mut rt, "pinned");
            }
            "a list without the pick" => routing_answers(&mut rt, &id, |models| {
                models.retain(|model| model["model"] != "a-head");
            }),
            "a list that changes the pick" => routing_answers(&mut rt, &id, |models| {
                models[0]["variants"] = json!(["high", "low", "xhigh"]);
            }),
            "a model away and back between polls" => {
                focus_search(&mut rt);
                queue_key(&mut rt, Key::Down);
                queue_key(&mut rt, Key::Up);
            }
            "a row away and back between polls" => {
                queue_click(&mut rt, &model::choice_key("openai", "pinned"));
                queue_click(&mut rt, &model::choice_key("openai", "a-head"));
            }
            "an effort away and back between polls" => {
                queue_click(&mut rt, "model-effort-0");
                queue_click(&mut rt, "model-effort-1");
            }
            _ => {
                focus_search(&mut rt);
                queue_key(&mut rt, Key::Text("z".into()));
                queue_key(&mut rt, Key::Backspace);
            }
        }
        settle(&mut rt, 4);
        if case.ends_with("between polls") {
            let Some(Dialog::Model(opened)) = &*rt.state.windows.first().dialog else {
                panic!("{case} closed the dialog")
            };
            assert_eq!(
                opened.panel.picker.selection(),
                Some(a_head("fast")),
                "{case}: the pick is not back"
            );
        }
        assert!(!confirm(&mut rt, 0), "{case}: the check still waited");
        assert_eq!(crate::gate::take_authorized(), [], "{case}");
        assert_eq!(changes(&calls), 0, "{case} sent");
        assert_eq!(spoken(&mut rt), Vec::<&str>::new(), "{case}");
    }
}

/// What leaves the change Change would send as it was leaves its check to
/// send once: the keyboard moving within the dialog, the list scrolling,
/// the pick or its effort pressed again, a search that keeps the pick
/// shown, and routing answering with the same list.
#[test]
fn moving_within_the_dialog_or_keeping_the_pick_leaves_its_check_to_send() {
    for case in [
        "focus moves",
        "the list scrolls",
        "the pick pressed again",
        "the effort pressed again",
        "a search that keeps the pick",
        "the same list again",
    ] {
        let (mut rt, id, calls) = checked();
        press_change(&mut rt, Way::ScreenReader);
        match case {
            "focus moves" => {
                rt.update(|_, tx| tx.focus("model-effort", true));
                settle(&mut rt, 2);
                rt.update(|_, tx| tx.focus("model-choices", true));
                settle(&mut rt, 2);
            }
            "the list scrolls" => {
                rt.update(|_, tx| tx.scroll_to_instant("model-choices", 0., 40.));
                settle(&mut rt, 2);
            }
            "the pick pressed again" => press_on(&mut rt, &model::choice_key("openai", "a-head")),
            "the effort pressed again" => press_on(&mut rt, "model-effort-1"),
            "a search that keeps the pick" => {
                focus_search(&mut rt);
                type_text(&mut rt, "head");
                assert!(
                    rect_of(&rt, &model::choice_key("openai", "pinned")).is_none(),
                    "{case}"
                );
            }
            _ => routing_answers(&mut rt, &id, |_| {}),
        }
        settle(&mut rt, 2);
        assert!(
            !recorder(&mut rt).asks[0].closed(),
            "{case} ended the check"
        );
        assert!(confirm(&mut rt, 0), "{case}");
        assert_eq!(admitted(&mut rt), [Press::Assistive], "{case}");
        assert_eq!(
            crate::gate::take_authorized(),
            [change_operation(&rt, &id, "fast")],
            "{case}"
        );
        assert_eq!(changes(&calls), 1, "{case}");
    }
}

/// Showing and hiding paid models leaves a check for an unchanged plan
/// model valid. The switch itself never changes the runner's model.
#[test]
fn showing_and_hiding_paid_models_leaves_the_plan_models_check_to_send() {
    let (mut rt, id, calls) = window(true, ChangeReply::Refused, StopReply::Partial);
    let record = calls.clone();
    rt.update(|s, _| {
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            record.0.borrow_mut().push((op, params));
            match op {
                Op::RoutingHeadChoices => {
                    let mut reply = agent_scenes::value(agent_scenes::CHOICES)["reply"].clone();
                    reply["result"]["models"]
                        .as_array_mut()
                        .unwrap()
                        .extend(agent_scenes::paid_models());
                    Ok(serde_json::to_vec(&reply).unwrap())
                }
                Op::CoreRunnerHeadModelChangeCosts => Err(costs_not_offered()),
                Op::CoreRunnerHeadSetModel => {
                    let refusal = agent_scenes::value(agent_scenes::REFUSAL)["reply"].clone();
                    Err(CallError::Module(serde_json::from_value(refusal).unwrap()))
                }
                other => panic!("unexpected request: {}", other.name()),
            }
        }));
    });
    record_checks(&mut rt);
    open_model(&mut rt, &id);
    person(&mut rt);
    press(&mut rt, Key::Up);
    model_button(&rt, "Change model");
    crate::gate::take_authorized();
    press_change(&mut rt, Way::ScreenReader);
    press_on(&mut rt, model::PAID);
    assert!(paid_shown(&rt));
    assert_eq!(
        find(&rt, &model::provider_key(None)).label.as_deref(),
        Some("All providers, 8 models")
    );
    // Past a double click's time, so the second press is a press of its own.
    rt.frame(0.6);
    press_on(&mut rt, model::PAID);
    assert!(!paid_shown(&rt));
    assert_eq!(
        find(&rt, &model::provider_key(None)).label.as_deref(),
        Some("All providers, 2 models")
    );
    assert_eq!(changes(&calls), 0);
    assert!(
        !recorder(&mut rt).asks[0].closed(),
        "the switch ended the check"
    );
    assert!(confirm(&mut rt, 0));
    assert_eq!(admitted(&mut rt), [Press::Assistive]);
    assert_eq!(
        crate::gate::take_authorized(),
        [change_operation(&rt, &id, "fast")]
    );
    assert_eq!(changes(&calls), 1);
}

/// After a change went out, a later pick and a new press send again: once
/// at once from the person's pointer, or once after that press's own check.
#[test]
fn a_new_pick_after_a_change_went_out_takes_a_new_press_and_sends_once_more() {
    for way in [Way::Pointer, Way::ScreenReader] {
        let (mut rt, id, calls) = checked();
        press_change(&mut rt, way);
        if !way.direct() {
            assert!(confirm(&mut rt, 0), "{way:?}");
        }
        assert_eq!(
            crate::gate::take_authorized(),
            [change_operation(&rt, &id, "fast")],
            "{way:?}"
        );
        assert_eq!(changes(&calls), 1, "{way:?}");
        press_on(&mut rt, "model-speed-0");
        model_button(&rt, "Change model");
        // Past a double click's time, so the new press is a press of its own.
        rt.frame(0.6);
        settle(&mut rt, 2);
        assert_eq!(changes(&calls), 1, "{way:?}: the new pick sent by itself");
        press_change(&mut rt, way);
        if !way.direct() {
            assert_eq!(summaries(&mut rt).len(), 2, "{way:?}");
            assert!(confirm(&mut rt, 1), "{way:?}");
        }
        let standard = change_operation(&rt, &id, "standard");
        assert_eq!(crate::gate::take_authorized(), [standard], "{way:?}");
        assert_eq!(changes(&calls), 2, "{way:?}");
        settle(&mut rt, 6);
        assert_eq!(changes(&calls), 2, "{way:?} sent again");
    }
}

/// Another window becoming active while a check waits ends it: the answer,
/// even once the first window is back, sends nothing.
#[test]
fn a_confirmation_after_another_window_was_active_sends_nothing() {
    let (mut rt, _, calls) = checked();
    press_change(&mut rt, Way::ScreenReader);
    crate::windows::let_tests_open_windows();
    rt.update(crate::windows::new_window);
    settle(&mut rt, 2);
    let second = rt.shared_window_keys()[0].to_owned();
    in_window(&mut rt, &second, |s, tx| crate::gate::focus(s, true, tx));
    rt.with_window(&second, |window| settle(window, 2));
    assert!(recorder(&mut rt).asks[0].cancelled());
    assert!(!confirm(&mut rt, 0), "the check still waited");
    assert_eq!(crate::gate::take_authorized(), []);
    assert_eq!(changes(&calls), 0);
    assert_eq!(spoken(&mut rt), Vec::<&str>::new());
}

/// A local chat can be replaced without changing the model, runner, name
/// or computer. Even a replacement reversed within the same batch of
/// replies must end the check. An identical session read must not.
#[test]
fn the_local_chat_cannot_change_and_return_during_a_model_check() {
    for changed in [false, true] {
        let (mut rt, id, calls) = checked();
        let original = rt.state.data.chat_of(&id).expect("the local session");
        press_change(&mut rt, Way::ScreenReader);
        assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)]);
        rt.update(|s, _| {
            let replace = |s: &mut App, session: &str| {
                let row = s.data.residences.rows.get_mut(&id).unwrap();
                row.residence.as_mut().unwrap().session = Some(session.into());
                s.screen_reader.arrived(&s.data, &s.model);
            };
            if changed {
                replace(s, "another-local-chat");
                assert_ne!(s.data.chat_of(&id).as_ref(), Some(&original));
            }
            replace(s, &original.1);
        });
        assert_eq!(rt.state.data.chat_of(&id), Some(original));
        assert_eq!(changes(&calls), 0);
        settle(&mut rt, 3);
        assert_eq!(confirm(&mut rt, 0), !changed);
        assert_eq!(changes(&calls), usize::from(!changed));
        if changed {
            assert!(crate::gate::take_attempted().is_empty());
            assert!(admitted(&mut rt).is_empty());
        } else {
            assert_eq!(
                crate::gate::take_authorized(),
                [change_operation(&rt, &id, "fast")]
            );
            assert_eq!(admitted(&mut rt), [Press::Assistive]);
        }
    }
}
