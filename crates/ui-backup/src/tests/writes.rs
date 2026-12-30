//! The place's newer writes in a window with no screen: deleting a restore
//! point and a computer's older ones (each previewed first), restoring one
//! file, exporting a restore point and changing the storage limit, each
//! through the input gate, once per press, never sent again on its own.

use alfonso_core::panes::backup::delete::{CHANGED, DECLINED, Span};
use alfonso_core::panes::computer_check::DID_NOT_COMPLETE;
use alfonso_core::wire::backup::{Deletion, Selector, quota_operation};
use rune::TextEdit;

use super::*;

const COMPUTER: &str = "00000000000000000000000000000001";
const DIGEST: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const DAY: i64 = 86_400_000;

/// The v5 refusal `name`, as the transport hands it over.
fn v5_refusal(name: &str) -> CallError {
    let reply: Value = serde_json::from_slice(&scenes::v5_reply(name)).unwrap();
    CallError::Module(subc_protocol::ErrorBody {
        code: reply["code"].as_str().unwrap().into(),
        message: reply["message"].as_str().unwrap().into(),
        detail: Some(reply["detail"].clone()),
    })
}

fn declined() -> CallError {
    CallError::Module(subc_protocol::ErrorBody {
        code: "operator_declined".into(),
        message: "The operator declined.".into(),
        detail: Some(json!({})),
    })
}

fn lost() -> CallError {
    CallError::OutcomeUnknown(Box::new(std::io::Error::other("the answer was lost")))
}

/// Waits as `until` does for `what` to be drawn, naming it when it isn't.
fn step(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while !ready(rt) {
        assert!(Instant::now() < deadline, "the window never drew {what}");
        rt.frame(0.01);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn press(rt: &mut Runtime<App>, id: &str) {
    let at = boxed(rt, id).unwrap_or_else(|| panic!("{id} is drawn"));
    click(rt, at);
    settle(rt, 3);
}

/// The deletions sent: previews (`dryRun: true`) and the deletions proper.
fn deletions(engram: &Engram, preview: bool) -> Vec<Value> {
    engram
        .sent(Op::BackupDeleteRestorePoints)
        .into_iter()
        .filter(|params| params["dryRun"] == json!(preview))
        .collect()
}

/// A window on the place whose first restore point can be deleted, opened,
/// with the delete box showing the preview engram answered.
fn delete_box_open(engram: &Engram) -> Runtime<App> {
    engram.list("restore-points-with-deletion-status");
    let mut rt = live(engram);
    rt.update(|s, tx| super::super::open_point(s, tx.window_key(), COMPUTER, 1));
    until(&mut rt, |rt| boxed(rt, "button:delete").is_some());
    engram.answer(Ok(scenes::v5_reply("delete-preview")));
    take_authorized();
    press(&mut rt, "button:delete");
    until(&mut rt, |rt| boxed(rt, "delete-box").is_some());
    rt
}

#[test]
fn backup_delete_reads_a_preview_then_deletes_once_through_the_gate_with_its_digest() {
    let engram = Engram::default();
    let mut rt = delete_box_open(&engram);
    assert_shows(
        &rt,
        &[
            "Delete the restore point from today at 08:00?",
            "You can\u{2019}t restore anything from it afterwards. This frees up to 12 KB once the nightly cleanup runs. Your other restore points stay.",
            "Delete restore point",
            "This computer asks you to verify it\u{2019}s you.",
        ],
    );
    let previews = deletions(&engram, true);
    assert_eq!(previews.len(), 1);
    assert_eq!(previews[0]["computer"], COMPUTER);
    assert_eq!(previews[0]["generations"], json!([1]));
    // The preview is a read: it asks nothing of the person and passes no gate.
    assert!(take_authorized().is_empty());
    assert!(deletions(&engram, false).is_empty());
    engram.list("restore-points-after-deletion");
    engram.answer(Ok(scenes::v5_reply("delete-committed")));
    press(&mut rt, "button:delete-confirm");
    // Deleted: the box closes, the points are read again and the point
    // opened is being removed, so it offers neither Delete… nor Export….
    until(&mut rt, |rt| {
        boxed(rt, "delete-box").is_none() && boxed(rt, "button:export").is_none()
    });
    let sent = deletions(&engram, false);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["generations"], json!([1]));
    assert_eq!(sent[0]["viewDigest"], DIGEST);
    // A deletion goes under a key of its own, not the preview's.
    assert_ne!(sent[0]["requestKey"], previews[0]["requestKey"]);
    let deletion = Deletion {
        computer: COMPUTER.into(),
        selector: Selector::Generations(vec![1]),
    };
    assert_eq!(take_authorized(), vec![deletion.operation(DIGEST)]);
    assert_eq!(engram.sent(Op::BackupList).len(), 2);
    assert_eq!(boxed(&rt, "button:delete"), None);
}

/// The list read again after a deletion stops before an older point, so it
/// can't say that the point is going. The window goes back to the list
/// instead of offering what the point held.
#[test]
fn backup_deleting_an_older_point_past_the_first_page_goes_back_to_the_list() {
    let engram = Engram::default();
    let mut rt = older_point_open_past_the_first_page(&engram);
    let seventh = |name: &str| {
        let mut answer: Value = serde_json::from_slice(&scenes::v5_reply(name)).unwrap();
        answer["result"]["delete"][0]["generation"] = json!(7);
        Ok(serde_json::to_vec(&answer).unwrap())
    };
    engram.answer(seventh("delete-preview"));
    press(&mut rt, "button:delete");
    until(&mut rt, |rt| boxed(rt, "delete-box").is_some());
    engram.answer(seventh("delete-committed"));
    press(&mut rt, "button:delete-confirm");
    until(&mut rt, |rt| boxed(rt, "points").is_some());
    assert_eq!(boxed(&rt, "opened"), None);
    assert_eq!(deletions(&engram, false)[0]["generations"], json!([7]));
}

/// A computer that was removed from the account still has one restore point.
#[test]
fn backup_deleting_the_last_point_of_a_removed_computer_says_that_nothing_is_left() {
    const REMOVED: &str = "66666666666666666666666666666666";
    let engram = Engram::default();
    engram.list("restore-points-removed-computer");
    let mut rt = live(&engram);
    rt.update(|s, tx| super::super::open_point(s, tx.window_key(), REMOVED, 5));
    until(&mut rt, |rt| boxed(rt, "button:delete").is_some());
    engram.answer(Ok(scenes::v5_reply("delete-preview-removed-computer")));
    take_authorized();
    press(&mut rt, "button:delete");
    until(&mut rt, |rt| boxed(rt, "delete-box").is_some());
    assert_shows(
        &rt,
        &[
            "This is the last restore point of that computer. Once it\u{2019}s deleted, nothing of that computer is left in your backups, and you can\u{2019}t restore anything from it.",
            "Delete restore point",
        ],
    );
    assert!(!shows_part(&rt, "Your other restore points stay"));
    engram.answer(Ok(scenes::v5_reply("delete-committed")));
    press(&mut rt, "button:delete-confirm");
    until(&mut rt, |rt| boxed(rt, "delete-box").is_none());
    let sent = deletions(&engram, false);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["computer"], REMOVED);
    assert_eq!(sent[0]["viewDigest"], DIGEST);
    let deletion = Deletion {
        computer: REMOVED.into(),
        selector: Selector::Generations(vec![5]),
    };
    assert_eq!(take_authorized(), vec![deletion.operation(DIGEST)]);
}

#[test]
fn backup_a_look_only_window_deletes_nothing() {
    let engram = Engram::default();
    let mut rt = delete_box_open(&engram);
    rt.update(|s, _| gate_of(s, FIRST).look_only());
    // Were a deletion sent, engram would answer it.
    engram.answer(Ok(scenes::v5_reply("delete-committed")));
    press(&mut rt, "button:delete-confirm");
    settle(&mut rt, 3);
    assert!(
        deletions(&engram, false).is_empty(),
        "a window a script drives sent a deletion"
    );
    assert_boxes(&rt, &["delete-box"]);
}

#[test]
fn backup_a_cancelled_check_deletes_nothing_and_a_new_press_gets_a_new_key() {
    let engram = Engram::default();
    let mut rt = delete_box_open(&engram);
    engram.answer(Err(declined()));
    press(&mut rt, "button:delete-confirm");
    until(&mut rt, |rt| shows(rt, DECLINED));
    settle(&mut rt, 3);
    assert_eq!(deletions(&engram, false).len(), 1);
    assert_boxes(&rt, &["delete-box", "button:delete-confirm"]);
    // The refusal recorded nothing: the next press is a new attempt.
    engram.answer(Ok(scenes::v5_reply("delete-committed")));
    rt.update(|s, _| alfonso_desktop::source::backup::delete(s));
    settle(&mut rt, 2);
    let sent = deletions(&engram, false);
    assert_eq!(sent.len(), 2);
    assert_ne!(sent[0]["requestKey"], sent[1]["requestKey"]);
    assert_eq!(sent[1]["viewDigest"], DIGEST);
}

#[test]
fn backup_a_lost_deletion_is_never_sent_again_on_its_own_and_a_press_keeps_its_key() {
    let engram = Engram::default();
    let mut rt = delete_box_open(&engram);
    engram.answer(Err(lost()));
    press(&mut rt, "button:delete-confirm");
    until(&mut rt, |rt| shows_part(rt, "won\u{2019}t happen twice"));
    settle(&mut rt, 5);
    assert_eq!(deletions(&engram, false).len(), 1);
    engram.answer(Ok(scenes::v5_reply("delete-committed")));
    rt.update(|s, _| alfonso_desktop::source::backup::delete(s));
    settle(&mut rt, 2);
    let sent = deletions(&engram, false);
    assert_eq!(sent.len(), 2);
    // The same key and the same digest: engram answers its first answer and
    // deletes nothing twice.
    assert_eq!(sent[0], sent[1]);
}

/// Whether some text drawn holds `part`.
fn shows_part(rt: &Runtime<App>, part: &str) -> bool {
    rt.elements().into_iter().any(|element| {
        element
            .text
            .as_deref()
            .is_some_and(|said| said.contains(part))
    })
}

#[test]
fn backup_a_changed_view_says_so_and_reads_the_points_and_the_preview_again() {
    let engram = Engram::default();
    let mut rt = delete_box_open(&engram);
    engram.answer(Err(v5_refusal("delete-changed")));
    engram.answer(Ok(scenes::v5_reply("delete-preview")));
    press(&mut rt, "button:delete-confirm");
    until(&mut rt, |rt| shows(rt, CHANGED));
    settle(&mut rt, 3);
    assert_eq!(
        deletions(&engram, true).len(),
        2,
        "the preview is read again"
    );
    assert_eq!(deletions(&engram, false).len(), 1, "the deletion isn't");
    assert_eq!(engram.sent(Op::BackupList).len(), 2);
    let previews = deletions(&engram, true);
    assert_ne!(previews[0]["requestKey"], previews[1]["requestKey"]);
    assert_boxes(&rt, &["delete-box", "button:delete-confirm"]);
}

#[test]
fn backup_older_than_previews_a_span_back_and_deletes_what_it_showed() {
    let engram = Engram::default();
    engram.list("restore-points-with-deletion-status");
    let mut rt = live(&engram);
    until(&mut rt, |rt| boxed(rt, "button:older").is_some());
    engram.answer(Ok(scenes::v5_reply("delete-preview")));
    press(&mut rt, "button:older");
    until(&mut rt, |rt| boxed(rt, "older-box").is_some());
    // The box previews a month back from the model's clock at once, in
    // milliseconds.
    let previews = deletions(&engram, true);
    assert_eq!(previews.len(), 1);
    assert_eq!(
        previews[0]["olderThan"],
        json!(scenes::NOW - 30 * DAY),
        "the first preview is a month back"
    );
    assert_eq!(previews[0].get("generations"), None);
    until(&mut rt, |rt| {
        shows(
            rt,
            "Deletes 1 restore point from before 16 Dec 2026. Frees up to 12 KB once the nightly cleanup runs.",
        )
    });
    assert_shows(
        &rt,
        &[
            "Delete restore points older than",
            "1 week",
            "1 month",
            "3 months",
            "1 of them stays: the newest restore point can\u{2019}t be deleted.",
            "Delete 1 restore point",
            "This computer asks you to verify it\u{2019}s you.",
        ],
    );
    // Another span reads its own preview.
    engram.answer(Ok(scenes::v5_reply("delete-no-matches")));
    rt.update(|s, tx| super::super::boxes::span_picked(s, COMPUTER, Span::Quarter, tx));
    until(&mut rt, |rt| {
        shows(rt, "No restore point is older than 17 Oct 2026.")
    });
    assert_eq!(
        deletions(&engram, true)[1]["olderThan"],
        json!(scenes::NOW - 90 * DAY)
    );
    assert_eq!(boxed(&rt, "button:older-confirm"), None);
    // Back to a month: the deletion names that preview's instant and digest.
    engram.answer(Ok(scenes::v5_reply("delete-preview")));
    rt.update(|s, tx| super::super::boxes::span_picked(s, COMPUTER, Span::Month, tx));
    until(&mut rt, |rt| boxed(rt, "button:older-confirm").is_some());
    settle(&mut rt, 2);
    take_authorized();
    engram.answer(Ok(scenes::v5_reply("delete-committed")));
    press(&mut rt, "button:older-confirm");
    until(&mut rt, |rt| boxed(rt, "older-box").is_none());
    let sent = deletions(&engram, false);
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0]["olderThan"],
        deletions(&engram, true)[2]["olderThan"]
    );
    assert_eq!(sent[0]["viewDigest"], DIGEST);
    let authorized = take_authorized();
    assert_eq!(authorized.len(), 1);
    assert_eq!(authorized[0].kind, "backup.delete_restore_points");
    assert_eq!(
        authorized[0].target,
        format!("{COMPUTER}/before {}", scenes::NOW - 30 * DAY)
    );
}

/// The span the first window's older-than box shows as picked.
fn picked(rt: &Runtime<App>) -> Option<Span> {
    match own(&rt.state, FIRST).boxed {
        Some(super::super::boxes::Boxed::Older { span, .. }) => span,
        _ => None,
    }
}

/// The older-than box as it opens, a month back, with its button.
fn open_older_box(rt: &mut Runtime<App>, engram: &Engram) {
    engram.list("restore-points-with-deletion-status");
    show(rt, engram);
    until(rt, |rt| boxed(rt, "button:older").is_some());
    engram.answer(Ok(scenes::v5_reply("delete-preview")));
    press(rt, "button:older");
    until(rt, |rt| boxed(rt, "button:older-confirm").is_some());
}

/// While the computer asks to confirm, no other span can be picked. If the
/// person then declines, the button stands for that span's deletion again, so
/// the span shown as picked has to be the same one.
#[test]
fn backup_a_deletion_under_way_keeps_the_span_it_was_sent_for() {
    let engram = Engram::default();
    let mut rt = window_of((1400., 900.));
    open_older_box(&mut rt, &engram);
    engram.answer(Err(declined()));
    // Answers are taken in at the next frame, so the pick falls between the
    // deletion and its answer.
    rt.update(|s, tx| {
        alfonso_desktop::source::backup::delete(s);
        assert!(super::super::boxes::deleting(s));
        super::super::boxes::span_picked(s, COMPUTER, Span::Week, tx);
    });
    until(&mut rt, |rt| shows(rt, DECLINED));
    assert_eq!(picked(&rt), Some(Span::Month));
    assert_eq!(deletions(&engram, true).len(), 1);
    assert_boxes(&rt, &["button:older-confirm"]);
}

/// Two windows can each have the box open, and the app holds one deletion for
/// both. A span picked in one takes the button from the other, which reads
/// its own preview again when the person comes back to it.
#[test]
fn backup_each_windows_button_deletes_only_the_span_it_shows() {
    let engram = Engram::default();
    let (mut rt, b) = two_windows();
    open_older_box(&mut rt, &engram);
    let pane = pane(&rt);
    let used = |rt: &mut Runtime<App>, which: Option<&str>| {
        rt.update(|s, _| {
            window_used(s, which);
            s.wake_for_poll();
        });
    };
    used(&mut rt, Some(&b));
    engram.answer(Ok(scenes::v5_reply("delete-preview")));
    in_window(&mut rt, &b, |s, tx| {
        super::super::boxes::span_picked(s, COMPUTER, Span::Week, tx);
    });
    until(&mut rt, |rt| boxed(rt, "button:older-confirm").is_none());
    assert_eq!(picked(&rt), Some(Span::Month));
    assert_boxes(&rt, &["older-box"]);
    // Nor does a press that was already on its way delete the other's.
    take_authorized();
    rt.update(super::super::boxes::delete_pressed);
    settle(&mut rt, 3);
    assert!(deletions(&engram, false).is_empty());
    assert!(take_authorized().is_empty());
    assert_eq!(deletions(&engram, true).len(), 2, "each asked once");

    engram.answer(Ok(scenes::v5_reply("delete-preview")));
    used(&mut rt, None);
    until(&mut rt, |rt| boxed(rt, "button:older-confirm").is_some());
    // Cancel in the other window leaves this one's preview alone.
    in_window(&mut rt, &b, |s, tx| {
        super::super::boxes::close(s, pane, tx);
    });
    settle(&mut rt, 3);
    assert_boxes(&rt, &["button:older-confirm"]);
    let month = json!(scenes::NOW - 30 * DAY);
    let previews = deletions(&engram, true);
    assert_eq!(previews.len(), 3);
    assert_eq!(previews[1]["olderThan"], json!(scenes::NOW - 7 * DAY));
    assert_eq!(previews[2]["olderThan"], month);

    engram.answer(Ok(scenes::v5_reply("delete-committed")));
    press(&mut rt, "button:older-confirm");
    until(&mut rt, |rt| boxed(rt, "older-box").is_none());
    let sent = deletions(&engram, false);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["olderThan"], month);
    assert_eq!(picked(&rt), None, "the box is closed, not only hidden");
}

#[test]
fn backup_a_file_restores_with_its_recipe_and_retries_the_same_request() {
    let engram = Engram::default();
    let file_params = json!({
        "paths": ["repo/m/docs/index"], "entry": "repo/m/docs", "manifestId": "example-backup",
        "futureOption": {"nested": [false, null, 2]}
    });
    let part_params = json!({
        "paths": ["repo/m/docs/index"], "entry": "repo/m/docs/index", "manifestId": "example-backup"
    });
    *engram.browse_replies.lock().unwrap() = Some((
        json!({"result": {"items": [
            {"entry": "repo/m/docs", "kind": "repo"},
            {"entry": "repo/m/docs/index", "kind": "repo", "restoreOptions": [
                {"kind": "to_folder", "params": part_params}
            ]}
        ]}}),
        json!({"result": {"items": [
            {"name": "index", "kind": "file", "size": 96_000, "restoreOptions": [
                {"kind": "to_folder", "params": file_params}
            ]}
        ]}}),
    ));
    let mut rt = live(&engram);
    let pane = pane(&rt);
    rt.update(|s, tx| super::super::open_point(s, tx.window_key(), COMPUTER, 1));
    step(&mut rt, "the parts listed", |rt| {
        boxed(rt, "button:restore:1").is_some()
    });
    rt.update(|s, tx| super::super::open_row(s, tx.window_key(), 0));
    // The part's own Restore… is drawn at the same place until the files
    // are read, so the wait is for the file's name.
    step(&mut rt, "the file listed", |rt| {
        boxed(rt, "button:restore:0").is_some()
    });
    assert!(
        boxed(&rt, "button:restore:0").is_some(),
        "a file engram offers a recipe for has a Restore… of its own"
    );
    rt.update(move |s, tx| {
        super::super::key(
            s,
            pane,
            &KeyEvent {
                key: Key::Text("r".into()),
                mods: Mods::default(),
            },
            tx,
        );
    });
    step(&mut rt, "the restore dialog", |rt| {
        boxed(rt, "button:restore").is_some()
    });
    assert_shows(
        &rt,
        &[
            "Restore index",
            "From today 08:00 · Example computer · 96 KB",
        ],
    );
    press(&mut rt, "button:choose");
    rt.resolve_file_dialog(Some("/home/example/restore".into()))
        .unwrap();
    step(&mut rt, "the chosen folder", |rt| {
        let dialog = rt.state.windows.first().dialog.as_ref();
        dialog
            .and_then(|dialog| dialog.as_area::<super::super::dialog::Opened>())
            .is_some_and(|opened| opened.restore.target == "/home/example/restore")
    });
    take_authorized();
    engram.answer(Err(lost()));
    press(&mut rt, "button:restore");
    step(&mut rt, "the lost answer", |rt| {
        rt.state
            .data
            .backup
            .start
            .as_ref()
            .is_some_and(|writing| writing.failure.is_some())
    });
    let first = engram.sent(Op::BackupRestoreStart);
    assert_eq!(first.len(), 1);
    let key = first[0]["requestKey"]
        .as_str()
        .filter(|key| !key.is_empty())
        .unwrap();
    assert_eq!(
        first[0],
        json!({
            "device": COMPUTER, "generation": 1,
            "paths": ["repo/m/docs/index"], "entry": "repo/m/docs", "manifestId": "example-backup",
            "futureOption": {"nested": [false, null, 2]},
            "targetRoot": "/home/example/restore", "requestKey": key
        })
    );
    rt.update(|s, _| gate_later(s, 1.));
    engram.answer(Ok(scenes::v5_reply("restore-child-file-start")));
    press(&mut rt, "button:restore");
    step(&mut rt, "the job line", |rt| boxed(rt, "job").is_some());
    assert_eq!(
        engram.sent(Op::BackupRestoreStart),
        [first[0].clone(), first[0].clone()]
    );
    let authorized = take_authorized();
    assert_eq!(authorized.len(), 2);
    assert_eq!(authorized[0], authorized[1]);

    rt.update(|s, tx| {
        super::super::back(s, tx.window_key());
    });
    step(&mut rt, "the part's restore button", |rt| {
        boxed(rt, "button:restore:1").is_some()
    });
    rt.update(move |s, tx| super::super::dialog::open(s, pane, 1, tx));
    step(&mut rt, "the part's restore dialog", |rt| {
        boxed(rt, "button:restore").is_some()
    });
    let reads = engram.sent(Op::BackupList).len();
    *engram.point_reply.lock().unwrap() = Some(list_with_manifest("new-backup"));
    engram.answer(Err(refused("restore_point_changed")));
    rt.update(|s, _| gate_later(s, 1.));
    press(&mut rt, "button:restore");
    let sent = engram.sent(Op::BackupRestoreStart);
    assert_eq!(sent.len(), 3);
    assert_eq!(sent[2]["paths"], first[0]["paths"]);
    assert_eq!(sent[2]["entry"], "repo/m/docs/index");
    assert_ne!(sent[2]["requestKey"], first[0]["requestKey"]);
    assert_ne!(take_authorized()[0].target, authorized[0].target);
    step(&mut rt, "the replaced backup's refusal", |rt| {
        shows(
            rt,
            "This backup was made anew since the list was read, so nothing was restored.",
        )
    });
    assert_eq!(engram.sent(Op::BackupList).len(), reads + 1);
    assert_eq!(engram.sent(Op::BackupRestoreStart).len(), 3);
}

#[test]
fn backup_export_starts_once_into_a_new_folder_and_the_job_line_follows_it() {
    let engram = Engram::default();
    let mut rt = live(&engram);
    rt.update(|s, tx| super::super::open_point(s, tx.window_key(), COMPUTER, 1));
    until(&mut rt, |rt| boxed(rt, "button:export").is_some());
    press(&mut rt, "button:export");
    until(&mut rt, |rt| boxed(rt, "export-box").is_some());
    let sep = std::path::MAIN_SEPARATOR;
    assert_shows(
        &rt,
        &[
            "Export the restore point from today at 08:00?",
            "Every file it holds is copied into a new folder, as it was then. Nothing in your backups changes.",
            "Into",
            &format!("~{sep}Exports{sep}Example computer 2027-01-15 08.00"),
            "Change\u{2026}",
            "This computer asks you to verify it\u{2019}s you.",
        ],
    );
    // Opening the box sends nothing.
    assert!(engram.sent(Op::BackupExportStart).is_empty());
    take_authorized();
    engram.answer(Ok(scenes::v5_reply("export-start")));
    press(&mut rt, "button:export-confirm");
    until(&mut rt, |rt| {
        boxed(rt, "export-box").is_none() && boxed(rt, "job").is_some()
    });
    let sent = engram.sent(Op::BackupExportStart);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["generationSeq"], 1);
    let dir = sent[0]["dir"].as_str().unwrap().to_owned();
    assert!(
        std::path::Path::new(&dir)
            .ends_with(std::path::Path::new("Exports").join("Example computer 2027-01-15 08.00")),
        "{dir}"
    );
    let authorized = take_authorized();
    assert_eq!(
        authorized,
        vec![alfonso_core::wire::backup::export_operation(
            COMPUTER,
            1,
            Some("11111111111111111111111111111111"),
            &dir
        )]
    );
    assert_eq!(
        engram.sent(Op::BackupJobWatch),
        [json!({"jobId": "00000000000000000000000000000007"})]
    );
}

#[test]
fn backup_export_of_a_replaced_restore_point_goes_back_to_the_list() {
    let engram = Engram::default();
    *engram.point_reply.lock().unwrap() = Some(list_with_manifest("first-backup"));
    let mut rt = live(&engram);
    rt.update(|s, tx| super::super::open_point(s, tx.window_key(), COMPUTER, 1));
    until(&mut rt, |rt| boxed(rt, "button:export").is_some());
    press(&mut rt, "button:export");
    until(&mut rt, |rt| boxed(rt, "button:export-confirm").is_some());

    let reads = engram.sent(Op::BackupList).len();
    *engram.point_reply.lock().unwrap() = Some(list_with_manifest("next-backup"));
    engram.answer(Err(refused("restore_point_changed")));
    press(&mut rt, "button:export-confirm");
    until(&mut rt, |rt| {
        boxed(rt, "opened").is_none()
            && boxed(rt, "points").is_some()
            && rt
                .state
                .data
                .backup
                .points
                .as_ref()
                .is_some_and(|points| points[0].manifest_id.as_deref() == Some("next-backup"))
    });
    assert_shows(
        &rt,
        &["This backup was made anew since the list was read, so nothing was exported."],
    );
    assert_eq!(engram.sent(Op::BackupList).len(), reads + 1);
    let first = engram.sent(Op::BackupExportStart);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0]["manifestId"], "first-backup");
    assert_eq!(boxed(&rt, "job"), None);

    rt.update(|s, tx| super::super::open_point(s, tx.window_key(), COMPUTER, 1));
    until(&mut rt, |rt| boxed(rt, "button:export").is_some());
    press(&mut rt, "button:export");
    until(&mut rt, |rt| boxed(rt, "button:export-confirm").is_some());
    engram.answer(Ok(scenes::v5_reply("export-start")));
    for _ in 0..20 {
        rt.frame(1. / 30.);
    }
    press(&mut rt, "button:export-confirm");
    until(&mut rt, |rt| boxed(rt, "job").is_some());
    let sent = engram.sent(Op::BackupExportStart);
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1]["manifestId"], "next-backup");
    assert_ne!(sent[0]["requestKey"], sent[1]["requestKey"]);
    assert!(
        engram
            .sent(Op::BackupBrowse)
            .iter()
            .all(|params| params.get("manifestId").is_none())
    );
}

fn list_with_manifest(id: &str) -> Value {
    json!({"result": {"items": [{
        "computer": COMPUTER, "thisComputer": true, "generation": 1,
        "manifestId": id, "capturedAt": scenes::SAMPLED, "state": "kept"
    }]}})
}

#[test]
fn backup_the_limit_is_raised_in_one_press_and_one_below_what_is_stored_is_not_sent() {
    let engram = Engram::default();
    let mut rt = live(&engram);
    until(&mut rt, |rt| boxed(rt, "button:limit-change").is_some());
    press(&mut rt, "button:limit-change");
    until(&mut rt, |rt| boxed(rt, "limit-field").is_some());
    assert_shows(
        &rt,
        &[
            "Limit",
            "GB",
            "A higher limit takes effect at once. For a lower one, this computer asks you to verify it\u{2019}s you.",
            "Save",
        ],
    );
    let set = |rt: &mut Runtime<App>, words: &'static str| {
        rt.update(move |s, _| {
            own_mut(s, FIRST).limit = Some(TextEdit::new(words));
        });
        settle(rt, 2);
    };
    // Below what the account stores: said, and nothing sent.
    set(&mut rt, "0");
    take_authorized();
    press(&mut rt, "button:limit-save");
    until(&mut rt, |rt| {
        shows(
            rt,
            "You already store 13 KB, so the limit can\u{2019}t be lower than that.",
        )
    });
    assert!(engram.sent(Op::BackupQuotaSet).is_empty());
    assert!(take_authorized().is_empty());
    // A raise goes out once, in bytes, and the storage is read again.
    set(&mut rt, "5");
    engram.answer(Ok(scenes::v5_reply("quota-raise")));
    press(&mut rt, "button:limit-save");
    until(&mut rt, |rt| {
        boxed(rt, "limit-field").is_none() && boxed(rt, "button:limit-change").is_some()
    });
    assert_eq!(
        engram.sent(Op::BackupQuotaSet),
        [json!({"quotaBytes": 5_000_000_000_u64})]
    );
    assert_eq!(take_authorized(), vec![quota_operation(5_000_000_000)]);
    assert_eq!(engram.sent(Op::BackupUsage).len(), 2);
}

#[test]
fn backup_a_lower_limit_declined_at_the_check_says_so() {
    let engram = Engram::default();
    let mut rt = live(&engram);
    until(&mut rt, |rt| boxed(rt, "button:limit-change").is_some());
    press(&mut rt, "button:limit-change");
    until(&mut rt, |rt| boxed(rt, "limit-field").is_some());
    rt.update(|s, _| {
        own_mut(s, FIRST).limit = Some(TextEdit::new("0.5"));
    });
    settle(&mut rt, 2);
    engram.answer(Err(declined()));
    press(&mut rt, "button:limit-save");
    until(&mut rt, |rt| {
        shows(
            rt,
            &format!("{DID_NOT_COMPLETE}, so the limit wasn\u{2019}t changed."),
        )
    });
    assert_eq!(
        engram.sent(Op::BackupQuotaSet),
        [json!({"quotaBytes": 500_000_000})]
    );
    assert_boxes(&rt, &["limit-field"]);
}

#[test]
fn backup_the_account_maximum_keeps_an_old_limit_visible_and_blocks_a_higher_write() {
    let engram = Engram::default();
    let mut rt = live(&engram);
    until(&mut rt, |rt| boxed(rt, "button:limit-change").is_some());
    rt.update(|s, _| {
        let usage = s.data.backup.usage.as_mut().unwrap();
        usage.limit_bytes = Some(140_000_000_000);
        usage.max_quota_bytes = Some(100_000_000_000);
    });
    settle(&mut rt, 3);
    assert_shows(&rt, &["13 KB of 140 GB"]);
    press(&mut rt, "button:limit-change");
    until(&mut rt, |rt| shows(rt, "At most 100 GB for one account."));
    assert_eq!(own(&rt.state, FIRST).limit.as_ref().unwrap().text, "140");

    rt.update(|s, _| own_mut(s, FIRST).limit = Some(TextEdit::new("145")));
    take_authorized();
    press(&mut rt, "button:limit-save");
    assert!(engram.sent(Op::BackupQuotaSet).is_empty());
    assert!(take_authorized().is_empty());

    rt.update(|s, _| own_mut(s, FIRST).limit = Some(TextEdit::new("100")));
    engram.answer(Err(declined()));
    press(&mut rt, "button:limit-save");
    until(&mut rt, |_| engram.sent(Op::BackupQuotaSet).len() == 1);
    assert_eq!(
        engram.sent(Op::BackupQuotaSet),
        [json!({"quotaBytes": 100_000_000_000_u64})]
    );
    assert_eq!(take_authorized(), vec![quota_operation(100_000_000_000)]);
}
