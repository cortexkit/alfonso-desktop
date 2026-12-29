//! The Questions row, driven through the real row as the person drives it:
//! the box, the slider by keyboard, pointer and screen reader, Settings' level,
//! Cancel and Save. A stand-in
//! Prefrontal answers the configuration reads and records each
//! `agent.configure`, which are counted apart from the reads.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use alfonso_core::panes::autonomy_level::STOPS;
use alfonso_core::wire::Op;
use alfonso_core::wire::agent_configuration::{Hint, HintKind};
use rune::accesskit::{Action, ActionData};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::dialog::details::scenes;
use crate::dialog::details::tests::{
    Calls, default_reply, element, press, sent, show, text, turn_to, window,
};
use crate::screen_tests::{click, rect_of, settle};

mod paired;

/// How the stand-in answers the next `agent.configure`.
pub(super) enum Answer {
    /// It saves the change and moves the revision on.
    Save,
    /// It refuses with this error frame.
    Refuse(Value),
    /// Its answer can't be read: the change may have been saved.
    Unreadable,
}

/// What the stand-in Prefrontal holds for the Fonso.
pub(super) struct Server {
    pub(super) revision: u64,
    /// The Fonso's own number as the read gives it; `None` leaves the
    /// member out, which means the Fonso follows Settings.
    pub(super) level: Option<Value>,
    pub(super) supported: bool,
    pub(super) answers: VecDeque<Answer>,
}

impl Server {
    pub(super) fn holding(revision: u64, level: Option<Value>) -> Self {
        Self {
            revision,
            level,
            supported: true,
            answers: VecDeque::new(),
        }
    }

    pub(super) fn read(&self) -> Value {
        let mut result = json!({
            "revision": self.revision, "persona": {"id": "reader"},
            "capabilities": [], "flows": [], "skills": []
        });
        if self.supported {
            result["supportsAutonomyLevel"] = json!(true);
        }
        if let Some(level) = &self.level {
            result["autonomyLevel"] = level.clone();
        }
        json!({ "result": result })
    }

    /// Answers one `agent.configure` as the next scripted answer says.
    pub(super) fn configure(&mut self, params: &Value) -> Result<Vec<u8>, CallError> {
        match self.answers.pop_front().unwrap_or(Answer::Save) {
            Answer::Save => {
                self.revision += 1;
                let level = &params["changes"][0]["level"];
                self.level = (!level.is_null()).then(|| level.clone());
                Ok(json!({"result": {"revision": self.revision}})
                    .to_string()
                    .into_bytes())
            }
            Answer::Refuse(frame) => Err(scenes::refusal(frame)),
            Answer::Unreadable => Ok(b"{}".to_vec()),
        }
    }
}

type Held = Rc<RefCell<Server>>;

/// The details window, with the stand-in answering for the Fonso.
fn app(server: Server) -> (Runtime<App>, String, Calls, Held) {
    let (mut rt, agent, calls) = window();
    let server = Rc::new(RefCell::new(server));
    let (seen, held) = (calls.clone(), server.clone());
    rt.update(|s, _| {
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| match op {
            Op::CoreAgentConfiguration => {
                seen.borrow_mut().push((op, params));
                Ok(held.borrow().read().to_string().into_bytes())
            }
            Op::CoreAgentConfigure => {
                seen.borrow_mut().push((op, params.clone()));
                held.borrow_mut().configure(&params)
            }
            _ => default_reply(&seen, op, params),
        }));
    });
    (rt, agent, calls, server)
}

pub(super) fn until(rt: &mut Runtime<App>, what: &str, test: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..80 {
        if test(rt) {
            return;
        }
        settle(rt, 1);
    }
    panic!("never came: {what}");
}

/// A recorded call has no live watch: the watch's first frame is given
/// here, which starts a generation whose read is then made.
pub(super) fn watch_starts(rt: &mut Runtime<App>, agent: &str) {
    let hint = Hint {
        agent: agent.to_owned(),
        kind: HintKind::Resync,
        revision: None,
    };
    rt.update(|s, _| configurations::hinted(&mut s.data, &hint));
    until(rt, "a read under the watch", |rt| {
        writable(&rt.state, agent).is_some()
    });
}

/// The details open, with the Fonso's read current under its watch.
fn ready(server: Server) -> (Runtime<App>, String, Calls, Held) {
    let (mut rt, agent, calls, server) = app(server);
    show(&mut rt, &agent);
    watch_starts(&mut rt, &agent);
    settle(&mut rt, 2);
    (rt, agent, calls, server)
}

pub(super) fn questions(rt: &Runtime<App>) -> &Questions {
    &opened(&rt.state, crate::state::FIRST)
        .expect("the details are open")
        .questions
}

pub(super) fn editor(rt: &Runtime<App>) -> &Editor {
    questions(rt).editor.as_ref().expect("the editor is open")
}

/// What the box shows as typed or chosen here; the number of Settings behind an
/// empty one is [`followed_number`].
pub(super) fn box_text(rt: &Runtime<App>) -> String {
    element(rt, |e| e.key.as_deref() == Some(FIELD))
        .expect("the box is drawn")
        .text
        .unwrap_or_default()
}

/// The number of Settings that stands in the box, if one does.
fn followed_number(rt: &Runtime<App>) -> Option<String> {
    element(rt, |e| e.key.as_deref() == Some(FOLLOWED))?.text
}

pub(super) fn staged(rt: &Runtime<App>) -> Option<Change> {
    editor(rt).draft().change()
}

pub(super) fn level(text: &str) -> Level {
    Level::parse_text(text).unwrap()
}

pub(super) fn configures(calls: &Calls) -> Vec<Value> {
    sent(calls, Op::CoreAgentConfigure)
}

fn reads(calls: &Calls) -> usize {
    sent(calls, Op::CoreAgentConfiguration).len()
}

pub(super) fn slider() -> String {
    level::slider_key(LEVEL)
}

/// Where the knob's centre stands at `value`: the knob is 18 points across.
fn on_slider(rt: &Runtime<App>, value: f32) -> (f32, f32) {
    let [x, y, w, h] = rect_of(rt, &slider()).expect("the slider is drawn");
    (x + 9. + value * (w - 18.), y + h / 2.)
}

fn pull_to_wait(rt: &mut Runtime<App>) {
    let (from, y) = on_slider(rt, 0.9);
    let (to, _) = on_slider(rt, 0.);
    rt.pointer_move(from, y);
    rt.pointer_down(from, y);
    rt.pointer_move(to, y);
    rt.pointer_up(to, y);
    until(rt, "the staged level", |rt| says(rt, Some("0")));
    assert_eq!(staged(rt), Some(Change::Set(Level::MIN)));
}

/// A pointer picks the stop at `at` in the stops: pressed on the track
/// there, nudged and let go, so a press that lands on the knob moves it
/// too.
pub(super) fn pick(rt: &mut Runtime<App>, at: usize) {
    let (x, y) = on_slider(rt, STOPS[at].get() as f32);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + 1., y);
    rt.pointer_move(x, y);
    rt.pointer_up(x, y);
    settle(rt, 3);
}

pub(super) fn tap(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent::from(key));
    settle(rt, 3);
}

pub(super) fn focus(rt: &mut Runtime<App>, key: &str) {
    assert!(rt.accessibility_action(key, Action::Focus, None), "{key}");
    settle(rt, 2);
}

/// Whether the slider stands at `number`. None is the level of Settings.
pub(super) fn says(rt: &Runtime<App>, number: Option<&str>) -> bool {
    use alfonso_core::panes::details_dialog::window::FROM_SETTINGS;
    match number {
        Some(number) => spoken(rt).as_deref() == Some(number),
        None => text(rt, FROM_SETTINGS),
    }
}

/// What a screen reader says the slider is at.
fn spoken(rt: &Runtime<App>) -> Option<String> {
    let tree = rt.accessibility_tree();
    let key = slider();
    tree.nodes
        .iter()
        .find(|(_, node)| node.author_id() == Some(key.as_str()))
        .and_then(|(_, node)| node.value().map(str::to_owned))
}

/// Save's press exactly as shown now, to make later, after what the editor
/// holds has changed under it. A pointer held on Save while it is drawn again
/// never reaches the redrawn button, so only a kept press can show what an
/// earlier drawing's press does.
pub(super) fn held_save(rt: &Runtime<App>) -> impl Fn(&mut App, &mut Tx) + use<> {
    held_save_in(rt, rt.state.windows.id_of(crate::state::FIRST))
}

/// The same, in the window `window`.
fn held_save_in(rt: &Runtime<App>, window: WindowId) -> impl Fn(&mut App, &mut Tx) + use<> {
    let s = &rt.state;
    let opened = opened(s, window).unwrap();
    let painted = {
        let mut button = opened.questions.button.borrow_mut();
        let (last, revision) = &mut *button;
        Painted::bind(
            last,
            revision,
            drawn(s, opened, window),
            alfonso_core::panes::hire::SAVE,
        )
    };
    assert!(painted.painted(), "Save was drawn for this change");
    move |s: &mut App, tx: &mut Tx| press_save(s, &painted, tx)
}

/// The one change a configure carried.
pub(super) fn change_of(params: &Value) -> Value {
    let [change] = params["changes"].as_array().unwrap().as_slice() else {
        panic!("one change: {params}")
    };
    change.clone()
}

#[test]
fn the_row_follows_purpose_and_says_the_saved_choice_without_guessing() {
    let (rt, _, calls, _) = ready(Server::holding(3, None));
    assert!(says(&rt, None));
    let [_, purpose, ..] = rect_of(&rt, "details-purpose-row").unwrap();
    let [_, row, ..] = rect_of(&rt, ROW).unwrap();
    let [_, persona, ..] = rect_of(&rt, "details-persona-row").unwrap();
    assert!(
        purpose < persona && persona < row,
        "Questions comes after who the Fonso is"
    );
    assert!(rect_of(&rt, FIELD).is_some());
    assert!(configures(&calls).is_empty());
    drop(rt);

    let (rt, _, _, _) = ready(Server::holding(3, Some(json!(0.372))));
    assert!(says(&rt, Some("0.372")));
    drop(rt);

    // A service that says nothing of support: no row, and no change.
    let mut older = Server::holding(3, Some(json!(0.372)));
    older.supported = false;
    let (mut rt, agent, calls, _) = app(older);
    show(&mut rt, &agent);
    let hint = Hint {
        agent: agent.clone(),
        kind: HintKind::Resync,
        revision: None,
    };
    rt.update(|s, _| configurations::hinted(&mut s.data, &hint));
    settle(&mut rt, 6);
    assert!(
        rt.state
            .data
            .configurations
            .of(&agent)
            .unwrap()
            .read
            .is_some()
    );
    assert!(
        crate::dialog::details::tests::made_of_shown(&rt),
        "the rest of the details stay"
    );
    assert!(rect_of(&rt, ROW).is_none());
    assert!(rect_of(&rt, FIELD).is_none());
    assert!(configures(&calls).is_empty());
}

#[test]
fn opening_and_moving_focus_read_and_send_nothing_more() {
    let (mut rt, _, calls, _) = ready(Server::holding(3, Some(json!(0.3))));
    let before = reads(&calls);
    let card = rect_of(&rt, ROW);
    press(&mut rt, FIELD);
    assert_eq!(box_text(&rt), "0.3");
    assert_eq!(staged(&rt), None, "an untouched editor stages nothing");
    assert!(!questions(&rt).editing());
    assert_eq!(rect_of(&rt, ROW), card, "nothing comes up to save");
    focus(&mut rt, &slider());
    assert!(
        questions(&rt).editor.is_none(),
        "the box left untouched holds nothing"
    );
    focus(&mut rt, INHERIT);
    focus(&mut rt, FIELD);
    settle(&mut rt, 4);
    assert_eq!(reads(&calls), before);
    assert!(configures(&calls).is_empty());
    // Escape leaves the box before it closes anything.
    tap(&mut rt, Key::Escape);
    assert!(questions(&rt).editor.is_none());
    assert_eq!(box_text(&rt), "0.3");
}

/// A number saved elsewhere while the keyboard rests in the untouched box is
/// the one that typing goes on from.
#[test]
fn an_untouched_box_follows_a_newer_read() {
    let (mut rt, agent, _, held) = ready(Server::holding(3, Some(json!(0.3))));
    focus(&mut rt, FIELD);
    {
        let mut held = held.borrow_mut();
        held.revision = 4;
        held.level = Some(json!(0.6));
    }
    let hint = Hint {
        agent: agent.clone(),
        kind: HintKind::Changed,
        revision: Some(4),
    };
    rt.update(|s, _| configurations::hinted(&mut s.data, &hint));
    until(&mut rt, "the read at revision 4", |rt| {
        held_revision(&rt.state, &agent) == Some(4)
    });
    settle(&mut rt, 3);
    assert_eq!(box_text(&rt), "0.6");
    tap(&mut rt, Key::Text("5".into()));
    assert_eq!(box_text(&rt), "0.65");
    assert_eq!(staged(&rt), Some(Change::Set(level("0.65"))));
}

#[test]
fn keys_and_a_screen_reader_go_on_from_the_exact_number() {
    let (mut rt, _, calls, _) = ready(Server::holding(3, Some(json!(0.372))));
    focus(&mut rt, FIELD);
    focus(&mut rt, &slider());
    assert_eq!(box_text(&rt), "0.372", "focus moves nothing");
    tap(&mut rt, Key::Right);
    assert_eq!(box_text(&rt), "0.4");
    tap(&mut rt, Key::Right);
    assert_eq!(box_text(&rt), "0.45");
    tap(&mut rt, Key::Left);
    tap(&mut rt, Key::Left);
    assert_eq!(box_text(&rt), "0.35");
    tap(&mut rt, Key::PageUp);
    tap(&mut rt, Key::PageUp);
    assert_eq!(box_text(&rt), "0.9", "a page key goes to the next stop");
    assert!(rt.accessibility_action(&slider(), Action::Increment, None));
    settle(&mut rt, 3);
    assert_eq!(box_text(&rt), "0.95");
    assert!(rt.accessibility_action(&slider(), Action::Decrement, None));
    settle(&mut rt, 3);
    assert_eq!(staged(&rt), Some(Change::Set(level("0.9"))));
    assert_eq!(spoken(&rt).as_deref(), Some("0.9"));
    // A value a screen reader sets is that very number.
    assert!(rt.accessibility_action(
        &slider(),
        Action::SetValue,
        Some(ActionData::NumericValue(0.7))
    ));
    settle(&mut rt, 3);
    assert_eq!(box_text(&rt), "0.7");
    tap(&mut rt, Key::End);
    assert_eq!(box_text(&rt), "1");
    tap(&mut rt, Key::Right);
    assert_eq!(box_text(&rt), "1", "nothing above 1");
    tap(&mut rt, Key::Home);
    assert_eq!(staged(&rt), Some(Change::Set(Level::MIN)));
    tap(&mut rt, Key::Left);
    assert_eq!(box_text(&rt), "0", "nothing below 0");
    assert!(configures(&calls).is_empty(), "nothing is sent before Save");
}

#[test]
fn each_stop_sets_its_number_and_save_sends_it_once() {
    let (mut rt, agent, calls, server) = ready(Server::holding(3, Some(json!(0.372))));
    focus(&mut rt, FIELD);
    // Partial typing gives way to a stop.
    tap(&mut rt, Key::Text("5".into()));
    assert_eq!(box_text(&rt), "0.3725");
    for (at, expected) in [(3, "1"), (0, "0"), (1, "0.4"), (2, "0.9")] {
        pick(&mut rt, at);
        assert_eq!(box_text(&rt), expected);
        assert_eq!(staged(&rt), Some(Change::Set(level(expected))));
    }
    assert!(configures(&calls).is_empty());
    let reads_before = reads(&calls);
    crate::gate::take_authorized();
    press(&mut rt, SAVE);
    let sent = configures(&calls);
    let [params] = sent.as_slice() else {
        panic!("one configure, got {sent:?}")
    };
    assert_eq!(params["agentId"], json!(agent));
    assert_eq!(params["expectedRevision"], json!(3));
    assert!(params["requestKey"].is_string());
    assert_eq!(
        params["changes"],
        json!([{"kind": "autonomy", "level": 0.9}])
    );
    assert_eq!(crate::gate::take_authorized().len(), 1);
    until(&mut rt, "the saved number shown", |rt| {
        says(rt, Some("0.9"))
    });
    assert!(!questions(&rt).editing());
    assert_eq!(reads(&calls), reads_before + 1, "a success reads once");
    assert_eq!(server.borrow().level, Some(json!(0.9)));
    settle(&mut rt, 6);
    assert_eq!(configures(&calls).len(), 1, "no second send");
}

#[test]
fn typed_text_stays_as_typed_and_only_a_decimal_in_range_can_save() {
    let (mut rt, _, calls, _) = ready(Server::holding(2, None));
    focus(&mut rt, FIELD);
    assert_eq!(box_text(&rt), "");
    for (typed, change) in [
        ("0.", Some(Change::Set(Level::MIN))),
        (".4", Some(Change::Set(level("0.4")))),
        ("00.3720", Some(Change::Set(level("0.372")))),
        ("0.372", Some(Change::Set(level("0.372")))),
        ("-0", None),
        ("1.5", None),
        ("1e-2", None),
        ("0,4", Some(Change::Set(level("0.4")))),
        ("", None),
    ] {
        rt.update(|s, _| {
            let window = s.windows.first_id();
            let editor = opened_mut(s, window)
                .and_then(|opened| opened.questions.editor.as_mut())
                .unwrap();
            editor.field = TextEdit::new(typed);
        });
        settle(&mut rt, 3);
        assert_eq!(box_text(&rt), typed, "never reformatted");
        assert_eq!(staged(&rt), change, "{typed:?}");
        let note = text(&rt, INVALID);
        assert_eq!(note, change.is_none() && !typed.is_empty(), "{typed:?}");
        let save_ready = drawn(
            &rt.state,
            opened(&rt.state, crate::state::FIRST).unwrap(),
            rt.state.windows.first_id(),
        )
        .is_some();
        assert_eq!(save_ready, change.is_some(), "{typed:?}");
    }
    // Empty text after a valid number is no choice to follow Settings.
    press(&mut rt, SAVE);
    focus(&mut rt, CANCEL);
    assert_eq!(box_text(&rt), "", "losing focus changes nothing");
    assert!(configures(&calls).is_empty());
    // Typing by keys reaches the box as the person typed it.
    focus(&mut rt, FIELD);
    tap(&mut rt, Key::Text("0,372".into()));
    assert_eq!(box_text(&rt), "0,372");
    assert_eq!(staged(&rt), Some(Change::Set(level("0.372"))));
    focus(&mut rt, CANCEL);
    assert_eq!(box_text(&rt), "0.372");
    focus(&mut rt, FIELD);
    tap(&mut rt, Key::Enter);
    assert_eq!(
        configures(&calls).iter().map(change_of).collect::<Vec<_>>(),
        [json!({"kind": "autonomy", "level": 0.372})],
        "Return in the box saves once"
    );
}

#[test]
fn following_settings_reads_as_such_and_always_wait_saves_a_numeric_zero() {
    let (mut rt, _, calls, _) = ready(Server::holding(0, None));
    focus(&mut rt, FIELD);
    assert!(says(&rt, None));
    assert_eq!(spoken(&rt).as_deref(), Some(level::INHERIT));
    assert!(rect_of(&rt, FIELD).is_some(), "the box stays for typing");
    let nothing_yet = drawn(
        &rt.state,
        opened(&rt.state, crate::state::FIRST).unwrap(),
        rt.state.windows.first_id(),
    );
    assert!(nothing_yet.is_none(), "nothing to save yet");
    // The first step up from following Settings goes on from the lower end
    // the slider rests at.
    focus(&mut rt, &slider());
    tap(&mut rt, Key::Right);
    assert_eq!(box_text(&rt), "0.05");
    press(&mut rt, INHERIT);
    assert_eq!(box_text(&rt), "");
    assert!(
        !questions(&rt).editing(),
        "it follows Settings already: nothing to save"
    );
    assert!(rect_of(&rt, SAVE).is_none());
    pick(&mut rt, 0);
    assert_eq!(staged(&rt), Some(Change::Set(Level::MIN)));
    press(&mut rt, SAVE);
    let sent = configures(&calls);
    let [params] = sent.as_slice() else {
        panic!("one configure, got {sent:?}")
    };
    assert_eq!(params["expectedRevision"], json!(0));
    let level = &change_of(params)["level"];
    assert!(level.is_number() && level.as_f64() == Some(0.), "{level}");
}

#[test]
fn removing_an_override_sends_null_and_cancel_or_escape_change_nothing() {
    let (mut rt, _, calls, _) = ready(Server::holding(4, Some(json!(0.5))));
    focus(&mut rt, FIELD);
    pick(&mut rt, 2);
    press(&mut rt, CANCEL);
    assert!(!questions(&rt).editing());
    assert!(says(&rt, Some("0.5")));
    focus(&mut rt, FIELD);
    assert_eq!(box_text(&rt), "0.5", "a cancelled draft is gone");
    pick(&mut rt, 1);
    tap(&mut rt, Key::Escape);
    assert!(!questions(&rt).editing());
    assert!(configures(&calls).is_empty());

    focus(&mut rt, FIELD);
    press(&mut rt, INHERIT);
    assert!(says(&rt, None));
    press(&mut rt, SAVE);
    let sent = configures(&calls);
    let [params] = sent.as_slice() else {
        panic!("one configure, got {sent:?}")
    };
    assert_eq!(
        params["changes"],
        json!([{"kind": "autonomy", "level": null}])
    );
    until(&mut rt, "the row follows Settings", |rt| says(rt, None));
}

const CLOSE_QUESTION: &str = "details-closing";
const KEEP_EDITING: &str = "details-closing-keep";
const DISCARD: &str = "details-closing-discard";

#[test]
fn closing_details_asks_before_the_pulled_slider_is_lost() {
    use alfonso_core::app_update::Unfinished;
    use alfonso_core::panes::details_dialog::window::Part;

    for how in ["button", "outside", "escape"] {
        let (mut rt, id, calls, _) = ready(Server::holding(4, Some(json!(0.9))));
        pull_to_wait(&mut rt);
        assert!(crate::unfinished::before_closing(&rt.state, None).contains(&Unfinished::Form));
        let close = |rt: &mut Runtime<App>| match how {
            "escape" => {
                turn_to(rt, Part::Memory);
                tap(rt, Key::Escape);
            }
            "outside" => {
                let [x, y, _, h] = rect_of(rt, crate::dialog::SURFACE).unwrap();
                click(rt, [x / 2., y + h / 2., 1., 1.]);
                settle(rt, 3);
            }
            _ => press(rt, crate::dialog::CLOSE_BUTTON),
        };
        close(&mut rt);
        let question = element(&rt, |e| e.key.as_deref() == Some(CLOSE_QUESTION))
            .unwrap_or_else(|| panic!("the close question after {how}"));
        assert_eq!(question.label.as_deref(), Some("1 change isn’t saved."));
        press(&mut rt, KEEP_EDITING);
        assert!(rect_of(&rt, CLOSE_QUESTION).is_none());
        turn_to(&mut rt, Part::About);
        assert_eq!(staged(&rt), Some(Change::Set(Level::MIN)));

        close(&mut rt);
        press(&mut rt, DISCARD);
        assert!(opened(&rt.state, crate::state::FIRST).is_none());
        show(&mut rt, &id);
        until(&mut rt, "the saved level", |rt| says(rt, Some("0.9")));
        assert!(!questions(&rt).changed());
        assert!(configures(&calls).is_empty());
    }
}

#[test]
fn escape_on_about_still_cancels_the_slider_in_place() {
    let (mut rt, _, calls, _) = ready(Server::holding(4, Some(json!(0.9))));
    pull_to_wait(&mut rt);
    tap(&mut rt, Key::Escape);
    assert!(says(&rt, Some("0.9")));
    assert!(!questions(&rt).changed());
    assert!(rect_of(&rt, CLOSE_QUESTION).is_none());
    assert!(configures(&calls).is_empty());
}

#[test]
fn closing_details_stops_asking_when_the_slider_is_saved_in_place() {
    let (mut rt, _, calls, _) = ready(Server::holding(4, Some(json!(0.9))));
    pull_to_wait(&mut rt);
    press(&mut rt, crate::dialog::CLOSE_BUTTON);
    assert!(rect_of(&rt, CLOSE_QUESTION).is_some());
    press(&mut rt, SAVE);
    until(&mut rt, "the level saved and the question gone", |rt| {
        rect_of(rt, CLOSE_QUESTION).is_none() && says(rt, Some("0")) && !questions(rt).changed()
    });
    assert!(opened(&rt.state, crate::state::FIRST).is_some());
    assert_eq!(configures(&calls).len(), 1);
    tap(&mut rt, Key::Escape);
    assert!(opened(&rt.state, crate::state::FIRST).is_none());
}

#[test]
fn closing_details_counts_the_slider_and_ability_together() {
    use crate::dialog::persona_config::{self, NOTE, ability_scenes};
    use alfonso_core::panes::details_dialog::window::Part;

    let (mut rt, id, calls, _) = app(Server::holding(4, Some(json!(0.9))));
    rt.update(|s, _| {
        let mut call = s.data.agent_dialogs.calls.take().unwrap();
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            let reply = match op {
                Op::AbilityAccessList => ability_scenes::reply("list.granted"),
                Op::AbilityAccessChoices => ability_scenes::reply("choices.granted"),
                _ => return call(op, params),
            };
            Ok(reply.as_bytes().to_vec())
        }));
    });
    show(&mut rt, &id);
    watch_starts(&mut rt, &id);
    until(&mut rt, "the saved level", |rt| says(rt, Some("0.9")));
    pull_to_wait(&mut rt);
    turn_to(&mut rt, Part::Abilities);
    let check = persona_config::ability_key("@cortexkit/ability-calendar", "check");
    until(&mut rt, "Calendar in Abilities", |rt| {
        rect_of(rt, &check).is_some()
    });
    press(&mut rt, &check);
    until(&mut rt, "the ability change", |rt| text(rt, "1 change"));
    press(&mut rt, crate::dialog::CLOSE_BUTTON);
    let question = element(&rt, |e| e.key.as_deref() == Some(NOTE)).expect("the close question");
    assert_eq!(question.text.as_deref(), Some("2 changes aren’t saved."));
    assert!(rect_of(&rt, persona_config::SAVE).is_none());
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    settle(&mut rt, 3);
    assert!(
        rect_of(&rt, CLOSE_QUESTION).is_some(),
        "the shortcut cannot save and close"
    );
    press(&mut rt, DISCARD);
    assert!(opened(&rt.state, crate::state::FIRST).is_none());
    assert!(configures(&calls).is_empty());
}

/// A press on the slider stages where it lands, moves nothing under the
/// pointer, and sends nothing before Save.
#[test]
fn a_press_on_the_slider_stages_its_stop_until_save() {
    let (mut rt, _, calls, _) = ready(Server::holding(1, None));
    let place = rect_of(&rt, &slider());
    assert!(!questions(&rt).editing());
    pick(&mut rt, 1);
    assert_eq!(staged(&rt), Some(Change::Set(level("0.4"))));
    assert_eq!(rect_of(&rt, &slider()), place, "the card grows downwards");
    assert_eq!(box_text(&rt), "0.4");
    assert!(configures(&calls).is_empty());
    press(&mut rt, CANCEL);
    assert!(says(&rt, None));
    assert_eq!(box_text(&rt), "");
    pick(&mut rt, 1);
    press(&mut rt, SAVE);
    assert_eq!(
        configures(&calls).iter().map(change_of).collect::<Vec<_>>(),
        [json!({"kind": "autonomy", "level": 0.4})]
    );
}

fn follows(rt: &Runtime<App>) -> Option<DraftKey> {
    followed(&rt.state, rt.state.windows.id_of(crate::state::FIRST))
}

/// A Fonso that follows Settings shows the level that holds there, in the box
/// and on the slider; a new answer moves it, and a key goes on from it. Its own
/// number needs no Settings.
#[test]
fn the_card_stands_at_the_level_that_settings_give() {
    let (mut rt, _, calls, _) = ready(Server::holding(1, None));
    assert_eq!(followed_number(&rt), None, "unread");
    assert_eq!(spoken(&rt).as_deref(), Some("Inherit from Settings"));
    assert!(follows(&rt).is_some(), "asked for");

    for (level, says, number) in [
        (0.4, "From Settings, 0.4", "0.4"),
        (0.55, "From Settings, 0.55", "0.55"),
    ] {
        rt.update(|s, _| settings_say(s, crate::state::FIRST, level));
        settle(&mut rt, 3);
        assert_eq!(spoken(&rt).as_deref(), Some(says));
        assert_eq!(followed_number(&rt).as_deref(), Some(number));
        assert_eq!(box_text(&rt), "", "nobody takes it for its own");
    }
    focus(&mut rt, &slider());
    tap(&mut rt, Key::Right);
    assert_eq!(staged(&rt), Some(Change::Set(level("0.6"))));
    assert_eq!(box_text(&rt), "0.6");
    assert_eq!(followed_number(&rt), None);
    assert!(configures(&calls).is_empty());

    let (rt, _, _, _) = ready(Server::holding(1, Some(json!(0.4))));
    assert_eq!(follows(&rt), None);
}

/// Another computer has settings of its own, which nobody reads here.
#[test]
fn the_card_names_no_level_of_settings_for_a_fonso_on_another_computer() {
    let (mut rt, agent, _, _) = ready(Server::holding(1, None));
    rt.update(|s, _| settings_say(s, crate::state::FIRST, 0.4));
    settle(&mut rt, 3);
    assert_eq!(followed_number(&rt).as_deref(), Some("0.4"));
    const BOX: &str = "0123456789abcdef0123456789abcdef";
    rt.update(|s, _| {
        s.data
            .links
            .stand_in(&[("workshop", BOX)], [("workshop".to_owned(), None)]);
        let place = crate::source::reach::tests::elsewhere(&agent, BOX, "Workshop");
        s.data.places.by_agent.insert(agent.clone(), place);
        s.data.decide_for_test(&agent);
    });
    settle(&mut rt, 3);
    assert_eq!(follows(&rt), None);
    assert_eq!(followed_number(&rt), None);
}

#[test]
fn a_pointer_moves_freely_catches_at_a_stop_and_settles_only_when_it_lets_go() {
    let (mut rt, _, calls, _) = ready(Server::holding(1, Some(json!(0.372))));
    focus(&mut rt, FIELD);
    let at = |rt: &Runtime<App>, value: f32| on_slider(rt, value);
    assert_eq!(box_text(&rt), "0.372");
    // A press on the track puts the knob there; nothing is settled until
    // release.
    let (tx_, ty) = at(&rt, 0.8);
    rt.pointer_move(tx_, ty);
    rt.pointer_down(tx_, ty);
    settle(&mut rt, 2);
    assert_eq!(staged(&rt), None, "a held pointer stages nothing");
    assert_eq!(editor(&rt).preview, Some(level("0.8")));
    let (near, _) = at(&rt, 0.885);
    rt.pointer_move(near, ty);
    settle(&mut rt, 2);
    assert_eq!(editor(&rt).preview, Some(level("0.9")), "near a stop");
    assert_eq!(box_text(&rt), "0.9", "the box shows where it is held");
    rt.pointer_up(near, ty);
    settle(&mut rt, 3);
    assert_eq!(box_text(&rt), "0.9");
    assert_eq!(staged(&rt), Some(Change::Set(level("0.9"))));
    // Escape during a drag goes back to exactly what was staged.
    let (dx, dy) = at(&rt, 0.9);
    let (lx, _) = at(&rt, 0.5);
    rt.pointer_move(dx, dy);
    rt.pointer_down(dx, dy);
    rt.pointer_move(lx, dy);
    settle(&mut rt, 2);
    assert_eq!(editor(&rt).preview, Some(level("0.5")));
    rt.key(KeyEvent::from(Key::Escape));
    settle(&mut rt, 2);
    rt.pointer_up(lx, dy);
    settle(&mut rt, 3);
    assert_eq!(box_text(&rt), "0.9");
    assert!(editor(&rt).preview.is_none());
    assert!(configures(&calls).is_empty(), "a drag never writes");
}

#[test]
fn a_refused_save_keeps_its_reason_and_a_conflict_reads_again() {
    let mut server = Server::holding(1, None);
    server.answers.push_back(Answer::Refuse(json!({
        "code": "operator_carrier_required",
        "message": "echo key-1234 level 0.9",
    })));
    let (mut rt, agent, calls, held) = ready(server);
    focus(&mut rt, FIELD);
    pick(&mut rt, 2);
    let reads_before = reads(&calls);
    press(&mut rt, SAVE);
    settle(&mut rt, 4);
    assert_eq!(configures(&calls).len(), 1);
    assert!(rect_of(&rt, NOTICE).is_some(), "the refusal's reason shows");
    assert_eq!(reads(&calls), reads_before, "no read for a plain refusal");
    assert!(questions(&rt).editing());

    // The same change again, at the same revision: the same request, under
    // the same key.
    held.borrow_mut().answers.push_back(Answer::Refuse(json!({
        "code": "configuration_changed",
        "message": "changed",
        "detail": {"currentRevision": 6},
    })));
    // A press drawn now is drawn over revision 1.
    let early = held_save(&rt);
    held.borrow_mut().revision = 6;
    press(&mut rt, SAVE);
    let sent = configures(&calls);
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0], sent[1], "a retry is the same request");
    // The conflict reads again; the read at revision 6 still follows
    // Settings. The draft stays and the reason clears.
    until(&mut rt, "the read at revision 6", |rt| {
        held_revision(&rt.state, &agent) == Some(6)
    });
    settle(&mut rt, 3);
    assert_eq!(reads(&calls), reads_before + 1);
    assert_eq!(box_text(&rt), "0.9");
    assert!(rect_of(&rt, NOTICE).is_none());
    rt.update(|s, tx| early(s, tx));
    settle(&mut rt, 3);
    assert_eq!(
        configures(&calls).len(),
        2,
        "a press drawn before the read sends nothing"
    );
    press(&mut rt, SAVE);
    let sent = configures(&calls);
    assert_eq!(sent.len(), 3);
    assert_eq!(sent[2]["expectedRevision"], json!(6));
    assert_ne!(sent[2]["requestKey"], sent[1]["requestKey"]);
    assert_eq!(
        change_of(&sent[2]),
        json!({"kind": "autonomy", "level": 0.9})
    );
}

#[test]
fn a_read_that_already_holds_the_draft_leaves_nothing_to_save() {
    let mut server = Server::holding(1, Some(json!(0.2)));
    server.answers.push_back(Answer::Refuse(json!({
        "code": "configuration_changed",
        "message": "changed",
        "detail": {"currentRevision": 2},
    })));
    let (mut rt, agent, calls, held) = ready(server);
    focus(&mut rt, FIELD);
    press(&mut rt, INHERIT);
    {
        let mut held = held.borrow_mut();
        held.revision = 2;
        held.level = None;
    }
    press(&mut rt, SAVE);
    until(&mut rt, "the read at revision 2", |rt| {
        held_revision(&rt.state, &agent) == Some(2)
    });
    settle(&mut rt, 3);
    assert!(!questions(&rt).editing(), "it follows Settings already");
    assert!(rect_of(&rt, SAVE).is_none());
    assert_eq!(configures(&calls).len(), 1);
}

#[test]
fn a_retry_reuses_its_key_and_an_old_answer_never_settles_it() {
    let mut server = Server::holding(5, None);
    server.answers.push_back(Answer::Unreadable);
    let (mut rt, _, calls, held) = ready(server);
    focus(&mut rt, FIELD);
    pick(&mut rt, 1);
    let reads_before = reads(&calls);
    let mut first = None;
    rt.update(|s, tx| {
        held_press(s, tx);
        first = questions_of(s).attempts.sending;
    });
    settle(&mut rt, 4);
    assert!(
        rect_of(&rt, NOTICE).is_some(),
        "an unread answer may have saved"
    );
    assert_eq!(
        reads(&calls),
        reads_before,
        "nothing is read again by itself"
    );
    assert_eq!(
        configures(&calls).len(),
        1,
        "nothing is sent again by itself"
    );
    let first = first.expect("the first attempt was on its way");

    // B: the same change again. A's answer, arriving again while B waits,
    // is passed over; only B's own answer settles B.
    let mut second = None;
    rt.update(|s, tx| {
        held_press(s, tx);
        second = questions_of(s).attempts.sending;
        let request = questions_of(s)
            .attempts
            .last
            .as_ref()
            .unwrap()
            .request
            .clone();
        let window = s.windows.first_id();
        let late = Saved {
            attempt: first,
            request,
            result: Ok(alfonso_core::wire::agent_configuration::Configured { revision: 99 }),
        };
        assert!(!answered(s, window, late, tx));
        assert_eq!(questions_of(s).attempts.sending, second);
    });
    let second = second.expect("the retry was on its way");
    assert_ne!(first, second, "each attempt is told apart");
    let sent = configures(&calls);
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0], sent[1], "same key, same change");
    until(&mut rt, "the retry's success", |rt| {
        !questions(rt).editing()
    });

    // A changed operation gets a new key, even at the same revision: null
    // and zero differ.
    held.borrow_mut().answers.push_back(Answer::Unreadable);
    until(&mut rt, "the box takes typing again", |rt| {
        rect_of(rt, FIELD).is_some()
    });
    focus(&mut rt, FIELD);
    pick(&mut rt, 0);
    assert_eq!(staged(&rt), Some(Change::Set(Level::MIN)));
    press(&mut rt, SAVE);
    settle(&mut rt, 3);
    assert_eq!(configures(&calls).len(), 3, "zero was sent");
    assert!(
        questions(&rt).editing(),
        "the editor stays after a lost answer"
    );
    press(&mut rt, INHERIT);
    assert_eq!(staged(&rt), Some(Change::Inherit));
    assert_eq!(
        questions(&rt).attempts.sending,
        None,
        "the lost answer landed"
    );
    assert!(
        drawn(
            &rt.state,
            opened(&rt.state, crate::state::FIRST).unwrap(),
            rt.state.windows.first_id(),
        )
        .is_some(),
        "Save is drawn for following Settings"
    );
    crate::gate::take_attempted();
    // Two clicks on Save at one place in quick succession make a double
    // click, which the gate refuses; this press comes from the keyboard.
    rt.update(held_press);
    settle(&mut rt, 3);
    let asked = crate::gate::take_attempted();
    let sent = configures(&calls);
    assert_eq!(sent.len(), 4, "null was sent; the gate was asked {asked:?}");
    assert_eq!(change_of(&sent[2])["level"], json!(0.0));
    assert!(change_of(&sent[3])["level"].is_null());
    assert_eq!(sent[2]["expectedRevision"], sent[3]["expectedRevision"]);
    let keys: std::collections::BTreeSet<String> = sent
        .iter()
        .map(|params| params["requestKey"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(keys.len(), 3);
}

fn questions_of(s: &App) -> &Questions {
    &opened(s, crate::state::FIRST).unwrap().questions
}

/// A press on Save as it is drawn now, made at once.
fn held_press(s: &mut App, tx: &mut Tx) {
    let window = s.windows.first_id();
    let opened = opened(s, window).unwrap();
    let painted = {
        let mut button = opened.questions.button.borrow_mut();
        let (last, revision) = &mut *button;
        Painted::bind(
            last,
            revision,
            drawn(s, opened, window),
            alfonso_core::panes::hire::SAVE,
        )
    };
    press_save(s, &painted, tx);
}

#[test]
fn a_press_held_while_the_number_changed_and_came_back_sends_nothing() {
    let (mut rt, _, calls, _) = ready(Server::holding(2, Some(json!(0.3))));
    focus(&mut rt, FIELD);
    pick(&mut rt, 1);
    let held = held_save(&rt);
    pick(&mut rt, 2);
    pick(&mut rt, 1);
    rt.update(|s, tx| held(s, tx));
    settle(&mut rt, 3);
    assert!(configures(&calls).is_empty());
    press(&mut rt, SAVE);
    assert_eq!(configures(&calls).len(), 1, "a fresh press sends");
}

#[test]
fn a_stale_read_keeps_the_draft_and_offers_no_change() {
    let (mut rt, agent, calls, _) = ready(Server::holding(2, Some(json!(0.3))));
    focus(&mut rt, FIELD);
    pick(&mut rt, 2);
    let held = held_save(&rt);
    // The watch ends: the read is the last good one, not a current one.
    rt.update(|s, _| {
        crate::shown::Shown::apply(&mut s.data.configurations, |held| {
            held.reads
                .get_mut(&agent)
                .is_some_and(|followed| followed.failed.replace("gone".into()).is_none())
        });
    });
    settle(&mut rt, 2);
    assert_eq!(box_text(&rt), "0.9");
    rt.update(|s, tx| held(s, tx));
    press(&mut rt, SAVE);
    settle(&mut rt, 3);
    assert!(configures(&calls).is_empty());
    press(&mut rt, CANCEL);
    assert!(says(&rt, Some("0.3")), "the last value read");
    assert!(rect_of(&rt, FIELD).is_none(), "no typing while stale");
}

#[test]
fn a_window_driven_by_a_script_sends_nothing() {
    let (mut rt, _, calls, _) = ready(Server::holding(2, None));
    focus(&mut rt, FIELD);
    pick(&mut rt, 1);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press(&mut rt, SAVE);
    tap(&mut rt, Key::Enter);
    settle(&mut rt, 3);
    assert!(configures(&calls).is_empty());
}

#[test]
fn two_windows_each_send_only_over_the_read_their_press_was_drawn_on() {
    let (mut rt, agent, calls, _) = ready(Server::holding(2, None));
    rt.update(crate::windows::new_window);
    let keys = rt.shared_window_keys();
    let b = keys[0].to_owned();
    let (id, target) = (agent.clone(), b.clone());
    rt.update(move |s, _| {
        let now = crate::gate::now(s);
        *s.windows.get_mut(Some(target.as_str())).gate = alfonso_core::gate::Gate::settled(now);
    });
    rt.with_window(&b, |w| {
        w.update(|s, tx| crate::dialog::details::open(s, &id, tx));
        until(w, "the second window's row", |w| {
            rect_of(w, FIELD).is_some()
        });
        focus(w, FIELD);
        pick(w, 2);
    })
    .expect("the second window is open");
    let in_b = held_save_in(&rt, rt.state.windows.id_of(Some(b.as_str())));
    focus(&mut rt, FIELD);
    pick(&mut rt, 1);
    press(&mut rt, SAVE);
    until(&mut rt, "the first window's save read back", |rt| {
        held_revision(&rt.state, &agent) == Some(3)
    });
    // The second window's press was drawn over revision 2.
    rt.with_window(&b, |w| {
        w.update(|s, tx| in_b(s, tx));
        settle(w, 3);
    });
    assert_eq!(configures(&calls).len(), 1);
    let watched = agent.clone();
    rt.with_window(&b, |w| {
        until(w, "the second window's Save over revision 3", |w| {
            writable(&w.state, &watched).is_some_and(|now| now.stamp.revision == 3)
        });
        settle(w, 2);
        press(w, SAVE);
    });
    let sent = configures(&calls);
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0]["expectedRevision"], json!(2));
    assert_eq!(sent[1]["expectedRevision"], json!(3));
    assert_eq!(
        change_of(&sent[1]),
        json!({"kind": "autonomy", "level": 0.9})
    );
    assert_ne!(sent[0]["requestKey"], sent[1]["requestKey"]);
}

#[test]
fn a_reconnect_keeps_the_draft_but_its_old_connection_never_sends() {
    let (mut rt, agent, calls, _) = ready(Server::holding(2, Some(json!(0.3))));
    focus(&mut rt, FIELD);
    pick(&mut rt, 2);
    let held = held_save(&rt);
    rt.update(|s, _| {
        s.data.sign_ins_transport_epoch = Some(s.data.sign_ins_transport_epoch.unwrap_or(1) + 7);
    });
    settle(&mut rt, 3);
    watch_starts(&mut rt, &agent);
    assert_eq!(box_text(&rt), "0.9");
    rt.update(|s, tx| held(s, tx));
    press(&mut rt, SAVE);
    settle(&mut rt, 3);
    assert!(
        configures(&calls).is_empty(),
        "nothing over the old connection"
    );
    // Opened again over the new connection, a fresh press sends.
    press(&mut rt, CANCEL);
    focus(&mut rt, FIELD);
    pick(&mut rt, 2);
    press(&mut rt, SAVE);
    assert_eq!(configures(&calls).len(), 1);
}

#[test]
fn a_success_that_lands_after_the_details_reopened_reads_once_and_changes_no_draft() {
    let (mut rt, agent, calls, _) = ready(Server::holding(2, None));
    focus(&mut rt, FIELD);
    pick(&mut rt, 1);
    let reads_before = reads(&calls);
    let id = agent.clone();
    rt.update(move |s, tx| {
        held_press(s, tx);
        // The answer waits in the inbox while the details close and open
        // again.
        crate::dialog::close(s, tx);
        crate::dialog::details::open(s, &id, tx);
    });
    until(&mut rt, "the saved number read back", |rt| {
        says(rt, Some("0.4"))
    });
    settle(&mut rt, 4);
    assert!(!questions(&rt).editing());
    assert_eq!(configures(&calls).len(), 1);
    assert_eq!(
        reads(&calls),
        reads_before + 1,
        "one read after the success"
    );
}

/// Presses Save as drawn now and holds its answer back from the window,
/// as a slow service would. Returns the held answer.
fn save_and_hold(rt: &mut Runtime<App>) -> crate::source::agent_dialogs::Reply {
    let mut held = None;
    rt.update(|s, tx| {
        held_press(s, tx);
        held = s.data.agent_dialogs.replies.pop();
    });
    let held = held.expect("the answer, held back");
    assert!(
        matches!(&held, crate::source::agent_dialogs::Reply::Details(reply)
            if matches!(reply.answer, crate::source::agent_dialogs::details::Answer::Questions(_))),
        "the held answer is the save's"
    );
    settle(rt, 3);
    held
}

/// Lets the held answer reach the window, and waits until it is taken.
fn deliver(rt: &mut Runtime<App>, held: crate::source::agent_dialogs::Reply) {
    rt.update(move |s, _| s.data.agent_dialogs.replies.push(held));
    until(rt, "the answer taken", |rt| {
        questions(rt).attempts.sending.is_none()
    });
    settle(rt, 3);
}

#[test]
fn a_late_success_keeps_a_newer_choice_for_a_fresh_save_over_the_new_read() {
    let (mut rt, agent, calls, _) = ready(Server::holding(2, None));
    focus(&mut rt, FIELD);
    pick(&mut rt, 1);
    let reads_before = reads(&calls);
    let held = save_and_hold(&mut rt);
    assert_eq!(configures(&calls).len(), 1);
    pick(&mut rt, 2);
    assert_eq!(box_text(&rt), "0.9");
    deliver(&mut rt, held);
    until(&mut rt, "the read after the success", |rt| {
        held_revision(&rt.state, &agent) == Some(3)
    });
    settle(&mut rt, 3);
    assert!(questions(&rt).editing(), "the newer choice stays");
    assert_eq!(box_text(&rt), "0.9");
    assert_eq!(staged(&rt), Some(Change::Set(level("0.9"))));
    assert_eq!(
        reads(&calls),
        reads_before + 1,
        "one read after the success"
    );
    assert_eq!(configures(&calls).len(), 1, "nothing is sent by itself");
    press(&mut rt, SAVE);
    let sent = configures(&calls);
    assert_eq!(sent.len(), 2, "a fresh press sends the newer choice");
    assert_eq!(sent[1]["expectedRevision"], json!(3));
    assert_ne!(sent[1]["requestKey"], sent[0]["requestKey"]);
    assert_eq!(
        change_of(&sent[1]),
        json!({"kind": "autonomy", "level": 0.9})
    );
}

#[test]
fn a_late_success_keeps_typing_not_yet_counted_and_a_pointer_on_the_knob() {
    let (mut rt, agent, calls, _) = ready(Server::holding(2, None));
    focus(&mut rt, FIELD);
    pick(&mut rt, 1);
    let held = save_and_hold(&mut rt);
    // The answer lands in the same turn as text typed into the box, before
    // the editor has counted that text as an edit.
    rt.update(move |s, _| {
        let window = s.windows.first_id();
        let editor = opened_mut(s, window)
            .and_then(|opened| opened.questions.editor.as_mut())
            .unwrap();
        editor.field = TextEdit::new("0.55");
        s.data.agent_dialogs.replies.push(held);
    });
    until(&mut rt, "the answer taken", |rt| {
        questions(rt).attempts.sending.is_none()
    });
    settle(&mut rt, 3);
    assert!(questions(&rt).editing(), "the typed text stays");
    assert_eq!(box_text(&rt), "0.55");
    assert_eq!(staged(&rt), Some(Change::Set(level("0.55"))));
    until(&mut rt, "the read after the success", |rt| {
        held_revision(&rt.state, &agent) == Some(3)
    });
    press(&mut rt, SAVE);
    let sent = configures(&calls);
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1]["expectedRevision"], json!(3));
    assert_eq!(
        change_of(&sent[1]),
        json!({"kind": "autonomy", "level": 0.55})
    );

    // Again, with a pointer holding the knob when the answer lands.
    until(&mut rt, "the second save's read", |rt| {
        held_revision(&rt.state, &agent) == Some(4) && !questions(rt).editing()
    });
    focus(&mut rt, FIELD);
    pick(&mut rt, 1);
    let held = save_and_hold(&mut rt);
    let number = editor(&rt).number;
    rt.update(move |s, tx| {
        let window = s.windows.first_id();
        edit(s, window, number, Edit::Preview(level("0.9")), tx);
        s.data.agent_dialogs.replies.push(held);
    });
    until(&mut rt, "the answer taken", |rt| {
        questions(rt).attempts.sending.is_none()
    });
    settle(&mut rt, 3);
    assert!(questions(&rt).editing(), "the held pointer's editor stays");
    assert_eq!(editor(&rt).preview, Some(level("0.9")));
    rt.update(move |s, tx| {
        let window = s.windows.first_id();
        edit(s, window, number, Edit::Release(level("0.9")), tx);
    });
    settle(&mut rt, 3);
    assert_eq!(box_text(&rt), "0.9");
    until(&mut rt, "the read after the third success", |rt| {
        held_revision(&rt.state, &agent) == Some(5)
    });
    assert_eq!(configures(&calls).len(), 3, "nothing is sent by itself");
    press(&mut rt, SAVE);
    let sent = configures(&calls);
    assert_eq!(sent.len(), 4);
    assert_eq!(sent[3]["expectedRevision"], json!(5));
    assert_eq!(
        change_of(&sent[3]),
        json!({"kind": "autonomy", "level": 0.9})
    );
}
