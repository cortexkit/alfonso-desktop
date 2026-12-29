use rune::Runtime;

use super::*;
use crate::screen_tests::{rect_of, window_of};

/// A computer name longer than any subtitle has room for.
const LONG_NAME: &str = "Workshop computer in the back of the garage beside the weather \
     station and the shelves of old film cameras that nobody has used in years";

const CARD_LINE: &str = "Approval \u{b7} 2m ago";
const FORM_LINE: &str = "Into phrasebook \u{b7} reports to Mae";

/// What one drawn text says and where: its words, its rectangle, and
/// whether it was cut short or wraps.
struct Drawn {
    text: String,
    rect: [f32; 4],
    cut: bool,
    wraps: bool,
}

fn drawn(rt: &Runtime<App>, matches: impl Fn(&str) -> bool) -> Option<Drawn> {
    let mut found: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|element| !element.exiting && element.text.as_deref().is_some_and(&matches))
        .map(|element| Drawn {
            text: element.text.unwrap_or_default(),
            rect: element.rect,
            cut: element.text_cut,
            wraps: element.wrap,
        })
        .collect();
    assert!(found.len() <= 1, "one text matches, not {}", found.len());
    found.pop()
}

/// The line under the dialog's title that ends with `rest`.
fn subtitle(rt: &Runtime<App>, rest: &str) -> Option<Drawn> {
    drawn(rt, |text| text.ends_with(rest))
}

/// Draws frames until `done`, failing after two seconds of them.
fn until(rt: &mut Runtime<App>, what: &str, done: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..120 {
        if done(rt) {
            return;
        }
        rt.frame(1. / 60.);
    }
    panic!("timed out waiting for {what}");
}

fn shown(rt: &mut Runtime<App>, line: &str) -> Drawn {
    until(rt, line, |rt| subtitle(rt, line).is_some());
    subtitle(rt, line).unwrap()
}

fn enabled(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
        .is_some_and(|element| element.focusable && !element.disabled)
}

fn window_with(size: (f32, f32), scene: impl FnOnce(&mut App)) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, _| scene(s));
    rt
}

const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];

#[test]
fn paired_card_decline_and_form_name_the_filing_computer_first() {
    for size in SIZES {
        let mut rt = window_with(size, start_paired_proposal);
        let line = shown(&mut rt, CARD_LINE);
        assert_eq!(
            line.text,
            format!("Workshop \u{b7} {CARD_LINE}"),
            "{size:?}"
        );
        assert!(!line.cut, "{size:?}: the short name is whole");
        rt.update(|s, _| {
            crate::panes::ask_dialog::proposal::scene_replying(s, &sampled_reply());
        });
        until(&mut rt, "the reply field", |rt| {
            rect_of(rt, crate::panes::ask_dialog::proposal::REPLY).is_some()
        });
        assert_eq!(
            subtitle(&rt, CARD_LINE).unwrap().text,
            format!("Workshop \u{b7} {CARD_LINE}"),
            "{size:?}: declining keeps the computer's name"
        );

        let mut rt = window_with(size, start_paired_change_first);
        let line = shown(&mut rt, FORM_LINE);
        assert_eq!(
            line.text,
            format!("Workshop \u{b7} {FORM_LINE}"),
            "{size:?}"
        );
        assert!(!line.cut, "{size:?}: the short name is whole");
    }
}

#[test]
fn proposals_made_here_keep_their_line() {
    let mut rt = window_with((1280., 800.), start_proposal);
    assert_eq!(shown(&mut rt, CARD_LINE).text, CARD_LINE);
    let mut rt = window_with((1280., 800.), start_change_first);
    assert_eq!(shown(&mut rt, FORM_LINE).text, FORM_LINE);
}

#[test]
fn a_long_computer_name_gives_way_at_the_end_and_reads_whole() {
    let start: String = LONG_NAME.chars().take(12).collect();
    let room = crate::dialog::line_width(&format!("{start}\u{2026}"), 12., 16., crate::ui::REGULAR);
    let card = |s: &mut App| paired_proposal(s, Some(LONG_NAME));
    let form = |s: &mut App| paired_change_first(s, Some(LONG_NAME));
    for size in [(980., 640.), (1728., 1080.)] {
        for (mut rt, line, controls) in [
            (
                window_with(size, card),
                CARD_LINE,
                &[
                    crate::panes::ask_dialog::proposal::DECLINE,
                    crate::panes::ask_dialog::proposal::CHANGE,
                    crate::panes::ask_dialog::proposal::HIRE,
                ][..],
            ),
            (
                window_with(size, form),
                FORM_LINE,
                &[super::super::CANCEL, super::super::HIRE][..],
            ),
        ] {
            let drawn = shown(&mut rt, line);
            assert_eq!(
                drawn.text,
                format!("{LONG_NAME} \u{b7} {line}"),
                "{size:?}: a screen reader reads the whole line"
            );
            assert!(drawn.cut, "{size:?}: the long line is cut at its end");
            assert!(
                drawn.rect[2] >= room,
                "{size:?}: room for {start:?} and the ellipsis ({room}), not {}",
                drawn.rect[2]
            );
            let close = rect_of(&rt, crate::dialog::CLOSE_BUTTON).expect("Close");
            assert!(
                drawn.rect[0] + drawn.rect[2] <= close[0],
                "{size:?}: the line stops before Close"
            );
            for key in controls
                .iter()
                .copied()
                .chain([crate::dialog::CLOSE_BUTTON])
            {
                let [x, y, w, h] = rect_of(&rt, key).unwrap_or_else(|| panic!("{key}"));
                assert!(
                    x >= 0. && y >= 0. && x + w <= size.0 && y + h <= size.1,
                    "{size:?}: {key} is in the window"
                );
                assert!(enabled(&rt, key), "{size:?}: {key} can be pressed");
            }
        }
    }
}

#[test]
fn warnings_naming_a_long_computer_wrap_whole() {
    use crate::source::agent_dialogs::hire::Answer as Answered;
    for size in [(980., 640.), (1728., 1080.)] {
        let mut rt = window_with(size, |s| {
            paired_proposal(s, Some(LONG_NAME));
            // The paired computer lists no project by the proposal's id.
            let none =
                alfonso_core::wire::projects::paired_listing(br#"{"result":{"projects":[]}}"#)
                    .unwrap();
            crate::panes::ask_dialog::proposal::scene_paired_reads(
                s,
                vec![Answered::Enumerated(Ok(none))],
            );
        });
        let warning = format!("This project isn't available on {LONG_NAME}.");
        until(&mut rt, "the warning", |rt| {
            drawn(rt, |text| text == warning).is_some()
        });
        let drawn_warning = drawn(&rt, |text| text == warning).unwrap();
        assert!(
            drawn_warning.wraps && !drawn_warning.cut,
            "{size:?}: the warning wraps whole"
        );

        let mut rt = window_with(size, |s| paired_change_first(s, Some(LONG_NAME)));
        shown(&mut rt, FORM_LINE);
        rt.update(|s, _| {
            s.data.computer_bindings.resolve([]);
        });
        until(&mut rt, "the stale form", |rt| {
            rect_of(rt, "hire-stale").is_some()
        });
        let stale = drawn(&rt, |text| text == super::super::REOPEN).expect("the warning");
        assert!(
            stale.wraps && !stale.cut,
            "{size:?}: the warning wraps whole"
        );
        assert_eq!(
            subtitle(&rt, FORM_LINE).unwrap().text,
            format!("{LONG_NAME} \u{b7} {FORM_LINE}"),
            "{size:?}: the disconnected form keeps the name"
        );
    }
}

#[test]
fn only_the_changed_forms_hire_waits_for_the_computers_name() {
    let mut rt = window_with((1280., 800.), |s| paired_proposal(s, None));
    assert_eq!(
        shown(&mut rt, CARD_LINE).text,
        format!("Paired computer \u{b7} {CARD_LINE}")
    );
    for key in [
        crate::panes::ask_dialog::proposal::DECLINE,
        crate::panes::ask_dialog::proposal::CHANGE,
        crate::panes::ask_dialog::proposal::HIRE,
    ] {
        assert!(enabled(&rt, key), "the card's {key} needs no name");
    }

    let mut rt = window_with((1280., 800.), |s| paired_change_first(s, None));
    assert_eq!(
        shown(&mut rt, FORM_LINE).text,
        format!("Paired computer \u{b7} {FORM_LINE}")
    );
    assert!(
        rect_of(&rt, super::super::HIRE).is_some() && !enabled(&rt, super::super::HIRE),
        "Hire waits until the computer is named"
    );
    rt.update(|s, _| name_computer(s, Some(PAIRED_NAME)));
    let named = format!("Workshop \u{b7} {FORM_LINE}");
    until(&mut rt, "the named form", |rt| {
        subtitle(rt, FORM_LINE).is_some_and(|line| line.text == named)
    });
    until(&mut rt, "Hire", |rt| enabled(rt, super::super::HIRE));
}

#[test]
fn a_card_keeps_naming_its_computer_once_the_list_loses_the_name() {
    let mut rt = window_with((1280., 800.), start_paired_proposal);
    let named = format!("Workshop \u{b7} {CARD_LINE}");
    assert_eq!(shown(&mut rt, CARD_LINE).text, named);
    rt.update(|s, _| {
        s.data.computers.inventory = None;
        crate::panes::ask_dialog::proposal::scene_replying(s, &sampled_reply());
    });
    until(&mut rt, "the reply field", |rt| {
        rect_of(rt, crate::panes::ask_dialog::proposal::REPLY).is_some()
    });
    rt.update(|s, _| assert!(s.data.computer_label(PAIRED).is_none()));
    assert_eq!(subtitle(&rt, CARD_LINE).unwrap().text, named);
}

#[test]
fn a_card_keeps_the_filing_name_even_if_the_list_changes_before_its_first_frame() {
    let mut rt = window_with((1280., 800.), |s| {
        start_paired_proposal(s);
        s.data.computers.inventory = None;
    });
    assert_eq!(
        shown(&mut rt, CARD_LINE).text,
        format!("Workshop · {CARD_LINE}")
    );
}

#[test]
fn a_device_id_in_place_of_a_name_cannot_enable_the_changed_hire() {
    let mut rt = window_with((1280., 800.), |s| paired_change_first(s, Some(PAIRED)));
    assert_eq!(
        shown(&mut rt, FORM_LINE).text,
        format!("Paired computer · {FORM_LINE}")
    );
    assert!(rect_of(&rt, super::super::HIRE).is_some());
    assert!(!enabled(&rt, super::super::HIRE));
    rt.update(|s, _| name_computer(s, Some(PAIRED_NAME)));
    until(&mut rt, "the named form", |rt| {
        subtitle(rt, FORM_LINE).is_some_and(|line| line.text == format!("Workshop · {FORM_LINE}"))
            && enabled(rt, super::super::HIRE)
    });
}

#[test]
fn a_fingerprint_is_never_shown_as_the_computers_name() {
    let mut rt = window_with((1280., 800.), |s| paired_proposal(s, Some(PAIRED)));
    assert_eq!(
        shown(&mut rt, CARD_LINE).text,
        format!("Paired computer \u{b7} {CARD_LINE}")
    );
}
