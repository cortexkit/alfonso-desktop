//! Window tests of an approval card that goes on below its edge: an answer
//! that allows something waits until the end of the card was in sight, by
//! pointer, by key and by a screen reader, and an answer that allows nothing
//! never waits. The command card is a recorded one with a longer command; the
//! permission card is a producer's served example.

use std::{cell::RefCell, rc::Rc, sync::Arc};

use alfonso_core::gate::{Gate, Press};
use alfonso_core::model::Source;
use alfonso_core::panes::ask_dialog::approval::sight::READ_FIRST;
use alfonso_core::wire::consent::{self, AnswerRequest, Update, sandbox_escape::Choice};
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::approval_view::CARD;
use super::sight::{self, MORE};
use super::{Dialog, file_access_scenes, sandbox_scenes, send};
use crate::screen_tests::{click, read_card, rect_of, settle, top_of, window_of};
use crate::state::App;

const RUN: &str = "option-1";
const DECLINE: &str = "option-2";
mod automations;
/// The person's window, and the smallest one the app opens in.
const SIZES: [(f32, f32); 2] = [(1280., 820.), (1000., 620.)];
type Wire = Rc<RefCell<Vec<Arc<AnswerRequest>>>>;

/// A window that answers its approvals through the returned wire, with `card`
/// open.
fn window(size: (f32, f32), card: impl FnOnce(i64) -> Value + 'static) -> (Runtime<App>, Wire) {
    let mut rt = window_of(size);
    let wire = Wire::default();
    let sent = wire.clone();
    rt.update(move |s, _| {
        s.model.now = crate::screen_tests::approval_time();
        sandbox_scenes::install(s, &card(s.model.now));
        s.model.source = Source::Live;
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.panes.ask_dialog.approval_wire = Some(Box::new(move |request| {
            sent.borrow_mut().push(request.clone());
            None
        }));
    });
    settle(&mut rt, 4);
    (rt, wire)
}

fn find(rt: &Runtime<App>, key: &str) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
}

fn label(rt: &Runtime<App>, key: &str) -> String {
    find(rt, key)
        .unwrap_or_else(|| panic!("{key} is drawn"))
        .label
        .unwrap_or_default()
}

/// Whether the answer `key` can be pressed, as it is drawn.
fn ready(rt: &Runtime<App>, key: &str) -> bool {
    find(rt, key)
        .unwrap_or_else(|| panic!("{key} is drawn"))
        .focusable
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

#[test]
fn tab_shows_the_whole_decline_above_the_read_more_button() {
    // In a low window the answers scroll with the card. The last active
    // button can have focus even though its label is under the fade.
    let (mut rt, wire) = window((1280., 520.), |now| {
        sandbox_scenes::always_vector(now, false)
    });
    let decline = "option-3";
    assert!(!ready(&rt, RUN));
    assert!(find(&rt, MORE).is_some());
    for _ in 0..12 {
        press(&mut rt, Key::Tab);
        if find(&rt, decline).is_some_and(|row| row.focused) {
            break;
        }
    }
    let focused = find(&rt, decline).unwrap();
    assert!(focused.focused);
    let [_, top, _, height] = rect_of(&rt, CARD).unwrap();
    let bottom = top + height;
    let y = focused.rect[1];
    let cut = find(&rt, MORE).map_or(bottom, |edge| edge.rect[1]);
    assert!(wire.borrow().is_empty());
    assert!(
        y >= top - 1. && y + focused.rect[3] <= cut + 1.,
        "focused answer {:?}, clear vertical span {top}..{cut}",
        focused.rect
    );
    assert!(ready(&rt, RUN) || find(&rt, MORE).is_some());
}

fn number(rt: &mut Runtime<App>, digit: &str) {
    press(rt, Key::Text(digit.into()));
}

fn hit(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    click(rt, rect);
    settle(rt, 3);
}

fn offset(rt: &Runtime<App>) -> f64 {
    rt.scroll_offset_f64(CARD).map_or(0., |(_, y)| y)
}

fn choices(wire: &Wire) -> Vec<String> {
    let choice = |request: &Arc<AnswerRequest>| {
        let body: Value = serde_json::from_slice(request.body()).unwrap();
        body["params"]["choiceId"].as_str().unwrap().to_owned()
    };
    wire.borrow().iter().map(choice).collect()
}

#[test]
fn a_new_left_out_path_in_an_open_card_has_to_be_read_to_the_end() {
    let (mut rt, wire) = window(SIZES[1], |now| file_access_scenes::path_card(now, None));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while find(&rt, RUN).is_none_or(|answer| !answer.focusable) {
        assert!(
            std::time::Instant::now() < deadline,
            "the first card never became ready"
        );
        rt.frame(0.01);
    }
    assert!(find(&rt, "approval-left-out-0").is_none());

    rt.update(|s, _| {
        // The filed path changes without a new round, question, row or answer.
        let path = format!("/example/archive/{}.txt", "orchard-report".repeat(125));
        let card = consent::card(&file_access_scenes::path_card(s.model.now, Some(&path))).unwrap();
        assert!(s.data.approvals.apply(Update::All(vec![card])));
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while find(&rt, "approval-left-out-0").is_none() || find(&rt, MORE).is_none() {
        assert!(
            std::time::Instant::now() < deadline,
            "the changed card did not draw"
        );
        rt.frame(0.01);
    }
    assert!(!ready(&rt, RUN));
    assert!(ready(&rt, DECLINE));
    while !ready(&rt, RUN) {
        assert!(
            std::time::Instant::now() < deadline,
            "the card's end never came into sight"
        );
        let before = offset(&rt);
        number(&mut rt, "1");
        assert!(offset(&rt) > before, "the answer key reads on");
        assert!(wire.borrow().is_empty());
    }
    assert!(find(&rt, MORE).is_none());
}

/// A person reads a command of 30 lines page by page: the edge counts what
/// follows, "Run once" takes neither the pointer nor its key until the end,
/// and then one press runs it.
#[test]
fn a_command_that_goes_on_below_the_edge_runs_only_after_its_end_was_in_sight() {
    for size in SIZES {
        let (mut rt, wire) = window(size, sandbox_scenes::thirty_lines);
        assert!(
            label(&rt, MORE).ends_with(" more lines"),
            "{}",
            label(&rt, MORE)
        );
        assert!(!ready(&rt, RUN), "{size:?}");
        assert!(label(&rt, RUN).ends_with(READ_FIRST), "{}", label(&rt, RUN));
        assert!(ready(&rt, DECLINE), "Don't run never waits");
        hit(&mut rt, RUN);
        assert!(
            wire.borrow().is_empty(),
            "{size:?}: a click on the quiet answer"
        );
        // The answer's number reads on, and never answers.
        let mut pages = 0;
        while !ready(&rt, RUN) {
            let before = offset(&rt);
            number(&mut rt, "1");
            assert!(offset(&rt) > before, "{size:?}: 1 scrolls on");
            assert!(wire.borrow().is_empty(), "{size:?}: 1 answered on the way");
            pages += 1;
            assert!(pages < 20, "{size:?}: the end never came");
        }
        assert!(find(&rt, MORE).is_none(), "nothing follows at the end");
        assert!(!label(&rt, RUN).contains(READ_FIRST));
        number(&mut rt, "1");
        assert_eq!(choices(&wire), ["run_once"], "{size:?}");
    }
}

/// The folder and the shell the command runs in stand above it, in sight as
/// the card opens.
#[test]
fn a_command_shows_its_folder_and_shell_above_it() {
    let (rt, _) = window(SIZES[0], sandbox_scenes::thirty_lines);
    let command = rect_of(&rt, "sandbox-command").unwrap();
    for caption in ["Folder", "Shell"] {
        let top = top_of(&rt, caption).unwrap_or_else(|| panic!("{caption} is drawn"));
        assert!(
            top < command[1],
            "{caption} at {top}, the command at {command:?}"
        );
    }
}

/// The button at the edge scrolls on by a page, the last time to the end, and
/// takes no room from the card.
#[test]
fn the_button_at_the_edge_reads_on_to_the_end() {
    let (mut rt, wire) = window(SIZES[0], sandbox_scenes::thirty_lines);
    let card = rect_of(&rt, CARD).unwrap();
    let foot = rect_of(&rt, "approval-foot").unwrap();
    assert!(
        (card[1] + card[3] - foot[1]).abs() <= 1.,
        "{card:?} {foot:?}"
    );
    let button = rect_of(&rt, MORE).unwrap();
    assert!(button[1] > card[1] && button[1] + button[3] <= card[1] + card[3] + 0.5);
    for _ in 0..20 {
        if find(&rt, MORE).is_none() {
            break;
        }
        hit(&mut rt, MORE);
    }
    assert!(find(&rt, MORE).is_none());
    assert_eq!(rect_of(&rt, CARD), Some(card), "the card keeps its room");
    hit(&mut rt, RUN);
    assert_eq!(choices(&wire), ["run_once"]);
}

/// Declining needs no reading, by pointer or by key.
#[test]
fn a_long_command_can_be_declined_at_once() {
    for by_key in [true, false] {
        let (mut rt, wire) = window(SIZES[1], sandbox_scenes::thirty_lines);
        assert!(!ready(&rt, RUN));
        if by_key {
            number(&mut rt, "2");
        } else {
            hit(&mut rt, DECLINE);
        }
        assert_eq!(choices(&wire), ["decline"], "by key: {by_key}");
    }
}

/// A card that fits offers its answers as it opens.
#[test]
fn a_command_that_fits_needs_no_reading() {
    let (mut rt, wire) = window(SIZES[0], |now| sandbox_scenes::vector(now, false));
    assert!(find(&rt, MORE).is_none());
    assert!(ready(&rt, RUN));
    number(&mut rt, "1");
    assert_eq!(choices(&wire), ["run_once"]);
}

/// A smaller window takes nothing back once the end was in sight, and neither
/// does scrolling up. A changed card starts afresh.
#[test]
fn a_read_card_stays_read_until_it_says_something_else() {
    let (mut rt, wire) = window(SIZES[0], sandbox_scenes::thirty_lines);
    read_card(&mut rt);
    assert!(ready(&rt, RUN));
    rt.set_viewport((1000., 620.), 1.);
    rt.update(|_, tx| tx.scroll_to_y(CARD, 0.));
    settle(&mut rt, 4);
    assert!(find(&rt, MORE).is_some(), "more follows below again");
    assert!(ready(&rt, RUN), "but it was read");
    rt.update(|s, _| {
        let mut record = sandbox_scenes::thirty_lines(s.model.now);
        let command = record["sandboxEscape"]["command"].as_str().unwrap();
        record["sandboxEscape"]["command"] = json!(format!("{command}\nrm -rf /example/orchard"));
        record["round"] = json!(record["round"].as_u64().unwrap_or(1) + 1);
        let card = consent::card(&record).unwrap();
        s.data.approvals.apply(Update::Changed(Box::new(card)));
    });
    settle(&mut rt, 4);
    if find(&rt, RUN).is_some() {
        assert!(!ready(&rt, RUN), "the new command wasn't read");
        number(&mut rt, "1");
    }
    assert!(wire.borrow().is_empty());
}

/// Whatever brings a Run once to the window's gate before the end of the card
/// was in sight, a press of the person's or one of a screen reader's, the
/// gate refuses it and asks nobody to confirm it. "Don't run" passes.
#[test]
fn the_gate_refuses_an_allowing_answer_before_the_end_was_in_sight() {
    use alfonso_core::panes::ask_dialog::approval::command_operation;
    let (mut rt, _) = window(SIZES[0], sandbox_scenes::thirty_lines);
    let outcome = Rc::new(RefCell::new(Vec::new()));
    let ask = |rt: &mut Runtime<App>, outcome: &Rc<RefCell<Vec<bool>>>| {
        let outcome = outcome.clone();
        rt.update(move |s, _| {
            let which = s.windows.first_id();
            let id = match &*s.windows.first().dialog {
                Some(Dialog::Ask(opened)) => opened.id.clone(),
                _ => panic!("the card is open"),
            };
            for (choice, press) in [
                (Choice::RunOnce, Press::Direct),
                (Choice::RunOnce, Press::Assistive),
                (Choice::Decline, Press::Direct),
            ] {
                let operation = command_operation(&id, choice, None);
                let allowed = s.allows_press(which, "test", &operation, press);
                outcome.borrow_mut().push(allowed);
                if press == Press::Assistive && sight::unread(s, which) {
                    assert!(!s.windows.first().gate.wants_confirmation());
                }
            }
        });
    };
    ask(&mut rt, &outcome);
    assert_eq!(outcome.take(), [false, false, true]);
    read_card(&mut rt);
    ask(&mut rt, &outcome);
    // The screen reader's press is one the person is asked to confirm now.
    assert_eq!(outcome.take(), [true, false, true]);
}

/// A press that reaches the card's own handler, however it came there, does
/// nothing before the end was in sight.
#[test]
fn a_press_drawn_for_a_card_that_fits_does_nothing_on_a_longer_one() {
    let (mut rt, wire) = window(SIZES[0], sandbox_scenes::thirty_lines);
    let kept = send::option_as_drawn(0);
    rt.update(move |s, tx| kept(s, tx));
    settle(&mut rt, 3);
    assert!(wire.borrow().is_empty());
}
