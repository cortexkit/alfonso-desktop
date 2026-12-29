//! The review dialog over a module's pages: it opens from Review…, holds
//! the keyboard while the plan is made, shows both sides of each change and
//! its exact path behind a disclosure, applies once by keyboard through the
//! input gate, and gives back an unsent plan however it closes, keeping the
//! draft. After the saved settings changed, it compares them with the draft
//! and Revise draft… moves the draft without planning anything.

use alfonso_core::panes::settings::levels::Read;
use alfonso_core::panes::settings::review::{ApplyAnswer, PlanAnswer, PlanId};
use alfonso_core::wire::settings::EditAction;
use serde_json::json;

use super::edits::{action_at, enter, ready, type_over, value, wait_for};
use super::*;
use crate::dialog::Dialog;
use crate::dialog::settings_review::{self as dialog, Shows};
use crate::source::settings_reads::{take_level_apply, take_level_plan, take_registry, take_shows};

fn reader() -> DraftKey {
    DraftKey::new(sample::READER, Level::User)
}

/// What the review dialog over the first window shows, while one is on top.
fn on_top(rt: &Runtime<App>) -> Option<Shows> {
    match &*rt.state.windows.first().dialog {
        Some(Dialog::SettingsReview(opened)) => Some(opened.shows.clone()),
        _ => None,
    }
}

fn plans(rt: &Runtime<App>) -> Vec<PlanId> {
    calls(rt)
        .iter()
        .filter_map(|call| match call {
            Request::LevelPlan { id, .. } => Some(id.clone()),
            _ => None,
        })
        .collect()
}

fn applies(rt: &Runtime<App>) -> usize {
    calls(rt)
        .iter()
        .filter(|call| matches!(call, Request::LevelApply { .. }))
        .count()
}

fn discards(rt: &Runtime<App>) -> usize {
    calls(rt)
        .iter()
        .filter(|call| matches!(call, Request::Discard(_)))
        .count()
}

fn reads_of(rt: &Runtime<App>, key: &DraftKey) -> Vec<Read> {
    calls(rt)
        .iter()
        .filter_map(|call| match call {
            Request::Shows(read) if read.key() == key => Some(read.clone()),
            _ => None,
        })
        .collect()
}

fn label_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key))
        .and_then(|element| element.label)
}

/// Whether a group the dialog draws reads aloud with every one of `words`.
fn group_says(rt: &Runtime<App>, words: &[&str]) -> bool {
    rt.elements().iter().any(|element| {
        element.role == "group"
            && element
                .label
                .as_deref()
                .is_some_and(|label| words.iter().all(|word| label.contains(word)))
    })
}

/// The sample reader's limit set to 5, and Review… pressed: the dialog is
/// open and its one plan request out.
fn reviewing() -> (Runtime<App>, PlanId) {
    let mut rt = ready(sample::READER);
    let field = value(&rt, "/limit");
    type_over(&mut rt, &field, "5");
    enter(&mut rt, review::REVIEW);
    wait_for(&mut rt, |rt| on_top(rt).is_some());
    let [id] = plans(&rt).try_into().expect("one plan request");
    (rt, id)
}

/// The same, with the plan in and Apply holding the keyboard.
fn reviewed() -> (Runtime<App>, PlanId) {
    let (mut rt, id) = reviewing();
    let answered = id.clone();
    rt.update(move |s, _| {
        take_level_plan(
            &mut s.data,
            &answered,
            PlanAnswer::Plan(sample::limit_plan(5)),
        )
    });
    wait_for(&mut rt, |rt| focused(rt, dialog::APPLY));
    (rt, id)
}

/// While the plan is made the keyboard is inside the review, so a second
/// Return neither closes it nor reaches Discard. When the plan comes the
/// keyboard goes to Apply, which says what it applies and where; the
/// change shows what is saved beside the draft; and one Return there sends
/// one approval, authorized once at the gate. Once applied the dialog
/// closes and the keyboard is back on the pane.
#[test]
fn settings_review_holds_the_keyboard_then_applies_once_by_keyboard() {
    let (mut rt, id) = reviewing();
    assert_eq!(on_top(&rt), Some(Shows::Review(id.clone())));
    wait_for(&mut rt, |rt| focused(rt, dialog::STATUS));
    push(&mut rt, Key::Enter);
    assert!(on_top(&rt).is_some(), "a second Return closes nothing");
    assert_eq!(
        action_at(&rt, "/limit"),
        Some(EditAction::Set(json!(5))),
        "and discards nothing"
    );
    rt.update(move |s, _| {
        take_level_plan(&mut s.data, &id, PlanAnswer::Plan(sample::limit_plan(5)))
    });
    wait_for(&mut rt, |rt| focused(rt, dialog::APPLY));
    let target = review::target(&rt.state, crate::state::FIRST, &reader());
    assert_eq!(
        label_of(&rt, dialog::APPLY),
        Some(format!("{}, {target}", words::apply_changes(1)))
    );
    assert!(group_says(&rt, &["Saved: 4", "Your draft: 5", "Set here"]));
    assert!(has(&rt, words::SAVED) && has(&rt, words::YOUR_DRAFT));
    push(&mut rt, Key::Enter);
    let sent: Vec<_> = calls(&rt)
        .iter()
        .filter_map(|call| match call {
            Request::LevelApply { id, operation } => Some((id.clone(), operation.clone())),
            _ => None,
        })
        .collect();
    let [(sent, operation)] = sent.try_into().expect("one approval");
    assert_eq!(crate::gate::take_authorized(), [operation]);
    rt.update(move |s, _| take_level_apply(&mut s.data, &sent, ApplyAnswer::Applied));
    wait_for(&mut rt, |rt| on_top(rt).is_none());
    let pane = crate::holder::pane_key(pane_id(&rt.state));
    wait_for(&mut rt, |rt| focused(rt, &pane));
    assert_eq!(applies(&rt), 1);
}

/// Back to editing closes the review and keeps the draft; the plan goes
/// back once, nothing is applied, and the keyboard is back on Review….
#[test]
fn settings_review_back_to_editing_keeps_the_draft_and_gives_the_plan_back_once() {
    let (mut rt, _) = reviewed();
    enter(&mut rt, dialog::BACK);
    wait_for(&mut rt, |rt| on_top(rt).is_none());
    wait_for(&mut rt, |rt| focused(rt, review::REVIEW));
    settle(&mut rt, 3);
    assert_eq!(action_at(&rt, "/limit"), Some(EditAction::Set(json!(5))));
    assert_eq!((applies(&rt), discards(&rt)), (0, 1));
    assert_eq!(Driver::level_review(&rt.state.data).unsent(), None);
}

/// Escape, and another dialog taking the review's place, each end the
/// unsent review and give its plan back once; the draft stays both times.
#[test]
fn settings_review_escape_or_another_dialog_in_its_place_gives_the_plan_back() {
    let (mut rt, _) = reviewed();
    push(&mut rt, Key::Escape);
    wait_for(&mut rt, |rt| on_top(rt).is_none());
    settle(&mut rt, 3);
    assert_eq!(discards(&rt), 1);
    assert_eq!(action_at(&rt, "/limit"), Some(EditAction::Set(json!(5))));

    enter(&mut rt, review::REVIEW);
    wait_for(&mut rt, |rt| plans(rt).len() == 2);
    let second = plans(&rt).pop().unwrap();
    rt.update(move |s, _| {
        take_level_plan(
            &mut s.data,
            &second,
            PlanAnswer::Plan(sample::limit_plan(5)),
        )
    });
    wait_for(&mut rt, |rt| rect_of(rt, dialog::APPLY).is_some());
    rt.update(|s, _| {
        s.open_dialog(
            crate::state::FIRST,
            Dialog::SettingsProtection("settings-protection".into()),
        )
    });
    settle(&mut rt, 3);
    assert_eq!(Driver::level_review(&rt.state.data).unsent(), None);
    assert_eq!((applies(&rt), discards(&rt)), (0, 2));
    assert_eq!(action_at(&rt, "/limit"), Some(EditAction::Set(json!(5))));
}

/// A review covered by another dialog keeps its plan, and a press where its
/// Apply is sends nothing; once it is on top again its Apply goes out once.
#[test]
fn settings_review_under_another_dialog_keeps_its_plan_and_takes_no_press() {
    let (mut rt, id) = reviewed();
    let apply = rect_of(&rt, dialog::APPLY).unwrap();
    rt.update(|s, _| {
        s.cover_with_reader(
            crate::state::FIRST,
            Dialog::SettingsProtection("settings-protection".into()),
            None,
        )
    });
    settle(&mut rt, 3);
    click(&mut rt, apply);
    settle(&mut rt, 3);
    assert_eq!(applies(&rt), 0, "the covered Apply sends nothing");
    assert!(crate::gate::take_attempted().is_empty());
    assert_eq!(Driver::level_review(&rt.state.data).unsent(), Some(&id));
    assert_eq!(discards(&rt), 0);
    rt.update(|s, _| {
        if matches!(
            &*s.windows.first().dialog,
            Some(Dialog::SettingsProtection(_))
        ) {
            s.close_dialog(crate::state::FIRST);
        }
    });
    wait_for(&mut rt, |rt| on_top(rt) == Some(Shows::Review(id.clone())));
    enter(&mut rt, dialog::APPLY);
    assert_eq!(applies(&rt), 1);
}

/// The exact path shows only behind the disclosure, which says whether it
/// is open and is pressed by keyboard.
#[test]
fn settings_review_shows_the_exact_setting_behind_its_disclosure() {
    let (mut rt, _) = reviewed();
    let shown = |rt: &Runtime<App>| {
        rt.elements()
            .iter()
            .any(|element| element.text.as_deref() == Some("/limit"))
    };
    assert!(!shown(&rt));
    let spoken = |rt: &Runtime<App>| group_says(rt, &["Saved: 4", "Your draft: 5", "/limit"]);
    assert!(!spoken(&rt));
    assert_eq!(label_of(&rt, dialog::EXACT), Some(words::show_exact(1)));
    enter(&mut rt, dialog::EXACT);
    wait_for(&mut rt, shown);
    assert!(
        spoken(&rt),
        "the expanded change did not name its exact setting to a screen reader"
    );
    assert!(
        rt.elements()
            .iter()
            .any(|element| element.key.as_deref() == Some(dialog::EXACT)
                && element.expanded == Some(true))
    );
    enter(&mut rt, dialog::EXACT);
    wait_for(&mut rt, |rt| !shown(rt));
    assert!(!spoken(&rt));
}

/// The sample reader's settings read again with its limit saved as 7 at a
/// newer generation, both halves at it.
fn saved_since(rt: &mut Runtime<App>, read: &Read) {
    rt.update(|s, _| {
        let (schema, mut shown) = sample::reader();
        shown.base_generation += 1;
        shown.effective["limit"] = json!(7);
        let (_, mut above) = sample::with_defaults(schema);
        above.base_generation = shown.base_generation;
        above.through = Some("fleet".into());
        take_shows(&mut s.data, read, Some(shown), Some(above));
    });
}

/// Subconscious refuses the plan because the saved settings changed: the
/// dialog says so and waits for the read. Once the read is in it shows Now
/// saved beside Your draft, and Revise draft… moves the draft onto that
/// read and goes back to editing, planning and applying nothing. Only the
/// next press of Review… plans, from the newer generation.
#[test]
fn settings_review_compares_the_saved_settings_and_revises_without_a_plan() {
    let (mut rt, id) = reviewing();
    let key = reader();
    rt.update(move |s, _| take_level_plan(&mut s.data, &id, PlanAnswer::BaseChanged));
    wait_for(&mut rt, |rt| has(rt, words::SAVED_CHANGED_READING));
    assert!(
        on_top(&rt).is_some(),
        "the review goes on as its comparison"
    );
    assert!(rect_of(&rt, dialog::REVISE).is_none());
    wait_for(&mut rt, |rt| reads_of(rt, &key).len() == 1);
    let read = reads_of(&rt, &key).pop().unwrap();
    saved_since(&mut rt, &read);
    wait_for(&mut rt, |rt| rect_of(rt, dialog::REVISE).is_some());
    assert!(has(&rt, words::SAVED_CHANGED_REVISE));
    assert!(group_says(&rt, &["Now saved: 7", "Your draft: 5"]));
    let generation = read_generation(&rt);
    enter(&mut rt, dialog::REVISE);
    wait_for(&mut rt, |rt| on_top(rt).is_none());
    wait_for(&mut rt, |rt| focused(rt, review::REVIEW));
    let draft = &rt.state.data.settings.drafts[&key];
    assert_eq!(draft.base_generation(), generation);
    assert_eq!(draft.held()[0].action, EditAction::Set(json!(5)));
    assert_eq!((plans(&rt).len(), applies(&rt)), (1, 0));
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| plans(rt).len() == 2);
    assert!(calls(&rt).iter().any(|call| matches!(
        call,
        Request::LevelPlan { bases, .. } if bases[sample::READER] == generation
    )));
}

/// The generation of the sample reader's settings as last read.
fn read_generation(rt: &Runtime<App>) -> u64 {
    let s = &rt.state;
    Driver::level_reads(&s.data)
        .pair(&s.data.settings, &reader())
        .unwrap()
        .shown
        .base_generation
}

/// A comparison whose read failed offers Read again, which reads that one
/// module's settings again and plans nothing.
#[test]
fn settings_review_a_failed_comparison_reads_again_and_plans_nothing() {
    let (mut rt, id) = reviewing();
    let key = reader();
    rt.update(move |s, _| take_level_plan(&mut s.data, &id, PlanAnswer::BaseChanged));
    wait_for(&mut rt, |rt| reads_of(rt, &key).len() == 1);
    let read = reads_of(&rt, &key).pop().unwrap();
    rt.update(move |s, _| take_shows(&mut s.data, &read, None, None));
    wait_for(&mut rt, |rt| rect_of(rt, dialog::READ_AGAIN).is_some());
    assert!(has(&rt, words::SAVED_CHANGED));
    enter(&mut rt, dialog::READ_AGAIN);
    wait_for(&mut rt, |rt| reads_of(rt, &key).len() == 2);
    assert_eq!((plans(&rt).len(), applies(&rt)), (1, 0));
    assert!(on_top(&rt).is_some());
}

/// A window that only looks never opens a review: Review… there asks for
/// nothing and opens no dialog.
#[test]
fn settings_review_opens_nothing_in_a_window_that_only_looks() {
    let mut rt = ready(sample::READER);
    let field = value(&rt, "/limit");
    type_over(&mut rt, &field, "5");
    rt.update(|s, tx| s.windows.get_mut(tx.window_key()).gate.look_only());
    rt.update(|s, tx| {
        let pane = pane_id(s);
        Driver::review_level(s, tx.window_key(), &reader());
        dialog::open(s, tx.window_key(), pane, &reader());
    });
    settle(&mut rt, 3);
    assert!(on_top(&rt).is_none());
    assert!(plans(&rt).is_empty());
}

/// The projects a plan names are said as the scope picker says them: with
/// their workspace, and numbered where two under it share a name.
#[test]
fn settings_review_names_projects_as_the_scope_picker_does() {
    let mut rt = window();
    rt.update(|s, _| {
        take_registry(
            &mut s.data,
            Some(
                serde_json::from_value(json!({
                    "workspaces": [{"workspaceId": "W", "name": "Studio"}],
                    "projects": [
                        {"projectId": "A", "workspaceId": "W", "name": "Billing"},
                        {"projectId": "B", "workspaceId": "W", "name": "Billing"}
                    ]
                }))
                .unwrap(),
            ),
        )
    });
    let name =
        |id: &str| review::scope_name(&rt.state, crate::state::FIRST, &Level::Project(id.into()));
    assert_eq!(name("A"), "Studio / Billing");
    assert_eq!(name("B"), "Studio / Billing (2)");
}

#[test]
fn settings_review_shows_one_comparison_and_names_the_inheriting_project() {
    let mut rt = window();
    rt.update(|s, _| scenes::review_dialog::show(s, scenes::review_dialog::Scene::Inherited));
    wait_for(&mut rt, |rt| rect_of(rt, dialog::CARD).is_some());
    assert!(group_says(
        &rt,
        &["Everywhere", "Affects Home / plot.", "Saved", "Your draft"]
    ));
    for text in [
        words::YOUR_DRAFT,
        "Affects Home / plot.",
        "1 setting · 1 project",
    ] {
        assert_eq!(
            rt.elements()
                .iter()
                .filter(|e| e.text.as_deref() == Some(text))
                .count(),
            1,
            "{text}"
        );
    }
    assert_eq!(applies(&rt), 0);
}

/// Every value in the review is written out whole: a long account name
/// wraps onto more lines rather than being cut short, and every item of
/// the long list is there on both sides.
#[test]
fn settings_review_writes_long_values_out_whole() {
    let mut rt = window();
    rt.update(|s, _| scenes::review_dialog::show(s, scenes::review_dialog::Scene::Long));
    wait_for(&mut rt, |rt| rect_of(rt, dialog::CARD).is_some());
    let long = "A shared research account whose name runs on past its column";
    // The dialog numbers each item; the page's own row under it shows the
    // name alone.
    let numbered = [format!("3. {long}"), format!("2. {long}")];
    let lines: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|element| {
            element
                .text
                .as_ref()
                .is_some_and(|text| numbered.contains(text))
        })
        .collect();
    assert_eq!(lines.len(), 2, "the name on both sides");
    assert!(
        lines
            .iter()
            .all(|line| !line.truncate && !line.text_cut && line.rect[3] > 30.),
        "each wraps onto a second line, uncut"
    );
    for item in ["6. Weekend batch jobs", "6. Work"] {
        assert!(has(&rt, item), "{item}");
    }
}

/// A screen reader's Apply in the review has the computer ask the person
/// before the reviewed changes are saved.
#[test]
fn a_screen_readers_reviewed_save_is_confirmed_first() {
    use crate::source::screen_reader::played::{Control, asks_first};
    asks_first(
        &mut || reviewed().0,
        &Control {
            key: &|_| dialog::APPLY.into(),
            readies: false,
            question: "Save the settings changes shown",
            sent: &applies,
        },
    );
}
