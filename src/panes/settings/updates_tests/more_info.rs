use super::*;
use crate::panes::settings::updates_page::automatic::info;
use crate::test_support::keyboard_at;
use crate::ui::more_info::Info;
use rune::Key;

fn page(size: (f32, f32)) -> (Runtime<App>, Info, u64) {
    let (mut rt, _) = on_updates(size, facts);
    rt.update(|s, _| {
        // The narrowest test width is smaller than the desktop window's minimum.
        if size.0 == 420. {
            *s.windows.first_mut().rail_open = false;
        }
        stand_in_offers(s, |slot| *slot = Some(reading("terminal-automatic", 1)));
        stand_in_switch(s, switch_in("terminal-automatic"));
    });
    let pane = pane_id(&rt.state);
    let about = info(pane);
    wait_for(&mut rt, |rt| rect_of(rt, &about.sign_key()).is_some());
    (rt, about, pane)
}

fn aim(rt: &mut Runtime<App>, key: &str) {
    let [x, y, w, h] = rect_of(rt, key).unwrap();
    rt.pointer_move(x + w / 2., y + h / 2.);
    rt.frame(0.);
}

fn opened(rt: &Runtime<App>, about: &Info) -> bool {
    rect_of(rt, &about.panel_key()).is_some()
}

#[track_caller]
fn wait_for_hover(rt: &mut Runtime<App>, about: &Info, open: bool) {
    // Hover delay uses Rune's frame clock, not the test process's wall clock.
    for _ in 0..60 {
        if opened(rt, about) == open {
            return;
        }
        rt.frame(1. / 60.);
    }
    panic!("the question mark's panel never reached open={open}");
}

fn say_tree<'a>(node: &'a Value, key: &str) -> Option<&'a Value> {
    if node["key"] == key {
        return Some(node);
    }
    crate::test_support::tree::children(node).find_map(|child| say_tree(child, key))
}

fn spoken(rt: &Runtime<App>, about: &Info, state: &str) {
    let tree = rt.accessibility_json();
    let sign = say_tree(&tree, &about.sign_key()).expect("question mark in the reading order");
    assert_eq!(sign["role"], "button");
    assert_eq!(sign["name"], "About automatic package updates");
    assert!(
        sign["states"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == state),
        "{sign}"
    );
    if state == "expanded" {
        for paragraph in rules::DETAILS {
            assert!(
                sign["description"]
                    .as_str()
                    .is_some_and(|s| s.contains(paragraph)),
                "{sign}"
            );
        }
    }
}

#[test]
fn more_info_opens_after_a_pause_and_stays_while_over_its_words() {
    let (mut rt, about, _) = page((1440., 900.));
    spoken(&rt, &about, "collapsed");
    aim(&mut rt, &about.sign_key());
    rt.frame(0.20);
    assert!(!opened(&rt, &about));
    wait_for_hover(&mut rt, &about, true);
    spoken(&rt, &about, "expanded");
    aim(&mut rt, &about.panel_key());
    rt.frame(0.30);
    assert!(opened(&rt, &about));
    rt.pointer_leave();
    wait_for_hover(&mut rt, &about, false);
    spoken(&rt, &about, "collapsed");
}

#[test]
fn more_info_press_return_space_and_dismissals() {
    let (mut rt, about, pane) = page((1440., 900.));
    let press = |rt: &mut Runtime<App>, key| crate::screen_tests::press_key(rt, key);
    focus(&mut rt, &about.title_key());
    press(&mut rt, Key::Tab);
    assert_eq!(keyboard_at(&rt), Some(about.sign_key()));
    press(&mut rt, Key::Tab);
    assert_eq!(keyboard_at(&rt), Some(own_key(pane)));
    focus(&mut rt, &about.sign_key());
    press(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| opened(rt, &about));
    rt.pointer_move(1., 1.);
    rt.frame(0.5);
    assert!(opened(&rt, &about));
    press(&mut rt, Key::Escape);
    wait_for(&mut rt, |rt| !opened(rt, &about));
    assert_eq!(keyboard_at(&rt), Some(about.sign_key()));

    press(&mut rt, Key::Text(" ".into()));
    wait_for(&mut rt, |rt| opened(rt, &about));
    press(&mut rt, Key::Text(" ".into()));
    wait_for(&mut rt, |rt| !opened(rt, &about));

    hit(&mut rt, &about.sign_key());
    wait_for(&mut rt, |rt| opened(rt, &about));
    hit(&mut rt, &about.sign_key());
    wait_for(&mut rt, |rt| !opened(rt, &about));
    rt.pointer_leave();
    rt.frame(0.);
    aim(&mut rt, &about.sign_key());
    wait_for_hover(&mut rt, &about, true);
    hit(&mut rt, &about.sign_key());
    wait_for(&mut rt, |rt| opened(rt, &about));
    click(&mut rt, [144., 12., 1., 1.]);
    wait_for(&mut rt, |rt| !opened(rt, &about));
}

fn page_positions(rt: &Runtime<App>, pane: u64) -> Vec<(String, [f32; 4])> {
    let scroll = scroll(pane, "page");
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.path.split('/').any(|part| part == scroll))
        .map(|e| (e.path, e.rect))
        .collect()
}

#[test]
fn more_info_fits_three_widths_without_moving_the_page() {
    for width in [1440., 820., 420.] {
        let (mut rt, about, pane) = page((width, 900.));
        let [tx, ty, tw, _] = rect_of(&rt, &about.title_key()).unwrap();
        let [lx, ly, lw, lh] = rect_of(&rt, &about.line_key()).unwrap();
        let [cx, ..] = rect_of(&rt, &about.control_key()).unwrap();
        let sign = rect_of(&rt, &about.sign_key()).unwrap();
        assert_eq!([sign[2], sign[3]], [24., 24.]);
        let positions = page_positions(&rt, pane);
        assert!(
            positions
                .iter()
                .any(|(path, _)| path.ends_with(&about.sign_key()))
        );

        aim(&mut rt, &about.sign_key());
        wait_for_hover(&mut rt, &about, true);
        assert_eq!(page_positions(&rt, pane), positions);
        assert!(rules::DETAILS.iter().all(|words| has(&rt, words)));
        let [px, py, pw, ph] = rect_of(&rt, &about.panel_key()).unwrap();
        assert!(px >= 0. && py >= 0. && px + pw <= width && py + ph <= 900.);
        if width == 1440. {
            assert!(
                px >= (tx + tw).max(lx + lw) && px + pw <= cx,
                "panel crosses the text or switch: {px}..{}",
                px + pw
            );
            assert!((py - (ty - 8.)).abs() <= 0.5);
        } else {
            assert!(
                py >= ly + lh,
                "panel at {py} covers the line at {ly} for {width} points"
            );
        }
        rt.pointer_leave();
        wait_for_hover(&mut rt, &about, false);
        assert_eq!(page_positions(&rt, pane), positions);
    }
}

#[test]
fn more_info_switch_messages_replace_the_summary_without_resizing_the_card() {
    use crate::source::catalog_reads::picture_switch;
    use alfonso_core::wire::projects::automatic::Answer;

    for width in [1440., 820., 420.] {
        let (mut rt, about, pane) = page((width, 900.));
        let card = format!("automatic-{pane}-card");
        let closed = rect_of(&rt, &card).unwrap();
        let setting = switch_in("terminal-automatic").unwrap();
        for answer in [
            Answer::Changed(Some(setting.clone())),
            Answer::Unknown,
            Answer::NotReady,
        ] {
            let expected = rules::feedback(&answer, None).unwrap();
            rt.update(|s, _| picture_switch(s, &setting, Some(answer)));
            wait_for(&mut rt, |rt| has(rt, &expected));
            assert!(!has(&rt, rules::SUMMARY));
            assert_eq!(rect_of(&rt, &card), Some(closed), "{width}: {expected}");
            let note = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(&about.line_key()))
                .unwrap();
            assert!(!note.text_cut, "{width}: {expected}");
        }
    }
}

#[test]
fn more_info_flips_above_the_title_at_the_bottom_edge() {
    let mut rt = window_of((820., 900.));
    let scene = crate::scene_table::picture_scenes()
        .iter()
        .find(|(name, _)| *name == "settings-updates-more-info-edge")
        .unwrap()
        .1;
    rt.update(|s, _| scene(s));
    let pane = pane_id(&rt.state);
    let about = info(pane);
    wait_for(&mut rt, |rt| rect_of(rt, &about.sign_key()).is_some());
    rt.update(|_, tx| tx.scroll_to_bottom_instant(scroll(pane, "page")));
    settle(&mut rt, 3);
    // Back up until the sign stands just above the edge, whatever is below
    // its card on this system.
    let [x, y, _, h] = rect_of(&rt, &about.sign_key()).unwrap();
    rt.wheel(x, y, (840. - y - h).max(0.));
    wait_for(&mut rt, |rt| {
        rect_of(rt, &about.sign_key()).is_some_and(|[_, y, _, h]| y > 760. && y + h < 890.)
    });
    settle(&mut rt, 20);
    let positions = page_positions(&rt, pane);
    aim(&mut rt, &about.sign_key());
    wait_for_hover(&mut rt, &about, true);
    let [x, y, w, h] = rect_of(&rt, &about.panel_key()).unwrap();
    let title = rect_of(&rt, &about.title_key()).unwrap();
    assert!(x >= 0. && x + w <= 820. && y >= 0. && y + h <= title[1]);
    assert_eq!(page_positions(&rt, pane), positions);
}
