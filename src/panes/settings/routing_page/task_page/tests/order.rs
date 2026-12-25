//! A task with the person's own order: moved by its buttons, by Alt with the
//! arrow keys and by dragging, always as the whole list of served values.

use super::super::order::{ADD, entry_part, grip_part, level_part, move_part, remove_part};
use super::*;

const ROWS: [&str; 3] = [
    "1. Claude Sonnet 5.5, High thinking, Google, No sign-in",
    "2. GPT-6.2 Sol (OpenAI), High thinking, OpenAI",
    "3. example/retired-model, High thinking, Example, Retired",
];

/// The page with its order as `values`.
fn ordered(values: &[&str]) -> Value {
    page_with(|page| {
        let entries = &mut row(page, "tasks", SUMMARY)["order"]["entries"];
        let served = entries.as_array().unwrap().clone();
        let entry = |value: &&str| {
            let known = served.iter().find(|entry| entry["value"] == **value);
            known.cloned().unwrap_or_else(|| {
                let (model, variant) = value.rsplit_once(':').unwrap_or((*value, ""));
                let variant = (!variant.is_empty()).then_some(variant);
                json!({"value": value, "model": model, "variant": variant,
                       "state": "ready", "reason": null})
            })
        };
        *entries = values.iter().map(entry).collect();
    })
}

/// The page of the chat summaries with the models their order can hold.
fn opened_with_offers() -> Runtime<App> {
    let mut rt = opened(SUMMARY, &sample(PAGE));
    offer(&mut rt, Some(offers()));
    rt
}

#[test]
fn the_buttons_move_and_take_out_with_the_exact_served_values() {
    let mut rt = opened_with_offers();
    assert_eq!(names_in_order(&rt), ROWS);
    // Rules for models aren't shown beside an order.
    assert!(!draws(&rt, &part(&rt, super::super::models::FOLD)));
    assert!(!on(&rt, &move_part(0, true)) && !on(&rt, &move_part(2, false)));

    press(&mut rt, &move_part(1, true));
    // The order asked for shows at once. Until its reply it takes no press.
    let first = names_in_order(&rt);
    assert_eq!(first[0], "1. GPT-6.2 Sol (OpenAI), High thinking, OpenAI");
    assert_eq!(focused(&rt), Some(part(&rt, &entry_part(0))));
    for shut in [
        move_part(1, true),
        remove_part(0),
        level_part(0),
        ADD.to_owned(),
    ] {
        press(&mut rt, &shut);
    }
    focus(&mut rt, &entry_part(0));
    push_with(&mut rt, Key::Down, alt());
    let moved = [SOL_HIGH, SONNET_HIGH, RETIRED_HIGH];
    assert_eq!(answered(&mut rt, &ordered(&moved)), order_of(&moved));

    // The entries that can't run stay until they are taken out.
    assert_eq!(names_in_order(&rt), first);
    press(&mut rt, &remove_part(2));
    assert_eq!(focused(&rt), Some(part(&rt, &entry_part(1))));
    let left = [SOL_HIGH, SONNET_HIGH];
    assert_eq!(answered(&mut rt, &ordered(&left)), order_of(&left));
    assert_eq!(names_in_order(&rt).len(), 2);
}

#[test]
fn alt_with_the_arrow_keys_moves_the_entry_and_keeps_the_keyboard_on_it() {
    let mut rt = opened_with_offers();
    focus(&mut rt, &entry_part(2));
    push_with(&mut rt, Key::Up, Mods::default());
    push_with(&mut rt, Key::Down, alt());
    assert_eq!(changes(&mut rt), Vec::<Value>::new(), "it is the last one");
    push_with(&mut rt, Key::Up, alt());
    let moved = [SONNET_HIGH, RETIRED_HIGH, SOL_HIGH];
    assert_eq!(answered(&mut rt, &ordered(&moved)), order_of(&moved));
    assert_eq!(focused(&rt), Some(part(&rt, &entry_part(1))));
    push_with(&mut rt, Key::Up, alt());
    let moved = [RETIRED_HIGH, SONNET_HIGH, SOL_HIGH];
    assert_eq!(answered(&mut rt, &ordered(&moved)), order_of(&moved));
    assert_eq!(focused(&rt), Some(part(&rt, &entry_part(0))));

    // Also from a button in the row, for whoever has the keyboard there.
    focus(&mut rt, &remove_part(0));
    push_with(&mut rt, Key::Down, alt());
    assert_eq!(
        changes(&mut rt),
        [order_of(&[SONNET_HIGH, RETIRED_HIGH, SOL_HIGH])]
    );
}

/// The middle of the grip of the entry at `at`.
#[track_caller]
fn grip(rt: &mut Runtime<App>, at: usize) -> [f32; 2] {
    let [x, y, w, h] = bring(rt, &grip_part(at));
    [x + w / 2., y + h / 2.]
}

/// The pointer takes the first entry and carries it under the last one.
fn carried(rt: &mut Runtime<App>) -> [f32; 2] {
    let [x, y] = grip(rt, 0);
    let last = element(rt, &part(rt, &entry_part(2))).rect;
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    settle(rt, 2);
    let end = [x, last[1] + last[3] - 2.];
    rt.pointer_move(end[0], end[1]);
    settle(rt, 2);
    end
}

#[test]
fn an_entry_is_dragged_to_where_it_is_let_go() {
    let mut rt = opened_with_offers();
    let [x, y] = carried(&mut rt);
    assert_eq!(changes(&mut rt), Vec::<Value>::new(), "nothing yet");
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    let moved = [SOL_HIGH, RETIRED_HIGH, SONNET_HIGH];
    assert_eq!(answered(&mut rt, &ordered(&moved)), order_of(&moved));

    // Back where it was, and given up with Escape, it moves nothing.
    let [x, y] = grip(&mut rt, 1);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x, y + 40.);
    rt.pointer_move(x, y + 1.);
    rt.pointer_up(x, y + 1.);
    settle(&mut rt, 3);
    let [x, y] = carried(&mut rt);
    push_with(&mut rt, Key::Escape, Mods::default());
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert_eq!(changes(&mut rt), Vec::<Value>::new());
}

/// The page is read again while the pointer holds an entry: the drop sends
/// nothing, also when the reply shows the same order.
#[test]
fn a_drop_sends_nothing_after_the_page_was_read_again() {
    let mut rt = opened_with_offers();
    let id = due(&mut rt);
    let [x, y] = carried(&mut rt);
    reply(&mut rt, id, &sample(PAGE));
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert_eq!(changes(&mut rt), Vec::<Value>::new());
    // The next drag counts again.
    let [x, y] = carried(&mut rt);
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert_eq!(
        changes(&mut rt),
        [order_of(&[SOL_HIGH, RETIRED_HIGH, SONNET_HIGH])]
    );
}

/// Until the choices are read only the thinking levels and adding are off.
#[test]
fn without_the_choices_an_order_is_still_moved_and_taken_from() {
    let mut rt = opened(SUMMARY, &sample(PAGE));
    let off = |rt: &Runtime<App>| {
        assert!(!on(rt, ADD) && !on(rt, &level_part(1)));
        assert!(on(rt, &move_part(1, true)) && on(rt, &remove_part(1)));
        assert_eq!(names_in_order(rt), ROWS);
    };
    assert!(says(&rt, words::READING_MODELS));
    off(&rt);
    offer(&mut rt, None);
    assert!(says(&rt, words::MODELS_FAILED) && !says(&rt, words::READING_MODELS));
    off(&rt);
    press(&mut rt, "order-again");
    assert!(says(&rt, words::READING_MODELS));
    offer(&mut rt, None);
    press(&mut rt, &remove_part(0));
    let left = [SOL_HIGH, RETIRED_HIGH];
    assert_eq!(answered(&mut rt, &ordered(&left)), order_of(&left));

    // They come at last.
    press(&mut rt, "order-again");
    offer(&mut rt, Some(offers()));
    assert!(on(&rt, ADD) && on(&rt, &level_part(0)));
    assert!(!says(&rt, words::MODELS_FAILED));
    assert!(!draws(&rt, &part(&rt, "order-again")));
    // The retired one isn't among them, so its level has no choice.
    assert!(!on(&rt, &level_part(1)));
    assert_eq!(
        spoken(&rt, &level_part(1)),
        "example/retired-model, Thinking level: High thinking"
    );
}

#[test]
fn with_nothing_left_to_add_the_button_is_off() {
    let mut rt = opened(SUMMARY, &sample(PAGE));
    offer(&mut rt, Some(json!([])));
    assert!(!on(&rt, ADD));
    assert!(!says(&rt, words::MODELS_FAILED) && !says(&rt, words::READING_MODELS));
    assert!(on(&rt, &move_part(0, false)));
}

#[test]
fn a_thinking_level_is_picked_from_the_served_ones() {
    let mut rt = opened_with_offers();
    press(&mut rt, &level_part(1));
    choose(&mut rt, 1);
    assert_eq!(changes(&mut rt), Vec::<Value>::new(), "it has that level");
    press(&mut rt, &level_part(1));
    choose(&mut rt, 0);
    assert_eq!(
        names_in_order(&rt)[1],
        "2. GPT-6.2 Sol (OpenAI), Default, OpenAI"
    );
    let default = [SONNET_HIGH, SOL, RETIRED_HIGH];
    assert_eq!(answered(&mut rt, &ordered(&default)), order_of(&default));
}

/// Terra can run as it is, so it joins at once. Grok has named levels only,
/// and nothing is asked for before one is picked.
#[test]
fn a_model_joins_at_its_end_and_one_with_named_levels_asks_for_one_first() {
    let mut rt = opened_with_offers();
    press(&mut rt, ADD);
    click_on(&mut rt, "picker-row-0");
    assert_eq!(names_in_order(&rt)[3], "4. GPT-6.1 Terra, Default, OpenAI");
    let more = [SONNET_HIGH, SOL_HIGH, RETIRED_HIGH, TERRA];
    assert_eq!(answered(&mut rt, &ordered(&more)), order_of(&more));

    press(&mut rt, ADD);
    click_on(&mut rt, "picker-row-0");
    assert_eq!(changes(&mut rt), Vec::<Value>::new());
    assert!(menu_open(&rt, FIRST), "its levels are offered");
    assert!(labelled(&rt, "Low thinking").is_some());
    choose(&mut rt, 1);
    let more = [
        SONNET_HIGH,
        SOL_HIGH,
        RETIRED_HIGH,
        TERRA,
        "xai/grok-4.7:high",
    ];
    assert_eq!(changes(&mut rt), [order_of(&more)]);
}

#[test]
fn a_locked_order_says_why_and_sends_nothing() {
    let page = page_with(|page| {
        row(page, "tasks", SUMMARY)["order"]["locked"] = json!("set_for_all_computers");
    });
    let mut rt = opened(SUMMARY, &page);
    offer(&mut rt, Some(offers()));
    assert!(says(&rt, "Set for all your computers."));
    for shut in [
        move_part(1, true),
        remove_part(0),
        level_part(1),
        ADD.to_owned(),
    ] {
        assert!(!on(&rt, &shut), "{shut}");
        press(&mut rt, &shut);
    }
    focus(&mut rt, &entry_part(0));
    push_with(&mut rt, Key::Down, alt());
    let [x, y] = carried(&mut rt);
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert_eq!(changes(&mut rt), Vec::<Value>::new());
    // The choice between automatic and the order beside it stays live.
    assert!(on(&rt, &super::super::control::segment_part(MODE, 0)));
}

#[test]
fn a_refused_order_comes_back_with_the_reason_under_it() {
    let mut rt = opened_with_offers();
    press(&mut rt, &move_part(1, true));
    let pages = sent(&mut rt).pages;
    let id = pages[0].0;
    rt.update(move |s, _| {
        wire::fail_page(s, id, Failure::InvalidChange(None));
    });
    settle(&mut rt, 3);
    assert_eq!(names_in_order(&rt), ROWS);
    assert!(says(&rt, "That isn\u{2019}t possible here."));
    assert!(on(&rt, &move_part(1, true)));
}
