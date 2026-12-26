//! The model choice as a dialog over the window's sheet, pressed the way a
//! person presses it: which maps open it, what it shows while Routing
//! answers, the values a model added to a map goes in with, and the page
//! of a map keyed by models it adds to. Nothing here plans, applies or
//! changes a live model.

use std::time::Instant;

use alfonso_core::gate::Gate;
use alfonso_core::panes::settings::depth::Depth;
use alfonso_core::panes::settings::models::{self as offered, Failure, Offer, Settled};
use alfonso_core::wire::head_model::Billing;
use alfonso_core::wire::model_names::{ModelName, Names};
use alfonso_core::wire::settings::{EditAction, Schema, Show, decode_schema};
use serde_json::{Value, json};

use super::edits::{action_at, enter, focus, sheet_open, type_over, value, wait_for};
use super::nested::click_on;
use super::*;
use crate::dialog::model::{COLUMNS, FIELD, PAID, SEARCH, choice_key};
use crate::panes::settings::models;
use crate::source::settings_reads::{take_model_names, take_model_offers, take_registry};

const MC: &str = "magic-context";
const THRESHOLD: &str = "/execute_threshold_percentage";
const TOKENS: &str = "/execute_threshold_tokens";
const REASONING: &str = "/keep_reasoning_tokens";
const PRESETS: &str = "/prompt_surface/models";
const SUBTITLE: &str = " \u{b7} Models available on this computer";

fn runtime(size: (f32, f32)) -> Runtime<App> {
    let mut rt = crate::screen_tests::window_of(size);
    rt.update(|s, _| {
        s.settings_reads.calls = Some(Vec::new());
        s.settings_reads.now = Some(Instant::now());
    });
    rt
}

/// Magic Context's own page of the map at `path` in a window `size` large,
/// opened as `scenes::capy` opens it. Unless `hinted`, the schema is the
/// pinned one from before the daemon declared its maps keyed by models.
fn capy(size: (f32, f32), path: &str, hinted: bool) -> Runtime<App> {
    let mut rt = runtime(size);
    let path = path.to_owned();
    rt.update(move |s, _| {
        linked(s);
        scenes::capy::open(s, Page::Values(MC.into(), path), Depth::Expert, true, false);
        if !hinted {
            sample::install(
                s,
                sample::with_defaults(scenes::capy::unhinted_magic_context()),
            );
        }
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 4);
    rt.update(|s, _| s.settings_reads.calls.as_mut().unwrap().clear());
    rt
}

fn schema(properties: Value) -> Schema {
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": sample::READER, "schema_digest": "model-dialog",
            "schema": {"type": "object", "properties": properties}
        }))
        .unwrap(),
    )
    .unwrap()
}

/// The sample reader's own page of the setting at `path`, with
/// `properties` for its settings and `user` saved at Everywhere.
fn reader(properties: Value, user: Value, path: &str) -> Runtime<App> {
    reader_in((1728., 1080.), properties, user, path)
}

/// As [`reader`], in a window `size` large.
fn reader_in(size: (f32, f32), properties: Value, user: Value, path: &str) -> Runtime<App> {
    let mut rt = runtime(size);
    let schema = schema(properties);
    let install = move |s: &mut App| {
        let (schema, mut show) = sample::with_defaults(schema.clone());
        for (name, value) in user.as_object().unwrap() {
            scenes::set_keys(&mut show, &format!("/{name}"), value.clone());
        }
        sample::install(s, (schema, show));
    };
    let page = Page::Values(sample::READER.into(), path.to_owned());
    rt.update(|s, _| {
        linked(s);
        sample::setup(s, page);
        install(s);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 4);
    rt.update(|s, _| {
        install(s);
        s.settings_reads.calls.as_mut().unwrap().clear();
    });
    settle(&mut rt, 4);
    rt
}

/// The display hints' two columns drawn as one table, on its page.
fn table() -> Runtime<App> {
    let mut rt = runtime((1728., 1080.));
    rt.update(|s, _| {
        linked(s);
        scenes::hints::show(s, scenes::hints::Scene::Table);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 4);
    rt
}

/// Whether the first window shows the model choice's dialog.
fn open(rt: &Runtime<App>) -> bool {
    matches!(
        rt.state.windows.first().dialog.as_ref(),
        Some(crate::dialog::Dialog::SettingsModel(_))
    )
}

/// Presses the page's Add a model… and waits for the dialog's search.
fn open_choice(rt: &mut Runtime<App>, path: &str) {
    let add = value(rt, path);
    enter(rt, &add);
    wait_for(rt, |rt| open(rt) && focused(rt, SEARCH));
}

/// Whether any element's words hold `words`.
fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(words)))
}

/// Whether an element's words are exactly `words`.
fn says(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn text_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .and_then(|e| e.text)
}

/// Whether the control at `key` is drawn and takes a press.
fn enabled(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key) && !e.disabled)
}

/// Every element's words, but those of the element at `except`.
fn words_but(rt: &Runtime<App>, except: &str) -> Vec<String> {
    let mut words: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.key.as_deref() != Some(except))
        .filter_map(|e| e.text)
        .collect();
    words.sort();
    words
}

fn focused_key(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .and_then(|e| e.key)
}

fn routing(rt: &Runtime<App>) -> Vec<(u64, &'static str)> {
    calls(rt)
        .iter()
        .filter_map(|call| match call {
            Request::ModelOffers { attempt, runner } => Some((*attempt, *runner)),
            _ => None,
        })
        .collect()
}

fn sent_a_change(rt: &Runtime<App>) -> bool {
    calls(rt).iter().any(|call| {
        matches!(
            call,
            Request::LevelPlan { .. } | Request::LevelApply { .. } | Request::Discard(_)
        )
    })
}

fn listing(pairs: &[(&str, &str)]) -> Settled {
    Settled::Listed(
        pairs
            .iter()
            .map(|(provider, model)| Offer {
                provider: (*provider).into(),
                model: (*model).into(),
                billing: Billing::Subscription,
            })
            .collect(),
    )
}

/// Both runners' answers for the attempt Routing was last asked about.
fn answer_both(rt: &mut Runtime<App>, broca: Settled, harness: Settled) {
    let attempt = routing(rt).last().expect("Routing was asked").0;
    rt.update(move |s, _| {
        take_model_offers(&mut s.data, attempt, "broca", broca);
        take_model_offers(&mut s.data, attempt, "thalamus-harness", harness);
    });
    settle(rt, 3);
}

fn picked(rt: &Runtime<App>) -> Option<String> {
    models::picked(&rt.state, rt.state.windows.first_id())
}

fn nothing_held(rt: &Runtime<App>) -> bool {
    let Some(key) = key_for(&rt.state, crate::state::FIRST) else {
        return true;
    };
    rt.state
        .data
        .settings
        .drafts
        .get(&key)
        .is_none_or(|draft| draft.held().is_empty())
}

// ---- Which maps open the dialog

/// Each map Magic Context now declares keyed by models opens the dialog
/// from its page's Add a model…, which asks Routing once per runner and
/// names the page it adds to.
#[test]
fn settings_model_dialog_opens_on_each_map_magic_context_declares_keyed_by_models() {
    for (path, title) in [
        (THRESHOLD, "Execute threshold"),
        (TOKENS, "Execute threshold in tokens"),
        (REASONING, "Kept reasoning tokens"),
        (PRESETS, "Model prompt presets"),
    ] {
        let mut rt = capy((1728., 1080.), path, true);
        let add = value(&rt, path);
        wait_for(&mut rt, |rt| rect_of(rt, &add).is_some());
        assert!(shows(&rt, words::ADD_A_MODEL), "{path} offers Add a model…");
        open_choice(&mut rt, path);
        assert!(says(&rt, "Add a model"), "{path}: the dialog's title");
        assert!(
            says(&rt, &format!("{title}{SUBTITLE}")),
            "{path}: the subtitle names the page"
        );
        assert_eq!(
            routing(&rt).iter().map(|(_, r)| *r).collect::<Vec<_>>(),
            offered::RUNNERS,
            "{path}: one request per runner"
        );
        assert!(nothing_held(&rt) && !sent_a_change(&rt));
    }
}

/// Magic Context as pinned before the daemon declared these maps keyed by
/// models keeps the ordinary Add at the same pages: it opens the Add sheet
/// that asks for a name, not the model choice, and asks Routing nothing.
#[test]
fn settings_magic_context_maps_without_the_hint_keep_the_ordinary_add() {
    for path in [THRESHOLD, TOKENS, REASONING, PRESETS] {
        let mut rt = capy((1728., 1080.), path, false);
        let add = value(&rt, path);
        wait_for(&mut rt, |rt| rect_of(rt, &add).is_some());
        assert!(!shows(&rt, words::ADD_A_MODEL), "{path}");
        enter(&mut rt, &add);
        wait_for(&mut rt, sheet_open);
        settle(&mut rt, 3);
        assert!(!open(&rt), "{path}: no model choice");
        assert!(routing(&rt).is_empty(), "{path}: Routing is asked nothing");
    }
}

/// A map declared keyed by models whose values aren't numbers, menus or
/// switches the dialog edits offers no Add of any kind: not of a model,
/// not of a name. Its saved entries still edit. This holds for a map of
/// texts and for a table one of whose columns the level could set is a
/// text.
#[test]
fn settings_maps_the_model_choice_cannot_edit_offer_no_add_of_any_kind() {
    let properties = json!({
        "notes": {"type":"object", "title":"Notes", "x-ck-key-kind":"model_ref",
            "patternProperties": {"^\\S+$": {"type":"string", "title":"Note"}}},
        "limit": {"type":"object", "title":"Limit", "x-ck-key-kind":"model_ref",
            "x-ck-table":"mixed",
            "patternProperties": {"^\\S+$": {"type":"integer", "default":1}}},
        "label": {"type":"object", "title":"Label", "x-ck-key-kind":"model_ref",
            "x-ck-table":"mixed",
            "patternProperties": {"^\\S+$": {"type":"string"}}}
    });
    let user = json!({"notes": {"openai/gpt-5.5": "fast"}, "limit": {"openai/gpt-5.5": 2}});
    let mut rt = reader(properties.clone(), user.clone(), "/notes");
    let saved = value(&rt, "/notes/openai~1gpt-5.5");
    wait_for(&mut rt, |rt| rect_of(rt, &saved).is_some());
    assert!(rect_of(&rt, &value(&rt, "/notes")).is_none(), "no Add");
    assert!(!shows(&rt, words::ADD_A_MODEL));
    type_over(&mut rt, &saved, "careful");
    assert_eq!(
        action_at(&rt, "/notes/openai~1gpt-5.5"),
        Some(EditAction::Set(json!("careful"))),
        "a saved entry still edits"
    );
    let mut rt = reader(properties, user, "/limit");
    wait_for(&mut rt, |rt| shows(rt, "openai/gpt-5.5"));
    assert!(rect_of(&rt, &value(&rt, "/limit")).is_none(), "no Add");
    assert!(!shows(&rt, words::ADD_A_MODEL));
    rt.update(|s, tx| models::open_in(s, tx, &key(), "/limit", models::Target::Keys));
    settle(&mut rt, 3);
    assert!(!open(&rt) && routing(&rt).is_empty(), "nothing opens");
}

fn key() -> DraftKey {
    DraftKey::new(sample::READER, Level::User)
}

// ---- The page of a map keyed by models

/// On Execute threshold's page the Default entry comes first, on a card
/// of its own, with its caption; then the heading Model overrides stands
/// on the left and Add a model… on the right of one row, above the
/// models' own entries.
#[test]
fn settings_model_overrides_heading_and_add_share_one_row_above_the_entries() {
    let mut rt = capy((1728., 1080.), THRESHOLD, true);
    let pane = pane_id(&rt.state);
    let add = value(&rt, THRESHOLD);
    wait_for(&mut rt, |rt| rect_of(rt, &add).is_some());
    let heading = rect_of(
        &rt,
        &format!("settings-overrides-heading-{pane}-{THRESHOLD}"),
    )
    .expect("the heading");
    let button = rect_of(&rt, &add).unwrap();
    let middle = |[_, y, _, h]: [f32; 4]| y + h / 2.;
    assert!(
        (middle(heading) - middle(button)).abs() < 2.,
        "one row: {heading:?} {button:?}"
    );
    assert!(
        heading[0] + heading[2] < button[0],
        "heading left, Add right"
    );
    let default = rect_of(&rt, &fields::row_key(pane, &format!("{THRESHOLD}/default")))
        .expect("the Default entry");
    let first = rect_of(
        &rt,
        &fields::row_key(pane, &format!("{THRESHOLD}/openai~1gpt-5.5")),
    )
    .expect("an override");
    assert!(default[1] + default[3] <= heading[1], "Default comes first");
    assert!(
        button[1] + button[3] <= first[1],
        "the row stands above the entries"
    );
    assert!(says(&rt, "Default"));
    assert!(says(&rt, "For models without their own threshold"));
}

/// Another page's Default says it is for models without their own
/// setting, and a map that declares no Default shows none.
#[test]
fn settings_model_pages_caption_a_declared_default_and_add_none() {
    let mut rt = capy((1728., 1080.), REASONING, true);
    wait_for(&mut rt, |rt| {
        shows(rt, "For models without their own setting")
    });
    assert!(!shows(&rt, "their own threshold"));
    let mut rt = capy((1728., 1080.), TOKENS, true);
    let add = value(&rt, TOKENS);
    wait_for(&mut rt, |rt| rect_of(rt, &add).is_some());
    let pane = pane_id(&rt.state);
    assert!(rect_of(&rt, &fields::row_key(pane, &format!("{TOKENS}/default"))).is_none());
    assert!(!says(&rt, "Default") && !shows(&rt, "For models without"));
}

/// A saved entry reads by its model's name once the catalog gives it,
/// with its provider beside it, and always by its exact key to a screen
/// reader. Two keys whose names coincide, and a key with no name, show
/// their exact keys. No key changes.
#[test]
fn settings_model_entries_read_by_name_and_keep_their_exact_keys() {
    let mut rt = capy((1728., 1080.), THRESHOLD, true);
    let pane = pane_id(&rt.state);
    wait_for(&mut rt, |rt| says(rt, "openai/gpt-5.6-luna"));
    let name = |name: &str| {
        Some(ModelName {
            name: name.into(),
            provider: None,
            variant: None,
        })
    };
    let names: Names = [
        ("openai/gpt-5.6-luna", name("GPT-5.6 Luna")),
        ("openai/gpt-5.6-sol", name("GPT-5.6 Sol")),
        ("openai/gpt-5.6-sol-fast", name("GPT-5.6 Sol")),
    ]
    .into_iter()
    .map(|(id, name)| (id.to_owned(), name))
    .collect();
    rt.update(move |s, _| take_model_names(&mut s.data, Ok(names)));
    settle(&mut rt, 3);
    wait_for(&mut rt, |rt| says(rt, "GPT-5.6 Luna"));
    assert!(says(&rt, "OpenAI"), "the provider beside the name");
    assert!(!says(&rt, "openai/gpt-5.6-luna"));
    let luna = fields::row_key(pane, &format!("{THRESHOLD}/openai~1gpt-5.6-luna"));
    assert!(
        rt.elements().into_iter().any(|e| {
            e.key.as_deref() == Some(luna.as_str())
                && e.label.as_deref() == Some("openai/gpt-5.6-luna")
        }),
        "a screen reader hears the exact key"
    );
    assert!(
        says(&rt, "openai/gpt-5.6-sol") && says(&rt, "openai/gpt-5.6-sol-fast"),
        "names that coincide show the exact keys"
    );
    assert!(
        says(&rt, "openai/gpt-6-astra"),
        "an unnamed key shows itself"
    );
    assert!(nothing_held(&rt));
}

// ---- What the dialog shows while Routing answers

/// While Routing hasn't answered, the list's place says Loading models…
/// alone, no values show and nothing can be added. A partial list puts its
/// fixed row between the search and the columns, its height taken from the
/// list, and shows the values. Two empty lists say no models are
/// available, with Try again.
#[test]
fn settings_model_dialog_shows_loading_partial_and_none_in_the_lists_place() {
    let mut rt = capy((1728., 1080.), THRESHOLD, true);
    open_choice(&mut rt, THRESHOLD);
    let values = models::value_key(THRESHOLD);
    assert!(shows(&rt, offered::LOADING));
    assert!(
        rect_of(&rt, models::RETRY).is_none(),
        "no Try again while loading"
    );
    assert!(
        rect_of(&rt, &values).is_none(),
        "no value rows while loading"
    );
    assert!(!enabled(&rt, models::SUBMIT));
    let full = rect_of(&rt, COLUMNS).unwrap()[3];
    answer_both(
        &mut rt,
        listing(&[("anthropic", "claude-opus-5-5")]),
        Settled::Failed(Failure::Unreached(
            "AI Model Routing didn\u{2019}t answer in time.".into(),
        )),
    );
    wait_for(&mut rt, |rt| rect_of(rt, models::PARTIAL).is_some());
    assert!(says(&rt, offered::SOME_UNCHECKED));
    assert!(
        !shows(&rt, "answer in time"),
        "a partial list gives no reason"
    );
    let search = rect_of(&rt, FIELD).unwrap();
    let partial = rect_of(&rt, models::PARTIAL).unwrap();
    let columns = rect_of(&rt, COLUMNS).unwrap();
    assert_eq!(partial[3], 40.);
    assert!(search[1] + search[3] <= partial[1] && partial[1] + partial[3] <= columns[1]);
    assert_eq!(
        columns[3],
        full - 40.,
        "the row's height comes out of the list"
    );
    assert!(
        rect_of(&rt, &values).is_some(),
        "the values show beside a list"
    );
    assert!(rect_of(&rt, models::RETRY).is_some());
    enter(&mut rt, models::RETRY);
    answer_both(&mut rt, listing(&[]), listing(&[]));
    wait_for(&mut rt, |rt| says(rt, offered::NO_MODELS));
    assert!(rect_of(&rt, models::RETRY).is_some());
    assert!(rect_of(&rt, &values).is_none() && !enabled(&rt, models::SUBMIT));
    assert!(nothing_held(&rt) && !sent_a_change(&rt));
}

/// With the dialog open, its list in and nothing arriving, frames and
/// polls write nothing and build no pane again: keeping the choice in step
/// each poll is no change.
#[test]
fn settings_model_dialog_open_at_rest_writes_and_builds_nothing() {
    let mut rt = capy((1728., 1080.), THRESHOLD, true);
    open_choice(&mut rt, THRESHOLD);
    answer_both(
        &mut rt,
        listing(&[("anthropic", "claude-opus-5-5"), ("openai", "gpt-5.5")]),
        listing(&[]),
    );
    push(&mut rt, Key::Down);
    // Every name asked for is answered, so nothing more is read.
    for _ in 0..4 {
        let asked: Vec<String> = calls(&rt)
            .iter()
            .filter_map(|call| match call {
                Request::ModelNames(ids) => Some(ids.clone()),
                _ => None,
            })
            .flatten()
            .collect();
        rt.update(move |s, _| {
            s.settings_reads.calls.as_mut().unwrap().clear();
            if !asked.is_empty() {
                take_model_names(
                    &mut s.data,
                    Ok(asked.into_iter().map(|id| (id, None)).collect()),
                );
            }
        });
        settle(&mut rt, 4);
    }
    let pane = pane_id(&rt.state);
    let stamp = crate::shown::write_stamp();
    let builds = crate::screen_tests::pane_cells::builds_of(pane);
    for _ in 0..5 {
        rt.invalidate();
        rt.frame(0.);
        settle(&mut rt, 2);
    }
    assert_eq!(
        crate::shown::write_stamp(),
        stamp,
        "an idle poll writes nothing"
    );
    assert_eq!(
        crate::screen_tests::pane_cells::builds_of(pane),
        builds,
        "nor builds the pane again"
    );
    assert!(
        !crate::screen_tests::next_frame_due(&rt),
        "nor asks for a frame"
    );
    assert!(open(&rt) && calls(&rt).is_empty());
}

// ---- The values a model goes in with

/// The threshold's row is its value's own title with its bounds; it
/// starts at its own default, never the saved Default, and reads as a
/// percentage. A value past its bounds keeps Add disabled with no new
/// words, and the dialog stays; a fraction within them goes in as typed,
/// with the model picked, and the saved Default stays.
#[test]
fn settings_model_dialog_threshold_takes_a_percentage_within_its_bounds() {
    let mut rt = capy((980., 640.), THRESHOLD, true);
    let units = |rt: &Runtime<App>| {
        rt.elements()
            .iter()
            .filter(|e| !e.exiting && e.text.as_deref() == Some("%"))
            .count()
    };
    let page_units = units(&rt);
    open_choice(&mut rt, THRESHOLD);
    answer_both(
        &mut rt,
        listing(&[("anthropic", "claude-opus-5-5"), ("openai", "gpt-5.5")]),
        listing(&[]),
    );
    let field = models::value_key(THRESHOLD);
    wait_for(&mut rt, |rt| rect_of(rt, &field).is_some());
    assert!(
        says(&rt, "Model execute threshold"),
        "its value's own title"
    );
    assert!(says(&rt, "20% to 90%"));
    assert_eq!(
        units(&rt),
        page_units + 1,
        "a percentage reads with its unit"
    );
    assert!(says(&rt, "Already set \u{b7} 90%"));
    assert_eq!(text_of(&rt, &field).as_deref(), Some("65"));
    assert!(!enabled(&rt, models::SUBMIT), "nothing is picked yet");
    push(&mut rt, Key::Down);
    assert_eq!(picked(&rt).as_deref(), Some("anthropic/claude-opus-5-5"));
    assert!(enabled(&rt, models::SUBMIT));
    let before = words_but(&rt, &field);
    for refused in ["95", "19.5", "fast"] {
        type_over(&mut rt, &field, refused);
        assert!(!enabled(&rt, models::SUBMIT), "{refused} is refused");
        assert_eq!(words_but(&rt, &field), before, "no new words for {refused}");
    }
    push(&mut rt, Key::Enter);
    assert!(
        open(&rt) && nothing_held(&rt),
        "the dialog stays, adding nothing"
    );
    type_over(&mut rt, &field, "80.5");
    assert!(enabled(&rt, models::SUBMIT));
    push(&mut rt, Key::Enter);
    assert_eq!(
        action_at(&rt, &format!("{THRESHOLD}/anthropic~1claude-opus-5-5")),
        Some(EditAction::Set(json!(80.5)))
    );
    assert_eq!(action_at(&rt, &format!("{THRESHOLD}/default")), None);
    assert!(!open(&rt));
    let row = value(&rt, &format!("{THRESHOLD}/anthropic~1claude-opus-5-5"));
    wait_for(&mut rt, |rt| focused(rt, &row));
    assert!(!sent_a_change(&rt));
}

/// The threshold reads as a percentage whatever other annotations its
/// declaration carries.
#[test]
fn settings_model_dialog_threshold_stays_a_percentage_beside_other_annotations() {
    let mut rt = capy((1728., 1080.), THRESHOLD, true);
    rt.update(|s, _| {
        let mut schema = scenes::capy::magic_context(false);
        for field in &mut schema.fields {
            if field.pointer == THRESHOLD {
                field
                    .annotations
                    .insert("x-ck-unit".into(), json!("percent"));
                field
                    .annotations
                    .insert("x-ck-group".into(), json!("thresholds"));
            }
        }
        sample::install(s, sample::with_defaults(schema));
    });
    settle(&mut rt, 4);
    open_choice(&mut rt, THRESHOLD);
    answer_both(
        &mut rt,
        listing(&[("anthropic", "claude-opus-5-5")]),
        listing(&[]),
    );
    let field = models::value_key(THRESHOLD);
    wait_for(&mut rt, |rt| rect_of(rt, &field).is_some());
    assert!(says(&rt, "20% to 90%"), "the bounds read as percentages");
}

/// The threshold in tokens starts at its own default of 5,000, takes
/// 2,000,000 and refuses a fraction; a model already set there reads as
/// Already set alone.
#[test]
fn settings_model_dialog_tokens_take_whole_numbers_within_their_bounds() {
    let mut rt = capy((1728., 1080.), TOKENS, true);
    open_choice(&mut rt, TOKENS);
    answer_both(&mut rt, listing(&[("openai", "gpt-5.5")]), listing(&[]));
    let field = models::value_key(TOKENS);
    wait_for(&mut rt, |rt| rect_of(rt, &field).is_some());
    assert_eq!(text_of(&rt, &field).as_deref(), Some("5,000"));
    assert!(says(&rt, "5,000 to 2,000,000"));
    assert!(!says(&rt, "%"));
    push(&mut rt, Key::Down);
    // A digit after the number it opened with, and one taken out of it: the
    // commas it opened with don't stand in the way.
    rt.update({
        let field = field.clone();
        move |_, tx| tx.focus(field, true)
    });
    settle(&mut rt, 2);
    push(&mut rt, Key::End);
    push(&mut rt, Key::Text("0".into()));
    assert_eq!(text_of(&rt, &field).as_deref(), Some("50000"));
    push(&mut rt, Key::Backspace);
    push(&mut rt, Key::Text("7".into()));
    assert_eq!(text_of(&rt, &field).as_deref(), Some("50007"));
    type_over(&mut rt, &field, "5000.5");
    assert!(!enabled(&rt, models::SUBMIT));
    type_over(&mut rt, &field, "2,000,000");
    enter(&mut rt, models::SUBMIT);
    assert_eq!(
        action_at(&rt, &format!("{TOKENS}/openai~1gpt-5.5")),
        Some(EditAction::Set(json!(2_000_000)))
    );
    open_choice(&mut rt, TOKENS);
    answer_both(&mut rt, listing(&[("openai", "gpt-5.5")]), listing(&[]));
    wait_for(&mut rt, |rt| says(rt, "Already set"));
    assert!(
        !shows(&rt, "Already set \u{b7}"),
        "only a percentage shows its value"
    );
}

/// Reasoning tokens are edited at both of their own declared bounds.
#[test]
fn settings_model_dialog_reasoning_tokens_go_in_at_both_bounds() {
    let mut rt = capy((1728., 1080.), REASONING, true);
    for (model, tokens) in [("gpt-5.5", 0), ("gpt-5.6-sol", 1_000_000)] {
        open_choice(&mut rt, REASONING);
        answer_both(&mut rt, listing(&[("openai", model)]), listing(&[]));
        let field = models::value_key(REASONING);
        wait_for(&mut rt, |rt| rect_of(rt, &field).is_some());
        assert!(says(&rt, "Reasoning tokens kept per model") && says(&rt, "0 to 1,000,000"));
        push(&mut rt, Key::Down);
        type_over(&mut rt, &field, "1000001");
        assert!(!enabled(&rt, models::SUBMIT));
        type_over(&mut rt, &field, &tokens.to_string());
        push(&mut rt, Key::Enter);
        assert_eq!(
            action_at(&rt, &format!("{REASONING}/openai~1{model}")),
            Some(EditAction::Set(json!(tokens)))
        );
    }
}

/// A menu's value is chosen in the page's own menu and goes in as the
/// choice's stored value, not its title. With the menu open, Escape closes
/// the menu alone, keeping the pick and the value; a second Escape closes
/// the dialog with no edit and gives the keyboard back to Add.
#[test]
fn settings_model_dialog_menu_stores_the_value_and_escape_closes_the_menu_first() {
    let properties = json!({
        "presets": {"type":"object", "title":"Model prompt presets", "x-ck-key-kind":"model_ref",
            "patternProperties": {"^\\S+$": {"type":"string", "title":"Model prompt preset",
                "default":"full",
                "oneOf": [{"const":"full", "title":"Full"}, {"const":"light", "title":"Light"}]}}}
    });
    let mut rt = reader(properties, json!({}), "/presets");
    open_choice(&mut rt, "/presets");
    answer_both(
        &mut rt,
        listing(&[("openai", "gpt-5.5"), ("openai", "gpt-5.6-sol")]),
        listing(&[]),
    );
    let menu = models::value_key("/presets");
    wait_for(&mut rt, |rt| rect_of(rt, &menu).is_some());
    assert!(says(&rt, "Model prompt preset") && says(&rt, "Full"));
    push(&mut rt, Key::Down);
    enter(&mut rt, &menu);
    wait_for(&mut rt, |rt| rt.state.windows.first().menu.is_some());
    push(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().menu.is_none(), "the menu closed");
    assert!(open(&rt), "the dialog stays");
    assert_eq!(picked(&rt).as_deref(), Some("openai/gpt-5.5"));
    assert!(says(&rt, "Full"));
    enter(&mut rt, &menu);
    wait_for(&mut rt, |rt| rt.state.windows.first().menu.is_some());
    push(&mut rt, Key::Down);
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| says(rt, "Light"));
    enter(&mut rt, models::SUBMIT);
    assert_eq!(
        action_at(&rt, "/presets/openai~1gpt-5.5"),
        Some(EditAction::Set(json!("light")))
    );
    open_choice(&mut rt, "/presets");
    answer_both(&mut rt, listing(&[("openai", "gpt-5.6-sol")]), listing(&[]));
    push(&mut rt, Key::Down);
    enter(&mut rt, &menu);
    wait_for(&mut rt, |rt| rt.state.windows.first().menu.is_some());
    push(&mut rt, Key::Escape);
    assert!(open(&rt));
    push(&mut rt, Key::Escape);
    assert!(!open(&rt), "the second Escape closes the dialog");
    let add = value(&rt, "/presets");
    wait_for(&mut rt, |rt| focused(rt, &add));
    assert_eq!(action_at(&rt, "/presets/openai~1gpt-5.6-sol"), None);
    assert!(!sent_a_change(&rt));
}

/// Cancel closes the dialog with nothing added and gives the keyboard
/// back to Add.
#[test]
fn settings_model_dialog_cancel_adds_nothing_and_returns_to_add() {
    let mut rt = capy((1728., 1080.), THRESHOLD, true);
    open_choice(&mut rt, THRESHOLD);
    answer_both(
        &mut rt,
        listing(&[("anthropic", "claude-opus-5-5")]),
        listing(&[]),
    );
    push(&mut rt, Key::Down);
    click_on(&mut rt, models::CANCEL);
    assert!(!open(&rt));
    let add = value(&rt, THRESHOLD);
    wait_for(&mut rt, |rt| focused(rt, &add));
    assert!(nothing_held(&rt) && !sent_a_change(&rt));
}

/// A press of Add model carries the count of the choice it was drawn for.
/// One drawn before the search changed adds nothing, though the same model
/// is still picked, in sight and ready to go in, and the dialog stays
/// open; one drawn for the choice as it stands adds the model once.
#[test]
fn settings_model_dialog_a_press_drawn_for_an_earlier_choice_adds_nothing() {
    let mut rt = capy((1728., 1080.), THRESHOLD, true);
    open_choice(&mut rt, THRESHOLD);
    answer_both(
        &mut rt,
        listing(&[("anthropic", "claude-opus-5-5"), ("openai", "gpt-6")]),
        listing(&[]),
    );
    push(&mut rt, Key::Down);
    assert_eq!(picked(&rt).as_deref(), Some("anthropic/claude-opus-5-5"));
    let first = rt.state.windows.first_id();
    let drawn = models::generation(&rt.state, first).expect("the choice is open");
    type_over(&mut rt, SEARCH, "claude");
    assert_eq!(
        picked(&rt).as_deref(),
        Some("anthropic/claude-opus-5-5"),
        "the search keeps the pick in sight"
    );
    let now = models::generation(&rt.state, first).expect("the choice is open");
    assert_ne!(drawn, now, "the search moved the choice on");
    assert!(enabled(&rt, models::SUBMIT), "the pick can go in");
    rt.update(move |s, tx| models::confirm_as_drawn(s, tx, drawn));
    settle(&mut rt, 3);
    assert!(
        nothing_held(&rt),
        "a press drawn for the earlier choice adds nothing"
    );
    assert!(open(&rt), "the dialog stays open");
    rt.update(move |s, tx| models::confirm_as_drawn(s, tx, now));
    settle(&mut rt, 3);
    let added = format!("{THRESHOLD}/anthropic~1claude-opus-5-5");
    assert_eq!(action_at(&rt, &added), Some(EditAction::Set(json!(65))));
    let key = key_for(&rt.state, crate::state::FIRST).expect("the page's draft");
    assert_eq!(
        rt.state.data.settings.drafts[&key].held().len(),
        1,
        "the model went in once"
    );
    assert!(!open(&rt));
    assert!(!sent_a_change(&rt));
}

// ---- Tables

/// A table's rows are its columns, each titled and described by its own
/// declaration, each with its own control. Changing both and pressing Add
/// model once puts both values in, and nothing goes in before.
#[test]
fn settings_model_dialog_table_changes_both_columns_and_adds_once() {
    let mut rt = table();
    open_choice(&mut rt, "/output_limits");
    super::edits::answer_routing(&mut rt, &[("sample", "standard")]);
    click_on(&mut rt, &choice_key("sample", "standard"));
    assert_eq!(picked(&rt).as_deref(), Some("sample/standard"));
    assert!(says(&rt, "Output limit") && says(&rt, "Maximum output tokens."));
    assert!(says(&rt, "Streaming") && says(&rt, "Show output as it arrives."));
    let limit = models::value_key("/output_limits");
    let streaming = models::value_key("/streaming");
    assert_eq!(text_of(&rt, &limit).as_deref(), Some("4,096"));
    type_over(&mut rt, &limit, "8000");
    enter(&mut rt, &streaming);
    assert_eq!(action_at(&rt, "/output_limits/sample~1standard"), None);
    assert_eq!(action_at(&rt, "/streaming/sample~1standard"), None);
    enter(&mut rt, models::SUBMIT);
    assert_eq!(
        action_at(&rt, "/output_limits/sample~1standard"),
        Some(EditAction::Set(json!(8000)))
    );
    assert_eq!(
        action_at(&rt, "/streaming/sample~1standard"),
        Some(EditAction::Set(json!(false)))
    );
    assert!(!sent_a_change(&rt));
}

/// At a workspace, where only Streaming can be set, Output limit says so
/// in place of its control, and Add model writes Streaming alone.
#[test]
fn settings_model_dialog_table_at_a_workspace_writes_only_what_it_can_set() {
    let mut rt = table();
    let workspace = Level::Workspace("w".into());
    // The registry lists the workspace with a project of its own, which
    // a workspace's settings are read through.
    rt.update(|s, _| {
        take_registry(
            &mut s.data,
            Some(
                serde_json::from_value(json!({
                    "workspaces": [{"workspaceId": "w", "name": "Studio"}],
                    "projects": [{"projectId": "p", "workspaceId": "w", "name": "Notes"}]
                }))
                .unwrap(),
            ),
        );
    });
    settle(&mut rt, 2);
    // The workspace's settings, as their read answers: nothing set there.
    let generation = sample::with_defaults(table_schema(&rt)).1.base_generation;
    let read = |through: &str, layers: Value| -> Show {
        serde_json::from_value(json!({
            "module_id": scenes::hints::MODULE, "project_id": "p", "through": through,
            "base_generation": generation, "effective": {}, "sources": {},
            "layers": layers, "stamped": true, "pending_plan": null
        }))
        .unwrap()
    };
    let shown = read(
        "workspace",
        json!([{"layer": "workspace", "workspace_id": "w", "document": {}}]),
    );
    let above = read("user", json!([]));
    let key = DraftKey::new(scenes::hints::MODULE, workspace.clone());
    let level = workspace.clone();
    rt.update(move |s, tx| {
        Driver::sample_shows(&mut s.data, &key, shown, above);
        select_level(s, pane_id(s), level, tx);
    });
    settle(&mut rt, 4);
    assert_eq!(
        key_for(&rt.state, crate::state::FIRST).map(|key| key.level),
        Some(Level::Workspace("w".into()))
    );
    let add = value(&rt, "/output_limits");
    assert!(
        rect_of(&rt, &add).is_some(),
        "Add at the workspace: {:?}",
        words_but(&rt, "")
    );
    enter(&mut rt, &add);
    settle(&mut rt, 4);
    assert!(
        open(&rt),
        "the dialog opens at the workspace; asked {:?}, focused {:?}",
        routing(&rt),
        focused_key(&rt)
    );
    super::edits::answer_routing(&mut rt, &[("sample", "standard")]);
    push(&mut rt, Key::Down);
    assert!(says(&rt, "Unavailable for this workspace"));
    assert!(rect_of(&rt, &models::value_key("/output_limits")).is_none());
    let streaming = models::value_key("/streaming");
    enter(&mut rt, &streaming);
    enter(&mut rt, models::SUBMIT);
    assert_eq!(
        action_at(&rt, "/streaming/sample~1standard"),
        Some(EditAction::Set(json!(false)))
    );
    assert_eq!(action_at(&rt, "/output_limits/sample~1standard"), None);
}

/// The display hints' schema as the table's page read it.
fn table_schema(rt: &Runtime<App>) -> Schema {
    match rt.state.data.settings.schemas.get(scenes::hints::MODULE) {
        Some(Ok(schema)) => schema.clone(),
        _ => panic!("the display hints are read"),
    }
}

/// A table of four columns at 980 by 640 shows three of its rows; the
/// fourth comes into reach by the keyboard and edits by keyboard, and the
/// third by the pointer, while the search, the switch and the foot stay
/// where they were.
#[test]
fn settings_model_dialog_fourth_value_scrolls_into_reach_and_edits() {
    let column = |title: &str, value: Value| {
        json!({"type":"object", "title":title, "x-ck-key-kind":"model_ref", "x-ck-table":"four",
            "patternProperties": {"^\\S+$": value}})
    };
    let properties = json!({
        "a": column("First", json!({"type":"integer", "default":1})),
        "b": column("Second", json!({"type":"number", "default":2, "minimum":0, "maximum":10})),
        "c": column("Third", json!({"type":"boolean", "default":true})),
        "d": column("Fourth", json!({"type":"string", "default":"x",
            "oneOf": [{"const":"x", "title":"Ex"}, {"const":"y", "title":"Why"}]})),
    });
    let mut rt = reader_in((980., 640.), properties, json!({}), "/a");
    open_choice(&mut rt, "/a");
    answer_both(&mut rt, listing(&[("openai", "gpt-5.5")]), listing(&[]));
    push(&mut rt, Key::Down);
    let row = |path: &str| format!("settings-model-row-{path}");
    wait_for(&mut rt, |rt| rect_of(rt, "settings-model-values").is_some());
    let region = rect_of(&rt, "settings-model-values").unwrap();
    assert_eq!(region[3], 3. * models::ROW, "three rows in sight");
    let bottom = region[1] + region[3];
    for path in ["/a", "/b", "/c"] {
        let [_, y, _, h] = rect_of(&rt, &row(path)).unwrap();
        assert!(y >= region[1] && y + h <= bottom + 0.5, "{path} in sight");
    }
    assert!(
        rect_of(&rt, &row("/d")).unwrap()[1] >= bottom - 0.5,
        "the fourth waits below"
    );
    let fixed = |rt: &Runtime<App>| [FIELD, PAID, crate::dialog::FOOT].map(|key| rect_of(rt, key));
    let before = fixed(&rt);
    focus(&mut rt, &models::value_key("/c"));
    push(&mut rt, Key::Tab);
    let fourth = models::value_key("/d");
    assert_eq!(
        focused_key(&rt),
        Some(fourth.clone()),
        "Tab reaches the fourth"
    );
    wait_for(&mut rt, |rt| {
        rect_of(rt, &row("/d")).is_some_and(|[_, y, _, h]| y >= region[1] && y + h <= bottom + 0.5)
    });
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| rt.state.windows.first().menu.is_some());
    push(&mut rt, Key::Down);
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| says(rt, "Why"));
    click_on(&mut rt, &models::value_key("/c"));
    assert_eq!(
        fixed(&rt),
        before,
        "the search, the switch and the foot stay"
    );
    enter(&mut rt, models::SUBMIT);
    for (path, value) in [
        ("/a", json!(1)),
        ("/b", json!(2)),
        ("/c", json!(false)),
        ("/d", json!("y")),
    ] {
        assert_eq!(
            action_at(&rt, &format!("{path}/openai~1gpt-5.5")),
            Some(EditAction::Set(value)),
            "{path}"
        );
    }
}
