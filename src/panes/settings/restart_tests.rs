use alfonso_core::wire::settings::decode_watch;
use subc_client_rs::SupervisorEntry;

use super::edits::{enter, type_over, value};
use super::*;
use crate::source::settings_reads::{take_shows, take_watch};

const BEFORE: &str = sample::DAEMON;
const RESTARTING: &str = sample::READER;
const AFTER: &str = sample::FLEXIBLE;

fn resync(rt: &mut Runtime<App>, include_reader: bool) {
    let reader_digest = sample::reader().0.schema_digest;
    let rows = [
        (BEFORE, "CortexKit service"),
        (RESTARTING, "Sample reader"),
        (AFTER, "Zebra settings"),
    ];
    let resync = json!({
        "event": "resync", "stamped": true,
        "modules": rows.into_iter()
            .filter(|(id, _)| include_reader || *id != RESTARTING)
            .map(|(id, title)| json!({
                "module_id": id, "display_name": title, "status": "adopted", "gated": true,
                "active_generation": 1, "approved_generation": 1,
                "schema_digest": (id == RESTARTING).then_some(&reader_digest),
            }))
            .collect::<Vec<_>>(),
    });
    let event = decode_watch(resync.to_string().as_bytes())
        .unwrap()
        .unwrap();
    rt.update(move |s, _| take_watch(&mut s.data, event));
}

fn roster(rt: &mut Runtime<App>, include_reader: bool) {
    rt.update(move |s, _| {
        s.data.health.set_roster(Ok([BEFORE, RESTARTING, AFTER]
            .into_iter()
            .filter(|id| include_reader || *id != RESTARTING)
            .map(|id| {
                SupervisorEntry::new(
                    id,
                    if id == RESTARTING {
                        "starting"
                    } else {
                        "running"
                    },
                    true,
                    true,
                    serde_json::from_value(json!("unknown")).unwrap(),
                )
            })
            .collect()));
    });
}

#[test]
fn settings_restart_keeps_the_nav_row_and_open_edit_without_writing() {
    let mut rt = super::edits::ready(RESTARTING);
    roster(&mut rt, true);
    let mark = calls(&rt).len();
    resync(&mut rt, true);
    let draft = DraftKey::new(RESTARTING, Level::User);
    let read = |rt: &Runtime<App>| {
        calls(rt)[mark..].iter().find_map(|call| match call {
            Request::Shows(read) if *read.key() == draft => Some(read.clone()),
            _ => None,
        })
    };
    wait_for_settings(&mut rt, |rt| read(rt).is_some());
    let read = read(&rt).unwrap();
    let (schema, shown) = sample::reader();
    let (_, mut above) = sample::with_defaults(schema);
    above.base_generation = shown.base_generation;
    above.through = Some("fleet".into());
    rt.update(|s, _| take_shows(&mut s.data, &read, Some(shown), Some(above)));
    let pane = pane_id(&rt.state);
    let reader = nav_key(pane, &Page::Module(RESTARTING.into()));
    let after = nav_key(pane, &Page::Module(AFTER.into()));
    let field = value(&rt, "/limit");
    wait_for_settings(&mut rt, |rt| {
        rect_of(rt, &reader).is_some()
            && rect_of(rt, &after).is_some()
            && rect_of(rt, &field).is_some()
    });
    let reader_y = rect_of(&rt, &reader).unwrap()[1];
    let after_y = rect_of(&rt, &after).unwrap()[1];
    let edit = |rt: &Runtime<App>| {
        rt.state.data.settings.drafts[&draft].held()[0]
            .action
            .clone()
    };
    let draws_edit = |rt: &Runtime<App>| {
        rt.elements().iter().any(|e| {
            !e.exiting && e.key.as_deref() == Some(&field) && e.text.as_deref() == Some("5")
        })
    };
    type_over(&mut rt, &field, "5");
    assert_eq!(edit(&rt), EditAction::Set(json!(5)));
    enter(&mut rt, review::REVIEW);
    assert!(
        calls(&rt)
            .iter()
            .any(|call| matches!(call, Request::LevelPlan { .. }))
    );
    let mark = calls(&rt).len();

    resync(&mut rt, false);
    wait_for_settings(&mut rt, |rt| {
        has(rt, rules::MODULE_GONE)
            || (has(rt, rules::MODULE_READING) && rect_of(rt, &field).is_some())
    });
    assert_eq!(rect_of(&rt, &reader).map(|rect| rect[1]), Some(reader_y));
    assert_eq!(rect_of(&rt, &after).map(|rect| rect[1]), Some(after_y));
    assert!(!has(&rt, rules::MODULE_GONE));
    assert!(draws_edit(&rt));
    assert_eq!(edit(&rt), EditAction::Set(json!(5)));
    assert!(rules::module_row(&rt.state.data.settings, RESTARTING).is_none());
    assert!(rect_of(&rt, crate::dialog::settings_review::APPLY).is_none());
    assert!(rect_of(&rt, review::REVIEW).is_none());
    assert!(!calls(&rt)[mark..].iter().any(|call| matches!(
        call,
        Request::LevelPlan { .. } | Request::LevelApply { .. } | Request::Discard(_)
    )));

    resync(&mut rt, true);
    wait_for_settings(&mut rt, |rt| {
        draws_edit(rt) && !has(rt, rules::MODULE_READING)
    });
    assert_eq!(edit(&rt), EditAction::Set(json!(5)));

    resync(&mut rt, false);
    roster(&mut rt, false);
    wait_for_settings(&mut rt, |rt| {
        rect_of(rt, &reader).is_none() && has(rt, rules::MODULE_GONE)
    });
    assert!(rect_of(&rt, &after).unwrap()[1] < after_y);
}
