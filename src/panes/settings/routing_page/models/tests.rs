//! Window tests of the Models tab over the draft samples, with the test
//! standing in for the connection: what the table shows, what a press sends,
//! and how the keyboard moves in it.

use alfonso_core::gate::Gate;
use alfonso_core::panes::settings::navigation::{RoutingPlace, Tab};
use alfonso_core::panes::settings::routing_page::draft::{By, RequestId};
use alfonso_core::panes::settings::routing_page::models::Shape;
use alfonso_core::panes::settings::routing_page::words;
use alfonso_core::wire::routing_page::{Failure, InvalidReason, RuleState, Target};
use rune::{ElementInfo, Key, Runtime};
use serde_json::{Value, json};

use super::super::tests::{
    answer, asked, click_on, draws, focused, pane, part, push, says, show_tab, stage,
};
use super::super::{Page, module, views, views_mut};
use super::rows::{At, RowId};
use super::{cell, find_key, menu, table_key};
use crate::gate;
use crate::screen_tests::{click, go_in_history, rect_of, settle, window_of};
use crate::source::routing_page::presses;
use crate::source::routing_page::tests::saves::settings_read;
use crate::source::routing_page::tests::{
    self as wire, DELEGATED, PAGE, SUMMARY, best_effort, sample, serve,
};
use crate::state::{App, FIRST};
use crate::views::SETTINGS_PLACE;

mod pictures;

const OPUS: &str = "anthropic/claude-opus-5-6";
const SOL: &str = "openai/gpt-6.2-sol";
const SOL_KEY: &str = "openai-platform/gpt-6.2-sol";
const TERRA: &str = "openai/gpt-6.1-terra";
const NEW: &str = "example/new-model";
const SONNET: &str = "google/antigravity-claude-sonnet-5-5";
const RETIRED: &str = "example/retired-model";
const HEAD: &str = "head";
const LOOKUPS: &str = "prefrontal.sidekick";

/// A window of this size on the Models tab over the page `page`.
fn models_in(size: (f32, f32), page: &Value) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, _| {
        s.show_view_keyed(SETTINGS_PLACE);
        serve(s);
        views_mut(s, FIRST).page = Page::Module(module().into());
        *s.windows.first_mut().gate = Gate::settled(gate::now(s));
    });
    settle(&mut rt, 3);
    answer(&mut rt, page);
    rt.update(|s, _| settings_read(s));
    settle(&mut rt, 3);
    show_tab(&mut rt, Tab::Models);
    asked(&mut rt);
    settle(&mut rt, 3);
    rt
}

fn models_of(page: &Value) -> Runtime<App> {
    models_in((1280., 800.), page)
}

fn models() -> Runtime<App> {
    models_of(&sample(PAGE))
}

fn of_model(model: &str, task: &str) -> At {
    At {
        row: RowId::Of(Target::Model(model.into())),
        task: task.into(),
    }
}

fn of_plan(plan: &str, task: &str) -> At {
    At {
        row: RowId::Of(Target::Plan(plan.into())),
        task: task.into(),
    }
}

/// The cell at `at` as the window draws it.
#[track_caller]
fn cell_at(rt: &Runtime<App>, at: &At) -> ElementInfo {
    let key = at.key(pane(rt, FIRST));
    let found = rt.elements().into_iter().find(|e| {
        let same = e.key.as_deref() == Some(key.as_str());
        same && !e.exiting
    });
    found.unwrap_or_else(|| panic!("{at:?} isn't drawn"))
}

/// What a screen reader says of the cell at `at`.
#[track_caller]
fn said(rt: &mut Runtime<App>, at: &At) -> String {
    bring(rt, at);
    cell_at(rt, at).label.unwrap_or_default().to_string()
}

/// Scrolls the table until the row or the cell at `at` is in sight. The
/// table builds no row far out of sight.
fn bring(rt: &mut Runtime<App>, at: &At) {
    let pane = pane(rt, FIRST);
    let target = format!("{}/{}", at.row.key(pane), at.key(pane));
    rt.update(move |_, tx| {
        tx.instant();
        tx.scroll_into_view_in(table_key(pane), target);
    });
    settle(rt, 3);
}

#[track_caller]
fn press(rt: &mut Runtime<App>, at: &At) {
    bring(rt, at);
    let key = at.key(pane(rt, FIRST));
    click_on(rt, &key);
}

fn menu_is_open(rt: &Runtime<App>) -> bool {
    draws(rt, &menu::key(pane(rt, FIRST)))
}

/// Picks a rule in the open menu.
#[track_caller]
fn pick(rt: &mut Runtime<App>, state: RuleState) {
    let key = part(rt, menu::choice_part(state));
    click_on(rt, &key);
}

/// The one request since the last look, which asks for a change: its number
/// and that change, whole.
#[track_caller]
fn one_change(rt: &mut Runtime<App>) -> (RequestId, Value) {
    let mut sent = Vec::new();
    rt.update(|s, _| sent = wire::calls(s));
    let (id, body) = wire::page_asked(sent);
    (id, body["change"].clone())
}

/// Routing refuses the change of request `id`.
fn refuse(rt: &mut Runtime<App>, id: RequestId, reason: Option<InvalidReason>) {
    rt.update(move |s, _| wire::fail_page(s, id, Failure::InvalidChange(reason)));
    settle(rt, 3);
}

/// Another control asks for a change, and routing answers with `page`.
#[track_caller]
fn page_changes(rt: &mut Runtime<App>, page: &Value) {
    rt.update(|s, _| assert!(presses::press(s, FIRST, &best_effort(), By::Press)));
    settle(rt, 3);
    answer(rt, page);
}

/// How many requests wait to be looked at.
fn kept_calls(rt: &Runtime<App>) -> usize {
    rt.state
        .data
        .routing_page
        .calls
        .as_ref()
        .map_or(0, Vec::len)
}

fn rule(target: Value, task: &str, state: &str) -> Value {
    json!({"kind": "rule", "target": target, "task": task, "state": state})
}

fn keyboard_to(rt: &mut Runtime<App>, at: &At) {
    bring(rt, at);
    let key = at.key(pane(rt, FIRST));
    let at = at.clone();
    rt.update(move |s, tx| {
        views_mut(s, FIRST).routing_page.models.at = Some(at);
        tx.focus(key, true);
    });
    settle(rt, 3);
}

#[track_caller]
fn assert_keyboard_at(rt: &Runtime<App>, at: &At) {
    assert_eq!(focused(rt), Some(at.key(pane(rt, FIRST))));
}

#[test]
fn the_table_shows_plans_their_models_and_a_column_per_task() {
    let mut rt = models();
    for words in [
        words::MODEL_COLUMN,
        "Fonso chats",
        "example.untitled",
        "Delegated work",
        "Quick lookups",
        "Research",
        "Chat summaries",
        "Anthropic",
        "Claude Opus 5.6",
        "2300",
        "1 of 2 sign-ins ready. New models follow this row.",
    ] {
        assert!(says(&rt, words), "{words}");
    }
    for words in [
        words::AUTOMATIC,
        words::ONLY_WHEN_NAMED,
        words::NEVER,
        words::PLACE_IN_ORDER,
        words::DIFFERS,
    ] {
        assert!(says(&rt, words), "the legend says {words}");
    }
    assert_eq!(
        said(&mut rt, &of_model(OPUS, DELEGATED)),
        "Claude Opus 5.6, Delegated work: Automatic, differs from its plan"
    );
    assert_eq!(
        said(&mut rt, &of_plan("anthropic", LOOKUPS)),
        "Anthropic, all models, Quick lookups: Never"
    );
    bring(&mut rt, &of_model(RETIRED, HEAD));
    assert!(says(&rt, words::OTHER_MODELS) && says(&rt, "Claude Sonnet 5.5"));
}

/// A task's name takes a second line before it runs into the next one.
#[test]
fn a_tasks_name_stays_in_its_column() {
    for size in [(1280., 800.), (980., 640.)] {
        let rt = models_in(size, &sample(PAGE));
        for name in ["example.untitled", "Delegated work", "Quick lookups"] {
            let (column, width) = across(&rt, name);
            let drawn = rt.elements();
            let words = drawn
                .iter()
                .filter(|e| !e.exiting && e.text.as_deref() == Some(name))
                .min_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
            let [x, _, w, _] = words.expect("the name is drawn").rect;
            assert!(
                x >= column && x + w <= column + width,
                "{name} at {size:?}: {x} and {w} wide in {column} and {width} wide"
            );
        }
    }
}

/// Every rule is a shape of its own, so none is told by its colour, and a
/// place in an order is a number.
#[test]
fn each_rule_has_a_shape_of_its_own() {
    let shapes = [Shape::Automatic, Shape::Named, Shape::Never, Shape::Unknown];
    let bodies: std::collections::BTreeSet<&str> =
        shapes.map(|shape| cell::glyph(shape).unwrap().body).into();
    assert_eq!(bodies.len(), shapes.len());
    let rt = models();
    let place = cell_at(&rt, &of_model(SOL, SUMMARY));
    let inside = format!("{}/", place.path);
    let number = rt.elements().into_iter().find(|e| {
        let two = e.text.as_deref() == Some("2");
        two && e.path.starts_with(&inside)
    });
    assert!(number.is_some());
}

#[test]
fn a_press_opens_the_rules_and_a_pick_sends_its_whole_body() {
    let mut rt = models();
    let opus = of_model(OPUS, DELEGATED);
    let picks = [
        (RuleState::Automatic, "automatic"),
        (RuleState::Named, "named"),
        (RuleState::Never, "never"),
        (RuleState::Inherit, "inherit"),
    ];
    for (state, sent) in picks {
        press(&mut rt, &opus);
        assert!(menu_is_open(&rt));
        for words in ["Routing may pick it", "Same as Anthropic"] {
            assert!(says(&rt, words), "{words}");
        }
        assert_eq!(asked(&mut rt), Vec::<Value>::new());
        pick(&mut rt, state);
        assert!(!menu_is_open(&rt), "{sent}: a pick closes the menu");
        let (id, change) = one_change(&mut rt);
        assert_eq!(change, rule(json!({"model": OPUS}), DELEGATED, sent));
        // Refused, the cell offers its rules again.
        refuse(&mut rt, id, None);
    }
}

#[test]
fn a_plans_row_sets_the_rule_of_all_its_models() {
    let mut rt = models();
    press(&mut rt, &of_plan("openai", DELEGATED));
    assert!(says(&rt, "OpenAI, all models"));
    let own = part(&rt, menu::choice_part(RuleState::Inherit));
    assert!(!draws(&rt, &own), "a plan has nothing above it to follow");
    pick(&mut rt, RuleState::Never);
    assert_eq!(
        one_change(&mut rt).1,
        rule(json!({"plan": "openai"}), DELEGATED, "never")
    );
}

#[test]
fn the_chats_column_lists_a_model_or_hides_it() {
    for (state, sent) in [(RuleState::Named, "named"), (RuleState::Never, "never")] {
        let mut rt = models();
        press(&mut rt, &of_model(TERRA, HEAD));
        assert!(says(&rt, words::IN_THE_LIST) && says(&rt, words::HIDDEN));
        let automatic = part(&rt, menu::choice_part(RuleState::Automatic));
        assert!(!draws(&rt, &automatic));
        pick(&mut rt, state);
        assert_eq!(
            one_change(&mut rt).1,
            rule(json!({"model": TERRA}), HEAD, sent)
        );
    }
}

/// The cell shows the rule asked for at once and takes no second press
/// before the reply. A change routing refuses gives the old rule back and
/// says why under the model's name.
#[test]
fn a_cell_shows_what_was_asked_until_the_reply() {
    let mut rt = models();
    let sol = of_model(SOL, DELEGATED);
    press(&mut rt, &sol);
    pick(&mut rt, RuleState::Never);
    assert_eq!(
        said(&mut rt, &sol),
        "GPT-6.2 Sol (OpenAI), Delegated work: Never, differs from its plan"
    );
    assert!(cell_at(&rt, &sol).busy);
    asked_nothing_by_a_press(&mut rt, &sol);
    let (id, _) = one_change(&mut rt);
    refuse(&mut rt, id, Some(InvalidReason::ModelNotAvailableForTask));
    assert_eq!(
        said(&mut rt, &sol),
        "GPT-6.2 Sol (OpenAI), Delegated work: Automatic"
    );
    assert!(says(&rt, "This model can’t do this task."));
    press(&mut rt, &sol);
    assert!(menu_is_open(&rt), "the cell works again");
}

#[track_caller]
fn asked_nothing_by_a_press(rt: &mut Runtime<App>, at: &At) {
    let before = kept_calls(rt);
    press(rt, at);
    assert!(!menu_is_open(rt), "{at:?} opens no menu");
    assert_eq!(kept_calls(rt), before, "{at:?} sends nothing");
}

#[test]
fn a_place_in_an_order_opens_the_task_and_back_returns_to_the_tab() {
    for (model, words) in [
        (
            SOL,
            "GPT-6.2 Sol (OpenAI), Chat summaries: number 2 in your order",
        ),
        // Nothing could make these two run, and they still open the task.
        (
            SONNET,
            "Claude Sonnet 5.5, Chat summaries: number 1 in your order. No sign-in",
        ),
        (
            RETIRED,
            "example/retired-model, Chat summaries: number 3 in your order. Retired",
        ),
    ] {
        let mut rt = models();
        let at = of_model(model, SUMMARY);
        assert_eq!(said(&mut rt, &at), words);
        press(&mut rt, &at);
        assert_eq!(
            views(&rt.state, FIRST).routing,
            RoutingPlace::task(SUMMARY),
            "{model}"
        );
        let changes = asked(&mut rt)
            .into_iter()
            .filter(|query| query.get("change").is_some());
        assert_eq!(changes.count(), 0);
        go_in_history(&mut rt, false);
        assert_eq!(
            views(&rt.state, FIRST).routing,
            RoutingPlace::on(Tab::Models)
        );
        assert!(says(&rt, words::MODELS_ABOUT));
    }
}

#[test]
fn a_locked_or_fixed_cell_says_why_and_takes_no_press() {
    let mut page = sample(PAGE);
    let models = page["models"].as_array_mut().unwrap();
    let sol = models.iter_mut().find(|model| model["id"] == SOL).unwrap();
    sol["tasks"][DELEGATED]["locked"] = json!("set_for_all_computers");
    sol["tasks"][SUMMARY]["locked"] = json!("set_for_all_computers");
    let mut rt = models_of(&page);
    for (at, why) in [
        (of_model(SOL, DELEGATED), "Set for all your computers."),
        (of_model(NEW, DELEGATED), "No quality score yet"),
        (of_model(RETIRED, DELEGATED), "Retired"),
    ] {
        bring(&mut rt, &at);
        let cell = cell_at(&rt, &at);
        assert!(cell.label.as_deref().unwrap().ends_with(why), "{at:?}");
        assert_eq!(cell.help.as_deref(), cell.label.as_deref());
        asked_nothing_by_a_press(&mut rt, &at);
        // The arrows still reach it, and Return does nothing there.
        keyboard_to(&mut rt, &at);
        assert_keyboard_at(&rt, &at);
        push(&mut rt, Key::Enter);
        assert!(!menu_is_open(&rt));
    }
    // A place in an order opens its task also where the rule is locked.
    press(&mut rt, &of_model(SOL, SUMMARY));
    assert_eq!(views(&rt.state, FIRST).routing, RoutingPlace::task(SUMMARY));
}

#[test]
fn two_models_with_one_name_are_told_apart() {
    let mut rt = models();
    assert_eq!(
        said(&mut rt, &of_model(SOL, DELEGATED)),
        "GPT-6.2 Sol (OpenAI), Delegated work: Automatic"
    );
    let other = of_model(SOL_KEY, DELEGATED);
    assert_eq!(
        said(&mut rt, &other),
        "GPT-6.2 Sol (OpenAI Platform), Delegated work: Only when named"
    );
    press(&mut rt, &other);
    assert!(says(&rt, "GPT-6.2 Sol (OpenAI Platform)"));
    pick(&mut rt, RuleState::Automatic);
    assert_eq!(
        one_change(&mut rt).1,
        rule(json!({"model": SOL_KEY}), DELEGATED, "automatic")
    );
}

#[test]
fn the_arrows_move_return_opens_the_menu_and_escape_returns() {
    let mut rt = models();
    let table = table_key(pane(&rt, FIRST));
    rt.update(move |_, tx| tx.focus(table, true));
    settle(&mut rt, 3);
    assert_keyboard_at(&rt, &of_plan("anthropic", HEAD));
    for (key, at) in [
        (Key::Up, of_plan("anthropic", HEAD)),
        (Key::Left, of_plan("anthropic", HEAD)),
        (Key::Down, of_model(OPUS, HEAD)),
        (Key::Right, of_model(OPUS, "example.untitled")),
        (Key::Right, of_model(OPUS, DELEGATED)),
        (Key::Down, of_plan("openai", DELEGATED)),
        (Key::End, of_plan("openai", SUMMARY)),
        (Key::Right, of_plan("openai", SUMMARY)),
        (Key::Home, of_plan("openai", HEAD)),
        (Key::Up, of_model(OPUS, HEAD)),
    ] {
        push(&mut rt, key.clone());
        assert_keyboard_at(&rt, &at);
    }
    // The title over the last models has no cell to stop at.
    keyboard_to(&mut rt, &of_model(SOL_KEY, HEAD));
    push(&mut rt, Key::Down);
    assert_keyboard_at(&rt, &of_model(SONNET, HEAD));

    let opus = of_model(OPUS, DELEGATED);
    keyboard_to(&mut rt, &opus);
    push(&mut rt, Key::Enter);
    assert!(menu_is_open(&rt));
    let chosen = part(&rt, menu::choice_part(RuleState::Automatic));
    assert_eq!(focused(&rt), Some(chosen), "the rule it has now");
    push(&mut rt, Key::Escape);
    assert!(!menu_is_open(&rt));
    assert_keyboard_at(&rt, &opus);

    push(&mut rt, Key::Enter);
    push(&mut rt, Key::Down);
    push(&mut rt, Key::Enter);
    assert!(!menu_is_open(&rt));
    assert_eq!(
        one_change(&mut rt).1,
        rule(json!({"model": OPUS}), DELEGATED, "named")
    );
    assert_keyboard_at(&rt, &opus);
}

/// A press outside closes the menu without a change, and a menu whose cell
/// is locked meanwhile goes by itself and doesn't come back.
#[test]
fn a_menu_goes_with_a_press_outside_or_with_its_cell() {
    let mut rt = models();
    let sol = of_model(SOL, DELEGATED);
    press(&mut rt, &sol);
    let find = find_key(pane(&rt, FIRST));
    let outside = rect_of(&rt, &find).unwrap();
    click(&mut rt, outside);
    settle(&mut rt, 3);
    assert!(!menu_is_open(&rt));
    assert_eq!(asked(&mut rt), Vec::<Value>::new());

    press(&mut rt, &sol);
    assert!(menu_is_open(&rt));
    let mut locked = sample(PAGE);
    let models = locked["models"].as_array_mut().unwrap();
    let row = models.iter_mut().find(|model| model["id"] == SOL).unwrap();
    row["tasks"][DELEGATED]["locked"] = json!("no_choice");
    page_changes(&mut rt, &locked);
    assert!(!menu_is_open(&rt));
    page_changes(&mut rt, &sample(PAGE));
    assert!(!menu_is_open(&rt), "it doesn't come back by itself");
}

#[test]
fn a_search_shows_what_it_finds_and_escape_empties_it() {
    let mut rt = models();
    let find = find_key(pane(&rt, FIRST));
    let at = find.clone();
    rt.update(move |_, tx| tx.focus(at, true));
    settle(&mut rt, 3);
    for letter in ["t", "e", "r", "r", "a"] {
        push(&mut rt, Key::Text(letter.into()));
    }
    assert!(says(&rt, "GPT-6.1 Terra") && says(&rt, "OpenAI"));
    assert!(!says(&rt, "Claude Opus 5.6") && !says(&rt, words::OTHER_MODELS));
    push(&mut rt, Key::Text("x".into()));
    assert!(says(&rt, "No model matches “terrax”."));
    push(&mut rt, Key::Escape);
    assert!(says(&rt, "Claude Opus 5.6"));
    assert_eq!(focused(&rt), Some(find));
}

/// The page with the OpenAI plan grown to `count` models that follow it.
fn with_models(count: usize) -> Value {
    let mut page = sample(PAGE);
    let models = page["models"].as_array_mut().unwrap();
    let like = models
        .iter()
        .find(|model| model["id"] == "xai/grok-4.7")
        .unwrap()
        .clone();
    let of_plan = models.iter().filter(|model| model["plan"] == "openai");
    for at in of_plan.count()..count {
        let mut model = like.clone();
        model["id"] = json!(format!("openai/extra-{at}"));
        model["name"] = json!(format!("Extra {at}"));
        model["plan"] = json!("openai");
        models.push(model);
    }
    page
}

#[test]
fn a_plan_with_more_than_twelve_models_folds_the_rest() {
    let mut rt = models_of(&with_models(13));
    let fold = At {
        row: RowId::Fold("openai".into()),
        task: DELEGATED.into(),
    };
    assert!(says(&rt, "Show 10 models") && !says(&rt, "Extra 7"));
    // By key: the button stands under the plan's last model, and what it
    // brings has the keyboard next.
    keyboard_to(&mut rt, &of_model("openai/gpt-6-luna", DELEGATED));
    push(&mut rt, Key::Down);
    assert_keyboard_at(&rt, &fold);
    push(&mut rt, Key::Enter);
    assert!(says(&rt, "GPT-6.1 Terra"));
    assert_keyboard_at(&rt, &of_model(TERRA, DELEGATED));
    keyboard_to(&mut rt, &fold);
    assert!(says(&rt, words::HIDE));
    push(&mut rt, Key::Enter);
    assert!(says(&rt, "Show 10 models") && !says(&rt, "Extra 7"));
    assert_keyboard_at(&rt, &fold);
    // By pointer.
    press(&mut rt, &fold);
    assert!(!says(&rt, "Show 10 models") && says(&rt, "GPT-6.1 Terra"));
}

/// The page with `count` tasks. The ones it adds are like the delegated work.
fn with_tasks(count: usize) -> Value {
    let mut page = sample(PAGE);
    let tasks = page["tasks"].as_array_mut().unwrap();
    let like = tasks.iter().find(|task| task["id"] == DELEGATED);
    let like = like.unwrap().clone();
    for at in tasks.len()..count {
        let mut task = like.clone();
        task["id"] = json!(format!("extra.task-{at}"));
        task["title"] = json!(format!("Extra task {at}"));
        tasks.push(task);
    }
    for list in ["plans", "models"] {
        for row in page[list].as_array_mut().unwrap() {
            let rule = row["tasks"][DELEGATED].clone();
            for at in 6..count {
                row["tasks"][format!("extra.task-{at}")] = rule.clone();
            }
        }
    }
    page
}

/// Where the element with this label stands across the window, and its
/// width.
#[track_caller]
fn across(rt: &Runtime<App>, label: &str) -> (f32, f32) {
    let found = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.label.as_deref() == Some(label));
    let [x, _, w, _] = found.unwrap_or_else(|| panic!("{label} isn't drawn")).rect;
    (x, w)
}

/// With many tasks they go off sideways. The models' names stay, and a cell
/// the keyboard comes to is never left under them.
#[test]
fn the_model_column_stays_while_the_tasks_move() {
    const COUNT: usize = 12;
    const PLAN: &str = "Anthropic. 1 of 2 sign-ins ready. New models follow this row.";
    let mut rt = models_in((980., 640.), &with_tasks(COUNT));
    let (pinned, chats) = (across(&rt, PLAN), across(&rt, "Fonso chats"));
    let table = rect_of(&rt, &table_key(pane(&rt, FIRST))).unwrap();
    keyboard_to(&mut rt, &of_model(OPUS, HEAD));
    push(&mut rt, Key::End);
    let columns: Vec<String> = with_tasks(COUNT)["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|task| task["id"].as_str().unwrap().to_owned())
        .collect();
    for (step, task) in columns.iter().rev().enumerate() {
        if step > 0 {
            push(&mut rt, Key::Left);
        }
        let at = of_model(OPUS, task);
        assert_keyboard_at(&rt, &at);
        let names = across(&rt, PLAN).0;
        assert!((names - pinned.0).abs() < 1., "the names stay in place");
        if step == 0 {
            assert!(across(&rt, "Fonso chats").0 < chats.0 - 50.);
        }
        let [x, _, w, _] = cell_at(&rt, &at).rect;
        assert!(x > pinned.0 + pinned.1 - 1., "{task} is under the names");
        assert!(x + w < table[0] + table[2] + 1., "{task} is off the edge");
    }
}

/// With a withdrawn list of models the table stands without scores.
#[test]
fn the_tab_stands_with_the_withdrawn_catalog() {
    let withdrawn =
        include_str!("../../../../../fixtures/route-settings-draft-3/page-withdrawn.reply.json");
    let mut rt = models_of(&sample(withdrawn));
    assert!(says(&rt, "Claude Opus 5.6") && !says(&rt, "2300"));
    bring(&mut rt, &of_model(RETIRED, HEAD));
    assert!(says(&rt, words::OTHER_MODELS));
}

/// While Settings' own draft of the module holds an edit, no cell takes a
/// press, but a place in an order still leads to its task.
#[test]
fn no_cell_works_while_advanced_holds_an_edit() {
    let mut rt = models();
    show_tab(&mut rt, Tab::Advanced);
    let sticky = json!("sticky");
    assert!(stage(&mut rt, FIRST, "/accounts/strategy", sticky));
    show_tab(&mut rt, Tab::Models);
    assert!(says(&rt, words::FINISH_IN_ADVANCED));
    asked_nothing_by_a_press(&mut rt, &of_model(SOL, DELEGATED));
    press(&mut rt, &of_model(SOL, SUMMARY));
    assert_eq!(views(&rt.state, FIRST).routing, RoutingPlace::task(SUMMARY));
}
