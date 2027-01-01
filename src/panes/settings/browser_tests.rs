//! The Fonso browser setting's line in a window, over Browser and Computer
//! Use's pinned settings schema and its pinned `browser.detect` answers,
//! played through the app's own decoder. The module is stood in for: each
//! read the page makes is kept, counted and answered by the test, so these
//! tests say exactly when the page reads and what it shows of each answer.

use alfonso_core::gate::Gate;
use alfonso_core::panes::settings::browser as rules;

use super::nested::{click_on, eventually, label_of as text_of, shows};
use super::*;
use crate::source::settings_browser::{self as reads, Call};

macro_rules! reply {
    ($name:literal) => {
        include_bytes!(concat!(
            "../../../fixtures/cerebellum-browser-detect-v1/",
            $name,
            ".json"
        ))
        .as_slice()
    };
}

/// Browser and Computer Use's page with the setting saved as `mode`, in a
/// window the person uses, with its reads kept for the test to answer.
fn browser_page(mode: &'static str) -> Runtime<App> {
    browser_page_at(mode, (1728., 1080.))
}

/// [`browser_page`] in a window of `size`.
fn browser_page_at(mode: &'static str, size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, _| {
        s.settings_reads.calls = Some(Vec::new());
        s.settings_reads.now = Some(Instant::now());
    });
    rt.update(move |s, _| {
        linked(s);
        s.data.settings_browser.calls = Some(Vec::new());
        scenes::browser::page(s, mode);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 4);
    // The page's own reads may have replaced the installed settings.
    rt.update(move |s, _| scenes::browser::page(s, mode));
    settle(&mut rt, 4);
    rt
}

/// Every read the line made, in order.
fn reads(rt: &Runtime<App>) -> Vec<Call> {
    rt.state.data.settings_browser.calls.clone().unwrap()
}

fn checked_when(rt: &Runtime<App>, pane: u64) -> String {
    let key = browser::checked_key(pane);
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(&key))
        .and_then(|e| e.text)
        .expect("the result says when it was checked")
}

/// Answers the latest read with `bytes`, or with no answer.
fn answer(rt: &mut Runtime<App>, bytes: Result<&'static [u8], &'static str>) {
    deliver(rt, bytes);
    settle(rt, 3);
}

fn deliver(rt: &mut Runtime<App>, bytes: Result<&'static [u8], &'static str>) {
    let call = *reads(rt).last().expect("a read");
    rt.update(move |s, _| reads::answer(&mut s.data, call, bytes));
    rt.frame(0.);
}

#[track_caller]
fn read_count(rt: &mut Runtime<App>, count: usize) {
    assert!(
        eventually(rt, |rt| reads(rt).len() == count),
        "expected {count} reads, saw {}",
        reads(rt).len()
    );
}

pub(super) fn observe_check_again() -> crate::test_support::waiting::Observation {
    let mut rt = browser_page("automatic");
    let check = browser::check_key(pane_id(&rt.state));
    read_count(&mut rt, 1);
    answer(&mut rt, Ok(reply!("not_installed")));
    rt.update(|_, tx| crate::ui::focus(tx, check.clone()));
    settle(&mut rt, 2);
    let observed = crate::test_support::waiting::observe(
        &mut rt,
        &check,
        |rt| reads(rt).len() == 2,
        |rt| {
            let call = reads(rt)[1];
            rt.update(|s, _| reads::answer(&mut s.data, call, Ok(reply!("not_installed"))));
        },
        |rt| text_of(rt, &check).as_deref() == Some(rules::CHECK_AGAIN),
    );
    assert_eq!(reads(&rt).len(), 2);
    observed
}

/// Opening the page reads once, and nothing shows until the read answers;
/// redrawing reads nothing more. Each pinned answer then says its words.
#[test]
fn the_page_reads_once_when_shown_and_says_what_each_answer_means() {
    let cases = [
        ("automatic", reply!("detected"), Some(rules::FOUND)),
        ("automatic", reply!("not_installed"), Some(rules::MISSING)),
        ("automatic", reply!("unverified"), Some(rules::UNVERIFIED)),
        ("automatic", reply!("unsupported"), Some(rules::UNSUPPORTED)),
        ("automatic", reply!("off"), Some(rules::TURNS_ON)),
        ("off", reply!("detected"), Some(rules::TURNS_OFF)),
        ("off", reply!("off"), None),
    ];
    for (mode, bytes, words) in cases {
        let mut rt = browser_page(mode);
        let pane = pane_id(&rt.state);
        read_count(&mut rt, 1);
        assert!(rect_of(&rt, &browser::line_key(pane)).is_none(), "{mode}");
        settle(&mut rt, 10);
        assert_eq!(reads(&rt).len(), 1, "{mode}");
        answer(&mut rt, Ok(bytes));
        match words {
            Some(words) => assert!(
                eventually(&mut rt, |rt| text_of(rt, &browser::line_key(pane))
                    .as_deref()
                    == Some(words)),
                "{mode}: {words}"
            ),
            None => {
                settle(&mut rt, 4);
                assert!(rect_of(&rt, &browser::line_key(pane)).is_none(), "{mode}");
            }
        }
        // Only the answers Check again can change offer it.
        let offers = words.is_some_and(|w| w == rules::MISSING || w == rules::UNVERIFIED);
        assert_eq!(
            rect_of(&rt, &browser::check_key(pane)).is_some(),
            offers,
            "{mode}: {words:?}"
        );
        assert_eq!(reads(&rt).len(), 1, "{mode}");
    }
}

/// A quick check only dims the button. A longer one changes its words after
/// half a second and keeps them long enough to read when the answer is the
/// same. Neither kind takes another press while the button is dimmed.
#[test]
fn check_again_sends_one_read_per_press() {
    let mut rt = browser_page("automatic");
    let pane = pane_id(&rt.state);
    read_count(&mut rt, 1);
    answer(&mut rt, Ok(reply!("not_installed")));
    let check = browser::check_key(pane);
    let press = |rt: &mut Runtime<App>| {
        let rect = rect_of(rt, &check).unwrap();
        click(rt, rect);
    };
    press(&mut rt);
    read_count(&mut rt, 2);
    assert_eq!(text_of(&rt, &check).as_deref(), Some(rules::CHECK_AGAIN));
    deliver(&mut rt, Ok(reply!("not_installed")));
    rt.frame(0.39);
    crate::screen_tests::physical_return(&mut rt);
    assert_eq!(reads(&rt).len(), 2);
    rt.frame(0.02);
    press(&mut rt);
    read_count(&mut rt, 3);
    rt.frame(0.49);
    assert_eq!(text_of(&rt, &check).as_deref(), Some(rules::CHECK_AGAIN));
    rt.frame(0.02);
    assert!(eventually(&mut rt, |rt| text_of(rt, &check).as_deref()
        == Some(rules::CHECKING)));
    // The line keeps saying what the last answer said while it reads.
    assert_eq!(
        text_of(&rt, &browser::line_key(pane)).as_deref(),
        Some(rules::MISSING)
    );
    crate::screen_tests::physical_return(&mut rt);
    assert_eq!(reads(&rt).len(), 3);
    deliver(&mut rt, Ok(reply!("not_installed")));
    rt.frame(0.39);
    assert_eq!(text_of(&rt, &check).as_deref(), Some(rules::CHECKING));
    rt.frame(0.02);
    assert!(eventually(&mut rt, |rt| text_of(rt, &check).as_deref()
        == Some(rules::CHECK_AGAIN)));
    press(&mut rt);
    read_count(&mut rt, 4);
    rt.frame(0.51);
    deliver(&mut rt, Ok(reply!("detected")));
    assert!(shows(&rt, rules::FOUND));
    assert!(rect_of(&rt, &check).is_none());
}

#[test]
fn a_failed_recheck_keeps_the_dated_answer_and_says_why_it_could_not_check() {
    let mut rt = browser_page("automatic");
    let pane = pane_id(&rt.state);
    let line = browser::line_key(pane);
    read_count(&mut rt, 1);
    answer(&mut rt, Ok(reply!("not_installed")));
    assert!(eventually(&mut rt, |rt| text_of(rt, &line).as_deref()
        == Some(rules::MISSING)));
    let check = browser::check_key(pane);
    let checked = browser::checked_key(pane);
    let before = checked_when(&rt, pane);
    assert!(before.starts_with("· Checked "));
    let geometry =
        |rt: &Runtime<App>| [&line, &checked, &check].map(|key| rect_of(rt, key).unwrap());
    let rects = geometry(&rt);
    click_on(&mut rt, &check);
    read_count(&mut rt, 2);
    rt.frame(0.25);
    assert_eq!(geometry(&rt), rects);
    answer(&mut rt, Err("the module isn't running"));
    assert!(eventually(&mut rt, |rt| shows(rt, browser::CHECK_FAILED)));
    assert_eq!(geometry(&rt), rects);
    assert_eq!(text_of(&rt, &line).as_deref(), Some(rules::MISSING));
    assert_eq!(checked_when(&rt, pane), before);
    click_on(&mut rt, &check);
    read_count(&mut rt, 3);
    assert!(shows(&rt, browser::CHECK_FAILED));
    answer(&mut rt, Ok(reply!("detected")));
    assert!(eventually(&mut rt, |rt| text_of(rt, &line).as_deref()
        == Some(rules::FOUND)));
    assert!(!shows(&rt, browser::CHECK_FAILED));
}

#[test]
fn coming_back_shows_the_same_check_without_a_read_and_ignores_a_departed_request() {
    let mut rt = browser_page("automatic");
    let pane = pane_id(&rt.state);
    read_count(&mut rt, 1);
    answer(&mut rt, Ok(reply!("not_installed")));
    assert!(eventually(&mut rt, |rt| shows(rt, rules::MISSING)));
    let old_stamp = checked_when(&rt, pane);
    click_on(&mut rt, &browser::check_key(pane));
    read_count(&mut rt, 2);
    let left = reads(&rt)[1];
    rt.update(|s, tx| go(s, pane_id(s), Page::Appearance, tx));
    settle(&mut rt, 4);
    rt.update(|s, tx| go(s, pane_id(s), Page::Module(rules::MODULE.into()), tx));
    rt.frame(0.);
    assert!(shows(&rt, rules::MISSING));
    assert_eq!(checked_when(&rt, pane), old_stamp);
    assert_eq!(reads(&rt).len(), 2);
    rt.update(move |s, _| reads::answer(&mut s.data, left, Ok(reply!("detected"))));
    settle(&mut rt, 4);
    assert!(shows(&rt, rules::MISSING));
    assert_eq!(checked_when(&rt, pane), old_stamp);
    assert_eq!(reads(&rt).len(), 2);
}

/// A window a script drives never reads.
#[test]
fn a_window_that_only_looks_reads_nothing() {
    let mut rt = window();
    rt.update(|s, _| {
        linked(s);
        s.data.settings_browser.calls = Some(Vec::new());
        s.windows.first_mut().gate.look_only();
        scenes::browser::page(s, "automatic");
    });
    settle(&mut rt, 12);
    assert!(reads(&rt).is_empty());
}

/// The window sizes the pictures are drawn at.
const SIZES: [(f32, f32); 2] = [(1280., 800.), (980., 640.)];

/// Check again stands on its own line under the warning's words, starting
/// at their left edge, inside the text column; the picker stays where it
/// stood before the line showed.
#[test]
fn check_again_is_a_link_under_the_sentence_and_the_picker_stays() {
    for size in SIZES {
        link_under_sentence_at(size);
    }
}

fn link_under_sentence_at(size: (f32, f32)) {
    let mut rt = browser_page_at("automatic", size);
    let pane = pane_id(&rt.state);
    let picker = fields::control_key(pane, rules::MODE);
    let line = browser::line_key(pane);
    let check = browser::check_key(pane);
    read_count(&mut rt, 1);
    assert!(eventually(&mut rt, |rt| rect_of(rt, &picker).is_some()));
    let before = rect_of(&rt, &picker).unwrap();
    answer(&mut rt, Ok(reply!("not_installed")));
    assert!(
        eventually(&mut rt, |rt| [&line, &check]
            .iter()
            .all(|key| rect_of(rt, key).is_some())),
        "{size:?}"
    );
    settle(&mut rt, 4);
    let (after, line, check) = (
        rect_of(&rt, &picker).unwrap(),
        rect_of(&rt, &line).unwrap(),
        rect_of(&rt, &check).unwrap(),
    );
    let bottom = |r: [f32; 4]| r[1] + r[3];
    let right = |r: [f32; 4]| r[0] + r[2];
    eprintln!("{size:?}: sentence {line:?}, Check again {check:?}, picker {before:?} -> {after:?}");
    assert!(
        (check[0] - line[0]).abs() <= 0.5,
        "{size:?}: {check:?} {line:?}"
    );
    // The link is as wide as its words, not the whole line.
    assert!(check[2] < line[2], "{size:?}: {check:?} {line:?}");
    assert!(
        check[1] >= bottom(line) - 0.5,
        "{size:?}: {check:?} {line:?}"
    );
    assert!(right(check) < after[0], "{size:?}: {check:?} {after:?}");
    for (was, is) in before.iter().zip(after) {
        assert!(
            (was - is).abs() <= 0.5,
            "{size:?}: picker {before:?} -> {after:?}"
        );
    }
}

/// The link is a real control: Tab reaches it from the picker above it,
/// it is spoken as Check again, and Return and Space each send one read.
#[test]
fn the_keyboard_reaches_and_presses_check_again() {
    let mut rt = browser_page("automatic");
    let pane = pane_id(&rt.state);
    let check = browser::check_key(pane);
    read_count(&mut rt, 1);
    answer(&mut rt, Ok(reply!("unverified")));
    assert!(eventually(&mut rt, |rt| rect_of(rt, &check).is_some()));
    assert_eq!(text_of(&rt, &check).as_deref(), Some(rules::CHECK_AGAIN));
    for (pressed, reads_after) in [(Key::Enter, 2), (Key::Text(" ".into()), 3)] {
        let picker = fields::control_key(pane, rules::MODE);
        rt.update(move |_, tx| crate::ui::focus(tx, picker));
        settle(&mut rt, 2);
        push(&mut rt, Key::Tab);
        assert!(focused(&rt, &check), "{pressed:?}");
        push(&mut rt, pressed.clone());
        read_count(&mut rt, reads_after);
        rt.frame(0.51);
        assert!(
            eventually(&mut rt, |rt| text_of(rt, &check).as_deref()
                == Some(rules::CHECKING)),
            "{pressed:?}"
        );
        // While the read is out the link takes no press; the pointer test
        // above shows a second press sends nothing.
        answer(&mut rt, Ok(reply!("unverified")));
        rt.frame(0.41);
        assert!(
            eventually(&mut rt, |rt| text_of(rt, &check).as_deref()
                == Some(rules::CHECK_AGAIN)),
            "{pressed:?}"
        );
    }
}
