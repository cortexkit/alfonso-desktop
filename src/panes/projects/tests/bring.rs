//! The Bring files review as the window draws it, pressed the way a person
//! presses it: Tab, Return, a held Return and Escape, and the words each
//! screen shows. Every computer is a `fake::Recorder` that records what it
//! was asked: this computer's engram stands behind the app's own
//! connection, the workshop behind its link. The directory and this
//! computer's list of projects are answered from the recorded
//! `project-computers-v1` and `projects-place-v1` replies, and engram from
//! the recorded `engram-project-files-v1` samples, or from frames built
//! from their shapes where a test needs other folders, points or counts;
//! each such frame says which sample it was built from. Nothing here
//! reaches a real computer, runs a backup or copies a file.

use std::sync::Arc;
use std::time::{Duration, Instant};

use alfonso_core::gate::Gate;
use alfonso_core::wire::Link;
use alfonso_core::wire::Op::{
    self, BackupComputers, BackupProjectRun, ProjectFilesBring, ProjectFilesPreview,
    ProjectFilesSources, ProjectsEnumerate,
};
use alfonso_core::wire::computers::{Device, Inventory};
use alfonso_core::wire::conn::PairedLink;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::screen_tests::{settle, window_starting};
use crate::source::connection::testing::LinkControl;
use crate::source::reach::fake::Recorder;

const DIRECTORY: &str = include_str!("../../../../fixtures/project-computers-v1/fleet-v1.1.json");
const PLACE: &str = include_str!("../../../../fixtures/projects-place-v1/list.json");
const ENGRAM: &str = include_str!("../../../../fixtures/engram-project-files-v1/replies.json");

/// This computer, as the recorded directory names it.
const HERE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
/// The paired computer the recorded directory names beside this one.
const WORKSHOP: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const WORKSHOP_PRINT: &str = "workshop-fingerprint";
/// Each computer's backup id in its account.
const HERE_BACKUP: &str = "00000000000000000000000000000001";
const WORKSHOP_BACKUP: &str = "00000000000000000000000000000002";

/// The project both computers hold a folder of.
const FIELD: &str = "pj-field";
const HERE_FIELD: &str = "/Users/ada/field";
const WORKSHOP_FIELD: &str = "D:\\Work\\field";

/// Everything the workshop shares for bringing files, beside its list of
/// projects.
const SHARES: [Op; 6] = [
    ProjectsEnumerate,
    BackupComputers,
    ProjectFilesSources,
    ProjectFilesPreview,
    BackupProjectRun,
    ProjectFilesBring,
];

const PREVIEW: &str = "projects-button-bring-preview";
const PREVIEW_LATEST: &str = "projects-button-bring-preview-latest";
const SEND: &str = "projects-button-bring-send";
const CLOSE: &str = "projects-button-bring-close";
const BACKUP: &str = "projects-button-bring-backup";
const EXIT: &str = "projects-button-bring-exit";
const TRY_AGAIN: &str = "projects-button-bring-try-again";

/// The recorded engram sample `name`'s reply, as it came.
fn sample(name: &str) -> Value {
    let set: Value = serde_json::from_str(ENGRAM).unwrap();
    set["samples"][name]["reply"].clone()
}

fn to_bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

/// A list of projects in the recorded `projects-place-v1` shape: each of
/// `projects` (id, name, folder) in the sample's workspace.
fn listing(projects: &[(&str, &str, &str)]) -> Value {
    let rows: Vec<Value> = serde_json::from_str(PLACE).unwrap();
    let mut reply = rows.into_iter().find(|row| row["case"] == "list").unwrap()["reply"].clone();
    let template = reply["result"]["projects"][0].clone();
    let projects: Vec<Value> = projects
        .iter()
        .map(|(id, name, folder)| {
            let mut row = template.clone();
            row["projectId"] = json!(id);
            row["name"] = json!(name);
            row["roots"] = json!([folder]);
            row["rootRecords"][0]["root"] = json!(folder);
            row
        })
        .collect();
    reply["result"]["projects"] = json!(projects);
    reply
}

/// A `backup.computers` answer from the computer `own`, built from the
/// recorded `computers` sample's rows: its own row, then `other`'s in the
/// same account, each as (machine, backup id).
fn roster(own: (&str, &str), other: (&str, &str)) -> Vec<u8> {
    let mut reply = sample("computers");
    let items = reply["result"]["items"].as_array().unwrap().clone();
    let mut mine = items[0].clone();
    mine["machine"] = json!(own.0);
    mine["computer"] = json!(own.1);
    let mut theirs = items[1].clone();
    theirs["machine"] = json!(other.0);
    theirs["computer"] = json!(other.1);
    reply["result"]["items"] = json!([mine, theirs]);
    to_bytes(&reply)
}

/// The recorded `project-run` sample, as a backup of this computer's
/// folder of Field.
fn ran() -> Vec<u8> {
    let mut reply = sample("project-run");
    reply["result"]["computer"]["id"] = json!(HERE_BACKUP);
    reply["result"]["folders"][0]["path"] = json!(HERE_FIELD);
    reply["result"]["folders"][0]["skipped"][0]["path"] = json!(format!("{HERE_FIELD}/docs"));
    to_bytes(&reply)
}

/// The recorded refusal sample `name`, as engram's frame.
fn refusal(name: &str) -> Vec<u8> {
    to_bytes(&sample(name))
}

/// The workshop's `project_files.sources` answer naming this computer's
/// folder brought into its own, built from the recorded `sources` sample.
fn saved_pair() -> Vec<u8> {
    let mut reply = sample("sources");
    let row = &mut reply["result"][0];
    row["from"]["computer"] = json!(HERE_BACKUP);
    row["from"]["machine"] = json!(HERE);
    row["from"]["path"] = json!(HERE_FIELD);
    row["targetRoot"] = json!(WORKSHOP_FIELD);
    to_bytes(&reply)
}

/// The workshop: it lists its folder of Field, shares bringing files, and
/// answers a roster naming this computer, and a preview and a copy of
/// point 2 from the recorded samples.
fn workshop() -> Arc<Recorder> {
    let recorder = Recorder::new();
    recorder.reply(
        ProjectsEnumerate.name(),
        to_bytes(&listing(&[(FIELD, "Field", WORKSHOP_FIELD)])),
    );
    recorder.reply(ProjectFilesSources.name(), to_bytes(&json!({"result": []})));
    recorder.reply(
        BackupComputers.name(),
        roster((WORKSHOP, WORKSHOP_BACKUP), (HERE, HERE_BACKUP)),
    );
    recorder.reply(ProjectFilesPreview.name(), to_bytes(&sample("preview")));
    recorder.reply(ProjectFilesBring.name(), to_bytes(&sample("bring")));
    recorder.offer(&SHARES);
    recorder
}

/// This computer's engram, behind the app's own connection: its roster
/// names the workshop in the same account.
fn here() -> Arc<Recorder> {
    let recorder = Recorder::new();
    recorder.reply(ProjectFilesSources.name(), to_bytes(&json!({"result": []})));
    recorder.reply(
        BackupComputers.name(),
        roster((HERE, HERE_BACKUP), (WORKSHOP, WORKSHOP_BACKUP)),
    );
    recorder
}

/// How many times `computer` was asked `op`.
fn asked(computer: &Recorder, op: Op) -> usize {
    computer
        .asked()
        .iter()
        .filter(|asked| asked.method == op.name())
        .count()
}

struct Window {
    rt: Runtime<App>,
    _link: LinkControl,
}

/// The Projects place connected, with this computer ("Desk") and the
/// workshop each holding a folder of Field.
fn place(here: &Arc<Recorder>, workshop: &Arc<Recorder>) -> Window {
    let (live, link) = LinkControl::start();
    live.stand_in_here(here.conn("this-computer"));
    let rows: Vec<Value> = serde_json::from_str(DIRECTORY).unwrap();
    let directory = to_bytes(&rows[0]["reply"]);
    let entries = [(WORKSHOP_PRINT, Some(WORKSHOP))];
    let links: Vec<(String, Option<Arc<dyn PairedLink>>)> =
        vec![(WORKSHOP_PRINT.to_owned(), Some(workshop.link()))];
    let projects = listing(&[(FIELD, "Field", HERE_FIELD)]);
    let rt = window_starting((1400., 1000.), move |s| {
        let now = crate::gate::now(s);
        *s.windows.first_mut().gate = Gate::settled(now);
        let list = to_bytes(&projects);
        s.data.projects.calls = Some(Arc::new(move |request| match request.op() {
            ProjectsEnumerate => Ok(list.clone()),
            _ => Err(CallError::NotSent("no reply in this test".into())),
        }));
        Shown::quiet(&mut s.data.project_computers).calls =
            Some(Arc::new(move |_| Ok(directory.clone())));
        s.data.links.stand_in_entries(&entries, links);
        s.data.computers.inventory = Some(Inventory {
            fingerprint: None,
            name: Some("Desk".into()),
            devices: vec![Device {
                fingerprint: WORKSHOP_PRINT.into(),
                name: Some("Workshop".into()),
                platform: None,
                class: "computer".into(),
                trust: None,
                tunnel: "established".into(),
                carrier: None,
                last_seen: None,
                shares: None,
                remote_pairing: None,
                vault_held: None,
                pairing_release_build: None,
                proof: None,
                hub_conflict: None,
                ..Device::default()
            }],
            unpaired_hub: None,
            local_network_refused: false,
            ..Inventory::default()
        });
        s.show_view_keyed(alfonso_core::panes::projects::TITLE);
        *s.live = Some(live);
    });
    link.attempt()
        .send(Link::Connected {
            modules: 4,
            ready: 4,
        })
        .unwrap();
    link.wait_for_wake();
    Window { rt, _link: link }
}

impl Window {
    /// Draws frames until `ready` holds, for at most ten seconds: the
    /// workshop's reads run on the connection's own threads.
    fn until(&mut self, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            self.rt.frame(0.);
            if ready(&self.rt) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "never saw {what}; it says {:?}",
                said(&self.rt)
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Draws frames for a while, so anything that would go out has gone.
    fn idle(&mut self) {
        for _ in 0..40 {
            self.rt.frame(0.);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Opens Field's page and waits until both computers' saved pairs are
    /// read and "Bring files…" is drawn.
    fn open_field(&mut self) {
        self.rt
            .update(|s, tx| super::super::show_project_page(s, FIELD, tx));
        self.until("Bring files… drawn", |rt| enabled(rt, BRING_BUTTON));
    }

    fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        settle(&mut self.rt, 2);
    }

    /// Tab until `control` holds the keyboard.
    fn tab_to(&mut self, control: &str) {
        for _ in 0..30 {
            if focused(&self.rt).as_deref() == Some(control) {
                return;
            }
            self.key(Key::Tab);
        }
        panic!(
            "Tab never reached {control}; the keyboard is at {:?}",
            focused(&self.rt)
        );
    }

    /// Tab to `control` and press Return on it.
    fn press(&mut self, control: &str) {
        self.tab_to(control);
        self.key(Key::Enter);
    }
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.focused && !element.exiting)
        .and_then(|element| element.key)
}

fn pane(rt: &Runtime<App>) -> u64 {
    super::super::visible(&rt.state, rt.state.windows.first_id()).expect("the Projects pane")
}

/// The review the window shows now, as it lays it out.
fn shown_view(rt: &Runtime<App>) -> Option<View> {
    view(&rt.state, rt.state.windows.first_id(), pane(rt))
}

/// Every line the review says, top to bottom; none without a review.
fn said(rt: &Runtime<App>) -> Vec<String> {
    shown_view(rt).map(|view| view.said()).unwrap_or_default()
}

fn says(rt: &Runtime<App>, words: &str) -> bool {
    said(rt).iter().any(|line| line.contains(words))
}

/// Whether the review says `line` exactly, as one line.
fn saying(rt: &Runtime<App>, line: &str) -> bool {
    said(rt).iter().any(|said| said == line)
}

/// Whether the keyboard is on one of the review's controls.
fn in_review(rt: &Runtime<App>) -> bool {
    let focus = focused(rt);
    shown_view(rt).is_some_and(|view| {
        view.controls()
            .iter()
            .any(|(key, _)| Some(key) == focus.as_ref())
    })
}

/// The keys of the controls the pane can press now, in Tab's order.
fn controls(rt: &Runtime<App>) -> Vec<String> {
    let s = &rt.state;
    super::super::draw::controls(s, s.windows.first_id(), pane(rt))
        .into_iter()
        .filter(|(_, action)| action.is_some())
        .map(|(key, _)| key)
        .collect()
}

fn enabled(rt: &Runtime<App>, key: &str) -> bool {
    controls(rt).iter().any(|offered| offered == key)
}

/// Whether an element keyed `key` is drawn.
fn drawn(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|element| element.key.as_deref() == Some(key) && !element.exiting)
}

/// The window with Field's page open, both computers' saved pairs read.
fn field(here: &Arc<Recorder>, workshop: &Arc<Recorder>) -> Window {
    let mut w = place(here, workshop);
    w.open_field();
    w
}

/// Opens the review "Bring files…" offers first, this computer's folder
/// into the workshop's, and waits for its roster to match.
fn open_review(w: &mut Window) {
    w.press(BRING_BUTTON);
    w.until("the backup offered", |rt| enabled(rt, BACK_UP));
}

/// Previews the latest backup and waits for the preview's screen.
fn preview(w: &mut Window) {
    w.press(PREVIEW_LATEST);
    w.until("the preview", |rt| {
        shown_view(rt).is_some_and(|view| view.title() == "Review files")
    });
}

#[test]
fn bring_files_opens_on_a_fresh_return_and_escape_hands_the_keyboard_back() {
    let (here, workshop) = (here(), workshop());
    let mut w = field(&here, &workshop);
    assert!(
        drawn(&w.rt, BRING_BUTTON),
        "Bring files… stands on the page"
    );
    // A held Return that began elsewhere opens nothing: only a fresh press.
    w.tab_to(BRING_BUTTON);
    w.rt.repeat_key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    settle(&mut w.rt, 2);
    assert!(
        shown_view(&w.rt).is_none(),
        "a repeated key opened a review"
    );
    w.key(Key::Enter);
    w.until("the review in place of the page", |rt| {
        shown_view(rt).is_some_and(|view| view.title() == "Bring files")
    });
    assert!(
        !drawn(&w.rt, BRING_BUTTON),
        "the review stands in place of the page"
    );
    assert!(says(
        &w.rt,
        "Copy backed-up files into another project folder."
    ));
    assert!(says(&w.rt, HERE_FIELD) && says(&w.rt, WORKSHOP_FIELD));
    // The keyboard is on the way on: Preview files.
    w.until("the keyboard on Preview files", |rt| {
        focused(rt).as_deref() == Some(PREVIEW_LATEST)
    });
    // Once the workshop's roster matched this computer, Tab steps through
    // the review's controls in the order they are drawn, and nothing else.
    w.until("the backup offered", |rt| enabled(rt, BACK_UP));
    let tab: Vec<String> = controls(&w.rt)
        .into_iter()
        .filter(|key| key.starts_with("projects-button-bring"))
        .collect();
    assert_eq!(tab, [FROM, TO, BACK_UP, CLOSE, PREVIEW_LATEST]);
    // Escape closes the review, and the keyboard goes back to Bring files….
    w.key(Key::Escape);
    w.until("the page with the keyboard on Bring files…", |rt| {
        shown_view(rt).is_none() && focused(rt).as_deref() == Some(BRING_BUTTON)
    });
    assert_eq!(
        asked(&workshop, ProjectFilesPreview),
        0,
        "nothing previewed"
    );
    assert!(workshop.asked().iter().all(|asked| !asked.write));
}

#[test]
fn a_preview_shows_its_counts_and_a_lists_names_and_escape_steps_back_a_part_at_a_time() {
    let (here, workshop) = (here(), workshop());
    let mut w = field(&here, &workshop);
    open_review(&mut w);
    // While the preview is out, the review says it is reading.
    let release = workshop.pause_reply(ProjectFilesPreview.name());
    w.press(PREVIEW_LATEST);
    w.until("the reading line", |rt| {
        says(rt, "Reading what the latest backup of Desk would change")
    });
    assert!(shown_view(&w.rt).is_some_and(|view| view.title() == "Bring files"));
    let _ = release.send(());
    w.until("the preview, with the keyboard on Bring files", |rt| {
        shown_view(rt).is_some_and(|view| view.title() == "Review files")
            && focused(rt).as_deref() == Some(SEND)
    });
    // The recorded preview's counts, each list that has any.
    let said = said(&w.rt);
    for line in [
        "BACKUP 2",
        "Add 2",
        "Update 1",
        "Keep both versions 1",
        "Keep local changes 1",
        "Removed on Desk 1",
        "2 unchanged \u{b7} None skipped",
        "Workshop checks each file again before copying. Nothing will be deleted. Verify it\u{2019}s you on Workshop to continue.",
    ] {
        assert!(
            said.iter().any(|said| said.eq_ignore_ascii_case(line)),
            "{line:?} not among {said:?}"
        );
    }
    assert!(enabled(&w.rt, SEND));
    // A list's names open from its row, by the keyboard.
    let conflicts = Press::Show(0, Step::Names(List::Conflicts)).id();
    w.press(&conflicts);
    w.until("the conflict's names", |rt| {
        shown_view(rt).is_some_and(|view| view.title() == "Keep both versions")
    });
    assert!(says(&w.rt, "docs/conflict"));
    assert!(says(&w.rt, "docs/conflict.from-Example computer"));
    assert!(says(&w.rt, "The copy on Workshop stays in place."));
    assert_eq!(focused(&w.rt).as_deref(), Some(RETURN));
    // Escape goes back to the review, with the keyboard on the row.
    w.key(Key::Escape);
    w.until("the review again", |rt| {
        shown_view(rt).is_some_and(|view| view.title() == "Review files")
            && focused(rt).as_deref() == Some(conflicts.as_str())
    });
    // Escape again closes the review.
    w.key(Key::Escape);
    w.until("the page", |rt| {
        shown_view(rt).is_none() && focused(rt).as_deref() == Some(BRING_BUTTON)
    });
    assert_eq!(asked(&workshop, ProjectFilesBring), 0);
}

#[test]
fn show_more_says_it_is_reading_until_its_page_comes() {
    let (here, workshop) = (here(), workshop());
    // Built from the recorded `preview` sample: three new files counted,
    // two named; the rest pages from the recorded `preview-list` shape.
    let mut answer = sample("preview");
    answer["result"]["newFilesCount"] = json!(3);
    workshop.replace_reply_when(ProjectFilesPreview.name(), json!({}), &to_bytes(&answer));
    let mut w = field(&here, &workshop);
    open_review(&mut w);
    preview(&mut w);
    assert!(says(&w.rt, "Add 3"));
    w.press(&Press::Show(0, Step::Names(List::NewFiles)).id());
    w.until("the new files' names", |rt| says(rt, "Showing 2 of 3."));
    let more = format!("projects-button-bring-more:{}", List::NewFiles.key());
    let release = workshop.pause_reply(ProjectFilesPreview.name());
    w.press(&more);
    w.until("the reading line", |rt| says(rt, "Reading more names"));
    assert!(!enabled(&w.rt, &more), "one page at a time");
    w.until("the keyboard on Back to review", |rt| {
        focused(rt).as_deref() == Some(RETURN)
    });
    let _ = release.send(());
    w.until("the page taken or refused", |rt| {
        !says(rt, "Reading more names")
    });
}

#[test]
fn a_pointer_presses_what_the_keyboard_does_and_each_control_is_spoken() {
    use crate::screen_tests::{click, labelled, rect_of};
    let (here, workshop) = (here(), workshop());
    let mut w = field(&here, &workshop);
    let at = rect_of(&w.rt, BRING_BUTTON).expect("Bring files… drawn");
    click(&mut w.rt, at);
    w.until("the backup offered", |rt| enabled(rt, BACK_UP));
    // The chevrons show only a mark, and are spoken as what they do.
    assert!(labelled(&w.rt, "Choose the folder to copy from").is_some());
    assert!(labelled(&w.rt, "Choose the folder to copy to").is_some());
    let at = rect_of(&w.rt, PREVIEW_LATEST).expect("Preview files drawn");
    click(&mut w.rt, at);
    w.until("the preview", |rt| {
        shown_view(rt).is_some_and(|view| view.title() == "Review files")
    });
    // A list's row is spoken with its count, and a press opens its names.
    let row = labelled(&w.rt, "Keep both versions: 1").expect("the row, spoken");
    click(&mut w.rt, row);
    w.until("the names", |rt| {
        shown_view(rt).is_some_and(|view| view.title() == "Keep both versions")
    });
    let at = rect_of(&w.rt, RETURN).expect("Back to review drawn");
    click(&mut w.rt, at);
    w.until("the review again", |rt| {
        shown_view(rt).is_some_and(|view| view.title() == "Review files")
    });
    assert!(workshop.asked().iter().all(|asked| !asked.write));
}

#[test]
fn a_backup_asks_first_names_every_folder_and_shows_its_receipt() {
    let (here, workshop) = (here(), workshop());
    here.reply(BackupProjectRun.name(), ran());
    let mut w = field(&here, &workshop);
    open_review(&mut w);
    w.press(BACK_UP);
    w.until("the question before the backup", |rt| {
        shown_view(rt).is_some_and(|view| view.title() == "Back up on Desk?")
    });
    assert!(says(
        &w.rt,
        "This backs up every folder of this project on Desk."
    ));
    assert!(says(&w.rt, HERE_FIELD));
    // Its folder has no Git remotes: it may not be a Git checkout, so the
    // warning stands.
    assert!(says(
        &w.rt,
        "the entire folder is backed up, even private files such as .env."
    ));
    assert!(says(
        &w.rt,
        "This won\u{2019}t change any files on Workshop."
    ));
    assert_eq!(asked(&here, BackupProjectRun), 0, "asking sends nothing");
    // Escape goes back, with the keyboard on Back up now….
    w.key(Key::Escape);
    w.until("the review again", |rt| {
        focused(rt).as_deref() == Some(BACK_UP)
            && shown_view(rt).is_some_and(|view| view.title() == "Bring files")
    });
    w.key(Key::Enter);
    w.until("the question again", |rt| enabled(rt, BACKUP));
    w.press(BACKUP);
    w.until("the receipt, with the keyboard on Done", |rt| {
        shown_view(rt).is_some_and(|view| view.title() == "Backup complete")
            && focused(rt).as_deref() == Some(CLOSE)
    });
    assert_eq!(asked(&here, BackupProjectRun), 1);
    assert!(says(&w.rt, "Desk \u{b7} Backup 1"));
    assert!(says(&w.rt, "6 files \u{b7} 48 B"));
    assert!(says(&w.rt, "Skipped a link in docs: skip-link"));
    // engram's own sentence is never shown.
    assert!(!says(&w.rt, "non-regular"));
    assert!(enabled(&w.rt, PREVIEW) && enabled(&w.rt, CLOSE));
}

#[test]
fn a_refused_copy_keeps_the_keyboard_on_the_review_without_copying_again() {
    let (here, workshop) = (here(), workshop());
    workshop.replace_with_refusal(ProjectFilesBring.name(), json!({}), &refusal("bring-busy"));
    let mut w = field(&here, &workshop);
    open_review(&mut w);
    preview(&mut w);
    w.press(SEND);
    w.until("the refusal and the enabled retry", |rt| {
        says(rt, "Workshop is busy with another backup or copy.") && enabled(rt, SEND)
    });
    settle(&mut w.rt, 3);
    let focus = focused(&w.rt);
    let review = shown_view(&w.rt).unwrap();
    assert_eq!(asked(&workshop, ProjectFilesBring), 1);
    assert!(
        review
            .controls()
            .iter()
            .any(|(key, _)| Some(key) == focus.as_ref()),
        "focus left the review for {focus:?}"
    );
}

#[test]
fn a_lost_copy_without_a_retry_does_not_instruct_the_person_to_retry() {
    let (here, workshop) = (here(), workshop());
    workshop.replace_reply_when(ProjectFilesBring.name(), json!({}), b"{}");
    let mut w = field(&here, &workshop);
    open_review(&mut w);
    preview(&mut w);
    w.press(SEND);
    w.until("the exit-only review", |rt| enabled(rt, EXIT));
    assert_eq!(asked(&workshop, ProjectFilesBring), 1);
    assert!(!enabled(&w.rt, "projects-button-bring-try-again"));
    assert!(says(&w.rt, "may already have copied"));
    assert!(!says(&w.rt, "Try again to check"), "{:?}", said(&w.rt));
}

#[test]
fn outcomes_use_the_apps_own_words_and_only_a_held_answer_offers_try_again() {
    let (here, workshop) = (here(), workshop());
    workshop.replace_with_refusal(ProjectFilesBring.name(), json!({}), &refusal("bring-busy"));
    let mut w = field(&here, &workshop);
    open_review(&mut w);
    preview(&mut w);
    // Busy: the review stays, and Bring files can be pressed again.
    w.press(SEND);
    w.until("busy", |rt| {
        says(rt, "Workshop is busy with another backup or copy.")
    });
    assert!(!says(&w.rt, "another engram run"), "engram's own message");
    w.until("Bring files again", |rt| enabled(rt, SEND));
    // No approval key on the receiving computer: setup, naming it, and a
    // fresh preview before another copy.
    workshop.replace_with_refusal(
        ProjectFilesBring.name(),
        json!({}),
        &refusal("bring-no-operator-key"),
    );
    w.press(SEND);
    w.until("setup", |rt| {
        says(rt, "Set up approvals for Workshop in Computers.")
    });
    assert!(!enabled(&w.rt, SEND));
    // The point expired: only a preview of the latest goes on.
    workshop.replace_with_refusal(
        ProjectFilesBring.name(),
        json!({}),
        &refusal("bring-generation-unavailable"),
    );
    w.press(PREVIEW_LATEST);
    w.until("Bring files again", |rt| enabled(rt, SEND));
    w.press(SEND);
    w.until("expired", |rt| {
        shown_view(rt).is_some_and(|view| view.title() == "Backup no longer available")
    });
    assert!(says(
        &w.rt,
        "Desk\u{2019}s backup 2 is no longer available."
    ));
    assert!(!enabled(&w.rt, SEND));
    // The review keeps the keyboard.
    w.until("the keyboard in the review", in_review);
    // An answer that can't be read: the copy may have been made, so the
    // record is held and the review says so.
    workshop.replace_reply_when(ProjectFilesBring.name(), json!({}), b"{}");
    w.press(PREVIEW_LATEST);
    w.until("Bring files again", |rt| enabled(rt, SEND));
    w.press(SEND);
    w.until("lost", |rt| {
        shown_view(rt).is_some_and(|view| view.title() == "No reply from Workshop")
    });
    assert!(saying(
        &w.rt,
        "Workshop may already have copied these files."
    ));
    assert!(
        says(&w.rt, "This computer \u{b7} Backup 2"),
        "the record's own point"
    );
    // Its pairing's id was never read, so it can't be shown to be the same
    // pairing: only the way out is offered, and Try again isn't mentioned
    // as a way on.
    assert!(saying(
        &w.rt,
        "This request can\u{2019}t be checked again. Close it, then preview again."
    ));
    assert!(!says(&w.rt, "Try again to check"), "{:?}", said(&w.rt));
    assert!(enabled(&w.rt, EXIT));
    assert!(!drawn(&w.rt, TRY_AGAIN));
    w.until("the keyboard on Close", |rt| {
        focused(rt).as_deref() == Some(EXIT)
    });
    assert_eq!(asked(&workshop, ProjectFilesBring), 4, "one copy a press");
    w.press(EXIT);
    w.until("the review without the record", |rt| {
        shown_view(rt).is_some_and(|view| view.title() != "No reply from Workshop")
    });
    w.until("the keyboard in the review", in_review);
    w.idle();
    assert_eq!(asked(&workshop, ProjectFilesBring), 4, "nothing sent again");
}

/// This desktop's pairing with the workshop, as Connected Devices there
/// reports it, in the shape of the recorded pairing facts other window
/// tests use.
fn workshop_pairing() -> alfonso_core::wire::paired_approval::PairingFacts {
    alfonso_core::wire::paired_approval::PairingFacts {
        computer: "01".repeat(32),
        device_fingerprint: "34a31a0d016fad9b86b70ba95f4b21b7".into(),
        pairing_id: "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:0".into(),
    }
}

#[test]
fn a_lost_copy_that_can_be_checked_again_says_so_and_offers_try_again() {
    let (here, workshop) = (here(), workshop());
    // The copy's answer can't be read: it may have been made.
    workshop.replace_reply_when(ProjectFilesBring.name(), json!({}), b"{}");
    let mut w = field(&here, &workshop);
    // The workshop's pairing id, read over its current link: a copy sent
    // now can be shown later to have gone to the same pairing.
    let mut watch = None;
    w.rt.update(|s, _| {
        let link = s
            .data
            .computer_bindings
            .get(WORKSHOP_PRINT)
            .expect("the workshop's link")
            .number;
        let keys = &mut s.data.approval_keys;
        watch = Some(keys.test_ready_over(WORKSHOP_PRINT, &workshop_pairing(), link));
        // What the approval rules plan waits to be read; nothing is sent.
        keys.look_only = true;
    });
    open_review(&mut w);
    preview(&mut w);
    w.press(SEND);
    w.until("the lost copy with Try again", |rt| enabled(rt, TRY_AGAIN));
    assert!(saying(
        &w.rt,
        "Workshop may already have copied these files. Try again to check the same request without making a second copy."
    ));
    assert!(!says(&w.rt, "can\u{2019}t be checked again"));
    assert!(!says(&w.rt, "Try again works once"));
    // The keyboard stays in the review, on Close.
    w.until("the keyboard on Close", |rt| {
        focused(rt).as_deref() == Some(EXIT)
    });
    assert_eq!(asked(&workshop, ProjectFilesBring), 1);
    // The presence watch stood for the workshop's link to the end.
    assert!(watch.is_some());
}

#[test]
fn a_control_the_screen_does_not_draw_cannot_be_pressed_and_a_fresh_one_can() {
    let (here, workshop) = (here(), workshop());
    let mut w = field(&here, &workshop);
    open_review(&mut w);
    preview(&mut w);
    // The preview offers Cancel among the place's transfer controls, but
    // its screen draws Back and Bring files: Return resolves only what is
    // drawn.
    let s = &w.rt.state;
    let window = s.windows.first_id();
    assert!(actions::transfer_action(s, window, pane(&w.rt), Some(CLOSE)).is_some());
    assert!(!drawn(&w.rt, CLOSE));
    assert!(super::super::draw::action(s, window, pane(&w.rt), Some(CLOSE)).is_none());
    assert!(!controls(&w.rt).iter().any(|key| key == CLOSE));
    // The drawn Back, pressed now, starts the review again.
    w.press("projects-button-bring-back");
    w.until("the review again", |rt| {
        shown_view(rt).is_some_and(|view| view.title() == "Bring files")
    });
}

#[test]
fn a_copy_result_shows_only_in_the_review_that_pressed_it() {
    let (here, workshop) = (here(), workshop());
    let mut w = field(&here, &workshop);
    open_review(&mut w);
    preview(&mut w);
    // A second window shows the same page with its own review of the same
    // folders.
    w.rt.update(|s, _| {
        s.open_test_window("b");
        let b = s.windows.id_of(Some("b"));
        pick_project_in(s, b, FIELD);
        let a = s.windows.first_id();
        let choice = shown(s, a, visible(s, a).unwrap())
            .unwrap()
            .review
            .choice()
            .clone();
        let pane = visible(s, b).expect("the Projects pane in b");
        let computers = actions::transfer_computers(s, FIELD, &[]);
        let (review, _) = transfer::Review::open(9_999, choice, &computers);
        s.windows.get_mut(b).panes.projects.bring = Some(Bring {
            pane,
            review,
            step: Step::Main,
            ended: None,
            spent: false,
            run_held: false,
            destination_session: None,
        });
    });
    w.press(SEND);
    w.until("the result", |rt| {
        shown_view(rt).is_some_and(|view| view.title() == "Files brought to Workshop")
    });
    let said = said(&w.rt);
    for line in ["Added 2", "Kept both versions 1", "Removed on Desk 1"] {
        assert!(
            said.iter().any(|said| said == line),
            "{line:?} not among {said:?}"
        );
    }
    assert!(says(
        &w.rt,
        "Nothing was deleted from Workshop. You can refresh from Desk when you need to."
    ));
    // The other window's review sees only the folder free again.
    let s = &w.rt.state;
    let b = s.windows.id_of(Some("b"));
    let other = view(s, b, visible(s, b).unwrap()).expect("b's review");
    assert_eq!(other.title(), "Bring files");
    assert!(
        other
            .said()
            .iter()
            .all(|line| !line.contains("brought") && !line.contains("Added")),
        "{:?}",
        other.said()
    );
}

#[test]
fn a_saved_pair_has_its_own_refresh_and_closing_hands_the_keyboard_back_to_it() {
    let (here, workshop) = (here(), workshop());
    workshop.replace_reply_when(ProjectFilesSources.name(), json!({}), &saved_pair());
    let mut w = place(&here, &workshop);
    w.rt.update(|s, tx| super::super::show_project_page(s, FIELD, tx));
    let pair = format!(
        "projects-button-bring-refresh:{:?}",
        (HERE, HERE_FIELD, WORKSHOP, WORKSHOP_FIELD)
    );
    w.until("the pair's Refresh", |rt| enabled(rt, &pair));
    assert!(drawn(&w.rt, &pair));
    w.press(&pair);
    w.until("the refresh review", |rt| {
        shown_view(rt).is_some_and(|view| view.title() == "Refresh from Desk")
    });
    // When it was last copied, and what was kept both ways then, from the
    // pair the workshop reported.
    assert!(says(&w.rt, "You kept both versions of one file."));
    assert!(says(&w.rt, "docs/conflict.from-Example computer"));
    assert!(says(
        &w.rt,
        "Review the latest backup before copying changes to Workshop."
    ));
    w.press(CLOSE);
    w.until("the keyboard back on the pair's Refresh", |rt| {
        shown_view(rt).is_none() && focused(rt).as_deref() == Some(pair.as_str())
    });
    // Once the workshop no longer reports the pair, closing its review
    // hands the keyboard to Bring files….
    w.press(&pair);
    w.until("the refresh review", |rt| shown_view(rt).is_some());
    workshop.replace_reply_when(
        ProjectFilesSources.name(),
        json!({}),
        &to_bytes(&json!({"result": []})),
    );
    w.rt.update(|s, _| {
        Shown::apply(&mut s.data.project_files, |held| {
            held.stale(WORKSHOP, FIELD);
            true
        });
        s.wake_for_poll();
    });
    w.until("the pair gone", |rt| {
        says(rt, "Workshop no longer reports this pair.")
    });
    w.key(Key::Escape);
    w.until("the keyboard on Bring files…", |rt| {
        shown_view(rt).is_none() && focused(rt).as_deref() == Some(BRING_BUTTON)
    });
}

#[test]
fn the_list_of_folders_chooses_another_source_and_cancel_returns_to_its_chevron() {
    let (here, workshop) = (here(), workshop());
    let mut w = field(&here, &workshop);
    open_review(&mut w);
    w.press(FROM);
    w.until("the list of folders", |rt| {
        shown_view(rt).is_some_and(|view| view.title() == "Choose a folder to copy from")
    });
    let mine = Press::Pick(
        0,
        Place {
            machine: HERE.into(),
            path: HERE_FIELD.into(),
        },
    )
    .id();
    let theirs = Press::Pick(
        0,
        Place {
            machine: WORKSHOP.into(),
            path: WORKSHOP_FIELD.into(),
        },
    )
    .id();
    assert_eq!(
        focused(&w.rt).as_deref(),
        Some(mine.as_str()),
        "on the folder chosen now"
    );
    // Cancel goes back with the keyboard on the chevron.
    w.press(RETURN);
    w.until("the review again", |rt| {
        focused(rt).as_deref() == Some(FROM)
    });
    w.key(Key::Enter);
    w.until("the list again", |rt| enabled(rt, &theirs));
    w.press(&theirs);
    w.press(CHOOSE);
    w.until("the review of the workshop's folder", |rt| {
        shown_view(rt).is_some_and(|view| {
            view.title() == "Bring files"
                && view.said().iter().position(|line| line == WORKSHOP_FIELD)
                    < view.said().iter().position(|line| line == HERE_FIELD)
        }) && focused(rt).as_deref() == Some(FROM)
    });
}
