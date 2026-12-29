//! How the dialog that approves many held tools together is read and moved
//! through, in the window of `approve_all`: its groups and the box and
//! button of each heading, the heading that stays over its tools, the
//! keyboard alone, what a screen reader hears, how much is built, and the
//! window sizes.

use alfonso_core::panes::connections::tools::approve_all::{self as words, Place};
use alfonso_core::panes::rail::Mark;
use alfonso_core::wire::connections::tools::Label;
use rune::accesskit::Action as Access;
use rune::{Key, KeyEvent, Mods};

use super::approve_all::{
    asked_for, changes_to, heading, held, is_open, key, line, listing, open, opened, six, six_with,
    space, ticked,
};
use super::writes::{approvals, enabled, focused, press, writes};
use super::*;
use crate::dialog::approve_tools::{self, APPROVE, CANCEL, LIST, sample};
use crate::dialog::{CLOSE_BUTTON, FOOT, HEAD, SURFACE};

fn shift_tab(rt: &mut Runtime<App>) {
    rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    });
    frames(rt);
}

/// What the keyboard's line in the list stands for.
fn reached(rt: &Runtime<App>) -> Option<Place> {
    let review = approve_tools::top(&rt.state, None).unwrap().review();
    let lines = review.lines();
    review.at(&lines).map(|at| review.place(lines[at]))
}

/// The states assistive technology hears of the control keyed `key`.
fn states(rt: &Runtime<App>, key: &str) -> Vec<String> {
    fn find(node: &Value, key: &str) -> Option<Vec<String>> {
        if node["key"] == key {
            let states = node["states"].as_array().into_iter().flatten();
            return Some(states.map(|s| s.as_str().unwrap().to_owned()).collect());
        }
        let mut children = node["children"].as_array().into_iter().flatten();
        children.find_map(|child| find(child, key))
    }
    let tree = rt.accessibility_json();
    find(&tree, key).unwrap_or_else(|| panic!("{key} is heard"))
}

/// What a screen reader calls the control keyed `key`.
fn spoken(rt: &Runtime<App>, key: &str) -> String {
    let mut elements = rt.elements().into_iter();
    let named = elements.find(|e| !e.exiting && e.key.as_deref() == Some(key));
    named.and_then(|e| e.label).unwrap()
}

/// How far down the window the element keyed `key` is drawn, if it is.
fn top_of(rt: &Runtime<App>, key: &str) -> Option<f32> {
    rect_of(rt, key).map(|[_, y, ..]| y)
}

fn all_key(label: Label) -> &'static str {
    approve_tools::all_key_of(label)
}

/// What the heading of Read only shows: its box, its count and the words of
/// its button. Checks that all three are drawn and spoken alike.
fn read_heading(rt: &Runtime<App>) -> (Mark, String, &'static str) {
    let review = approve_tools::top(&rt.state, None).unwrap().review();
    let mark = review.mark(Label::Read);
    let counted = words::of(review.ticked_in(Label::Read), review.count(Label::Read));
    let said = review.all_words(Label::Read);
    let state = match mark {
        Mark::On => "checked",
        Mark::Part => "mixed",
        Mark::Off => "unchecked",
    };
    let boxed = heading(rt, Label::Read);
    assert!(states(rt, &boxed).contains(&state.to_owned()), "{state}");
    assert_eq!(spoken(rt, &boxed), format!("Read only, {counted} selected"));
    let button = all_key(Label::Read);
    assert_eq!(spoken(rt, button), format!("{said} Read only tools"));
    assert!(shows(rt, &counted) && shows(rt, said));
    (mark, counted, said)
}

/// Presses the box or the button of Read only's heading.
type PressIt = fn(&mut Runtime<App>, bool);

fn by_pointer(rt: &mut Runtime<App>, on_box: bool) {
    let key = if on_box {
        heading(rt, Label::Read)
    } else {
        all_key(Label::Read).to_owned()
    };
    // Past the time in which a second click is a double click.
    rt.frame(1.);
    press(rt, &key);
}

fn by_keyboard(rt: &mut Runtime<App>, on_box: bool) {
    rt.update(|_, tx| crate::ui::focus(tx, LIST));
    frames(rt);
    key(rt, Key::Home);
    if on_box {
        key(rt, space());
    } else {
        key(rt, Key::Tab);
        key(rt, space());
        // The button stays focused, though its words changed.
        assert!(focused(rt, all_key(Label::Read)));
    }
}

#[test]
fn a_groups_button_and_its_box_agree_in_every_state_by_pointer_and_keyboard() {
    let all = (Mark::On, "2 of 2".to_owned(), words::CLEAR_ALL);
    let none = (Mark::Off, "0 of 2".to_owned(), words::SELECT_ALL);
    let part = (Mark::Part, "1 of 2".to_owned(), words::SELECT_ALL);
    let ways: [(&str, PressIt); 2] = [("pointer", by_pointer), ("keyboard", by_keyboard)];
    for (how, press_it) in ways {
        for on_box in [false, true] {
            let case = format!("{how}, on the {}", if on_box { "box" } else { "button" });
            let mut rt = opened();
            assert_eq!(read_heading(&rt), all, "{case}");
            press_it(&mut rt, on_box);
            assert_eq!(read_heading(&rt), none, "{case}: cleared");
            assert_eq!(
                ticked(&rt),
                ["write_a", "write_b"],
                "{case}: only its own group"
            );
            let one = line(&rt, "read_a");
            press(&mut rt, &one);
            assert_eq!(read_heading(&rt), part, "{case}");
            press_it(&mut rt, on_box);
            assert_eq!(read_heading(&rt), all, "{case}: the rest ticked");
            assert_eq!(writes(), 0);
        }
    }
    // Return presses the button too.
    let mut rt = opened();
    key(&mut rt, Key::Tab);
    assert!(focused(&rt, all_key(Label::Read)));
    key(&mut rt, Key::Enter);
    assert_eq!(read_heading(&rt), none);
    assert_eq!(writes(), 0);
}

#[test]
fn a_tool_that_changes_turns_clear_all_back_into_select_all() {
    let mut rt = opened();
    assert_eq!(read_heading(&rt).2, words::CLEAR_ALL);
    // A press held on the button meanwhile clears nothing.
    let button = all_key(Label::Read);
    let [x, y, w, h] = rect_of(&rt, button).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    changes_to(
        &mut rt,
        six_with("read_a", |row| {
            row["description"] = json!("Something else.")
        }),
    );
    wait(&mut rt, "the row says so", |rt| {
        shows(rt, words::CHANGED_NOW)
    });
    let part = (Mark::Part, "1 of 2".to_owned(), words::SELECT_ALL);
    assert_eq!(read_heading(&rt), part);
    rt.pointer_up(x, y);
    frames(&mut rt);
    assert_eq!(read_heading(&rt), part, "the held press did nothing");
    rt.frame(1.);
    press(&mut rt, button);
    assert_eq!(read_heading(&rt).2, words::CLEAR_ALL);
}

#[test]
fn a_groups_heading_stays_over_its_tools_until_the_next_pushes_it_away() {
    let rows: Vec<Value> = (0..120)
        .map(|at| {
            let label = if at < 60 { "read" } else { "destructive" };
            held(&format!("t{at:03}"), label)
        })
        .collect();
    let (mut rt, review) = listing((1280., 800.), rows);
    open(&mut rt, &review);
    let read = heading(&rt, Label::Read);
    let start = top_of(&rt, &read).unwrap();
    let [x, y, w, h] = rect_of(&rt, LIST).unwrap();
    rt.wheel(x + w / 2., y + h / 2., -1_500.);
    for _ in 0..30 {
        rt.frame(1. / 60.);
    }
    let scrolled = top_of(&rt, &line(&rt, "t001"));
    assert!(scrolled.is_none_or(|y| y < start), "the list scrolled");
    // The heading's key names what its group shows, which is unchanged.
    let stuck = top_of(&rt, &read).expect("the heading is still drawn");
    assert!((stuck - start).abs() < 1., "in place: {stuck} was {start}");
    // Its button works there, for tools long out of sight.
    press(&mut rt, all_key(Label::Read));
    assert_eq!(ticked(&rt).len(), 0);
    let now = top_of(&rt, &read).unwrap();
    assert!((now - start).abs() < 1., "and nothing scrolled: {now}");
    // The keyboard goes from a tool to its group's button and back.
    let middle = Place::Tool("t030".into());
    key(&mut rt, Key::Home);
    for _ in 0..31 {
        key(&mut rt, Key::Down);
    }
    for _ in 0..5 {
        key(&mut rt, Key::Down);
    }
    for _ in 0..5 {
        key(&mut rt, Key::Up);
    }
    assert_eq!(reached(&rt), Some(middle.clone()));
    let row = top_of(&rt, &line(&rt, "t030")).expect("in sight");
    let [_, over, _, high] = rect_of(&rt, &read).unwrap();
    assert!(row >= over + high, "no line is left under the heading");
    key(&mut rt, Key::Tab);
    assert!(focused(&rt, all_key(Label::Read)));
    assert_eq!(reached(&rt), Some(middle), "the line it left is kept");
    shift_tab(&mut rt);
    assert_eq!(reached(&rt), Some(Place::Group(Label::Read)));
    // Among the next group's tools, that group's heading stands there.
    key(&mut rt, Key::End);
    wait(&mut rt, "the last tool", |rt| {
        rect_of(rt, &line(rt, "t119")).is_some()
    });
    let next = heading(&rt, Label::Destructive);
    let place = top_of(&rt, &next).expect("the next heading is drawn");
    assert!((place - start).abs() < 1., "in the same place: {place}");
    assert!(top_of(&rt, &read).is_none_or(|y| y < start - 1.));
}

#[test]
fn the_keyboard_alone_opens_ticks_reads_approves_and_closes() {
    let (mut rt, review) = listing((1280., 1000.), six());
    let open = |rt: &mut Runtime<App>, by: Key| {
        assert!(rt.accessibility_action(&review, Access::Focus, None));
        rt.frame(0.);
        key(rt, by);
        wait(rt, "the list holds the keyboard", |rt| focused(rt, LIST));
    };
    open(&mut rt, Key::Enter);
    assert_eq!(writes(), 0, "the Return that opened it approved nothing");
    assert_eq!(reached(&rt), Some(Place::Group(Label::Read)));
    // Return in the list approves nothing.
    key(&mut rt, Key::Enter);
    assert_eq!(writes(), 0);
    key(&mut rt, space());
    assert_eq!(ticked(&rt), ["write_a", "write_b"], "the whole group");
    key(&mut rt, Key::Down);
    assert_eq!(reached(&rt), Some(Place::Tool("read_b".into())));
    key(&mut rt, space());
    assert_eq!(ticked(&rt), ["read_b", "write_a", "write_b"]);
    // Right opens the whole description and the server's name; Left closes
    // it.
    let whole = "What read_b does.\nAnd more of read_b.";
    assert!(!shows(&rt, whole) && shows(&rt, "What read_b does."));
    key(&mut rt, Key::Right);
    assert!(shows(&rt, whole) && shows(&rt, "read_b"));
    key(&mut rt, Key::Left);
    assert!(!shows(&rt, whole));
    key(&mut rt, Key::End);
    assert_eq!(reached(&rt), Some(Place::Tool("odd".into())));
    key(&mut rt, space());
    key(&mut rt, Key::Home);
    assert_eq!(reached(&rt), Some(Place::Group(Label::Read)));
    // Escape asks about the ticks, then closes it, sends nothing, and gives
    // the keyboard back.
    key(&mut rt, Key::Escape);
    crate::dialog::discard::let_go(&mut rt);
    assert!(!is_open(&rt));
    assert!(focused(&rt, &review));
    assert_eq!(writes(), 0);
    // Tab reaches each group's box, then its button, then Cancel and
    // Approve; Shift+Tab goes back the same way.
    open(&mut rt, space());
    for (at, label) in words::GROUPS.into_iter().enumerate() {
        assert!(focused(&rt, LIST), "{label:?}: its box");
        assert_eq!(reached(&rt), Some(Place::Group(label)));
        if at > 0 {
            shift_tab(&mut rt);
            let before = all_key(words::GROUPS[at - 1]);
            assert!(focused(&rt, before), "{label:?}: the group before");
            key(&mut rt, Key::Tab);
        }
        key(&mut rt, Key::Tab);
        assert!(focused(&rt, all_key(label)), "{label:?}: its button");
        shift_tab(&mut rt);
        assert!(focused(&rt, LIST), "{label:?}: back to its box");
        assert_eq!(reached(&rt), Some(Place::Group(label)));
        key(&mut rt, Key::Tab);
        key(&mut rt, Key::Tab);
    }
    assert!(focused(&rt, CANCEL));
    // An arrow goes back to the list from anywhere in the dialog.
    key(&mut rt, Key::Up);
    assert!(focused(&rt, LIST));
    key(&mut rt, Key::Tab);
    key(&mut rt, Key::Tab);
    key(&mut rt, Key::Tab);
    assert!(focused(&rt, APPROVE));
    assert_eq!(writes(), 0, "moving pressed nothing");
    key(&mut rt, Key::Enter);
    assert_eq!(
        approvals(),
        [asked_for(&["read_b", "write_a", "read_a", "write_b"])]
    );
    wait(&mut rt, "the dialog closes", |rt| !is_open(rt));
}

#[test]
fn every_control_says_its_name_and_its_state() {
    let mut rt = opened();
    let write = line(&rt, "write_a");
    press(&mut rt, &write);
    let says = |rt: &Runtime<App>, key: &str, state: &str| {
        let states = states(rt, key);
        assert!(states.contains(&state.to_owned()), "{key}: {states:?}");
    };
    let read = "Tool read_b. Read only, New. What read_b does.";
    let written = "Tool write_a. Changes data, New. What write_a does.";
    for (key, name, state) in [
        (
            heading(&rt, Label::Read),
            "Read only, 2 of 2 selected",
            "checked",
        ),
        (
            heading(&rt, Label::Write),
            "Changes data, 1 of 2 selected",
            "mixed",
        ),
        (
            heading(&rt, Label::Destructive),
            "Destructive, 0 of 1 selected",
            "unchecked",
        ),
        (line(&rt, "read_b"), read, "checked"),
        (line(&rt, "write_a"), written, "unchecked"),
    ] {
        assert_eq!(spoken(&rt, &key), name);
        says(&rt, &key, state);
    }
    let read_b = Place::Tool("read_b".into());
    let arrow = approve_tools::arrow_key_of(&rt.state, None, &read_b).unwrap();
    assert_eq!(spoken(&rt, &arrow), "Details of Tool read_b");
    says(&rt, &arrow, "collapsed");
    press(&mut rt, &arrow);
    says(&rt, &arrow, "expanded");
    assert_eq!(spoken(&rt, LIST), words::LIST);
    assert_eq!(
        ticked(&rt),
        ["read_b", "read_a", "write_b"],
        "the arrow ticks nothing"
    );
}

#[test]
fn hundreds_of_tools_build_only_the_lines_near_sight() {
    let rows: Vec<Value> = (0..300)
        .map(|at| {
            let label = ["read", "write", "destructive", "unclassified"][at % 4];
            held(&format!("t{at:03}"), label)
        })
        .collect();
    let (mut rt, review) = listing((1280., 800.), rows);
    open(&mut rt, &review);
    let drawn = |rt: &Runtime<App>, name: &str| rect_of(rt, &line(rt, name)).is_some();
    let built = |rt: &Runtime<App>| {
        let line = |e: &&rune::ElementInfo| {
            let key = e.key.as_deref().unwrap_or_default();
            !e.exiting && key.starts_with("approve-tools-line-")
        };
        rt.elements().iter().filter(line).count()
    };
    let mounted = |rt: &Runtime<App>| {
        let elements = rt.elements();
        let of = |e: &&rune::ElementInfo| !e.exiting && e.key.as_deref() == Some(SURFACE);
        let inside = format!("{}/", elements.iter().find(of).unwrap().path);
        let within = |e: &&rune::ElementInfo| !e.exiting && e.path.starts_with(&inside);
        elements.iter().filter(within).count()
    };
    assert!(drawn(&rt, "t000"));
    let (first, all) = (built(&rt), mounted(&rt));
    assert!((5..60).contains(&first), "{first} of 304 lines built");
    assert!(all < 900, "{all} elements in the dialog");
    // The far end is reached from the keyboard, and the start let go.
    key(&mut rt, Key::End);
    wait(
        &mut rt,
        "the last tool is built and the first let go",
        |rt| drawn(rt, "t299") && !drawn(rt, "t000"),
    );
    let (last, all) = (built(&rt), mounted(&rt));
    assert!(last < 60, "{last} of 304 lines built");
    assert!(all < 900, "{all} elements in the dialog");
}

#[test]
fn the_head_and_the_foot_stay_in_sight_at_every_window_size() {
    for size in [(980., 640.), (1280., 800.), (1728., 1080.), (640., 480.)] {
        let mut rows = sample::tools();
        rows.extend(sample::blocked());
        let (mut rt, review) = listing(size, rows);
        open(&mut rt, &review);
        let [x, y, w, h] = rect_of(&rt, SURFACE).unwrap();
        assert!(x >= 16. && x + w <= size.0 - 15.9, "{size:?}: {x} {w}");
        assert!(y >= 16. && y + h <= size.1 - 15.9, "{size:?}: {y} {h}");
        let inside = |key: &str| {
            let [kx, ky, kw, kh] = rect_of(&rt, key).unwrap_or_else(|| panic!("{key}"));
            assert!(kh > 0. && kw > 0., "{size:?}: {key}");
            assert!(
                kx >= x - 0.1 && ky >= y - 0.1 && kx + kw <= x + w + 0.1 && ky + kh <= y + h + 0.1,
                "{size:?}: {key} at {kx} {ky} {kw} {kh} leaves the dialog"
            );
            [kx, ky, kw, kh]
        };
        let head = inside(HEAD);
        let list = inside(LIST);
        let sentence = inside("approve-tools-sentence");
        inside("approve-tools-cannot");
        inside(all_key(Label::Read));
        let foot = inside(FOOT);
        let count = inside("approve-tools-count");
        let cancel = inside(CANCEL);
        let approve = inside(APPROVE);
        inside(CLOSE_BUTTON);
        assert!(
            list[3] >= 96.,
            "{size:?}: the list keeps {} points",
            list[3]
        );
        assert!(head[1] + head[3] <= list[1] + 0.1);
        assert!(list[1] + list[3] <= sentence[1]);
        assert!(sentence[1] + sentence[3] <= foot[1]);
        assert!(
            count[0] + count[2] <= cancel[0],
            "{size:?}: the count gives way"
        );
        assert!(cancel[0] + cancel[2] <= approve[0]);
        assert!(enabled(&rt, APPROVE));
        // The list scrolls inside the dialog, which stays as it is.
        key(&mut rt, Key::End);
        wait(&mut rt, "the last tool shows", |rt| {
            rect_of(rt, &line(rt, "ask_assistant")).is_some()
        });
        assert_eq!(rect_of(&rt, SURFACE).unwrap(), [x, y, w, h]);
    }
}
