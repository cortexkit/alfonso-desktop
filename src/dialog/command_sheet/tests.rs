use std::cell::{Cell, RefCell};
use std::rc::Rc;

use alfonso_core::gate::Gate;
use alfonso_core::wire::Op;
use alfonso_core::wire::commands::Failure;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::{scenes::*, *};
use crate::screen_tests::{click, labelled, rect_of, settle, top_of, window_of};

const SLASH: &str = "chat-slash-list";
const STATUS_TABLE: &str = "command-table";
const STALE: &[u8] = include_bytes!("../../../fixtures/phone-commands-v4/08-run-flush-stale.json");

#[derive(Clone, Copy)]
enum Answer {
    Done,
    Out,
    Refused,
    Uncertain,
    Stale,
    WrapupUnavailable,
    ShortChat,
}

#[derive(Clone, Default)]
struct Calls(Rc<RefCell<Vec<(Op, Value)>>>);

impl Calls {
    fn of(&self, op: Op) -> Vec<Value> {
        self.0
            .borrow()
            .iter()
            .filter(|(sent, _)| *sent == op)
            .map(|(_, value)| value.clone())
            .collect()
    }

    fn runs(&self) -> Vec<Value> {
        self.of(Op::OccipitalCommandsRun)
    }
    fn previews(&self) -> Vec<Value> {
        self.of(Op::OccipitalCommandsPreview)
    }
}

struct Window {
    rt: Runtime<App>,
    agent: String,
    key: ChatKey,
    pane: u64,
    calls: Calls,
    answer: Rc<Cell<Answer>>,
}

fn window(list: impl FnOnce(&mut commands::ListReply), answer: Answer) -> Window {
    window_on("Focus", list, answer)
}

fn window_on(page: &str, list: impl FnOnce(&mut commands::ListReply), answer: Answer) -> Window {
    let mut rt = window_of((1200., 820.));
    let mut installed = None;
    let calls = Calls::default();
    let record = calls.clone();
    let answers = Rc::new(Cell::new(answer));
    let next = answers.clone();
    rt.window_focus(true);
    rt.update(|s, _| {
        s.show_page(page);
        installed = Some(chat(s));
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.chat_sends = Some(Vec::new());
        let mut reply = commands::decode_list(LIST).unwrap();
        list(&mut reply);
        let listing = serde_json::to_vec(&json!({"result": reply})).unwrap();
        s.data.commands.calls = Some(Box::new(move |op, args| {
            record.0.borrow_mut().push((op, args.clone()));
            let bytes = match op {
                Op::OccipitalSessionDetails => DETAILS,
                Op::OccipitalCommandsList => &listing,
                Op::OccipitalCommandsPreview => match (
                    args["module"].as_str().unwrap(),
                    args["id"].as_str().unwrap(),
                ) {
                    ("magic-context", "status") => STATUS,
                    ("aft", "status") => AFT,
                    ("magic-context", "flush") => FLUSH,
                    ("magic-context", "wrapup") if args["args"]["messages_to_keep"] == 42 => {
                        let mut preview: Value = serde_json::from_slice(WRAPUP).unwrap();
                        preview["result"]["version"] = json!("b".repeat(64));
                        return Some(Ok(serde_json::to_vec(&preview).unwrap()));
                    }
                    ("magic-context", "wrapup")
                        if matches!(next.get(), Answer::WrapupUnavailable) =>
                    {
                        br#"{"result":{"available":false,"version":"unavailable"}}"#
                    }
                    // The saved preview has no counts until the chat is loaded.
                    ("magic-context", "wrapup") if matches!(next.get(), Answer::ShortChat) => {
                        let mut preview: Value = serde_json::from_slice(WRAPUP).unwrap();
                        preview["result"].as_object_mut().unwrap().remove("facts");
                        return Some(Ok(serde_json::to_vec(&preview).unwrap()));
                    }
                    ("magic-context", "wrapup") => WRAPUP,
                    other => panic!("unexpected preview {other:?}"),
                },
                Op::OccipitalCommandsRun => match next.get() {
                    Answer::Done => DONE,
                    Answer::Out => return None,
                    Answer::Refused => {
                        return Some(Err(Failure::Refused(commands::ErrorBody::new(
                            "unknown_command",
                            "the module no longer offers this",
                        ))));
                    }
                    Answer::Uncertain => {
                        return Some(Err(Failure::Refused(commands::ErrorBody::new(
                            "command_outcome_unknown",
                            "no answer",
                        ))));
                    }
                    Answer::Stale => STALE,
                    Answer::ShortChat => br#"{"result":{"outcome":"no_safe_boundary"}}"#,
                    Answer::WrapupUnavailable => panic!("the unavailable command ran"),
                },
                other => panic!("unexpected call {other:?}"),
            };
            Some(Ok(bytes.to_vec()))
        }));
    });
    settle(&mut rt, 5);
    let (agent, key, pane) = installed.unwrap();
    assert_eq!(calls.of(Op::OccipitalCommandsList).len(), 1);
    assert!(calls.previews().is_empty());
    Window {
        rt,
        agent,
        key,
        pane,
        calls,
        answer: answers,
    }
}

impl Window {
    fn focus(&mut self) {
        let label = format!("Message {}", self.rt.state.agent(&self.agent).unwrap().name);
        let area = labelled(&self.rt, &label).expect("message field");
        click(&mut self.rt, area);
    }

    fn sheet(&mut self, id: &str) {
        self.rt.update(|s, _| {
            assert!(open(
                s,
                crate::dialog::one_holder::By::Itself(s.windows.first_id()),
                &self.key,
                "magic-context",
                id,
                &self.agent,
                None
            ))
        });
        settle(&mut self.rt, 4);
    }

    fn draft(&self) -> &str {
        &self.rt.state.composer(&self.agent).unwrap().draft.text
    }
    fn sent(&self) -> usize {
        self.rt.state.chat_sends.as_ref().unwrap().len()
    }
    fn field(&self) -> String {
        crate::chat::composer::words_key(self.pane, &self.agent)
    }
    fn has(&self, key: &str) -> bool {
        rect_of(&self.rt, key).is_some()
    }
    fn words(&self, words: &str) -> bool {
        top_of(&self.rt, words).is_some()
    }
    fn type_text(&mut self, words: &str) {
        self.key(Key::Text(words.to_owned()));
    }
    fn key(&mut self, key: Key) {
        self.rt.key(event(key));
        settle(&mut self.rt, 3);
    }
    fn click(&mut self, key: &str) {
        let rect = rect_of(&self.rt, key).unwrap_or_else(|| panic!("missing {key}"));
        click(&mut self.rt, rect);
        settle(&mut self.rt, 3);
    }

    fn focused(&self, key: &str) -> bool {
        self.rt
            .elements()
            .iter()
            .any(|el| el.focused && el.path.contains(key))
    }

    fn reach(&self) -> String {
        self.rt
            .elements()
            .iter()
            .find(|el| {
                el.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("chat-slash-row-"))
                    && el.fill == self.rt.state.palette.sheet_2
            })
            .unwrap()
            .key
            .clone()
            .expect("a reached row")
    }

    fn down(&mut self) -> (f32, f32) {
        let [x, y, w, h] = rect_of(&self.rt, RUN).unwrap();
        let at = (x + w / 2., y + h / 2.);
        self.rt.pointer_move(at.0, at.1);
        self.rt.pointer_down(at.0, at.1);
        self.rt.frame(0.);
        at
    }

    fn up(&mut self, (x, y): (f32, f32)) {
        self.rt.pointer_up(x, y);
        self.rt.frame(0.);
    }

    fn time(&mut self, seconds: f64) {
        self.rt.frame(seconds);
        settle(&mut self.rt, 3);
    }
}

fn event(key: Key) -> KeyEvent {
    KeyEvent {
        key,
        mods: Mods::default(),
    }
}

fn make_reversible(list: &mut commands::ListReply) {
    reversible(
        &mut list
            .commands
            .iter_mut()
            .find(|row| row.command.id == "flush")
            .unwrap()
            .command,
    );
}

#[test]
fn a_slash_word_offers_the_chats_commands_and_other_slashes_do_not() {
    let mut w = window(|_| {}, Answer::Done);
    w.focus();
    w.type_text("/");
    assert!(w.has(SLASH));
    for words in [
        "AFT status",
        "Flush context",
        "Context status",
        "Summarize history",
    ] {
        assert!(w.words(words), "missing {words}");
    }
    w.type_text("fl");
    assert!(w.words("Flush context"));
    assert!(!w.words("Context status"));
    w.type_text(" ");
    assert!(!w.has(SLASH));
    w.key(Key::Home);
    w.type_text("words ");
    assert!(!w.has(SLASH));
}

/// The part of CortexKit a command belongs to reads whole at the row's end.
/// The command's own name gives way to it, and the room between them stays.
#[test]
fn a_slash_row_never_cuts_the_name_of_the_part_a_command_belongs_to() {
    let long = "Summarize the whole history of this chat and keep only the newest messages";
    let whole = alfonso_core::module_names::label("magic-context");
    for (title, cut) in [("Summarize history", false), (long, true)] {
        let mut w = window(
            |list| {
                let all = &mut list.commands;
                let wrapup = all.iter_mut().find(|c| c.command.id == "wrapup").unwrap();
                wrapup.command.title = title.into();
            },
            Answer::Done,
        );
        w.focus();
        w.type_text("/");
        let elements = w.rt.elements();
        let says = |e: &&rune::ElementInfo, words: &str| {
            !e.exiting && e.text.as_deref().is_some_and(|text| text == words)
        };
        let title = elements.iter().find(|e| says(e, title)).expect("the row");
        // Other commands of the same part have rows of their own.
        let level = |e: &&rune::ElementInfo| (e.rect[1] - title.rect[1]).abs() < 4.;
        let mut parts = elements.iter().filter(|e| says(e, whole));
        let part = parts.find(level).expect("the part, on the same line");
        assert!(!part.text_cut, "{part:?}");
        assert_eq!(title.text_cut, cut);
        assert!(title.rect[0] + title.rect[2] <= part.rect[0] - 7.);
        let list = rect_of(&w.rt, SLASH).unwrap();
        assert!(part.rect[0] + part.rect[2] <= list[0] + list[2] - 16.);
    }
}

#[test]
fn slash_arrows_wrap_and_escape_keeps_the_words_and_the_keyboard() {
    let mut w = window(|_| {}, Answer::Done);
    w.focus();
    w.type_text("/");
    assert_eq!(w.reach(), "chat-slash-row-0");
    w.key(Key::Up);
    assert_eq!(w.reach(), "chat-slash-row-3");
    w.key(Key::Down);
    assert_eq!(w.reach(), "chat-slash-row-0");
    w.key(Key::Down);
    assert_eq!(w.reach(), "chat-slash-row-1");
    w.key(Key::Escape);
    assert!(!w.has(SLASH));
    assert_eq!(w.draft(), "/");
    assert!(w.focused(&w.field()));
    w.type_text("fl");
    assert!(w.has(SLASH));
}

#[test]
fn return_with_the_slash_list_open_never_sends_a_message() {
    let mut w = window(|_| {}, Answer::Done);
    w.focus();
    w.type_text("/fl");
    assert!(w.has(SLASH));
    w.key(Key::Enter);
    assert_eq!(w.sent(), 0, "Return sent the slash word to the chat");
    assert!(matches!(
        *w.rt.state.windows.first().dialog,
        Some(Dialog::CommandSheet(_))
    ));
    assert_eq!(w.draft(), "");
    assert!(w.words("Flush context"));
    w.key(Key::Escape);
    assert!(w.focused(&w.field()));
}

#[test]
fn slash_argument_opens_the_sheet_with_two_and_sends_nothing() {
    let mut w = window(|_| {}, Answer::Done);
    w.focus();
    w.type_text("/ctx-wrapup 2");
    assert!(w.words("Summarize history"));
    assert!(!w.has("chat-slash-row-1"));
    w.key(Key::Enter);
    let opened = opened(&w.rt.state, w.rt.state.windows.first_id()).expect("the opened sheet");
    assert_eq!(opened.fields[0].given(), Given::Typed("2".into()));
    assert_eq!(opened.params.as_ref().unwrap().args["messages_to_keep"], 2);
    assert_eq!(w.draft(), "");
    assert_eq!(w.sent(), 0);
    assert!(w.calls.runs().is_empty());
}

#[test]
fn slash_argument_sends_as_written_after_escape() {
    let mut w = window(|_| {}, Answer::Done);
    w.focus();
    w.type_text("/ctx-wrapup 2");
    w.key(Key::Escape);
    assert!(!w.has(SLASH));
    crate::screen_tests::physical_return(&mut w.rt);
    assert_eq!(w.sent(), 1);
    assert_eq!(
        w.rt.state.chat_sends.as_ref().unwrap()[0].text,
        "/ctx-wrapup 2"
    );
}

#[test]
fn slash_unknown_without_the_context_prefix_sends_as_written() {
    let mut w = window(|_| {}, Answer::Done);
    w.focus();
    w.type_text("/unknown 2");
    assert!(!w.has(SLASH));
    crate::screen_tests::physical_return(&mut w.rt);
    assert_eq!(w.sent(), 1);
    assert_eq!(
        w.rt.state.chat_sends.as_ref().unwrap()[0].text,
        "/unknown 2"
    );
}

#[test]
fn slash_context_status_opens_focus_at_this_fonso() {
    let mut w = window_on("Fleet", |_| {}, Answer::Done);
    assert_eq!(w.rt.state.windows.first().view.template_name(), "Fleet");
    w.focus();
    w.type_text("/ctx-status");
    assert!(w.words("What this chat’s Fonso has in mind, and its notes"));
    assert!(!w.has("chat-slash-row-1"));
    w.key(Key::Enter);
    let window = w.rt.state.windows.first();
    assert_eq!(window.view.template_name(), "Focus");
    assert_eq!(window.focus.as_str(), w.agent);
    assert_eq!(w.draft(), "");
    assert_eq!(w.sent(), 0);
    assert!(window.dialog.is_none());
    assert!(w.calls.runs().is_empty());
}

#[test]
fn slash_unknown_context_word_never_sends_even_after_escape() {
    let mut w = window(|_| {}, Answer::Done);
    w.focus();
    w.type_text("/ctx-recomp");
    assert!(!w.has(SLASH));
    crate::screen_tests::physical_return(&mut w.rt);
    settle(&mut w.rt, 3);
    assert!(w.words("Magic Context in CortexKit has no such command."));
    crate::screen_tests::physical_return(&mut w.rt);
    assert_eq!(w.draft(), "/ctx-recomp");
    assert_eq!(w.sent(), 0);
    w.key(Key::Escape);
    assert!(!w.has(SLASH));
    crate::screen_tests::physical_return(&mut w.rt);
    settle(&mut w.rt, 3);
    assert!(w.words("Magic Context in CortexKit has no such command."));
    assert_eq!(w.draft(), "/ctx-recomp");
    assert_eq!(w.sent(), 0);
}

#[test]
fn slash_reopening_refreshes_an_unavailable_preview_once() {
    let mut w = window(|_| {}, Answer::WrapupUnavailable);
    w.focus();
    w.type_text("/wr");
    assert!(w.words("Not available right now."));
    assert_eq!(w.calls.previews().len(), 1);
    w.key(Key::Escape);
    w.answer.set(Answer::Done);
    w.type_text("a");
    let end = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while w.words("Not available right now.") && std::time::Instant::now() < end {
        std::thread::sleep(std::time::Duration::from_millis(10));
        w.time(0.01);
    }
    assert!(!w.words("Not available right now."));
    assert_eq!(w.calls.previews().len(), 2);
    std::thread::sleep(commands::PREVIEW_INTERVAL);
    w.type_text("p");
    assert_eq!(w.calls.previews().len(), 2);
}

#[test]
fn no_summary_model_button_opens_ai_model_routing_settings() {
    let mut w = window(|_| {}, Answer::Done);
    w.rt.update(|s, _| hold_story(s, &w.key, Story::NoModel));
    w.sheet("wrapup");
    assert!(w.words("No model for summaries"));
    w.click("summarizer-model-routing");
    let window = w.rt.state.windows.first();
    assert_eq!(window.view.template_name(), "Settings");
    assert_eq!(
        window.panes.settings.page,
        alfonso_core::panes::settings::Page::Module(
            alfonso_core::panes::settings::models::ROUTING_MODULE.into()
        )
    );
    assert!(window.dialog.is_none());
    assert!(w.calls.runs().is_empty());
}

/// A command runs on the computer that holds the chat's Alfonso. A sheet
/// left open when the Alfonso moves to another computer would run it on this
/// one, so the sheet closes, as it never opens for such an Alfonso.
#[test]
fn the_sheet_closes_when_its_alfonso_moves_to_another_computer() {
    const WORKSHOP: &str = "workshop-fingerprint";
    const WORKSHOP_BOX: &str = "0123456789abcdef0123456789abcdef";
    let mut w = window(|_| {}, Answer::Done);
    w.sheet("flush");
    assert!(matches!(
        *w.rt.state.windows.first().dialog,
        Some(Dialog::CommandSheet(_))
    ));
    let id = w.agent.clone();
    w.rt.update(move |s, _| {
        // The workshop's link has not answered yet: the Alfonso already
        // counts as away while the app waits for it.
        s.data
            .links
            .stand_in(&[(WORKSHOP, WORKSHOP_BOX)], [(WORKSHOP.to_owned(), None)]);
        let place = crate::source::reach::tests::elsewhere(&id, WORKSHOP_BOX, "Workshop");
        s.data.places.by_agent.insert(id.clone(), place);
        s.data.decide_for_test(&id);
    });
    settle(&mut w.rt, 3);
    assert!(w.rt.state.data.elsewhere(&w.agent), "the Fonso moved");
    assert!(
        w.rt.state.windows.first().dialog.is_none(),
        "the sheet stayed open"
    );
    assert!(w.calls.runs().is_empty(), "the command ran");
}

#[test]
fn pressing_a_slash_row_opens_the_same_sheet_without_sending() {
    let mut w = window(|_| {}, Answer::Done);
    w.focus();
    w.type_text("/");
    w.click("chat-slash-row-1");
    assert_eq!(w.sent(), 0);
    assert_eq!(w.draft(), "");
    assert!(w.words("Flush context"));
    assert!(matches!(
        *w.rt.state.windows.first().dialog,
        Some(Dialog::CommandSheet(_))
    ));
}

#[test]
fn slash_stop_everything_only_opens_the_same_review_as_commands() {
    for (query, pointer) in [
        ("/stop", false),
        ("/stop-everything", true),
        ("/stop_everything", false),
    ] {
        let mut w = window(|list| list.commands.clear(), Answer::Done);
        w.rt.update(|s, _| s.model.source = alfonso_core::model::Source::Live);
        let name = w.rt.state.agent(&w.agent).unwrap().name.clone();
        w.focus();
        w.type_text(query);
        assert!(w.words(&format!("Stop everything {name} started…")));
        assert!(!w.has("chat-slash-row-1"));
        if pointer {
            w.click("chat-slash-row-0");
        } else {
            w.key(Key::Enter);
        }
        let Some(Dialog::StopEverything(opened)) = &*w.rt.state.windows.first().dialog else {
            panic!("expected the hold dialog")
        };
        assert_eq!(opened.key, w.key);
        assert_eq!(w.sent(), 0);
        assert_eq!(w.draft(), "");
        assert!(w.calls.runs().is_empty());
        assert!(w.calls.previews().is_empty());
    }
}

#[test]
fn a_chat_with_no_commands_keeps_sending_slash_words_as_messages() {
    let mut w = window(|list| list.commands.clear(), Answer::Done);
    w.focus();
    w.type_text("/fl");
    assert!(!w.has(SLASH));
    crate::screen_tests::physical_return(&mut w.rt);
    assert_eq!(w.sent(), 1);
    assert_eq!(w.rt.state.chat_sends.as_ref().unwrap()[0].text, "/fl");
}

#[test]
fn a_recorded_chat_does_not_offer_commands_for_its_read_only_transcript() {
    let mut w = window(|_| {}, Answer::Done);
    w.rt.update(|s, _| {
        let chat = s.data.chat_of(&w.agent).unwrap();
        crate::shown::Shown::apply(&mut s.chats_beside.recorded, |held| held.insert(chat));
    });
    w.focus();
    w.type_text("/");
    assert!(!w.has(SLASH));
    assert!(w.calls.previews().is_empty());
}

#[test]
fn a_reading_command_shows_the_preview_and_no_run_control() {
    let mut w = window(|_| {}, Answer::Done);
    w.sheet("status");
    assert!(w.has(STATUS_TABLE));
    assert!(w.has("command-facts"));
    assert!(w.words("Only reads"));
    assert!(!w.has(RUN));
    w.key(Key::Enter);
    assert!(w.calls.runs().is_empty());
}

#[test]
fn a_reversible_command_runs_on_one_press_but_not_twice_while_waiting() {
    let mut w = window(make_reversible, Answer::Out);
    w.sheet("flush");
    w.click(RUN);
    assert_eq!(w.calls.runs().len(), 1);
    assert!(w.words("Running…"));
    assert!(w.words("Closing this doesn’t stop it."));
    w.key(Key::Enter);
    assert_eq!(w.calls.runs().len(), 1);
}

#[test]
fn a_command_hold_let_go_early_sends_nothing() {
    let mut w = window(|_| {}, Answer::Done);
    w.sheet("flush");
    let at = w.down();
    assert!(w.rt.state.windows.first().holds.is_holding());
    w.time(1.2);
    assert!(w.calls.runs().is_empty());
    w.up((at.0 - 250., at.1));
    w.time(0.6);
    assert!(w.calls.runs().is_empty(), "an early release sent the run");
    assert!(!w.rt.state.windows.first().holds.is_holding());
}

#[test]
fn a_command_runs_once_after_a_full_hold_but_never_on_a_tap_close_or_activation() {
    let mut w = window(|_| {}, Answer::Done);
    w.sheet("flush");
    w.rt.accessibility_action(RUN, rune::accesskit::Action::Click, None);
    w.time(3.2);
    assert!(!w.rt.state.windows.first().holds.is_holding());
    assert!(w.calls.runs().is_empty());
    w.key(Key::Enter);
    assert!(
        w.rt.key_up(event(Key::Enter)),
        "no control can hear the release"
    );
    w.rt.frame(0.);
    assert!(
        !w.rt.state.windows.first().holds.is_holding(),
        "a tap still holds the command"
    );
    w.time(3.2);
    assert!(w.calls.runs().is_empty());
    w.down();
    assert!(w.rt.state.windows.first().holds.is_holding());
    w.key(Key::Escape);
    w.time(3.2);
    assert!(w.calls.runs().is_empty());
    assert!(w.rt.state.data.commands.all.attempts.is_empty());
    assert!(matches!(
        *w.rt.state.windows.first().dialog,
        Some(Dialog::CommandSheet(_))
    ));
    // Rune uses Escape to release the pointer capture before a key can reach the sheet.
    w.rt.key_up(event(Key::Escape));
    w.rt.frame(0.);
    w.key(Key::Escape);
    assert!(w.rt.state.windows.first().dialog.is_none());
    w.rt.pointer_up(1., 1.);
    w.rt.frame(0.);
    std::thread::sleep(commands::PREVIEW_INTERVAL);
    w.sheet("flush");
    w.key(Key::Enter);
    assert!(w.rt.state.windows.first().holds.is_holding());
    w.time(1.3);
    assert!(w.calls.runs().is_empty());
    assert!(w.words(rules::KEEP_HOLDING));
    w.time(0.25);
    w.rt.key_up(event(Key::Enter));
    assert_eq!(w.calls.runs().len(), 1);
    assert!(w.words(commands::outcome_words("scheduled")));
}

#[test]
fn a_short_chat_can_have_nothing_to_summarize_after_an_available_preview() {
    let mut w = window(|_| {}, Answer::ShortChat);
    w.sheet("wrapup");
    assert!(w.has(RUN));
    assert!(!w.words("To summarize"));
    let at = w.down();
    w.time(1.6);
    w.up(at);
    settle(&mut w.rt, 3);
    assert_eq!(w.calls.runs().len(), 1);
    assert!(
        w.words("Nothing to summarize yet."),
        "a short chat is not an unknown outcome"
    );
    assert!(!w.words(commands::UNKNOWN_OUTCOME));
    assert!(!w.has(RUN));
}

#[test]
fn changing_a_setting_waits_for_and_runs_the_new_preview_version() {
    let mut w = window(|_| {}, Answer::Done);
    w.sheet("wrapup");
    assert_eq!(w.calls.previews().len(), 1);
    w.click("command-field-0");
    w.key(Key::Command('a'));
    w.type_text("42");
    assert!(w.words("· updating…"));
    assert_eq!(w.calls.previews().len(), 1);
    w.key(Key::Enter);
    assert_eq!(
        w.calls.runs().len(),
        0,
        "a setting's Return ran the command"
    );
    std::thread::sleep(commands::PREVIEW_INTERVAL);
    w.time(0.5);
    assert_eq!(w.calls.previews().len(), 2);
    assert_eq!(w.calls.previews()[1]["args"]["messages_to_keep"], 42);
    assert!(w.words("· updates as you change it"));
    w.key(Key::Escape);
    assert!(w.focused(SURFACE));
    w.key(Key::Enter);
    w.time(3.1);
    let sent = w.calls.runs();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["args"]["messages_to_keep"], 42);
    assert_eq!(sent[0]["preview_version"], "b".repeat(64));
}

#[test]
fn the_dreamer_task_picker_draws_the_served_keeper_label() {
    let describe: Value = serde_json::from_str(include_str!(
        "../../../fixtures/mc-user-commands-samples-v10/describe.json"
    ))
    .unwrap();
    let command = describe["commands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|command| command["id"] == "dreamer_run_now")
        .unwrap();
    let keeper =
        serde_json::from_value(json!({"module": "magic-context", "command": command})).unwrap();
    let mut w = window(|list| list.commands.push(keeper), Answer::Done);
    w.sheet("dreamer_run_now");
    assert!(w.words("Run dreamer task now"));
    assert!(w.words(
        "Starts one of the project's dreamer tasks now, unless the project's lock is held. The run counts as the task's scheduled run."
    ));
    let task = labelled(&w.rt, "Task").expect("task picker");
    click(&mut w.rt, task);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while !w.words("Memory keeper") && std::time::Instant::now() < until {
        settle(&mut w.rt, 1);
    }
    assert!(w.words("Memory keeper"));
    assert!(!w.words("keeper"));
    assert!(w.calls.runs().is_empty());
}

#[test]
fn a_setting_without_a_default_holds_back_the_preview_and_says_what_is_needed() {
    let mut w = window(
        |list| {
            let command = &mut list
                .commands
                .iter_mut()
                .find(|row| row.command.id == "wrapup")
                .unwrap()
                .command;
            command.args[0].default = None;
        },
        Answer::Done,
    );
    w.sheet("wrapup");
    assert!(w.has("command-reason"));
    assert!(w.words(rules::NEEDED));
    assert!(
        w.words(
            &Unready::Needed {
                label: "Keep the newest N messages".into(),
                kind: commands::ArgKind::Number
            }
            .words()
        )
    );
    assert!(w.calls.previews().is_empty());
    w.key(Key::Enter);
    w.time(3.2);
    assert!(w.calls.runs().is_empty());
}

#[test]
fn return_on_a_focused_toggle_flips_it_and_neither_runs_nor_holds_the_command() {
    let mut w = window(
        |list| {
            let command = &mut list
                .commands
                .iter_mut()
                .find(|row| row.command.id == "wrapup")
                .unwrap()
                .command;
            command.args.push(
                serde_json::from_value(json!({
                    "key": "dry_run",
                    "kind": "toggle",
                    "label": "Only say what would go",
                    "default": false
                }))
                .unwrap(),
            );
        },
        Answer::Done,
    );
    w.sheet("wrapup");
    let toggle = |w: &Window| match opened(&w.rt.state, crate::state::FIRST)
        .expect("the open sheet")
        .fields[1]
    {
        Field::Toggle(on) => on,
        _ => panic!("the second setting is a toggle"),
    };
    assert!(!toggle(&w));
    w.rt.update(|_, tx| tx.focus("command-toggle-1", false));
    settle(&mut w.rt, 2);
    assert!(w.focused("command-toggle-1"));
    // Return does what Space and a click do on a switch: it flips the
    // setting, and that is all it does.
    w.key(Key::Enter);
    assert!(toggle(&w), "Return flips a focused toggle");
    w.rt.key_up(event(Key::Enter));
    w.time(3.2);
    assert!(
        !w.rt.state.windows.first().holds.is_holding(),
        "Return on a toggle started the command's hold"
    );
    assert!(
        w.calls.runs().is_empty(),
        "Return on a toggle ran the command"
    );
    w.key(Key::Enter);
    assert!(!toggle(&w), "a second Return flips it back");
    w.time(3.2);
    assert!(w.calls.runs().is_empty());
}

#[test]
fn a_refusal_is_worded_by_core_and_only_an_uncertain_attempt_can_be_retried() {
    for (answer, code, retry) in [
        (Answer::Refused, "unknown_command", false),
        (Answer::Uncertain, "command_outcome_unknown", true),
    ] {
        let mut w = window(make_reversible, answer);
        w.sheet("flush");
        w.click(RUN);
        assert!(w.words(commands::refusal_words(code)));
        assert_eq!(w.has(RETRY), retry);
        w.time(3.2);
        let sent = w.calls.runs();
        assert_eq!(sent.len(), 1);
        if retry {
            w.answer.set(Answer::Done);
            w.click(RETRY);
            assert_eq!(w.calls.runs(), vec![sent[0].clone(), sent[0].clone()]);
        }
    }
}

#[test]
fn a_stale_run_says_so_and_reads_a_fresh_preview() {
    let mut w = window(make_reversible, Answer::Stale);
    w.sheet("flush");
    let first = w.calls.previews();
    assert_eq!(first.len(), 1);
    w.click(RUN);
    assert!(w.words(commands::outcome_words("preview_stale")));
    std::thread::sleep(commands::PREVIEW_INTERVAL);
    w.time(0.5);
    assert_eq!(w.calls.previews(), vec![first[0].clone(), first[0].clone()]);
    assert_eq!(w.calls.runs().len(), 1, "a new run needs a new press");
}

#[test]
fn previews_need_a_visible_list_or_sheet_and_a_window_in_front() {
    let mut w = window(|_| {}, Answer::Done);
    crate::screen_tests::quiet_motion(&mut w.rt);
    assert!(w.rt.wake_deadline().is_none());
    w.focus();
    w.type_text("/fl");
    assert_eq!(w.calls.previews().len(), 1);
    w.key(Key::Escape);
    w.rt.window_focus(false);
    w.sheet("status");
    assert_eq!(w.calls.previews().len(), 1);
    w.rt.window_focus(true);
    settle(&mut w.rt, 4);
    assert_eq!(w.calls.previews().len(), 2);
    assert!(w.has(STATUS_TABLE));
    w.key(Key::Escape);
    // Closing the sheet hands the keyboard back to the message field, whose
    // caret asks for a wake of its own at every blink while the window is in
    // front. Take the keyboard from the field, so that a wake still asked
    // for below can only be a preview read left scheduled.
    w.rt.update(|_, tx| tx.blur());
    w.time(0.5);
    assert_eq!(w.calls.previews().len(), 2);
    assert!(w.rt.wake_deadline().is_none());
}

#[test]
fn the_commands_section_uses_the_focused_chat_and_opens_its_sheet() {
    let mut w = window(|_| {}, Answer::Done);
    w.focus();
    w.key(Key::Command('k'));
    w.type_text("flush");
    assert!(w.words("COMMANDS"));
    assert!(w.words("Flush context"));
    w.key(Key::Enter);
    assert!(matches!(
        *w.rt.state.windows.first().dialog,
        Some(Dialog::CommandSheet(_))
    ));
    assert!(w.words("Flush context"));
    assert!(w.calls.runs().is_empty());
    w.key(Key::Escape);
    assert!(w.focused(&w.field()));
}

#[test]
fn a_scripted_window_reads_previews_but_neither_presses_nor_holds_send() {
    for once in [true, false] {
        let mut w = window(
            |list| {
                if once {
                    make_reversible(list);
                }
            },
            Answer::Done,
        );
        w.rt.update(|s, _| s.windows.first_mut().gate.look_only());
        w.sheet("flush");
        assert_eq!(w.calls.previews().len(), 1);
        assert!(w.has("command-figure"));
        if once {
            w.click(RUN);
        } else {
            w.down();
        }
        w.time(3.2);
        assert!(
            w.calls.runs().is_empty(),
            "a scripted control sent a command"
        );
        assert!(w.rt.state.data.commands.all.attempts.is_empty());
    }
}

#[test]
fn a_preview_that_changes_during_a_hold_is_not_authorized_by_that_hold() {
    let mut w = window(|_| {}, Answer::Done);
    w.sheet("flush");
    w.key(Key::Enter);
    assert!(w.rt.state.windows.first().holds.is_holding());
    w.rt.update(|s, _| {
        let params = opened(s, crate::state::FIRST)
            .unwrap()
            .params
            .clone()
            .unwrap();
        let mut new: commands::Preview = commands::decode(FLUSH).unwrap();
        new.version = "c".repeat(64);
        preview(s, &params, new);
    });
    w.time(3.2);
    assert!(w.calls.runs().is_empty());
    assert!(w.rt.state.data.commands.all.attempts.is_empty());
    w.rt.key_up(event(Key::Enter));
    w.key(Key::Enter);
    w.time(3.2);
    assert_eq!(w.calls.runs()[0]["preview_version"], "c".repeat(64));
}

#[test]
fn an_approval_hold_says_what_it_waits_for_and_focus_loss_cancels_an_unfinished_hold() {
    let mut w = window(
        |list| {
            let flush = list
                .commands
                .iter_mut()
                .find(|row| row.command.id == "flush")
                .unwrap();
            flush.command.effects.push("widen".into());
        },
        Answer::Out,
    );
    w.sheet("flush");
    let at = w.down();
    assert!(w.rt.state.windows.first().holds.is_holding());
    w.rt.window_focus(false);
    w.time(3.2);
    assert!(w.calls.runs().is_empty());
    assert!(matches!(
        *w.rt.state.windows.first().dialog,
        Some(Dialog::CommandSheet(_))
    ));
    w.up(at);
    w.rt.window_focus(true);
    settle(&mut w.rt, 2);
    w.rt.update(|_, tx| tx.focus(SURFACE, false));
    settle(&mut w.rt, 2);
    w.key(Key::Enter);
    w.time(3.2);
    assert_eq!(w.calls.runs().len(), 1);
    assert!(w.words("Waiting for approval on this computer"));
    assert!(w.words("Closing this doesn’t stop it."));
}
