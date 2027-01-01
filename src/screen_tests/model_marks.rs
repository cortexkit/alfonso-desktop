use std::time::Instant;

use alfonso_core::wire::model_names::{KEEP_FOR, ModelName, Names, RETRY_AFTER};
use rune::Runtime;

use super::{App, pane_cells, rect_of, window_of};
use crate::chat::scenes::{self, ModelLine};

fn text_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .and_then(|e| e.text)
}

pub(super) fn wait_for_words(rt: &mut Runtime<App>, expected: &str) {
    for _ in 0..20 {
        rt.frame(1. / 60.);
        if text_of(rt, "model-words").as_deref() == Some(expected) {
            return;
        }
    }
    assert_eq!(text_of(rt, "model-words").as_deref(), Some(expected));
}

#[test]
fn a_mark_does_not_raise_the_line_and_long_words_leave_send_in_place() {
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| scenes::model_line(s, ModelLine::Long));
    let long = "LongContextMultispectralObservatoryCalibrationAndSurveyFamily".repeat(3);
    wait_for_words(&mut rt, &format!("{long} · xhigh"));
    let line = rect_of(&rt, "model").unwrap();
    let mark = rect_of(&rt, "model-mark").unwrap();
    let elements = rt.elements();
    let at = |key| {
        elements
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap()
    };
    let provider = at("model-provider");
    let words = at("model-words");
    let send = rect_of(&rt, "send").unwrap();
    assert_eq!(provider.rect[0] - (mark[0] + mark[2]), 6.);
    assert!(
        !provider.text_cut && provider.visible == provider.rect,
        "the provider name must stay whole"
    );
    assert_eq!(words.rect[3], 16., "the model name must stay on one line");
    assert!(
        words.truncate && words.text_cut,
        "the long model name must end in an ellipsis"
    );
    assert!(
        line[0] + line[2] <= send[0],
        "the long line must leave room for Send"
    );
    assert!(!rt.accessibility_json().to_string().contains("model-mark"));

    rt.update(|s, _| {
        let id = s.windows.first().focus.clone();
        s.data.details.by_agent.remove(&id);
        s.model
            .agents
            .iter_mut()
            .find(|a| a.id == id)
            .unwrap()
            .model = "short-model".into();
    });
    wait_for_words(&mut rt, "Short Model");
    assert!(rect_of(&rt, "model-mark").is_none());
    assert_eq!(rect_of(&rt, "model").unwrap()[3], line[3]);
    assert_eq!(rect_of(&rt, "send").unwrap(), send);
}

const ID: &str = "openai/gpt-6.1-sol";

fn answer(name: &str) -> Names {
    Names::from([(
        ID.into(),
        Some(ModelName {
            name: name.into(),
            provider: None,
            variant: None,
        }),
    )])
}

fn reply(rt: &mut Runtime<App>, now: Instant, result: Result<Names, String>) {
    rt.update(|s, _| {
        let ids = vec![ID.to_owned()];
        assert_eq!(s.data.begin_model_names(&ids, now).as_ref(), Some(&ids));
        s.data.finish_model_names(result, now);
    });
    rt.frame(1. / 60.);
}

#[test]
fn identical_model_names_replies_build_no_pane() {
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| scenes::model_line(s, ModelLine::Formed));
    wait_for_words(&mut rt, "GPT-6.1 Sol · xhigh");
    let first = Instant::now();
    let names = answer("Catalog Sol");
    reply(&mut rt, first, Ok(names.clone()));
    wait_for_words(&mut rt, "Catalog Sol · xhigh");

    for frame in 1..=20 {
        let (built, cells) = pane_cells::panes_built(&mut rt, |rt| {
            reply(rt, first + KEEP_FOR * frame, Ok(names.clone()));
        });
        assert!(
            built.is_empty(),
            "identical names reply rebuilt panes: {built:?}"
        );
        assert!(
            cells.is_empty(),
            "identical names reply wrote cells: {cells:?}"
        );
    }
    let expired = first + KEEP_FOR * 21;
    let (built, cells) = pane_cells::panes_built(&mut rt, |rt| {
        reply(rt, expired, Err("catalog unavailable".into()));
    });
    assert!(
        built.is_empty(),
        "a failed refresh rebuilt panes: {built:?}"
    );
    assert!(cells.is_empty(), "a failed refresh wrote cells: {cells:?}");
    assert_eq!(
        text_of(&rt, "model-words").as_deref(),
        Some("Catalog Sol · xhigh")
    );
}

#[test]
fn only_an_answer_replaces_a_name_after_it_expires() {
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| scenes::model_line(s, ModelLine::Formed));
    wait_for_words(&mut rt, "GPT-6.1 Sol · xhigh");
    let first = Instant::now();
    reply(&mut rt, first, Ok(answer("Catalog Sol")));
    wait_for_words(&mut rt, "Catalog Sol · xhigh");

    let expired = first + KEEP_FOR;
    reply(&mut rt, expired, Err("catalog unavailable".into()));
    assert_eq!(
        text_of(&rt, "model-words").as_deref(),
        Some("Catalog Sol · xhigh")
    );
    reply(&mut rt, expired + RETRY_AFTER, Ok(Names::new()));
    assert_eq!(
        text_of(&rt, "model-words").as_deref(),
        Some("Catalog Sol · xhigh")
    );

    let unnamed = expired + RETRY_AFTER * 2;
    reply(&mut rt, unnamed, Ok(Names::from([(ID.into(), None)])));
    wait_for_words(&mut rt, "GPT-6.1 Sol · xhigh");
    reply(&mut rt, unnamed + KEEP_FOR, Ok(answer("Catalog Sol again")));
    wait_for_words(&mut rt, "Catalog Sol again · xhigh");
}

/// A provider's name once kept its width, and where it was long, as a
/// gateway's own can be, the microphone stood on the line. It goes where the
/// model would have no letters left, and nothing of the line ever reaches the
/// controls at its right.
#[test]
fn a_long_provider_name_leaves_the_room_to_the_model() {
    const LONG: &str = "workshop-gateway-for-the-garden";
    for (wide, provider, shown) in [
        (420., "anthropic", true),
        // No pane gets narrower than this.
        (300., "anthropic", true),
        (600., LONG, true),
        (300., LONG, false),
    ] {
        let at = format!("{provider} at {wide}");
        let mut rt = window_of((1200., 700.));
        rt.update(|s, _| {
            scenes::model_line(s, ModelLine::Named);
            scenes::pane_at(s, wide);
            let mut details = s.data.details.by_agent.values_mut();
            let held = details.find_map(|one| one.head.as_mut()).unwrap();
            held.1.provider = provider.into();
        });
        super::settle(&mut rt, 12);
        let named = rect_of(&rt, "model-provider");
        assert_eq!(named.is_some(), shown, "{at}");
        let words = rect_of(&rt, "model-words").unwrap();
        if let Some(named) = named {
            assert!(named[0] + named[2] <= words[0], "{at}: {named:?} {words:?}");
        }
        assert!(words[2] > 20., "{at}: {words:?}");
        let controls = rect_of(&rt, "composer-gap").unwrap();
        assert!(
            words[0] + words[2] <= controls[0],
            "{at}: {words:?} {controls:?}"
        );
    }
}
