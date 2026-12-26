//! The form with no pointer, from the page it is opened over to the chat its
//! message makes, and every state it can stand in on the way. Each control is
//! reached by the keys a person has ([`super::super::hands`]).
//!
//! In the form's message box Tab goes on to the next control and Escape goes Back,
//! unlike in a chat's box: the form has no pane to give the keyboard to, and the
//! status bar names Tab while the person types.

use alfonso_core::input::{Does, KeyChoice, SendKey, does, shift_return_does};
use alfonso_core::panes::quick_sessions::OpenState;

use super::super::chat::{
    Runner, box_words as chat_words, field as chat_field, queue_chat, shown as chat_shown,
    until_drawn,
};
use super::super::hands::*;
use super::choices::{hints, strip};
use super::outcomes::{made, unanswered, written};
use super::sends::fresh;
use super::*;
use crate::rail::by_command::{NEW_SESSION, SHOW_FONSOS, SHOW_SESSIONS};
use crate::rail::panel::{FILTER_BUTTON, FIRST_LINE, NEW_BUTTON, PANEL};
use crate::rail::quick_area::{AREA, COLUMN, NEW};
use crate::rail::quick_form::{AGAIN, CHANGE, MISMATCH, model_words, no_folder_words};
use crate::source::quick_sessions::area::Area;
use crate::source::quick_sessions::recorders::{Archive, page, personas_of};

const WEB: &str = "@cortexkit/persona-session-code-web";
const RETURN: Key = Key::Enter;

/// Whether window 1's rail lists sessions.
fn lists_sessions(rig: &Rig) -> bool {
    rig.rt.state.windows.first().quick_sessions.sessions
}

/// The command list leads from a page to either of the rail's lists, with the
/// keyboard on its first row, also from a collapsed rail, and to a new
/// session's form. From a row Return shows its chat.
#[test]
fn from_a_page_the_command_list_reaches_both_lists_and_a_new_session() {
    let (mut rig, a) = studio_ready((1280., 800.));
    a.script.set_rows(vec![made()]);
    a.notice(&json!({"version": 1, "changed": ["qs_folder"]}));
    rig.until("the row", |rig| rig.rows(1, A) == ["qs_folder"]);
    nowhere(&mut rig.rt);
    // This is the page of a person without a Fonso. Tab goes on from its buttons
    // through the rest of the window, so also through the rail and the list that
    // it shows. On a page of panes it goes from pane to pane.
    let row = key_of(A, "qs_folder");
    let mut passed = round(&mut rig.rt);
    assert!(passed[0].starts_with("start-"), "{passed:?}");
    passed.retain(|key| key.starts_with("rail-"));
    let rail = [
        FONSOS,
        SESSIONS,
        FILTER_BUTTON,
        NEW_BUTTON,
        &*row,
        "rail-more",
    ];
    assert_eq!(passed, rail);

    picks_command(&mut rig.rt, SHOW_FONSOS);
    assert!(!lists_sessions(&rig));
    assert!(
        at(&rig.rt).starts_with("rail-"),
        "the keyboard is at {}",
        at(&rig.rt)
    );
    // From a collapsed rail, whose switch isn't drawn.
    tap_with(&mut rig.rt, Key::Command('\\'), COMMAND);
    assert!(!*rig.rt.state.windows.first().rail_open);
    // The Sessions list is read again as it comes into sight, so its first
    // row takes the keyboard only then.
    picks_command(&mut rig.rt, SHOW_SESSIONS);
    assert!(lists_sessions(&rig) && *rig.rt.state.windows.first().rail_open);
    rig.until("the keyboard on the first row", |rig| holds(&rig.rt, &row));

    queue_chat(&a, Runner::ModelRunner, Archive::ChatV1);
    tap(&mut rig.rt, RETURN);
    assert!(chat_shown(&rig).is_some(), "Return shows the row's chat");
    assert_eq!(chat_shown(&rig).unwrap().session(), "quick-session-folder");

    // Over a session too, and from a page.
    picks_command(&mut rig.rt, NEW_SESSION);
    let over = shown(&rig).expect("a form");
    assert!(holds(&rig.rt, &words_key(over)), "at {}", at(&rig.rt));
    tap(&mut rig.rt, Key::Escape);
    assert!(chat_shown(&rig).is_some(), "Back to the session");
    super::super::entry::history_back(&mut rig.rt);
    assert!(element(&rig.rt, AREA).is_none());
    picks_command(&mut rig.rt, NEW_SESSION);
    let id = shown(&rig).expect("a form");
    assert!(holds(&rig.rt, &words_key(id)), "at {}", at(&rig.rt));
    assert!(opens(&a).is_empty());
}

/// The rows are there only where the rail offers what they do: neither in a
/// window that doesn't offer Sessions, as every window of an ordinary build,
/// and no new session where no computer is ready for one.
#[test]
fn the_command_list_offers_of_sessions_only_what_the_rail_does() {
    let mut rig = connected((1280., 800.));
    let named = |rig: &mut Rig| {
        let mut named = Vec::new();
        for words in ["Collapse the rail", NEW_SESSION, SHOW_SESSIONS, SHOW_FONSOS] {
            if finds_commands(&mut rig.rt, words).contains(&words.to_owned()) {
                named.push(words);
            }
            while rig.rt.state.windows.first().dialog.is_some() {
                tap(&mut rig.rt, Key::Escape);
            }
        }
        assert_eq!(named.remove(0), "Collapse the rail");
        named
    };
    // Its list shows sessions over a real link, which nothing made ready.
    assert_eq!(named(&mut rig), [SHOW_FONSOS]);
    picks_command(&mut rig.rt, SHOW_FONSOS);
    assert_eq!(named(&mut rig), [SHOW_SESSIONS]);
    rig.ready_here();
    assert_eq!(named(&mut rig), [NEW_SESSION, SHOW_SESSIONS]);
    rig.rt
        .update(|s, _| s.windows.first_mut().quick_sessions.offered = false);
    settle(&mut rig.rt, 2);
    assert_eq!(named(&mut rig), Vec::<&str>::new());
}

/// Asked for before anything was read, the Sessions list takes the keyboard to
/// its first row once it has one, and not from anywhere the person went
/// meanwhile.
#[test]
fn the_sessions_list_takes_the_keyboard_only_from_where_it_was_left_waiting() {
    for goes_on in [false, true] {
        let (mut rig, a) = studio_ready((1280., 800.));
        picks_command(&mut rig.rt, SHOW_FONSOS);
        rig.until("Studio's list let go", |_| a.open_watches() == 0);
        a.script.set_rows(vec![made()]);
        // Studio answers only once it is told to.
        a.script.hold_silent(true);
        picks_command(&mut rig.rt, SHOW_SESSIONS);
        rig.settle();
        assert!(holds(&rig.rt, SESSIONS), "waits at {}", at(&rig.rt));
        if goes_on {
            tap(&mut rig.rt, Key::Tab);
        }
        let went = at(&rig.rt);
        a.notice(&crate::source::quick_sessions::recorders::opening_notice());
        rig.until("the row", |rig| rig.rows(1, A) == ["qs_folder"]);
        rig.settle();
        let row = key_of(A, "qs_folder");
        assert_eq!(holds(&rig.rt, &row), !goes_on, "at {}", at(&rig.rt));
        if goes_on {
            assert_eq!(at(&rig.rt), went);
        }
    }
}

/// The New menu, by key from either list: Return or Space opens it on its
/// first line, the arrows go through it, Escape gives the keyboard back to
/// New, and Return on Quick session… opens a form ready to type in.
#[test]
fn the_new_menu_starts_a_session_by_key_from_either_list() {
    for (list, opens_it) in [(SESSIONS, RETURN), (FONSOS, Key::Text(" ".into()))] {
        let (mut rig, a) = studio_ready((1280., 800.));
        nowhere(&mut rig.rt);
        // A form covers the page, so that Tab goes through every control.
        picks_command(&mut rig.rt, NEW_SESSION);
        let first = shown(&rig).expect("a form");
        tab_to(&mut rig.rt, list);
        tap(&mut rig.rt, RETURN);
        assert_eq!(lists_sessions(&rig), list == SESSIONS);
        assert_eq!(shown(&rig), Some(first), "{list}: the form stays");
        tab_to(&mut rig.rt, NEW_BUTTON);
        tap(&mut rig.rt, opens_it.clone());
        assert!(holds(&rig.rt, FIRST_LINE), "{list}: at {}", at(&rig.rt));
        tap(&mut rig.rt, Key::Escape);
        assert!(element(&rig.rt, PANEL).is_none(), "{list}");
        assert!(holds(&rig.rt, NEW_BUTTON), "{list}: at {}", at(&rig.rt));
        assert_eq!(shown(&rig), Some(first), "{list}: Escape left the form");

        tap(&mut rig.rt, opens_it);
        tap(&mut rig.rt, Key::Down);
        assert!(holds(&rig.rt, QUICK_LINE), "{list}: at {}", at(&rig.rt));
        tap(&mut rig.rt, RETURN);
        let second = shown(&rig).expect("a form");
        assert_ne!(second, first, "{list}");
        assert!(holds(&rig.rt, &words_key(second)), "{list}");
        tap(&mut rig.rt, Key::Escape);
        assert_eq!(shown(&rig), Some(first), "{list}: Back");
        assert!(opens(&a).is_empty(), "{list}");
    }
}

/// Where the window has no sessions, Return starts one: with the keyboard
/// nowhere, and on the panel's button. On another control it acts on that
/// control alone.
#[test]
fn return_starts_a_session_where_there_are_none() {
    let mut rig = connected((1280., 800.));
    rig.ready_here();
    rig.until("no sessions", |rig| {
        rig.rail(1).is_some_and(|rail| rail.ready)
            && notice(&rig.rt).as_deref() == Some(crate::rail::sessions::EMPTY)
    });
    let stands = |rig: &mut Rig| {
        rig.rt.update(|s, tx| {
            s.windows.first_mut().quick_sessions.area = None;
            let page = s.view_of(FIRST).id.clone();
            s.windows.first_mut().quick_sessions.area = Some(Area::over(&page));
            tx.blur();
        });
        rig.until("the panel", |rig| element(&rig.rt, COLUMN).is_some());
    };
    stands(&mut rig);
    assert_eq!(
        hints(&rig),
        strip(&[("Tab", "Next control"), ("Return", "New session")])
    );
    tap(&mut rig.rt, RETURN);
    let first = shown(&rig).expect("a form");
    assert!(holds(&rig.rt, &words_key(first)));

    stands(&mut rig);
    tab_to(&mut rig.rt, NEW);
    tap(&mut rig.rt, RETURN);
    let second = shown(&rig).expect("a form");
    assert_ne!(second, first);

    for control in [SESSIONS, FILTER_BUTTON, NEW_BUTTON] {
        stands(&mut rig);
        tab_to(&mut rig.rt, control);
        tap(&mut rig.rt, RETURN);
        assert_eq!(shown(&rig), None, "{control}: Return started a session");
        assert!(element(&rig.rt, COLUMN).is_some(), "{control}");
        if control != SESSIONS {
            assert!(element(&rig.rt, PANEL).is_some(), "{control}: its menu");
            tap(&mut rig.rt, Key::Escape);
            assert!(holds(&rig.rt, control), "at {}", at(&rig.rt));
        }
    }
}

impl Desk {
    /// The form's state as its status bar names the keys.
    #[track_caller]
    fn says_keys(&self, pairs: &[(&str, &'static str)]) {
        assert_eq!(hints(&self.rig), strip(pairs));
    }

    /// The box holds the keyboard; types `words` there.
    #[track_caller]
    fn writes(&mut self, words: &str) {
        let box_key = words_key(self.id);
        tab_to(&mut self.rig.rt, &box_key);
        tap(&mut self.rig.rt, Key::Text(words.into()));
    }

    /// Opens the choices of the field keyed `field`, goes to the one saying
    /// `words` by the arrows, and takes it with Return.
    #[track_caller]
    fn takes_choice(&mut self, field: &str, words: &str) {
        self.until_on(field);
        let rt = &mut self.rig.rt;
        tab_to(rt, field);
        tap(rt, RETURN);
        if field == PROJECT {
            // The list with a search field: what is typed picks.
            tap(rt, Key::Text(words.to_lowercase()));
        } else {
            // A menu's row takes the keyboard; the model's dialog keeps it
            // in the search field and marks the row picked.
            let on = |rt: &Runtime<App>| {
                if field == MODEL {
                    return super::model::picked(rt).as_deref() == Some(words);
                }
                rt.elements()
                    .into_iter()
                    .any(|e| e.focused && !e.exiting && e.label.as_deref() == Some(words))
            };
            for _ in 0..12 {
                if on(rt) {
                    break;
                }
                tap(rt, Key::Down);
            }
            assert!(on(rt), "{field}: the arrows never reached {words}");
        }
        tap(rt, RETURN);
        assert!(holds(rt, field), "{field}: the keyboard is at {}", at(rt));
    }
}

/// From the page to a first message and a second, for `code` and `web`: every
/// choice, the persona by the arrows, and Return in the box. The form's box then
/// gives way to the chat's, which has the keyboard.
#[test]
fn a_session_is_started_and_written_to_by_keys_alone() {
    for (persona, selector) in [(1, CODE), (2, WEB)] {
        let (mut rig, a) = studio_ready((1280., 800.));
        nowhere(&mut rig.rt);
        picks_command(&mut rig.rt, NEW_SESSION);
        let id = shown(&rig).expect("a form");
        let mut desk = Desk { rig, a, id };
        desk.says_keys(&[("Tab", "Next control"), ("Shift Return", "New line")]);
        desk.takes_choice(COMPUTER, STUDIO);
        desk.until_read();
        desk.takes_choice(PROJECT, "two folders");
        desk.takes_choice(FOLDER, SECOND_FOLDER);
        desk.takes_choice(RUNNER, "Model Runner");
        desk.until_read();
        assert!(
            desk.form().picks().model.is_some(),
            "the runner's first model"
        );
        tab_to(&mut desk.rig.rt, &persona_key(0));
        for at_persona in 1..=persona {
            tap(&mut desk.rig.rt, Key::Right);
            assert!(holds(&desk.rig.rt, &persona_key(at_persona)));
        }
        desk.writes("Hello");
        desk.until_sends();
        desk.says_keys(&[
            ("Tab", "Next control"),
            ("Return", "Send"),
            ("Shift Return", "New line"),
        ]);
        assert!(desk.sent().is_empty(), "a choice sent something");

        desk.next_ids(&["open-folder", "message-example"]);
        let row = {
            let mut row = made();
            row["persona"] = json!(selector);
            row
        };
        let receipt = row.clone();
        desk.a
            .script
            .queue_altered(Archive::QuickSessions, "open-folder", move |reply| {
                reply["result"]["session"] = receipt;
            });
        queue_chat(&desk.a, Runner::ModelRunner, Archive::ChatV1);
        settle_gate(&mut desk.rig.rt);
        tap(&mut desk.rig.rt, RETURN);
        desk.rig.until("the chat", |rig| chat_shown(rig).is_some());
        let sent = desk.sent();
        assert_eq!(sent.len(), 1, "one Return, one message");
        assert_eq!(sent[0]["persona"], selector);
        assert_eq!(sent[0]["folder"], SECOND_FOLDER);
        assert_eq!(sent[0]["message"]["text"], "Hello");
        assert!(sent[0].get("parts").is_none(), "{}", sent[0]);

        let chat = chat_shown(&desk.rig).unwrap();
        desk.a.script.set_rows(vec![row]);
        desk.a
            .notice(&json!({"version": 1, "changed": ["qs_folder"]}));
        until_drawn(&mut desk.rig, Runner::ModelRunner.reply());
        let chat_box = chat_field(&desk.rig.rt, &chat);
        assert!(holds(&desk.rig.rt, &chat_box), "at {}", at(&desk.rig.rt));
        tap(&mut desk.rig.rt, Key::Text("And then?".into()));
        assert_eq!(chat_words(&desk.rig, &chat).as_deref(), Some("And then?"));
    }
}

/// Every Return in the form's box does what the person set it to do in every
/// chat's: it sends, or starts a new line. A message goes at most once.
#[test]
fn every_return_in_the_forms_box_does_what_the_person_set() {
    for plain in SendKey::Return.choices().iter().copied() {
        for (name, mods) in RETURNS {
            let mut desk = written();
            desk.rig
                .rt
                .update(|s, _| s.pick_send_key(SendKey::Return, plain));
            settle(&mut desk.rig.rt, 2);
            let keys = desk.rig.rt.state.input.keys();
            let wanted = match name {
                "Return" => does(plain, false),
                "Shift+Return" => shift_return_does(plain),
                "Command+Return" => does(keys.of(SendKey::Command), false),
                _ => does(keys.of(SendKey::Option), false),
            };
            let case = format!("{name}, Return set to {plain:?}");
            settle_gate(&mut desk.rig.rt);
            tap_with(&mut desk.rig.rt, RETURN, mods);
            desk.rig.settle();
            let sent = desk.sent();
            if wanted == Does::NewLine {
                assert!(sent.is_empty(), "{case}: sent");
                assert_eq!(desk.box_words(), "Hello\n", "{case}");
            } else {
                assert_eq!(sent.len(), 1, "{case}");
                assert_eq!(sent[0]["message"]["text"], "Hello", "{case}");
            }
            assert!(holds(&desk.rig.rt, &words_key(desk.id)), "{case}");
        }
    }
}

/// The ways a form can stand where nothing can be sent.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Locked {
    EmptyMessage,
    MissingPersona,
    NoApprovedFolder,
    RefusedModel,
    NoClearAnswer,
    AnotherSessionsDetails,
}

impl Locked {
    const ALL: [Self; 6] = [
        Self::EmptyMessage,
        Self::MissingPersona,
        Self::NoApprovedFolder,
        Self::RefusedModel,
        Self::NoClearAnswer,
        Self::AnotherSessionsDetails,
    ];

    /// The form standing so. One at a time: a test's thread has no room for
    /// several apps at once.
    #[track_caller]
    fn desk(self) -> Desk {
        match self {
            Self::EmptyMessage => unplaced().on_studio().with_recorded_choices(),
            Self::MissingPersona => missing_persona(),
            Self::NoApprovedFolder => {
                let mut desk = written();
                desk.choose(PROJECT, NO_ROOT);
                desk.until_says(&no_folder_words(STUDIO));
                desk
            }
            Self::RefusedModel => refused_model(),
            Self::NoClearAnswer => unanswered(),
            Self::AnotherSessionsDetails => other_details(),
        }
    }
}

fn missing_persona() -> Desk {
    let desk = unplaced();
    desk.a
        .script
        .always("session.personas", personas_of("read-not-installed"));
    let mut desk = desk.on_studio();
    desk.choose(PROJECT, ONE_ROOT);
    desk.types("Hello");
    desk
}

fn refused_model() -> Desk {
    let mut desk = written();
    desk.a
        .script
        .queue_refusal("session.open", "model_unavailable");
    desk.send();
    desk.until_says(&model_words(STUDIO));
    desk.until_read();
    desk
}

fn other_details() -> Desk {
    let mut desk = unanswered();
    let mut row = made();
    row["folder"] = json!("/Projects/Elsewhere");
    desk.a.script.set_rows(vec![row.clone()]);
    desk.a.script.queue_page(page(&[row], None));
    desk.clicks(AGAIN);
    desk.until_says(MISMATCH);
    desk
}

/// While Send is locked no Return in the box sends anything or reaches the
/// input gate, whatever the person set it to do. Where nobody knows what
/// became of the last message, the ones that would send check again.
#[test]
fn no_return_sends_while_send_is_locked() {
    for locked in Locked::ALL {
        let mut desk = locked.desk();
        let words = desk.box_words();
        let shows = desk.words_in(COMPOSER);
        let attempt = forms::attempt(&desk.rig.rt.state, desk.id).cloned();
        for plain in [KeyChoice::Queue, KeyChoice::NewLine] {
            desk.rig
                .rt
                .update(|s, _| s.pick_send_key(SendKey::Return, plain));
            let box_key = words_key(desk.id);
            tab_to(&mut desk.rig.rt, &box_key);
            desk.rig.settle();
            desk.sent();
            crate::gate::take_attempted();
            for (name, mods) in RETURNS {
                let case = format!("{locked:?}: {name}, Return set to {plain:?}");
                assert!(!desk.sends(), "{case}: Send takes a press");
                let lists = desk.a.script.lists();
                settle_gate(&mut desk.rig.rt);
                tap_with(&mut desk.rig.rt, RETURN, mods);
                desk.rig.settle();
                assert!(desk.sent().is_empty(), "{case}: sent");
                assert!(crate::gate::take_attempted().is_empty(), "{case}");
                assert_eq!(shown(&desk.rig), Some(desk.id), "{case}: left the form");
                let checks = desk.a.script.lists() > lists;
                let broke = desk.box_words() != words;
                assert!(!(checks && broke), "{case}: did both");
                if attempt == Some(OpenState::Ambiguous) {
                    assert!(checks || broke, "{case}: did nothing");
                } else {
                    assert!(!checks, "{case}: read the list");
                }
                if broke {
                    assert_eq!(desk.box_words(), format!("{words}\n"), "{case}");
                    tap(&mut desk.rig.rt, Key::Backspace);
                }
                assert_eq!(desk.box_words(), words, "{case}");
                assert!(holds(&desk.rig.rt, &box_key), "{case}");
            }
        }
        assert_eq!(desk.words_in(COMPOSER), shows, "{locked:?}");
        assert_eq!(
            forms::attempt(&desk.rig.rt.state, desk.id).cloned(),
            attempt,
            "{locked:?}"
        );
    }
}

/// What stopped a message is changed by key, and the message then goes by
/// Return: for the first time, or as a new one after a refusal.
#[test]
fn what_locks_send_is_changed_by_keys_and_the_message_goes() {
    for locked in &Locked::ALL[..4] {
        let mut desk = locked.desk();
        let case = format!("{locked:?}");
        let first = desk.sent().pop();
        match locked {
            Locked::EmptyMessage => {
                desk.says_keys(&[("Tab", "Next control"), ("Shift Return", "New line")]);
                desk.writes("Hello");
            }
            Locked::MissingPersona => {
                // Picking the one that isn't there again changes nothing.
                back_to(&mut desk.rig.rt, &persona_key(0));
                tap(&mut desk.rig.rt, RETURN);
                desk.rig.settle();
                assert!(!desk.sends(), "{case}");
                tap(&mut desk.rig.rt, Key::Right);
                assert!(holds(&desk.rig.rt, &persona_key(1)));
            }
            Locked::NoApprovedFolder => desk.takes_choice(PROJECT, "example"),
            _ => desk.takes_choice(MODEL, "Example Other"),
        }
        desk.until_sends();
        assert!(desk.sent().is_empty(), "{case}: a choice sent it");
        let box_key = words_key(desk.id);
        tab_to(&mut desk.rig.rt, &box_key);
        settle_gate(&mut desk.rig.rt);
        tap(&mut desk.rig.rt, RETURN);
        desk.rig.settle();
        let sent = desk.sent();
        assert_eq!(sent.len(), 1, "{case}");
        assert_eq!(sent[0]["message"]["text"], "Hello", "{case}");
        if let Some(first) = first {
            fresh(&first, &sent[0]);
        }
    }
}

/// Check again, reached by Tab and pressed by Return, reads the list and
/// opens the session it finds, whose chat then has the keyboard.
#[test]
fn check_again_is_reached_by_tab_and_pressed_by_return() {
    let mut desk = unanswered();
    desk.says_keys(&[("Return", "Check again")]);
    back_to(&mut desk.rig.rt, AGAIN);
    desk.a.script.set_rows(vec![made()]);
    queue_chat(&desk.a, Runner::ModelRunner, Archive::ChatV1);
    tap(&mut desk.rig.rt, RETURN);
    desk.rig.until("the chat", |rig| chat_shown(rig).is_some());
    let chat = chat_shown(&desk.rig).unwrap();
    settle(&mut desk.rig.rt, 2);
    let chat_box = chat_field(&desk.rig.rt, &chat);
    assert!(holds(&desk.rig.rt, &chat_box), "at {}", at(&desk.rig.rt));
    assert!(desk.sent().is_empty(), "a check wrote");
}

/// With a message ready to go, Return on every other control acts there
/// alone, and so does a Return that picks what its menu holds. No other
/// Return acts anywhere.
#[test]
fn a_return_on_another_control_never_sends_the_form() {
    let mut desk = written();
    crate::gate::take_attempted();
    let mut controls: Vec<String> = [
        COMPUTER,
        PROJECT,
        FOLDER,
        RUNNER,
        MODEL,
        CHANGE,
        FILTER_BUTTON,
        NEW_BUTTON,
        FONSOS,
        FILTER_BUTTON,
        SESSIONS,
    ]
    .map(str::to_owned)
    .to_vec();
    controls.extend((0..3).map(persona_key));
    let something_open = |rig: &Rig| {
        let s = &rig.rt.state;
        let window = s.windows.first();
        window.menu.is_some()
            || window.dialog.is_some()
            || window.rail_panel.is_open()
            || crate::ui::picker::open_from(s, FIRST, PROJECT)
    };
    for control in controls {
        for (name, mods) in RETURNS {
            let case = format!("{name} on {control}");
            tab_to(&mut desk.rig.rt, &control);
            settle_gate(&mut desk.rig.rt);
            tap_with(&mut desk.rig.rt, RETURN, mods);
            if name != "Return" {
                assert!(!something_open(&desk.rig), "{case}: opened something");
            }
            let opened = something_open(&desk.rig);
            if opened && [COMPUTER, RUNNER, MODEL].contains(&control.as_str()) {
                // The choice it stands on, which the form has already.
                settle_gate(&mut desk.rig.rt);
                tap(&mut desk.rig.rt, RETURN);
                assert!(!something_open(&desk.rig), "{case}: the choices stayed");
            } else if opened {
                tap(&mut desk.rig.rt, Key::Escape);
                assert!(!something_open(&desk.rig), "{case}: still open");
            }
            assert!(
                holds(&desk.rig.rt, &control),
                "{case}: the keyboard is at {}",
                at(&desk.rig.rt)
            );
            assert_eq!(shown(&desk.rig), Some(desk.id), "{case}: left the form");
        }
    }
    desk.rig.settle();
    assert!(desk.sent().is_empty(), "sent");
    let attempted = crate::gate::take_attempted();
    assert!(attempted.is_empty(), "{attempted:?}");
    assert_eq!(desk.box_words(), "Hello");
}

/// A Return held down acts once, whatever the keyboard is on next: it opens
/// the New menu or a field's choices and picks nothing, and in the box it
/// sends one message.
#[test]
fn a_held_return_acts_once() {
    let mut desk = written();
    crate::gate::take_attempted();
    for (control, opens_panel) in [(NEW_BUTTON, true), (COMPUTER, false), (CHANGE, false)] {
        tab_to(&mut desk.rig.rt, control);
        settle_gate(&mut desk.rig.rt);
        holds_return(&mut desk.rig.rt, 1.5);
        assert_eq!(shown(&desk.rig), Some(desk.id), "{control}");
        let window = desk.rig.rt.state.windows.first();
        assert_eq!(window.rail_panel.is_open(), opens_panel, "{control}");
        assert_eq!(window.menu.is_some(), control == COMPUTER, "{control}");
        assert_eq!(window.dialog.is_some(), control == CHANGE, "{control}");
        tap(&mut desk.rig.rt, Key::Escape);
        assert!(holds(&desk.rig.rt, control), "at {}", at(&desk.rig.rt));
    }
    assert!(crate::gate::take_attempted().is_empty());
    assert!(desk.sent().is_empty());
    let box_key = words_key(desk.id);
    tab_to(&mut desk.rig.rt, &box_key);
    settle_gate(&mut desk.rig.rt);
    holds_return(&mut desk.rig.rt, 1.5);
    desk.rig.settle();
    assert_eq!(desk.sent().len(), 1, "a held Return sent it again");
}
