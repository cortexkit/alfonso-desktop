use super::*;
use crate::state::{App, Options};
use rune::{Cx, Env, Runtime, Tx};

#[test]
fn waiting_labels_start_late_and_keep_the_same_actions_feedback() {
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let label = |waiting: Waiting| waiting.words("Check again", "Checking…");
    let press = Waiting::start(start);
    assert!(press.busy());
    assert_eq!(label(press.advance(at(499))), "Check again");
    let named = press.advance(at(500));
    assert_eq!(label(named), "Checking…");
    let same_action = named.answered(at(501), false, true);
    assert_eq!(label(same_action.advance(at(899))), "Checking…");
    assert!(!same_action.advance(at(900)).busy());
    assert!(!named.answered(at(501), false, false).busy());

    let equal = press.answered(at(16), true, true);
    assert!(equal.advance(at(399)).busy());
    assert_eq!(label(equal.advance(at(399))), "Check again");
    assert!(!equal.advance(at(400)).busy());
    assert!(!press.answered(at(16), false, true).busy());
}

fn commands(s: &App, _: &mut Cx<App>) -> El {
    let p = &s.palette;
    row()
        .gap(8.)
        .child(
            button(p, "Try again", Weight::Plain, Size::Compact, true)
                .key("active")
                .on_press(|_: &mut App, _: &mut Tx| {}),
        )
        .child(button(p, "Setting up…", Weight::Plain, Size::Compact, false).key("plain"))
        .child(button(p, "Save", Weight::Primary, Size::Form, false).key("primary"))
        .child(compact_icon(p, "Add", &crate::icons::PLUS, false).key("icon"))
}

#[test]
fn only_enabled_commands_change_fill_under_the_pointer() {
    let app = App::with_config(
        Options {
            sample: true,
            ..Options::default()
        },
        None,
        false,
    );
    let mut rt = Runtime::new(app, commands, (700., 120.), Env::new(false, 1.));
    rt.frame(0.);
    for key in ["active", "plain", "primary", "icon"] {
        let face = |rt: &Runtime<App>| {
            rt.elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(key))
                .unwrap()
        };
        rt.pointer_move(650., 100.);
        rt.frame(0.);
        let button = face(&rt);
        let resting = button.effective_fill.unwrap();
        let [left, top, w, h] = button.rect;
        assert!(w > 0. && h > 0.);
        let (x, y) = (left + w / 2., top + h / 2.);
        rt.pointer_move(x, y);
        rt.frame(0.);
        let hover = face(&rt).effective_fill.unwrap();
        rt.pointer_down(x, y);
        // Press feedback animates. Advance the test clock as the window does.
        for _ in 0..60 {
            rt.frame(1. / 60.);
            if face(&rt).press >= 1. {
                break;
            }
        }
        let pressed = face(&rt).effective_fill.unwrap();
        rt.pointer_up(x, y);
        if key == "active" {
            assert_ne!(hover, resting);
            assert_eq!(hover, rt.state.palette.sheet_2);
            assert_eq!(pressed, rt.state.palette.sheet_3);
            assert_ne!(pressed, hover);
        } else {
            assert_eq!(hover, resting, "{key} on hover");
            assert_eq!(pressed, resting, "{key} on press");
        }
    }
}
