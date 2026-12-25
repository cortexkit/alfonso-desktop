//! Checks for the question's shared family list and bundled Source Serif 4.

use rune::{ElementInfo, Family};

use crate::screen_tests::{settle, window_of};
use crate::views::Component;

fn serif_list() -> &'static str {
    let Family::Named(list) = super::SERIF else {
        panic!("the question's family is a CSS family list");
    };
    list
}

fn expected_family() -> &'static [&'static str] {
    if cfg!(target_os = "macos") {
        // A Mac has New York only under a private name, unless somebody
        // installed Apple's download of it.
        &["New York", "Iowan Old Style"]
    } else {
        &["Source Serif 4"]
    }
}

fn family_of(el: &ElementInfo) -> Option<String> {
    el.text_style.as_ref().and_then(|s| s.family.clone())
}

#[test]
fn one_constant_serves_every_question_surface_and_embeds_only_off_macos() {
    // Neither surface keeps a private list of its own: both read `fonts::SERIF`.
    for (name, source) in [
        ("panes/asks.rs", include_str!("../panes/asks.rs")),
        ("chat/draw.rs", include_str!("../chat/draw.rs")),
        (
            "panes/ask_dialog.rs",
            include_str!("../panes/ask_dialog.rs"),
        ),
    ] {
        assert!(
            !source.contains("const SERIF"),
            "{name} must not declare its own question serif constant"
        );
        assert!(
            source.contains("use crate::fonts::SERIF;"),
            "{name} must take the question's serif from crate::fonts"
        );
    }

    assert_eq!(super::EMBEDS_SERIF, cfg!(any(windows, target_os = "linux")));
    assert_eq!(super::EMBEDS_SERIF, !cfg!(target_os = "macos"));

    #[cfg(target_os = "macos")]
    {
        assert!(serif_list().starts_with("New York,"));
        assert!(!serif_list().contains("Source Serif 4"));
    }
    #[cfg(not(target_os = "macos"))]
    {
        assert!(serif_list().starts_with("Source Serif 4, "));
        for fallback in ["New York", "Georgia", "Noto Serif", "DejaVu Serif"] {
            assert!(
                serif_list().contains(fallback),
                "system fallback {fallback} follows Source Serif 4"
            );
        }
    }
}

#[test]
fn questions_in_asks_pane_chat_and_dialog_measure_in_the_expected_family() {
    super::register_question_serif();
    let expected = expected_family();

    // The Asks pane's open ask card.
    let mut asks_rt = window_of((1280., 800.));
    let agent = crate::rail::order(&asks_rt.state.model, None)[0].id.clone();
    let asks_question = asks_rt.state.model.open_asks(Some(&agent))[0].q.clone();
    asks_rt.update(move |s, _| s.show_pane_alone(agent, Component::Asks));
    settle(&mut asks_rt, 4);
    let asks_element = asks_rt
        .elements()
        .into_iter()
        .find(|el| {
            !el.exiting
                && el.text.as_deref() == Some(asks_question.as_str())
                && el
                    .text_style
                    .as_ref()
                    .is_some_and(|s| (s.size - 14.).abs() < 0.01)
        })
        .unwrap_or_else(|| panic!("Asks pane draws its question {asks_question:?}"));
    let family = family_of(&asks_element);
    assert!(
        expected.contains(&family.as_deref().unwrap()),
        "Asks pane question family: {family:?}"
    );

    // The open ask card in the chat.
    let sample = crate::chat::sample::named("asks").expect("the sample asks chat reads");
    let card = sample
        .items
        .into_iter()
        .find_map(|item| match item {
            crate::chat::items::Item::Ask(card) if card.open == Some(true) && !card.stub => {
                Some(card)
            }
            _ => None,
        })
        .expect("the sample asks chat has an open question card");
    let chat_question = card.question.clone();
    let agent = crate::rail::order(&asks_rt.state.model, None)[0].id.clone();
    let mut chat_rt = window_of((1280., 800.));
    chat_rt.update(move |s, _| {
        s.show_alone(agent.clone());
        s.put_chat(
            &agent,
            crate::chat::pane::Chat::new(
                vec![crate::chat::items::Item::Ask(card)],
                false,
                String::new(),
                crate::chat::levels::Level::Activity,
            ),
        );
    });
    settle(&mut chat_rt, 4);
    let chat_element = chat_rt
        .elements()
        .into_iter()
        .find(|el| !el.exiting && el.text.as_deref() == Some(chat_question.as_str()))
        .unwrap_or_else(|| panic!("chat draws its question card {chat_question:?}"));
    let family = family_of(&chat_element);
    assert!(
        expected.contains(&family.as_deref().unwrap()),
        "chat ask card question family: {family:?}"
    );

    // The question at the top of the ask dialog.
    let mut dialog_rt = window_of((1280., 800.));
    dialog_rt.update(|s, _| crate::ask_scene(s, crate::AskScene::Plain));
    settle(&mut dialog_rt, 3);
    let dialog_element = dialog_rt
        .elements()
        .into_iter()
        .find(|el| {
            !el.exiting && el.key.as_deref() == Some("ask-prompt") && el.text_style.is_some()
        })
        .expect("the ask dialog draws its question");
    let family = family_of(&dialog_element);
    assert!(
        expected.contains(&family.as_deref().unwrap()),
        "ask dialog question family: {family:?}"
    );
}

#[test]
#[cfg(any(windows, target_os = "linux"))]
fn registered_source_serif_4_itself_draws_every_test_letter_and_mark() {
    super::register_question_serif();
    let mut ts = rune::text::TextSystem::new(&[], ("Inter", "ui-monospace"));
    let _ = ts.follow_full_faces();

    // Letters across the European Latin, Greek and Cyrillic alphabets, plus
    // punctuation, currency, arrows, math and fractions Source Serif 4 holds.
    // `resolved_family_of` names the font of the shaped glyph run itself, so a
    // character that fell through to any other font fails the assertion.
    const LETTERS: &str = concat!(
        "éèêëàâäçîïôöùûüÿæœñãõçßẞ",
        "åÅøØæÆðÐþÞäöüÄÖÜ",
        "ąćęłńóśźżĄĆĘŁŃÓŚŹŻ",
        "čďěňřšťůžČĎĚŇŘŠŤŮŽ",
        "őűŐŰășțĂȘȚ",
        "āčēģīķļņšūžĀČĒĢĪĶĻŅŠŪŽąęėįųĄĘĖĮŲ",
        "ċġħżĊĠĦŻçğıİöşüƏə",
        "αβγδεζηθικλμνξοπρστυφχψωΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡΣΤΥΦΧΨΩ",
        "άέήίόύώϊϋΐΰς",
        "абвгдеёжзийклмнопрстуфхцчшщъыьэюя",
        "АБВГДЕЁЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯ",
        "іїєґІЇЄҐўЎђјљњћџЂЈЉЊЋЏ",
        "—–―‘’‚“”„‹›«»•…†‡‰′″№™€£¥©®§±×÷−≠≤≥→←↑↓↗↖↘↙⅓⅔½",
    );

    let mut checked = 0usize;
    for ch in LETTERS.chars() {
        if ch == ' ' {
            continue;
        }
        for weight in [400., 600.] {
            let text = ch.to_string();
            let layout = ts.layout_rich(
                &text,
                &[],
                rune::TextStyle::new(15., weight).family(Family::Named("Source Serif 4")),
                1.0,
                None,
            );
            let family = rune::text::resolved_family_of(&rune::text::TextLayout::Single(layout));
            assert_eq!(
                family.as_deref(),
                Some("Source Serif 4"),
                "U+{:04X} ({ch}) at weight {weight} must come from the registered Source Serif 4",
                ch as u32
            );
            checked += 1;
        }
    }
    assert!(
        checked > 600,
        "the letter list was exercised ({checked} checks)"
    );
}
