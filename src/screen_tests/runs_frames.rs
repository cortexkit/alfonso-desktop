//! The Runs tab beside the open rail. For every scene in `RUNS_STATES`,
//! check that fixed text isn't clipped, the totals (or Clear filters)
//! and the key bar stay in sight, and report the measured layout.

use rune::{ElementInfo, Runtime};

use super::nothing_touches;
use crate::analytics_scenes::RUNS_STATES;
use crate::state::App;
use crate::views::Component;

/// Minimum, medium and wide desktop windows.
pub(super) const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];

fn live(e: &ElementInfo) -> bool {
    !e.exiting && e.opacity > 0.05 && e.layer_opacity > 0.05 && e.rect[2] > 0. && e.rect[3] > 0.
}

/// Whether `outer` holds `inner`, give or take half a point.
fn holds(outer: [f32; 4], inner: [f32; 4]) -> bool {
    let [ox, oy, ow, oh] = outer;
    let [x, y, w, h] = inner;
    x >= ox - 0.5 && y >= oy - 0.5 && x + w <= ox + ow + 0.5 && y + h <= oy + oh + 0.5
}

fn area([_, _, w, h]: [f32; 4]) -> f32 {
    w.max(0.) * h.max(0.)
}

fn ancestors(elements: &[ElementInfo], at: usize) -> impl Iterator<Item = usize> + '_ {
    std::iter::successors(elements[at].parent, |&up| elements[up].parent)
}

/// Words drawn only in part: cut by something that clips without
/// scrolling, or wider than their own box without being cut short on
/// purpose. Words a list scrolls out of sight, wholly or in part, and words
/// a scrolled list carries entirely out of sight, are where they should
/// be. Each with how far they stand out.
fn cut(elements: &[ElementInfo]) -> Vec<String> {
    let mut found = Vec::new();
    for (at, e) in elements.iter().enumerate() {
        let Some(text) = e.text.as_deref().filter(|text| !text.trim().is_empty()) else {
            continue;
        };
        if !live(e) || area(e.visible) < 0.5 {
            continue;
        }
        let words: String = text.chars().take(48).collect();
        if !holds(e.visible, e.rect) {
            let scrolled = ancestors(elements, at).any(|up| {
                let clip = &elements[up];
                clip.clips
                    && (clip.scroll_axes[0] || clip.scroll_axes[1])
                    && !holds(clip.rect, e.rect)
            });
            if !scrolled {
                found.push(format!("{words:?} cut to {:?} of {:?}", e.visible, e.rect));
            }
        }
        if let Some([w, _]) = e.text_size {
            let room = e.rect[2] - e.inset[0] - e.inset[2];
            if !e.truncate && !e.wrap && w > room + 1. {
                found.push(format!("{words:?} {w:.1} wide in {room:.1}"));
            }
        }
    }
    found
}

/// Words cut short on purpose in the window as drawn, for the report.
fn shortened(elements: &[ElementInfo]) -> Vec<String> {
    elements
        .iter()
        .filter(|e| live(e) && e.text_cut && area(e.visible) > 0.5)
        .filter_map(|e| e.text.as_deref())
        .map(|text| text.chars().take(40).collect())
        .collect()
}

fn keyed(elements: &[ElementInfo], key: &str) -> Option<usize> {
    elements
        .iter()
        .position(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn analytics_pane(rt: &Runtime<App>) -> u64 {
    rt.state
        .shown_panes(rt.state.windows.first_id())
        .into_iter()
        .find(|(_, component)| *component == Component::Analytics)
        .expect("Analytics is shown")
        .0
}

/// A table with no matching runs has a button in place of its totals.
fn totals(elements: &[ElementInfo], table: usize) -> Option<usize> {
    keyed(elements, "runs-totals").filter(|&at| elements[at].parent == Some(table))
}

/// The card of the dialog, picker or popover open over the pane, if any.
fn layer(elements: &[ElementInfo], pane: u64) -> Option<(&'static str, usize)> {
    use crate::dialog::run_detail::TITLE_KEY;
    [
        ("filter picker", "analytics-runs-filter-panel".to_owned()),
        ("figures popover", "analytics-runs-about-panel".to_owned()),
        ("calendar", "analytics-range-panel".to_owned()),
        (
            "Show runs",
            crate::panes::analytics::explore::show_runs_key(pane),
        ),
    ]
    .into_iter()
    .find_map(|(what, key)| Some((what, keyed(elements, &key)?)))
    .or_else(|| {
        let title = keyed(elements, TITLE_KEY)?;
        let dialog = ancestors(elements, title).find(|&up| elements[up].role == "dialog")?;
        Some(("detail", dialog))
    })
}

/// The parts of one state's window measured for the report, each with
/// where it is drawn: x, y, width and height.
fn parts(rt: &Runtime<App>) -> Vec<(String, [f32; 4])> {
    let elements = rt.elements();
    let pane = analytics_pane(rt);
    let mut found = Vec::new();
    let mut put = |what: &str, at: Option<usize>| {
        if let Some(at) = at {
            found.push((what.to_owned(), elements[at].rect));
        }
    };
    let analytics = |part: &str| format!("analytics-{pane}-{part}");
    put("pane", keyed(&elements, &crate::holder::pane_key(pane)));
    put("title line", keyed(&elements, &analytics("header")));
    put("first tab", keyed(&elements, &analytics("tab-0")));
    put("last tab", keyed(&elements, &analytics("tab-5")));
    put("date button", keyed(&elements, &analytics("range")));
    let groups = alfonso_core::analytics::runs::filters::GROUPS;
    let filter = |group| crate::panes::analytics::runs_filters::button_key(pane, group);
    put("first filter", keyed(&elements, &filter(groups[0])));
    put("last filter", keyed(&elements, &filter(groups[5])));
    put(
        "usage control",
        keyed(&elements, &crate::panes::analytics::runs::about_key(pane)),
    );
    let table = keyed(&elements, &crate::panes::analytics::runs::table_key(pane));
    put("table", table);
    if let Some(table) = table {
        let children: Vec<usize> = (0..elements.len())
            .filter(|&at| !elements[at].exiting && elements[at].parent == Some(table))
            .collect();
        put("column headings", children.first().copied());
        put("totals", totals(&elements, table));
    }
    let s = &rt.state;
    let first_row = crate::source::runs_tab::window(s, s.windows.first_id())
        .and_then(|runs| runs.listing())
        .and_then(|listing| listing.rows().next())
        .map(|row| crate::panes::analytics::runs::run_key(pane, &row.key));
    if let Some(key) = first_row {
        put(
            "first row",
            keyed(&elements, &key).or_else(|| keyed(&elements, &format!("{key}-row"))),
        );
    }
    if let Some((what, at)) = layer(&elements, pane) {
        put(what, Some(at));
    }
    put("key bar", keyed(&elements, "status-keys"));
    found
}

/// Draws each `RUNS_STATES` scene at all three window sizes. In every one, no words
/// are cut by anything but a list they scroll in, none run wider than their box
/// unless cut short on purpose, the window's key bar stands whole at its foot, and
/// where the list shows, its fixed totals stand whole inside the pane. Prints each
/// state's measured parts, and the words cut short on purpose.
#[test]
fn every_runs_state_keeps_its_words_whole_and_its_footer_in_sight() {
    let mut broken = Vec::new();
    for (drawing, scene) in RUNS_STATES {
        for size in SIZES {
            let rt = nothing_touches::scene(scene, size, None);
            let elements = rt.elements();
            let window = [0., 0., size.0, size.1];
            for line in cut(&elements) {
                broken.push(format!("{drawing} at {size:?}: {line}"));
            }
            let bar = keyed(&elements, "status-keys").map(|at| &elements[at]);
            if !bar.is_some_and(|bar| holds(window, bar.rect) && holds(bar.visible, bar.rect)) {
                broken.push(format!("{drawing} at {size:?}: the key bar is not whole"));
            }
            let pane = analytics_pane(&rt);
            let pane_rect = keyed(&elements, &crate::holder::pane_key(pane))
                .map(|at| elements[at].rect)
                .expect("the pane is drawn");
            let table = keyed(&elements, &crate::panes::analytics::runs::table_key(pane));
            if drawing == "none" {
                let table = table.expect("the headings stay above the empty result");
                assert!(totals(&elements, table).is_none());
                let clear = crate::panes::analytics::runs::clear_filters_key(pane);
                let button = &elements[keyed(&elements, &clear).expect("Clear filters is drawn")];
                assert!(holds(pane_rect, button.rect) && holds(button.visible, button.rect));
            } else if let Some(table) = table {
                let whole = totals(&elements, table)
                    .map(|at| &elements[at])
                    .is_some_and(|t| {
                        holds(pane_rect, t.rect)
                            && holds(window, t.rect)
                            && holds(t.visible, t.rect)
                    });
                if !whole {
                    broken.push(format!("{drawing} at {size:?}: the totals are not whole"));
                }
            }
            println!("runs-state\t{drawing}\t{}x{}", size.0, size.1);
            for (what, [x, y, w, h]) in parts(&rt) {
                println!("  part\t{what}\t{x:.1}\t{y:.1}\t{w:.1}\t{h:.1}");
            }
            for words in shortened(&elements) {
                println!("  shortened\t{words}");
            }
        }
    }
    assert!(
        broken.is_empty(),
        "{} places cut or hide what the drawings show whole:\n{}",
        broken.len(),
        broken.join("\n")
    );
}
