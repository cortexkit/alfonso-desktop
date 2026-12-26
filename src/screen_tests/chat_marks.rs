use super::*;
use crate::chat::scenes::{hold_chat, marks_states};
use crate::chat::served;
use crate::source::connection::testing::LinkControl;
use alfonso_core::chat_levels::Stretches;
use alfonso_core::wire::context::{SessionRef, States};
use alfonso_core::wire::map_states::{MapRequest, ROUND_GAP};
use std::time::Instant;

/// The row of the second call of the run, the stamped one.
fn stamped() -> String {
    format!("row-{}", served::call("m2", "read-1"))
}

/// The stripes of the call of the next message, the dropped one.
fn stripes() -> String {
    format!("stripes-{}", served::call("m3", "read-0"))
}

/// The folded line of the run, named by its first call.
fn stretch() -> String {
    format!("run:{}", served::call("m2", "read-0"))
}
const SEAL: &str = "Stamped: to be dropped";

struct ChatWindow {
    rt: Runtime<App>,
    agent: String,
    session: SessionRef,
    now: Instant,
    _link: LinkControl,
}

impl ChatWindow {
    fn new(level: Level) -> Self {
        let mut rt = window_of((1728., 1080.));
        let agent = rt.state.model.agents.first().unwrap().id.clone();
        let now = Instant::now();
        let (live, link) = LinkControl::start();
        let mut session = None;
        rt.update(|s, _| {
            s.show_alone(agent.clone());
            session = Some(hold_chat(s, &agent, level, "marks", now).1);
            *s.live = Some(live);
        });
        let wanted = if level == Level::Activity {
            stretch()
        } else {
            stamped()
        };
        frame_until(
            &mut rt,
            |rt| rect_of(rt, &wanted).is_some(),
            "the stored chat drew before the states answered",
        );
        Self {
            rt,
            agent,
            session: session.unwrap(),
            now,
            _link: link,
        }
    }

    fn apply(&mut self, answer: Result<States, String>, again: bool) {
        if again {
            self.now += ROUND_GAP;
        }
        let session = &self.session;
        let now = self.now;
        self.rt.update(|s, _| {
            if again {
                s.data.map_states.read_again(session);
            }
            apply(s, session, now, answer);
        });
    }

    fn builds(&self) -> usize {
        self.rt
            .state
            .chat_of(
                crate::state::FIRST,
                2,
                &crate::chat::subject::Subject::Alfonso(self.agent.clone()),
            )
            .unwrap()
            .built_rows()
    }

    fn wait_for_seal(&mut self) {
        frame_until(
            &mut self.rt,
            has_seal,
            "a newly stamped call did not gain its seal",
        );
    }
}

/// The read of the states that is due for the rows the chat shows.
fn due(s: &mut App, session: &SessionRef, now: Instant) -> Option<MapRequest> {
    let key = (session.harness.clone(), session.session.clone());
    let mut shown = s.chats_beside.messages();
    let (_, revision, names) = shown.find(|(chat, ..)| **chat == key)?;
    s.data.mark_request_at(session, (revision, names), now)
}

fn apply(s: &mut App, session: &SessionRef, now: Instant, answer: Result<States, String>) {
    let request = due(s, session, now).expect("a shown chat must have a states request due");
    crate::shown::ShownBy::quiet(&mut s.data.map_states).begin(&request, now);
    s.data.apply_map_states(session, &request, answer);
}

pub(super) fn frame_until(
    rt: &mut Runtime<App>,
    ready: impl Fn(&Runtime<App>) -> bool,
    message: &str,
) {
    // These tests apply their reply synchronously. Frames only let the window
    // poll that state and lay out any newly mounted content.
    for _ in 0..12 {
        rt.frame(0.);
        if ready(rt) {
            return;
        }
    }
    // Words appear at a pace, which no test here is about.
    all_words_out(rt);
    assert!(ready(rt), "{message}");
}

fn has_seal(rt: &Runtime<App>) -> bool {
    rt.elements()
        .iter()
        .any(|element| element.label.as_deref() == Some(SEAL) && !element.exiting)
}

fn open_activity(w: &mut ChatWindow) {
    let summary = rect_of(&w.rt, &stretch()).unwrap();
    click(&mut w.rt, summary);
    frame_until(
        &mut w.rt,
        |rt| rect_of(rt, &stamped()).is_some(),
        "Activity opened the stretch",
    );
}

#[test]
fn a_stored_stamped_call_has_a_seal_at_work_and_everything_but_not_activity() {
    for level in [Level::Work, Level::Everything, Level::Activity] {
        let mut w = ChatWindow::new(level);
        w.apply(Ok(marks_states()), false);
        if level == Level::Activity {
            open_activity(&mut w);
            assert!(!has_seal(&w.rt));
        } else {
            w.wait_for_seal();
        }
    }
}

#[test]
fn a_dropped_call_has_stripes_at_every_level_that_shows_calls() {
    for level in [Level::Work, Level::Everything, Level::Activity] {
        let mut w = ChatWindow::new(level);
        w.apply(Ok(marks_states()), false);
        if level == Level::Activity {
            open_activity(&mut w);
        }
        frame_until(
            &mut w.rt,
            |rt| rect_of(rt, &stripes()).is_some(),
            "the dropped call is missing its stripes",
        );
    }
}

#[test]
fn a_call_shows_its_tokens_at_everything_with_a_tilde_for_an_estimate() {
    let mut w = ChatWindow::new(Level::Everything);
    assert!(top_of(&w.rt, "~1,200 tok").is_none());
    w.apply(Ok(marks_states()), false);
    frame_until(
        &mut w.rt,
        |rt| top_of(rt, "~1,200 tok").is_some(),
        "the stored estimate should read ~1,200 tok",
    );
    assert!(top_of(&w.rt, "700 tok").is_some());
    assert!(top_of(&w.rt, "dropped · 3 tok").is_some());
    assert!(rect_of(&w.rt, &format!("row-{}", served::call("m2", "read-2"))).is_some());
    assert!(
        top_of(&w.rt, "0 tok").is_none(),
        "an unnamed call has no count"
    );
}

#[test]
fn a_run_sums_its_tokens_and_marks_a_sum_with_an_estimated_call() {
    let mut w = ChatWindow::new(Level::Everything);
    w.rt.update(|s, _| {
        let mut view = Level::Everything.view();
        view.stretches = Stretches::Older;
        s.chat_levels.set(Level::Everything, view);
    });
    w.apply(Ok(marks_states()), false);
    frame_until(
        &mut w.rt,
        |rt| top_of(rt, "~1,900 tok").is_some(),
        "the run should sum 700 and ~1,200 tokens",
    );
}

#[test]
fn marks_arriving_after_the_first_draw_build_the_rows_without_input() {
    let mut w = ChatWindow::new(Level::Everything);
    let before = w.builds();
    assert!(before > 0 && !has_seal(&w.rt));
    w.apply(Ok(marks_states()), false);
    w.wait_for_seal();
    assert!(
        w.builds() > before,
        "a new mark must rebuild an already drawn row"
    );
    eprintln!("mark arrival: {} row builds", w.builds() - before);
}

#[test]
fn a_mark_rebuild_keeps_the_scroll_position_and_text_selection() {
    let mut w = ChatWindow::new(Level::Everything);
    let key = w.rt.state.data.chat_of(&w.agent).unwrap();
    w.rt.update(|s, _| {
        let page = crate::chat::scenes::marks_messages();
        s.data.hold_messages(&key, &page);
        let first = page[0].clone();
        let tail: Vec<_> = (4..45)
            .map(|n| {
                let mut message = first.clone();
                message.message_id = format!("tail-{n}");
                message.ordinal = Some(n);
                message
            })
            .collect();
        s.data.chat_stores(&key, &tail);
    });
    frame_until(
        &mut w.rt,
        |rt| {
            rt.state
                .chat_reader(crate::state::FIRST, 2, &w.agent)
                .unwrap()
                .row_keys()
                .iter()
                .any(|key| *key == served::person("tail-44"))
        },
        "the appended messages should be in the chat projection",
    );
    w.rt.update(|_, tx| tx.scroll_key_to(format!("rows-2/{}", served::person("m1")), 0.));
    frame_until(
        &mut w.rt,
        |rt| rect_of(rt, &stamped()).is_some(),
        "the reader scrolled back to the old calls",
    );
    let text =
        w.rt.elements()
            .into_iter()
            .find(|e| {
                e.text.as_deref() == Some("Did the build pass?") && e.path.contains("/m1:person/")
            })
            .unwrap();
    w.rt.update(|_, tx| tx.select_text(text.path, 8..13));
    frame_until(
        &mut w.rt,
        |rt| rt.selected_text().as_deref() == Some("build"),
        "the old message has selected words",
    );
    let top = rect_of(&w.rt, &stamped()).unwrap()[1];
    w.apply(Ok(marks_states()), false);
    w.wait_for_seal();
    assert_eq!(w.rt.selected_text().as_deref(), Some("build"));
    assert!(
        (rect_of(&w.rt, &stamped()).unwrap()[1] - top).abs() < 1.,
        "marks moved the reader's place"
    );
}

#[test]
fn a_states_read_equal_to_the_last_builds_no_row() {
    let mut w = ChatWindow::new(Level::Everything);
    w.apply(Ok(marks_states()), false);
    w.wait_for_seal();
    let before = w.builds();
    w.apply(Ok(marks_states()), true);
    w.rt.frame(0.);
    w.rt.frame(0.);
    assert_eq!(w.builds() - before, 0, "an equal read built a row");
}

#[test]
fn eight_visible_chats_each_read_once_then_rest_and_are_released_off_screen() {
    let mut rt = super::busy_fleet::window(super::busy_fleet::EIGHT_CHATS);
    let (live, _link) = LinkControl::start();
    let now = Instant::now();
    let mut sessions = Vec::new();
    rt.update(|s, _| {
        let agents: Vec<_> = s
            .view_of(crate::state::FIRST)
            .root
            .group_subjects()
            .into_iter()
            .map(|(_, agent)| agent.to_owned())
            .collect();
        for (n, agent) in agents.iter().enumerate() {
            sessions.push(hold_chat(s, agent, Level::Everything, &format!("marks-{n}"), now).1);
        }
        *s.live = Some(live);
    });
    rt.frame(0.);
    assert_eq!(sessions.len(), 8);
    let count = |s: &mut App| {
        sessions
            .iter()
            .filter(|session| due(s, session, now).is_some())
            .count()
    };
    assert_eq!(
        count(&mut rt.state),
        8,
        "every shown chat needs one states request"
    );
    rt.update(|s, _| {
        for session in &sessions {
            assert!(
                !s.data.map_states.held(session),
                "a chat must not request older history as a map"
            );
            apply(s, session, now, Ok(marks_states()));
        }
    });
    rt.frame(0.);
    assert_eq!(
        count(&mut rt.state),
        0,
        "an idle page needs no states requests"
    );
    let builds = |s: &App| {
        s.shown_panes(crate::state::FIRST)
            .into_iter()
            .filter_map(|(pane, component)| {
                component.is_chat().then_some(())?;
                let (_, agent) = s.view_of(crate::state::FIRST).root.pane_subject(pane)?;
                let key = s.data.chat_of(agent)?;
                let session = s.data.runners.context_ref(key)?;
                Some((
                    session,
                    s.chat_reader(crate::state::FIRST, pane, agent)?
                        .built_rows(),
                ))
            })
            .collect::<std::collections::HashMap<_, _>>()
    };
    let before = builds(&rt.state);
    rt.update(|s, _| {
        let mut answer = marks_states();
        let States::Ready { messages, .. } = &mut answer else {
            unreachable!()
        };
        messages[1].stamped_parts.clear();
        s.data.map_states.read_again(&sessions[0]);
        apply(s, &sessions[0], now + ROUND_GAP, Ok(answer));
    });
    rt.frame(0.);
    let after = builds(&rt.state);
    assert_eq!(before.len(), 8);
    for session in &sessions[1..] {
        assert_eq!(
            after[session], before[session],
            "a different chat's mark built a row"
        );
    }
    rt.update(|s, _| {
        s.show_pane_alone(
            s.windows.first().focus.clone(),
            crate::views::Component::Board,
        )
    });
    rt.frame(0.);
    assert!(
        sessions
            .iter()
            .all(|session| !rt.state.data.map_states.reads(session)),
        "off-screen chats still held their states"
    );
}

#[test]
fn a_session_refused_by_magic_context_still_draws_the_unmarked_chat() {
    let mut w = ChatWindow::new(Level::Everything);
    let before = w.builds();
    w.apply(Err("Magic Context refused the session".into()), false);
    w.rt.frame(0.);
    assert!(rect_of(&w.rt, &stamped()).is_some());
    assert!(!has_seal(&w.rt));
    assert!(rect_of(&w.rt, &stripes()).is_none());
    assert!(top_of(&w.rt, "Magic Context refused the session").is_none());
    let later = w.now + ROUND_GAP / 2;
    assert!(due(&mut w.rt.state, &w.session, later).is_none());
    assert_eq!(w.builds(), before);
}

#[test]
fn opening_a_marked_call_copies_the_stamp_and_count_into_the_existing_head() {
    let mut w = ChatWindow::new(Level::Everything);
    w.apply(Ok(marks_states()), false);
    w.wait_for_seal();
    assert!(top_of(&w.rt, "~1,200 tok").is_some());
    let call = rect_of(&w.rt, &stamped()).unwrap();
    click(&mut w.rt, call);
    frame_until(
        &mut w.rt,
        |rt| top_of(rt, "To be dropped").is_some(),
        "the call head should show its stamp",
    );
    assert!(
        top_of(&w.rt, "1200 tokens").is_some(),
        "the dialog keeps its own count formatter"
    );
}

/// A call the model never received costs it nothing. Its row and its opened
/// head say so in words: a count of nothing would read as a call that was
/// sent and was free.
#[test]
fn a_call_the_model_never_received_says_so_instead_of_a_count() {
    use alfonso_core::panes::call_dialog::{NOT_SENT, NOT_SENT_SHORT};

    let scene = |name: &str| {
        let mut rt = window_of((1400., 1000.));
        let (_, scene) = crate::SCENES.iter().find(|(key, _)| *key == name).unwrap();
        rt.update(|s, _| scene(s));
        settle(&mut rt, 4);
        rt
    };

    let rt = scene("chat-marks-not-sent");
    assert!(
        top_of(&rt, NOT_SENT_SHORT).is_some(),
        "the row doesn't say the call wasn't sent"
    );
    assert!(
        rt.elements()
            .iter()
            .any(|el| !el.exiting && el.label.as_deref() == Some(NOT_SENT)),
        "the short words have no full label for a screen reader"
    );
    assert!(top_of(&rt, "0 tok").is_none(), "the row counts no tokens");

    let rt = scene("call-read-not-sent");
    assert!(
        top_of(&rt, NOT_SENT).is_some(),
        "the opened call doesn't say it wasn't sent"
    );
    assert!(top_of(&rt, "0 tokens").is_none());
}

/// What the open call dialog's head says of the call's cost and marks: its
/// token count (the chat's rows write theirs "tok"), and its stamp or drop.
fn call_head(rt: &Runtime<App>) -> (Vec<String>, Vec<String>) {
    let words: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|element| !element.exiting)
        .filter_map(|element| element.text)
        .collect();
    let counts = words
        .iter()
        .filter(|words| {
            words
                .strip_suffix(" tokens")
                .is_some_and(|count| count.chars().all(|c| c.is_ascii_digit()))
        })
        .cloned()
        .collect();
    let marks = words
        .iter()
        .filter(|words| {
            ["To be dropped", "Dropped from what the Fonso keeps"].contains(&words.as_str())
        })
        .cloned()
        .collect();
    (counts, marks)
}

/// What the head of each call in the marks chat says once Magic Context's
/// states are read: the token count the chat's host reported for the first,
/// the stamped estimate for the second, nothing for the third, which Magic
/// Context doesn't name, and the drop of the fourth's whole message.
fn expected_head(id: &alfonso_core::panes::call_dialog::CallId) -> (Vec<String>, Vec<String>) {
    let words = |list: &[&str]| list.iter().map(|words| (*words).to_owned()).collect();
    match (id.message.as_str(), id.part) {
        ("m2", 0) => (words(&["700 tokens"]), words(&[])),
        ("m2", 1) => (words(&["1200 tokens"]), words(&["To be dropped"])),
        ("m2", 2) => (words(&[]), words(&[])),
        ("m3", 0) => (words(&[]), words(&["Dropped from what the Fonso keeps"])),
        other => panic!("no call {other:?} in the marks chat"),
    }
}

fn open_call(rt: &Runtime<App>) -> alfonso_core::panes::call_dialog::CallId {
    match &*rt.state.windows.first().dialog {
        Some(crate::dialog::Dialog::Call(opened)) => opened.id.clone(),
        _ => panic!("a call dialog is open"),
    }
}

fn call_key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

/// Steps with `key` and waits for the head of the call it reaches.
fn step_to(rt: &mut Runtime<App>, key: Key, message: &str, part: usize) {
    call_key(rt, key);
    frame_until(
        rt,
        |rt| {
            let id = open_call(rt);
            id.message == message && id.part == part
        },
        "the step did not reach the call",
    );
    rt.frame(0.);
    assert_eq!(
        call_head(rt),
        expected_head(&open_call(rt)),
        "the head of {message}:{part} after a step"
    );
}

/// Each call the dialog steps to is headed with its own count and marks,
/// as opening it from its row heads it.
#[test]
fn stepping_heads_each_call_with_its_own_count_and_marks() {
    let mut w = ChatWindow::new(Level::Everything);
    w.apply(Ok(marks_states()), false);
    w.wait_for_seal();
    let call = rect_of(&w.rt, &stamped()).unwrap();
    click(&mut w.rt, call);
    frame_until(
        &mut w.rt,
        |rt| call_head(rt) == expected_head(&open_call(rt)),
        "the opened call's head",
    );
    step_to(&mut w.rt, Key::Left, "m2", 0);
    step_to(&mut w.rt, Key::Right, "m2", 1);
    step_to(&mut w.rt, Key::Right, "m2", 2);
    step_to(&mut w.rt, Key::Right, "m3", 0);
}

/// A call opened again through Back, after the dialog stepped to it and
/// closed, is headed with its count as when it was open.
#[test]
fn a_call_opened_again_through_history_keeps_its_count() {
    let mut w = ChatWindow::new(Level::Everything);
    w.apply(Ok(marks_states()), false);
    w.wait_for_seal();
    let call = rect_of(&w.rt, &stamped()).unwrap();
    click(&mut w.rt, call);
    step_to(&mut w.rt, Key::Left, "m2", 0);
    call_key(&mut w.rt, Key::Escape);
    frame_until(
        &mut w.rt,
        |rt| {
            rt.state.windows.first().dialog.is_none() && rt.state.can_go(crate::state::FIRST, false)
        },
        "the dialog closed with a step back to it",
    );
    w.rt.update(|s, tx| s.go(false, tx));
    frame_until(
        &mut w.rt,
        |rt| {
            matches!(
                &*rt.state.windows.first().dialog,
                Some(crate::dialog::Dialog::Call(_))
            )
        },
        "Back opened the call again",
    );
    w.rt.frame(0.);
    let id = open_call(&w.rt);
    assert!(
        id.message == "m2" && id.part < 2,
        "Back opened {id:?}, a call with no count"
    );
    assert_eq!(call_head(&w.rt), expected_head(&id), "the head after Back");
}

/// Magic Context's states that arrive, or change, after the dialog stepped
/// to a call reach its head without another step.
#[test]
fn marks_arriving_or_changing_after_a_step_reach_the_open_head() {
    let mut w = ChatWindow::new(Level::Everything);
    let call = rect_of(&w.rt, &stamped()).unwrap();
    click(&mut w.rt, call);
    frame_until(
        &mut w.rt,
        |rt| {
            matches!(
                &*rt.state.windows.first().dialog,
                Some(crate::dialog::Dialog::Call(_))
            )
        },
        "the call dialog",
    );
    call_key(&mut w.rt, Key::Left);
    frame_until(
        &mut w.rt,
        |rt| open_call(rt).part == 0,
        "the step to the call before",
    );
    assert_eq!(call_head(&w.rt), (Vec::new(), Vec::new()));
    w.apply(Ok(marks_states()), false);
    frame_until(
        &mut w.rt,
        |rt| call_head(rt) == expected_head(&open_call(rt)),
        "the states read after the step did not reach the head",
    );
    step_to(&mut w.rt, Key::Right, "m2", 1);
    let mut unstamped = marks_states();
    let States::Ready { messages, .. } = &mut unstamped else {
        unreachable!()
    };
    messages[1].stamped_parts.clear();
    w.apply(Ok(unstamped), true);
    frame_until(
        &mut w.rt,
        |rt| call_head(rt) == (vec!["1200 tokens".to_owned()], Vec::new()),
        "a stamp Magic Context took back still heads the call",
    );
}
