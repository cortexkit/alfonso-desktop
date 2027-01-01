//! Disconnected pictures of the Backup & Restore place, one for each state of
//! the page, drawn from Backup and Restore's (engram's) pinned samples through
//! the live decoders. The pinned `engram-backup-app-v5` set gives how backups
//! stand (with what seals the recovery copy, the move to the vault's recovery
//! key, and an account out of credit), the computers (it names each one), the
//! restore points (each says whether it can be deleted), the files inside a
//! part (each with the recipe that restores it alone), and the deletions'
//! previews; the rest stay on `engram-backup-app-v1`, whose jobs and runs the
//! scenes draw from. A window never substitutes these for a real read.

use alfonso_core::panes::backup::delete::{self as deleting, Span};
use alfonso_core::panes::backup::jobs::{self, Action, Job};
use alfonso_core::panes::backup::recovery as recovering;
use alfonso_core::panes::backup::{self as rules, limit as limits};
use alfonso_core::wire::backup::{
    self, Child, Deletion, Doomed, Entry, Failure, JobKind, MoveState, Overview, Page, Phase,
    Place, Plan, RecoveryMove, Refusal, Restore, RestorePoint, Run, Selector, Status, Usage,
};
use rune::TextEdit;
use serde_json::Value;

use super::State;
use super::boxes::{self, Boxed};
use super::dialog::{self, Opened};
use alfonso_desktop::dialog::Dialog;
use alfonso_desktop::source::backup::{
    Deleting, Finishing, Held, Listing, Moving, Writing, export_about,
};
use alfonso_desktop::state::App;
use alfonso_desktop::ui::setup_offer;

pub(super) mod calmer;
pub(super) mod recovery_lock;
pub(super) mod setup;

/// The samples' own instant, Fri 15 Jan 2027 08:00 UTC, and the scenes'
/// clock an hour later, so the last backup reads as today's.
pub(crate) const SAMPLED: i64 = 1_800_000_000_000;
pub(crate) const NOW: i64 = SAMPLED + 3_600_000;

fn restoring(s: &mut App, bytes: &[u8]) {
    let snapshot = alfonso_core::wire::restore_run::status(bytes).expect("recorded restore status");
    let report = rules::replacement::Report::from_snapshot(&snapshot).expect("recorded restore");
    super::replacement::Page::Status(report).show(s);
}

pub(crate) const SCENES: &[alfonso_desktop::Scene] = &[
    ("replacement-review", |s| {
        super::replacement::Page::Review {
            review: rules::replacement::Review::new(&"a".repeat(64), "Studio", 1, vec!["Juniper".into()]).unwrap(),
            settings: Some("The backup’s settings will replace yours. Claude and Codex will use saved resets automatically.".into()),
        }.show(s)
    }),
    ("replacement-progress", |s| {
        restoring(
            s,
            include_bytes!("../../../fixtures/restore-run-v1-preview/status-running.json"),
        )
    }),
    ("replacement-spending", |s| {
        restoring(
            s,
            include_bytes!("../../../fixtures/restore-run-v1-preview/status-refused.json"),
        )
    }),
    ("replacement-finish", |s| {
        super::replacement::Page::Finish.show(s)
    }),
    ("replacement-interrupted", |s| {
        restoring(
            s,
            include_bytes!("../../../fixtures/restore-run-v1-preview/status-stopped.json"),
        )
    }),
    ("backup-rest", |s| story(s, "rest")),
    ("backup-calm-point", |s| calmer::point(s, false)),
    ("backup-calm-parts", |s| calmer::point(s, true)),
    ("backup-calm-invite", |s| calmer::enrollment(s, false)),
    ("backup-calm-invited", |s| setup::show(s, "off")),
    ("backup-calm-invited-more-info", |s| {
        setup::show(s, "off");
        alfonso_desktop::ui::more_info::picture(
            s,
            alfonso_desktop::ui::more_info::Info {
                id: "backup-setup-here-about".into(),
                label: "About Backup & Restore",
                paragraphs: alfonso_core::panes::backup::setup::INTRO_DETAILS
                    .iter()
                    .map(|words| (*words).to_owned())
                    .collect(),
            },
        );
    }),
    ("backup-calm-account", |s| calmer::enrollment(s, true)),
    ("backup-calm-folder-not-saved", calmer::folder_not_saved),
    ("backup-calm-long", calmer::long),
    ("backup-opened", |s| story(s, "opened")),
    ("backup-folder", |s| story(s, "folder")),
    ("backup-restore", |s| story(s, "restore")),
    ("backup-running", |s| story(s, "running")),
    ("backup-done", |s| story(s, "done")),
    ("backup-export-failed", |s| story(s, "export-failed")),
    ("backup-paused", |s| story(s, "paused")),
    ("backup-paused-ending", |s| story(s, "paused-ending")),
    ("backup-paused-waits", |s| story(s, "paused-waits")),
    ("backup-done-damaged", |s| story(s, "done-damaged")),
    ("backup-damaged-long", damaged_long),
    ("backup-long", long),
    ("backup-delete", |s| more(s, "delete")),
    ("backup-delete-confirm", |s| more(s, "delete-confirm")),
    ("backup-delete-last", delete_last),
    ("backup-delete-declined", |s| more(s, "delete-declined")),
    ("backup-export", |s| more(s, "export")),
    ("backup-limit", |s| more(s, "limit")),
    ("backup-limit-refused", |s| more(s, "limit-refused")),
    ("backup-older", |s| more(s, "older")),
    ("backup-older-preview", |s| more(s, "older-preview")),
    ("backup-older-nothing", |s| more(s, "older-nothing")),
    ("backup-older-sending", |s| more(s, "older-sending")),
    ("backup-older-unread", |s| more(s, "older-unread")),
    ("backup-long-export", long_export),
    ("backup-long-older", long_older),
    ("backup-recovery-ready", |s| recovery(s, "ready")),
    ("backup-recovery-moving", |s| recovery(s, "moving")),
    ("backup-recovery-waiting", |s| recovery(s, "waiting")),
    ("backup-recovery-waiting-long", |s| {
        recovery(s, "waiting-long")
    }),
    ("backup-recovery-declined", |s| recovery(s, "declined")),
    ("backup-recovery-refused", |s| recovery(s, "refused")),
    ("backup-recovery-none", |s| recovery(s, "none")),
    ("backup-recovery-none-local", |s| recovery(s, "none-local")),
    ("backup-recovery-lock-question", |s| {
        recovery_lock::show(s, "question")
    }),
    ("backup-recovery-lock-not-me", |s| {
        recovery_lock::show(s, "not-me")
    }),
    ("backup-recovery-lock-wrong-entry", |s| {
        recovery_lock::show(s, "wrong-entry")
    }),
    ("backup-recovery-lock-after-yes", |s| {
        recovery_lock::show(s, "after-yes")
    }),
    ("backup-recovery-lock-ends-key", |s| {
        recovery_lock::show(s, "ends-key")
    }),
    ("backup-recovery-lock-setup", recovery_lock::setup_refused),
    ("backup-vault-key-missing", |s| {
        recovery(s, "vault-key-missing")
    }),
    ("backup-vault-key-unchecked", |s| {
        recovery(s, "vault-key-unchecked")
    }),
    ("backup-out-of-credit", |s| recovery(s, "out-of-credit")),
    ("backup-removal-owed", |s| removal(s, "itself")),
    ("backup-removal-unfinished", |s| removal(s, "rest")),
    ("backup-removal-checking", |s| removal(s, "checking")),
    ("backup-removal-refused", |s| removal(s, "refused")),
    ("backup-restore-cannot-ask", |s| cannot_ask(s, "restore")),
    ("backup-delete-cannot-ask", |s| cannot_ask(s, "delete")),
    ("backup-limit-cannot-ask", |s| cannot_ask(s, "limit")),
    ("backup-removed", |s| removed(s, false)),
    ("backup-removed-opened", |s| removed(s, true)),
    ("backup-removed-held", removed_held),
    ("backup-removed-all", removed_all),
    ("backup-removed-long", |s| {
        removed_all(s);
        long_named(s);
    }),
    ("backup-old-entry", old_entry),
    ("backup-off", |s| setup::show(s, "off")),
    ("backup-off-declined", |s| setup::show(s, "off-declined")),
    ("backup-off-cannot-ask", |s| {
        setup::show(s, "off-cannot-ask")
    }),
    ("backup-needs-key", |s| setup::show(s, "needs-key")),
    ("backup-waiting", |s| setup::show(s, "waiting")),
    ("backup-setting-up", |s| setup::show(s, "setting-up")),
    ("backup-needs-approval", |s| {
        setup::show(s, "needs-approval")
    }),
    ("backup-unknown-computer", |s| {
        setup::show(s, "unknown-computer")
    }),
    ("backup-failed", |s| setup::show(s, "failed")),
    ("backup-other-off", |s| setup::show(s, "other-off")),
    ("backup-other-dialog", |s| setup::show(s, "other-dialog")),
    ("backup-same-name", setup::same_name),
    ("backup-unpaired-app", |s| {
        story(s, "rest");
        alfonso_desktop::area::sample_app_pairing_missing(s);
    }),
    ("backup-first-run", |s| setup::show(s, "first-run")),
    ("backup-setup-long", |s| setup::show(s, "long")),
    ("backup-join-ready", |s| setup::show(s, "join-ready")),
    ("backup-join-declined", |s| setup::show(s, "join-declined")),
    ("backup-join-away", |s| setup::show(s, "join-away")),
    ("backup-join-away-two", |s| setup::show(s, "join-away-two")),
    ("backup-join-away-three", |s| {
        setup::show(s, "join-away-three")
    }),
    ("backup-join-unavailable", |s| {
        setup::show(s, "join-unavailable")
    }),
    ("backup-join-unavailable-and-away", |s| {
        setup::show(s, "join-unavailable-and-away")
    }),
    ("backup-join-looking", |s| setup::show(s, "join-looking")),
    ("backup-join-pair", |s| setup::show(s, "join-pair")),
    ("backup-join-pair-unnamed", |s| {
        setup::show(s, "join-pair-unnamed")
    }),
    ("backup-join-waiting", |s| setup::show(s, "join-waiting")),
    ("backup-join-interrupted", |s| {
        setup::show(s, "join-interrupted")
    }),
    ("backup-back-removed", |s| setup::show(s, "back-removed")),
    ("backup-back-removed-away", |s| {
        setup::show(s, "back-removed-away")
    }),
    ("backup-back-keys", |s| setup::show(s, "back-keys")),
    ("backup-back-waiting", |s| setup::show(s, "back-waiting")),
    ("backup-back-alone", |s| setup::show(s, "back-alone")),
    ("backup-back-disagree", |s| setup::show(s, "back-disagree")),
    ("backup-back-disagree-old", |s| {
        setup::show(s, "back-disagree-old")
    }),
    ("backup-back-disagree-only", |s| {
        setup::show(s, "back-disagree-only")
    }),
    ("backup-back-replacing", |s| {
        setup::show(s, "back-replacing")
    }),
    ("backup-back-too-often", |s| {
        setup::show(s, "back-too-often")
    }),
    ("backup-back-dialog", |s| setup::show(s, "back-dialog")),
    ("backup-join-ready-dialog", |s| {
        setup::show(s, "join-ready-dialog")
    }),
    ("backup-account-gone", |s| setup::show(s, "account-gone")),
    ("backup-copied", |s| setup::show(s, "copied")),
    ("backup-copied-waiting", |s| {
        setup::show(s, "copied-waiting")
    }),
    ("backup-copied-declined", |s| {
        setup::show(s, "copied-declined")
    }),
    ("backup-copied-nobody-can-confirm", |s| {
        setup::show(s, "copied-nobody-can-confirm")
    }),
    ("backup-copied-dialog", |s| setup::show(s, "copied-dialog")),
    ("backup-copied-long-dialog", |s| {
        setup::show(s, "copied-long-dialog")
    }),
];

/// The pinned sample set.
fn samples() -> Value {
    serde_json::from_slice(include_bytes!(
        "../../../fixtures/engram-backup-app-v1/replies.json"
    ))
    .expect("the pinned backup samples are JSON")
}

/// The newer set's reply `name`, as engram sends it.
pub(crate) fn v5_reply(name: &str) -> Vec<u8> {
    let all: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/engram-backup-app-v5/replies.json"
    ))
    .expect("the pinned v5 samples are JSON");
    let reply = &all["samples"][name]["reply"];
    assert!(!reply.is_null(), "no v5 backup sample {name}");
    serde_json::to_vec(&reply).unwrap()
}

fn v5_page<T: serde::de::DeserializeOwned>(name: &str) -> Page<T> {
    backup::page(Ok(v5_reply(name)), name).expect("a pinned sample decodes")
}

fn v5_decoded<T: serde::de::DeserializeOwned>(name: &str) -> T {
    backup::body(&v5_reply(name), name).expect("a pinned sample decodes")
}

/// The recorded reply `name`, as engram sends it.
pub(crate) fn reply(name: &str) -> Vec<u8> {
    let all = samples();
    let reply = &all["samples"][name]["reply"];
    assert!(!reply.is_null(), "no backup sample {name}");
    serde_json::to_vec(reply).unwrap()
}

fn decoded<T: serde::de::DeserializeOwned>(name: &str) -> T {
    backup::body(&reply(name), name).expect("a pinned sample decodes")
}

fn page<T: serde::de::DeserializeOwned>(name: &str) -> Page<T> {
    backup::page(Ok(reply(name)), name).expect("a pinned sample decodes")
}

/// The sample's one restore point, the newest of its computer, which can't
/// be deleted.
fn point() -> RestorePoint {
    v5_page::<RestorePoint>("restore-points").items.remove(0)
}

fn top(point: &RestorePoint) -> Place {
    Place::of(point)
}

/// Fills the place as engram's samples answer it, at the scenes' clock: how
/// backups stand from the v5 sample `overview`, and the computers from the
/// v5 sample `computers`, except in the one scene that shows the account's
/// named computers side by side.
fn fill(s: &mut App, overview: &str, computers: &str) {
    s.pin_sample_time(NOW);
    s.show_view_keyed(rules::TITLE);
    let overview: Overview = v5_decoded(overview);
    let usage: Usage = decoded("usage");
    let computers = v5_page(computers).items;
    let history = page::<Run>("history").items;
    let points = v5_page::<RestorePoint>("restore-points").items;
    s.data
        .backup
        .seed(overview, usage, computers, history, points);
    alfonso_desktop::area::sample_vault_recovery(s, MATCHING_VAULT_KEY);
}

fn listing_of_entries() -> Listing {
    let mut entries = backup::page::<Entry>(
        Ok(project_listing(reply("browse-entries"))),
        "project entries",
    )
    .unwrap()
    .items;
    entries[0].kind = backup::EntryKind::Repo;
    Listing {
        entries,
        read: true,
        ..Listing::default()
    }
}

fn listing_of_children() -> Listing {
    let first = backup::page::<Child>(
        Ok(project_listing(v5_reply("browse-children"))),
        "project children",
    )
    .unwrap();
    Listing {
        children: first.items,
        read: true,
        next: first.next,
        ..Listing::default()
    }
}

/// A project folder with the same files as the sample module's folder.
pub(crate) fn project_listing(recorded: Vec<u8>) -> Vec<u8> {
    String::from_utf8(recorded)
        .unwrap()
        .replace("configs/tree", "repo/configs/tree")
        .into_bytes()
}

/// The restore of the sample's one part into its default folder.
fn restore_of(point: &RestorePoint, entry: &Entry) -> (Restore, String) {
    let (name, _) = rules::entry_name(entry, |_| None);
    let folder = rules::default_folder(&name, point.captured_at, alfonso_core::clock::Zone::Utc);
    let target = dirs::home_dir()
        .map_or_else(|| folder.clone(), |home| home.join(&folder))
        .to_string_lossy()
        .into_owned();
    (
        entry.to_folder(&top(point)).unwrap().into_restore(target),
        name,
    )
}

/// A restore of the sample's part partway: engram's finished status with
/// its totals, as it stood while downloading. The samples record only a
/// job's start and its ending.
fn partway() -> Status {
    let mut status: Status = decoded("restore-status");
    status.phase = Phase::Downloading;
    status.bytes_done = status.bytes_total.map(|total| total * 41 / 100);
    status.objects_done = Some(1);
    status.result = None;
    status
}

/// The restore points of a computer that isn't in a backup yet: engram
/// refuses the list instead of answering an empty one.
pub(super) fn outside_a_backup(held: &mut Held) {
    held.points = None;
    held.points_failure = Some("Backups aren’t set up for this account yet.".into());
    held.not_in_backup = true;
}

pub(crate) fn story(s: &mut App, state: &str) {
    fill(
        s,
        match state {
            "paused" => "overview-watch",
            "paused-ending" => "overview-paused-upload-ending",
            "paused-waits" => "overview-paused-upload-waits",
            _ => "overview",
        },
        // The rest scene shows this computer beside its named peer.
        if state == "rest" {
            "computers-with-names"
        } else {
            "computers"
        },
    );
    let point = point();
    let entries = listing_of_entries();
    let entry = entries.entries[0].clone();
    let own = &mut s.windows.scene_mut().of_mut::<State>().view;
    own.pick = Some((point.computer.clone(), point.generation));
    match state {
        "opened" | "restore" => {
            own.open = Some(top(&point));
            s.data.backup.seed_listing(top(&point), entries);
        }
        "folder" => {
            own.open = Some(top(&point).down(&entry.entry));
            s.data.backup.seed_listing(top(&point), entries);
            s.data
                .backup
                .seed_listing(top(&point).down(&entry.entry), listing_of_children());
        }
        _ => {}
    }
    let (restore, name) = restore_of(&point, &entry);
    let started: backup::Started = decoded("restore-start");
    match state {
        "restore" => {
            let (now, zone) = (s.shown_now(), s.zone());
            let computer = rules::name_of(
                &point.computer,
                point.this_computer,
                super::computers(s).as_deref(),
                now,
                zone,
            );
            *s.windows.scene_mut().dialog = Some(Dialog::Of(Box::new(Opened {
                sub: rules::dialog_sub(&point, &computer, entry.size, now, zone),
                began: restore.target.clone(),
                restore,
                selection: (top(&point), 0),
                module_parts: false,
                name,
                return_focus: dialog::row_button(0, 0),
                picker_problem: None,
                sent: None,
            })));
        }
        "paused-waits" => {
            let stopped = v5_page::<Run>("history-upload-paused").items;
            s.data
                .backup
                .history
                .get_or_insert_default()
                .splice(0..0, stopped);
        }
        "running" | "done" | "done-damaged" => {
            let mut job = Job::new(
                started.job_id,
                JobKind::Restore,
                Some(name),
                Some(restore.target),
            );
            job.apply(match state {
                "running" => partway(),
                "done-damaged" => v5_decoded("restore-status-damaged-database"),
                _ => decoded("restore-status"),
            });
            s.data.backup.job = Some(job);
        }
        "export-failed" => {
            let started: backup::Started = decoded("export-start-with-missing-copy");
            let mut job = Job::new(started.job_id, JobKind::Export, None, None);
            job.apply(decoded("export-status-failed"));
            s.data.backup.job = Some(job);
        }
        _ => {}
    }
}

/// Three damaged files with long words in every place, and what their checks
/// found shown.
fn damaged_long(s: &mut App) {
    story(s, "done-damaged");
    let job = s.data.backup.job.as_mut().unwrap();
    let id = job.id.clone();
    let mut status = job.status.take().unwrap();
    let mut file = status.damaged.remove(0);
    file.path = Some(
        "a folder whose name runs on/and another one inside it/a database whose name runs on well past the edge of the card it stands in, and then a little further so that it has to be cut.db"
            .into(),
    );
    file.sentence = file
        .sentence
        .map(|sentence| format!("{sentence} {sentence}"));
    file.detail = Some(
        "*** in database main *** Tree 12 page 340: btreeInitPage() returns error code 11, and row 1 is missing from index by_a_column_with_a_long_name_that_has_no_place_to_break_a_line_before_the_card_ends"
            .into(),
    );
    status.damaged = vec![file; 3];
    job.apply(status);
    s.windows.scene_mut().of_mut::<State>().view.job_details = Some(id);
}

/// A computer that was removed from the account still has one restore point:
/// the box that deletes it.
fn delete_last(s: &mut App) {
    fill(s, "overview", "computers-with-names");
    let point = v5_page::<RestorePoint>("restore-points-removed-computer")
        .items
        .remove(0);
    if let Some(points) = s.data.backup.points.as_mut() {
        points.push(point.clone());
    }
    s.data
        .backup
        .seed_listing(top(&point), listing_of_entries());
    s.data.backup.delete = Some(Deleting::seeded(
        Deletion {
            computer: point.computer.clone(),
            selector: Selector::Generations(vec![point.generation]),
        },
        Some(v5_decoded("delete-preview-removed-computer")),
        None,
    ));
    let own = &mut s.windows.scene_mut().of_mut::<State>().view;
    own.pick = Some((point.computer.clone(), point.generation));
    own.open = Some(top(&point));
    own.boxed = Some(Boxed::Delete);
}

/// Long words in every place a name or a title goes: the computer, the
/// part, a run's reason, engram's sentence and a job's title.
fn long(s: &mut App) {
    story(s, "opened");
    let long_name = "A computer whose name runs on well past the edge of every row it stands in";
    let long_path = "~/Work/Projects/a-repository-with-a-name-long-enough-to-run-out-of-room";
    let held = &mut *s.data.backup;
    for computer in held.computers.iter_mut().flatten() {
        computer.name = Some(long_name.into());
    }
    for listing in held.listings.values_mut() {
        for entry in &mut listing.entries {
            entry.entry = long_path.into();
            for recipe in &mut entry.restore_options {
                if let Some(params) = &mut recipe.params {
                    params["paths"] = serde_json::json!([long_path]);
                }
            }
        }
    }
    if let Some(run) = held.history.as_mut().and_then(|runs| runs.first_mut()) {
        run.outcome = backup::Outcome::Failed;
        run.reason = Some(
            "The computer was asleep when the backup was due, and it ran again once the computer woke up later that morning."
                .into(),
        );
    }
    if let Some(overview) = held.overview.as_mut() {
        overview.state = backup::State::Failing;
        overview.sentence = Some(
            "Backups can’t reach the cloud: the address in Backup and Restore’s settings doesn’t answer, so nothing has been uploaded since this morning."
                .into(),
        );
    }
    let started: backup::Started = decoded("restore-start");
    let mut job = Job::new(
        started.job_id,
        JobKind::Restore,
        Some(format!("{long_path}-{long_name}")),
        Some(format!("/home/ada/Restored/{long_name}")),
    );
    job.apply(decoded("restore-status"));
    held.job = Some(job);
}

/// The additions to the place, drawn from the v5 samples: a restore point
/// that can be deleted, opened with its Export… and Delete…, the delete box
/// before the computer's check and after it was cancelled, the export box,
/// the storage limit's field and its refusal, and the box that deletes a
/// computer's older restore points while its preview reads, once it has
/// answered with points kept and more remaining, and with nothing to delete,
/// and the list whose next page couldn't be read.
pub(crate) fn more(s: &mut App, state: &str) {
    fill(s, "overview", "computers");
    // The first can be deleted; the second, its computer's newest, can't.
    let points = v5_page::<RestorePoint>("restore-points-with-deletion-status").items;
    let point = points[0].clone();
    s.data.backup.points = Some(points);
    let (used, limit) = {
        let usage = s.data.backup.usage.as_ref();
        (
            usage.and_then(|usage| usage.used_bytes),
            usage.and_then(|usage| usage.limit_bytes),
        )
    };
    let dir = boxes::export_dir(s, &point);
    let own = &mut s.windows.scene_mut().of_mut::<State>().view;
    own.pick = Some((point.computer.clone(), point.generation));
    if state.starts_with("delete") || state == "export" {
        own.open = Some(top(&point));
        s.data
            .backup
            .seed_listing(top(&point), listing_of_entries());
    }
    let one = Deletion {
        computer: point.computer.clone(),
        selector: Selector::Generations(vec![point.generation]),
    };
    let older = Deletion {
        computer: point.computer.clone(),
        selector: Selector::OlderThan(Span::FIRST.before(NOW)),
    };
    let own = &mut s.windows.scene_mut().of_mut::<State>().view;
    match state {
        "delete-confirm" | "delete-declined" => {
            own.boxed = Some(Boxed::Delete);
            let refused = (state == "delete-declined").then(|| deleting::DECLINED.to_owned());
            s.data.backup.delete = Some(Deleting::seeded(
                one,
                Some(v5_decoded("delete-preview")),
                refused,
            ));
        }
        "export" => {
            own.boxed = Some(Boxed::Export {
                dir,
                picker_problem: None,
            })
        }
        "limit" => own.limit = Some(TextEdit::new("5")),
        "older-unread" => s.data.backup.seed_older_unread(),
        "limit-refused" => {
            own.limit = Some(TextEdit::new("0"));
            // The place's own rule refuses it before anything is sent.
            let limits::Typed::Refused(words) = limits::typed("0", limit, used, None) else {
                panic!("a zero limit is below what the samples store");
            };
            s.data.backup.limit = Some(Writing {
                action: Action::Limit,
                key: String::new(),
                about: "0".into(),
                out: false,
                failure: Some(words),
                cannot_ask: false,
            });
        }
        "older" | "older-preview" | "older-nothing" | "older-sending" => {
            own.boxed = Some(Boxed::Older {
                computer: point.computer.clone(),
                span: Some(Span::FIRST),
                before: Span::FIRST.before(NOW),
            });
            let plan = match state {
                "older-preview" => {
                    // The sample keeps the newest point; three more older
                    // points than one deletion takes are added, as a long
                    // history would have.
                    let mut plan: Plan = v5_decoded("delete-preview");
                    plan.remaining = Some(3);
                    Some(plan)
                }
                "older-nothing" => Some(v5_decoded("delete-no-matches")),
                "older-sending" => Some(v5_decoded("delete-preview")),
                _ => None,
            };
            let mut held = Deleting::seeded(older, plan, None);
            // Sent, while the computer asks the person to confirm.
            held.write = (state == "older-sending").then(|| Writing {
                action: Action::Delete,
                key: String::new(),
                about: String::new(),
                out: true,
                failure: None,
                cannot_ask: false,
            });
            s.data.backup.delete = Some(held);
        }
        _ => {}
    }
}

/// The export box under a long computer name: the folder it offers runs
/// out of room.
fn long_export(s: &mut App) {
    more(s, "export");
    long_named(s);
    let point = s.data.backup.points.as_ref().unwrap()[0].clone();
    let dir = boxes::export_dir(s, &point);
    s.windows.scene_mut().of_mut::<State>().view.boxed = Some(Boxed::Export {
        dir,
        picker_problem: None,
    });
}

/// The older-than box under a long computer name's heading.
fn long_older(s: &mut App) {
    more(s, "older-preview");
    long_named(s);
}

/// Gives every computer a name too long for any row it stands in.
fn long_named(s: &mut App) {
    for computer in s.data.backup.computers.iter_mut().flatten() {
        computer.name = Some(
            "A computer whose name runs on well past the edge of every row it stands in".into(),
        );
    }
}

/// A computer was removed and the backup keys haven't changed since, from the
/// v5 samples: engram finishes it by itself, or a person has to, with the
/// press on its row under way or refused.
pub(crate) fn removal(s: &mut App, state: &str) {
    if state == "itself" {
        return fill(s, "overview-key-change-owed", "computers-with-names");
    }
    fill(
        s,
        "overview-key-change-needs-person",
        "computers-key-change-needs-person",
    );
    let refused = Failure::Refused(Refusal {
        code: "recovery_key_outdated".into(),
        message: String::new(),
        detail: None,
    });
    let pressed = |out, said| Some(Finishing::seeded(REMOVED_COMPUTER, out, said));
    s.data.backup.removal = match state {
        "checking" => pressed(true, None),
        "refused" => pressed(false, Some(rules::removal::after(&refused))),
        _ => None,
    };
}

/// How many restore points the computer that was removed has left in
/// [`removed`]. The samples record one.
const LEFT: u64 = 6;

/// A computer that was removed from the backup: its row in the Computers card
/// and its restore points under its heading, or one of these `opened`.
pub(crate) fn removed(s: &mut App, opened: bool) {
    fill(s, "overview", "computers-removed-computer");
    let listed = s.data.backup.computers.iter_mut().flatten();
    let computer = listed.last().expect("the sample lists it last");
    computer.restore_points = Some(LEFT);
    let recorded = v5_page::<RestorePoint>("restore-points-removed-computer").items;
    let points: Vec<_> = (1..=LEFT)
        .map(|generation| RestorePoint {
            computer: computer.computer.clone(),
            generation,
            captured_at: SAMPLED - (LEFT - generation) as i64 * 86_400_000,
            ..recorded[0].clone()
        })
        .collect();
    let newest = points.last().unwrap().clone();
    s.data.backup.points.get_or_insert_default().extend(points);
    if opened {
        let mut listing = listing_of_entries();
        for option in &mut listing.entries[0].restore_options {
            if let Some(params) = &mut option.params {
                params["device"] = newest.computer.as_str().into();
                params["generation"] = newest.generation.into();
            }
        }
        s.data.backup.seed_listing(top(&newest), listing);
        let own = &mut s.windows.scene_mut().of_mut::<State>().view;
        own.pick = Some((newest.computer.clone(), newest.generation));
        own.open = Some(top(&newest));
    }
}

/// The opened point of [`removed`] holds the last copy of some files.
pub(crate) fn removed_held(s: &mut App) {
    removed(s, true);
    let own = &s.windows.scene_mut().of_mut::<State>().view;
    let open = own.open.clone().unwrap();
    for point in s.data.backup.points.iter_mut().flatten() {
        if point.computer == open.computer && point.generation == open.generation {
            // The scene's computer and generation differ from the recording.
            let recorded = v5_page::<RestorePoint>("restore-points-removed-computer-last-copies");
            *point = RestorePoint {
                computer: point.computer.clone(),
                generation: point.generation,
                ..recorded.items[0].clone()
            };
        }
    }
}

/// The box that deletes everything the computer of [`removed`] left, over a
/// preview made of the recorded one.
pub(crate) fn removed_all(s: &mut App) {
    removed(s, false);
    let mut plan: Plan = v5_decoded("delete-preview-removed-computer");
    let one = plan.delete.remove(0);
    plan.delete = (1..=LEFT)
        .map(|generation| Doomed {
            generation,
            ..one.clone()
        })
        .collect();
    plan.frees_about_bytes = Some(12_300_000_000);
    let computers = s.data.backup.computers.as_ref().unwrap();
    let computer = computers.last().unwrap().computer.clone();
    let deletion = Deletion {
        computer: computer.clone(),
        selector: Selector::OlderThan(NOW),
    };
    s.data.backup.delete = Some(Deleting::seeded(deletion, Some(plan), None));
    let own = &mut s.windows.scene_mut().of_mut::<State>().view;
    own.boxed = Some(Boxed::Older {
        computer,
        span: None,
        before: NOW,
    });
}

/// This computer lost its backup keys and has new ones, and its old entry is
/// still there.
pub(crate) fn old_entry(s: &mut App) {
    fill(s, "overview", "computers-own-old-entry");
}

/// The person pressed `what`, and this computer couldn't ask them to verify
/// it's them. Its service can set that up.
pub(crate) fn cannot_ask(s: &mut App, what: &str) {
    setup_offer::show_as_required(s);
    match what {
        "cancel" => story(s, "running"),
        "restore" => story(s, "restore"),
        "delete" => more(s, "delete-confirm"),
        "older" => more(s, "older-preview"),
        "export" | "limit" => more(s, what),
        "move" => recovery(s, "ready"),
        "remove" => removal(s, "rest"),
        _ => story(s, "rest"),
    }
    let refused = Failure::Refused(Refusal {
        code: "operator_presence_unavailable".into(),
        message: String::new(),
        detail: None,
    });
    let prompt = s.data.operator_prompt().cloned();
    let writing = |action: Action, about: String| {
        let first = jobs::failure(action, &refused);
        Writing {
            action,
            key: String::new(),
            about,
            out: false,
            failure: Some(jobs::with_prompt(first, &refused, prompt.as_ref())),
            cannot_ask: true,
        }
    };
    let window = s.windows.first_id();
    match what {
        "restore" => {
            let dialog = s.windows.get(window).dialog.as_ref();
            let opened = dialog.and_then(|dialog| dialog.as_area::<Opened>());
            let about = opened.expect("the dialog").restore.retry_identity();
            s.data.backup.start = Some(writing(Action::Restore, about));
        }
        "delete" | "older" => {
            let deleting = s.data.backup.delete.as_mut().expect("the preview");
            deleting.write = Some(writing(Action::Delete, String::new()));
        }
        "export" => {
            let (point, dir, _) = boxes::shown_export(s, window).expect("the box");
            let about = export_about(&Place::of(point), dir);
            s.data.backup.export = Some(writing(Action::Export, about));
        }
        "limit" => s.data.backup.limit = Some(writing(Action::Limit, String::new())),
        "cancel" => {
            let held = &mut *s.data.backup;
            let job = held.job.as_mut().expect("the job");
            let cancel = writing(Action::Cancel, job.id.clone());
            job.cancel_refused.clone_from(&cancel.failure);
            held.cancel = Some(cancel);
        }
        "move" => {
            let refused = writing(Action::Move, String::new());
            let after = refused.failure.map(recovering::After::Said);
            let mut moving = Moving::seeded(false, after);
            moving.cannot_ask = true;
            s.data.backup.recovery = Some(moving);
        }
        "remove" => {
            let refused = writing(Action::Remove, String::new());
            let mut pressed = Finishing::seeded(REMOVED_COMPUTER, false, refused.failure);
            pressed.cannot_ask = true;
            s.data.backup.removal = Some(pressed);
        }
        _ => s.data.backup.toggle = Some(writing(Action::Pause, "backups".into())),
    }
}

/// The removed computer of the samples.
pub(crate) const REMOVED_COMPUTER: &str = "66666666666666666666666666666666";

pub(crate) const MATCHING_VAULT_KEY: &[u8] =
    include_bytes!("../../../fixtures/recovery-import-desktop-v1/already-kept.reply.json");
pub(crate) const NO_VAULT_KEY: &[u8] =
    include_bytes!("../../../fixtures/recovery-status-desktop-v1/status.no-key.json");

/// The Recovery card's states, and the head of an account out of credit, from
/// the v5 samples. `overview-recovery-move-ready` is the one recorded move; the
/// waiting and declined moves are that sample with engram's other two states,
/// which no sample records, waiting for the samples' named peer computer. A
/// press of Move under way, and one engram refused because this computer was
/// already moving them, stand on the ready card.
pub(crate) fn recovery(s: &mut App, state: &str) {
    let overview = match state {
        "out-of-credit" => "overview-out-of-credit",
        "none-local" => "overview-local-only",
        "vault-key-missing" | "vault-key-unchecked" => "overview",
        _ => "overview-recovery-move-ready",
    };
    // The card stands beside the account's two named computers, as the rest scene
    // shows them.
    fill(s, overview, "computers-with-names");
    match state {
        "vault-key-missing" | "vault-key-unchecked" => {
            let reply = if state == "vault-key-missing" {
                NO_VAULT_KEY
            } else {
                include_bytes!(
                    "../../../fixtures/recovery-status-desktop-v1/status.unreadable.json"
                )
            };
            alfonso_desktop::area::sample_vault_recovery(s, reply);
        }
        _ => {}
    }
    let peer = |name: &str| RecoveryMove {
        state: MoveState::Waiting,
        waiting_for: vec![Some(name.into())],
    };
    let held = &mut *s.data.backup;
    let Some(overview) = held.overview.as_mut() else {
        return;
    };
    match state {
        "waiting" => overview.recovery_move = Some(peer("Example peer")),
        "waiting-long" => {
            overview.recovery_move = Some(peer(
                "A computer whose name runs on well past the edge of every row it stands in",
            ))
        }
        "declined" => {
            overview.recovery_move = Some(RecoveryMove {
                state: MoveState::Declined,
                waiting_for: Vec::new(),
            })
        }
        "none" => overview.recovery_move = None,
        "moving" => held.recovery = Some(Moving::seeded(true, None)),
        "refused" => {
            let refused = Failure::Refused(Refusal {
                code: "recovery_move_in_progress".into(),
                message: String::new(),
                detail: None,
            });
            held.recovery = Some(Moving::seeded(false, Some(recovering::after(&refused))));
        }
        _ => {}
    }
}
