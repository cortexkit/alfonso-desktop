use super::chat::{Runner, listed, settle_gate, writes};
use super::*;
use crate::screen_tests::physical_return;
use crate::source::quick_sessions::recorders::Archive;
use rune::PointerButton;

const RENAME: &str = "session.rename";
const FIELD: &str = "quick-session-name";
const ROW_ID: &str = "qs_a";

fn menu_for_first(rt: &mut Runtime<App>) {
    let [x, y, w, h] = element(rt, &key_of(A, ROW_ID)).expect("the row").visible;
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.button_down(x, y, PointerButton::Secondary);
    rt.button_up(x, y, PointerButton::Secondary);
    settle(rt, 3);
}

fn rename_item(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.label.as_deref() == Some("Rename…"))?
        .key
}

fn edit_name(rt: &mut Runtime<App>) {
    menu_for_first(rt);
    let entry = rename_item(rt).expect("Rename in the session menu");
    click_key(rt, &entry);
    assert_eq!(focused(rt).as_deref(), Some(FIELD));
}

fn give_rename(rig: &mut Rig) {
    rig.rt.update(|s, _| {
        crate::source::agent_dialogs::details::offers::renaming_programs(&mut s.data, "fa");
    });
}

#[test]
fn session_name_edit_only_saves_on_return_and_retains_refused_words() {
    let (mut rig, recorder) = listed(Runner::ModelRunner);
    menu_for_first(&mut rig.rt);
    assert!(rename_item(&rig.rt).is_none());
    press(&mut rig.rt, Key::Escape);
    give_rename(&mut rig);

    edit_name(&mut rig.rt);
    rig.rt.paste("Don’t save this");
    press(&mut rig.rt, Key::Escape);
    assert!(element(&rig.rt, FIELD).is_none());
    assert!(writes(&recorder).is_empty());

    edit_name(&mut rig.rt);
    rig.rt.paste("Tab doesn’t save this either");
    press(&mut rig.rt, Key::Tab);
    assert!(element(&rig.rt, FIELD).is_none());
    assert!(writes(&recorder).is_empty());

    edit_name(&mut rig.rt);
    let words = format!("{}\r\nplan", "λ".repeat(118));
    let wanted = format!("{} p", "λ".repeat(118));
    rig.rt.paste(words);
    settle(&mut rig.rt, 3);
    recorder.script.queue_reply(Archive::Rename, "too-long");
    settle_gate(&mut rig.rt);
    physical_return(&mut rig.rt);
    rig.until("the name was refused", |rig| {
        crate::screen_tests::sessions_rail::chat::drawn_text(
            &rig.rt,
            "The name must be one line of 1 to 120 characters.",
        )
    });
    assert_eq!(focused(&rig.rt).as_deref(), Some(FIELD));
    let requests = writes(&recorder);
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].0, RENAME);
    assert_eq!(requests[0].1["id"], ROW_ID);
    assert_eq!(requests[0].1["title"], wanted);
}

#[test]
fn session_title_edited_in_another_window_does_not_replace_the_typed_draft() {
    let (mut rig, recorder) = listed(Runner::ModelRunner);
    give_rename(&mut rig);
    edit_name(&mut rig.rt);
    rig.rt.paste("My draft");
    settle(&mut rig.rt, 3);

    let mut other =
        crate::source::quick_sessions::recorders::row_of("open-chat", A, "Studio", ROW_ID);
    other["title"] = json!("Another window’s title");
    other["title_by"] = json!("person");
    other["auto_title"] = json!("just say ack");
    recorder.script.set_rows(vec![other]);
    recorder.notice(&json!({"version": 1, "changed": [ROW_ID]}));
    rig.until("the new title read", |rig| {
        rig.host().title(&row_key_of(A, ROW_ID)).as_deref() == Some("Another window’s title")
    });

    recorder.script.queue_reply(Archive::Rename, "deleting");
    settle_gate(&mut rig.rt);
    physical_return(&mut rig.rt);
    rig.until("the service answered", |rig| {
        crate::screen_tests::sessions_rail::chat::drawn_text(
            &rig.rt,
            "This chat is being deleted, so it can’t get a new name.",
        )
    });
    let requests = writes(&recorder);
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].1["title"], "My draft");
}

#[test]
fn session_name_edits_from_header_title_and_menu_and_resets_to_automatic_name() {
    let (mut rig, recorder) = listed(Runner::ModelRunner);
    give_rename(&mut rig);
    super::chat::open(&mut rig, &recorder, ROW_ID);

    click_key(&mut rig.rt, crate::chat::quick::NAME_BUTTON);
    assert_eq!(focused(&rig.rt).as_deref(), Some(FIELD));
    rig.rt.paste("Don’t save this");
    press(&mut rig.rt, Key::Escape);
    assert!(element(&rig.rt, FIELD).is_none());
    assert!(writes(&recorder).is_empty());

    click_key(&mut rig.rt, crate::chat::quick::MORE);
    let item = rename_item(&rig.rt).expect("Rename in the header menu");
    click_key(&mut rig.rt, &item);
    assert_eq!(focused(&rig.rt).as_deref(), Some(FIELD));
    press(&mut rig.rt, Key::Escape);

    let mut row =
        crate::source::quick_sessions::recorders::row_of("open-chat", A, "Studio", ROW_ID);
    row["title_by"] = json!("person");
    row["auto_title"] = json!("just say ack");
    row["title"] = json!("My name for this session");
    recorder.script.set_rows(vec![row.clone()]);
    recorder.notice(&json!({"version": 2, "changed": [ROW_ID]}));
    rig.until("the name set elsewhere is read", |rig| {
        rig.host().title(&row_key_of(A, ROW_ID)).as_deref() == Some("My name for this session")
    });
    row["title"] = row.as_object_mut().unwrap().remove("auto_title").unwrap();
    row.as_object_mut().unwrap().remove("title_by");
    recorder
        .script
        .queue_altered(Archive::Rename, "reset", |reply| {
            reply["result"]["session"] = row;
        });
    click_key(&mut rig.rt, crate::chat::quick::MORE);
    let auto = rig
        .rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.label.as_deref() == Some("Use automatic name"))
        .and_then(|e| e.key)
        .expect("a personally named chat can use its automatic name");
    settle_gate(&mut rig.rt);
    click_key(&mut rig.rt, &auto);
    rig.until("the automatic name is back", |rig| {
        rig.host().title(&row_key_of(A, ROW_ID)).as_deref() == Some("just say ack")
    });
    let requests = writes(&recorder);
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].0, RENAME);
    assert_eq!(requests[0].1["title"], Value::Null);
}
