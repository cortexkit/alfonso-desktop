use super::{Section, tests::view_with_danger};
use crate::{live::tests_approval, wire::consent};
use serde_json::Value;

#[path = "../../../../../../../src/panes/ask_dialog/calm_card_samples.rs"]
mod samples;

fn text<'a>(item: &'a Value, field: &str) -> &'a str {
    item[field]
        .as_str()
        .unwrap_or_else(|| panic!("missing {field}: {item}"))
}

fn desktop_label(option: &Value) -> &str {
    option["local_label"]
        .as_str()
        .unwrap_or_else(|| text(option, "label"))
}

#[test]
fn calm_cards_replay_filed_words_and_choices() {
    let mut samples = samples::samples(std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/cerebellum-calm-cards-v1-pretag/served"
    )));
    assert_eq!(samples.len(), 80);
    for (name, card) in &samples {
        // The 21 sites exceed the space in a single translation value.
        assert_eq!(
            card["words"].is_object(),
            name != "websites-too-many",
            "{name}"
        );
    }
    let email: serde_json::Map<String, Value> = serde_json::from_slice(fixture_bytes!(
        "cerebellum-calm-cards-v1-pretag/filed-email.json"
    ))
    .unwrap();
    assert_eq!(email.len(), 8);
    samples.extend(email);
    assert_eq!(samples.len(), 88);
    let mut failures = Vec::new();
    for (name, filed) in samples {
        let mut check = |ok: bool, issue: String| {
            if !ok {
                failures.push(format!("{name}: {issue}"));
            }
        };
        let listed = samples::listed(&name, &filed, 10_000);
        let (cards, more, skipped) = consent::page(listed.to_string().as_bytes()).unwrap();
        check(
            more.is_none() && skipped.is_empty() && cards.len() == 1,
            format!("list skipped {skipped:?}; read {} rows", cards.len()),
        );
        let [card] = cards.as_slice() else { continue };
        let title = text(&filed, "title");
        let prompt = text(&filed, "prompt");
        let target = text(&filed["target"], "label");
        let answers = filed["options"].as_array().unwrap();
        let expected = answers
            .iter()
            .map(|o| {
                (
                    text(o, "id"),
                    text(o, "effect"),
                    desktop_label(o),
                    o["detail"].as_str(),
                )
            })
            .collect::<Vec<_>>();
        let actual = card
            .options
            .iter()
            .map(|o| {
                (
                    o.id.as_str(),
                    o.effect.as_str(),
                    o.label.as_str(),
                    o.detail.as_deref(),
                )
            })
            .collect::<Vec<_>>();
        check(
            actual == expected,
            format!("read answers {actual:?}; expected {expected:?}"),
        );
        check(
            card.title == title && card.prompt == prompt && card.target.as_deref() == Some(target),
            format!(
                "read title, prompt, or target changed: {:?}, {:?}, {:?}",
                card.title, card.prompt, card.target
            ),
        );
        if filed["card_picks"].is_object() {
            let sections = filed["card_picks"]["sections"].as_array().unwrap();
            check(
                matches!(&card.picks, Some(Ok(p)) if p.sections.len() == sections.len()
                && p.sections.iter().zip(sections).all(|(shown, recorded)| {
                    let options = recorded["options"].as_array().unwrap();
                    shown.label == text(recorded, "label") && shown.options.len() == options.len()
                        && shown.options.iter().zip(options).all(|(shown, recorded)| {
                            shown.id == text(recorded, "id") && shown.label == text(recorded, "label")
                                && shown.detail.as_deref() == recorded["detail"].as_str()
                        })
                })),
                format!("picks not read whole: {:?}", card.picks),
            );
        }
        if filed["transient_preview"].is_object() {
            check(
                matches!(&card.transient_preview, Some(Ok(p)) if p.label == text(&filed["transient_preview"], "label")),
                format!("preview marker not read: {:?}", card.transient_preview),
            );
        }

        let ask = tests_approval(card);
        let sheet = view_with_danger(
            card,
            &ask,
            &super::Folds {
                details: Some(true),
                ..Default::default()
            },
            10_000,
            &|_| 1,
            true,
        );
        check(
            !sheet
                .sections
                .iter()
                .any(|s| matches!(s, Section::Unreadable(_))),
            "sheet says it could not read the card".into(),
        );
        if title.ends_with('?') {
            let body = sheet.question.body.or(sheet.question.extra);
            // If both ask, the prompt is the question; showing both asks twice.
            let (headline, running) = if prompt.ends_with('?') {
                (prompt, None)
            } else {
                (title, Some(prompt))
            };
            check(
                sheet.question.prompt == headline && body == running,
                format!(
                    "headline {:?}, running text {body:?}; expected {headline:?} and {running:?}",
                    sheet.question.prompt
                ),
            );
        }
        let facts = sheet
            .details
            .iter()
            .flat_map(|d| d.in_sight.iter().chain(&d.facts))
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect::<Vec<_>>();
        let expected_facts = filed["facts"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|f| (text(f, "label"), text(f, "value")))
            .collect::<Vec<_>>();
        check(
            facts.len() == expected_facts.len()
                && expected_facts
                    .iter()
                    .all(|fact| facts.iter().filter(|row| *row == fact).count() == 1),
            format!("facts {facts:?}; expected each of {expected_facts:?} once"),
        );

        let shown_target = sheet
            .question
            .target
            .as_ref()
            .map(|(label, _)| label.as_ref());
        let shown_name = target.strip_prefix("https://").unwrap_or(target);
        let in_headline = sheet.question.prompt.contains(shown_name);
        // A labelled fact can name the same identity as the headline. Only
        // the separate target caption is redundant; filed prose stays whole.
        let in_fact = expected_facts.iter().any(|(_, value)| *value == target);
        let caption = (!in_headline && !in_fact).then_some(target);
        check(
            shown_target == caption,
            format!(
                "target {target:?} under headline {:?}: caption {shown_target:?}, expected {caption:?}",
                sheet.question.prompt
            ),
        );

        // Each answer needs its own detail, even if another answer says the
        // same thing. Opening the danger fold exposes the remaining answers.
        for (danger, shown) in [
            (false, &sheet.foot.ordinary[..]),
            (
                true,
                sheet.foot.danger.as_ref().map_or(&[][..], |d| &d.choices),
            ),
        ] {
            let expected = answers
                .iter()
                .enumerate()
                .filter(|(_, o)| (o["group"] == "danger") == danger)
                .map(|(i, o)| (i, desktop_label(o), o["detail"].as_str()))
                .collect::<Vec<_>>();
            let actual = shown
                .iter()
                .map(|o| (o.index, o.label.as_ref(), o.option.detail.as_deref()))
                .collect::<Vec<_>>();
            check(
                actual == expected,
                format!("shown answers (danger: {danger}) {actual:?}; expected {expected:?}"),
            );
        }
    }
    assert!(failures.is_empty(), "{}\n", failures.join("\n"));
}

fn browser_card() -> consent::Card {
    let reply: Value =
        serde_json::from_slice(fixture_bytes!("consent-phone-v1/other-list-pending.json")).unwrap();
    let mut card = consent::card(&reply["result"]["records"][2]).unwrap();
    card.facts.clear();
    card.prompt = "It can read the page.".into();
    card
}

#[test]
fn calm_cards_replay_hides_the_caption_only_for_an_exact_visible_fact() {
    let mut card = browser_card();
    card.title = "Allow it to read here?".into();
    for (name, value, open, shows_caption) in [
        ("Site", "example.com", false, false),
        ("Site", "example.com and others", false, true),
        ("Version", "1.2.3", false, true),
        ("Version", "1.2.3", true, false),
        ("Command", "test\tcommand", false, true),
    ] {
        let target = if value == "example.com and others" {
            "example.com"
        } else {
            value
        };
        card.target = Some(target.into());
        card.facts = vec![(name.into(), value.into())];
        let ask = tests_approval(&card);
        let folds = super::Folds {
            details: Some(open),
            ..Default::default()
        };
        let sheet = view_with_danger(&card, &ask, &folds, 10_000, &|_| 1, false);
        let caption = sheet
            .question
            .target
            .as_ref()
            .map(|(label, _)| label.as_ref());
        assert_eq!(
            caption,
            shows_caption.then_some(target),
            "{name}: {value:?}, Details open: {open}"
        );
        let details = sheet.details.unwrap();
        assert_eq!(details.in_sight.iter().chain(&details.facts).count(), 1);
    }
}

#[test]
fn calm_cards_replay_does_not_hide_unmentioned_address_parts() {
    let mut card = browser_card();
    for (target, headline_name, shows_caption) in [
        ("https://example.com", "example.com", false),
        ("https://example.com/", "example.com", false),
        ("https://example.com", "shop.example.com", true),
        ("https://example.com", "example.com.evil.test", true),
        ("http://example.com", "example.com", true),
        ("http://example.com", "http://example.com", false),
        ("ftp://example.com", "example.com", true),
        ("https://example.com:8443", "example.com", true),
        ("https://example.com:8443", "example.com:8443", false),
        ("https://example.com/inbox", "example.com", true),
        ("https://example.com/inbox", "example.com/inbox", false),
        ("https://example.com", "http://example.com", true),
    ] {
        card.title = format!("Allow access to {headline_name}?");
        card.target = Some(target.into());
        let ask = tests_approval(&card);
        let sheet = view_with_danger(&card, &ask, &Default::default(), 10_000, &|_| 1, false);
        let caption = sheet
            .question
            .target
            .as_ref()
            .map(|(label, _)| label.as_ref());
        assert_eq!(
            caption,
            shows_caption.then_some(target),
            "target {target:?}, headline {:?}",
            card.title
        );
    }
}
