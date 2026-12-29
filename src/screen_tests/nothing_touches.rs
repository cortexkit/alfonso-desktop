//! Nothing touches: words keep clear of the next thing drawn beside them, a
//! row's fill, a card's edge, a divider or a control, as `DESIGN.md` asks.
//! These tests draw scenes with no screen and measure the gaps between the
//! boxes Rune laid out, so a heading that sits flush on the first row under
//! it fails here instead of in a picture someone has to look at.

use rune::ElementInfo;

use super::settle;
pub(crate) use crate::test_support::touches::assert_group_headings_keep_clear;
pub(super) use crate::test_support::touches::{Other, Side, Touch, scene, touches};
use crate::test_support::touches::{ancestors, cramped_headings, shows, text_box};
use crate::ui::scale::{CLEAR, S6};

/// The Catalog's review of an install or an update in each of its review states, at
/// three window sizes: each group heading in the dialog keeps `GROUP_BELOW` from
/// the row under it and `GROUP_ABOVE` from a row over it. The dialog's foot is
/// no row: a longer review scrolls behind it, so whichever heading the first
/// screenful ends with can stand right over its edge.
#[test]
fn the_package_review_headings_keep_clear_of_their_rows_at_its_picture_sizes() {
    use crate::panes::catalog::review_scenes::{SIZES, STATES};

    let mut cramped = Vec::new();
    for (state, name) in STATES {
        for size in SIZES {
            let rt = scene(name, size, None);
            let headings: Vec<String> = rt
                .elements()
                .into_iter()
                .filter(|e| shows(e) && e.path.contains(crate::dialog::SURFACE))
                .filter_map(|e| e.text)
                .collect();
            cramped.extend(cramped_headings(
                &rt,
                size,
                &format!("{state} ({name}) at {size:?}"),
                |touch| {
                    touch.heading
                        && headings.contains(&touch.words)
                        && !touch.other_path.ends_with("/dialog-foot")
                },
            ));
        }
    }
    assert!(
        cramped.is_empty(),
        "the review's group headings are too close to their rows:\n{}",
        cramped.join("\n")
    );
}

/// The words of the headings the details' Automations page draws now, with the box
/// each is drawn in: everything a section's or a kind group's heading says
/// inside the control that opens and closes it.
fn flows_tab_headings(elements: &[ElementInfo]) -> Vec<(String, [f32; 4])> {
    let heads: Vec<usize> = elements
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            shows(e)
                && e.key.as_deref().is_some_and(|key| {
                    (key.starts_with("persona-config-flows-section-")
                        || key.starts_with("persona-config-flows-group-"))
                        && key.ends_with("-press")
                })
        })
        .map(|(at, _)| at)
        .collect();
    elements
        .iter()
        .enumerate()
        .filter(|(at, e)| shows(e) && ancestors(elements, *at).iter().any(|up| heads.contains(up)))
        .filter_map(|(_, e)| Some((e.text.clone()?, text_box(e)?)))
        .filter(|(words, _)| !words.trim().is_empty())
        // As a touch names its words: their first 48 characters.
        .map(|(words, at)| (words.chars().take(48).collect(), at))
        .collect()
}

/// the details' Automations page draws its section headings ("Active for …",
/// "Paused", "Needs attention", "Available to …", "Other choices",
/// "Unavailable") and Available's group headings ("Automatic", "On
/// demand") as buttons that open and close, which a screen reader doesn't
/// call headings, so the check above doesn't tell them by their role. Here
/// they are told by the control they stand in, and keep the same room from
/// the rows under and over them in the tab's scenes at both reference
/// sizes, scrolled from the list's top to its end.
#[test]
fn the_flows_tabs_headings_keep_clear_of_their_rows() {
    use alfonso_core::panes::persona_config::Tab;

    let mut cramped = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for name in [
        "persona-config-flows-copies",
        "persona-config-flows-opened",
        "persona-config-flow-groups",
    ] {
        for size in [(1728., 1080.), (1280., 800.)] {
            let mut rt = scene(name, size, None);
            let panel = crate::dialog::persona_config::list_key(Tab::Flows);
            for _ in 0..8 {
                let headings = flows_tab_headings(&rt.elements());
                cramped.extend(cramped_headings(
                    &rt,
                    size,
                    &format!("{name} at {size:?}"),
                    |touch| {
                        headings
                            .iter()
                            .any(|(words, at)| *words == touch.words && *at == touch.words_box)
                    },
                ));
                seen.extend(headings.into_iter().map(|(words, _)| words));
                let Some([x, y, w, h]) = super::rect_of(&rt, &panel) else {
                    break;
                };
                rt.wheel(x + w / 2., y + h / 2., -h * 0.8);
                settle(&mut rt, 3);
            }
        }
    }
    for words in [
        "Paused",
        "Needs attention",
        "Other choices",
        "Unavailable",
        "Automatic",
        "On demand",
        "Other",
    ] {
        assert!(
            seen.contains(words),
            "no {words:?} heading was measured: {seen:?}"
        );
    }
    for start in ["Active for ", "Available to "] {
        assert!(
            seen.iter().any(|words| words.starts_with(start)),
            "no {start:?} heading was measured: {seen:?}"
        );
    }
    cramped.sort();
    cramped.dedup();
    assert!(
        cramped.is_empty(),
        "the Flows tab's headings too close to their rows:\n{}",
        cramped.join("\n")
    );
}

/// The Catalog's tool area heading keeps the same room from the rows under it in
/// each tool scene, at two window sizes, with the side scrolled to show the tools.
#[test]
fn the_tool_area_heading_keeps_clear_of_its_rows_at_its_picture_sizes() {
    use crate::panes::catalog::tools_reach_tests::{SIZES, names, scene, tools_at_top};

    const HEADING: &str = "Tools on this computer";
    let mut cramped = Vec::new();
    for name in names() {
        for size in SIZES {
            let (mut rt, pane) = scene(name, size);
            tools_at_top(&mut rt, pane);
            let seen = rt.elements().into_iter().any(|e| {
                shows(&e) && e.text.as_deref() == Some(HEADING) && e.visible[3] >= e.rect[3] - 0.5
            });
            assert!(seen, "{name} at {size:?} shows the tool area's heading");
            cramped.extend(cramped_headings(
                &rt,
                size,
                &format!("{name} at {size:?}"),
                |touch| touch.heading && touch.words == HEADING,
            ));
        }
    }
    assert!(
        cramped.is_empty(),
        "the tool area's heading is too close to its rows:\n{}",
        cramped.join("\n")
    );
}

/// The Runs tab's pictures: each of its states and the made-up cases of its
/// figures. Explore is left out: it shows Explore's own table, which Runs only adds
/// Show runs to.
fn runs_scenes() -> Vec<&'static str> {
    crate::analytics_scenes::RUNS_STATES
        .iter()
        .map(|(_, scene)| *scene)
        .filter(|scene| *scene != "runs-state-explore")
        .chain([
            "pane-analytics-runs-amounts",
            "pane-analytics-runs-coverage",
            "pane-analytics-runs-cache",
        ])
        .collect()
}

/// Whether `touch` breaks the rule in DESIGN.md for words in Runs: at
/// least `CLEAR` from a box above or below them, half that from one beside
/// them, and inside the box they sit in. Half a point covers words centred
/// in a box of whole points, as for group headings. A mark no bigger than
/// a status dot stands in a line of words, not as a box beside them. The
/// window's key bar is not part of Runs, and its own rules hold it.
fn breaks_the_runs_rule(touch: &Touch) -> bool {
    let [_, _, w, h] = touch.other_box;
    if touch.words_path.starts_with("status/") || (w <= S6 + 1. && h <= S6 + 1.) {
        return false;
    }
    let least = match touch.side {
        Side::Above | Side::Below => CLEAR,
        Side::Left | Side::Right => CLEAR / 2.,
        _ => 0.,
    };
    touch.gap < least - 0.5
}

/// Words in every Runs picture keep clear of what stands beside them, at three
/// window sizes, by [`breaks_the_runs_rule`].
#[test]
fn runs_words_keep_clear_of_what_stands_beside_them() {
    let mut found = Vec::new();
    for name in runs_scenes() {
        for size in super::runs_frames::SIZES {
            let rt = scene(name, size, None);
            for touch in touches(&rt.elements(), size, CLEAR, 0.) {
                if breaks_the_runs_rule(&touch) {
                    found.push(format!(
                        "{name} at {size:?}: {:?} is {:.2} pt from a {:?} {:?} it ({})",
                        touch.words, touch.gap, touch.other, touch.side, touch.other_path
                    ));
                }
            }
        }
    }
    assert!(
        found.is_empty(),
        "{} words too close to what stands beside them:\n{}",
        found.len(),
        found.join("\n")
    );
}
