use super::*;
use crate::wire::device_access::{Aggregate, Class, Reason, Refusal};

fn access() -> Access {
    let file: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/device-access-v1/operations.json"
    ))
    .unwrap();
    serde_json::from_value(file["cases"][2]["reply"]["body"].clone()).unwrap()
}

fn target(name: &str) -> Target {
    Target::Use {
        module: "remote".into(),
        surface: "tool".into(),
        name: name.into(),
    }
}

fn key(name: &str) -> UseRef {
    UseRef {
        module: "remote".into(),
        surface: Some("tool".into()),
        name: name.into(),
    }
}

fn blank_preview() -> Preview {
    Preview {
        also_on: vec![],
        also_off: vec![],
        refused: vec![],
        asks: false,
    }
}

fn editor() -> Editor {
    let mut editor = Editor::default();
    editor.report(access());
    editor
}

fn send(editor: &mut Editor, want: &str) -> Write {
    let first = editor.press(2, Control::Save);
    assert_eq!(first, Press::Arm, "the first press must not send");
    editor.arm(2, Control::Save, || want.into());
    let Press::Send(write, operation) = editor.press(2, Control::Save) else {
        panic!("the second press must name the write")
    };
    assert_eq!(operation.choice, write.params().to_string());
    editor.began(write.clone());
    write
}

fn edited(editor: &mut Editor) {
    editor.toggle(target("read"));
    let ticket = editor.preview_request().expect("preview of a held change");
    editor.previewed(
        &ticket,
        Ok(Preview {
            also_off: vec![key("write"), key("publish")],
            ..blank_preview()
        }),
    );
}

#[test]
fn device_access_can_turn_off_folder_browsing_for_a_desktop_but_never_offers_it_to_a_phone() {
    use crate::wire::device_access::decode_write;
    let file: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/device-access-v1.2/access.json"
    ))
    .unwrap();
    let cases = file["cases"].as_array().unwrap();
    let case = |name: &str| cases.iter().find(|row| row["case"] == name).unwrap();
    let read = |name: &str| -> Access {
        serde_json::from_value(case(name)["reply"]["body"].clone()).unwrap()
    };
    let on = read("desktop_read_on");
    assert_eq!(on.class, Class::App);
    let mut tree = Tree::default();
    let module = Target::Module("prefrontal".into());
    let group = Target::Group {
        module: "prefrontal".into(),
        group: "folder_browse".into(),
    };
    for target in [&module, &group] {
        let rows = tree.rows(&on, "Studio");
        let row = rows.iter().find(|row| &row.target == target).unwrap();
        assert!(tree.disclose(row, true));
    }
    let rows = tree.rows(&on, "Studio");
    let browse = rows
        .iter()
        .find(|row| row.parent.as_ref() == Some(&group))
        .unwrap();
    assert_eq!(browse.switch_label(), "Browse folders, on");
    assert!(!browse.unavailable);
    let mut editor = Editor::default();
    editor.report(on);
    editor.toggle(browse.target.clone());
    assert_eq!(editor.changed_count(), 1);
    let preview = editor.preview_request().unwrap();
    editor.previewed(&preview, Ok(blank_preview()));
    let change = send(&mut editor, "folder_off");
    let saved = case("folder_off");
    assert_eq!(change.op().name(), saved["request"]["method"]);
    assert_eq!(change.params(), saved["request"]["params"]);
    let reply = serde_json::to_vec(&saved["reply"]["body"]).unwrap();
    editor.finished(&change, decode_write(change.op(), Ok(reply)));
    let off = read("desktop_read_off");
    assert_eq!(editor.reported(), Some(&off));
    assert!(!editor.draft());
    let rows = tree.rows(&off, "Studio");
    assert!(
        rows.iter().any(|row| row.target == group
            && row.switch_label() == "Browse folders on this computer, off")
    );
    assert!(
        rows.iter()
            .any(|row| row.target == browse.target && row.switch_label() == "Browse folders, off")
    );

    let phone = read("phone_read_without_folder_browse");
    assert_eq!(phone.class, Class::Phone);
    let rows = tree.rows(&phone, "Studio");
    assert!(!rows.is_empty());
    assert!(
        !rows
            .iter()
            .any(|row| row.target == group || row.target == browse.target)
    );
}

#[test]
fn device_access_held_changes_disarm_and_undo_without_writing() {
    let mut editor = editor();
    editor.toggle(target("unavailable"));
    assert!(
        !editor.draft(),
        "a permanently unavailable use is not editable"
    );
    editor.toggle(Target::ViewOnly("remote".into()));
    let held = editor.reported().unwrap();
    assert_eq!(find_use(held, &key("write")).unwrap().state, UseState::On);
    let shown = editor.shown().unwrap();
    assert_eq!(
        find_use(&shown, &key("write")).unwrap().state,
        UseState::Off
    );
    assert_eq!(editor.changed_count(), 2);
    assert!(
        shown.modules[0].view_only,
        "view only is derived from the shown uses"
    );
    assert_eq!(
        editor.press(2, Control::Save),
        Press::Ignore,
        "do not arm without a preview"
    );
    editor.previewed(&editor.preview_request().unwrap(), Ok(blank_preview()));
    editor.arm(2, Control::Save, || "first".into());
    assert!(editor.armed(2, Control::Save));
    assert_eq!(
        editor.press(3, Control::Save),
        Press::Arm,
        "another pane's first press may not send"
    );
    editor.toggle(target("future"));
    assert!(
        !editor.armed(2, Control::Save),
        "moving a switch disarms Save"
    );
    editor.undo();
    assert!(!editor.draft());
    assert!(!editor.armed(2, Control::Save));
    assert_eq!(editor.shown(), Some(access()));
    assert_eq!(editor.press(2, Control::Save), Press::Ignore);
}

#[test]
fn device_access_preview_words_and_equal_revision_stale_reply() {
    let mut editor = editor();
    editor.toggle(target("read"));
    let old = editor.preview_request().unwrap();
    let mut body = access();
    body.modules[0].operations[1].title = Some("See notes".into());
    editor.report(body);
    let preview = Preview {
        also_off: vec![key("write")],
        ..blank_preview()
    };
    editor.previewed(&old, Ok(preview.clone()));
    assert!(
        editor.preview_words("Mac").is_empty(),
        "the equal-revision catalog change invalidates the first preview"
    );
    editor.previewed(&editor.preview_request().unwrap(), Ok(preview));
    assert_eq!(
        editor.preview_words("Mac"),
        ["Also turns off: Write notes, which needs See notes."]
    );
    assert_eq!(
        find_use(&editor.shown().unwrap(), &key("write"))
            .unwrap()
            .state,
        UseState::Off
    );
    assert_eq!(
        editor.changed_count(),
        1,
        "derived dependency effects are not another direct change"
    );
    editor.undo();
    editor.previewed(&old, Ok(blank_preview()));
    assert_eq!(editor.press(2, Control::Save), Press::Ignore);
}

#[test]
fn device_access_a_choice_can_override_an_automatic_dependency() {
    let mut editor = editor();
    edited(&mut editor);
    assert_eq!(
        find_use(&editor.shown().unwrap(), &key("write"))
            .unwrap()
            .state,
        UseState::Off
    );
    editor.toggle(target("write"));
    let preview = editor.preview_request().unwrap();
    assert_eq!(
        preview.request.changes,
        [
            Change {
                target: target("read"),
                enabled: false
            },
            Change {
                target: target("write"),
                enabled: true
            },
        ],
        "an explicit choice can turn a dependent back on even when its reported state was already on"
    );
    let mut body = access();
    body.revision += 1;
    editor.report(body);
    assert_eq!(
        editor.preview_request().unwrap().request.changes,
        preview.request.changes,
        "rebasing cannot drop an explicit choice that counters an earlier preview effect"
    );
}

#[test]
fn device_access_uncertain_save_keeps_exact_request_until_watch_confirms() {
    let mut editor = editor();
    edited(&mut editor);
    let mut saved = editor.shown().unwrap();
    saved.revision = 2;
    saved.customized = true;
    let first = send(&mut editor, "original");
    editor.finished(&first, Err(Failure::Unknown));
    assert_eq!(
        editor.problem("Mac").as_deref(),
        Some("Couldn’t tell whether the changes were saved.")
    );
    assert!(
        editor.draft(),
        "an uncertain save keeps the draft on screen"
    );
    let retry = send(&mut editor, "not-used");
    assert_eq!(retry, first, "retry must use the exact same request");
    editor.finished(&retry, Err(Failure::Unknown));
    editor.report(saved.clone());
    assert!(
        !editor.draft(),
        "watch confirming the draft clears the pending changes"
    );
    assert_eq!(editor.shown(), Some(saved));
    assert_eq!(editor.problem("Mac"), None);
}

#[test]
fn device_access_rejected_save_restores_reported_switches_and_names_partial_refusal() {
    let mut editor = editor();
    edited(&mut editor);
    let first = send(&mut editor, "rejected");
    editor.finished(&first, Err(Failure::Rejected));
    assert!(!editor.draft(), "a definite refusal restores the switches");
    assert_eq!(editor.shown(), Some(access()));
    assert_eq!(
        editor.problem("Mac").as_deref(),
        Some("The changes weren’t saved. Mac didn’t take them.")
    );
    edited(&mut editor);
    let saved = editor.shown().unwrap();
    let write = send(&mut editor, "partial");
    editor.finished(
        &write,
        Ok(Saved {
            access: saved.clone(),
            refused: vec![Refusal {
                target: key("unavailable"),
                reason: Reason::RequiresUnavailable,
            }],
        }),
    );
    assert_eq!(editor.shown(), Some(saved));
    assert_eq!(
        editor.problem("Mac").as_deref(),
        Some("Couldn’t change: Move notes.")
    );
}

#[test]
fn device_access_conflict_keeps_applicable_changes_and_reuses_their_id() {
    let mut editor = editor();
    edited(&mut editor);
    let initial = send(&mut editor, "kept");
    editor.finished(&initial, Err(Failure::Conflict));
    let refresh = editor
        .refresh()
        .expect("a stale revision calls for a new read");
    assert!(editor.draft());
    assert_eq!(editor.press(2, Control::Save), Press::Ignore);
    assert!(editor.preview_request().is_none());
    let mut body = access();
    body.revision = 2;
    editor.refreshed(refresh, Ok(body));
    editor.previewed(&editor.preview_request().unwrap(), Ok(blank_preview()));
    let rebased = send(&mut editor, "not-used");
    assert_eq!(rebased.request_id, "kept");
    assert_eq!(rebased.revision, 2);
    assert_eq!(rebased.kind, initial.kind);
    editor.finished(&rebased, Err(Failure::Conflict));
    let mut body = access();
    body.revision = 3;
    body.modules[0].operations[1].state = UseState::Unavailable;
    editor.refreshed(editor.refresh().unwrap(), Ok(body));
    assert!(
        !editor.draft(),
        "a now-unavailable use does not survive rebase"
    );
}

/// The app asks for each check and each read once. One that failed with the
/// connection is asked for again when the computer reports over the next one,
/// also when it reports what it did before.
#[test]
fn device_access_a_check_or_a_read_that_failed_goes_again_after_the_next_report() {
    let mut editor = editor();
    editor.toggle(target("read"));
    let first = editor.preview_request().unwrap();
    editor.previewed(&first, Err(Failure::Unknown));
    assert!(editor.preview_problem().is_some());
    assert!(!editor.can_press(Control::Save));
    editor.failed_read();
    editor.report(access());
    assert_eq!(editor.preview_problem(), None);
    let again = editor.preview_request().unwrap();
    assert_ne!(again.sequence, first.sequence, "nothing asks a second time");
    assert_eq!(again.request, first.request);
    editor.previewed(&again, Ok(blank_preview()));
    assert!(editor.can_press(Control::Save));

    let write = send(&mut editor, "kept");
    editor.finished(&write, Err(Failure::Conflict));
    let refresh = editor.refresh().unwrap();
    editor.refreshed(refresh, Err(Failure::Unknown));
    assert!(editor.read_problem().is_some());
    let mut body = access();
    body.revision = 2;
    editor.report(body);
    assert_eq!((editor.refresh(), editor.read_problem()), (None, None));
    editor.previewed(&editor.preview_request().unwrap(), Ok(blank_preview()));
    let rebased = send(&mut editor, "not-used");
    assert_eq!((rebased.revision, rebased.request_id.as_str()), (2, "kept"));

    // A report beside a read that is still on its way leaves it to answer.
    editor.finished(&rebased, Err(Failure::Conflict));
    let refresh = editor.refresh();
    let mut body = access();
    body.revision = 2;
    editor.report(body);
    assert_eq!(editor.refresh(), refresh);
}

#[test]
fn device_access_provably_unsent_write_gets_a_new_id_and_read_failures_keep_the_body() {
    let mut editor = editor();
    edited(&mut editor);
    let first = send(&mut editor, "not-sent");
    editor.finished(&first, Err(Failure::NotSent));
    let retry = send(&mut editor, "new");
    assert_eq!(retry.request_id, "new");
    editor.failed_read();
    assert_eq!(editor.reported(), Some(&access()));
    assert!(editor.read_problem().is_some());
}

#[test]
fn device_access_a_save_nobody_confirmed_keeps_the_choices_and_says_why() {
    let mut editor = editor();
    edited(&mut editor);
    let ticket = editor.preview_request().unwrap();
    let mut preview = blank_preview();
    assert!(!editor.preview_words("Mac").iter().any(|line| line == ASKS));
    preview.asks = true;
    editor.previewed(&ticket, Ok(preview));
    assert_eq!(
        editor.preview_words("Mac").last().map(String::as_str),
        Some("This computer asks you to verify it\u{2019}s you when you save.")
    );
    let chosen = editor.shown();
    let declined = send(&mut editor, "declined");
    editor.finished(
        &declined,
        Err(Failure::NotConfirmed {
            words: "You declined. No change was made.".into(),
            setup_required: false,
        }),
    );
    assert_eq!(editor.shown(), chosen, "the choices stay");
    assert_eq!(
        editor.problem("Mac").as_deref(),
        Some("You declined. No change was made.")
    );
    assert_eq!(editor.cannot_ask(), None);
    let again = send(&mut editor, "again");
    assert_eq!(again.request_id, "again", "another try is another request");

    editor.finished(
        &again,
        Err(Failure::NotConfirmed {
            words: "This computer can't ask.".into(),
            setup_required: true,
        }),
    );
    assert_eq!(editor.cannot_ask(), Some("This computer can't ask."));
    assert!(editor.drop_cannot_ask());
    assert!(!editor.drop_cannot_ask());
    assert_eq!(editor.problem("Mac"), None);
    assert_eq!(editor.shown(), chosen);
}

#[test]
fn device_access_untitled_use_and_unavailable_words() {
    let mut access = access();
    let mut module = access.modules[0].clone();
    let missing = &module.operations[2];
    assert_eq!(
        unavailable(&access, "Notes", missing, "Mac"),
        "Needs another use this phone can’t be given."
    );
    let mut item = module.groups[0].operations[0].clone();
    item.reason = Some(Reason::RequiresUnavailable);
    access.modules[0].groups[0].operations[1].state = UseState::Unavailable;
    assert_eq!(
        unavailable(&access, "Notes", &item, "Mac"),
        "Needs Write notes too, which this phone can’t be given."
    );
    item.reason = Some(Reason::ReleaseBuildRequired);
    assert_eq!(
        unavailable(&access, "Notes", &item, "Mac"),
        "Needs a release build of the phone app."
    );
    item.reason = Some(Reason::ModuleNotRunning);
    assert_eq!(
        unavailable(&access, "Notes", &item, "Mac"),
        "Notes isn’t running on Mac."
    );
    access.class = Class::App;
    assert_eq!(
        unavailable(&access, "Notes", missing, "Mac"),
        "Needs another use this app can’t be given."
    );
    module.groups.clear();
    module.operations[1].title = None;
    access.modules = vec![module];
    let mut tree = Tree::default();
    let rows = tree.rows(&access, "Mac");
    tree.disclose(&rows[0], true);
    let rows = tree.rows(&access, "Mac");
    let row = rows.iter().find(|r| r.target == target("read")).unwrap();
    assert_eq!(row.title, "read");
    assert!(row.code_title, "an untitled use is drawn in code type");
    assert_eq!(row.state, Aggregate::On);
}
