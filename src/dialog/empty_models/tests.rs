//! How New quick session and New Fonso stand while the program picked has no
//! model to offer, measured on the pictures drawn of them. A project's page in
//! the import is measured beside its own tests.

use rune::Runtime;

use crate::dialog::hire;
use crate::rail::quick_form;
use crate::screen_tests::{rect_of, settle, top_of, window_of};
use crate::state::App;

/// Fractions of a point, which text of another height leaves.
const EVEN: f32 = 0.6;

pub(crate) fn scene(name: &str, size: (f32, f32)) -> Runtime<App> {
    let show = crate::scene_table::picture_scenes()
        .iter()
        .find(|(held, _)| *held == name)
        .unwrap_or_else(|| panic!("no scene {name}"))
        .1;
    let mut rt = window_of(size);
    rt.update(|s, _| show(s));
    settle(&mut rt, 4);
    rt
}

/// Where the words `words` are drawn.
pub(crate) fn words_at(rt: &Runtime<App>, words: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|element| element.text.as_deref() == Some(words) && !element.exiting)
        .unwrap_or_else(|| panic!("{words:?} is drawn"))
        .rect
}

pub(crate) fn at(rt: &Runtime<App>, key: &str) -> [f32; 4] {
    rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"))
}

pub(crate) fn middle([_, y, _, h]: [f32; 4]) -> f32 {
    y + h / 2.
}

pub(crate) fn assert_level(one: [f32; 4], other: [f32; 4], what: &str) {
    let off = middle(one) - middle(other);
    assert!(off.abs() <= EVEN, "{what}: {off} points apart");
}

/// Checks that why there is no model, `words`, stands on one line with the
/// button `button`, under the field `program` and over its whole width.
pub(crate) fn assert_line_under(rt: &Runtime<App>, program: [f32; 4], words: &str, button: &str) {
    let [left, top, width, height] = program;
    let (words, button) = (words_at(rt, words), at(rt, button));
    assert_level(words, button, "the words and the button");
    assert!((words[0] - left).abs() <= EVEN, "{words:?} {program:?}");
    let end = button[0] + button[2];
    assert!(
        (end - (left + width)).abs() <= EVEN,
        "{button:?} {program:?}"
    );
    assert!((button[1] - (top + height) - 8.).abs() <= EVEN);
}

/// Nothing says that models are listed or asks to pick one.
pub(crate) fn assert_asks_for_no_model(rt: &Runtime<App>) {
    for element in rt.elements() {
        let words = element.text.as_deref().unwrap_or_default();
        let asks = ["are listed", "Pick a model", "Choose a model"];
        assert!(
            element.exiting || !asks.iter().any(|ask| words.contains(ask)),
            "{words:?}"
        );
    }
}

#[test]
fn a_program_without_a_model_has_the_whole_width_and_one_line_under_it() {
    for size in [(1280., 900.), (980., 689.)] {
        for (reason, words) in [
            (
                "no-login-fits",
                "No sign-in or key here works with Model Runner.",
            ),
            (
                "switched-off",
                "Your model settings leave no model for Model Runner.",
            ),
        ] {
            let rt = scene(&format!("quick-form-{reason}"), size);
            let program = at(&rt, quick_form::RUNNER);
            let over = at(&rt, quick_form::PROJECT);
            assert_eq!([program[0], program[2]], [over[0], over[2]], "{reason}");
            assert_line_under(&rt, program, words, quick_form::NO_MODEL_OPEN);
            assert_asks_for_no_model(&rt);

            let words = words.replace("Model Runner", "OpenCode 2");
            let rt = scene(&format!("newalf-hire-{reason}"), size);
            let program = at(&rt, hire::HARNESS);
            let over = at(&rt, hire::NAME);
            assert_eq!([program[0], program[2]], [over[0], over[2]], "{reason}");
            assert_eq!(program[3], over[3], "as high as the fields over it");
            assert_line_under(&rt, program, &words, "hire-empty-models-open");
            assert_asks_for_no_model(&rt);
        }
    }
}

/// The vault keeps the keys from routing: the program has the whole width all
/// the same, and the button that asks to allow them stands within it, beside
/// the reason or under it.
#[test]
fn keys_that_routing_may_not_see_are_said_under_the_whole_program_too() {
    for (name, program, over, button) in [
        (
            "quick-form-keys-withheld",
            quick_form::RUNNER,
            quick_form::PROJECT,
            "quick-keys-withheld",
        ),
        (
            "newalf-hire-keys-withheld",
            hire::HARNESS,
            hire::NAME,
            "hire-keys-withheld",
        ),
    ] {
        let rt = scene(name, (1280., 900.));
        let (program, over, button) = (at(&rt, program), at(&rt, over), at(&rt, button));
        assert_eq!([program[0], program[2]], [over[0], over[2]], "{name}");
        assert!(button[1] >= program[1] + program[3] + 7.4, "{name}");
        assert!(button[0] >= program[0] - EVEN, "{name}");
        assert!(button[0] + button[2] <= program[0] + program[2] + EVEN);
        assert_asks_for_no_model(&rt);
    }
}

/// The program's menu has the look of the fields around it.
#[test]
fn the_program_menu_has_the_border_of_the_fields_around_it() {
    let rt = scene("newalf-hire-no-login-fits", (1280., 900.));
    let border = |key: &str| {
        rt.elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
            .unwrap()
            .border_color
    };
    assert_eq!(border(hire::HARNESS), border(hire::NAME));
    assert!(border(hire::HARNESS).is_some());
}

/// Every caption stands level with the first control or the first line of its
/// row, with a model and without one.
#[test]
fn every_caption_is_level_with_the_first_thing_in_its_row() {
    for name in ["quick-form-no-project", "quick-form-no-login-fits"] {
        let rt = scene(name, (1280., 900.));
        for (caption, key) in [
            (quick_form::COMPUTER_LABEL, quick_form::COMPUTER),
            (quick_form::PROJECT_LABEL, quick_form::PROJECT),
            (quick_form::FOLDER_LABEL, quick_form::ANY_FOLDER),
            (quick_form::RUNS_ON, quick_form::RUNNER),
            (quick_form::PERSONA_LABEL, quick_form::BAR),
        ] {
            assert_level(words_at(&rt, caption), at(&rt, key), caption);
        }
    }
    for name in ["newalf-hire", "newalf-hire-no-login-fits"] {
        let rt = scene(name, (1280., 900.));
        let purpose = rt.text_line(hire::PURPOSE, 0).expect("the purpose").rect;
        assert_level(words_at(&rt, "In charge of"), purpose, "In charge of");
        for (caption, key) in [
            ("Name", hire::NAME),
            ("Avatar", hire::AVATAR),
            ("Persona", hire::PERSONA),
            ("Runs on", hire::HARNESS),
        ] {
            assert_level(words_at(&rt, caption), at(&rt, key), caption);
        }
        for (caption, words) in [
            ("Persona", "SWE head"),
            ("Starts in", "~/Work/Projects/phrasebook"),
        ] {
            assert_level(words_at(&rt, caption), words_at(&rt, words), caption);
        }
    }
}

fn form_of(rt: &Runtime<App>) -> alfonso_core::panes::quick_sessions::OpenDraftId {
    use crate::source::quick_sessions::area::{Showing, showing};
    let Some(Showing::Form(id)) = showing(&rt.state, crate::state::FIRST) else {
        panic!("a form");
    };
    id
}

/// While the list is read a form stands as with models. Once there turns out
/// to be none, nothing over the line about it moves, and in New Fonso
/// nothing at all.
#[test]
fn a_form_keeps_its_place_when_there_turns_out_to_be_no_model() {
    let size = (1280., 900.);
    let mut reading = scene("quick-form-no-project", size);
    let form = form_of(&reading);
    // The sample holds no list for this one.
    reading.update(move |s, _| crate::source::quick_sessions::forms::pick_runner(s, form, 0));
    settle(&mut reading, 4);
    assert!(top_of(&reading, quick_form::READING_MODELS).is_some());
    let with = scene("quick-form-no-project", size);
    let without = scene("quick-form-no-login-fits", size);
    let over = [
        quick_form::COMPUTER,
        quick_form::PROJECT,
        quick_form::RUNNER,
    ];
    for rt in [&reading, &without] {
        let title = crate::rail::quick_area::FORM_TITLE;
        assert_eq!(top_of(rt, title), top_of(&with, title));
        for key in over {
            let (now, before) = (at(rt, key), at(&with, key));
            assert!((now[1] - before[1]).abs() <= EVEN, "{key}");
        }
    }
    let box_top = |rt: &Runtime<App>| at(rt, quick_form::COMPOSER)[1];
    assert!((box_top(&reading) - box_top(&with)).abs() <= EVEN);
    assert!((box_top(&without) - box_top(&with) - 36.).abs() <= EVEN);

    // Models that come after the line stood there move nothing back.
    let mut later = without;
    let form = form_of(&later);
    later.update(move |s, _| {
        let picks = crate::source::quick_sessions::forms::form(s, form).unwrap();
        let owner = picks.picks().owner.clone().unwrap();
        crate::source::quick_sessions::scene::read(s, form, owner.as_str());
    });
    settle(&mut later, 4);
    assert!(rect_of(&later, quick_form::NO_MODEL_OPEN).is_none());
    assert!((box_top(&later) - box_top(&with) - 36.).abs() <= EVEN);
    let title = crate::rail::quick_area::FORM_TITLE;
    assert_eq!(top_of(&later, title), top_of(&with, title));

    let with = scene("newalf-hire", size);
    let without = scene("newalf-hire-no-login-fits", size);
    let mut reading = scene("newalf-hire", size);
    reading.update(|s, _| hire::scenes::reads_models(s));
    settle(&mut reading, 4);
    assert!(top_of(&reading, "Reading the models it can run…").is_some());
    assert_asks_for_no_model(&reading);
    for rt in [&reading, &without] {
        for key in [hire::NAME, hire::HARNESS, hire::HIRE] {
            assert_eq!(at(rt, key)[1], at(&with, key)[1], "{key}");
        }
        let words = "The project’s only folder.";
        assert_eq!(top_of(rt, words), top_of(&with, words));
    }
}
