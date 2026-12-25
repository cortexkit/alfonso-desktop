//! Window tests of the model picker's two columns: the keys that move
//! through them, the bounds that stay put while they narrow, the lines that
//! never shrink however many models there are, and the catalog names they
//! read.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use alfonso_core::gate::Gate;
use alfonso_core::panes::model_dialog::Options;
use alfonso_core::wire::Op;
use alfonso_core::wire::model_names::{ModelName, Names};
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::{Dialog, FOOT, SURFACE, agent_scenes, model};
use crate::screen_tests::{click, rect_of, settle, window_of};
use crate::state::App;

/// The three window sizes the tests use.
const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];

type Asked = Rc<RefCell<Vec<Op>>>;

/// Routing's reply listing `models`, each `(provider, billing, model)`.
fn reply<'a>(models: impl IntoIterator<Item = (&'a str, &'a str, String)>) -> Value {
    let models: Vec<Value> = models
        .into_iter()
        .map(|(provider, billing, model)| {
            json!({"provider": provider, "model": model, "billing": billing,
                "variants": ["low", "medium", "high"], "default_variant": "high",
                "service_tiers": ["standard", "fast"], "pin_only": false})
        })
        .collect();
    json!({"result": {"catalog_version": "41", "runner_module": "thalamus-harness",
        "models": models}})
}

/// The first `count` plan models of a list of `count` models, after the
/// model in use.
fn plan_models(count: usize) -> Value {
    reply(
        std::iter::once(("openai", "subscription", "gpt-5.5".to_owned())).chain(
            (1..count).map(|n| ("openrouter", "subscription", format!("vendor/model-{n:03}"))),
        ),
    )
}

/// A window `size` points big with the model picker open over routing's reply
/// `choices`, for an Alfonso on openai/gpt-5.5 at High and Standard, with the
/// sample's catalog names. Its input gate is settled as a person's is; any
/// request but routing's list fails the test.
fn picker(size: (f32, f32), choices: Value) -> (Runtime<App>, String, Asked) {
    let mut rt = window_of(size);
    let asked: Asked = Rc::default();
    let record = asked.clone();
    rt.update(move |s, _| {
        let id = agent_scenes::agent(s, true);
        *s.windows.first_mut().focus = id.clone();
        s.show_alone(id.clone());
        if let Some((_, selection)) = s
            .data
            .details
            .by_agent
            .get_mut(&id)
            .and_then(|read| read.head.as_mut())
        {
            selection.provider = "openai".into();
            selection.model = "gpt-5.5".into();
            selection.variant = Some("high".into());
            selection.service_tier = Some("standard".into());
        }
        *s.data.model_names = agent_scenes::sample_names();
        s.data.agent_dialogs.calls = Some(Box::new(move |op, _| {
            record.borrow_mut().push(op);
            assert_eq!(op, Op::RoutingHeadChoices, "only routing's list is read");
            Ok(serde_json::to_vec(&choices).unwrap())
        }));
    });
    settle(&mut rt, 3);
    let id = rt.state.windows.first().focus.clone();
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    rt.update(|s, tx| model::open(s, &id, tx));
    settle(&mut rt, 4);
    (rt, id, asked)
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

fn find(rt: &Runtime<App>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("missing element {key}"))
}

fn press_on(rt: &mut Runtime<App>, key: &str) {
    click(rt, find(rt, key).rect);
    settle(rt, 3);
}

/// The line under Service level says what the picked level means. It stands
/// under that control, clear of the effort beside it, and changes with the
/// pick; a level this build doesn't know has no line.
#[test]
fn the_service_level_explains_itself_under_its_own_control() {
    let words = [
        (
            "standard",
            Some("The usual speed and price. Always the default."),
        ),
        ("ultrafast", Some("The fastest replies at a higher price.")),
        (
            "flex",
            Some("Pay less. Replies may take longer to start or finish."),
        ),
        (
            "priority",
            Some("Pay more to go ahead of standard requests when the service is busy."),
        ),
        (
            "spot",
            Some("Pay less. The service may refuse the request or stop it mid-reply."),
        ),
        ("overnight", None),
    ];
    // A model offers a few levels at a time, in the order the picker gives
    // them.
    let offered = [
        ["standard", "priority", "flex"],
        ["standard", "ultrafast", "spot"],
        ["standard", "overnight", "flex"],
    ];
    for (size, levels) in SIZES
        .into_iter()
        .flat_map(|size| offered.map(|levels| (size, levels)))
    {
        let mut choices = plan_models(1);
        choices["result"]["models"][0]["service_tiers"] = json!(levels);
        let (mut rt, _, _) = picker(size, choices);
        let effort = find(&rt, "model-effort").rect;
        let area = find(&rt, model::OPTIONS).rect;
        for level in levels {
            let at = match &*rt.state.windows.first().dialog {
                Some(Dialog::Model(opened)) => opened
                    .panel
                    .picker
                    .options(Options::Speed)
                    .and_then(|(options, _)| options.iter().position(|one| one == level))
                    .unwrap_or_else(|| panic!("{level} isn't offered")),
                _ => panic!("the picker closed"),
            };
            let expected = words.iter().find(|(one, _)| *one == level).unwrap().1;
            let control = find(&rt, &format!("model-speed-{at}")).rect;
            press_on(&mut rt, &format!("model-speed-{at}"));
            let note = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some("model-level-note") && !e.exiting);
            assert_eq!(
                note.as_ref().and_then(|note| note.text.as_deref()),
                expected,
                "{level}"
            );
            // Long enough for a hint to open under the resting pointer.
            settle(&mut rt, 120);
            assert_eq!(rt.help_tooltip(), None, "{level}: said twice");
            assert!(control[1] >= area[1] + 8., "{level}: clear of the edge");
            let Some(note) = note else { continue };
            assert!(
                note.rect[0] > effort[0] + effort[2],
                "{level}: under Effort"
            );
            assert!(note.rect[1] >= control[1] + control[3], "{level}");
            assert!(
                note.rect[1] + note.rect[3] <= find(&rt, FOOT).rect[1] + 0.5
                    && note.rect[0] + note.rect[2] <= area[0] + area[2] + 0.5,
                "{size:?} {level}: the line fits"
            );
        }
    }
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .and_then(|e| e.key)
}

fn picked(rt: &Runtime<App>) -> Option<(String, String)> {
    match &*rt.state.windows.first().dialog {
        Some(Dialog::Model(opened)) => opened
            .panel
            .picker
            .selection()
            .map(|to| (to.provider, to.model)),
        _ => None,
    }
}

/// The lines of the list of models drawn in sight: their keys and boxes,
/// top to bottom.
fn lines_in_sight(rt: &Runtime<App>) -> Vec<(String, [f32; 4])> {
    let list = find(rt, model::LIST).rect;
    let mut lines: Vec<(String, [f32; 4])> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| {
            let key = e.key?;
            (key.starts_with("model-choice-") || key.starts_with("model-group-"))
                .then_some((key, e.rect))
        })
        .filter(|(_, [_, y, _, h])| *y >= list[1] - 0.5 && y + h <= list[1] + list[3] + 0.5)
        .collect();
    lines.sort_by(|a, b| a.1[1].total_cmp(&b.1[1]));
    lines
}

/// The boxes that never move while the picker narrows: the dialog, the
/// columns, the effort and speed, and the foot.
fn fixed(rt: &Runtime<App>) -> [[f32; 4]; 4] {
    [SURFACE, model::COLUMNS, model::OPTIONS, FOOT].map(|key| find(rt, key).rect)
}

#[test]
fn switching_harness_on_the_same_runner_replaces_both_model_and_choices() {
    use alfonso_core::wire::residence;
    let mut rt = window_of((1280., 800.));
    let seen = Rc::new(RefCell::new(Vec::new()));
    let requests = seen.clone();
    rt.update(move |s, tx| {
        let id = agent_scenes::agent(s, true);
        *s.windows.first_mut().focus = id.clone();
        s.show_alone(id.clone());
        let details = s.data.details.by_agent.get_mut(&id).unwrap();
        details.runner_harness = Some("opencode2".into());
        details.head.as_mut().unwrap().1.model = "gpt-5.5".into();
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            assert_eq!(op, Op::RoutingHeadChoices);
            assert_eq!(params["runner_module"], "thalamus-harness");
            let harness = params["harness"].as_str().unwrap();
            requests.borrow_mut().push(harness.to_owned());
            let choices = match harness {
                "opencode2" => plan_models(52),
                "antigravity" => {
                    reply((0..5).map(|i| ("google", "subscription", format!("neon-{i}"))))
                }
                other => panic!("wrong harness {other}"),
            };
            Ok(serde_json::to_vec(&choices).unwrap())
        }));
        model::open(s, &id, tx);
    });
    settle(&mut rt, 4);
    let id = rt.state.windows.first().focus.clone();
    assert_eq!(picked(&rt), Some(("openai".into(), "gpt-5.5".into())));
    rt.update(|s, tx| {
        s.close_dialog(crate::state::FIRST);
        let mut dest = s.data.details_of(&id).unwrap().clone();
        let moved = json!({"kind":"resync","cursor":"test:2","final":true,"agents":[{
            "agentId":id,"activity":"busy","residence":{"state":"active","harness":"antigravity","session":"new"}
        }]});
        s.data.apply_residences(residence::Update::Notice(residence::notice_for_tests(moved.to_string().as_bytes())));
        model::open(s, &id, tx);
        assert!(s.windows.first().dialog.is_none(), "previous model list reopened while waiting for the new head");
        assert!(s.data.chat_model_inputs(&id).0.is_none());
        dest.runner_harness = Some("antigravity".into());
        let choice = &mut dest.head.as_mut().unwrap().1;
        choice.provider = "google".into();
        choice.model = "neon-4".into();
        choice.variant = None;
        s.data.apply_agent_details(id.clone(), Ok((dest, vec![])));
        assert_eq!(s.data.chat_model_inputs(&id).0.unwrap().model, "neon-4");
        model::open(s, &id, tx);
    });
    settle(&mut rt, 4);
    assert_eq!(seen.borrow().as_slice(), ["opencode2", "antigravity"]);
    assert_eq!(picked(&rt), Some(("google".into(), "neon-4".into())));
    let ids = model::named_ids(&rt.state, crate::state::FIRST);
    assert_eq!(ids.len(), 5);
    assert!(ids.iter().all(|id| id.starts_with("google/")));
}

#[test]
fn every_line_is_34_points_and_the_picker_stays_the_same_size_for_5_11_or_120_models() {
    let mut boxes = Vec::new();
    for count in [5, 11, 120] {
        let (rt, _, _) = picker((1280., 800.), plan_models(count));
        let lines = lines_in_sight(&rt);
        assert!(lines.len() >= count.min(9), "{count} models: {lines:?}");
        for (key, [_, _, _, h]) in &lines {
            assert_eq!(*h, 34., "{count} models: {key} shrank or grew");
        }
        for pair in lines.windows(2) {
            assert_eq!(
                pair[1].1[1] - pair[0].1[1],
                34.,
                "{count} models: {} and {} are not one line apart",
                pair[0].0,
                pair[1].0
            );
        }
        assert_eq!(find(&rt, model::COLUMNS).rect[3], 348.);
        assert_eq!(find(&rt, model::PROVIDERS).rect[2], 182.);
        for line in rt.elements().into_iter().filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|key| key.starts_with("model-provider-"))
        }) {
            assert_eq!(line.rect[3], 34., "{count} models: a provider line");
        }
        boxes.push(fixed(&rt));
    }
    assert_eq!(boxes[0], boxes[1], "5 and 11 models");
    assert_eq!(boxes[1], boxes[2], "11 and 120 models");
}

#[test]
fn a_list_of_300_models_mounts_only_the_lines_near_sight() {
    let mounted = |rt: &Runtime<App>| {
        let surface = find(rt, SURFACE).path;
        let inside = format!("{surface}/");
        rt.elements()
            .into_iter()
            .filter(|e| !e.exiting && (e.path == surface || e.path.starts_with(&inside)))
            .count()
    };
    let (few, _, _) = picker((1280., 800.), plan_models(30));
    let (mut many, _, _) = picker((1280., 800.), plan_models(300));
    let (few, at_top) = (mounted(&few), mounted(&many));
    assert!(
        at_top <= 1_000 && at_top < 2 * few,
        "300 models mount {at_top} elements; 30 mount {few}"
    );
    // Scrolled to the end by the keyboard, the lines in sight still keep
    // their height and the count stays bounded.
    rt_focus(&mut many, model::LIST);
    for _ in 0..300 {
        many.key(KeyEvent {
            key: Key::Down,
            mods: Mods::default(),
        });
    }
    settle(&mut many, 4);
    assert_eq!(
        picked(&many),
        Some(("openrouter".into(), "vendor/model-299".into()))
    );
    assert!(mounted(&many) <= 1_000);
    assert!(lines_in_sight(&many).iter().all(|(_, rect)| rect[3] == 34.));
}

fn rt_focus(rt: &mut Runtime<App>, key: &'static str) {
    rt.update(move |_, tx| tx.focus(key, true));
    settle(rt, 2);
}

#[test]
fn the_paid_label_and_track_are_one_switch() {
    let (mut rt, _, asked) = picker((1728., 1080.), agent_scenes::sample_reply());
    let [x, y, w, h] = find(&rt, model::PAID).rect;
    let label = alfonso_core::panes::model_dialog::SHOW_PAID;
    let text = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some(label))
        .expect("the visible switch label")
        .rect;
    assert!(text[0] >= x && text[0] + text[2] <= x + w);
    let includes_paid =
        |rt: &Runtime<App>| rect_of(rt, &model::provider_key(Some("openrouter"))).is_some();
    assert!(!includes_paid(&rt));
    click(&mut rt, text);
    settle(&mut rt, 3);
    assert!(includes_paid(&rt));
    click(&mut rt, [x + w - 20., y, 16., h]);
    settle(&mut rt, 3);
    assert!(!includes_paid(&rt));
    rt_focus(&mut rt, model::PAID);
    press(&mut rt, Key::Text(" ".into()));
    assert!(includes_paid(&rt));
    assert_eq!(*asked.borrow(), [Op::RoutingHeadChoices]);
}

#[test]
fn searching_switching_and_choosing_a_provider_move_nothing_under_the_columns() {
    for size in SIZES {
        let (mut rt, _, asked) = picker(size, agent_scenes::sample_reply());
        let surface = find(&rt, SURFACE).rect;
        assert_eq!(surface[2], 720., "{size:?}: the drawing's width");
        assert!(
            surface[1] >= 0. && surface[1] + surface[3] <= size.1,
            "{size:?}: the whole dialog is in the window: {surface:?}"
        );
        let rest = fixed(&rt);
        rt.update(|_, tx| tx.focus(model::SEARCH, true));
        settle(&mut rt, 2);
        for text in ["g", "o", "o", "g"] {
            press(&mut rt, Key::Text(text.into()));
        }
        assert_eq!(fixed(&rt), rest, "{size:?}: a search");
        press_on(&mut rt, model::PAID);
        assert_eq!(fixed(&rt), rest, "{size:?}: the switch");
        press_on(&mut rt, &model::provider_key(Some("openrouter")));
        assert_eq!(fixed(&rt), rest, "{size:?}: one provider");
        assert!(lines_in_sight(&rt).iter().all(|(_, r)| r[3] == 34.));
        press(&mut rt, Key::Escape);
        press_on(&mut rt, model::PAID);
        rt.update(|_, tx| tx.focus(model::SEARCH, true));
        settle(&mut rt, 2);
        for text in "openrouter".chars() {
            press(&mut rt, Key::Text(text.to_string()));
        }
        assert!(rect_of(&rt, model::SHOW_PAID).is_some(), "{size:?}");
        assert_eq!(fixed(&rt), rest, "{size:?}: only paid models match");
        assert_eq!(*asked.borrow(), [Op::RoutingHeadChoices]);
    }
}

#[test]
fn tab_reaches_each_part_in_turn_and_the_arrows_stop_at_either_end() {
    let (mut rt, _, asked) = picker((1280., 800.), agent_scenes::sample_reply());
    assert_eq!(focused(&rt).as_deref(), Some(model::SEARCH));
    let mut order = Vec::new();
    for _ in 0..12 {
        press(&mut rt, Key::Tab);
        order.extend(focused(&rt));
    }
    let place = |key: &str| {
        order
            .iter()
            .position(|k| k == key)
            .unwrap_or_else(|| panic!("Tab never reached {key}: {order:?}"))
    };
    let parts = [
        model::PAID,
        model::PROVIDERS,
        model::LIST,
        "model-effort",
        "model-speed",
        "model-cancel",
    ];
    for pair in parts.windows(2) {
        assert!(place(pair[0]) < place(pair[1]), "{order:?}");
    }

    // The providers: Down from all providers to the first, and no further
    // than the last.
    rt.update(|_, tx| tx.focus(model::PROVIDERS, true));
    settle(&mut rt, 2);
    press(&mut rt, Key::Up);
    assert!(find(&rt, &model::provider_key(None)).label.is_some());
    press(&mut rt, Key::Down);
    assert_eq!(
        picked(&rt),
        Some(("anthropic".into(), "claude-opus-5-5".into())),
        "Anthropic's first model, in routing's order"
    );
    for _ in 0..6 {
        press(&mut rt, Key::Down);
    }
    assert!(picked(&rt).is_some_and(|(provider, _)| provider == "openai"));
    for _ in 0..6 {
        press(&mut rt, Key::Up);
    }
    assert_eq!(
        lines_in_sight(&rt)[0].0,
        "model-group-anthropic+Subscription"
    );

    // The models: Up stops at the first; Down moves the pick only.
    rt.update(|_, tx| tx.focus(model::LIST, true));
    settle(&mut rt, 2);
    for _ in 0..3 {
        press(&mut rt, Key::Up);
    }
    assert_eq!(
        picked(&rt),
        Some(("anthropic".into(), "claude-opus-5-5".into()))
    );
    for _ in 0..40 {
        press(&mut rt, Key::Down);
    }
    assert_eq!(
        picked(&rt),
        Some(("openai".into(), "gpt-5.5".into())),
        "the last model shown"
    );
    assert_eq!(*asked.borrow(), [Op::RoutingHeadChoices]);
}

#[test]
fn the_keyboard_s_tooltip_names_the_exact_model_inside_its_line_until_the_pointer_moves() {
    let (mut rt, _, _) = picker((1280., 800.), agent_scenes::sample_reply());
    assert_eq!(rt.help_tooltip(), None, "no tooltip before the arrows move");
    for _ in 0..3 {
        press(&mut rt, Key::Up);
    }
    let (picked_provider, picked_model) = picked(&rt).unwrap();
    let row = find(&rt, &model::choice_key(&picked_provider, &picked_model)).rect;
    let (words, tip) = rt
        .help_tooltip()
        .map(|(words, rect)| (words.to_owned(), rect))
        .expect("the arrows show the picked model's exact ids");
    assert_eq!(words, format!("{picked_provider} / {picked_model}"));
    assert!(
        tip[1] >= row[1] - 0.5 && tip[1] + tip[3] <= row[1] + row[3] + 0.5,
        "the tooltip {tip:?} stays inside its line {row:?}"
    );
    // The pointer moving over the columns hands the tooltip back to it.
    let columns = find(&rt, model::COLUMNS).rect;
    rt.pointer_move(columns[0] + 40., columns[1] + columns[3] - 20.);
    settle(&mut rt, 2);
    assert!(
        rt.help_tooltip()
            .is_none_or(|(words, _)| words != format!("{picked_provider} / {picked_model}")),
        "the keyboard's tooltip stayed under the pointer"
    );
}

#[test]
fn esc_empties_the_search_first_and_the_foot_says_so() {
    let (mut rt, _, _) = picker((1280., 800.), agent_scenes::sample_reply());
    let says = |rt: &Runtime<App>, words: &str| {
        rt.elements()
            .into_iter()
            .any(|e| !e.exiting && e.path.contains(FOOT) && e.text.as_deref() == Some(words))
    };
    assert!(says(&rt, "Close"));
    press(&mut rt, Key::Text("gem".into()));
    assert!(says(&rt, "Clear search"), "Esc empties the search now");
    press(&mut rt, Key::Escape);
    assert!(matches!(
        *rt.state.windows.first().dialog,
        Some(Dialog::Model(_))
    ));
    assert!(says(&rt, "Close"));
    assert_eq!(
        find(&rt, &model::provider_key(None)).label.as_deref(),
        Some("All providers, 10 models")
    );
    press(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
}

#[test]
fn a_press_held_while_the_list_changes_picks_nothing_that_stood_under_it() {
    let (mut rt, _, _) = picker((1280., 800.), agent_scenes::sample_reply());
    let [x, y, w, h] = find(&rt, &model::choice_key("openai", "gpt-5.4")).rect;
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    // A search hides the line while the press is held; another line may
    // now stand where it was.
    rt.update(|s, _| {
        if let Some(Dialog::Model(opened)) = &mut *s.windows.first_mut().dialog {
            opened.panel.picker.find("claude");
        }
    });
    settle(&mut rt, 2);
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert_eq!(
        picked(&rt),
        Some(("anthropic".into(), "claude-opus-5-5".into())),
        "the search's first model, not the line under the pointer"
    );
}

/// The catalog ids the open picker names come after everything else in
/// sight, are each asked once, and are not asked again once answered, with
/// a name or without one; a closed picker asks for none.
#[test]
fn the_picker_s_names_wait_behind_the_chat_s_and_are_asked_once() {
    let (mut rt, id, _) = picker((1280., 800.), plan_models(120));
    let window = rt.state.windows.first_id();
    let wanted = crate::source::model_name_reads::wanted(&rt.state, window);
    let chat = rt.state.windows.first().focus.clone();
    let (hosted, reader) = rt.state.data.chat_model_inputs(&chat);
    let chat_id = alfonso_core::panes::model_dialog::chat_model_id(
        hosted,
        reader,
        &rt.state.agent(&id).unwrap().model,
    )
    .unwrap();
    assert_eq!(wanted.first(), Some(&chat_id), "the chat's own name first");
    assert!(wanted.contains(&"openrouter/vendor/model-119".to_owned()));

    let now = Instant::now();
    rt.update(move |s, _| {
        *s.data.model_names = Names::new();
        let first = s.data.begin_model_names(&wanted, now).unwrap();
        assert_eq!(first.len(), 64, "one bounded batch");
        assert_eq!(first[0], chat_id);
        // Half answered with a name, half answered without one.
        let answered: Names = first
            .iter()
            .enumerate()
            .map(|(at, catalog)| {
                let name = (at % 2 == 0).then(|| ModelName {
                    name: format!("Named {at}"),
                    provider: None,
                    variant: None,
                });
                (catalog.clone(), name)
            })
            .collect();
        assert!(s.data.finish_model_names(Ok(answered), now));
        crate::dialog::model::names_changed(s);
        let second = s.data.begin_model_names(&wanted, now).unwrap();
        assert!(second.iter().all(|catalog| !first.contains(catalog)));
        let rest: Names = second
            .iter()
            .map(|catalog| (catalog.clone(), None))
            .collect();
        s.data.finish_model_names(Ok(rest), now);
        assert_eq!(
            s.data.begin_model_names(&wanted, now),
            None,
            "every id answered: nothing is asked again"
        );
    });
    settle(&mut rt, 2);
    assert!(
        rt.elements()
            .into_iter()
            .any(|e| e.text.as_deref() == Some("Named 2")),
        "the picker shows the names the catalog answered"
    );
    press(&mut rt, Key::Escape);
    let wanted = crate::source::model_name_reads::wanted(&rt.state, window);
    assert!(
        !wanted
            .iter()
            .any(|catalog| catalog.starts_with("openrouter/vendor/"))
    );
}

// ---- Pictures for crates/design-check

/// The pictures' scale: two pixels to a point.
const SCALE: f32 = 2.;

/// The states pictured, by the name its pictures go under, and the scene that
/// draws each.
const PICTURES: [(&str, &str); 5] = [
    ("all", "model-sample-all"),
    ("search", "model-sample-search"),
    ("paid", "model-sample-paid"),
    ("router", "model-sample-router"),
    ("only", "model-sample-only"),
];

/// The parts the comparison measures, by the names used in the reference
/// measurements, in window points: the dialog and its head, the search and the
/// switch, the columns, each provider's line and each line of models wholly in
/// sight, top to bottom, the effort and the speed, the foot and its buttons,
/// and an empty list's words and button.
fn measured(rt: &Runtime<App>) -> Vec<(String, [f32; 4], bool)> {
    let elements: Vec<ElementInfo> = rt.elements().into_iter().filter(|e| !e.exiting).collect();
    let keyed = |key: &str| {
        elements
            .iter()
            .find(|e| e.key.as_deref() == Some(key))
            .map(|e| e.rect)
    };
    let worded = |words: &str| {
        elements
            .iter()
            .find(|e| e.text.as_deref() == Some(words))
            .map(|e| e.rect)
    };
    let mut parts: Vec<(String, Option<[f32; 4]>, bool)> = vec![
        ("dialog".into(), keyed(SURFACE), false),
        ("title".into(), worded("Model for Clio"), true),
        (
            "subtitle".into(),
            worded(alfonso_core::panes::model_dialog::SUBTITLE),
            true,
        ),
        ("close".into(), keyed(super::CLOSE_BUTTON), false),
        ("search".into(), keyed(model::FIELD), false),
        ("switch".into(), keyed(model::PAID), false),
        ("columns".into(), keyed(model::COLUMNS), false),
        ("providers".into(), keyed(model::PROVIDERS), false),
        ("models".into(), keyed(model::LIST), false),
        ("options".into(), keyed(model::OPTIONS), false),
        ("foot".into(), keyed(FOOT), false),
        ("cancel".into(), keyed(model::CANCEL), false),
        ("change".into(), keyed(model::CHANGE), false),
    ];
    let mut providers: Vec<[f32; 4]> = elements
        .iter()
        .filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|key| key.starts_with("model-provider-"))
        })
        .map(|e| e.rect)
        .collect();
    providers.sort_by(|a, b| a[1].total_cmp(&b[1]));
    parts.extend(
        providers
            .into_iter()
            .enumerate()
            .map(|(at, rect)| (format!("provider-{at}"), Some(rect), false)),
    );
    // A group's line measures as its heading, which stands in from the list's
    // sides.
    let heading = |line: &str| {
        let path = elements
            .iter()
            .find(|e| e.key.as_deref() == Some(line))?
            .path
            .clone();
        elements
            .iter()
            .find(|e| {
                e.key.as_deref() == Some(model::HEADING) && e.path.starts_with(&format!("{path}/"))
            })
            .map(|e| e.rect)
    };
    parts.extend(
        lines_in_sight(rt)
            .into_iter()
            .enumerate()
            .map(|(at, (key, rect))| (format!("line-{at}"), heading(&key).or(Some(rect)), false)),
    );
    parts.push(("effort".into(), keyed("model-effort"), false));
    parts.push(("speed".into(), keyed("model-speed"), false));
    parts.push((
        "empty-title".into(),
        worded(alfonso_core::panes::model_dialog::ONLY_PAID_MATCH),
        true,
    ));
    parts.push(("empty-action".into(), keyed(model::SHOW_PAID), false));
    // A part this state doesn't draw is left out, so the comparison reports it
    // missing beside the reference's.
    parts
        .into_iter()
        .filter_map(|(id, rect, text)| Some((id, rect?, text)))
        .collect()
}

/// Draws each state at the three window sizes at scale 2, and writes the
/// dialog's picture with the measured parts for `crates/design-check` under
/// `$MODEL_PICKER_OUT/model-picker`. Run by hand, on a computer with a graphics
/// device.
#[test]
#[ignore = "writes pictures for design-check; requires a headless graphics adapter"]
fn picture_each_state_for_the_comparison() {
    use crate::screen_tests::gpu::Pictures;

    let out = std::path::PathBuf::from(
        std::env::var_os("MODEL_PICKER_OUT").expect("MODEL_PICKER_OUT names a folder"),
    )
    .join("model-picker");
    std::fs::create_dir_all(&out).expect("the pictures' folder");
    let pixels = |points: f32| (points * SCALE).round() as u32;
    for (state, scene) in PICTURES {
        for size in SIZES {
            let name = format!("{state}-{}", size.0);
            let mut pictures = Pictures::sized(pixels(size.0), pixels(size.1));
            let mut rt = window_of(size);
            let (_, draw) = crate::SCENES
                .iter()
                .find(|(key, _)| *key == scene)
                .expect("the scene is listed");
            // The sample's blue picks.
            rt.update(|s, _| {
                s.pick_accent(crate::palette::Accent::Blue);
                draw(s);
            });
            settle(&mut rt, 4);
            rt.set_viewport(size, SCALE);
            settle(&mut rt, 3);
            let mut picture = pictures.capture(&mut rt);
            let mut steady = false;
            for _ in 0..4 {
                rt.frame(0.);
                let again = pictures.capture(&mut rt);
                steady = again == picture;
                picture = again;
                if steady {
                    break;
                }
            }
            assert!(steady, "{name} keeps changing");
            let parts = measured(&rt);
            let [x, y, w, h] = parts[0].1;
            let width = pixels(size.0) as usize;
            let (left, top) = (pixels(x) as usize, pixels(y) as usize);
            let (right, bottom) = (pixels(x + w) as usize, pixels(y + h) as usize);
            let rgba: Vec<u8> = (top..bottom)
                .flat_map(|row| {
                    picture[(row * width + left) * 4..(row * width + right) * 4].to_vec()
                })
                .collect();
            rune::render::write_png(
                &out.join(format!("{name}.png")),
                (right - left) as u32,
                (bottom - top) as u32,
                &rgba,
            )
            .expect("a picture");
            let boxes: Vec<Value> = parts
                .iter()
                .map(|(id, [bx, by, bw, bh], text)| {
                    json!({"id": id, "x": bx - x, "y": by - y, "w": bw, "h": bh, "text": text})
                })
                .collect();
            let frame = json!({"board": "model-picker", "state": name, "width": w, "height": h,
                "scale": SCALE, "boxes": boxes});
            std::fs::write(
                out.join(format!("{name}.json")),
                serde_json::to_vec_pretty(&frame).expect("a frame"),
            )
            .expect("a frame");
        }
    }
}
