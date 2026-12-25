//! Each review state, drawn by its named scene at three window sizes: the scene is
//! registered, the dialog stands whole in the window with its foot in sight, and no
//! words are cut except by a list they scroll in. Prints each state's measured
//! dialog, foot and controls for comparison with reference pictures, which aren't
//! in this repository.

use rune::{ElementInfo, Runtime};

use super::*;
use crate::panes::catalog::review_scenes::{SIZES, STATES};

fn live(e: &ElementInfo) -> bool {
    !e.exiting && e.opacity > 0.05 && e.layer_opacity > 0.05 && e.rect[2] > 0. && e.rect[3] > 0.
}

/// Whether `outer` holds `inner`, give or take half a point.
fn holds(outer: [f32; 4], inner: [f32; 4]) -> bool {
    let [ox, oy, ow, oh] = outer;
    let [x, y, w, h] = inner;
    x >= ox - 0.5 && y >= oy - 0.5 && x + w <= ox + ow + 0.5 && y + h <= oy + oh + 0.5
}

/// Words drawn only in part: cut by something that clips without
/// scrolling, or wider than their own box without being cut short on
/// purpose.
fn cut(elements: &[ElementInfo]) -> Vec<String> {
    let ancestors =
        |at: usize| std::iter::successors(elements[at].parent, |&up| elements[up].parent);
    let mut found = Vec::new();
    for (at, e) in elements.iter().enumerate() {
        let Some(text) = e.text.as_deref().filter(|text| !text.trim().is_empty()) else {
            continue;
        };
        let [_, _, vw, vh] = e.visible;
        if !live(e) || vw * vh < 0.5 || !e.path.contains(crate::dialog::SURFACE) {
            continue;
        }
        let words: String = text.chars().take(48).collect();
        if !holds(e.visible, e.rect) {
            let scrolled = ancestors(at).any(|up| {
                let clip = &elements[up];
                clip.clips && (clip.scroll_axes[0] || clip.scroll_axes[1])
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

/// Every review state's scene draws whole at every size.
#[test]
fn every_review_state_draws_whole_at_its_sizes() {
    let registered: Vec<&str> = crate::scene_table::picture_scenes()
        .iter()
        .map(|(name, _)| *name)
        .collect();
    let mut broken = Vec::new();
    for (state, scene) in STATES {
        assert!(
            registered.contains(&scene),
            "{state}: {scene} isn't registered"
        );
        for size in SIZES {
            let rt: Runtime<App> = crate::screen_tests::nothing_touches::scene(scene, size, None);
            assert!(reviewing(&rt), "{state} at {size:?}: no review");
            let elements = rt.elements();
            let window = [0., 0., size.0, size.1];
            let keyed = |key: &str| {
                elements
                    .iter()
                    .find(|e| live(e) && e.key.as_deref() == Some(key))
            };
            let card = keyed(crate::dialog::SURFACE).expect("the dialog is drawn");
            if !holds(window, card.rect) {
                broken.push(format!("{state} at {size:?}: the dialog leaves the window"));
            }
            let foot = keyed(crate::dialog::FOOT);
            if !foot.is_some_and(|foot| holds(window, foot.rect) && holds(foot.visible, foot.rect))
            {
                broken.push(format!("{state} at {size:?}: the foot isn't whole"));
            }
            for line in cut(&elements) {
                broken.push(format!("{state} at {size:?}: {line}"));
            }
            println!("review-state\t{state}\t{scene}\t{}x{}", size.0, size.1);
            for e in elements.iter().filter(|e| {
                live(e)
                    && e.path.contains(crate::dialog::SURFACE)
                    && (e.focusable || e.key.as_deref() == Some(crate::dialog::FOOT))
            }) {
                let [x, y, w, h] = e.rect;
                println!(
                    "  part\t{}\t{x:.1}\t{y:.1}\t{w:.1}\t{h:.1}",
                    e.key.as_deref().unwrap_or(e.role)
                );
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
