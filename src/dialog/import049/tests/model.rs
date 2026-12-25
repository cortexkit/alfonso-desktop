//! The dialog a card's model is chosen in, over the sheet: opened, searched,
//! taken from and closed by keys, with the keyboard back on the card's field
//! and the names typed before still there.

use alfonso_core::panes::details_dialog::harness::{Listing, offered};

use super::*;
use crate::dialog::agent_scenes::billed_choices;
use crate::dialog::choose_model;
use crate::dialog::model::{CANCEL, OPTIONS, SEARCH};

fn dialog_open(rt: &Runtime<App>) -> bool {
    matches!(
        *rt.state.windows.first().dialog,
        Some(Dialog::ChooseModel(_))
    )
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)?
        .key
}

fn tap(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent::from(key));
    settle(rt, 3);
}

/// Opens the dialog from the first card's field by Return.
#[track_caller]
fn open_by_key(rt: &mut Runtime<App>) {
    rt.update(|_, tx| tx.focus(model_key(0), true));
    settle(rt, 2);
    tap(rt, Key::Enter);
    assert!(dialog_open(rt), "Return opens the dialog");
    assert_eq!(focused(rt).as_deref(), Some(SEARCH));
}

/// The first card's name and the model it starts on.
fn first_card(rt: &Runtime<App>) -> (String, String) {
    let sheet = opened(&rt.state, crate::state::FIRST).expect("the sheet");
    let one = &sheet.setup.projects[0].alfonsos[0];
    let model = setup::model(&rt.state.data.import049.models, one).expect("a model");
    (one.name.clone(), model.model.clone())
}

#[test]
fn a_cards_model_is_chosen_by_keys_over_the_sheet() {
    let (mut rt, sent) = window(Stage::Project(0), None, Watch::Run(name_conflict_run()));
    rt.update(|s, _| {
        let list = billed_choices(&[
            ("anthropic", "claude-opus-4-7", "subscription"),
            ("openai", "gpt-6-luna", "subscription"),
            ("openai-platform", "gpt-6-luna", "per_token"),
        ]);
        s.data
            .import049
            .models
            .insert("opencode2".into(), Listing::Read(offered(list)));
    });
    settle(&mut rt, 2);
    rt.update(|_, tx| tx.focus(name_key(0), true));
    settle(&mut rt, 2);
    tap(&mut rt, Key::End);
    tap(&mut rt, Key::Text(" Two".into()));
    let (name, model) = first_card(&rt);
    assert!(name.ends_with(" Two"), "{name:?}");
    assert_eq!(model, "claude-opus-4-7");

    open_by_key(&mut rt);
    assert!(
        rect_of(&rt, OPTIONS).is_none(),
        "an import names no effort, so none is offered"
    );
    tap(&mut rt, Key::Text("luna".into()));
    tap(&mut rt, Key::Enter);
    assert!(!dialog_open(&rt));
    assert_eq!(first_card(&rt), (name.clone(), "gpt-6-luna".into()));
    assert_eq!(focused(&rt), Some(model_key(0)));

    // Esc empties the search and then closes; Cancel closes at once.
    open_by_key(&mut rt);
    tap(&mut rt, Key::Text("opus".into()));
    tap(&mut rt, Key::Escape);
    assert!(dialog_open(&rt));
    tap(&mut rt, Key::Escape);
    assert!(!dialog_open(&rt));
    assert_eq!(focused(&rt), Some(model_key(0)));
    open_by_key(&mut rt);
    tap(&mut rt, Key::Up);
    assert_eq!(
        choose_model::picked(&rt.state, crate::state::FIRST).as_deref(),
        Some("Claude Opus 4.7")
    );
    rt.frame(1.);
    press(&mut rt, CANCEL);
    assert!(!dialog_open(&rt));
    assert_eq!(first_card(&rt), (name, "gpt-6-luna".into()));
    assert!(sent_of(&sent, Op::CoreImportStart).is_empty());
}

/// Another dialog in the place of the one over the sheet leaves the sheet's
/// picks in its window, as it does when the sheet itself is replaced.
#[test]
fn a_dialog_in_place_of_the_models_keeps_what_the_sheet_held() {
    let (mut rt, _) = window(Stage::Project(0), None, Watch::Run(name_conflict_run()));
    let (name, _) = first_card(&rt);
    open_by_key(&mut rt);
    rt.update(|s, _| {
        s.open_dialog(
            crate::state::FIRST,
            Dialog::SettingsProtection("cover".into()),
        );
    });
    settle(&mut rt, 2);
    rt.update(|s, tx| {
        s.close_dialog(crate::state::FIRST);
        open(s, tx);
    });
    settle(&mut rt, 2);
    assert_eq!(first_card(&rt).0, name);
}
