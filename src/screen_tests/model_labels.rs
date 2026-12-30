//! A model whose name another in routing's list shares shows its provider,
//! and a model billed by the token says so, wherever a model is picked or
//! confirmed: the hire form's Model field, and the import's review. Drawn from the picture scenes, whose routing lists are synthetic
//! replies in the live shape, at the three reference sizes. Nothing sends.

use rune::{ElementInfo, Runtime};

use super::buttons::scene;
use crate::state::App;

const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];
const PLATFORM_PAID: &str = "OpenAI Platform \u{b7} Pay per token";

fn live(rt: &Runtime<App>) -> Vec<ElementInfo> {
    rt.elements()
        .into_iter()
        .filter(|element| !element.exiting)
        .collect()
}

/// The one element whose drawn words are `words`.
fn text(rt: &Runtime<App>, words: &str) -> Option<ElementInfo> {
    let mut found: Vec<_> = live(rt)
        .into_iter()
        .filter(|element| element.text.as_deref() == Some(words))
        .collect();
    assert!(found.len() <= 1, "{words:?} is drawn {} times", found.len());
    found.pop()
}

/// The control a screen reader calls `label`, starting with those words.
fn labelled(rt: &Runtime<App>, label: &str) -> ElementInfo {
    live(rt)
        .into_iter()
        .find(|element| {
            element
                .label
                .as_deref()
                .is_some_and(|said| said.starts_with(label))
        })
        .unwrap_or_else(|| panic!("no control said as {label:?}"))
}

/// Draws frames until `words` are drawn, failing after two seconds.
fn until_drawn(rt: &mut Runtime<App>, words: &str) -> ElementInfo {
    for _ in 0..120 {
        if let Some(found) = text(rt, words) {
            return found;
        }
        rt.frame(1. / 60.);
    }
    panic!("timed out waiting for {words:?}")
}

fn within(inner: [f32; 4], outer: [f32; 4]) -> bool {
    inner[0] >= outer[0] - 0.5
        && inner[1] >= outer[1] - 0.5
        && inner[0] + inner[2] <= outer[0] + outer[2] + 0.5
        && inner[1] + inner[3] <= outer[1] + outer[3] + 0.5
}

#[test]
fn the_hire_forms_picked_model_keeps_its_provider_and_billing_whole_beside_the_harness() {
    for size in SIZES {
        let mut rt = scene("hire-form-models-labelled-picked", size);
        let detail = until_drawn(&mut rt, PLATFORM_PAID);
        assert!(!detail.text_cut, "{size:?}: the billing is never cut short");
        let field = labelled(&rt, "Model, ");
        assert_eq!(
            field.label.as_deref(),
            Some("Model, GPT-6 Luna, No effort chosen, OpenAI Platform, Pay per token"),
            "{size:?}: a screen reader hears the name and the detail once, in the field's label"
        );
        assert!(
            within(detail.rect, field.rect),
            "{size:?}: the detail {:?} sits in the field {:?}",
            detail.rect,
            field.rect
        );
        let harness = labelled(&rt, "Harness, ");
        assert!(
            harness.rect[0] + harness.rect[2] <= field.rect[0],
            "{size:?}: the Harness field {:?} ends before the Model field {:?}",
            harness.rect,
            field.rect
        );

        // The plan's GPT-6 Luna names only its provider: no billing is
        // guessed for it.
        let mut rt = scene("hire-form-models-labelled", size);
        until_drawn(&mut rt, "OpenAI");
        assert_eq!(
            labelled(&rt, "Model, ").label.as_deref(),
            Some("Model, GPT-6 Luna, No effort chosen, OpenAI")
        );
        assert!(text(&rt, PLATFORM_PAID).is_none());
    }
}

#[test]
fn the_import_review_keeps_each_models_provider_and_billing_whole() {
    for size in SIZES {
        let mut rt = scene("import049-review-labelled", size);
        for (detail, title) in [
            (PLATFORM_PAID, "Stripe webhooks rewrite"),
            (
                "Anthropic Platform \u{b7} Pay per token",
                "Load test for the ledger",
            ),
        ] {
            let drawn = until_drawn(&mut rt, detail);
            assert!(!drawn.text_cut, "{size:?}: {detail:?} is whole");
            let title = text(&rt, title).expect("the chat's title");
            assert!(
                title.rect[0] + title.rect[2] <= drawn.rect[0],
                "{size:?}: {detail:?} at {:?} stays clear of the title at {:?}",
                drawn.rect,
                title.rect
            );
        }
    }
}
