//! Window tests for a schedule setting's control, over the synthetic
//! schema of `scenes::schedule`: each choice drafts its cron text, a time
//! that doesn't read drafts nothing and needs a fix, the time field takes
//! digits and the colon only, a saved custom schedule opened and left
//! drafts nothing, and text settings that aren't schedules keep the plain
//! text box.

use alfonso_core::gate::Gate;
use alfonso_core::wire::settings::EditAction;
use serde_json::json;

use super::edits::{action_at, enter, focus, type_over, value, wait_for};
use super::*;
use fields::schedule::{day_key, text_key, time_key};
use scenes::schedule::{PATH, Scene};

fn schedule(scene: Scene) -> Runtime<App> {
    let mut rt = window();
    rt.update(|s, _| {
        linked(s);
        scenes::schedule::show(s, scene);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    let picker = value(&rt, PATH);
    wait_for(&mut rt, |rt| rect_of(rt, &picker).is_some());
    rt
}

/// Opens the schedule's picker, or its day picker, and picks the item at
/// `at` in the order the menu lists them.
#[track_caller]
fn pick(rt: &mut Runtime<App>, control: &str, at: usize) {
    enter(rt, control);
    let item = format!("menu-item-{at}");
    wait_for(rt, |rt| rect_of(rt, &item).is_some());
    let rect = rect_of(rt, &item).unwrap();
    click(rt, rect);
    wait_for(rt, |rt| rect_of(rt, &item).is_none());
}

fn drafted(rt: &Runtime<App>) -> Option<EditAction> {
    action_at(rt, PATH)
}

#[track_caller]
fn drafts(rt: &mut Runtime<App>, text: &str) {
    let want = Some(EditAction::Set(json!(text)));
    wait_for(rt, |rt| drafted(rt) == want);
}

#[test]
fn settings_schedule_each_choice_drafts_its_cron_text() {
    let mut rt = schedule(Scene::Off);
    let pane = pane_id(&rt.state);
    let picker = value(&rt, PATH);
    assert!(has(&rt, words::SCHEDULE_OFF));
    assert_eq!(drafted(&rt), None);
    // Every day starts at 03:00.
    pick(&mut rt, &picker, 1);
    drafts(&mut rt, "0 3 * * *");
    type_over(&mut rt, &time_key(pane, PATH), "21:45");
    drafts(&mut rt, "45 21 * * *");
    // Every week keeps the time and starts on Monday; Sunday writes 0.
    pick(&mut rt, &picker, 2);
    drafts(&mut rt, "45 21 * * 1");
    pick(&mut rt, &day_key(pane, PATH), 6);
    drafts(&mut rt, "45 21 * * 0");
    // Custom starts from that text, which drafts nothing new, and takes
    // what is typed without the spaces around it.
    pick(&mut rt, &picker, 3);
    wait_for(&mut rt, |rt| has(rt, words::SCHEDULE_HELP));
    drafts(&mut rt, "45 21 * * 0");
    type_over(&mut rt, &text_key(pane, PATH), "  */5 * * * 1-5 ");
    drafts(&mut rt, "*/5 * * * 1-5");
    // Off is the empty text the setting already holds: no change.
    pick(&mut rt, &picker, 0);
    wait_for(&mut rt, |rt| drafted(rt).is_none());
    assert!(rect_of(&rt, &text_key(pane, PATH)).is_none());
}

#[test]
fn settings_schedule_a_time_that_doesnt_read_drafts_nothing_and_needs_a_fix() {
    let mut rt = schedule(Scene::Daily);
    let pane = pane_id(&rt.state);
    let time = time_key(pane, PATH);
    assert!(has(&rt, words::SCHEDULE_DAILY));
    type_over(&mut rt, &time, "08:15");
    drafts(&mut rt, "15 8 * * *");
    // A time past 23:59 takes back what was drafted and says what to fix.
    type_over(&mut rt, &time, "25:00");
    wait_for(&mut rt, |rt| has(rt, words::SCHEDULE_TIME));
    assert_eq!(drafted(&rt), None);
    let key = DraftKey::new(scenes::schedule::MODULE, Level::User);
    assert_eq!(
        rt.state.data.settings.drafts[&key].issues()[PATH].reason,
        words::SCHEDULE_TIME
    );
    // Letters typed into the field are left out of it.
    type_over(&mut rt, &time, "07:1x5");
    drafts(&mut rt, "15 7 * * *");
    assert!(!has(&rt, words::SCHEDULE_TIME));
    assert!(rt.state.data.settings.drafts[&key].issues().is_empty());
}

#[test]
fn settings_schedule_a_saved_custom_schedule_opened_and_left_drafts_nothing() {
    let mut rt = schedule(Scene::Custom);
    let pane = pane_id(&rt.state);
    wait_for(&mut rt, |rt| has(rt, words::SCHEDULE_HELP));
    assert!(rect_of(&rt, &text_key(pane, PATH)).is_some());
    // The picker opened and closed again changes nothing.
    let picker = value(&rt, PATH);
    enter(&mut rt, &picker);
    wait_for(&mut rt, |rt| rect_of(rt, "menu-item-3").is_some());
    push(&mut rt, Key::Escape);
    wait_for(&mut rt, |rt| rect_of(rt, "menu-item-3").is_none());
    settle(&mut rt, 3);
    let key = DraftKey::new(scenes::schedule::MODULE, Level::User);
    assert!(
        rt.state
            .data
            .settings
            .drafts
            .get(&key)
            .is_none_or(|draft| draft.is_empty()),
        "opening a custom schedule must leave its saved text as it is"
    );
}

#[test]
fn settings_schedule_tab_moves_from_the_picker_to_the_day_and_the_time() {
    let mut rt = schedule(Scene::Weekly);
    let pane = pane_id(&rt.state);
    let picker = value(&rt, PATH);
    focus(&mut rt, &picker);
    for next in [day_key(pane, PATH), time_key(pane, PATH)] {
        push(&mut rt, Key::Tab);
        wait_for(&mut rt, |rt| {
            rt.elements()
                .iter()
                .any(|e| e.focused && e.key.as_deref() == Some(next.as_str()))
        });
    }
}

#[test]
fn settings_schedule_text_settings_that_arent_schedules_keep_the_text_box() {
    let mut rt = schedule(Scene::Off);
    let pane = pane_id(&rt.state);
    for path in ["/label", "/window"] {
        let field = value(&rt, path);
        type_over(&mut rt, &field, "0 3 * * *");
        let want = Some(EditAction::Set(json!("0 3 * * *")));
        wait_for(&mut rt, |rt| action_at(rt, path) == want);
        for piece in [
            time_key(pane, path),
            day_key(pane, path),
            text_key(pane, path),
        ] {
            assert!(rect_of(&rt, &piece).is_none(), "{path} has no {piece}");
        }
    }
}
