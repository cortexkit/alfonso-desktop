use std::collections::BTreeSet;

use rune::ElementInfo;

use super::{
    App, Armed, Runtime, Value, approval_view, number, opened, rect_of, settle, window_of,
};
use crate::dialog::SURFACE;
use crate::panes::ask_dialog::{calm_card_samples, calm_card_scenes};
use crate::test_support::touches::{shows, text_box};

#[test]
fn calm_cards_replay_windows_keep_words_and_number_keys_in_reach() {
    let cards = calm_card_samples::samples(std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/cerebellum-calm-cards-v1-pretag/served"
    )));
    let longest = cards
        .iter()
        .filter_map(|(name, card)| Some((name, card["prompt"].as_str()?.chars().count())))
        .max_by_key(|&(_, count)| count)
        .expect("a longest recorded prompt")
        .0;
    let cases = cards
        .iter()
        .filter(|(name, _)| {
            name.starts_with("websites-") || name.starts_with("your-chrome-") || *name == longest
        })
        .collect::<Vec<_>>();
    assert_eq!(
        cases.len(),
        17,
        "ten multi-site, six Chrome, and the longest prompt"
    );
    let mut failures = Vec::new();
    for (name, filed) in cases {
        for size in [(1100., 760.), (1440., 900.)] {
            failures.extend(
                check(name, filed, size)
                    .into_iter()
                    .map(|issue| format!("{name} {}x{}: {issue}", size.0, size.1)),
            );
        }
    }
    assert!(failures.is_empty(), "{}\n", failures.join("\n"));
}

fn check(name: &str, filed: &Value, size: (f32, f32)) -> BTreeSet<String> {
    let options = filed["options"].as_array().unwrap();
    let mut rt = window_of(size);
    rt.update(|s, _| {
        s.windows.first_mut().gate.look_only();
        calm_card_scenes::show(s, name, filed);
    });
    until(&mut rt, "the approval sheet", |rt| {
        rect_of(rt, "approval-body").is_some()
    });
    if options.iter().any(|o| o["group"] == "danger") {
        number(&mut rt, "z");
        until(&mut rt, "the unfolded answers", |rt| opened(rt).danger_open);
    }

    let mut expected = vec![
        (
            Some("approval-prompt".to_owned()),
            filed["title"].as_str().unwrap(),
        ),
        (
            Some("approval-body".to_owned()),
            filed["prompt"].as_str().unwrap(),
        ),
    ];
    for fact in filed["facts"].as_array().into_iter().flatten() {
        expected.extend(["label", "value"].map(|field| (None, fact[field].as_str().unwrap())));
    }
    for (i, option) in options.iter().enumerate() {
        expected.push((
            Some(format!("ask-option-{i}-label")),
            option["local_label"]
                .as_str()
                .or_else(|| option["label"].as_str())
                .unwrap(),
        ));
        if let Some(detail) = option["detail"].as_str() {
            expected.push((Some(format!("ask-option-{i}-detail")), detail));
        }
    }

    let mut faults = BTreeSet::new();
    if let (Some([_, top, _, high]), Some([_, body, _, _])) = (
        rect_of(&rt, "approval-prompt"),
        rect_of(&rt, "approval-body"),
    ) && body < top + high
    {
        faults.insert("the prompt is not below the headline".into());
    }
    let target = filed["target"]["label"].as_str().unwrap();
    let mut seen = BTreeSet::new();
    let mut answers = BTreeSet::new();
    // Sample overlapping positions so a line on a viewport edge also has a
    // chance to be seen whole. Stop at the scroll limit of the card itself.
    for _ in 0..40 {
        let all = rt.elements();
        let surface = all
            .iter()
            .find(|e| e.key.as_deref() == Some(SURFACE) && shows(e))
            .unwrap();
        let card = format!("{}/", surface.path);
        let under = |key| {
            all.iter()
                .find(|e| e.path.starts_with(&card) && e.key.as_deref() == Some(key) && shows(e))
                .map(|e| format!("{}/", e.path))
        };
        let facts = under("approval-facts");
        let question = under("approval-question");
        for e in all.iter().filter(|e| e.path.starts_with(&card) && shows(e)) {
            if let Some(box_) = text_box(e) {
                // In these cards the target is already in the headline or in a Sites row.
                if e.text.as_deref() == Some(target)
                    && question
                        .as_ref()
                        .is_some_and(|path| e.path.starts_with(path))
                {
                    faults.insert(format!("repeated target caption: {target:?}"));
                }
                if e.text_cut || !inside(box_, e.rect) || !across(box_, surface.rect) {
                    faults.insert(format!("cut text {:?}: {box_:?} in {:?}", e.text, e.rect));
                }
                if inside(box_, e.visible) {
                    seen.extend(
                        expected
                            .iter()
                            .enumerate()
                            .filter(|(_, (key, text))| {
                                e.text.as_deref() == Some(text)
                                    && match key {
                                        Some(key) => e.key.as_deref() == Some(key.as_str()),
                                        None => facts
                                            .as_ref()
                                            .is_some_and(|path| e.path.starts_with(path)),
                                    }
                            })
                            .map(|(i, _)| i),
                    );
                }
            }
        }
        answers.extend((0..options.len()).filter(|&i| {
            let key = format!("option-{}", i + 1);
            all.iter()
                .any(|e| e.key.as_deref() == Some(key.as_str()) && shows(e) && whole(e))
        }));
        if !wheel(&mut rt) {
            break;
        }
    }
    for (i, (key, text)) in expected.iter().enumerate() {
        if !seen.contains(&i) {
            faults.insert(format!("never visible whole: {key:?} {text:?}"));
        }
    }

    let order = [false, true].into_iter().flat_map(|danger| {
        options
            .iter()
            .enumerate()
            .filter(move |(_, option)| (option["group"] == "danger") == danger)
    });
    for (place, (index, option)) in order.enumerate() {
        if !answers.contains(&index) {
            faults.insert(format!("answer never in sight: {}", option["id"]));
        }
        let digit = (place + 1).to_string();
        number(&mut rt, &digit);
        if opened(&rt).armed.map(|(armed, _)| armed) != Some(Armed::Option(index)) {
            faults.insert(format!("key {digit} did not ready {}", option["id"]));
        }
    }
    faults
}

fn across([x, _, w, _]: [f32; 4], [left, _, width, _]: [f32; 4]) -> bool {
    x >= left - 0.75 && x + w <= left + width + 0.75
}

fn inside(rect: [f32; 4], clip: [f32; 4]) -> bool {
    across(rect, clip) && rect[1] >= clip[1] - 0.75 && rect[1] + rect[3] <= clip[1] + clip[3] + 0.75
}

fn whole(e: &ElementInfo) -> bool {
    inside(e.rect, e.visible)
}

fn wheel(rt: &mut Runtime<App>) -> bool {
    let key = approval_view::CARD;
    let [x, y, w, h] = rect_of(rt, key).expect("the approval card's scroll viewport");
    let offset = |rt: &Runtime<App>| rt.scroll_offset_f64(key).expect("the card scrolls").1;
    let before = offset(rt);
    rt.wheel(x + w / 2., y + h / 2., -(h / 4.).clamp(16., 96.));
    settle(rt, 3);
    offset(rt) > before
}

fn until(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..20 {
        if ready(rt) {
            return;
        }
        rt.frame(0.);
    }
    assert!(ready(rt), "the window never showed {what}");
}
