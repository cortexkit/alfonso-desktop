//! The pictures of permissions shared across computers (see
//! `panes::permissions::scenes`), one for each state of the Permissions list and
//! its removal review, drawn as a window draws them: each shows the list's own
//! words where the list gives a field for them, and leaves out the lines no field
//! gives; opening the review and choosing a scope send nothing and ask the input
//! gate nothing; words keep clear of the things beside them; the hand shows only
//! over what a press acts on; and a permission sent to 64 computers keeps every
//! computer's name whole and in reach within the mounted element budget, unfolded
//! and while scrolling.

use rune::Runtime;
use rune::accesskit::{Role, Toggled};

use super::nothing_touches::{Other, Side, touches};
use super::{rect_of, settle, window_of};
use crate::gate::{take_attempted, take_authorized};
use crate::panes::device_approvals::calls::{Calls, requests};
use crate::panes::permissions::scenes::{MANY, many_name};
use crate::state::App;
use crate::ui::scale::CLEAR;

/// The window sizes these tests draw at: the two reference sizes the other window
/// tests share, and the smallest.
const SIZES: [(f32, f32); 3] = [(1728., 1080.), (1280., 800.), (980., 640.)];

/// The mounted element budget of every page (`mounted_budget.rs`).
const BUDGET: usize = 3_000;

/// Each drawn state's scene, with words that show once it is drawn.
const STATES: [(&str, &str); 9] = [
    ("all", "Revoke on all computers"),
    ("revoke", "Revoke on Studio"),
    (
        "remaining",
        "Portable. Access was already removed on Studio.",
    ),
    ("here", "Access was removed on Studio only."),
    ("detail", "Answered at 14:30"),
    ("waiting", "1 of 2 computers confirmed"),
    ("refused", "Refused"),
    (
        "pending",
        "Portable hasn\u{2019}t confirmed the removal. It may still have access.",
    ),
    ("complete", "Removed on both computers"),
];

fn scene_name(state: &str) -> String {
    format!("permission-results-{state}")
}

/// A window `size` points big showing the scene `name`, with requests
/// recorded and the gate's records emptied, drawn until `words` show.
fn drawn(name: &str, size: (f32, f32), words: &str) -> Runtime<App> {
    let show = crate::scene_table::picture_scenes()
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap_or_else(|| panic!("no scene {name}"))
        .1;
    let mut rt = window_of(size);
    take_attempted();
    take_authorized();
    rt.update(|s, _| {
        s.computer_calls = Some(Calls::default());
        show(s);
    });
    for _ in 0..90 {
        if shows(&rt, words) {
            break;
        }
        rt.frame(1. / 60.);
    }
    assert!(shows(&rt, words), "{name} at {size:?} shows {words:?}");
    // One more frame, for a list that lays its rows out for the width its
    // first frame measured.
    rt.frame(1. / 60.);
    rt
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

/// How many drawn elements read exactly `words`.
fn count(rt: &Runtime<App>, words: &str) -> usize {
    rt.elements()
        .iter()
        .filter(|e| !e.exiting && e.text.as_deref() == Some(words))
        .count()
}

/// Whether any drawn words contain `part`.
fn mentions(rt: &Runtime<App>, part: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(part)))
}

/// Whether any words that can be seen contain `part`.
fn sees(rt: &Runtime<App>, part: &str) -> bool {
    rt.elements().iter().any(|e| {
        !e.exiting && e.opacity > 0. && e.text.as_deref().is_some_and(|text| text.contains(part))
    })
}

/// Whether the first shared card draws its Revoke…. The other shared cards keep
/// theirs in every scene.
fn offers_review(rt: &Runtime<App>) -> bool {
    let elements = rt.elements();
    let card = elements
        .iter()
        .filter(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("permission-shared-2-"))
        })
        .min_by(|a, b| a.rect[1].total_cmp(&b.rect[1]))
        .expect("a shared card is drawn");
    let within = format!("{}/", card.path);
    elements.iter().any(|e| {
        !e.exiting
            && e.path.starts_with(&within)
            && e.role == "button"
            && e.label.as_deref().is_some_and(|label| {
                // The control that unfolds the computers starts with how a
                // removal stands.
                label.starts_with("Revoke ") && !label.starts_with("Revoke pending")
            })
    })
}

/// The scope a screen reader hears chosen in the review, by the start of
/// its spoken name.
fn chosen_scope(rt: &Runtime<App>) -> Vec<String> {
    let tree = rt.accessibility_tree();
    tree.nodes
        .iter()
        .filter(|(_, node)| node.role() == Role::RadioButton)
        .filter(|(_, node)| node.toggled() == Some(Toggled::True))
        .filter_map(|(_, node)| node.label().map(str::to_owned))
        .collect()
}

/// Lines that no field of the list supplies. None of them may show in any scene,
/// whatever the scene's data.
const OMITTED: [&str; 6] = [
    "Removal requested",
    "Removed today at",
    "can accept this approval until",
    "couldn\u{2019}t verify the action",
    "still has access.",
    "computers applied it",
];

#[test]
fn each_scene_shows_the_lists_words_and_none_that_no_field_gives() {
    let size = (1280., 800.);
    for (state, words) in STATES {
        let rt = drawn(&scene_name(state), size, words);
        let expected: &[&str] = match state {
            "all" | "revoke" => &[
                "Revoke this permission?",
                "For: Ada",
                "Permission: Orchard bot \u{b7} orchard/website",
                "Scope: Post comments on issues and pull requests.",
                "On this computer",
                "On all computers",
                "Studio. Portable keeps this permission.",
                "Studio and Portable.",
                "Cancel",
                "2 computers",
            ],
            "remaining" => &[
                "On all computers",
                "An offline computer may still have access until it reconnects. The removal \
                 never expires.",
                "Revoke on all computers",
                "Removed on Studio",
            ],
            "here" => &[
                "Removed on Studio",
                "Studio \u{b7} This computer",
                "Removed",
                "Applied",
                "Answered at 14:30",
            ],
            "detail" => &[
                "2 computers",
                "Studio \u{b7} This computer",
                "Answered at 14:32",
            ],
            "waiting" => &["No confirmation yet", "Applied", "Answered at 14:32"],
            "refused" => &["1 of 2 computers confirmed", "Applied", "Answered at 14:30"],
            "pending" => &["Revoke pending", "Removed", "Answered at 14:32"],
            "complete" => &["Removed", "Portable"],
            _ => unreachable!(),
        };
        for words in expected {
            assert!(shows(&rt, words), "{state} shows {words:?}");
        }
        if matches!(state, "all" | "revoke") {
            // This computer takes its own permission back at the press.
            assert!(!mentions(&rt, "Verify it\u{2019}s you"), "{state}");
        }
        for part in OMITTED {
            assert!(!mentions(&rt, part), "{state} never shows {part:?}");
        }
        match state {
            "all" => {
                assert!(shows(
                    &rt,
                    "An offline computer may still have access until it reconnects. The \
                     removal never expires."
                ));
                assert_eq!(chosen_scope(&rt).len(), 1);
                assert!(chosen_scope(&rt)[0].starts_with("On all computers"));
            }
            "revoke" => {
                // The warning is about every computer, which isn't chosen: its
                // room is kept, and nothing is seen or read out there.
                assert!(!sees(&rt, "An offline computer"));
                assert!(!shows(&rt, "Revoke on all computers"));
                assert_eq!(chosen_scope(&rt).len(), 1);
                assert!(chosen_scope(&rt)[0].starts_with("On this computer"));
            }
            "remaining" => {
                assert!(
                    !shows(&rt, "On this computer"),
                    "only every computer is left"
                );
                assert!(chosen_scope(&rt)[0].starts_with("On all computers"));
            }
            // The kept row proves the removal here but gives it no time.
            "here" => assert_eq!(count(&rt, "Answered at 14:32"), 0),
            "detail" => assert_eq!(count(&rt, "Applied"), 2),
            "refused" => assert!(!mentions(&rt, "This computer doesn")),
            "pending" => {
                assert_eq!(count(&rt, "Revoke pending"), 2, "the summary and Portable");
                assert!(!offers_review(&rt), "no Revoke\u{2026} while it is pending");
            }
            "complete" => {
                assert_eq!(count(&rt, "Removed"), 2);
                assert_eq!(count(&rt, "Answered at 14:32"), 2);
                assert!(
                    !offers_review(&rt),
                    "no Revoke\u{2026} once removed everywhere"
                );
            }
            _ => {}
        }
        if !matches!(state, "pending" | "complete") {
            assert!(offers_review(&rt), "{state} offers Revoke\u{2026}");
        }
    }
}

#[test]
fn a_live_permission_scene_neither_invents_a_grant_nor_opens_its_review() {
    let mut s = App::with_config(crate::state::Options::default(), None, true);
    let before = s.data.permissions.read_sequence();
    assert!(s.data.permissions.inventory.is_none());
    for &(_, show) in crate::panes::permissions::scenes::SCENES {
        show(&mut s);
        assert!(s.data.permissions.inventory.is_none());
        assert_eq!(s.data.permissions.read_sequence(), before);
        assert!(s.windows.first_mut().dialog.is_none());
        assert!(!s.sample());
    }
}

/// Opening the review and choosing this computer alone are what a press
/// does there; neither sends anything nor spends a press at the gate.
#[test]
fn the_review_scenes_send_nothing_and_ask_the_gate_nothing() {
    for state in ["all", "revoke", "remaining"] {
        let words = STATES.iter().find(|(name, _)| *name == state).unwrap().1;
        let mut rt = drawn(&scene_name(state), (1280., 800.), words);
        settle(&mut rt, 4);
        assert!(take_attempted().is_empty(), "{state}: the gate was asked");
        assert!(take_authorized().is_empty(), "{state}: a press was spent");
        assert!(requests(&rt).is_empty(), "{state}: something was sent");
    }
}

fn inside(path: &str) -> bool {
    path.contains("permission-rows-") || path.contains(crate::dialog::SURFACE)
}

/// Words in the list and the review keep `CLEAR` from a card's edge, a fill or a
/// divider above or below them, as DESIGN.md's "Nothing touches" asks, at three
/// window sizes.
#[test]
fn words_in_each_scene_keep_clear_of_what_is_beside_them() {
    let mut close = Vec::new();
    for (state, words) in STATES {
        for size in SIZES {
            let rt = drawn(&scene_name(state), size, words);
            for touch in touches(&rt.elements(), size, CLEAR, 0.) {
                let near = matches!(touch.side, Side::Below | Side::Above)
                    && matches!(touch.other, Other::Fill | Other::Border | Other::Divider);
                if near && inside(&touch.words_path) && touch.gap < CLEAR - 0.5 {
                    close.push(format!(
                        "{state} at {size:?}: {:?} is {:.1} pt from a {:?} {:?} it ({})",
                        touch.words, touch.gap, touch.other, touch.side, touch.other_path
                    ));
                }
            }
        }
    }
    assert!(close.is_empty(), "words too close:\n{}", close.join("\n"));
}

/// The pointer rule over each picture: the hand over what a press acts on
/// and only there (`pointer_cursor.rs`).
#[test]
fn each_scene_shows_the_hand_only_over_what_a_press_acts_on() {
    let mut broken = Vec::new();
    for (state, words) in STATES {
        for size in SIZES {
            let mut rt = drawn(&scene_name(state), size, words);
            broken.extend(
                super::pointer_cursor::broken(&mut rt, size)
                    .into_iter()
                    .map(|line| format!("{state} at {size:?}: {line}")),
            );
        }
    }
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}

/// The rows of the unfolded computers, each with the drawn elements inside
/// it.
fn computer_rows(rt: &Runtime<App>) -> Vec<(rune::ElementInfo, Vec<rune::ElementInfo>)> {
    let elements = rt.elements();
    elements
        .iter()
        .filter(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("permission-computer-"))
        })
        .map(|row| {
            let within = format!("{}/", row.path);
            let parts = elements
                .iter()
                .filter(|e| !e.exiting && e.path.starts_with(&within))
                .cloned()
                .collect();
            (row.clone(), parts)
        })
        .collect()
}

/// Every computer line's words show whole: none cut short, none drawn over
/// another, none outside its line. A computer's name wraps only where it
/// can't fit its line on its own, never to leave room for its answer.
fn assert_lines_whole(rt: &Runtime<App>, what: &str) {
    let rows = computer_rows(rt);
    assert!(!rows.is_empty(), "{what}: no computer lines drawn");
    for (row, parts) in rows {
        let [rx, _, rw, _] = row.rect;
        let words: Vec<_> = parts
            .iter()
            .filter(|e| e.text.as_deref().is_some_and(|t| !t.trim().is_empty()))
            .collect();
        if let Some(name) = words.first() {
            let size = name.text_style.as_ref().map_or(13., |style| style.size);
            // The line's padding and border, the computer's icon and the gap
            // after it.
            let room = rw - 2. * 13. - 13. - 6.;
            // One line of words is less than twice their size high. A name
            // that wraps has the whole line: nothing stands beside it.
            let foot = name.rect[1] + name.rect[3];
            let alone = words[1..].iter().all(|e| e.rect[1] >= foot - 0.5);
            assert!(
                name.rect[3] < 2. * size || alone,
                "{what}: {:?} wraps in {:.0} pt of its line's {room:.0}",
                name.text,
                name.rect[2]
            );
        }
        for e in &words {
            let text = e.text.as_deref().unwrap_or_default();
            assert!(!e.text_cut, "{what}: {text:?} is cut short");
            let [x, _, w, _] = e.rect;
            assert!(
                x >= rx - 0.5 && x + w <= rx + rw + 0.5,
                "{what}: {text:?} at {:?} runs out of its line {:?}",
                e.rect,
                row.rect
            );
        }
        for (at, a) in words.iter().enumerate() {
            for b in &words[at + 1..] {
                let [ax, ay, aw, ah] = a.rect;
                let [bx, by, bw, bh] = b.rect;
                let across = (ax + aw).min(bx + bw) - ax.max(bx);
                let along = (ay + ah).min(by + bh) - ay.max(by);
                assert!(
                    across <= 0.5 || along <= 0.5,
                    "{what}: {:?} and {:?} overlap",
                    a.text,
                    b.text
                );
            }
        }
    }
}

/// At each size each answer stands in its column: its icon 369 points in from the
/// card's outer edge, whether or not a time follows it.
#[test]
fn each_answer_stands_in_its_column() {
    for size in SIZES {
        let rt = drawn(&scene_name("waiting"), size, "No confirmation yet");
        let card = rt
            .elements()
            .into_iter()
            .find(|e| {
                !e.exiting
                    && e.key
                        .as_deref()
                        .is_some_and(|key| key.starts_with("permission-shared-2-"))
            })
            .expect("the first shared card");
        let card_end = card.rect[0] + card.rect[2];
        for word in ["Applied", "No confirmation yet"] {
            let answer = rt
                .elements()
                .into_iter()
                .find(|e| !e.exiting && e.text.as_deref() == Some(word))
                .unwrap_or_else(|| panic!("{word} is drawn"));
            // The word follows its 12 point icon and the 4 point gap.
            let icon_start = answer.rect[0] - 12. - 4.;
            assert!(
                (card_end - icon_start - 369.).abs() <= 0.5,
                "{word} at {size:?}: its icon is {} pt from the card's end",
                card_end - icon_start
            );
        }
        assert_lines_whole(&rt, &format!("waiting at {size:?}"));
    }
}

/// In a pane too narrow for a name and the answer column side by side, the answer
/// moves under the name and long names wrap, so nothing is cut or drawn over, for
/// two computers and for 64 with long names.
#[test]
fn a_narrow_pane_wraps_computer_lines_and_cuts_nothing() {
    for (state, words) in [
        ("detail", "Answered at 14:30"),
        ("many", "22 of 64 computers confirmed"),
    ] {
        for size in [(560., 800.), (420., 800.)] {
            let rt = drawn(&scene_name(state), size, words);
            assert_lines_whole(&rt, &format!("{state} at {size:?}"));
        }
    }
}

/// The large scene: one permission sent to 64 computers, unfolded. The
/// list builds only the lines near sight, within the budget, and scrolling
/// reaches every computer's whole name, the 64th too.
#[test]
fn every_one_of_64_computers_is_in_reach_within_the_mounted_budget() {
    for size in [(1728., 1080.), (1280., 800.)] {
        let mut rt = drawn(&scene_name("many"), size, "22 of 64 computers confirmed");
        let names: Vec<String> = (1..=MANY).map(many_name).collect();
        let mut seen = [false; MANY];
        let [x, y, w, h] = rect_of(&rt, "permissions-2").expect("the list's viewport");
        let mut most = 0;
        for _ in 0..400 {
            rt.update(|_, _| {});
            rt.frame(0.);
            let count = rt.stats.layout_nodes;
            most = most.max(count);
            assert!(
                (1..=BUDGET).contains(&count),
                "{size:?}: the list mounts {count} elements (budget {BUDGET})"
            );
            for e in rt.elements().iter().filter(|e| !e.exiting) {
                let Some(text) = e.text.as_deref() else {
                    continue;
                };
                let [_, vy, _, vh] = e.visible;
                if vh < e.rect[3] - 0.5 || vy < y - 0.5 || vy + vh > y + h + 0.5 {
                    continue;
                }
                for (at, name) in names.iter().enumerate() {
                    let named =
                        text == name.as_str() || text.starts_with(&format!("{name} \u{b7}"));
                    if named && !e.text_cut {
                        seen[at] = true;
                    }
                }
            }
            if seen[MANY - 1] && seen.iter().all(|seen| *seen) {
                break;
            }
            rt.wheel(x + w / 2., y + h / 2., -120.);
        }
        let missed: Vec<_> = (1..=MANY).filter(|n| !seen[n - 1]).collect();
        assert!(
            missed.is_empty(),
            "{size:?}: never in sight whole: {missed:?}"
        );
        println!("64 computers at {size:?}: at most {most} mounted elements (budget {BUDGET})");
    }
}
