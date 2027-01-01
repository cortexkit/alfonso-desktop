//! The pictures of permissions shared across computers (see
//! `panes::permissions::scenes`), one for each state of the Permissions list and
//! its removal review, drawn as a window draws them: each shows the list's own
//! words where the list gives a field for them, and leaves out the lines no field
//! gives; opening the review and choosing a scope send nothing and ask the input
//! gate nothing; words keep clear of the things beside them; the hand shows only
//! over what a press acts on; and a permission sent to 64 computers names the
//! first ones and counts the rest, within the mounted element budget.

use rune::Runtime;
use rune::accesskit::{Role, Toggled};

use super::nothing_touches::{Other, Side, touches};
use super::{settle, window_of};
use crate::gate::{take_attempted, take_authorized};
use crate::panes::device_approvals::calls::{Calls, requests};
use crate::panes::permissions::scenes::many_name;
use crate::state::App;
use crate::ui::scale::CLEAR;

/// The window sizes these tests draw at: the two reference sizes the other window
/// tests share, and the smallest.
const SIZES: [(f32, f32); 3] = [(1728., 1080.), (1280., 800.), (980., 640.)];

/// The mounted element budget of every page (`mounted_budget.rs`).
const BUDGET: usize = 3_000;

/// The card's second line while the permission counts on both computers.
const ON_BOTH: &str = "Post comments on issues and pull requests, on this computer and Portable";

/// Each drawn state's scene, with words that show once it is drawn.
const STATES: [(&str, &str); 9] = [
    ("all", "Revoke on all computers"),
    ("revoke", "Revoke on Studio"),
    (
        "remaining",
        "Portable. Access was already removed on Studio.",
    ),
    ("here", "Access was removed on Studio only."),
    ("detail", ON_BOTH),
    ("waiting", "Portable hasn’t answered yet"),
    ("refused", "Portable refused"),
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

/// The words drawn in the list, for a failure's message.
fn listed(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.path.contains("permission-rows-"))
        .filter_map(|e| e.text)
        .collect()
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
            && e.label
                .as_deref()
                .is_some_and(|label| label.starts_with("Revoke: "))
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
                ON_BOTH,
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
                "Post comments on issues and pull requests, on Portable",
            ],
            "detail" => &["Orchard bot \u{b7} orchard/website"],
            "waiting" | "refused" => &[ON_BOTH],
            "pending" => &["Revoke pending", "Removed on this computer"],
            "complete" => &[],
            _ => unreachable!(),
        };
        for words in expected {
            assert!(
                shows(&rt, words),
                "{state} shows {words:?}, and not only {:?}",
                listed(&rt)
            );
        }
        // An ordinary answer and its time are only in "Copy details".
        for part in ["Applied", "Answered at"] {
            assert!(!mentions(&rt, part), "{state} says {part:?}");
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
            "detail" => {
                assert!(!mentions(&rt, "answered yet") && !mentions(&rt, "refused"));
            }
            "pending" => assert!(!offers_review(&rt), "no Revoke\u{2026} while it is pending"),
            "complete" => {
                assert!(!mentions(&rt, ON_BOTH), "it counts nowhere any more");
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

/// The large scene: one permission that 64 computers share, and a third of
/// them answered with each word. The card names the first ones and counts the
/// rest, whole at each width.
#[test]
fn many_computers_share_one_sentence_and_nothing_is_cut() {
    for size in [(1728., 1080.), (1280., 800.), (560., 800.), (420., 800.)] {
        let names = |of: [usize; 3]| of.map(many_name).join(", ");
        let waiting = format!("{} and 18 others haven’t answered yet", names([3, 6, 9]));
        let rt = drawn(&scene_name("many"), size, &waiting);
        let refused = format!("{} and 18 others refused", names([2, 5, 8]));
        let [_, two, three] = [1, 2, 3].map(many_name);
        let on = format!(", on this computer, {two}, {three} and 61 others");
        assert!(shows(&rt, &refused), "{size:?}: {:?}", listed(&rt));
        assert!(mentions(&rt, &on), "{size:?}: {:?}", listed(&rt));
        let named = |e: &&rune::ElementInfo| {
            e.text
                .as_deref()
                .is_some_and(|text| text.contains(two.as_str()) || text == waiting)
        };
        for e in rt.elements().iter().filter(|e| !e.exiting).filter(named) {
            assert!(!e.text_cut, "{size:?}: {:?} is cut short", e.text);
            assert!(
                e.rect[0] + e.rect[2] <= size.0 + 0.5,
                "{size:?}: {:?}",
                e.rect
            );
        }
        assert!(rt.stats.layout_nodes <= BUDGET);
    }
}
