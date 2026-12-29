use alfonso_core::gate::Gate;
use alfonso_core::model::{Attached, FileVersion};
use rune::{ElementInfo, Runtime};

use super::*;
use crate::chat::items::{Opens, ThreadPlace};
use crate::screen_tests::{click, rect_of, settle, window_of};

const STRIP: &str = "ask-pinned-strip";
const BACK: &str = "ask-back-to-question";
const MORE: &str = "ask-more-attachments";
const VIEW: &str = "ask-sections";
const WIDTH: f32 = 740.;

fn window(width: f32, make: impl FnOnce(&mut App) + 'static) -> Runtime<App> {
    let mut rt = window_of((width, 1000.));
    rt.update(move |s, _| make(s));
    settle(&mut rt, 4);
    rt
}

fn element(rt: &Runtime<App>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no {key} in the dialog"))
}

fn opened(rt: &Runtime<App>) -> &Opened {
    match &*rt.state.windows.first().dialog {
        Some(Dialog::Ask(opened)) => opened,
        _ => panic!("the ask did not open"),
    }
}

fn entry(rt: &Runtime<App>, at: usize) -> ElementInfo {
    element(rt, &parts::entry_key(at))
}

fn nearest(a: f32, b: f32) -> bool {
    (a - b).abs() < 1.
}

fn bottom([_, y, _, h]: [f32; 4]) -> f32 {
    y + h
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

fn wheel(rt: &mut Runtime<App>, down: f32) {
    let [left, top, width, height] = element(rt, VIEW).rect;
    rt.wheel(left + width / 2., top + height / 2., -down);
    settle(rt, 3);
}

fn press_control(rt: &mut Runtime<App>, key: &str) {
    let hit = element(rt, key).rect;
    click(rt, hit);
    settle(rt, 3);
}

fn open_named(s: &mut App, ask: &Ask, at: usize) {
    open_at_from_chat(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        &ask.agent,
        &Opens {
            ask: ask.id.clone(),
            outcome: "dismissed".into(),
            answer: None,
            closed_at: 0,
        },
        &ask.q,
        ThreadPlace {
            text: Some(ask.thread[at].text.clone()),
            position: None,
            at_ms: ask.thread[at].at_ms,
        },
    );
}

#[test]
fn opens_at_the_first_new_entry_with_its_top_under_the_strip() {
    let rt = window(1400., |s| scenes::conversation(s, false, false));
    let new = entry(&rt, scenes::FIRST_NEW);
    let view = element(&rt, VIEW);
    let strip = element(&rt, STRIP);
    assert!(nearest(strip.rect[1], view.rect[1]));
    assert_eq!(strip.rect[3], strip::HEIGHT);
    assert!(
        rect_of(&rt, BACK).is_none(),
        "the question is already visible"
    );
    assert!(element(&rt, "ask-question").visible[3] > 0.);
    assert!(
        nearest(new.rect[1], bottom(strip.rect)),
        "strip covers the new entry"
    );
    let preceding = entry(&rt, scenes::FIRST_NEW - 1);
    assert!(
        bottom(preceding.rect) < bottom(strip.rect),
        "the preceding entry shows below the strip"
    );
    let _new_mark = element(&rt, &format!("ask-new-{}", scenes::FIRST_NEW));
}

#[test]
fn opens_at_the_end_when_nothing_is_new_and_when_the_new_tail_is_short() {
    for all_seen in [true, false] {
        let rt = window(1400., move |s| {
            let ask = scenes::long_ask(s, 3);
            let seen = ask.thread[ask.thread.len() - if all_seen { 1 } else { 2 }].at_ms;
            scenes::show_long(s, ask, WIDTH, Some(seen));
        });
        let last = opened(&rt).held.borrow().thread.len() - 1;
        assert!(
            nearest(
                bottom(entry(&rt, last).rect),
                bottom(element(&rt, VIEW).rect)
            ),
            "opening left space after the last entry (all seen: {all_seen})"
        );
    }
}

#[test]
fn opens_at_the_top_with_no_thread_and_never_pins_a_strip() {
    let mut rt = window(1400., |s| {
        let mut ask = scenes::long_ask(s, 3);
        ask.thread.clear();
        ask.context = ask.context.map(|words| words.repeat(12));
        scenes::show_long(s, ask, WIDTH, None);
    });
    assert!(nearest(
        element(&rt, "ask-question").rect[1],
        element(&rt, "ask-answers").rect[1]
    ));
    let question = element(&rt, "ask-prompt").rect;
    let attachment = element(&rt, "attachment-0").rect;
    wheel(&mut rt, 10_000.);
    assert!(element(&rt, "attachment-0").rect[1] < attachment[1]);
    assert_eq!(element(&rt, "ask-prompt").rect, question);
    assert!(
        rect_of(&rt, STRIP).is_none(),
        "an ask with no thread gained a strip"
    );
}

#[test]
fn an_approval_opens_at_its_long_explanation_even_when_a_card_names_an_entry() {
    let mut rt = window(1400., |s| {
        let mut ask = scenes::with_approval_explanation(s);
        ask.thread = scenes::clarification(s.model.now);
        let id = ask.id.clone();
        s.model
            .asks
            .iter_mut()
            .find(|ask| ask.id == id)
            .unwrap()
            .thread = ask.thread.clone();
        s.panes.ask_dialog.layout = AskLayout::default().with_width(WIDTH);
        open_named(s, &ask, scenes::FIRST_NEW);
        // The whole explanation shows, as after Show all, so the card is
        // taller than its window and scrolls.
        if let Some(Dialog::Ask(opened)) = &mut *s.windows.scene_mut().dialog {
            opened.approval_folds.explanation = true;
        }
    });
    let viewport = approval_view::CARD;
    let [left, top, width, height] = element(&rt, viewport).rect;
    let question = element(&rt, "approval-question").rect[1];
    assert!(
        (0. ..=5.).contains(&(question - top)),
        "the named chat entry scrolled the approval question out of sight"
    );
    rt.wheel(left + width / 2., top + height / 2., -10_000.);
    settle(&mut rt, 3);
    assert!(bottom(element(&rt, "approval-prompt").rect) < top);
    assert!(rect_of(&rt, STRIP).is_none(), "an approval gained a strip");
}

#[test]
fn a_closed_ask_opens_at_the_top_and_pins_only_reading_controls_below() {
    let mut rt = window(1400., |s| scenes::closed_thread(s, false));
    assert!(nearest(
        element(&rt, "ask-question").rect[1],
        element(&rt, VIEW).rect[1]
    ));
    assert!(rect_of(&rt, STRIP).is_none());
    wheel(&mut rt, 1600.);
    assert!(rect_of(&rt, BACK).is_some());
    assert!(rect_of(&rt, "ask-pinned-file-0").is_some());
    for key in [QUESTION, OWN_WORDS, "dismiss", "send-answers"] {
        assert!(rect_of(&rt, key).is_none(), "a closed ask offered {key}");
    }
}

#[test]
fn a_cards_named_entry_wins_over_the_first_new_reply() {
    const NAMED: usize = scenes::FIRST_NEW + 2;
    let rt = window(1400., |s| {
        let ask = scenes::long_ask(s, 3);
        s.model.asks.push(ask.clone());
        s.panes.ask_dialog.layout = AskLayout::default().with_width(WIDTH);
        open_named(s, &ask, NAMED);
        if let Some(Dialog::Ask(opened)) = &mut *s.windows.first_mut().dialog {
            opened.seen = Some(ask.thread[scenes::FIRST_NEW - 1].at_ms);
        }
    });
    assert!(nearest(
        entry(&rt, NAMED).rect[1],
        bottom(element(&rt, STRIP).rect)
    ));
    assert!(bottom(entry(&rt, scenes::FIRST_NEW).rect) < element(&rt, VIEW).rect[1]);
}

#[test]
fn a_cards_named_entry_far_down_a_long_thread_opens_below_the_strip() {
    const NAMED: usize = 123;
    let mut rt = window(1400., |s| {
        let ask = scenes::busy_thread(s);
        s.model.asks.push(ask.clone());
        s.panes.ask_dialog.layout = AskLayout::default().with_width(WIDTH);
        open_named(s, &ask, NAMED);
        if let Some(Dialog::Ask(opened)) = &mut *s.windows.first_mut().dialog {
            opened.seen = Some(ask.thread[3].at_ms);
        }
    });
    let named = parts::entry_key(NAMED);
    let landed = |rt: &Runtime<App>| {
        rect_of(rt, &named)
            .zip(rect_of(rt, STRIP))
            .is_some_and(|(entry, strip)| nearest(entry[1], bottom(strip)))
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while !landed(&rt) && std::time::Instant::now() < deadline {
        rt.frame(0.);
    }
    assert!(landed(&rt), "the named entry did not land under the strip");
    assert!(entry(&rt, NAMED).visible[3] > 1.);
    assert!(rect_of(&rt, &parts::entry_key(4)).is_none());
}

#[test]
fn the_strip_is_absent_at_the_top_and_pinned_outside_the_scrolled_content() {
    let mut rt = window(1400., |s| scenes::conversation(s, false, true));
    assert!(rect_of(&rt, STRIP).is_none());
    wheel(&mut rt, 1600.);
    let strip = element(&rt, STRIP);
    let view = element(&rt, VIEW);
    assert!(
        !strip.path.starts_with(&format!("{}/", view.path)),
        "the strip was put inside the scrolled content"
    );
    assert_eq!(
        (strip.role, strip.label.as_deref()),
        ("group", Some(rules::OUT_OF_SIGHT))
    );
    assert_eq!(
        strip.rect,
        [view.rect[0], view.rect[1], view.rect[2], strip::HEIGHT]
    );
    let target = parts::entry_key(scenes::FIRST_NEW);
    rt.update(move |_, tx| tx.scroll_key_to(target, strip::HEIGHT));
    settle(&mut rt, 3);
    let prior = entry(&rt, scenes::FIRST_NEW).rect;
    wheel(&mut rt, 120.);
    assert_ne!(entry(&rt, scenes::FIRST_NEW).rect, prior);
    assert_eq!(element(&rt, STRIP).rect, strip.rect);
    assert_eq!(element(&rt, "ask-pinned-file-2").role, "button");
    press(&mut rt, Key::Home);
    assert!(
        rect_of(&rt, STRIP).is_none(),
        "Home did not return to the top"
    );
}

#[test]
fn a_closed_ask_pins_only_the_question_until_the_last_attachment_row_is_out_of_sight() {
    let mut rt = window(1400., |s| scenes::closed_thread(s, false));
    let top = element(&rt, VIEW).rect[1];
    let after_question = bottom(element(&rt, "ask-prompt").rect) - top + 4.;
    wheel(&mut rt, after_question);
    assert!(rect_of(&rt, BACK).is_some());
    assert!(rect_of(&rt, "ask-pinned-file-0").is_none());
    assert!(bottom(element(&rt, "attachment-2").rect) > top);
}

#[test]
fn a_replaced_picture_uses_only_the_current_versions_attachment_time() {
    let mut rt = window(980., |s| {
        let mut ask = scenes::long_ask(s, 3);
        ask.q = "Which version of the trail map should the guides use?".into();
        ask.context = None;
        ask.why = None;
        for (index, attachment) in ask.attachments.iter_mut().enumerate() {
            let Attached::File {
                attached_at_ms,
                earlier,
                ..
            } = &mut attachment.what
            else {
                panic!("expected a file")
            };
            *attached_at_ms = [Some(1_797_000_000_000), Some(1_797_871_200_000), None][index];
            if index > 0 {
                earlier.push(FileVersion {
                    artifact: format!("earlier-{index}"),
                    byte_count: 1024,
                    sha256: None,
                    attached_at_ms: Some(1_700_000_000_000),
                });
            }
        }
        // Use the single scrolling column. With separate columns, scrolling
        // the conversation leaves the attachments in sight beside it.
        s.panes.ask_dialog.layout = AskLayout::default().with_width(WIDTH);
        scenes::closed_record(s, ask, None, true);
    });
    let current = rt
        .state
        .zone()
        .at(1_797_871_200_000)
        .unwrap()
        .format("%-d %b %Y, %H:%M")
        .to_string();
    let revised = element(&rt, "attachment-1").label.unwrap();
    assert_eq!(
        revised,
        format!("Show Route.png · Revised · Attached {current}")
    );
    assert!(rect_of(&rt, "ask-pinned-file-1").is_none());
    assert_eq!(
        element(&rt, "attachment-2").label.as_deref(),
        Some("Show ObservatoryAccessibilityAndWayfindingReview.md · Revised")
    );
    assert!(rt.elements().iter().any(|e| {
        !e.exiting
            && e.visible[3] > 0.
            && e.text
                .as_ref()
                .is_some_and(|text| text.starts_with("Image · ") && text.ends_with(&current))
    }));
    wheel(&mut rt, 1600.);
    assert!(bottom(element(&rt, "attachment-2").rect) <= element(&rt, VIEW).rect[1]);
    assert_eq!(element(&rt, "ask-pinned-file-1").label, Some(revised));
}

#[test]
fn a_chip_and_its_row_open_the_same_file_without_a_gate_operation() {
    let mut rt = window(1400., |s| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        let mut ask = scenes::long_ask(s, 3);
        let previous = "observatory-previous-file-0";
        let mut old = ask.clone();
        if let Attached::File { artifact, .. } = &mut old.attachments[0].what {
            *artifact = previous.into();
        }
        if let Attached::File { earlier, .. } = &mut ask.attachments[0].what {
            earlier.push(FileVersion {
                artifact: previous.into(),
                byte_count: 512,
                sha256: None,
                attached_at_ms: None,
            });
        }
        let old = alfonso_core::panes::document::attachment_at(&old, 0).unwrap();
        let _ = super::super::document::Opened::new(s, old);
        scenes::show_long(s, ask, WIDTH, None);
    });
    let _ = crate::gate::take_authorized();
    let row_label = element(&rt, "attachment-0").label;
    let chip = element(&rt, "ask-pinned-file-0");
    assert_eq!(chip.label, row_label);
    assert!(
        chip.label
            .as_deref()
            .unwrap()
            .ends_with("Revised since you opened it")
    );
    let position = entry(&rt, 1).rect;
    press_control(&mut rt, "ask-pinned-file-0");
    assert!(
        rect_of(&rt, STRIP).is_none(),
        "the strip stayed with the file reader"
    );
    let chip_target = opened(&rt).document.as_ref().unwrap().original.clone();
    let chip_operation = crate::gate::take_authorized();
    rt.update(|s, tx| set_reading(s, None, Some(tx)));
    settle(&mut rt, 3);
    assert_eq!(
        entry(&rt, 1).rect,
        position,
        "closing the reader lost the thread position"
    );
    press(&mut rt, Key::Home);
    let row = element(&rt, "attachment-0");
    let [_, y, _, h] = element(&rt, VIEW).rect;
    if row.rect[1] + row.rect[3] / 2. > y + h {
        wheel(&mut rt, row.rect[1] - y - 40.);
    }
    press_control(&mut rt, "attachment-0");
    let row_target = &opened(&rt).document.as_ref().unwrap().original;
    assert_eq!(&chip_target, row_target);
    assert_eq!(opened(&rt).reading_at, Some(0));
    assert_eq!(chip_operation, crate::gate::take_authorized());
    assert!(
        chip_operation.is_empty(),
        "showing a local reader asked the write gate"
    );
}

fn with_chips(width: f32, dialog_width: f32) -> Runtime<App> {
    window(width, move |s| scenes::chip_strip(s, dialog_width, false))
}

fn narrow_chips() -> Runtime<App> {
    with_chips(rules::NARROWEST + 64., rules::NARROWEST)
}

fn pinned_files(rt: &Runtime<App>) -> usize {
    rt.elements()
        .iter()
        .filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("ask-pinned-file-"))
        })
        .count()
}

fn more_than_six_lines(s: &mut App) {
    scenes::chip_strip(s, rules::NARROWEST, false);
    let ask = s.model.asks.last_mut().unwrap();
    for at in 13..30 {
        let mut file = ask.attachments[12].clone();
        file.index = at;
        file.title = format!("{at}-{}", file.title);
        ask.attachments.push(file);
    }
}

#[test]
fn the_picture_and_markdown_chips_draw_their_file_kinds_glyphs_and_colours() {
    let rt = with_chips(1400., 1400.);
    for (at, glyph, hue) in [
        (0, crate::icons::IMAGE.name, rt.state.palette.hues.red),
        (1, crate::icons::FILE_TEXT.name, rt.state.palette.hues.blue),
    ] {
        let palette = &rt.state.palette;
        let tile = element(&rt, &format!("ask-pinned-tile-{at}"));
        let wash = crate::palette::mix(hue, palette.raw.sheet, 0.86);
        assert_eq!(tile.fill, wash.color());
        assert_eq!(&tile.rect[2..], &[16., 16.]);
        assert_eq!(tile.radius, 4.);
        let prefix = format!("{}/", tile.path);
        let icon = rt
            .elements()
            .into_iter()
            .find(|el| el.key.as_deref() == Some(glyph) && el.path.starts_with(&prefix))
            .expect("the small tile did not draw its file kind's glyph");
        assert_eq!(&icon.rect[2..], &[11., 11.]);
        assert_eq!(
            icon.text_color,
            Some(crate::palette::readable(hue, wash, 3.).color())
        );
    }
}

#[test]
fn thirteen_files_at_1400_fit_on_two_lines_without_an_overflow_count() {
    let rt = with_chips(1400., 1400.);
    assert_eq!(pinned_files(&rt), 13);
    assert_eq!(element(&rt, STRIP).rect[3], 2. * strip::HEIGHT);
    assert!(rect_of(&rt, "ask-pinned-line-1").is_some());
    assert!(rect_of(&rt, "ask-pinned-line-2").is_none());
    assert!(rect_of(&rt, MORE).is_none());
}

#[test]
fn the_narrow_strip_expands_in_place_to_show_every_file_instead_of_going_to_the_top() {
    let mut rt = narrow_chips();
    assert_eq!(
        element(&rt, VIEW).rect[2],
        rules::NARROWEST - 2. * BODY_PADDING
    );
    assert_eq!(element(&rt, STRIP).rect[3], 3. * strip::HEIGHT);
    assert!(rect_of(&rt, BACK).is_none());
    let more = element(&rt, MORE);
    let count = pinned_files(&rt);
    assert!(count > 0 && count < 13);
    let words = format!("+{}", 13 - count);
    let line = element(&rt, "ask-pinned-line-2");
    assert!(more.path.starts_with(&format!("{}/", line.path)));
    assert!(rt.elements().iter().any(
        |e| e.text.as_deref() == Some(&words) && e.path.starts_with(&format!("{}/", more.path))
    ));
    let position = entry(&rt, scenes::FIRST_NEW);
    press_control(&mut rt, MORE);
    assert_eq!(
        entry(&rt, scenes::FIRST_NEW).rect,
        position.rect,
        "expanding +N moved the conversation"
    );
    assert_eq!(pinned_files(&rt), 13);
    assert!(rect_of(&rt, MORE).is_none());
    assert!(element(&rt, STRIP).rect[3] > 3. * strip::HEIGHT);
}

#[test]
fn scrolling_the_conversation_folds_the_expanded_strip() {
    let mut rt = narrow_chips();
    press_control(&mut rt, MORE);
    assert_eq!(pinned_files(&rt), 13);
    wheel(&mut rt, 80.);
    assert!(rect_of(&rt, MORE).is_some());
    assert!(pinned_files(&rt) < 13);
}

#[test]
fn past_six_lines_the_expanded_chips_scroll_without_moving_the_conversation() {
    let mut rt = window(rules::NARROWEST + 64., more_than_six_lines);
    let before = entry(&rt, scenes::FIRST_NEW).rect;
    press_control(&mut rt, MORE);
    assert_eq!(pinned_files(&rt), 30);
    assert_eq!(element(&rt, STRIP).rect[3], 6. * strip::HEIGHT);
    assert_eq!(element(&rt, "ask-pinned-file-29").visible[3], 0.);
    let list = "ask-pinned-files-scroll";
    let [x, y, w, h] = element(&rt, list).rect;
    rt.wheel(x + w / 2., y + h / 2., -500.);
    settle(&mut rt, 3);
    assert_eq!(rt.scroll_at_bottom(list), Some(true));
    assert!(element(&rt, "ask-pinned-file-29").visible[3] > 0.);
    assert_eq!(entry(&rt, scenes::FIRST_NEW).rect, before);
    assert!(rect_of(&rt, MORE).is_none());
}

#[test]
fn in_a_short_window_the_chips_scroll_and_tab_without_covering_the_box_or_newest() {
    // Short enough that the expanded chips must scroll, tall enough for two
    // whole lines of them above the message box and the dialog's foot.
    let mut rt = window_of((720., 496.));
    rt.update(|s, _| more_than_six_lines(s));
    settle(&mut rt, 4);
    let composer = composer_key(MentionField::Question);
    let message_box = element(&rt, &composer).rect;
    let newest = element(&rt, "ask-newest").rect;
    let folded = element(&rt, STRIP).rect;
    assert!(
        bottom(folded) <= newest[1],
        "folded {folded:?}, Newest {newest:?}"
    );
    press_control(&mut rt, MORE);
    assert_eq!(element(&rt, &composer).rect, message_box);
    assert_eq!(element(&rt, "ask-newest").rect, newest);
    assert!(bottom(element(&rt, STRIP).rect) <= newest[1]);
    assert!(bottom(element(&rt, STRIP).rect) <= message_box[1]);
    for line in 0..2 {
        let line = element(&rt, &format!("ask-pinned-line-{line}"));
        assert!(nearest(line.visible[3], line.rect[3]));
    }
    let chips = "ask-pinned-files-scroll";
    let point = element(&rt, chips).rect;
    let (x, y) = (point[0] + point[2] / 2., point[1] + point[3] / 2.);
    let mut saw = [false; 30];
    for _ in 0..40 {
        for (at, seen) in saw.iter_mut().enumerate() {
            *seen |= element(&rt, &format!("ask-pinned-file-{at}")).visible[3] > 0.;
        }
        if saw.iter().all(|seen| *seen) {
            break;
        }
        rt.wheel(x, y, -32.);
        settle(&mut rt, 3);
    }
    assert!(saw.into_iter().all(|seen| seen));
    rt.update(|_, tx| tx.focus("ask-pinned-file-0", true));
    settle(&mut rt, 3);
    for at in 0..30 {
        if at > 0 {
            press(&mut rt, Key::Tab);
        }
        let file = element(&rt, &format!("ask-pinned-file-{at}"));
        assert!(
            file.focused && file.visible[3] > 0.,
            "Tab did not reveal chip {at}"
        );
    }
    press(&mut rt, Key::Tab);
    assert!(element(&rt, "ask-newest").focused);
    assert_eq!(element(&rt, &composer).rect, message_box);
}

#[test]
fn the_asks_newest_button_keeps_its_reserved_room_clear_of_the_strip() {
    let mut rt = window_of((720., 496.));
    rt.update(|s, _| more_than_six_lines(s));
    settle(&mut rt, 4);
    let view = if rect_of(&rt, "ask-details").is_some() {
        "ask-details"
    } else {
        VIEW
    };
    let edge = bottom(element(&rt, view).rect);
    let button = element(&rt, "ask-newest").rect;
    assert!(
        nearest(edge - bottom(button), 10.),
        "Newest stands {} above the conversation's bottom",
        edge - bottom(button)
    );
    assert!(
        nearest(edge - button[1], crate::panes::newest::RESERVED),
        "Newest needs {} of the bottom edge, but {} is reserved for it",
        edge - button[1],
        crate::panes::newest::RESERVED
    );
    let folded = element(&rt, STRIP).rect;
    assert!(
        bottom(folded) <= button[1],
        "folded {folded:?}, Newest {button:?}"
    );
    press_control(&mut rt, MORE);
    let expanded = element(&rt, STRIP).rect;
    assert!(
        bottom(expanded) <= button[1],
        "expanded {expanded:?}, Newest {button:?}"
    );
    assert_eq!(element(&rt, "ask-newest").rect, button);
}

#[test]
fn pointer_presses_on_ask_navigation_return_focus_without_a_ring() {
    // Each window is made inside the loop: an array of three whole windows
    // held at once is over a megabyte of stack in a debug build.
    type Make = fn() -> Runtime<App>;
    let cases: [(&str, Make); 3] = [
        (MORE, narrow_chips),
        (BACK, || window(1400., |s| scenes::closed_thread(s, true))),
        ("ask-newest", || with_chips(1400., 1400.)),
    ];
    for (control, make) in cases {
        let mut rt = make();
        press_control(&mut rt, control);
        let surface = element(&rt, SURFACE);
        assert!(surface.focused, "{control} did not return focus");
        assert!(!surface.focus_visible, "{control} made focus visible");
    }
}

#[test]
fn opening_a_file_in_the_expanded_strip_restores_it_folded_after_reading() {
    let mut rt = narrow_chips();
    let before = entry(&rt, scenes::FIRST_NEW).rect;
    press_control(&mut rt, MORE);
    press_control(&mut rt, "ask-pinned-file-12");
    assert_eq!(opened(&rt).reading_at, Some(12));
    rt.update(|s, tx| set_reading(s, None, Some(tx)));
    settle(&mut rt, 3);
    assert!(rect_of(&rt, MORE).is_some());
    assert_eq!(entry(&rt, scenes::FIRST_NEW).rect, before);
}

#[test]
fn escape_folds_the_expanded_strip_and_leaves_the_ask_open() {
    let mut rt = narrow_chips();
    press_control(&mut rt, MORE);
    assert!(rect_of(&rt, MORE).is_none());
    let before = entry(&rt, scenes::FIRST_NEW).rect;
    press(&mut rt, Key::Escape);
    assert!(rect_of(&rt, MORE).is_some());
    assert_eq!(entry(&rt, scenes::FIRST_NEW).rect, before);
    let _ = opened(&rt);
}

#[test]
fn the_asks_newest_button_is_tab_reachable_above_the_end_and_leaves_rows_and_the_gate_alone() {
    use crate::screen_tests::kept_rows::List;
    let mut rt = with_chips(1400., 1400.);
    let view = "ask-details";
    let newest = "ask-newest";
    assert_eq!(rt.scroll_at_bottom(view), Some(false));
    let button = element(&rt, newest);
    assert_eq!(button.label.as_deref(), Some("Jump to the newest reply"));
    assert!(button.focusable);
    assert!(nearest(
        bottom(element(&rt, view).rect) - bottom(button.rect),
        10.
    ));
    rt.update(|_, tx| tx.focus("ask-pinned-file-12", true));
    press(&mut rt, Key::Tab);
    assert!(
        element(&rt, newest).focused,
        "Tab did not reach Newest after the strip"
    );
    let entries = |rt: &Runtime<App>| -> HashSet<usize> {
        rt.elements()
            .into_iter()
            .filter(|e| !e.exiting)
            .filter_map(|e| e.key?.strip_prefix("ask-entry-")?.parse().ok())
            .collect()
    };
    // Keep an overlap between the old and new viewports so we can detect a
    // rebuild of the entries that the jump doesn't need to mount.
    let target = thread::entry_target(&opened(&rt).id, 10);
    rt.update(move |_, tx| tx.scroll_key_to(target, 0.));
    settle(&mut rt, 3);
    let before = entries(&rt);
    let last = opened(&rt).held.borrow().thread.len() - 1;
    assert!(!before.contains(&last), "the tail started mounted");
    // Rune keeps the memos of rows that left sight a short while ago and
    // brings them back without building them. A window at rest drops
    // those, so here the jump has to build the tail it shows.
    rt.rest();
    let _ = crate::gate::take_authorized();
    let built = thread::record_builds(|| {
        press_control(&mut rt, newest);
        crate::screen_tests::glide_to_end(&mut rt, view);
    });
    assert_eq!(rt.scroll_at_bottom(view), Some(true));
    assert!(
        rect_of(&rt, newest).is_none(),
        "the ask's Newest button is drawn at the end"
    );
    let after = entries(&rt);
    assert!(after.contains(&last) && built.contains(&last));
    assert!(!before.is_disjoint(&after), "the jump had no rows to keep");
    assert!(
        built.iter().all(|at| !before.contains(at)),
        "Newest rebuilt already-mounted entries: {built:?} (mounted before: {before:?})"
    );
    List::AskReplies
        .measure(&mut rt, "ask replies after Newest", None)
        .assert_rows_kept();
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn end_shows_the_last_reply_in_a_detached_ask() {
    let mut rt = with_chips(1400., 1400.);
    let view = "ask-details";
    let last = rt.state.model.asks.last().unwrap().thread.len() - 1;
    let last_visible = |rt: &Runtime<App>| {
        let key = parts::entry_key(last);
        rt.elements()
            .iter()
            .any(|el| el.key.as_deref() == Some(&key) && el.visible[3] > 1.)
    };
    rt.update(|s, tx| {
        s.windows.get_mut(tx.window_key()).gate.look_only();
        tx.focus(SURFACE, true);
    });
    settle(&mut rt, 3);
    assert_eq!(rt.scroll_at_bottom(view), Some(false));
    assert!(!last_visible(&rt), "the last reply must start out of sight");
    press(&mut rt, Key::End);
    crate::screen_tests::glide_to_end(&mut rt, view);
    assert!(last_visible(&rt), "End did not reveal the last reply");
    assert_eq!(rt.scroll_at_bottom(view), Some(true));
}

#[test]
fn the_question_button_is_reached_before_the_thread_and_returns_to_the_top() {
    let mut rt = window(1400., |s| scenes::closed_thread(s, true));
    let back = element(&rt, BACK);
    assert_eq!(
        (back.role, back.label.as_deref()),
        ("button", Some(rules::BACK_TO_QUESTION))
    );
    assert!(back.rect[2] >= 120.);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.truncate && e.text_cut && e.path.starts_with(&format!("{}/", back.path)))
    );
    rt.update(|_, tx| tx.focus(SURFACE, true));
    settle(&mut rt, 2);
    for _ in 0..4 {
        press(&mut rt, Key::Tab);
        if element(&rt, BACK).focused {
            break;
        }
        assert!(
            !rt.elements()
                .iter()
                .any(|e| e.focused && e.path.starts_with(&format!("{}/", element(&rt, VIEW).path))),
            "Tab reached the scrolled column before the strip"
        );
    }
    assert!(
        element(&rt, BACK).focused,
        "Tab never reached the question button"
    );
    press(&mut rt, Key::Enter);
    assert!(
        rect_of(&rt, STRIP).is_none(),
        "the question button did not go to the top"
    );
    assert!(nearest(
        element(&rt, "ask-question").rect[1],
        element(&rt, VIEW).rect[1]
    ));
}

#[test]
fn scrolling_by_hand_is_never_undone_by_a_late_arriving_thread() {
    let mut rt = window(1400., |s| {
        let mut ask = scenes::long_ask(s, 3);
        ask.context = ask.context.map(|words| words.repeat(14));
        ask.thread.clear();
        scenes::show_long(s, ask, WIDTH, None);
    });
    wheel(&mut rt, 340.);
    let before = element(&rt, "attachment-0").rect;
    assert!(element(&rt, "attachment-0").scrolled[1] > 100.);
    rt.update(|s, _| {
        let thread = scenes::clarification(s.model.now);
        s.model.asks.last_mut().unwrap().thread = thread;
    });
    settle(&mut rt, 4);
    assert!(rect_of(&rt, &parts::entry_key(scenes::FIRST_NEW)).is_some());
    assert_eq!(
        element(&rt, "attachment-0").rect,
        before,
        "the first thread undid a manual scroll"
    );
}

#[test]
fn a_late_thread_takes_the_opening_only_if_the_person_has_not_typed() {
    for typed in [true, false] {
        let mut rt = window(1400., |s| {
            let mut ask = scenes::long_ask(s, 3);
            ask.thread.clear();
            scenes::show_long(s, ask, WIDTH, None);
        });
        if typed {
            press(&mut rt, Key::Text("q".into()));
            press(&mut rt, Key::Text("Hello".into()));
            assert_eq!(
                rt.state.panes.ask_dialog.written(&opened(&rt).id, ASKED),
                "Hello"
            );
        }
        rt.update(|s, _| {
            let thread = scenes::clarification(s.model.now);
            s.model.asks.last_mut().unwrap().thread = thread;
        });
        settle(&mut rt, 4);
        if typed {
            assert_eq!(
                element(&rt, "attachment-0").scrolled[1],
                0.,
                "a late thread scrolled past a person typing"
            );
        } else {
            // The ask was never opened here, so the first new reply is the
            // one right after the person's last words, the entry before the
            // sample's own first new one.
            assert!(
                nearest(
                    entry(&rt, scenes::FIRST_NEW - 1).rect[1],
                    bottom(element(&rt, STRIP).rect)
                ),
                "a late thread did not take its opening position"
            );
        }
    }
}

#[test]
fn revising_the_ask_does_not_repeat_the_opening_jump() {
    let mut rt = window(1400., |s| scenes::conversation(s, false, false));
    let landed = entry(&rt, scenes::FIRST_NEW).scrolled;
    wheel(&mut rt, 120.);
    let position = entry(&rt, scenes::FIRST_NEW).scrolled;
    assert_ne!(position, landed);
    rt.update(|s, _| {
        let ask = s.model.asks.last_mut().unwrap();
        ask.q = ask.q.replace("Should", "Could");
    });
    settle(&mut rt, 4);
    assert_eq!(entry(&rt, scenes::FIRST_NEW).scrolled, position);
}

#[test]
fn the_two_column_form_pins_files_and_leaves_the_question_in_its_own_column() {
    let rt = window(1400., |s| scenes::conversation(s, true, false));
    let view = element(&rt, "ask-details");
    let strip = element(&rt, STRIP);
    // A chip is as wide as its file's name, measured in the system's own
    // font, so the same files take one line on one system and two on
    // another. The strip must be exactly as tall as the lines it drew.
    let lines: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("ask-pinned-line-"))
        })
        .map(|e| e.rect)
        .collect();
    assert!(
        (1..=2).contains(&lines.len()),
        "three files take one or two lines, drew {lines:?}"
    );
    assert_eq!(
        strip.rect,
        [
            view.rect[0],
            view.rect[1],
            view.rect[2],
            lines.len() as f32 * strip::HEIGHT
        ]
    );
    let (first, end) = (entry(&rt, scenes::FIRST_NEW).rect[1], bottom(strip.rect));
    // The words go right under the files as they scroll, and stand clear of
    // them at rest.
    let clear = crate::ui::scale::S16;
    assert!(
        nearest(first, end + clear),
        "the first entry at {first}, the files end at {end}"
    );
    assert!(rect_of(&rt, BACK).is_none());
    assert!(rect_of(&rt, "ask-pinned-file-2").is_some());
    assert!(element(&rt, "ask-prompt").rect[0] < view.rect[0]);
    assert_eq!(element(&rt, "ask-prompt").scrolled[1], 0.);
}

#[test]
fn opening_below_sends_nothing_and_records_the_thread_as_before() {
    let sends = Rc::new(Cell::new(0));
    let sent = sends.clone();
    let _ = crate::gate::take_authorized();
    let rt = window(1400., move |s| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.panes.ask_dialog.wire = Some(Box::new(move |_, _| {
            sent.set(sent.get() + 1);
            None
        }));
        scenes::conversation(s, false, false);
    });
    assert!(rect_of(&rt, STRIP).is_some());
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(sends.get(), 0);
    let opened = opened(&rt);
    let last = opened.held.borrow().thread.last().unwrap().at_ms;
    assert!(rt.state.panes.needs.reply_seen(&opened.id, last));
}
