//! The labelled commands of Sign-ins & keys are drawn as the Ask dialog
//! draws its own. A command that ends a form, or stands alone as the page's
//! main one, takes the form height; one beside a row or a field takes the
//! compact height. Each keeps its spoken label and its words whole, shows
//! the shared fills under the pointer and under a press, and still takes
//! the keyboard when the pointer presses it.

use alfonso_core::panes::connections as outside_rules;
use alfonso_core::sign_ins::secrets as secret_rules;
use alfonso_core::sign_ins::words as panel_words;
use rune::{ElementInfo, Runtime};

use super::{focused, wait, window_of};
use crate::panes::sign_ins::{list, recovery, session};
use crate::screen_tests::offers;
use crate::state::App;
use crate::ui::scale::{CONTROL_REGULAR, CONTROL_SMALL, RADIUS_CONTROL};

/// The window sizes the place's pictures are checked at.
const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];

/// How a command is found: by its spoken label, or by its key where the
/// words come from the vault's state.
#[derive(Clone, Copy, Debug)]
enum Find {
    Label(&'static str),
    Key(&'static str),
}

/// A scene, a command in it, and the height it stands at.
type Case = (&'static str, Find, f32);

const FORM: f32 = CONTROL_REGULAR;
const COMPACT: f32 = CONTROL_SMALL;

const CASES: &[Case] = &[
    ("01-rest", Find::Label(list::ADD), FORM),
    ("01-rest", Find::Label("Turn back on"), COMPACT),
    ("01-rest", Find::Label("Replace the key"), COMPACT),
    ("17-plan", Find::Label("Set this plan"), FORM),
    ("17-plan", Find::Label("Cancel"), FORM),
    ("16-remove", Find::Label("Cancel"), FORM),
    ("08-code", Find::Label(panel_words::COPY_CODE), COMPACT),
    ("08-code", Find::Label(panel_words::OPEN_PAGE), COMPACT),
    ("08-code", Find::Label(panel_words::CANCEL), FORM),
    ("10-key", Find::Label(panel_words::SAVE_KEY), FORM),
    (
        "keys-limit-form",
        Find::Label(outside_rules::SAVE_LIMIT),
        FORM,
    ),
    ("keys-limit-form", Find::Label(outside_rules::CANCEL), FORM),
    ("sign-ins-search", Find::Label("Clear search"), COMPACT),
    ("story-rest", Find::Label(secret_rules::ADD), FORM),
    (
        "recovery-page-none",
        Find::Key(recovery::STRIP_ACTION),
        COMPACT,
    ),
    (
        "recovery-page-kept",
        Find::Key(recovery::STRIP_ACTION),
        COMPACT,
    ),
];

/// The window showing the picture scene `name`.
fn show(name: &str, size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    let show = crate::scene_table::picture_scenes()
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap_or_else(|| panic!("there is a scene {name}"))
        .1;
    rt.update(|s, _| show(s));
    rt
}

fn find(rt: &Runtime<App>, find: Find) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|e| {
        !e.exiting
            && e.role == "button"
            && match find {
                // A row's button goes on with the row's name: "Replace the key: …".
                Find::Label(words) => e.label.as_deref().is_some_and(|label| {
                    label
                        .strip_prefix(words)
                        .is_some_and(|after| after.is_empty() || after.starts_with(':'))
                }),
                Find::Key(key) => e.key.as_deref() == Some(key),
            }
    })
}

/// The words drawn inside the command `command`.
fn words_of(rt: &Runtime<App>, command: &ElementInfo) -> ElementInfo {
    let inside = format!("{}/", command.path);
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.path.starts_with(&inside) && e.text.is_some())
        .unwrap_or_else(|| panic!("{:?} draws its words", command.label))
}

/// The command keyed `key`, as drawn now.
fn keyed(rt: &Runtime<App>, key: &str) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.role == "button" && e.key.as_deref() == Some(key))
}

/// Whether the whole of `command`, its full width and height, is in sight
/// inside every clip around it.
fn wholly_seen(command: &ElementInfo) -> bool {
    command
        .visible
        .iter()
        .zip(command.rect)
        .all(|(seen, drawn)| (seen - drawn).abs() < 0.5)
}

/// Checks that `command` has the shared command face at `height`: its
/// corners, its words whole and inside it, and the whole of it in sight.
fn assert_face(rt: &Runtime<App>, what: &str, command: &ElementInfo, height: f32) {
    assert_eq!(command.rect[3], height, "{what}: height");
    assert_eq!(command.radius, RADIUS_CONTROL, "{what}: corners");
    let words = words_of(rt, command);
    // A row's button goes on with the row's name.
    assert!(
        offers(command, words.text.as_deref().unwrap()),
        "{what}: the words drawn begin the words spoken, {:?}",
        command.label
    );
    assert!(!words.text_cut, "{what}: its words are cut");
    let [x, _, w, _] = command.rect;
    assert!(
        words.rect[0] >= x - 0.01 && words.rect[0] + words.rect[2] <= x + w + 0.01,
        "{what}: its words {:?} stand inside it {:?}",
        words.rect,
        command.rect
    );
    assert!(
        wholly_seen(command),
        "{what}: only {:?} of {:?} is in sight",
        command.visible,
        command.rect
    );
}

/// Each command is first brought into sight, as the keyboard or the
/// pointer's scroll would bring it, so a command below the list's edge is
/// checked where the person sees it, not passed over.
#[test]
fn sign_ins_commands_stand_at_their_heights_with_their_words_whole_at_every_size() {
    for size in SIZES {
        for &(name, how, height) in CASES {
            let mut rt = show(name, size);
            let what = format!("{name} at {size:?}: {how:?}");
            wait(&mut rt, &what, |rt| find(rt, how).is_some());
            let key = find(&rt, how)
                .unwrap()
                .key
                .unwrap_or_else(|| panic!("{what}: the command is keyed"));
            let reveal = key.clone();
            rt.update(move |_, tx| tx.scroll_into_view(reveal.clone()));
            wait(&mut rt, &format!("{what}: wholly in sight"), |rt| {
                keyed(rt, &key).is_some_and(|command| wholly_seen(&command))
            });
            let command = keyed(&rt, &key).unwrap();
            assert_face(&rt, &what, &command, height);
            assert!(
                command.rect[0] >= 0. && command.rect[0] + command.rect[2] <= size.0,
                "{what}: it stands inside the window"
            );
            assert!(
                command.rect[1] >= 0. && command.rect[1] + command.rect[3] <= size.1,
                "{what}: it stands inside the window's height"
            );
        }
    }
}

/// Every command a long name reaches still shows its whole width, and its
/// words give way inside it rather than past its edge.
#[test]
fn sign_ins_commands_beside_long_names_keep_their_width_in_sight() {
    for name in [
        "sign-ins-long-labels",
        "sign-ins-v2-long-words",
        "sign-ins-gateway-long-words",
        "keys-outside-long",
        "secrets-long-labels",
    ] {
        for size in SIZES {
            let mut rt = show(name, size);
            for _ in 0..10 {
                rt.frame(1. / 60.);
            }
            let p = *rt.state.palette;
            let commands: Vec<ElementInfo> = rt
                .elements()
                .into_iter()
                .filter(|e| {
                    !e.exiting
                        && e.role == "button"
                        && e.radius == RADIUS_CONTROL
                        && (e.rect[3] == FORM || e.rect[3] == COMPACT)
                        && (e.border_color == Some(p.action_rule)
                            || [p.main_fill, p.danger, p.rule_2].contains(&e.fill))
                })
                .collect();
            assert!(!commands.is_empty(), "{name} at {size:?} draws commands");
            for command in &commands {
                let what = format!("{name} at {size:?}: {:?}", command.label);
                let words = words_of(&rt, command);
                let [x, _, w, _] = command.rect;
                assert!(
                    words.rect[0] >= x - 0.01 && words.rect[0] + words.rect[2] <= x + w + 0.01,
                    "{what}: its words {:?} stand inside it {:?}",
                    words.rect,
                    command.rect
                );
                if command.visible[3] > 0. {
                    assert!(
                        (command.visible[2] - w).abs() < 0.5,
                        "{what}: only {:?} of {:?} is in sight across",
                        command.visible,
                        command.rect
                    );
                }
            }
        }
    }
}

/// The fill a command shows now.
fn fill(rt: &Runtime<App>, how: Find) -> Option<rune::Color> {
    find(rt, how).and_then(|e| e.effective_fill)
}

/// The fill `how` comes to rest at, once its change of fill has run its
/// course: frames until one frame leaves it as the last did, within a
/// second.
fn settled_fill(rt: &mut Runtime<App>, how: Find) -> Option<rune::Color> {
    let mut last = fill(rt, how);
    for _ in 0..60 {
        rt.frame(1. / 60.);
        let now = fill(rt, how);
        if now == last {
            break;
        }
        last = now;
    }
    last
}

/// Rests, hovers and presses the command `how`, then lets go of it away
/// from it so the press acts on nothing. Gives the fill at each.
fn fills(rt: &mut Runtime<App>, how: Find) -> [Option<rune::Color>; 3] {
    let rest = fill(rt, how);
    let [x, y, w, h] = find(rt, how).unwrap().rect;
    let (cx, cy) = (x + w / 2., y + h / 2.);
    rt.pointer_move(cx, cy);
    let hover = settled_fill(rt, how);
    rt.pointer_down(cx, cy);
    let pressed = settled_fill(rt, how);
    rt.pointer_move(1., 1.);
    rt.pointer_up(1., 1.);
    rt.frame(1. / 60.);
    [rest, hover, pressed]
}

#[test]
fn sign_ins_commands_show_the_shared_fills_at_rest_under_the_pointer_and_pressed() {
    let mut rt = show("01-rest", (1280., 800.));
    let main = Find::Label(list::ADD);
    let plain = Find::Label("Turn back on");
    wait(&mut rt, "both commands are drawn", |rt| {
        find(rt, main).is_some() && find(rt, plain).is_some()
    });
    let p = *rt.state.palette;
    let primary = find(&rt, main).unwrap();
    assert_eq!(
        primary.border_color, None,
        "the main command has no outline"
    );
    assert_eq!(words_of(&rt, &primary).text_color, Some(p.main_ink));
    let second = find(&rt, plain).unwrap();
    assert_eq!(second.border_color, Some(p.action_rule));
    assert_eq!(words_of(&rt, &second).text_color, Some(p.ink));
    let [rest, hover, pressed] = fills(&mut rt, main);
    assert_eq!(rest, Some(p.main_fill), "the main command at rest");
    assert_eq!(
        hover,
        Some(p.action_hover),
        "the main command under the pointer"
    );
    assert_eq!(pressed, Some(p.action_pressed), "the main command pressed");
    let [rest, hover, pressed] = fills(&mut rt, plain);
    assert_eq!(rest, Some(p.sheet), "a second command at rest");
    assert_eq!(hover, Some(p.sheet_2), "a second command under the pointer");
    assert_eq!(pressed, Some(p.sheet_3), "a second command pressed");
}

/// A pointer press on a command gives it the keyboard, as a press on any of
/// the page's buttons always has, so Tab and Space go on from it. In a
/// picture's window the press itself acts on nothing.
#[test]
fn a_pointer_press_on_a_sign_ins_command_gives_it_the_keyboard() {
    let mut rt = show("08-code", (1280., 800.));
    let copy = Find::Label(panel_words::COPY_CODE);
    wait(&mut rt, "Copy code is drawn", |rt| find(rt, copy).is_some());
    assert_ne!(focused(&rt).as_deref(), Some(session::COPY));
    let rect = find(&rt, copy).unwrap().rect;
    crate::screen_tests::click(&mut rt, rect);
    wait(&mut rt, "the press gave Copy code the keyboard", |rt| {
        focused(rt).as_deref() == Some(session::COPY)
    });
}
