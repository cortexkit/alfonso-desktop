//! Check the wording and controls in every project budget example at three
//! window sizes. Drawing a sample must never send or save a change.

use rune::Runtime;

use super::*;
use crate::dialog::budget::APPLY;
use crate::dialog::budget::named::{AGAIN, table_key};
use crate::panes::analytics::budget_named::restore_key;
use crate::screen_tests::{rect_of, settle, window_of};
use crate::source::settings_reads::Request;

/// The reference windows, in points.
const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];

fn draw(state: State, size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, _| {
        s.settings_reads.calls = Some(Vec::new());
        lists(s, state);
    });
    settle(&mut rt, 4);
    rt
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|element| element.text.as_deref() == Some(words) && !element.exiting)
}

/// Whether the control keyed `key` is drawn and the keyboard reaches it.
fn live(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|element| element.key.as_deref() == Some(key) && element.focusable && !element.exiting)
}

/// The text each state must show.
fn words(state: State) -> &'static [&'static str] {
    match state {
        State::Following => &["Shared. This computer follows changes to project budgets."],
        State::Local => &[
            "Set here. Shared changes to project budgets don\u{2019}t apply on this computer.",
            "Studio \u{b7} Shared: $10/day",
            "Studio \u{b7} Shared: $6/day",
        ],
        State::EditLocal => &[
            "Shared. Editing one project here makes all project budgets local.",
            "This computer",
            "Other project limits will be copied as they are.",
            "1 unsaved change \u{b7} This computer",
            "Billing \u{b7} Daily limit: $10.00 \u{2192} $15.00",
        ],
        State::ReviewLocal => &[
            "Use local project budgets?",
            "Billing goes from $10 to $15 a day.",
            "This computer will copy all three shared project budgets, then change \
             Billing\u{2019}s daily limit. No other computer will change.",
            "Project \u{b7} Studio",
            "Shared now",
            "On this computer",
            "Billing \u{b7} daily",
            "Billing \u{b7} monthly",
            "Website \u{b7} daily / monthly",
            "Design \u{b7} daily / monthly",
            "$5 / $12",
            "$7 / $18",
            "All projects will use local limits. This computer won\u{2019}t follow new or \
             updated shared project budgets until you switch back.",
            "Back",
            "Use local budgets",
        ],
        State::Stale => &[
            "Shared project budgets changed",
            "Website\u{2019}s daily limit changed from $5 to $6.",
            "Nothing was saved. Your $15 daily limit for Billing is still in the draft. \
             Review again to see the updated budgets before making a local copy.",
            "Back",
            "Review again",
        ],
        State::FreshReview => &[
            "Use local project budgets?",
            "Billing goes from $10 to $15 a day.",
            "This copy includes the new $6 daily limit for Website. No other computer will \
             change.",
            "$6 / $12",
            "Use local budgets",
        ],
        State::Restore => &[
            "Use shared project budgets?",
            "Two daily limits will change here.",
            "This computer will discard its local project budgets and follow current and \
             future shared limits for every project.",
            "On this computer",
            "Shared now",
            "Billing \u{b7} daily",
            "Website \u{b7} daily",
            "Design and all monthly limits have the same amounts. Other budget categories \
             won\u{2019}t change.",
            "Cancel",
            "Use shared budgets",
        ],
    }
}

#[test]
fn every_picture_has_the_expected_words_and_sends_nothing() {
    for (state, _) in State::ALL {
        for size in SIZES {
            let rt = draw(state, size);
            let at = format!("{} at {size:?}", state.scene());
            for words in words(state) {
                assert!(shows(&rt, words), "{at} says {words:?}");
            }
            let calls = rt.state.settings_reads.calls.as_deref().unwrap_or_default();
            assert!(
                !calls.iter().any(|call| matches!(
                    call,
                    Request::LevelPlan { .. } | Request::LevelApply { .. } | Request::Discard(_)
                )),
                "{at} sends nothing: {calls:?}"
            );
            let table = rect_of(&rt, &table_key(Category::Project)).is_some();
            let reviewing = matches!(
                state,
                State::ReviewLocal | State::FreshReview | State::Restore
            );
            assert_eq!(
                table, reviewing,
                "{at} shows the comparison only in a review"
            );
            assert_eq!(
                live(&rt, APPLY),
                reviewing,
                "{at} offers its approval only in a review"
            );
            assert_eq!(live(&rt, AGAIN), state == State::Stale, "{at}");
            let pane = budget_edit::pane_of(&rt.state, rt.state.windows.first_id()).unwrap();
            let restore = rect_of(&rt, &restore_key(pane, Category::Project)).is_some();
            assert_eq!(
                restore,
                matches!(state, State::Local | State::Restore),
                "{at} offers the switch back only where this computer keeps its own list"
            );
        }
    }
}

#[test]
fn the_list_and_its_review_use_readable_captions() {
    use crate::palette::{Palette, Theme};

    let mut faint = Vec::new();
    for theme in [Theme::DEFAULT_LIGHT, Theme::WARM_LIGHT] {
        for (state, caption) in [
            (
                State::Following,
                "Shared. This computer follows changes to project budgets.",
            ),
            (State::ReviewLocal, "On this computer"),
            (State::Restore, "Shared now"),
        ] {
            let mut rt = window_of((1280., 800.));
            rt.update(move |s, _| {
                *s.palette = Palette::of(&theme);
                lists(s, state);
            });
            settle(&mut rt, 4);
            let ground = if state == State::Following {
                rt.state.palette.sheet_2
            } else {
                rt.state.palette.table_head
            };
            let elements = rt.elements();
            let label = elements
                .iter()
                .find(|element| element.text.as_deref() == Some(caption) && !element.exiting)
                .expect("the caption is drawn");
            let a = label.text_color.unwrap().luminance();
            let b = ground.luminance();
            let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
            if ratio < 4.5 {
                faint.push(format!("{caption}: {ratio:.2}:1"));
            }
        }
    }
    assert!(faint.is_empty(), "{}", faint.join(", "));
}

#[test]
fn the_long_names_picture_keeps_its_controls_in_sight() {
    let mut rt = window_of((980., 640.));
    rt.update(|s, _| long_names(s));
    settle(&mut rt, 4);
    assert!(shows(&rt, "Use shared project budgets?"));
    assert!(live(&rt, APPLY));
    let [x, _, w, _] = rect_of(&rt, APPLY).expect("the approval is drawn");
    assert!(x + w <= 980., "the approval stays in the window");
    // A long name wraps in its own column, clear of the amounts.
    let line = format!("{}-lines-0", table_key(Category::Project));
    let [name_x, _, name_w, _] = rect_of(&rt, &format!("{line}-name")).expect("the name");
    let [before_x, _, before_w, _] = rect_of(&rt, &format!("{line}-before")).expect("the amount");
    let [after_x, ..] = rect_of(&rt, &format!("{line}-after")).expect("the new amount");
    assert!(
        name_x + name_w <= before_x,
        "the name stops before the amount"
    );
    assert!(before_x + before_w <= after_x, "the amounts stay apart");
}
