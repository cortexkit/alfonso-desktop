use serde_json::{Value, json};

use super::reads::{Link, Place};
use super::*;
use crate::wire::usage_speed::{Reply, reply};
use std::time::Instant;

/// One window, made up to the shape of the recorded samples, for numbers
/// they don't have.
fn window(ms: u64, covered: u64, models: &[(&str, &str, f64)]) -> Value {
    let speed: f64 = models.iter().map(|(_, _, speed)| speed).sum();
    let mut window = json!({
        "window_ms": ms, "covered_ms": covered, "steps": 84, "steps_without_output": 0,
        "output_tokens": 1, "input_tokens": 9_100_000, "cached_input_tokens": 8_900_000,
        "models": models.iter().map(|(provider, model, speed)| json!({
            "provider": provider, "model": model, "steps": 1, "output_tokens": 1,
            "tokens_per_second": speed,
        })).collect::<Vec<_>>(),
    });
    if covered > 0 {
        window["tokens_per_second"] = json!(speed);
    }
    window
}

fn answer(edit: impl FnOnce(&mut Value), models: &[(&str, &str, f64)]) -> Reply {
    let mut body = json!({"as_of_ms": 1, "live": true, "windows":
        Span::ALL.map(|span| window(span.window_ms(), span.window_ms(), models))});
    edit(&mut body);
    reply(&serde_json::to_vec(&json!({ "result": body })).unwrap()).unwrap()
}

/// What each computer answered, or None for one with no connection.
fn reads(answers: Vec<(Place, &str, Option<Reply>)>) -> Reads {
    let mut reads = Reads::default();
    reads.follow(
        answers
            .iter()
            .map(|(place, name, answer)| Computer {
                place: place.clone(),
                name: (!name.is_empty()).then(|| (*name).to_owned()),
                link: if answer.is_some() {
                    Link::Up(1)
                } else {
                    Link::Down
                },
            })
            .collect(),
    );
    let now = Instant::now();
    for ask in reads.begin(now, |_| Some(reads::EVERY)) {
        let (_, _, answer) = answers
            .iter()
            .find(|(place, ..)| *place == ask.place)
            .unwrap();
        reads.finish(&ask, Ok(answer.clone().unwrap()), now);
    }
    reads
}

fn mini() -> Place {
    Place::Paired("mini".into())
}

fn averages(reads: &Reads) -> Averages {
    match view(reads) {
        View::Averages(averages) => *averages,
        other => panic!("{other:?}"),
    }
}

fn values(averages: &Averages) -> [String; 3] {
    averages.averages.clone().map(|average| {
        let mut words = average.line.value;
        if let Some(so_far) = average.so_far {
            words = format!("{words} {so_far}");
        }
        words
    })
}

const OPUS: (&str, &str, f64) = ("anthropic", "claude-opus-5-6", 900.);

#[test]
fn a_speed_is_written_in_the_form_its_size_calls_for() {
    for (speed, words) in [
        (0., "0"),
        (0.02, "0"),
        (0.3, "0.3"),
        (4.2, "4.2"),
        (9.94, "9.9"),
        (9.96, "10"),
        (87.4, "87"),
        (637.2, "637"),
        (999.6, "1,000"),
        (1357., "1,357"),
        (12_345.6, "12,346"),
    ] {
        assert_eq!(number(speed), words, "{speed}");
    }
}

#[test]
fn every_computer_that_answers_is_added_up() {
    let held = reads(vec![
        (Place::Here, "Studio", Some(answer(|_| {}, &[OPUS]))),
        (
            mini(),
            "Mac mini",
            Some(answer(|_| {}, &[("openai", "gpt-6.2-sol", 457.)])),
        ),
    ]);
    let shown = averages(&held);
    assert_eq!(values(&shown), ["1,357 tok/s"; 3].map(str::to_owned));
    assert_eq!(shown.without, None);
    assert_eq!(
        shown.averages[1].line.spoken,
        "Last 5 minutes: 1,357 tokens per second"
    );
    let rows = details(&held, Span::Minute, &Names::new()).rows;
    assert_eq!(
        rows[0].value,
        "Studio\u{a0}900 \u{b7} Mac\u{a0}mini\u{a0}457"
    );
    assert_eq!(rows[0].spoken, "Computers: Studio 900 \u{b7} Mac mini 457");
    assert_eq!(rows[1].value, "168");
    assert_eq!(rows[2].value, "18.2M tokens, 98% from the cache");
}

#[test]
fn right_after_a_start_the_least_covered_time_is_said() {
    let covered = |minute: u64, hour: u64| {
        answer(
            |body| {
                body["windows"][0] = window(60_000, minute, &[OPUS]);
                body["windows"][2] = window(3_600_000, hour, &[OPUS]);
            },
            &[OPUS],
        )
    };
    let held = reads(vec![
        (Place::Here, "", Some(covered(42_900, 24 * 60_000 + 59_000))),
        (mini(), "", Some(covered(60_000, 3_600_000))),
    ]);
    assert_eq!(
        values(&averages(&held)),
        [
            "1,800 tok/s 42 s so far",
            "1,800 tok/s",
            "1,800 tok/s 24 min so far"
        ]
        .map(str::to_owned)
    );
    let held = reads(vec![(Place::Here, "", Some(covered(0, 0)))]);
    let shown = averages(&held);
    assert_eq!(values(&shown)[0], "not yet");
    assert_eq!(shown.averages[0].line.spoken, "Last minute: not yet");
}

#[test]
fn a_computer_that_gives_no_speed_is_named_and_left_out() {
    let live = || Some(answer(|_| {}, &[OPUS]));
    let stopped = || Some(answer(|body| body["live"] = json!(false), &[OPUS]));
    let one = averages(&reads(vec![
        (Place::Here, "", live()),
        (mini(), "Mac mini", None),
    ]));
    assert_eq!(values(&one)[0], "900 tok/s");
    assert_eq!(
        one.without.unwrap().words,
        "Without Mac mini, which doesn\u{2019}t answer right now."
    );
    let two = averages(&reads(vec![
        (Place::Here, "", stopped()),
        (mini(), "Mac mini", None),
        (Place::Paired("shed".into()), "Shed", live()),
    ]))
    .without
    .unwrap();
    assert_eq!(
        two.words,
        "Without 2 computers that don\u{2019}t answer right now."
    );
    assert_eq!(two.names.as_deref(), Some("this computer, Mac mini"));
    let none = reads(vec![(Place::Here, "", None), (mini(), "", None)]);
    assert_eq!(
        view(&none),
        View::Notice("Spending Tracker can\u{2019}t be reached right now.".into())
    );
    assert_eq!(view(&Reads::default()), View::Reading);
}

#[test]
fn nothing_written_is_zero_and_lists_no_model() {
    let held = reads(vec![(
        Place::Here,
        "",
        Some(answer(|_| {}, &[("anthropic", "claude-opus-5-6", 0.)])),
    )]);
    assert_eq!(values(&averages(&held))[0], "0 tok/s");
    let details = details(&held, Span::Minute, &Names::new());
    assert!(details.models.is_empty() && details.count == 0);
    assert_eq!(details.more(0), None);
    // One computer needs no line of its own.
    let labels: Vec<_> = details.rows.iter().map(|row| row.label.as_str()).collect();
    assert_eq!(labels, [ANSWERS, INPUT]);
}

#[test]
fn models_with_one_shown_name_are_one_row_and_the_fastest_is_first() {
    let held = reads(vec![
        (
            Place::Here,
            "",
            Some(answer(
                |_| {},
                &[
                    ("openai", "gpt-6.2-sol", 300.),
                    ("anthropic", "claude-opus-5-6", 200.),
                    ("anthropic-platform", "claude-opus-5-6", 50.),
                ],
            )),
        ),
        (
            mini(),
            "",
            Some(answer(|_| {}, &[("anthropic", "claude-opus-5-6", 150.)])),
        ),
    ]);
    let rows = |names: &Names| -> Vec<(String, String, u8)> {
        details(&held, Span::Hour, names)
            .models
            .into_iter()
            .map(|row| (row.line.label, row.line.value, row.hundredths))
            .collect()
    };
    let row = |name: &str, value: &str, share| (name.to_owned(), value.to_owned(), share);
    assert_eq!(
        rows(&Names::new()),
        [
            row("Claude Opus 5.6", "400 tok/s", 57),
            row("GPT-6.2 Sol", "300 tok/s", 43),
        ]
    );
    // A model shown by another name is a row of its own, also when only the
    // way it is paid for differs.
    let named = |name: &str| {
        Some(crate::wire::model_names::ModelName {
            name: name.into(),
            provider: None,
            variant: None,
        })
    };
    let names = Names::from([(
        "anthropic-platform/claude-opus-5-6".to_owned(),
        named("Opus 5.6 API"),
    )]);
    assert_eq!(rows(&names).len(), 3);
    assert_eq!(rows(&names)[2], row("Opus 5.6 API", "50 tok/s", 7));
}

#[test]
fn a_list_is_cut_at_eight_or_where_the_room_ends_and_the_rest_is_summed() {
    let models: Vec<_> = (0..12)
        .map(|at| ("example", format!("model-{at}"), f64::from(120 - at * 10)))
        .collect();
    let models: Vec<_> = models
        .iter()
        .map(|(provider, model, speed)| (*provider, model.as_str(), *speed))
        .collect();
    let held = reads(vec![(Place::Here, "", Some(answer(|_| {}, &models)))]);
    let details = details(&held, Span::Minute, &Names::new());
    assert_eq!((details.models.len(), details.count), (8, 12));
    let more = details.more(8).unwrap();
    assert_eq!(
        (more.label.as_str(), more.value.as_str()),
        ("4 more models", "100 tok/s")
    );
    assert_eq!(details.more(3).unwrap().label, "9 more models");
    assert_eq!(details.more(12), None);

    assert_eq!(models_that_fit(12, 20), Some(8));
    assert_eq!(models_that_fit(12, 4), Some(3));
    assert_eq!(models_that_fit(3, 3), Some(3));
    assert_eq!(models_that_fit(3, 2), Some(1), "the rest needs a line too");
    assert_eq!(models_that_fit(3, 1), None);
    assert_eq!(models_that_fit(0, 0), Some(0));
}

#[test]
fn a_count_a_computer_leaves_out_is_not_drawn_as_zero() {
    let without = |member: &'static str| {
        reads(vec![(
            Place::Here,
            "",
            Some(answer(
                |body| {
                    body["windows"][0].as_object_mut().unwrap().remove(member);
                    body["windows"][0]["steps_without_output"] = json!(1);
                },
                &[OPUS],
            )),
        )])
    };
    let rows = |reads: &Reads| {
        details(reads, Span::Minute, &Names::new())
            .rows
            .into_iter()
            .map(|row| row.value)
            .collect::<Vec<_>>()
    };
    let answers = "84, 1 without a count";
    assert_eq!(rows(&without("input_tokens")), [answers]);
    assert_eq!(
        rows(&without("cached_input_tokens")),
        [answers, "9.1M tokens"]
    );
    assert_eq!(rows(&without("steps")).len(), 1);
}

#[test]
fn the_choice_of_a_window_stops_at_its_ends() {
    assert_eq!(step(Span::Minute, -1), Span::Minute);
    assert_eq!(step(Span::Minute, 1), Span::FiveMinutes);
    assert_eq!(step(Span::Hour, 1), Span::Hour);
}

/// Each figure is the one its sample gives, whatever that is.
#[test]
fn the_recorded_samples_show_as_they_say() {
    let read = |bytes: &str| reply(bytes.as_bytes()).unwrap();
    let busy = read(fixture!("usage-speed-v1/reply-busy-hour.json"));
    let held = reads(vec![(Place::Here, "", Some(busy.clone()))]);
    let shown = averages(&held);
    for (at, span) in Span::ALL.into_iter().enumerate() {
        let window = busy.window(span).unwrap();
        assert_eq!(
            shown.averages[at].line.value,
            speed(window.tokens_per_second.unwrap())
        );
        assert_eq!(shown.averages[at].so_far, None);
        // The sample gives one model at two service levels: one row.
        let names: std::collections::BTreeSet<_> =
            window.models.iter().map(|model| &model.model).collect();
        assert!(names.len() < window.models.len());
        assert_eq!(details(&held, span, &Names::new()).count, names.len());
    }

    let quiet = read(fixture!("usage-speed-v1/reply-quiet-minute.json"));
    let held = reads(vec![(Place::Here, "", Some(quiet))]);
    assert_eq!(values(&averages(&held))[0], "0 tok/s");
    assert_eq!(details(&held, Span::Minute, &Names::new()).count, 0);

    let started = read(fixture!("usage-speed-v1/reply-just-started.json"));
    let covered = started.window(Span::Hour).unwrap().covered_ms;
    let held = reads(vec![(Place::Here, "", Some(started))]);
    let shown = averages(&held);
    for average in shown.averages {
        assert_eq!(average.so_far, Some(so_far(covered)));
        assert_ne!(average.line.value, "not yet");
    }

    let stopped = read(fixture!("usage-speed-v1/reply-not-live.json"));
    let held = reads(vec![(Place::Here, "", Some(stopped))]);
    assert!(matches!(view(&held), View::Notice(_)));
    assert_eq!(
        details(&held, Span::Hour, &Names::new()),
        Details::default()
    );
}

#[test]
fn a_model_whose_speed_is_not_given_says_nothing_for_it() {
    let held = reads(vec![(
        Place::Here,
        "",
        Some(answer(
            |body| {
                let model = body["windows"][0]["models"][0].as_object_mut().unwrap();
                model.remove("tokens_per_second");
            },
            &[OPUS, ("openai", "gpt-6.2-sol", 20.)],
        )),
    )]);
    let models = details(&held, Span::Minute, &Names::new()).models;
    let shown: Vec<_> = models
        .iter()
        .map(|row| (row.line.value.as_str(), row.hundredths))
        .collect();
    assert_eq!(shown, [("20 tok/s", 100), ("", 0)]);
    assert_eq!(models[1].line.spoken, "Claude Opus 5.6");
}
