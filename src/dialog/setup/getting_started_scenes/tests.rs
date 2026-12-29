use super::SCENES;
use super::pages::{self, ORDER};
use crate::screen_tests::{settle, window_of};

/// The sizes the pages are looked at in: a usual window and a small one.
const SIZES: [(f32, f32); 2] = [(1280., 800.), (980., 640.)];

#[test]
fn every_page_has_a_scene_in_order() {
    let names: Vec<&str> = SCENES.iter().map(|(name, _)| *name).collect();
    let wanted: Vec<String> = ORDER
        .iter()
        .map(|key| format!("getting-started-{key}"))
        .collect();
    assert_eq!(names, wanted);
    for key in ORDER {
        assert!(
            *key == pages::WELCOME || *key == pages::INSTALLING || pages::page_of(key).is_some(),
            "no page for {key}"
        );
    }
}

#[test]
fn spending_explains_who_can_use_pay_per_use_keys() {
    let page = pages::page_of("money").expect("spending step");
    let option = page
        .parts
        .iter()
        .find_map(|part| match part {
            pages::Part::Opt(option) if option.name == "Allow pay-per-use keys" => Some(option),
            _ => None,
        })
        .expect("pay-per-use option");
    assert_eq!(
        option.body,
        "Fonsos can use these keys without asking each time."
    );
}

/// Each page draws its title, and every line of words on it stands whole
/// in the window at both sizes: nothing is cut off at an edge or hidden
/// under the foot.
#[test]
fn every_page_shows_all_its_words_at_both_sizes() {
    let mut failures = Vec::new();
    for size in SIZES {
        for (name, scene) in SCENES {
            let mut rt = window_of(size);
            rt.update(|s, _| scene(s));
            settle(&mut rt, 4);
            let key = name.trim_start_matches("getting-started-");
            let title = match key {
                pages::WELCOME => pages::WELCOME_TITLE,
                pages::INSTALLING => pages::INSTALLING_TITLE,
                _ => pages::page_of(key).unwrap().title,
            };
            let elements = rt.elements();
            if !elements
                .iter()
                .any(|el| !el.exiting && el.text.as_deref() == Some(title))
            {
                failures.push(format!("{name} at {size:?} doesn't show its title"));
            }
            // The install's parts list scrolls, as setup's does: only its
            // first rows are in sight.
            let list = crate::screen_tests::rect_of(&rt, "getting-started-parts");
            for el in &elements {
                if list.is_some_and(|[x, _, w, _]| el.rect[0] >= x && el.rect[0] < x + w) {
                    continue;
                }
                let Some(words) = el.text.as_deref().filter(|words| !words.is_empty()) else {
                    continue;
                };
                if el.exiting {
                    continue;
                }
                let [x, y, w, h] = el.rect;
                let [vx, vy, vw, vh] = el.visible;
                let whole = (x - vx).abs() < 0.5
                    && (y - vy).abs() < 0.5
                    && (w - vw).abs() < 0.5
                    && (h - vh).abs() < 0.5;
                if !(whole && x >= 0. && y >= 0. && x + w <= size.0 + 0.5 && y + h <= size.1 + 0.5)
                {
                    failures.push(format!(
                        "{name} at {size:?}: {words:?} is drawn at {:?} but seen at {:?}",
                        el.rect, el.visible
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A window no scene asked for a page never draws one.
#[test]
fn a_window_without_the_scene_draws_no_page() {
    let rt = window_of(SIZES[0]);
    assert!(rt.elements().iter().all(|el| {
        !el.key
            .as_deref()
            .is_some_and(|key| key.starts_with("getting-started"))
    }));
}
