use super::*;
use alfonso_core::panes::ask_dialog::approval::sight::READ_FIRST;
use rune::ElementInfo;

fn element(rt: &Runtime<App>, matches: impl Fn(&ElementInfo) -> bool) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && matches(e))
        .expect("the expected element is drawn")
}

fn boxes(rt: &Runtime<App>, row_end: &str) -> [ElementInfo; 2] {
    let row = element(rt, |e| {
        e.key
            .as_deref()
            .is_some_and(|key| key.starts_with("settings-change-row-") && key.ends_with(row_end))
    });
    ["settings-change-before", "settings-change-after"].map(|key| {
        element(rt, |e| {
            e.key.as_deref() == Some(key) && e.path.starts_with(&row.path)
        })
    })
}

fn value(rt: &Runtime<App>, card: &ElementInfo) -> ElementInfo {
    element(rt, |e| {
        e.key.as_deref() == Some("settings-change-value") && e.path.starts_with(&card.path)
    })
}

fn near(a: f32, b: f32) {
    assert!((a - b).abs() <= 1., "{a} differs from {b}");
}

#[test]
fn setting_value_boxes_keep_readable_text_in_all_three_themes() {
    use alfonso_core::appearance::Theme;

    let mut w = window(CheckOutcome::Approved, true, None);
    say(&mut w, &reworded()[0]);
    for theme in [Theme::Light, Theme::Warm, Theme::Dark] {
        w.rt.update(|s, _| s.pick_theme(theme));
        settle(&mut w.rt, 3);
        for (card, label) in boxes(&w.rt, "/ask_before_sending")
            .into_iter()
            .zip(["Before", "After"])
        {
            let caption = element(&w.rt, |e| {
                e.text.as_deref() == Some(label) && e.path.starts_with(&card.path)
            });
            for text in [caption, value(&w.rt, &card)] {
                let ground = card.fill.luminance();
                let ink = text.text_color.unwrap().luminance();
                let ratio = (ground.max(ink) + 0.05) / (ground.min(ink) + 0.05);
                assert!(ratio >= 4.5, "{theme:?}, {label}, {:?}: {ratio}", text.text);
            }
        }
    }
}

#[test]
fn short_setting_values_share_the_row_but_long_values_stack_without_cutting_text() {
    let mut w = window(CheckOutcome::Approved, true, None);
    let [mut record, _] = reworded();
    let path = "/ask_before_sending";
    // At this width the second value needs two lines, not one, and can
    // still sit beside the first one.
    record["fieldTexts"][0]["to"] = "W".repeat(30).into();
    say(&mut w, &record);
    let [before, after] = boxes(&w.rt, path);
    near(before.rect[1], after.rect[1]);
    near(before.rect[2], after.rect[2]);
    assert!(after.rect[0] > before.rect[0] + before.rect[2]);
    let text = value(&w.rt, &after);
    near(
        text.text_size.unwrap()[1],
        2. * text.text_style.unwrap().line_height,
    );

    let long = "W".repeat(116);
    record["fieldTexts"][0]["to"] = long.clone().into();
    say(&mut w, &record);
    let [before, after] = boxes(&w.rt, path);
    near(before.rect[0], after.rect[0]);
    near(before.rect[2], after.rect[2]);
    assert!(after.rect[1] > before.rect[1] + before.rect[3]);
    let text = value(&w.rt, &after);
    assert_eq!(text.text.as_deref(), Some(long.as_str()));
    let [text_width, text_height] = text.text_size.unwrap();
    assert!(text_height > 2. * text.text_style.unwrap().line_height);
    assert!(text_width <= text.rect[2] + 1. && text_height <= text.rect[3] + 1.);
    assert!(text.rect[1] + text_height <= after.rect[1] + after.rect[3]);

    say(&mut w, &reworded()[0]);
    w.rt.set_viewport((310., 800.), 1.);
    settle(&mut w.rt, 4);
    for path in [path, "/wait"] {
        let [before, after] = boxes(&w.rt, path);
        near(before.rect[0], after.rect[0]);
        near(before.rect[2], after.rect[2]);
        assert!(after.rect[1] > before.rect[1] + before.rect[3]);
    }
}

#[test]
fn approval_and_settings_file_review_draw_the_same_value_boxes() {
    let show =
        |scenes: &[crate::Scene], name| scenes.iter().find(|(scene, _)| *scene == name).unwrap().1;
    let approval = show(settings_card_scenes::SCENES, "settings-here-ready");
    let review = show(crate::panes::settings::STORY_SCENES, "settings-file-review");
    let approval = crate::test_support::spacing::scene_light(approval, (1280., 800.), 4);
    // The Settings dialog has wider insets. Give it the same content width
    // as the approval to compare the boxes without the surrounding chrome.
    let review = crate::test_support::spacing::scene_light(review, (600., 800.), 4);
    let [a_before, a_after] = boxes(&approval, "/clock_note");
    let [r_before, r_after] = boxes(&review, "/clock_note");
    for (a, r) in [(a_before, r_before), (a_after, r_after)] {
        near(a.rect[2], r.rect[2]);
        near(a.rect[3], r.rect[3]);
        assert_eq!(a.fill, r.fill);
        assert_eq!(a.border_color, r.border_color);
        assert_eq!(a.inset, r.inset);
        let (a, r) = (value(&approval, &a), value(&review, &r));
        assert_eq!(a.text, r.text);
        assert_eq!(a.text_style, r.text_style);
    }
}

#[test]
fn a_setting_changes_spoken_row_keeps_its_exact_words_when_the_path_opens() {
    use crate::panes::settings::file_change::exact_key;
    use rune::accesskit::Role;

    let mut w = window(CheckOutcome::Approved, true, None);
    say(&mut w, &reworded()[0]);
    let described = |rt: &Runtime<App>| {
        rt.accessibility_tree()
            .nodes
            .into_iter()
            .find_map(|(_, node)| {
                (node.role() == Role::Dialog)
                    .then(|| node.description().map(str::to_owned))
                    .flatten()
            })
            .unwrap()
    };
    let spoken_row = |rt: &Runtime<App>| {
        let said = described(rt);
        let (_, row) = said.split_once("Example Tools. ").unwrap();
        row.split_once(" How long to wait.")
            .or_else(|| row.split_once(" Waiting time."))
            .unwrap()
            .0
            .to_owned()
    };
    let expected = "Ask before sending. Before: On. After: Off. Loosens a protection.";
    assert_eq!(spoken_row(&w.rt), expected);
    let rects = |rt: &Runtime<App>| boxes(rt, "/ask_before_sending").map(|e| e.rect);
    let before = rects(&w.rt);
    hit(&mut w.rt, &exact_key(0), 0.);
    assert_eq!(
        rects(&w.rt),
        before,
        "showing the path must not shift the boxes"
    );
    assert_eq!(
        spoken_row(&w.rt),
        format!("{expected} /ask_before_sending. Before: true. After: false.")
    );
}

#[test]
fn a_card_with_many_setting_changes_still_requires_reading_to_its_end() {
    let mut w = window_for(CheckOutcome::Approved, true, None, |now| {
        let mut card = served(now);
        let plan = &mut card["configPlan"];
        let change = plan["changes"][0].clone();
        plan["changes"] = (0..10)
            .map(|at| {
                let mut row = change.clone();
                row["path"] = format!("/setting_{at:02}").into();
                row
            })
            .collect::<Vec<_>>()
            .into();
        card
    });
    let key = send::option_key(APPROVE);
    let approve = |rt: &Runtime<App>| element(rt, |e| e.key.as_deref() == Some(key.as_str()));
    assert!(approve(&w.rt).label.unwrap().ends_with(READ_FIRST));
    hit(&mut w.rt, &key, 0.);
    assert_eq!((w.planned(), w.sent.borrow().len()), (0, 0));
    crate::screen_tests::read_card(&mut w.rt);
    assert!(!approve(&w.rt).label.unwrap().contains(READ_FIRST));
    assert_eq!((w.planned(), w.sent.borrow().len()), (0, 0));
}

#[test]
fn opening_a_long_exact_setting_keeps_the_top_and_requires_reading_the_new_end() {
    let mut w = window(CheckOutcome::Approved, true, None);
    let [mut record, _] = reworded();
    record["configPlan"]["changes"][0]["new"] = "W".repeat(1800).into();
    say(&mut w, &record);
    crate::screen_tests::read_card(&mut w.rt);
    let key = send::option_key(APPROVE);
    let waits = |rt: &Runtime<App>| {
        element(rt, |e| e.key.as_deref() == Some(key.as_str()))
            .label
            .unwrap()
            .contains(READ_FIRST)
    };
    assert!(!waits(&w.rt));
    let before = boxes(&w.rt, "/ask_before_sending").map(|e| e.rect);
    hit(
        &mut w.rt,
        &crate::panes::settings::file_change::exact_key(0),
        0.,
    );
    assert_eq!(boxes(&w.rt, "/ask_before_sending").map(|e| e.rect), before);
    assert!(waits(&w.rt), "the newly opened part was not read");
    number(&mut w.rt, "1");
    assert_eq!((w.planned(), w.sent.borrow().len()), (0, 0));
    crate::screen_tests::read_card(&mut w.rt);
    assert!(!waits(&w.rt));
}
