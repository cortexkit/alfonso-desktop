//! The Bring files pictures, drawn as the sample window draws them at the three
//! reference sizes, and two windows' reviews of one project beside each other:
//! each window's review is its own, and the two share only the records of the
//! writes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use alfonso_core::gate::Gate;
use alfonso_core::wire::Link;
use alfonso_core::wire::Op::{
    self, BackupComputers, BackupProjectRun, ProjectFilesBring, ProjectFilesPreview,
    ProjectFilesSources, ProjectsEnumerate,
};
use alfonso_core::wire::conn::PairedLink;
use rune::{Key, KeyEvent, Mods, Runtime, Tx};

use super::*;
use crate::panes::projects::{
    bring_review, pick_project_in, press_transfer, show_project_page, transfer_control,
    transfer_keys,
};
use crate::screen_tests::{settle, window_at_scale, window_starting};
use crate::source::connection::testing::LinkControl;
use crate::source::reach::fake::Recorder;
use crate::state::WindowId;

/// The reference window sizes, in points.
const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];

const BRING: &str = "projects-button-bring";
const PREVIEW_LATEST: &str = "projects-button-bring-preview-latest";
const BACKUP: &str = "projects-button-bring-backup";
const SEND: &str = "projects-button-bring-send";
const BACK: &str = "projects-button-bring-back";
const CLOSE: &str = "projects-button-bring-close";
const EXIT: &str = "projects-button-bring-exit";
const TRY_AGAIN: &str = "projects-button-bring-try-again";
const ROSTER_AGAIN: &str = "projects-button-bring-roster-again";

/// The sample window with the picture `name` set up and drawn at `size`, at
/// twice as many pixels as points.
fn picture(name: &str, size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_at_scale(size, 2.);
    let show = crate::scene_table::picture_scenes()
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap_or_else(|| panic!("no picture {name}"))
        .1;
    rt.update(|s, _| show(s));
    settle(&mut rt, 4);
    rt
}

/// One state: the picture's name, the review's title (none for the project's
/// page), lines it draws (a caption in the capitals it is drawn in), and the
/// controls it offers.
type Approved = (
    &'static str,
    Option<&'static str>,
    &'static [&'static str],
    &'static [&'static str],
);

/// What makes each picture its state.
const STATES: &[Approved] = &[
    (
        "bring-entry",
        None,
        &["Bring files\u{2026}", WORKSHOP_DOCS, "Laptop (away)"],
        &[BRING],
    ),
    (
        "bring-choose",
        Some("Bring files"),
        &[
            "Use the latest backup of this folder, or make a new backup on Workshop first.",
            "Back up now\u{2026}",
            "Preview files",
        ],
        &[BACKUP, PREVIEW_LATEST, CLOSE],
    ),
    (
        "bring-folders",
        Some("Choose a folder to copy from"),
        &[
            WORKSHOP_MC,
            WORKSHOP_DOCS,
            "Connect to Laptop once to choose its folder.",
            "Choose folder",
        ],
        &[],
    ),
    (
        "bring-backup",
        Some("Back up on Workshop?"),
        &[
            "This backs up every folder of this project on Workshop, not just the one you selected.",
            WORKSHOP_DOCS,
            "Folders without Git can include private files such as .env. A .engram list limits what gets backed up.",
            "Back up project",
        ],
        &[BACKUP],
    ),
    (
        "bring-plain",
        Some("Back up on Workshop?"),
        &[
            "This backs up every folder of this project on Workshop.",
            "If this folder has neither Git nor a .engram list, the entire folder is backed up, even private files such as .env.",
        ],
        &[BACKUP],
    ),
    (
        "bring-point",
        Some("Backup complete"),
        &[
            "Workshop \u{b7} Backup 2",
            WORKSHOP_DOCS,
            "Skipped a link in docs: skip-link",
            "Preview files",
        ],
        &["projects-button-bring-preview"],
    ),
    (
        "bring-preview",
        Some("Review files"),
        &[
            "BACKUP 2",
            "2 unchanged \u{b7} None skipped",
            "Studio checks each file again before copying. Nothing will be deleted. Confirm on this computer to continue.",
            "Bring files",
        ],
        &[BACK, SEND],
    ),
    (
        "bring-both",
        Some("Keep both versions"),
        &[
            "docs/conflict",
            "docs/conflict.from-Workshop",
            "Back to review",
        ],
        &[SEND],
    ),
    (
        "bring-result",
        Some("Files brought to Studio"),
        &[
            "2 unchanged \u{b7} None skipped",
            "Nothing was deleted from Studio. You can refresh from Workshop when you need to.",
        ],
        &[CLOSE],
    ),
    (
        "bring-saved",
        None,
        &[
            "Workshop to Studio",
            "Last copied 12 Dec at 14:32",
            "Refresh from Workshop\u{2026}",
        ],
        &[BRING],
    ),
    (
        "bring-again",
        Some("Refresh from Workshop"),
        &[
            "LAST COPIED 12 DEC AT 14:32",
            "You kept both versions of one file.",
            "docs/conflict.from-Workshop",
            "Preview refresh",
        ],
        &[PREVIEW_LATEST],
    ),
    (
        "bring-away",
        Some("Refresh from Workshop"),
        &[
            "Last copied 12 Dec at 14:32 \u{b7} Backup 2",
            "Workshop is away. You can still preview the latest backup of this folder. Nothing on Studio will be deleted.",
        ],
        &[PREVIEW_LATEST],
    ),
    (
        "bring-expired",
        Some("Backup no longer available"),
        &[
            "Workshop\u{2019}s backup 2 is no longer available. Review a newer backup before copying.",
            "Preview again",
        ],
        &[PREVIEW_LATEST],
    ),
    (
        "bring-lost",
        Some("No reply from Studio"),
        &[
            "Studio may already have copied these files. Try again to check the same request without making a second copy.",
            "Try again",
        ],
        &[TRY_AGAIN, EXIT],
    ),
    (
        "bring-unavailable",
        Some("Bring files"),
        &[
            "Both computers need to use the same Backup & Restore account.",
            "Check again",
        ],
        &[ROSTER_AGAIN],
    ),
];

#[test]
fn each_state_has_its_picture_once() {
    let names: Vec<&str> = crate::scene_table::picture_scenes()
        .iter()
        .map(|(name, _)| *name)
        .collect();
    assert_eq!(STATES.len(), 15, "the fifteen approved drawings");
    // The placement pictures' own page of a project stays beside these.
    for name in STATES
        .iter()
        .map(|(name, ..)| *name)
        .chain(["placement-projects-project"])
    {
        assert_eq!(
            names.iter().filter(|held| **held == name).count(),
            1,
            "{name}"
        );
    }
    assert_eq!(BRING_SCENES.len(), STATES.len());
}

/// Every picture at every reference size: the review or the page it shows, what
/// it says and offers, its title in the window, and no write handed to any
/// computer.
#[test]
fn each_picture_draws_its_state_at_the_three_sizes() {
    let mut faults = Vec::new();
    for &(name, title, lines, offered) in STATES {
        for size in SIZES {
            let rt = picture(name, size);
            let at = format!("{name} at {}x{}", size.0, size.1);
            let s = &rt.state;
            let window = s.windows.first_id();
            let pane = visible(s, window).expect("the Projects pane");
            let view = super::super::bring::view(s, window, pane);
            let shown_title = view.as_ref().map(|view| view.title().to_owned());
            if shown_title.as_deref() != title {
                faults.push(format!("{at}: the review is {shown_title:?}"));
            }
            let drawn: Vec<_> = rt
                .elements()
                .into_iter()
                .filter(|e| !e.exiting && e.text.is_some())
                .collect();
            for line in lines {
                if !drawn.iter().any(|e| e.text.as_deref() == Some(*line)) {
                    faults.push(format!("{at}: {line:?} isn't drawn"));
                }
            }
            if let Some(title) = title {
                let whole = drawn.iter().any(|e| {
                    e.text.as_deref() == Some(title)
                        && e.visible[2] > 0.
                        && e.rect[0] >= 0.
                        && e.rect[0] + e.rect[2] <= size.0
                        && e.rect[1] >= 0.
                        && e.rect[1] + e.rect[3] <= size.1
                });
                if !whole {
                    faults.push(format!("{at}: the title {title:?} isn't in the window"));
                }
            }
            let keys = transfer_keys(s, window);
            for key in offered.iter() {
                if !keys.iter().any(|offers| offers == key) {
                    faults.push(format!("{at}: {key} isn't offered, only {keys:?}"));
                }
            }
            if Shown::peek(&s.data.project_files)
                .paired_out()
                .next()
                .is_some()
            {
                faults.push(format!("{at}: a write was handed to a computer"));
            }
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// A project held only on this computer, with no pair brought through
/// before, has nothing to bring files between: its page draws no "Bring
/// files…", offers none, and neither Tab nor Return reaches one.
/// phrasebook's page, in the same picture, has one that both reach.
#[test]
fn a_project_with_no_pair_of_folders_offers_no_bring_files() {
    for (project, has) in [("occi", false), (MC, true)] {
        let mut rt = picture("bring-entry", (1280., 800.));
        rt.update(|s, _| {
            let first = s.windows.first_id();
            pick_project_in(s, first, project);
        });
        settle(&mut rt, 4);
        let s = &rt.state;
        let window = s.windows.first_id();
        let pane = visible(s, window).expect("the Projects pane");
        let shown = super::super::actions::detail_project(s, window).map(|(_, shown)| shown);
        assert_eq!(shown.as_deref(), Some(project), "the page shown");
        let drawn = rt
            .elements()
            .iter()
            .any(|e| !e.exiting && e.key.as_deref() == Some(BRING));
        assert_eq!(drawn, has, "{project}: Bring files… drawn");
        let offered = transfer_keys(s, window);
        if has {
            assert!(offered.iter().any(|key| key == BRING), "{offered:?}");
        } else {
            assert!(offered.is_empty(), "{project}: {offered:?}");
        }
        let keyed = super::super::draw::action(s, window, pane, Some(BRING));
        assert_eq!(keyed.is_some(), has, "{project}: Return on Bring files…");
        // Tab from the pane steps through every control the page offers.
        rt.update(move |_, tx| crate::ui::focus(tx, crate::holder::pane_key(pane)));
        settle(&mut rt, 2);
        let mut reached = false;
        for _ in 0..40 {
            rt.key(KeyEvent {
                key: Key::Tab,
                mods: Mods::default(),
            });
            settle(&mut rt, 2);
            reached |= focused(&rt).as_deref() == Some(BRING);
        }
        assert_eq!(reached, has, "{project}: Tab reaches Bring files…");
    }
}

/// A window run without `--sample`, or with a connection, gets none of a
/// picture's computers, folders, saved pairs, review or writes, so nothing
/// made up shows while its own reads load or after they fail.
#[test]
fn a_live_window_gets_nothing_of_a_bring_picture() {
    for &(name, show) in BRING_SCENES {
        for sample_model in [false, true] {
            let mut s = App::with_config(crate::state::Options::default(), None, true);
            if sample_model {
                *s.model = alfonso_core::model::Model::sample(0);
            }
            let before = s.data.links.revision();
            show(&mut s);
            assert!(
                s.data.projects.registry.is_none(),
                "{name}: example projects"
            );
            assert!(s.data.project_computers.directory().is_none(), "{name}");
            assert_eq!(s.data.links.revision(), before, "{name}: changed links");
            let first = s.windows.first_id();
            assert!(
                s.windows.get(first).panes.projects.bring.is_none(),
                "{name}: example review"
            );
            let held = Shown::peek(&s.data.project_files);
            assert!(held.records.iter().next().is_none(), "{name}: a record");
            assert!(held.saved(STUDIO, MC).is_none(), "{name}: saved pairs");
        }
    }
}

// Two windows' reviews of one project. Every computer is a
// `fake::Recorder` that records what it was asked: this computer's engram
// stands behind the app's own connection, the workshop behind its link.
// The directory and this computer's list of projects are the recorded
// `project-computers-v1` and `projects-place-v1` replies, and engram's
// answers the recorded `engram-project-files-v1` samples, with this test's
// computers and folders put in. Nothing here reaches a real computer, runs
// a backup or copies a file.

const PLACE: &str = include_str!("../../../../fixtures/projects-place-v1/list.json");

/// The second window, which Rune doesn't draw: its presses are handled as
/// its own.
const B: &str = "b";
const WORKSHOP_PRINT: &str = "workshop-fingerprint";
/// The project both computers hold a folder of.
const FIELD: &str = "pj-field";
const HERE_FIELD: &str = "/Users/ada/field";
const WORKSHOP_FIELD: &str = r"D:\Work\field";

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

/// A list of projects in the recorded `projects-place-v1` shape: Field,
/// with its folder at `folder`, in the sample's workspace.
fn field_listing(folder: &str) -> Vec<u8> {
    let rows: Vec<Value> = serde_json::from_str(PLACE).unwrap();
    let mut reply = rows.into_iter().find(|row| row["case"] == "list").unwrap()["reply"].clone();
    let mut row = reply["result"]["projects"][0].clone();
    row["projectId"] = json!(FIELD);
    row["name"] = json!("Field");
    row["roots"] = json!([folder]);
    row["rootRecords"][0]["root"] = json!(folder);
    reply["result"]["projects"] = json!([row]);
    serde_json::to_vec(&reply).unwrap()
}

/// The workshop's `backup.computers` answer, from the recorded `computers`
/// sample's rows: its own row, then this computer's in the same account.
fn workshop_roster() -> Vec<u8> {
    sample_bytes("computers", |reply| {
        let rows = &mut reply["result"]["items"];
        rows[0]["machine"] = json!(WORKSHOP);
        rows[0]["computer"] = json!(WORKSHOP_BACKUP);
        rows[1]["machine"] = json!(STUDIO);
        rows[1]["computer"] = json!(STUDIO_BACKUP);
    })
}

/// The workshop: it lists its folder of Field, shares bringing files, and
/// answers a roster naming this computer, and a preview and a copy of its
/// backup 2 from the recorded samples.
fn workshop() -> Arc<Recorder> {
    let recorder = Recorder::new();
    recorder.reply(ProjectsEnumerate.name(), field_listing(WORKSHOP_FIELD));
    recorder.reply(ProjectFilesSources.name(), b"{\"result\": []}".to_vec());
    recorder.reply(BackupComputers.name(), workshop_roster());
    recorder.reply(ProjectFilesPreview.name(), sample_bytes("preview", |_| {}));
    recorder.reply(ProjectFilesBring.name(), sample_bytes("bring", |_| {}));
    recorder.offer(&SHARES);
    recorder
}

/// This computer's engram, behind the app's own connection.
fn here() -> Arc<Recorder> {
    let recorder = Recorder::new();
    recorder.reply(ProjectFilesSources.name(), b"{\"result\": []}".to_vec());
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

/// The request keys of the copies `computer` was asked to make, in order.
fn copy_keys(computer: &Recorder) -> Vec<Value> {
    computer
        .asked()
        .iter()
        .filter(|asked| asked.method == ProjectFilesBring.name())
        .map(|asked| asked.params["requestKey"].clone())
        .collect()
}

struct Window {
    rt: Runtime<App>,
    _link: LinkControl,
}

/// The Projects place connected, with this computer and the workshop each
/// holding a folder of Field, and Field's page open in the drawn window
/// and in window B, whose gate is as settled as the first's.
fn field(here: &Arc<Recorder>, workshop: &Arc<Recorder>) -> Window {
    let (live, link) = LinkControl::start();
    live.stand_in_here(here.conn("this-computer"));
    let rows: Vec<Value> = serde_json::from_str(COMPUTERS).unwrap();
    let directory = serde_json::to_vec(&rows[0]["reply"]).unwrap();
    let entries = [(WORKSHOP_PRINT, Some(WORKSHOP))];
    let links: Vec<(String, Option<Arc<dyn PairedLink>>)> =
        vec![(WORKSHOP_PRINT.to_owned(), Some(workshop.link()))];
    let list = field_listing(HERE_FIELD);
    let rt = window_starting((1400., 1000.), move |s| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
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
    let mut w = Window { rt, _link: link };
    w.rt.update(|s, tx| show_project_page(s, FIELD, tx));
    w.until("Bring files… in the first window", |rt| {
        transfer_keys(&rt.state, rt.state.windows.first_id())
            .iter()
            .any(|key| key == BRING)
    });
    w.rt.update(|s, _| {
        s.open_test_window(B);
        let b = s.windows.id_of(Some(B));
        pick_project_in(s, b, FIELD);
        *s.windows.get_mut(b).gate = Gate::settled(crate::gate::now(s));
    });
    w.until("Bring files… in window B", |rt| offers(rt, B, BRING));
    w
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
                "never saw {what}; the first window says {:?}, window B {:?}",
                said(&self.rt, None),
                said(&self.rt, Some(B))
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

    fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        settle(&mut self.rt, 2);
    }

    /// Tab to `control` in the drawn window and press Return on it.
    fn press(&mut self, control: &str) {
        for _ in 0..30 {
            if focused(&self.rt).as_deref() == Some(control) {
                self.key(Key::Enter);
                return;
            }
            self.key(Key::Tab);
        }
        panic!(
            "Tab never reached {control}; the keyboard is at {:?}",
            focused(&self.rt)
        );
    }

    /// Runs `act` as a handler of window B.
    fn in_b(&mut self, act: impl FnOnce(&mut App, &mut Tx)) {
        self.rt.set_window_key(Some(B));
        self.rt.update(act);
        self.rt.set_window_key(None);
    }

    /// Presses `control` in window B as it offers it now, as Return on it
    /// would; nothing when it doesn't.
    fn press_in_b(&mut self, control: &str) {
        let pressed = self.rt.state.windows.id_of(Some(B));
        let control = transfer_control(&self.rt.state, pressed, control);
        if let Some(control) = control {
            self.in_b(|s, tx| press_transfer(s, control, tx));
        }
    }
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.focused && !element.exiting)
        .and_then(|element| element.key)
}

/// The window keyed `key`, the drawn one for `None`.
fn which(rt: &Runtime<App>, key: Option<&str>) -> WindowId {
    rt.state.windows.id_of(key)
}

/// The review the window keyed `key` shows now, as it lays it out.
fn shown_view(rt: &Runtime<App>, key: Option<&str>) -> Option<super::super::bring::View> {
    let s = &rt.state;
    let window = which(rt, key);
    super::super::bring::view(s, window, visible(s, window)?)
}

/// Every line the review in the window keyed `key` says; none without one.
fn said(rt: &Runtime<App>, key: Option<&str>) -> Vec<String> {
    shown_view(rt, key)
        .map(|view| view.said())
        .unwrap_or_default()
}

fn title(rt: &Runtime<App>, key: Option<&str>) -> Option<String> {
    shown_view(rt, key).map(|view| view.title().to_owned())
}

/// Whether the window keyed `key` offers the control `control` now.
fn offers(rt: &Runtime<App>, key: &str, control: &str) -> bool {
    transfer_keys(&rt.state, which(rt, Some(key)))
        .iter()
        .any(|offered| offered == control)
}

/// The id of the review open in the window keyed `key`.
fn review_id(rt: &Runtime<App>, key: Option<&str>) -> Option<u64> {
    bring_review(&rt.state, which(rt, key)).map(|(review, _)| review.id())
}

/// What the drawn window's review is: its id, its lines and the controls
/// the window offers.
fn snapshot(rt: &Runtime<App>) -> (Option<u64>, Vec<String>, Vec<String>) {
    (
        review_id(rt, None),
        said(rt, None),
        transfer_keys(&rt.state, rt.state.windows.first_id()),
    )
}

/// Opens the review "Bring files…" offers first in the drawn window, this
/// computer's folder into the workshop's, and previews the latest backup.
fn preview_in_first(w: &mut Window) {
    w.press(BRING);
    w.until("the backup offered", |rt| {
        transfer_keys(&rt.state, rt.state.windows.first_id())
            .iter()
            .any(|key| key == BACKUP)
    });
    w.press(PREVIEW_LATEST);
    w.until("the preview", |rt| {
        title(rt, None).as_deref() == Some("Review files")
    });
}

#[test]
fn a_review_in_each_window_stands_on_its_own() {
    let (here, workshop) = (here(), workshop());
    let mut w = field(&here, &workshop);
    preview_in_first(&mut w);
    let first = snapshot(&w.rt);
    // Window B opens its own review of the same folders: the first
    // window's review, its lines and its presses stay as they were.
    w.press_in_b(BRING);
    w.until("window B's own review", |rt| {
        title(rt, Some(B)).as_deref() == Some("Bring files") && offers(rt, B, BACKUP)
    });
    assert_ne!(review_id(&w.rt, Some(B)), first.0, "a review of its own");
    w.idle();
    assert_eq!(snapshot(&w.rt), first, "the first window's review moved");
    assert!(
        !offers(&w.rt, B, SEND),
        "window B has no preview of its own yet"
    );
    // Closing window B's review leaves the first window's.
    w.press_in_b(CLOSE);
    w.until("window B's review closed", |rt| {
        review_id(rt, Some(B)).is_none()
    });
    w.idle();
    assert_eq!(snapshot(&w.rt), first);
    // The first window's Back starts its review again; window B, with
    // none open, opens none.
    w.press(BACK);
    w.until("the first window's review again", |rt| {
        title(rt, None).as_deref() == Some("Bring files") && review_id(rt, None) != first.0
    });
    w.idle();
    assert!(review_id(&w.rt, Some(B)).is_none());
    assert_eq!(asked(&workshop, ProjectFilesBring), 0, "nothing was copied");
}

/// This desktop's pairing with the workshop, as Connected Devices there
/// reports it, in the shape of the recorded pairing facts.
fn workshop_pairing() -> PairingFacts {
    PairingFacts {
        computer: "01".repeat(32),
        device_fingerprint: "34a31a0d016fad9b86b70ba95f4b21b7".into(),
        pairing_id: "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:0".into(),
    }
}

#[test]
fn a_lost_copy_is_one_record_both_windows_reach_and_only_its_current_attempt_acts() {
    let (here, workshop) = (here(), workshop());
    // The copy's answer can't be read: it may have been made.
    workshop.replace_reply_when(ProjectFilesBring.name(), json!({}), b"{}");
    let mut w = field(&here, &workshop);
    // The workshop's pairing id, read over its current link, so the lost
    // copy can be tried again.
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
    preview_in_first(&mut w);
    w.press(SEND);
    w.until("the lost copy in the first window", |rt| {
        title(rt, None).as_deref() == Some("No reply from Workshop")
            && transfer_keys(&rt.state, rt.state.windows.first_id())
                .iter()
                .any(|key| key == TRY_AGAIN)
    });
    // Window B opens a review of the same folder: it reaches the same
    // record, by its own computers, path and point, and can't copy anew.
    let before_b = asked(&workshop, BackupComputers);
    let selection = workshop.pause_reply(BackupComputers.name());
    w.press_in_b(BRING);
    w.until("the lost copy in window B", |rt| {
        title(rt, Some(B)).as_deref() == Some("No reply from Workshop")
            && offers(rt, B, TRY_AGAIN)
            && offers(rt, B, EXIT)
    });
    assert!(said(&w.rt, Some(B)).iter().any(|line| line == HERE_FIELD));
    assert!(!offers(&w.rt, B, SEND));
    let b = which(&w.rt, Some(B));
    // The lost record is shared immediately. Opening B also schedules its
    // own selection read on the connection thread. Count it separately from
    // the fresh roster that the first window's retry must request.
    assert!(
        bring_review(&w.rt.state, b)
            .unwrap()
            .0
            .selection()
            .is_none()
    );
    w.until("window B's selection read", |_| {
        asked(&workshop, BackupComputers) == before_b + 1
    });
    selection.send(()).expect("window B still needs its roster");
    w.until("window B's selection confirmed", |rt| {
        bring_review(&rt.state, b).is_some_and(|(review, _)| review.backup_ready())
    });
    let (stale_again, stale_exit) = (
        transfer_control(&w.rt.state, b, TRY_AGAIN).expect("B's Try again"),
        transfer_control(&w.rt.state, b, EXIT).expect("B's Close"),
    );
    // The first window tries again; its copy is held at the workshop.
    workshop.replace_reply_when(
        ProjectFilesBring.name(),
        json!({}),
        &sample_bytes("bring", |_| {}),
    );
    let resume = workshop.pause_reply(ProjectFilesBring.name());
    let before = asked(&workshop, BackupComputers);
    assert_eq!(before, before_b + 1, "opening B reads its roster once");
    w.press(TRY_AGAIN);
    w.until("the copy asked again", |_| {
        asked(&workshop, ProjectFilesBring) == 2
    });
    let rosters = asked(&workshop, BackupComputers);
    assert_eq!(rosters - before, 1, "Try again reads the roster once first");
    // Window B's Try again and Close, drawn for the earlier attempt, send
    // nothing and let nothing go.
    w.in_b(|s, tx| press_transfer(s, stale_again, tx));
    w.in_b(|s, tx| press_transfer(s, stale_exit, tx));
    w.idle();
    assert_eq!(asked(&workshop, ProjectFilesBring), 2);
    assert_eq!(asked(&workshop, BackupComputers), rosters);
    let held = Shown::peek(&w.rt.state.data.project_files);
    let record = held.records.iter().next().expect("the copy is still held");
    assert_eq!(record.attempt().number, 2);
    assert_eq!(record.state(), transfer::State::Out);
    // The same key went with both attempts.
    let keys = copy_keys(&workshop);
    assert_eq!(keys.len(), 2);
    assert_eq!(keys[0], keys[1]);
    assert!(keys[0].as_str().is_some_and(|key| !key.is_empty()));
    // The copy comes back: only the first window, which pressed it, shows
    // what it brought; window B sees only the folder free again.
    let _ = resume.send(());
    w.until("the result in the first window", |rt| {
        title(rt, None).as_deref() == Some("Files brought to Workshop")
    });
    w.until("the record let go", |rt| {
        Shown::peek(&rt.state.data.project_files)
            .records
            .iter()
            .next()
            .is_none()
    });
    let other = said(&w.rt, Some(B));
    assert_ne!(
        title(&w.rt, Some(B)).as_deref(),
        Some("No reply from Workshop")
    );
    assert!(
        other
            .iter()
            .all(|line| !line.contains("brought") && !line.starts_with("Added")),
        "{other:?}"
    );
    assert_eq!(asked(&workshop, ProjectFilesBring), 2, "nothing sent again");
    assert!(watch.is_some());
}
