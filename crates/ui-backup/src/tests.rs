//! The Backup & Restore place in a window with no screen: each state drawn from
//! engram's pinned samples, the reads it makes only while it is in sight, its
//! keys, and its writes, each through the input gate.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use alfonso_core::gate::Gate;
use alfonso_core::panes::backup::jobs::Action;
use alfonso_core::panes::computer_check::DID_NOT_COMPLETE;
use alfonso_core::wire::Op;
use rune::Runtime;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::scenes::{self, reply};
use super::*;
use alfonso_desktop::area::{self, Areas};
use alfonso_desktop::gate::{take_attempted, take_authorized};
use alfonso_desktop::holder::pane_key;
use alfonso_desktop::shown_fields::names_in;
use alfonso_desktop::source::backup::{Event, deliver_for_test, notice};
use alfonso_desktop::state::FIRST;
use alfonso_desktop::test_support::{
    self as support, click, connect, gate_later, gate_of, in_window, keyboard_at, labelled, pair,
    rect_of, settle, settle_gate, top_of, window_used,
};

mod at_rest;
mod calmer;
mod cannot_ask;
mod commands;
mod dialogs;
mod other_computers;
mod recovery;
mod recovery_lock;
mod removal;
mod removed;
mod replacement;
mod setup;
mod tab;
mod turning_on;
mod writes;

/// This page alone stands among the areas in the windows of these tests.
static AREAS: Areas = Areas {
    panes: &[PANE],
    states: &[new_state],
    scenes: &[SCENES],
    after_stats: &[POLL],
    can_ask_again: &[CAN_ASK_AGAIN],
};

/// The library's window of the sample fleet, with this page in it.
fn window_of(size: (f32, f32)) -> Runtime<App> {
    area::set_for_tests(&AREAS);
    support::window_of(size)
}

/// The same window, whose state `before` changes ahead of its first frame.
fn window_starting(size: (f32, f32), before: impl FnOnce(&mut App)) -> Runtime<App> {
    area::set_for_tests(&AREAS);
    support::window_starting(size, before)
}

/// The same window with a second one opened from it, and that one's key.
fn two_windows() -> (Runtime<App>, String) {
    area::set_for_tests(&AREAS);
    support::two_windows()
}

fn until(rt: &mut Runtime<App>, ready: impl Fn(&Runtime<App>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while !ready(rt) {
        assert!(
            Instant::now() < deadline,
            "the Backup & Restore window did not draw the expected state"
        );
        rt.frame(0.01);
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Where the element with test id `id` is drawn.
fn boxed(rt: &Runtime<App>, id: &str) -> Option<[f32; 4]> {
    rt.elements()
        .into_iter()
        .find(|element| element.test_id.as_deref() == Some(id) && !element.exiting)
        .map(|element| element.rect)
}

/// Whether the card for another computer is the window's open dialog.
fn shows_the_setup_dialog(rt: &Runtime<App>) -> bool {
    let dialog = rt.state.windows.first().dialog.as_ref();
    dialog.is_some_and(|dialog| dialog.as_area::<super::setup::Opened>().is_some())
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    top_of(rt, words).is_some()
}

fn scene(state: &str) -> Runtime<App> {
    let mut rt = window_of((1400., 900.));
    let state = state.to_owned();
    rt.update(move |s, _| scenes::story(s, &state));
    until(&mut rt, |rt| boxed(rt, "head").is_some());
    rt
}

/// The sample's restore folder as the dialog shows it, with this system's
/// separator: "~/Restored/tree 2027-01-15", or "~\Restored\tree 2027-01-15"
/// on Windows.
fn restored_shown() -> String {
    let sep = std::path::MAIN_SEPARATOR;
    format!("~{sep}Restored{sep}tree 2027-01-15")
}

fn assert_shows(rt: &Runtime<App>, words: &[&str]) {
    for said in words {
        assert!(shows(rt, said), "missing {said:?}");
    }
}

fn assert_boxes(rt: &Runtime<App>, ids: &[&str]) {
    for id in ids {
        assert!(boxed(rt, id).is_some(), "missing box {id}");
    }
}

#[test]
fn backup_rest_draws_how_backups_stand_from_the_samples() {
    let rt = scene("rest");
    assert_boxes(
        &rt,
        &[
            "head",
            "button:pause",
            "points",
            "point:Example computer:0",
            "storage",
            "computers",
            "runs",
            "recovery",
        ],
    );
    assert_shows(
        &rt,
        &[
            "Backup & Restore",
            "Up to date · last backup today at 08:00 · next tomorrow at 08:00",
            "Restore points",
            "2 kept · the newest 7 of each computer stay, older ones 7 days",
            "Example computer",
            "Example peer",
            "Today 08:00",
            "Manual",
            "1 item · 12 KB new",
            "Storage",
            "13 KB of 1 GB",
            "Current backups",
            "12.4 KB",
            "Recovery copy",
            "0.2 KB",
            "Too early to say when it fills.",
            "Last backup today at 08:00 · 2 restore points",
            "No backup yet · 0 restore points",
            "Recent backups",
            "Today 08:00 · 1 s",
            // The v5 overview's recovery copy is sealed with the vault's
            // recovery key; the old code's card is gone.
            "Recovery",
            "Keep your recovery key safe. It brings these backups back if you lose all your computers, with a later version of CortexKit.",
        ],
    );
    assert!(!shows(&rt, "Recovery code"));
    // The Storage card offers to change the limit, now that engram can set
    // it; the field opens only on a press. No job runs.
    assert_boxes(&rt, &["limit", "button:limit-change"]);
    assert_shows(&rt, &["Change the limit\u{2026}"]);
    assert_eq!(boxed(&rt, "limit-field"), None);
    // Only this computer's own newest point is listed, and it can't be
    // deleted: its heading offers no "Delete older\u{2026}".
    assert_eq!(boxed(&rt, "button:older"), None);
    assert_eq!(boxed(&rt, "job"), None);
    assert_eq!(boxed(&rt, "notice"), None);
}

#[test]
fn backup_paused_says_so_and_offers_resume() {
    let rt = scene("paused");
    assert_boxes(&rt, &["notice", "button:resume"]);
    assert_eq!(boxed(&rt, "button:pause"), None);
    assert_shows(
        &rt,
        &[
            "Paused · last backup today at 08:00",
            "Backups are paused until you resume them.",
            "Resume backups",
        ],
    );
}

#[test]
fn backup_opened_lists_the_parts_with_restore() {
    let rt = scene("opened");
    assert_boxes(
        &rt,
        &[
            "opened",
            "back",
            "entry:0",
            "button:restore:0",
            "button:export",
            "delete-blocked",
        ],
    );
    assert_eq!(boxed(&rt, "points"), None);
    // The sample's one point is its computer's newest: instead of Delete…,
    // a quiet line says why it can't go.
    assert_eq!(boxed(&rt, "button:delete"), None);
    assert_shows(
        &rt,
        &[
            "Today 08:00",
            "Example computer",
            "tree",
            "96 KB",
            "Export\u{2026}",
            "The newest restore point can\u{2019}t be deleted.",
        ],
    );
}

/// The page in a window `size` large, as [`scene`] shows it in a wide one.
fn scene_in(size: (f32, f32), state: &str) -> Runtime<App> {
    let mut rt = window_of(size);
    let state = state.to_owned();
    rt.update(move |s, _| scenes::story(s, &state));
    until(&mut rt, |rt| boxed(rt, "head").is_some());
    settle(&mut rt, 4);
    rt
}

/// Where the text `words` is drawn, on however many lines.
fn text_rect(rt: &Runtime<App>, words: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|element| element.text.as_deref() == Some(words) && !element.exiting)
        .unwrap_or_else(|| panic!("{words:?} is drawn"))
        .rect
}

/// With less than 460 for the restore points beside the right column, the
/// page is one column, so the narrowest window still says which restore
/// point is open and what its folder is called.
#[test]
fn backup_narrow_stands_in_one_column_and_keeps_its_names() {
    for size in [(980., 640.), (1100., 760.)] {
        let rt = scene_in(size, "opened");
        let [x, y, w, h] = boxed(&rt, "opened").unwrap();
        for words in [
            "Today 08:00",
            "Example computer",
            "tree",
            "The newest restore point can\u{2019}t be deleted.",
        ] {
            let at = text_rect(&rt, words);
            assert!(at[2] > 20., "{size:?}: {words:?} has room: {at:?}");
            assert!(
                at[0] >= x && at[0] + at[2] <= x + w && at[1] + at[3] <= y + h,
                "{size:?}: {words:?} stays in its card: {at:?} in {:?}",
                [x, y, w, h]
            );
        }
        let storage = boxed(&rt, "storage").expect("storage is under the list");
        assert!(storage[1] >= y + h && storage[0] == x && storage[2] == w);
        let order = ["storage", "computers", "runs"].map(|id| boxed(&rt, id).unwrap()[1]);
        assert!(order.is_sorted(), "{order:?}");
        assert!(w >= 460., "{size:?}: the list is {w} wide");
    }
    let rt = scene("opened");
    let (list, storage) = (
        boxed(&rt, "opened").unwrap(),
        boxed(&rt, "storage").unwrap(),
    );
    assert!(storage[0] >= list[0] + list[2] && list[2] >= 460.);
}

/// Why the newest restore point stays has a line of its own in every width.
#[test]
fn backup_why_a_point_stays_is_under_its_heading() {
    for size in [(980., 640.), (1400., 900.)] {
        let rt = scene_in(size, "opened");
        let export = boxed(&rt, "button:export").unwrap();
        let why = boxed(&rt, "delete-blocked").unwrap();
        assert!(why[1] >= export[1] + export[3], "{size:?}: {why:?}");
        assert!(why[1] < boxed(&rt, "entry:0").unwrap()[1]);
        let heading = text_rect(&rt, "Today 08:00");
        assert_eq!(why[0], heading[0], "{size:?}: in line with the heading");
    }
}

/// A folder opened from far down a narrow page starts at its top.
#[test]
fn backup_narrow_opens_a_level_at_its_top() {
    let mut rt = scene_in((980., 640.), "opened");
    let page = boxed(&rt, "column").unwrap();
    rt.wheel_event(rune::WheelEvent::new(0., -900.).at(page[0] + 50., page[1] + 100.));
    for _ in 0..90 {
        rt.frame(1. / 60.);
    }
    assert!(boxed(&rt, "opened").unwrap()[1] < page[1], "it scrolled");
    rt.update(|s, _| super::open_row(s, FIRST, 0));
    settle(&mut rt, 4);
    assert_eq!(boxed(&rt, "opened").unwrap()[1], page[1]);
}

#[test]
fn backup_folder_shows_a_page_of_files_each_with_restore() {
    let rt = scene("folder");
    assert_boxes(&rt, &["opened", "entry:0"]);
    // engram offers each file its own recipe: the file restores alone.
    assert_boxes(&rt, &["button:restore:0"]);
    // Deleting and exporting stand at the restore point's top only.
    assert_eq!(boxed(&rt, "button:export"), None);
    assert_eq!(boxed(&rt, "delete-blocked"), None);
    assert_shows(
        &rt,
        &[
            "Example computer · manual backup",
            "data.bin",
            "96 KB",
            "Showing 1 of 2 · more load as you scroll",
        ],
    );
}

#[test]
fn backup_restore_dialog_names_the_part_and_its_folder() {
    let rt = scene("restore");
    assert_boxes(&rt, &["folder", "button:choose", "button:restore"]);
    assert_shows(
        &rt,
        &[
            "Restore tree",
            "From today 08:00 · Example computer · 96 KB",
            "Restore to",
            &restored_shown(),
            alfonso_core::panes::backup::DIALOG_SAYS,
        ],
    );
}

#[test]
fn backup_running_restore_shows_how_far_with_cancel() {
    let rt = scene("running");
    assert_boxes(&rt, &["job", "button:cancel"]);
    assert_shows(&rt, &["Restoring tree", "5.1 of 12 KB · 1 of 3 items"]);
}

#[test]
fn backup_done_restore_says_what_came_back_and_where() {
    let rt = scene("done");
    assert_boxes(&rt, &["job", "button:show", "button:dismiss"]);
    assert_shows(
        &rt,
        &[
            "Restored tree",
            &format!("2 files into {}.", restored_shown()),
            alfonso_core::panes::document::FileCommand::ShowInFolder.label(),
            "Done",
        ],
    );
}

#[test]
fn backup_a_pause_shows_the_upload_stopping_and_its_run_as_no_failure() {
    let sentence = "Backups are paused until you resume them. The backup that was uploading goes on after that.";
    let rt = scene("paused-ending");
    assert_boxes(&rt, &["notice", "stopping", "button:resume"]);
    assert_shows(&rt, &[sentence, "Stopping the upload\u{2026}"]);
    let rt = scene("paused-waits");
    assert_eq!(boxed(&rt, "stopping"), None);
    let reason = "The upload stopped because you paused backups. It goes on when the pause ends.";
    assert_shows(
        &rt,
        &[
            sentence,
            "Today 08:00 \u{b7} saved here, upload waiting",
            reason,
        ],
    );
    let danger = rt.state.palette.danger;
    let said = rt
        .elements()
        .into_iter()
        .find(|element| element.text.as_deref() == Some(reason))
        .unwrap();
    assert_ne!(said.text_color, Some(danger));
}

/// A restore that brought back a damaged database names it, and what the
/// database's check said shows only once a person asks, by pointer or by key.
#[test]
fn backup_a_damaged_database_is_named_and_its_details_open_on_demand() {
    const DETAIL: &str = "row 1 missing from index by_a";
    const TOGGLE: &str = "button:job-details";
    let mut rt = scene("done-damaged");
    assert_boxes(&rt, &["job", "damaged", TOGGLE, "button:show"]);
    assert_shows(
        &rt,
        &[
            "Restored, with one file to look at",
            "The database of Approvals was already damaged when it was backed up. It was restored as it is.",
            "approvals.db",
            "Show details",
        ],
    );
    assert!(!shows(&rt, DETAIL));
    let at = boxed(&rt, TOGGLE).unwrap();
    click(&mut rt, at);
    until(&mut rt, |rt| shows(rt, DETAIL));
    assert_shows(&rt, &["Hide details"]);
    rt.update(|s, _| gate_later(s, 1.));
    rt.frame(1.);
    let at = boxed(&rt, TOGGLE).unwrap();
    click(&mut rt, at);
    until(&mut rt, |rt| boxed(rt, "damaged-detail").is_none());

    let pane = pane(&rt);
    rt.update(move |_, tx| tx.focus(pane_key(pane), false));
    settle(&mut rt, 2);
    for _ in 0..4 {
        rt.key(KeyEvent {
            key: Key::Tab,
            mods: Mods::default(),
        });
        settle(&mut rt, 2);
    }
    assert!(
        rt.elements()
            .iter()
            .any(|element| element.focused && element.test_id.as_deref() == Some(TOGGLE)),
        "Tab goes over Pause backups, Show in folder and Done to the details"
    );
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    until(&mut rt, |rt| shows(rt, DETAIL));
}

#[test]
fn backup_export_failure_says_what_went_wrong() {
    let rt = scene("export-failed");
    assert_boxes(&rt, &["job", "button:dismiss"]);
    assert_shows(
        &rt,
        &[
            "Export didn\u{2019}t finish",
            "This restore point can\u{2019}t be opened: its recovery copy isn\u{2019}t stored. Nothing was written to the disk.",
            "Close",
        ],
    );
}

/// A reply as a call returns it.
type Answer = Result<Vec<u8>, CallError>;

/// engram as these tests have it: every request kept in order, each read
/// answered with its pinned sample, and each write with the reply queued.
/// The restore points and a folder's files come from the v5 set, whose
/// points say whether each can be deleted and whose files carry their own
/// recipe.
#[derive(Clone, Default)]
struct Engram {
    sent: Arc<Mutex<Vec<(Op, Value)>>>,
    writes: Arc<Mutex<Vec<Answer>>>,
    /// The v5 sample `backup.list` answers; `restore-points` when unset.
    points: Arc<Mutex<Option<&'static str>>>,
    point_reply: Arc<Mutex<Option<Value>>>,
    browse_replies: Arc<Mutex<Option<(Value, Value)>>>,
    entry_pages: Arc<Mutex<std::collections::VecDeque<Answer>>>,
    /// The reads engram refuses for now.
    refuses: Arc<Mutex<Vec<Op>>>,
    /// This computer isn't in a backup: engram answers how that stands, and
    /// refuses every read of what a backup holds.
    outside: Arc<Mutex<bool>>,
    /// Whether the restore points go on past the first page, and the code
    /// engram refuses the next one with, if it does.
    older: Arc<Mutex<Option<Option<&'static str>>>>,
    /// The same for the files in a folder.
    more_files: Arc<Mutex<Option<Option<&'static str>>>>,
    /// The v5 sample the overview's watch answers; the v1 `overview-watch`
    /// when unset.
    watch: Arc<Mutex<Option<&'static str>>>,
    /// The overview the watch gives instead of a sample.
    overview: Arc<Mutex<Option<Value>>>,
    overview_read: Arc<Mutex<Option<Value>>>,
    /// The v5 sample `backup.computers` answers; `computers` when unset.
    computers: Arc<Mutex<Option<&'static str>>>,
    computer_reply: Arc<Mutex<Option<Value>>>,
}

fn refusal(name: &str) -> CallError {
    let reply: Value = serde_json::from_slice(&reply(name)).unwrap();
    CallError::Module(subc_protocol::ErrorBody {
        code: reply["code"].as_str().unwrap().into(),
        message: reply["message"].as_str().unwrap().into(),
        detail: Some(reply["detail"].clone()),
    })
}

/// What engram answers `method` with on an invited computer that isn't in a
/// backup yet.
fn before_the_first(method: &str) -> Result<Value, CallError> {
    let recorded: Value = serde_json::from_str(include_str!(
        "../../../fixtures/engram-before-first-backup-v1-pretag/before-the-first-backup.json"
    ))
    .unwrap();
    let said = &recorded["replies"][method];
    let reply = &said["reply"];
    match said["frame"].as_str().unwrap() {
        "error" => Err(CallError::Module(subc_protocol::ErrorBody {
            code: reply["code"].as_str().unwrap().into(),
            message: reply["message"].as_str().unwrap().into(),
            detail: Some(reply["detail"].clone()),
        })),
        _ => Ok(reply["result"].clone()),
    }
}

fn refused(code: &str) -> CallError {
    CallError::Module(subc_protocol::ErrorBody::new(code, "not now"))
}

/// The recorded restore point as the first of two pages, or as an older one
/// on the second.
fn points_page(second: bool) -> Vec<u8> {
    let mut page: Value = serde_json::from_slice(&scenes::v5_reply("restore-points")).unwrap();
    let result = &mut page["result"];
    if second {
        result["items"][0]["generation"] = json!(7);
        result["items"][0]["capturedAt"] = json!(scenes::SAMPLED - 86_400_000);
        result["items"][0]["deletable"] = json!(true);
        result["items"][0]["deletableReason"] = Value::Null;
    } else {
        result["nextCursor"] = json!("<opaque-cursor>");
    }
    serde_json::to_vec(&page).unwrap()
}

/// The recorded folder as the first of two pages, or one more file on the
/// second.
fn files_page(second: bool) -> Vec<u8> {
    let mut page: Value = serde_json::from_slice(&scenes::project_listing(scenes::v5_reply(
        "browse-children",
    )))
    .unwrap();
    let result = &mut page["result"];
    if second {
        result["items"].as_array_mut().unwrap().truncate(1);
        result["items"][0]["name"] = json!("one-more.bin");
        result.as_object_mut().unwrap().remove("nextCursor");
    } else {
        result["nextCursor"] = json!("<opaque-cursor>");
    }
    serde_json::to_vec(&page).unwrap()
}

impl Engram {
    fn install(&self, s: &mut App) {
        let engram = self.clone();
        alfonso_desktop::source::backup::stand_in(
            s,
            Arc::new(move |op, params| {
                engram.sent.lock().unwrap().push((op, params.clone()));
                match op {
                    _ if engram.refuses.lock().unwrap().contains(&op) => {
                        Err(refused("store_error"))
                    }
                    Op::BackupUsage | Op::BackupComputers | Op::BackupHistory | Op::BackupList
                        if *engram.outside.lock().unwrap() =>
                    {
                        Err(before_the_first(op.name()).unwrap_err())
                    }
                    Op::BackupOverviewWatch if engram.overview.lock().unwrap().is_some() => {
                        Ok(serde_json::to_vec(&*engram.overview.lock().unwrap()).unwrap())
                    }
                    Op::BackupOverview if engram.overview_read.lock().unwrap().is_some() => {
                        Ok(serde_json::to_vec(&*engram.overview_read.lock().unwrap()).unwrap())
                    }
                    Op::BackupOverviewWatch => Ok(match *engram.watch.lock().unwrap() {
                        Some(name) => scenes::v5_reply(name),
                        None => reply("overview-watch"),
                    }),
                    Op::BackupUsage => Ok(reply("usage")),
                    Op::BackupComputers if engram.computer_reply.lock().unwrap().is_some() => {
                        Ok(serde_json::to_vec(&*engram.computer_reply.lock().unwrap()).unwrap())
                    }
                    Op::BackupComputers => Ok(scenes::v5_reply(
                        engram.computers.lock().unwrap().unwrap_or("computers"),
                    )),
                    Op::BackupHistory => Ok(reply("history")),
                    Op::BackupList if engram.point_reply.lock().unwrap().is_some() => {
                        Ok(serde_json::to_vec(&*engram.point_reply.lock().unwrap()).unwrap())
                    }
                    Op::BackupList if engram.older.lock().unwrap().is_some() => {
                        let next = params.get("cursor").is_some();
                        let refusal = engram.older.lock().unwrap().flatten();
                        match refusal.filter(|_| next) {
                            Some(code) => Err(refused(code)),
                            None => Ok(points_page(next)),
                        }
                    }
                    Op::BackupList => Ok(scenes::v5_reply(
                        engram.points.lock().unwrap().unwrap_or("restore-points"),
                    )),
                    Op::BackupBrowse
                        if params.get("entry").is_none()
                            && !engram.entry_pages.lock().unwrap().is_empty() =>
                    {
                        engram.entry_pages.lock().unwrap().pop_front().unwrap()
                    }
                    Op::BackupBrowse if engram.browse_replies.lock().unwrap().is_some() => {
                        let replies = engram.browse_replies.lock().unwrap();
                        let (entries, children) = replies.as_ref().unwrap();
                        let reply = if params.get("entry").is_none() {
                            entries
                        } else {
                            children
                        };
                        Ok(serde_json::to_vec(reply).unwrap())
                    }
                    Op::BackupBrowse if params.get("entry").is_none() => {
                        let mut body: Value = serde_json::from_slice(&scenes::project_listing(
                            reply("browse-entries"),
                        ))
                        .unwrap();
                        body["result"]["items"][0]["kind"] = json!("repo");
                        body["result"]["items"][0]["restoreOptions"][0]["params"]["generation"] =
                            params["generation"].clone();
                        Ok(serde_json::to_vec(&body).unwrap())
                    }
                    Op::BackupBrowse if engram.more_files.lock().unwrap().is_some() => {
                        let next = params.get("cursor").is_some();
                        let refusal = engram.more_files.lock().unwrap().flatten();
                        match refusal.filter(|_| next) {
                            Some(code) => Err(refused(code)),
                            None => Ok(files_page(next)),
                        }
                    }
                    Op::BackupBrowse => {
                        Ok(scenes::project_listing(scenes::v5_reply("browse-children")))
                    }
                    Op::BackupJobWatch => Ok(reply("job-watch-terminal")),
                    _ => engram.writes.lock().unwrap().remove(0),
                }
            }),
        );
    }

    fn answer(&self, answer: Answer) {
        self.writes.lock().unwrap().push(answer);
    }

    /// From now on `backup.list` answers the v5 sample `name`.
    fn list(&self, name: &'static str) {
        *self.points.lock().unwrap() = Some(name);
    }

    /// From now on the overview's watch answers the v5 sample `name`.
    fn watch(&self, name: &'static str) {
        *self.watch.lock().unwrap() = Some(name);
    }

    /// From now on `backup.computers` answers the v5 sample `name`.
    fn computers(&self, name: &'static str) {
        *self.computers.lock().unwrap() = Some(name);
    }

    /// From now on the overview's watch gives `overview`.
    fn overview(&self, overview: Value) {
        *self.overview.lock().unwrap() = Some(overview);
    }

    fn sent(&self, op: Op) -> Vec<Value> {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .filter(|(sent, _)| *sent == op)
            .map(|(_, params)| params.clone())
            .collect()
    }
}

fn pane(rt: &Runtime<App>) -> u64 {
    rt.state
        .view_of(FIRST)
        .root
        .panes()
        .into_iter()
        .find(|(_, kind)| *kind == Component::Backup)
        .unwrap()
        .0
}

/// A window on the place with `engram` standing in, its gate settled.
fn live(engram: &Engram) -> Runtime<App> {
    let mut rt = window_of((1400., 900.));
    show(&mut rt, engram);
    rt
}

/// Shows the place in the first window of `rt`, as [`live`] has it.
fn show(rt: &mut Runtime<App>, engram: &Engram) {
    rt.update(|s, _| {
        // The samples' times read as this morning's at the scenes' clock.
        s.pin_sample_time(scenes::NOW);
        settle_gate(s, FIRST);
        engram.install(s);
        s.show_view_keyed(alfonso_core::panes::backup::TITLE);
    });
    until(rt, |rt| shows(rt, "Today 08:00"));
    let pane = pane(rt);
    rt.update(move |_, tx| tx.focus(pane_key(pane), false));
    settle(rt, 2);
}

#[test]
fn backup_reads_only_while_in_sight_and_watches_what_changes() {
    let engram = Engram::default();
    let mut rt = window_of((1400., 900.));
    rt.update(|s, _| {
        s.pin_sample_time(scenes::NOW);
        engram.install(s);
    });
    settle(&mut rt, 3);
    assert!(
        engram.sent.lock().unwrap().is_empty(),
        "read before the place showed"
    );
    rt.update(|s, _| s.show_view_keyed(alfonso_core::panes::backup::TITLE));
    until(&mut rt, |rt| shows(rt, "Today 08:00"));
    settle(&mut rt, 5);
    for op in [
        Op::BackupOverviewWatch,
        Op::BackupUsage,
        Op::BackupComputers,
        Op::BackupHistory,
        Op::BackupList,
    ] {
        assert_eq!(engram.sent(op).len(), 1, "{op:?}");
    }
    // The watch covers how backups stand: the overview is never polled.
    assert!(engram.sent(Op::BackupOverview).is_empty());
    assert_eq!(engram.sent(Op::BackupList)[0], json!({"limit": 50}));
    rt.update(|s, _| s.show_view_keyed("Flows"));
    settle(&mut rt, 3);
    assert_eq!(engram.sent(Op::BackupList).len(), 1);
}

#[test]
fn backup_sees_another_computers_first_backup_without_leaving() {
    let engram = Engram::default();
    let mut computers: Value = serde_json::from_slice(&scenes::v5_reply("computers")).unwrap();
    let other = json!({
        "computer": "second", "thisComputer": false, "name": "Second Desk",
        "state": "behind", "lastBackupAt": null, "restorePoints": 0
    });
    let rows = computers["result"]["items"].as_array_mut().unwrap();
    rows.truncate(1);
    rows.push(other);
    *engram.computer_reply.lock().unwrap() = Some(computers.clone());
    let mut rt = live(&engram);
    assert_shows(&rt, &["No backup yet · 0 restore points"]);

    computers["result"]["items"][1]["lastBackupAt"] = json!(scenes::SAMPLED);
    computers["result"]["items"][1]["restorePoints"] = json!(1);
    *engram.computer_reply.lock().unwrap() = Some(computers);
    let mut list: Value = serde_json::from_slice(&scenes::v5_reply("restore-points")).unwrap();
    let rows = list["result"]["items"].as_array_mut().unwrap();
    let mut point = rows[0].clone();
    point["computer"] = json!("second");
    point["thisComputer"] = json!(false);
    rows.push(point);
    *engram.point_reply.lock().unwrap() = Some(list);

    rt.frame(8.);
    settle(&mut rt, 3);
    assert_eq!(engram.sent(Op::BackupList).len(), 1);
    rt.frame(2.1);
    until(&mut rt, |rt| {
        rt.state
            .data
            .backup
            .points
            .as_ref()
            .is_some_and(|points| points.len() == 2)
            && rt
                .state
                .data
                .backup
                .computers
                .as_ref()
                .is_some_and(|computers| {
                    computers.iter().any(|computer| {
                        computer.computer == "second" && computer.restore_points == Some(1)
                    })
                })
    });
    assert_eq!(engram.sent(Op::BackupOverviewWatch).len(), 1);
    assert_eq!(engram.sent(Op::BackupComputers).len(), 2);
    assert_eq!(engram.sent(Op::BackupList).len(), 2);
    rt.frame(30.);
    settle(&mut rt, 3);
    assert_eq!(
        engram.sent(Op::BackupList).len(),
        2,
        "the first backup is no longer pending"
    );
    rt.update(|s, _| s.show_view_keyed("Flows"));
    settle(&mut rt, 3);
    rt.frame(61.);
    assert_eq!(engram.sent(Op::BackupList).len(), 2, "the page is hidden");
}

#[test]
fn backup_reads_again_when_engram_is_still_checking_the_account() {
    let engram = Engram::default();
    *engram.outside.lock().unwrap() = true;
    engram.overview(json!({"state": "off", "setup": {"state": "off", "checking": true}}));
    let mut rt = window_of((1400., 900.));
    rt.update(|s, _| {
        engram.install(s);
        s.show_view_keyed(alfonso_core::panes::backup::TITLE);
    });
    settle(&mut rt, 8);
    assert_eq!(
        rt.elements()
            .iter()
            .filter(|el| el.text.as_deref() == Some("Reading…") && !el.exiting)
            .count(),
        1
    );
    assert!(!shows(&rt, "Backups aren’t set up for this account yet."));
    assert!(engram.sent(Op::BackupOverview).is_empty());

    *engram.overview_read.lock().unwrap() = Some(json!({"result": {"state": "off", "setup": {
        "state": "off", "invitation": "invited"
    }}}));
    rt.frame(10.1);
    until(&mut rt, |rt| boxed(rt, "button:setup-turn-on").is_some());
    assert!(!shows(&rt, "Reading…"));
    assert_eq!(engram.sent(Op::BackupOverview).len(), 1);
    assert_eq!(engram.sent(Op::BackupOverviewWatch).len(), 1);
}

/// The next pages of restore points asked for.
fn next_pages(engram: &Engram) -> usize {
    engram
        .sent(Op::BackupList)
        .iter()
        .filter(|params| params.get("cursor").is_some())
        .count()
}

/// A refused next page goes again after a pause that grows, not at every
/// poll, says so under the points meanwhile, and at once on Try again.
#[test]
fn backup_a_refused_next_page_waits_says_so_and_goes_on_try_again() {
    use alfonso_core::panes::backup::OLDER_UNREAD;
    use alfonso_desktop::source::backup::{hold_test_reply, release_test_reply};
    use alfonso_desktop::test_support::waiting;
    let engram = Engram::default();
    *engram.older.lock().unwrap() = Some(Some("store_error"));
    let mut rt = live(&engram);
    until(&mut rt, |rt| shows(rt, OLDER_UNREAD));
    assert_eq!(next_pages(&engram), 1);
    for _ in 0..25 {
        rt.frame(1.);
    }
    assert_eq!(next_pages(&engram), 1, "asked again before its pause ended");
    rt.frame(6.);
    settle(&mut rt, 2);
    assert_eq!(next_pages(&engram), 2, "never asked again by itself");
    assert!(shows(&rt, OLDER_UNREAD), "the quiet try took the line away");
    for _ in 0..50 {
        rt.frame(1.);
    }
    assert_eq!(next_pages(&engram), 2, "the second pause isn't longer");

    *engram.older.lock().unwrap() = Some(None);
    let again = format!("backup-{}-older-again", pane(&rt));
    rt.update(|s, _| hold_test_reply(s, Op::BackupList));
    let seen = waiting::observe(
        &mut rt,
        &again,
        |_| next_pages(&engram) == 3,
        |rt| {
            assert!(shows(rt, OLDER_UNREAD));
            rt.update(|s, _| release_test_reply(s));
        },
        |rt| !shows(rt, OLDER_UNREAD),
    );
    assert!(
        seen.while_waiting().is_empty(),
        "{:?}",
        seen.while_waiting()
    );
    assert_eq!(seen.focus_problem(), None);
    assert_eq!(next_pages(&engram), 3);
    assert_eq!(rt.state.data.backup.points.as_ref().unwrap().len(), 2);
    for _ in 0..20 {
        rt.frame(1.);
    }
    assert_eq!(
        next_pages(&engram),
        3,
        "an answered page was asked for again before the next refresh"
    );
}

const ON_ARRIVING: [Op; 4] = [
    Op::BackupUsage,
    Op::BackupComputers,
    Op::BackupHistory,
    Op::BackupList,
];

/// The place with everything it reads on arriving refused, while the
/// overview's watch answers.
fn arrived_too_early() -> (Runtime<App>, Engram) {
    let engram = Engram::default();
    *engram.refuses.lock().unwrap() = ON_ARRIVING.to_vec();
    let mut rt = window_of((1400., 900.));
    let theirs = engram.clone();
    rt.update(move |s, _| {
        s.pin_sample_time(scenes::NOW);
        theirs.install(s);
        s.show_view_keyed(alfonso_core::panes::backup::TITLE);
    });
    settle(&mut rt, 5);
    for op in ON_ARRIVING {
        assert_eq!(engram.sent(op).len(), 1, "{op:?}");
    }
    assert!(!shows(&rt, "Today 08:00"));
    (rt, engram)
}

/// The reads made when Backup & Restore opens are retried after a pause while they fail.
/// Only the account lists have a scheduled refresh once they answer.
#[test]
fn backup_reads_that_failed_on_arriving_are_read_again_while_it_shows() {
    let (mut rt, engram) = arrived_too_early();
    for _ in 0..25 {
        rt.frame(1.);
    }
    for op in ON_ARRIVING {
        assert_eq!(engram.sent(op).len(), 1, "{op:?} was read again at once");
    }
    engram.refuses.lock().unwrap().clear();
    for _ in 0..7 {
        rt.frame(1.);
    }
    until(&mut rt, |rt| shows(rt, "Today 08:00"));
    let held = &rt.state.data.backup;
    assert!(held.usage.is_some() && held.computers.is_some() && held.history.is_some());
    for _ in 0..20 {
        rt.frame(1.);
    }
    for op in ON_ARRIVING {
        assert_eq!(engram.sent(op).len(), 2, "{op:?}");
    }
    rt.frame(10.);
    settle(&mut rt, 3);
    for op in [Op::BackupUsage, Op::BackupHistory] {
        assert_eq!(engram.sent(op).len(), 2, "{op:?} is not an account list");
    }
    for op in [Op::BackupComputers, Op::BackupList] {
        assert_eq!(engram.sent(op).len(), 3, "{op:?} refreshes after a minute");
    }
}

/// engram restarting ends the overview's watch, too. Once that answers
/// again, what failed meanwhile is read at once, and only that.
#[test]
fn backup_reads_that_failed_go_at_once_when_the_overview_comes_back() {
    let (mut rt, engram) = arrived_too_early();
    engram
        .refuses
        .lock()
        .unwrap()
        .retain(|op| *op != Op::BackupUsage);
    rt.update(|s, _| {
        let overview = s.data.backup.overview.clone().unwrap();
        deliver_for_test(s, Event::OverviewFailed("It stopped.".into()));
        deliver_for_test(s, Event::Overview(overview));
    });
    settle(&mut rt, 3);
    for op in ON_ARRIVING {
        assert_eq!(engram.sent(op).len(), 2, "{op:?}");
    }
    assert!(rt.state.data.backup.usage.is_some());
    rt.update(|s, _| {
        let overview = s.data.backup.overview.clone().unwrap();
        deliver_for_test(s, Event::Overview(overview));
    });
    settle(&mut rt, 3);
    assert_eq!(
        engram.sent(Op::BackupHistory).len(),
        2,
        "each notice read it"
    );
}

#[test]
fn backup_damaged_overview_keeps_the_page_and_clears_on_the_next_overview() {
    let mut rt = scene("rest");
    rt.update(|s, _| {
        let damage = alfonso_core::wire::DamagedRead::from_refusal(
            "engram",
            "store_damaged",
            "The backup records can't be read.",
        )
        .unwrap();
        deliver_for_test(s, Event::OverviewDamaged(damage));
    });
    let words = "The backup records can't be read.";
    until(&mut rt, |rt| shows(rt, words));
    assert!(shows(&rt, "Call the doctor"));
    assert!(rt.state.data.backup.overview.is_some());
    rt.update(|s, _| {
        let overview = s.data.backup.overview.clone().unwrap();
        // The page doesn't wait for figures that a damaged database can't give.
        s.data.backup.overview = None;
        assert!(opening_ready(s, s.windows.first_id()));
        deliver_for_test(s, Event::Overview(overview));
    });
    until(&mut rt, |rt| !shows(rt, words));
}

/// Backup and Restore still answers over its damaged database. Its sentence
/// stands there once, with the way to the doctor.
#[test]
fn backup_a_damaged_database_in_the_overview_leads_to_the_doctor() {
    let words = "The database of Backup and Restore is damaged, so nothing is backed up right now. It can be repaired.";
    let mut rt = scene("rest");
    let damaged = |rt: &mut Runtime<App>, damaged: bool| {
        rt.update(move |s, _| {
            let mut overview = s.data.backup.overview.clone().unwrap();
            overview.code = damaged.then(|| "store_damaged".into());
            overview.sentence = damaged.then(|| words.into());
            if damaged {
                overview.state = alfonso_core::wire::backup::State::Failing;
            }
            deliver_for_test(s, Event::Overview(overview));
        });
    };
    damaged(&mut rt, true);
    until(&mut rt, |rt| shows(rt, words));
    settle(&mut rt, 3);
    assert!(shows(&rt, "Call the doctor"));
    assert!(boxed(&rt, "notice").is_none(), "the sentence stands twice");
    damaged(&mut rt, false);
    until(&mut rt, |rt| !shows(rt, words));
    assert!(!shows(&rt, "Call the doctor"));
}

/// A new link to engram ends the pause.
#[test]
fn backup_a_refused_next_page_goes_at_once_over_a_new_link() {
    let engram = Engram::default();
    *engram.older.lock().unwrap() = Some(Some("store_error"));
    let mut rt = live(&engram);
    until(&mut rt, |_| next_pages(&engram) == 1);
    settle(&mut rt, 3);
    *engram.older.lock().unwrap() = Some(None);
    rt.update(|s, _| {
        let restored = subc_client_rs::ConnectionState::Restored { epoch: 2 };
        support::connection_changed(&mut s.data, restored);
    });
    settle(&mut rt, 3);
    assert_eq!(next_pages(&engram), 2);
}

/// An open restore point stands with its rows from the first frame of the
/// next visit on, while what it holds is read afresh.
#[test]
fn an_open_restore_point_stands_when_the_place_is_shown_again() {
    let engram = Engram::default();
    let mut rt = live(&engram);
    rt.update(|s, tx| {
        let window = tx.window_key();
        super::open_point(s, window, "00000000000000000000000000000001", 1);
    });
    until(&mut rt, |rt| shows(rt, "tree"));
    rt.update(|s, _| s.show_view_keyed("Flows"));
    settle(&mut rt, 3);
    assert!(!shows(&rt, "tree"));
    rt.update(|s, _| s.show_view_keyed(alfonso_core::panes::backup::TITLE));
    for frame in 0..4 {
        rt.frame(0.);
        assert!(shows(&rt, "tree"), "frame {frame}");
    }
    assert_eq!(engram.sent(Op::BackupBrowse).len(), 2, "read afresh, once");
}

/// The older restore point of the list's second page open, after a backup
/// had the list read again from its first page.
fn older_point_open_past_the_first_page(engram: &Engram) -> Runtime<App> {
    *engram.older.lock().unwrap() = Some(None);
    let mut rt = live(engram);
    until(&mut rt, |rt| {
        (rt.state.data.backup.points.as_ref()).is_some_and(|points| points.len() == 2)
    });
    rt.update(|s, tx| {
        let window = tx.window_key();
        super::open_point(s, window, "00000000000000000000000000000001", 7);
    });
    until(&mut rt, |rt| shows(rt, "tree"));
    rt.update(|s, _| {
        let mut overview = s.data.backup.overview.clone().unwrap();
        overview.used_bytes = Some(overview.used_bytes.unwrap_or_default() + 1);
        deliver_for_test(s, Event::Overview(overview));
    });
    until(&mut rt, |rt| {
        (rt.state.data.backup.points.as_ref()).is_some_and(|points| points.len() == 1)
    });
    settle(&mut rt, 3);
    rt
}

/// An older restore point left open keeps its name and what it offers while
/// a finished backup starts the list over.
#[test]
fn backup_an_open_older_point_stands_while_the_list_starts_over() {
    let engram = Engram::default();
    let mut rt = older_point_open_past_the_first_page(&engram);
    assert_shows(&rt, &["Yesterday 08:00", "tree"]);
    assert_boxes(&rt, &["button:export"]);
    let at = boxed(&rt, "button:restore:0").unwrap();
    click(&mut rt, at);
    until(&mut rt, |rt| boxed(rt, "button:restore").is_some());
    engram.answer(Ok(reply("restore-start")));
    for _ in 0..20 {
        rt.frame(1. / 30.);
    }
    let at = boxed(&rt, "button:restore").unwrap();
    click(&mut rt, at);
    until(&mut rt, |rt| boxed(rt, "job").is_some());
    assert_eq!(engram.sent(Op::BackupRestoreStart)[0]["generation"], 7);
}

/// The recorded restore point open at its top, in the place.
fn point_open(engram: &Engram) -> Runtime<App> {
    let mut rt = live(engram);
    rt.update(|s, tx| {
        let window = tx.window_key();
        super::open_point(s, window, "00000000000000000000000000000001", 1);
    });
    until(&mut rt, |rt| shows(rt, "tree"));
    rt
}

/// Opens the first folder in sight.
fn into_folder(rt: &mut Runtime<App>) {
    rt.update(|s, tx| super::open_row(s, tx.window_key(), 0));
    settle(rt, 3);
}

fn out_again(rt: &mut Runtime<App>) {
    rt.update(|s, tx| assert!(super::back(s, tx.window_key())));
    settle(rt, 3);
}

/// The folder's own reads, from its start and past its first page.
fn folder_reads(engram: &Engram) -> (usize, usize) {
    let mut sent = engram.sent(Op::BackupBrowse);
    sent.retain(|params| params.get("entry").is_some());
    let past = sent
        .iter()
        .filter(|params| params.get("cursor").is_some())
        .count();
    (sent.len() - past, past)
}

fn listing_again(rt: &Runtime<App>) -> Option<[f32; 4]> {
    rect_of(rt, &format!("backup-{}-listing-again", pane(rt)))
}

/// A folder that couldn't be read isn't asked for at every poll. It is when
/// the person opens it once more, or presses Try again beside the reason.
#[test]
fn a_folder_that_couldnt_be_read_is_read_when_it_opens_again_and_on_try_again() {
    let engram = Engram::default();
    let mut rt = point_open(&engram);
    engram.refuses.lock().unwrap().push(Op::BackupBrowse);
    into_folder(&mut rt);
    until(&mut rt, |rt| listing_again(rt).is_some());
    settle(&mut rt, 10);
    assert_eq!(folder_reads(&engram), (1, 0), "asked again by itself");
    out_again(&mut rt);
    into_folder(&mut rt);
    assert_eq!(folder_reads(&engram), (2, 0), "opening it read nothing");

    until(&mut rt, |rt| listing_again(rt).is_some());
    engram.refuses.lock().unwrap().clear();
    let at = listing_again(&rt).unwrap();
    click(&mut rt, at);
    until(&mut rt, |rt| shows(rt, "data.bin"));
    assert_eq!(folder_reads(&engram).0, 3);
    assert!(listing_again(&rt).is_none());
}

/// Where a later page fails, the files read before it stand and reading goes
/// on from there. A list that changed meanwhile is read from its start, as
/// its words say.
#[test]
fn a_folder_goes_on_after_a_page_that_couldnt_be_read() {
    let engram = Engram::default();
    let mut rt = point_open(&engram);
    *engram.more_files.lock().unwrap() = Some(Some("store_error"));
    into_folder(&mut rt);
    until(&mut rt, |rt| listing_again(rt).is_some());
    settle(&mut rt, 5);
    assert_eq!(folder_reads(&engram), (1, 1));
    assert!(shows(&rt, "data.bin"));
    *engram.more_files.lock().unwrap() = Some(None);
    let at = listing_again(&rt).unwrap();
    click(&mut rt, at);
    until(&mut rt, |rt| shows(rt, "one-more.bin"));
    assert!(shows(&rt, "data.bin"));
    assert_eq!(folder_reads(&engram), (1, 2));

    let engram = Engram::default();
    let mut rt = point_open(&engram);
    *engram.more_files.lock().unwrap() = Some(Some("invalid_cursor"));
    into_folder(&mut rt);
    let changed = "The list changed while it was being read. Open it again to read it afresh.";
    until(&mut rt, |rt| shows(rt, changed));
    *engram.more_files.lock().unwrap() = Some(None);
    out_again(&mut rt);
    into_folder(&mut rt);
    until(&mut rt, |rt| shows(rt, "one-more.bin"));
    assert_eq!(folder_reads(&engram), (2, 2), "it wasn't read afresh");
    assert!(!shows(&rt, changed));
}

#[test]
fn backup_keys_open_a_point_a_folder_and_go_back() {
    let engram = Engram::default();
    let mut rt = live(&engram);
    let pane = pane(&rt);
    let press = |rt: &mut Runtime<App>, key: Key| {
        rt.update(move |s, tx| {
            super::key(
                s,
                pane,
                &KeyEvent {
                    key,
                    mods: Mods::default(),
                },
                tx,
            );
        });
        settle(rt, 2);
    };
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    until(&mut rt, |rt| shows(rt, "tree"));
    assert_eq!(
        engram.sent(Op::BackupBrowse),
        [json!({"computer": "00000000000000000000000000000001", "generation": 1, "limit": 50})]
    );
    press(&mut rt, Key::Enter);
    until(&mut rt, |rt| shows(rt, "data.bin"));
    assert_eq!(
        engram.sent(Op::BackupBrowse)[1],
        json!({"computer": "00000000000000000000000000000001", "generation": 1,
               "entry": "repo/configs/tree", "limit": 50})
    );
    press(&mut rt, Key::Escape);
    until(&mut rt, |rt| shows(rt, "tree") && !shows(rt, "data.bin"));
    press(&mut rt, Key::Escape);
    until(&mut rt, |rt| boxed(rt, "points").is_some());
    // On the list, Esc is the window's: the pane doesn't take it.
    let took = std::rc::Rc::new(std::cell::Cell::new(true));
    let answer = took.clone();
    rt.update(move |s, tx| {
        answer.set(super::key(
            s,
            pane,
            &KeyEvent {
                key: Key::Escape,
                mods: Mods::default(),
            },
            tx,
        ));
    });
    assert!(!took.get());
}

#[test]
fn backup_pause_goes_out_once_through_the_gate_and_resume_follows_the_state() {
    let engram = Engram::default();
    let mut rt = live(&engram);
    // The watch's sample is paused: the head offers Resume.
    until(&mut rt, |rt| boxed(rt, "button:resume").is_some());
    engram.answer(Ok(reply("resume")));
    take_authorized();
    let at = boxed(&rt, "button:resume").unwrap();
    click(&mut rt, at);
    settle(&mut rt, 3);
    let sent = engram.sent(Op::BackupResume);
    assert_eq!(sent.len(), 1);
    assert!(!sent[0]["requestKey"].as_str().unwrap().is_empty());
    assert!(engram.sent(Op::BackupPause).is_empty());
    assert_eq!(
        take_authorized(),
        vec![alfonso_core::wire::backup::resume_operation()]
    );
}

/// Rune plays a key into a window with no screen without a physical code. Only a
/// window that a test's helper made takes such a key for the person's. One that
/// starts as the program's does refuses it, also in a build with the helpers.
#[test]
fn backup_a_key_without_a_code_writes_only_in_a_tests_own_window() {
    area::set_for_tests(&AREAS);
    let started = support::window_as_started((1400., 900.));
    let own = window_of((1400., 900.));
    for (mut rt, sends) in [(started, 0), (own, 1)] {
        let engram = Engram::default();
        show(&mut rt, &engram);
        until(&mut rt, |rt| boxed(rt, "button:resume").is_some());
        engram.answer(Ok(reply("resume")));
        let mut drawn = rt.elements().into_iter();
        let resume = drawn.find(|e| e.test_id.as_deref() == Some("button:resume"));
        let resume = resume.and_then(|e| e.key).expect("Resume has a key");
        let at = resume.clone();
        rt.update(|_, tx| tx.focus(at, true));
        settle(&mut rt, 2);
        assert_eq!(keyboard_at(&rt), Some(resume));
        take_authorized();
        rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        });
        settle(&mut rt, 3);
        assert_eq!(take_authorized().len(), sends);
        assert_eq!(engram.sent(Op::BackupResume).len(), sends);
    }
}

#[test]
fn backup_a_look_only_window_pauses_nothing() {
    let engram = Engram::default();
    engram.answer(Ok(reply("resume")));
    let mut rt = live(&engram);
    rt.update(|s, _| gate_of(s, FIRST).look_only());
    until(&mut rt, |rt| boxed(rt, "button:resume").is_some());
    let at = boxed(&rt, "button:resume").unwrap();
    click(&mut rt, at);
    settle(&mut rt, 3);
    assert!(engram.sent(Op::BackupResume).is_empty());
}

#[test]
fn backup_a_refused_pause_says_why_and_a_new_press_gets_a_new_key() {
    let engram = Engram::default();
    let mut rt = live(&engram);
    until(&mut rt, |rt| boxed(rt, "button:resume").is_some());
    engram.answer(Err(refusal("pause-key-reused")));
    rt.update(|s, _| alfonso_desktop::source::backup::toggle(s, Action::Resume));
    let words = "Backup and Restore took this for an earlier request with other details, so backups weren\u{2019}t resumed. Press again to send it anew.";
    until(&mut rt, |rt| shows(rt, words));
    engram.answer(Ok(reply("resume")));
    rt.update(|s, _| alfonso_desktop::source::backup::toggle(s, Action::Resume));
    settle(&mut rt, 2);
    let sent = engram.sent(Op::BackupResume);
    assert_eq!(sent.len(), 2);
    assert_ne!(sent[0]["requestKey"], sent[1]["requestKey"]);
}

/// Opens the sample's restore point and its one part's dialog with r.
fn dialog_open(engram: &Engram) -> Runtime<App> {
    let mut rt = live(engram);
    let pane = pane(&rt);
    rt.update(|s, tx| {
        let window = tx.window_key();
        super::open_point(s, window, "00000000000000000000000000000001", 1);
    });
    until(&mut rt, |rt| shows(rt, "tree"));
    rt.update(move |s, tx| {
        super::key(
            s,
            pane,
            &KeyEvent {
                key: Key::Text("r".into()),
                mods: Mods::default(),
            },
            tx,
        );
    });
    until(&mut rt, |rt| boxed(rt, "button:restore").is_some());
    rt
}

#[test]
fn backup_restore_starts_once_and_the_job_line_follows_it_to_its_end() {
    use alfonso_desktop::source::backup::{hold_test_reply, release_test_reply};
    use alfonso_desktop::test_support::waiting;

    let engram = Engram::default();
    let mut rt = dialog_open(&engram);
    engram.answer(Ok(reply("restore-start")));
    take_authorized();
    rt.update(|s, _| hold_test_reply(s, Op::BackupRestoreStart));
    let seen = waiting::observe(
        &mut rt,
        super::dialog::RESTORE,
        |_| engram.sent(Op::BackupRestoreStart).len() == 1,
        |rt| rt.update(|s, _| release_test_reply(s)),
        |rt| shows(rt, "Restore cancelled"),
    );
    assert!(
        seen.while_waiting().is_empty(),
        "{:?}",
        seen.while_waiting()
    );
    assert_eq!(seen.focus_problem(), None);
    // The dialog closes once the restore has started, and the job line
    // follows the job's watch: the sample's watch ends it cancelled.
    until(&mut rt, |rt| shows(rt, "Restore cancelled"));
    assert_eq!(boxed(&rt, "button:restore"), None);
    let sent = engram.sent(Op::BackupRestoreStart);
    assert_eq!(sent.len(), 1);
    let target = sent[0]["targetRoot"].as_str().unwrap().to_owned();
    assert!(
        std::path::Path::new(&target)
            .ends_with(std::path::Path::new("Restored").join("tree 2027-01-15")),
        "{target}"
    );
    assert_eq!(sent[0]["paths"], json!(["repo/configs/tree"]));
    assert_eq!(sent[0]["device"], "00000000000000000000000000000001");
    assert_eq!(sent[0]["generation"], 1);
    assert_eq!(
        engram.sent(Op::BackupJobWatch),
        [json!({"jobId": "00000000000000000000000000000002"})]
    );
    let authorized = take_authorized();
    assert_eq!(authorized.len(), 1);
    assert_eq!(authorized[0].kind, "restore.start");
    assert_eq!(authorized[0].choice, target);
    // Close puts the ended line away.
    let close = boxed(&rt, "button:dismiss").unwrap();
    click(&mut rt, close);
    until(&mut rt, |rt| boxed(rt, "job").is_none());
}

/// An ended restore keeps its line and its folder on the page until it is put
/// away. The same part's folder is offered again, and another part can go into
/// the same folder: that dialog stays, and its own press starts its restore.
#[test]
fn backup_a_second_restore_into_the_ended_ones_folder_is_sent_too() {
    let engram = Engram::default();
    let mut rt = dialog_open(&engram);
    engram.answer(Ok(reply("restore-start")));
    let at = boxed(&rt, "button:restore").unwrap();
    click(&mut rt, at);
    until(&mut rt, |rt| shows(rt, "Restore cancelled"));
    let ended = rt.state.data.backup.job.as_ref().unwrap().folder.clone();

    let pane = pane(&rt);
    rt.update(move |s, tx| super::dialog::open(s, pane, 0, tx));
    // Far enough apart that the second press is no double click.
    for _ in 0..20 {
        rt.frame(1. / 30.);
    }
    let at = boxed(&rt, "button:restore").expect("the dialog stays open");
    assert_eq!(engram.sent(Op::BackupRestoreStart).len(), 1);
    engram.answer(Ok(reply("restore-start")));
    click(&mut rt, at);
    until(&mut rt, |rt| boxed(rt, "button:restore").is_none());
    let sent = engram.sent(Op::BackupRestoreStart);
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1]["targetRoot"].as_str(), ended.as_deref());
    assert_ne!(sent[0]["requestKey"], sent[1]["requestKey"]);
}

#[test]
fn backup_a_declined_check_says_so_in_the_dialog_and_sends_nothing_more() {
    let engram = Engram::default();
    let mut rt = dialog_open(&engram);
    engram.answer(Err(CallError::Module(subc_protocol::ErrorBody {
        code: "operator_declined".into(),
        message: "The operator declined.".into(),
        detail: Some(json!({})),
    })));
    let at = boxed(&rt, "button:restore").unwrap();
    click(&mut rt, at);
    until(&mut rt, |rt| {
        shows(rt, &format!("{DID_NOT_COMPLETE}, so nothing was restored."))
    });
    settle(&mut rt, 3);
    assert_eq!(engram.sent(Op::BackupRestoreStart).len(), 1);
    assert!(
        boxed(&rt, "button:restore").is_some(),
        "the dialog stays open"
    );
    assert!(engram.sent(Op::BackupJobWatch).is_empty());
}

#[test]
fn backup_busy_names_the_running_job_and_the_line_follows_it() {
    let engram = Engram::default();
    let mut rt = dialog_open(&engram);
    engram.answer(Err(refusal("restore-busy")));
    let at = boxed(&rt, "button:restore").unwrap();
    click(&mut rt, at);
    until(&mut rt, |rt| {
        shows(
            rt,
            "Another restore or export is running. It shows above; try again when it ends.",
        )
    });
    until(&mut rt, |rt| boxed(rt, "job").is_some());
    assert_eq!(
        engram.sent(Op::BackupJobWatch),
        [json!({"jobId": "00000000000000000000000000000005"})]
    );
}
