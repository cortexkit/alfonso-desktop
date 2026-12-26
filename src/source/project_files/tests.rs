//! Bringing a project's files between computers, the way the window does
//! it, with every computer a `fake::Recorder` that records what it was
//! asked: this computer's engram stands behind the app's own connection,
//! and each paired computer behind its link. This computer's directory and
//! list of projects are answered from the recorded `project-computers-v1`
//! and `projects-place-v1` replies, and engram's from the recorded
//! `engram-project-files-v1` samples, or from frames built from their
//! shapes where a test needs other computers, folders or points; each such
//! frame says which sample it was built from. Nothing here reaches a real
//! computer, runs a backup or copies a file.
//!
//! The tests drive the Bring files review without pinned positions: they press its
//! controls as Return on a focused one does, each is taken from the list of
//! controls the window offers at that moment.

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
use rune::Runtime;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::{Held, Session, SourcesRead};
use crate::panes::projects::{
    TransferControl, bring_review, pick_project_in, press_transfer, show_project_page,
    transfer_control, transfer_keys,
};
use crate::screen_tests::window_starting;
use crate::shown::Shown;
use crate::source::connection::testing::LinkControl;
use crate::source::reach::fake::{Asked, Recorder};
use crate::state::App;

const DIRECTORY: &str = include_str!("../../../fixtures/project-computers-v1/fleet-v1.1.json");
const PLACE: &str = include_str!("../../../fixtures/projects-place-v1/list.json");
const ENGRAM: &str = include_str!("../../../fixtures/engram-project-files-v1/replies.json");

/// This computer, as the recorded directory names it.
const HERE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
/// The paired computer the recorded directory names beside this one.
const WORKSHOP: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const WORKSHOP_PRINT: &str = "workshop-fingerprint";
/// A second paired computer, which the recorded directory doesn't name.
const SHED: &str = "cccccccccccccccccccccccccccccccc";
const SHED_PRINT: &str = "shed-fingerprint";
/// Each computer's backup id in its account.
const HERE_BACKUP: &str = "00000000000000000000000000000001";
const WORKSHOP_BACKUP: &str = "00000000000000000000000000000002";
const SHED_BACKUP: &str = "00000000000000000000000000000003";

/// The project both this computer and the workshop hold a folder of.
const FIELD: &str = "pj-field";
const HERE_FIELD: &str = "/Users/ada/field";
const WORKSHOP_FIELD: &str = "D:\\Work\\field";

/// Everything a paired computer shares for bringing files, beside its list
/// of projects.
const SHARES: [Op; 6] = [
    ProjectsEnumerate,
    BackupComputers,
    ProjectFilesSources,
    ProjectFilesPreview,
    BackupProjectRun,
    ProjectFilesBring,
];

/// The recorded engram sample `name`'s reply, as it came.
fn sample(name: &str) -> Value {
    let set: Value = serde_json::from_str(ENGRAM).unwrap();
    set["samples"][name]["reply"].clone()
}

fn to_bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

/// A list of projects in the recorded `projects-place-v1` shape: each of
/// `projects` (id, name, folder or none) in the sample's workspace.
fn listing(projects: &[(&str, &str, Option<&str>)]) -> Value {
    let rows: Vec<Value> = serde_json::from_str(PLACE).unwrap();
    let mut reply = rows.into_iter().find(|row| row["case"] == "list").unwrap()["reply"].clone();
    let template = reply["result"]["projects"][0].clone();
    let projects: Vec<Value> = projects
        .iter()
        .map(|(id, name, folder)| {
            let mut row = template.clone();
            row["projectId"] = json!(id);
            row["name"] = json!(name);
            match folder {
                Some(folder) => {
                    row["roots"] = json!([folder]);
                    row["rootRecords"][0]["root"] = json!(folder);
                }
                None => {
                    row["roots"] = json!([]);
                    row["rootRecords"] = json!([]);
                }
            }
            row
        })
        .collect();
    reply["result"]["projects"] = json!(projects);
    reply
}

/// The recorded directory, with `extra` (project, machine) rows added for
/// a test's own projects and computers, built in the recorded shape.
fn directory(extra: &[(&str, &str)]) -> Vec<u8> {
    let rows: Vec<Value> = serde_json::from_str(DIRECTORY).unwrap();
    let mut reply = rows[0]["reply"].clone();
    for (project, machine) in extra {
        let projects = reply["result"]["projects"].as_array_mut().unwrap();
        let computer = json!({"machine": machine, "rootKeys": [], "unkeyed": true});
        match projects.iter_mut().find(|row| row["projectId"] == *project) {
            Some(row) => row["computers"].as_array_mut().unwrap().push(computer),
            None => projects.push(json!({"projectId": project, "computers": [computer]})),
        }
    }
    to_bytes(&reply)
}

/// A destination's `backup.computers` answer, built from the recorded
/// `computers` sample's rows: the destination's own row, then each of
/// `others` (machine, backup id) in the same account.
fn roster(own: (&str, &str), others: &[(&str, &str)]) -> Vec<u8> {
    let mut reply = sample("computers");
    let items = reply["result"]["items"].as_array().unwrap().clone();
    let mut rows = Vec::new();
    let mut row = items[0].clone();
    row["machine"] = json!(own.0);
    row["computer"] = json!(own.1);
    rows.push(row);
    for (machine, id) in others {
        let mut row = items[1].clone();
        row["machine"] = json!(machine);
        row["computer"] = json!(id);
        rows.push(row);
    }
    reply["result"]["items"] = json!(rows);
    to_bytes(&reply)
}

/// The recorded `project-run` sample, as a backup of `folder` on the
/// computer with backup id `id` that published point `generation`.
fn ran(id: &str, folder: &str, generation: u64) -> Vec<u8> {
    let mut reply = sample("project-run");
    reply["result"]["computer"]["id"] = json!(id);
    reply["result"]["folders"][0]["path"] = json!(folder);
    reply["result"]["generation"] = json!(generation);
    to_bytes(&reply)
}

/// The recorded `preview` or `bring` sample `name`, of point `generation`.
fn of_point(name: &str, generation: u64) -> Vec<u8> {
    let mut reply = sample(name);
    reply["result"]["generation"] = json!(generation);
    to_bytes(&reply)
}

/// A paired computer that lists `listing` and shares bringing files.
fn paired(listing: &Value) -> Arc<Recorder> {
    let recorder = Recorder::new();
    recorder.reply(ProjectsEnumerate.name(), to_bytes(listing));
    recorder.reply(ProjectFilesSources.name(), to_bytes(&json!({"result": []})));
    recorder.offer(&SHARES);
    recorder
}

/// This computer's engram, behind the app's own connection.
fn here() -> Arc<Recorder> {
    let recorder = Recorder::new();
    recorder.reply(ProjectFilesSources.name(), to_bytes(&json!({"result": []})));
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

/// What `computer` was asked of `op`, in order.
fn asks(computer: &Recorder, op: Op) -> Vec<Asked> {
    computer
        .asked()
        .into_iter()
        .filter(|asked| asked.method == op.name())
        .collect()
}

/// How many times `computer` was asked `op` about `project`.
fn asked_of(computer: &Recorder, op: Op, project: &str) -> usize {
    asks(computer, op)
        .iter()
        .filter(|asked| asked.params["projectId"] == project)
        .count()
}

struct Window {
    rt: Runtime<App>,
    _link: LinkControl,
}

/// One paired computer of the account's inventory: its fingerprint, box
/// id, and link.
struct Pairing<'a>(&'a str, &'a str, &'a Arc<Recorder>);

/// The Projects place connected, with this computer listing `projects`,
/// the directory naming `extra` besides its recorded rows, and the paired
/// inventory `pairings`.
fn place(
    here: &Arc<Recorder>,
    projects: Value,
    extra: &[(&str, &str)],
    pairings: &[Pairing<'_>],
) -> Window {
    let (live, link) = LinkControl::start();
    live.stand_in_here(here.conn("this-computer"));
    let directory = directory(extra);
    let entries: Vec<(&str, Option<&str>)> = pairings
        .iter()
        .map(|pairing| (pairing.0, Some(pairing.1)))
        .collect();
    let links: Vec<(String, Option<Arc<dyn PairedLink>>)> = pairings
        .iter()
        .map(|pairing| (pairing.0.to_owned(), Some(pairing.2.link())))
        .collect();
    let devices: Vec<Device> = pairings
        .iter()
        .map(|pairing| Device {
            fingerprint: pairing.0.into(),
            name: Some(pairing.0.into()),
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
        })
        .collect();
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
            devices,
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
    /// Draws frames until `ready` holds, for at most ten seconds: a paired
    /// computer's reads run on the connection's own threads.
    fn until(&mut self, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            self.rt.frame(0.);
            if ready(&self.rt) {
                return;
            }
            assert!(Instant::now() < deadline, "never saw {what}");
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

    fn show(&mut self, project: &str) {
        self.rt.update(|s, tx| show_project_page(s, project, tx));
    }

    fn keys(&self) -> Vec<String> {
        transfer_keys(&self.rt.state, self.rt.state.windows.first_id())
    }

    /// The control keyed `key` as the window offers it now.
    fn control(&self, key: &str) -> TransferControl {
        let s = &self.rt.state;
        transfer_control(s, s.windows.first_id(), key)
            .unwrap_or_else(|| panic!("no control {key} among {:?}", self.keys()))
    }

    fn press(&mut self, control: TransferControl) {
        self.rt.update(|s, tx| press_transfer(s, control, tx));
    }

    fn press_key(&mut self, key: &str) {
        let control = self.control(key);
        self.press(control);
    }

    fn offers(&self, key: &str) -> bool {
        self.keys().iter().any(|offered| offered == key)
    }

    /// Waits until the window offers the control keyed `key`.
    fn until_offered(&mut self, key: &str) {
        self.until(key, |rt| {
            transfer_keys(&rt.state, rt.state.windows.first_id())
                .iter()
                .any(|offered| offered == key)
        });
    }

    fn records(&self) -> usize {
        Shown::peek(&self.rt.state.data.project_files)
            .records
            .iter()
            .count()
    }
}

const BRING: &str = "projects-button-bring";
const BACKUP: &str = "projects-button-bring-backup";
const PREVIEW: &str = "projects-button-bring-preview";
const PREVIEW_LATEST: &str = "projects-button-bring-preview-latest";
const SEND: &str = "projects-button-bring-send";
const CLOSE: &str = "projects-button-bring-close";
const EXIT: &str = "projects-button-bring-exit";

/// The window with this computer and the workshop each holding a folder of
/// `pj-field`, and the shed, which holds none, paired too.
fn field_place(here: &Arc<Recorder>, workshop: &Arc<Recorder>, shed: &Arc<Recorder>) -> Window {
    place(
        here,
        listing(&[(FIELD, "Field", Some(HERE_FIELD))]),
        &[],
        &[
            Pairing(WORKSHOP_PRINT, WORKSHOP, workshop),
            Pairing(SHED_PRINT, SHED, shed),
        ],
    )
}

/// The workshop's own list, with its folder of `pj-field`.
fn workshop_listing() -> Value {
    listing(&[(FIELD, "Field", Some(WORKSHOP_FIELD))])
}

/// The workshop, answering a roster that names this computer as the source
/// beside itself, a preview and a copy of point `generation`.
fn workshop_at(generation: u64) -> Arc<Recorder> {
    let workshop = paired(&workshop_listing());
    workshop.reply(
        BackupComputers.name(),
        roster((WORKSHOP, WORKSHOP_BACKUP), &[(HERE, HERE_BACKUP)]),
    );
    workshop.reply(ProjectFilesPreview.name(), of_point("preview", generation));
    workshop.reply(ProjectFilesBring.name(), of_point("bring", generation));
    workshop
}

/// Opens `pj-field`'s page and waits until both computers holding a folder
/// of it answered their saved pairs and the window kept both answers, so
/// the Bring files entry is offered and anything later is measured against
/// pairs already held.
fn open_field(w: &mut Window, here: &Arc<Recorder>, workshop: &Arc<Recorder>) {
    w.show(FIELD);
    let (here, workshop) = (here.clone(), workshop.clone());
    w.until("both saved pairs read and kept", move |rt| {
        let kept = |machine: &str| {
            Shown::peek(&rt.state.data.project_files)
                .saved(machine, FIELD)
                .and_then(super::Saved::pairs)
                .is_some()
        };
        here.answered(ProjectFilesSources.name()) == 1
            && workshop.answered(ProjectFilesSources.name()) == 1
            && kept(HERE)
            && kept(WORKSHOP)
            && transfer_keys(&rt.state, rt.state.windows.first_id())
                .iter()
                .any(|key| key == BRING)
    });
}

/// Opens the review of this computer's folder into the workshop's, which
/// the entry offers first, and waits for its roster.
fn open_review(w: &mut Window) {
    w.press_key(BRING);
    w.until_offered(BACKUP);
}

/// The window's review's preview point, once it has one.
fn previewed(rt: &Runtime<App>) -> Option<u64> {
    bring_review(&rt.state, rt.state.windows.first_id())
        .and_then(|(review, _)| review.preview().map(|preview| preview.generation()))
}

#[test]
fn saved_pairs_are_read_once_per_showing_from_each_receiver_only() {
    let here = here();
    let workshop = paired(&workshop_listing());
    // The shed lists another project only: it receives nothing of Field.
    let shed = paired(&listing(&[("pj-other", "Other", Some("/srv/other"))]));
    let mut w = place(
        &here,
        listing(&[
            (FIELD, "Field", Some(HERE_FIELD)),
            ("pj-plain", "Plain", Some("/Users/ada/plain")),
        ]),
        &[],
        &[
            Pairing(WORKSHOP_PRINT, WORKSHOP, &workshop),
            Pairing(SHED_PRINT, SHED, &shed),
        ],
    );
    w.idle();
    // Drawing the list reads no saved pairs.
    assert_eq!(asked(&here, ProjectFilesSources), 0);
    assert_eq!(asked(&workshop, ProjectFilesSources), 0);
    open_field(&mut w, &here, &workshop);
    w.idle();
    assert_eq!(asked_of(&here, ProjectFilesSources, FIELD), 1);
    assert_eq!(asked_of(&workshop, ProjectFilesSources, FIELD), 1);
    assert_eq!(
        asked(&shed, ProjectFilesSources),
        0,
        "no folder of it there"
    );
    assert_eq!(
        asks(&workshop, ProjectFilesSources)[0].params,
        json!({"projectId": FIELD})
    );
    // Frames of the same showing read nothing more.
    w.idle();
    assert_eq!(asked_of(&here, ProjectFilesSources, FIELD), 1);
    assert_eq!(asked_of(&workshop, ProjectFilesSources, FIELD), 1);
    // Another project's page reads only what holds that project: here.
    w.show("pj-plain");
    w.until("the other page's read", |_| {
        here.answered(ProjectFilesSources.name()) == 2
    });
    // Showing Field's page again reads each of its receivers once more.
    w.show(FIELD);
    w.until("the second showing's reads", |_| {
        here.answered(ProjectFilesSources.name()) == 3
            && workshop.answered(ProjectFilesSources.name()) == 2
    });
    w.idle();
    assert_eq!(asked_of(&here, ProjectFilesSources, FIELD), 2);
    assert_eq!(asked_of(&here, ProjectFilesSources, "pj-plain"), 1);
    assert_eq!(asked_of(&workshop, ProjectFilesSources, FIELD), 2);
    assert_eq!(asked(&workshop, ProjectFilesSources), 2);
    // Another place in the window's place, then the page again: once more.
    w.rt.update(|s, _| s.show_view_keyed("Computers"));
    w.idle();
    assert_eq!(asked_of(&workshop, ProjectFilesSources, FIELD), 2);
    w.rt.update(|s, _| s.show_view_keyed(alfonso_core::panes::projects::TITLE));
    w.until("the reads on coming back", |_| {
        workshop.answered(ProjectFilesSources.name()) == 3
    });
    w.idle();
    assert_eq!(asked_of(&here, ProjectFilesSources, FIELD), 3);
    assert_eq!(asked_of(&workshop, ProjectFilesSources, FIELD), 3);
    assert_eq!(asked(&shed, ProjectFilesSources), 0);
    // Reading touched nothing else on any computer.
    for computer in [&here, &workshop, &shed] {
        assert!(computer.asked().iter().all(|asked| !asked.write));
    }
}

#[test]
fn this_computer_is_not_read_when_only_paired_computers_hold_the_project() {
    let here = here();
    let workshop = paired(&listing(&[("pj-away", "Away", Some(WORKSHOP_FIELD))]));
    let shed = paired(&listing(&[("pj-away", "Away", Some("/srv/away"))]));
    let mut w = place(
        &here,
        // The project is in this computer's list with no folder here.
        listing(&[("pj-away", "Away", None)]),
        &[("pj-away", WORKSHOP), ("pj-away", SHED)],
        &[
            Pairing(WORKSHOP_PRINT, WORKSHOP, &workshop),
            Pairing(SHED_PRINT, SHED, &shed),
        ],
    );
    w.show("pj-away");
    w.until("both paired computers read", |_| {
        workshop.answered(ProjectFilesSources.name()) == 1
            && shed.answered(ProjectFilesSources.name()) == 1
    });
    w.idle();
    assert_eq!(asked(&here, ProjectFilesSources), 0);
    assert_eq!(asked(&workshop, ProjectFilesSources), 1);
    assert_eq!(asked(&shed, ProjectFilesSources), 1);
}

#[test]
fn a_new_session_refreshes_saved_pairs_even_when_the_link_and_offers_match() {
    let here = here();
    let workshop = workshop_at(2);
    let shed = paired(&listing(&[]));
    let mut w = field_place(&here, &workshop, &shed);
    open_field(&mut w, &here, &workshop);
    let old =
        w.rt.state
            .data
            .computer_bindings
            .get(WORKSHOP_PRINT)
            .unwrap()
            .number;
    workshop.replace_session();
    w.until("new project list", |_| {
        workshop.answered(ProjectsEnumerate.name()) == 2
    });
    w.until_offered(BRING);
    assert_eq!(
        w.rt.state
            .data
            .computer_bindings
            .get(WORKSHOP_PRINT)
            .unwrap()
            .number,
        old
    );
    w.idle();
    assert_eq!(
        asked(&workshop, ProjectFilesSources),
        2,
        "the replacement session needs its own saved pairs"
    );
    assert_eq!(asked(&here, ProjectFilesSources), 1);
}

/// The pairs a read gave stand while they are read again and when that
/// fails. Only a computer whose pairs were never read says that they can't be.
#[test]
fn saved_pairs_stand_when_reading_them_again_fails() {
    let mut held = Held::default();
    let mut answer = |number, result| {
        let latest = SourcesRead {
            number,
            session: Session {
                link: None,
                account: true,
            },
            asked: number,
        };
        let saved = held
            .saved
            .entry((WORKSHOP.to_owned(), FIELD.to_owned()))
            .or_default();
        (saved.latest, saved.out) = (Some(latest), true);
        assert!(held.sources_answered((WORKSHOP, FIELD), number, result, true));
        held.saved(WORKSHOP, FIELD).unwrap().clone()
    };
    let unread = || Err(CallError::NotSent("no reply".into()));
    let first = answer(1, unread());
    assert!(first.failed().is_some() && first.pairs().is_none());
    let read = answer(2, Ok(to_bytes(&sample("sources"))));
    assert!(!read.pairs().unwrap().is_empty());
    let after = answer(3, unread());
    assert_eq!(after.pairs(), read.pairs());
    assert_eq!(after.failed(), None);
}

#[test]
fn a_reopened_project_does_not_depend_on_the_previous_visits_unfinished_read() {
    let here = here();
    let workshop = workshop_at(2);
    let shed = paired(&listing(&[]));
    let pause = workshop.pause_reply(ProjectFilesSources.name());
    workshop.replace_reply_when(ProjectFilesSources.name(), json!({}), b"{}");
    let mut w = field_place(&here, &workshop, &shed);
    w.show(FIELD);
    w.until("old sources request", |_| {
        asked(&workshop, ProjectFilesSources) == 1 && here.answered(ProjectFilesSources.name()) == 1
    });
    w.rt.update(|s, _| s.show_view_keyed("Computers"));
    w.idle();
    workshop.replace_reply_when(ProjectFilesSources.name(), json!({}), br#"{"result":[]}"#);
    w.rt.update(|s, _| s.show_view_keyed(alfonso_core::panes::projects::TITLE));
    w.until("new local saved pairs read", |_| {
        here.answered(ProjectFilesSources.name()) == 2
    });
    w.idle();
    let at_return = asked(&workshop, ProjectFilesSources);
    let _ = pause.send(());
    w.idle();
    assert_eq!(
        at_return, 2,
        "reopening did not ask for current saved pairs"
    );
    let saved = Shown::peek(&w.rt.state.data.project_files)
        .saved(WORKSHOP, FIELD)
        .unwrap();
    assert!(
        saved.pairs().is_some_and(<[_]>::is_empty) && !saved.out(),
        "the late failure won: {saved:?}"
    );
    assert_eq!(asked(&workshop, ProjectFilesSources), 2);
}

#[test]
fn leaving_before_the_copy_handoff_sends_nothing_even_if_the_last_check_is_already_queued() {
    let here = here();
    let workshop = workshop_at(2);
    let shed = paired(&listing(&[]));
    let mut w = field_place(&here, &workshop, &shed);
    open_field(&mut w, &here, &workshop);
    open_review(&mut w);
    w.press_key(PREVIEW_LATEST);
    w.until("the preview", |rt| previewed(rt) == Some(2));
    let send = w.control(SEND);
    w.rt.update(|s, tx| {
        press_transfer(s, send, tx);
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            s.live
                .as_ref()
                .unwrap()
                .take(&mut s.data, &mut s.chat_files);
            if Shown::peek(&s.data.project_files)
                .events
                .iter()
                .any(|e| matches!(e, super::Event::MaySend(..)))
            {
                break;
            }
            assert!(Instant::now() < deadline, "no last check");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(asked(&workshop, ProjectFilesBring), 0);
        s.show_view_keyed("Computers");
    });
    w.until("retired attempt", |rt| {
        Shown::peek(&rt.state.data.project_files)
            .records
            .iter()
            .next()
            .is_none()
    });
    assert_eq!(
        asked(&workshop, ProjectFilesBring),
        0,
        "a copy left after changing the page"
    );
}

#[test]
fn a_closed_review_cannot_start_preview_when_its_roster_arrives() {
    let here = here();
    let workshop = workshop_at(2);
    let shed = paired(&listing(&[]));
    let mut w = field_place(&here, &workshop, &shed);
    open_field(&mut w, &here, &workshop);
    open_review(&mut w);
    let pause = workshop.pause_reply(BackupComputers.name());
    w.press_key(PREVIEW_LATEST);
    w.until("the pending roster", |_| {
        asked(&workshop, BackupComputers) == 2
    });
    w.press_key(CLOSE);
    open_review(&mut w);
    let _ = pause.send(());
    w.idle();
    assert_eq!(asked(&workshop, ProjectFilesPreview), 0);
    w.press_key(PREVIEW_LATEST);
    w.until("the new preview", |rt| previewed(rt) == Some(2));
    assert_eq!(asked(&workshop, ProjectFilesPreview), 1);
    assert_eq!(asked(&workshop, ProjectFilesBring), 0);
}

#[test]
fn a_copy_queued_at_the_transport_cannot_leave_after_its_project_was_withdrawn() {
    let here = here();
    let workshop = workshop_at(2);
    let shed = paired(&listing(&[]));
    let mut w = field_place(&here, &workshop, &shed);
    open_field(&mut w, &here, &workshop);
    open_review(&mut w);
    w.press_key(PREVIEW_LATEST);
    w.until("the preview", |rt| previewed(rt) == Some(2));
    workshop.hold_changes();
    w.press_key(SEND);
    w.until("the copy waiting to go out", |_| {
        workshop.changes_waiting() == 1
    });
    assert_eq!(asked(&workshop, ProjectFilesBring), 0);
    let remaining: Vec<Op> = SHARES
        .iter()
        .copied()
        .filter(|op| *op != ProjectsEnumerate)
        .collect();
    workshop.offer(&remaining);
    w.until("the project withdrawal seen", |rt| {
        crate::source::project_computers::offer_now(
            &rt.state.data,
            WORKSHOP_PRINT,
            ProjectsEnumerate,
        ) == alfonso_core::panes::details_dialog::remote_actions::Offer::Absent
    });
    workshop.release_changes();
    w.until("the held write settled", |rt| {
        Shown::peek(&rt.state.data.project_files)
            .records
            .iter()
            .next()
            .is_none()
    });
    assert_eq!(
        asked(&workshop, ProjectFilesBring),
        0,
        "a copy left after the folder listing was withdrawn"
    );
}

#[test]
fn a_backup_and_a_copy_each_go_once_through_their_own_send() {
    let here = here();
    here.reply(BackupProjectRun.name(), ran(HERE_BACKUP, HERE_FIELD, 7));
    let workshop = workshop_at(7);
    let shed = paired(&listing(&[]));
    let mut w = field_place(&here, &workshop, &shed);
    open_field(&mut w, &here, &workshop);
    crate::gate::take_authorized();
    open_review(&mut w);
    // The roster is read from the destination, over its link.
    assert_eq!(asked(&workshop, BackupComputers), 1);
    assert_eq!(asked(&here, BackupComputers), 0);
    w.press_key(BACKUP);
    w.until("the backup's point pinned", |rt| {
        bring_review(&rt.state, rt.state.windows.first_id())
            .is_some_and(|(review, _)| review.pin() == Some(7))
    });
    let runs = asks(&here, BackupProjectRun);
    assert_eq!(runs.len(), 1, "one backup, on the source");
    assert_eq!(runs[0].params["projectId"], FIELD);
    let key = runs[0].params["requestKey"].as_str().unwrap().to_owned();
    assert!(!key.is_empty());
    assert_eq!(asked(&workshop, BackupProjectRun), 0);
    // The pinned preview reads its own roster first, then names the point.
    w.press_key(PREVIEW);
    w.until("the pinned preview", |rt| previewed(rt) == Some(7));
    assert_eq!(asked(&workshop, BackupComputers), 2);
    let previews = asks(&workshop, ProjectFilesPreview);
    assert_eq!(previews.len(), 1);
    assert_eq!(
        previews[0].params,
        json!({
            "projectId": FIELD,
            "from": {"computer": HERE_BACKUP, "path": HERE_FIELD},
            "targetRoot": WORKSHOP_FIELD,
            "generation": 7,
        })
    );
    assert!(previews.iter().all(|asked| !asked.write));
    w.press_key(SEND);
    w.until("the copy answered", |rt| {
        bring_review(&rt.state, rt.state.windows.first_id())
            .is_some_and(|(_, ended)| ended.is_some())
            && Shown::peek(&rt.state.data.project_files)
                .records
                .iter()
                .next()
                .is_none()
    });
    let brings = asks(&workshop, ProjectFilesBring);
    assert_eq!(brings.len(), 1, "one copy, on the destination");
    assert!(
        brings[0].write,
        "sent as a change, through the link's catalog"
    );
    assert_eq!(brings[0].params["generation"], 7);
    assert_eq!(brings[0].params["from"]["computer"], HERE_BACKUP);
    assert_ne!(
        brings[0].params["requestKey"],
        json!(key),
        "a key of its own"
    );
    assert_eq!(asked(&here, ProjectFilesBring), 0);
    let authorized: Vec<&str> = crate::gate::take_authorized()
        .iter()
        .map(|operation| operation.kind)
        .collect();
    assert_eq!(
        authorized,
        [BackupProjectRun.name(), ProjectFilesBring.name()]
    );
    // Each write was let go once it settled, and the destination's saved
    // pairs were read again after each: after the showing's read, once
    // after the backup and once after the copy.
    w.until("the saved pairs read again", |_| {
        workshop.answered(ProjectFilesSources.name()) == 3
    });
    // Nothing is sent again by itself.
    w.idle();
    assert_eq!(asked(&workshop, ProjectFilesSources), 3);
    assert_eq!(asked(&here, BackupProjectRun), 1);
    assert_eq!(asked(&workshop, ProjectFilesBring), 1);
}

#[test]
fn each_preview_press_reads_a_fresh_roster_before_its_preview() {
    let here = here();
    let workshop = workshop_at(2);
    let shed = paired(&listing(&[]));
    let mut w = field_place(&here, &workshop, &shed);
    open_field(&mut w, &here, &workshop);
    open_review(&mut w);
    assert_eq!(asked(&workshop, BackupComputers), 1);
    for press in 1..=2 {
        w.press_key(PREVIEW_LATEST);
        w.until("the preview", |rt| previewed(rt) == Some(2));
        // The review's own roster read, a fresh one for each Preview press,
        // and the one each Back's new review reads.
        assert_eq!(asked(&workshop, BackupComputers), 2 * press);
        assert_eq!(asked(&workshop, ProjectFilesPreview), press);
        // Without a backup of its own, a preview names no point.
        let last = asks(&workshop, ProjectFilesPreview).pop().unwrap();
        assert!(last.params.get("generation").is_none());
        w.press_key("projects-button-bring-back");
        w.until_offered(BACKUP);
    }
}

#[test]
fn a_roster_that_no_longer_matches_sends_no_preview() {
    let here = here();
    let workshop = workshop_at(2);
    let shed = paired(&listing(&[]));
    let mut w = field_place(&here, &workshop, &shed);
    open_field(&mut w, &here, &workshop);
    open_review(&mut w);
    // The account now names another computer for this one's machine.
    workshop.replace_reply_when(
        BackupComputers.name(),
        json!({}),
        &roster((WORKSHOP, WORKSHOP_BACKUP), &[(SHED, SHED_BACKUP)]),
    );
    w.press_key(PREVIEW_LATEST);
    w.until("the review stopped", |rt| {
        bring_review(&rt.state, rt.state.windows.first_id())
            .is_some_and(|(review, _)| review.stop().is_some())
    });
    w.idle();
    assert_eq!(asked(&workshop, BackupComputers), 2);
    assert_eq!(asked(&workshop, ProjectFilesPreview), 0);
    assert!(!w.offers(SEND));
}

#[test]
fn a_copy_press_drawn_before_a_new_preview_sends_nothing() {
    let here = here();
    let workshop = workshop_at(2);
    let shed = paired(&listing(&[]));
    let mut w = field_place(&here, &workshop, &shed);
    open_field(&mut w, &here, &workshop);
    open_review(&mut w);
    w.press_key(PREVIEW_LATEST);
    w.until("the preview", |rt| previewed(rt) == Some(2));
    let drawn = w.control(SEND);
    // A fresh preview, of a newer point, replaces the one the press was
    // drawn for.
    workshop.replace_reply_when(
        ProjectFilesPreview.name(),
        json!({}),
        &of_point("preview", 3),
    );
    w.press_key("projects-button-bring-back");
    w.until_offered(PREVIEW_LATEST);
    w.press_key(PREVIEW_LATEST);
    w.until("the newer preview", |rt| previewed(rt) == Some(3));
    w.press(drawn);
    w.idle();
    assert_eq!(asked(&workshop, ProjectFilesBring), 0, "the stale press");
    assert_eq!(w.records(), 0);
    // The press drawn for the preview shown now sends the copy, once.
    workshop.replace_reply_when(ProjectFilesBring.name(), json!({}), &of_point("bring", 3));
    w.press_key(SEND);
    w.until("the copy answered", |_| {
        workshop.answered(ProjectFilesBring.name()) == 1
    });
    let brings = asks(&workshop, ProjectFilesBring);
    assert_eq!(brings.len(), 1);
    assert_eq!(brings[0].params["generation"], 3);
}

#[test]
fn a_write_whose_review_closed_before_its_last_check_never_leaves() {
    let here = here();
    here.reply(BackupProjectRun.name(), ran(HERE_BACKUP, HERE_FIELD, 7));
    let workshop = workshop_at(2);
    let shed = paired(&listing(&[]));
    let mut w = field_place(&here, &workshop, &shed);
    open_field(&mut w, &here, &workshop);
    open_review(&mut w);
    // The backup press, and the review closed before the poll answers its
    // last check: it is held back, and the record let go.
    let backup = w.control(BACKUP);
    w.rt.update(|s, tx| {
        press_transfer(s, backup, tx);
        let close = transfer_control(s, s.windows.first_id(), CLOSE).expect("Cancel");
        press_transfer(s, close, tx);
    });
    w.until("the backup let go", |rt| {
        Shown::peek(&rt.state.data.project_files)
            .records
            .iter()
            .next()
            .is_none()
    });
    w.idle();
    assert_eq!(asked(&here, BackupProjectRun), 0);
    // The same for a copy to the paired destination.
    open_review(&mut w);
    w.press_key(PREVIEW_LATEST);
    w.until("the preview", |rt| previewed(rt) == Some(2));
    let send = w.control(SEND);
    w.rt.update(|s, tx| {
        press_transfer(s, send, tx);
        let close = transfer_control(s, s.windows.first_id(), CLOSE).expect("Cancel");
        press_transfer(s, close, tx);
    });
    w.until("the copy let go", |rt| {
        Shown::peek(&rt.state.data.project_files)
            .records
            .iter()
            .next()
            .is_none()
    });
    w.idle();
    assert_eq!(asked(&workshop, ProjectFilesBring), 0);
    assert!(workshop.asked().iter().all(|asked| !asked.write));
}

#[test]
fn a_held_copy_target_takes_no_new_press_and_a_lost_answer_keeps_its_record() {
    let here = here();
    let workshop = workshop_at(2);
    // The copy's answer can't be read: it may have been made, so the
    // record stays held with its key.
    workshop.replace_reply_when(ProjectFilesBring.name(), json!({}), b"{}");
    let shed = paired(&listing(&[]));
    let mut w = field_place(&here, &workshop, &shed);
    open_field(&mut w, &here, &workshop);
    open_review(&mut w);
    w.press_key(PREVIEW_LATEST);
    w.until("the preview", |rt| previewed(rt) == Some(2));
    let again = w.control(SEND);
    w.press_key(SEND);
    w.until("the copy lost", |rt| {
        Shown::peek(&rt.state.data.project_files)
            .records
            .iter()
            .any(|record| record.state() == alfonso_core::panes::project_transfer::State::Lost)
    });
    assert_eq!(asked(&workshop, ProjectFilesBring), 1);
    // The review now shows the lost copy, with only its way out: the
    // pairing's id was never read, so it can't be shown to be the same.
    assert!(w.offers(EXIT));
    assert!(!w.offers("projects-button-bring-try-again"));
    assert!(!w.offers(SEND));
    // A press drawn before the copy went sends nothing while its record
    // holds the folder.
    w.press(again);
    w.idle();
    assert_eq!(asked(&workshop, ProjectFilesBring), 1);
    w.press_key(EXIT);
    w.idle();
    assert_eq!(asked(&workshop, ProjectFilesBring), 1, "nothing sent again");
    assert_eq!(w.records(), 0, "the way out let it go");
    // A copy now needs a fresh preview and a new key.
    assert!(!w.offers(SEND));
    assert!(w.offers(PREVIEW_LATEST));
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
fn try_again_reads_the_roster_first_and_sends_the_same_key_once() {
    let here = here();
    let workshop = workshop_at(2);
    workshop.replace_reply_when(ProjectFilesBring.name(), json!({}), b"{}");
    let shed = paired(&listing(&[]));
    let mut w = field_place(&here, &workshop, &shed);
    open_field(&mut w, &here, &workshop);
    // The workshop's pairing id, read over its current link: a write sent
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
    w.press_key(PREVIEW_LATEST);
    w.until("the preview", |rt| previewed(rt) == Some(2));
    w.press_key(SEND);
    w.until_offered("projects-button-bring-try-again");
    let first = asks(&workshop, ProjectFilesBring);
    assert_eq!(first.len(), 1);
    let rosters = asked(&workshop, BackupComputers);
    // Its answer comes this time.
    workshop.replace_reply_when(ProjectFilesBring.name(), json!({}), &of_point("bring", 2));
    let drawn = w.control("projects-button-bring-try-again");
    w.press_key("projects-button-bring-try-again");
    // A second press drawn for the same lost attempt does nothing.
    w.press(drawn);
    w.until("the copy settled", |rt| {
        Shown::peek(&rt.state.data.project_files)
            .records
            .iter()
            .next()
            .is_none()
    });
    w.idle();
    assert_eq!(
        asked(&workshop, BackupComputers),
        rosters + 1,
        "one roster read"
    );
    let brings = asks(&workshop, ProjectFilesBring);
    assert_eq!(brings.len(), 2, "the write sent once more");
    assert_eq!(
        brings[1].params, first[0].params,
        "the same key and parameters"
    );
    // The roster read went before the write it let through.
    let order: Vec<String> = workshop
        .asked()
        .into_iter()
        .filter(|asked| {
            asked.method == BackupComputers.name() || asked.method == ProjectFilesBring.name()
        })
        .map(|asked| asked.method)
        .collect();
    assert_eq!(
        order[order.len() - 2..],
        [
            BackupComputers.name().to_owned(),
            ProjectFilesBring.name().to_owned()
        ]
    );
    // Only the review that pressed Try again shows what it came to.
    assert!(
        bring_review(&w.rt.state, w.rt.state.windows.first_id())
            .and_then(|(_, ended)| ended)
            .is_some_and(|ended| matches!(
                ended.end,
                alfonso_core::panes::project_transfer::End::Brought(_)
            ))
    );
    // The presence watch stood for the workshop's link to the end.
    assert!(watch.is_some());
}

#[test]
fn windows_showing_the_page_in_the_same_poll_share_each_read() {
    let here = here();
    let workshop = paired(&workshop_listing());
    let shed = paired(&listing(&[]));
    let mut w = place(
        &here,
        listing(&[
            (FIELD, "Field", Some(HERE_FIELD)),
            ("pj-plain", "Plain", Some("/Users/ada/plain")),
        ]),
        &[],
        &[
            Pairing(WORKSHOP_PRINT, WORKSHOP, &workshop),
            Pairing(SHED_PRINT, SHED, &shed),
        ],
    );
    open_field(&mut w, &here, &workshop);
    w.show("pj-plain");
    w.until("the other page's read", |_| {
        here.answered(ProjectFilesSources.name()) == 2
    });
    w.idle();
    // A second window opens on Field's page as this one comes back to it:
    // one read of each computer serves both showings.
    w.rt.update(|s, tx| {
        s.open_test_window("b");
        let b = s.windows.id_of(Some("b"));
        pick_project_in(s, b, FIELD);
        show_project_page(s, FIELD, tx);
    });
    w.until("the shared reads", |_| {
        workshop.answered(ProjectFilesSources.name()) == 2
            && here.answered(ProjectFilesSources.name()) == 3
    });
    w.idle();
    assert_eq!(asked_of(&workshop, ProjectFilesSources, FIELD), 2);
    assert_eq!(asked_of(&here, ProjectFilesSources, FIELD), 2);
    // A later showing in the second window alone reads again, once.
    w.rt.update(|s, _| {
        let b = s.windows.id_of(Some("b"));
        pick_project_in(s, b, "pj-plain");
    });
    w.idle();
    w.rt.update(|s, _| {
        let b = s.windows.id_of(Some("b"));
        pick_project_in(s, b, FIELD);
    });
    w.until("the second window's own read", |_| {
        workshop.answered(ProjectFilesSources.name()) == 3
    });
    w.idle();
    assert_eq!(asked_of(&workshop, ProjectFilesSources, FIELD), 3);
    assert_eq!(asked_of(&here, ProjectFilesSources, FIELD), 3);
}

#[test]
fn saved_pairs_answered_after_the_computer_stopped_sharing_are_not_kept() {
    let here = here();
    let workshop = paired(&workshop_listing());
    let shed = paired(&listing(&[]));
    // The workshop reports the recorded `sources` sample's pair, once its
    // answer is let through.
    let pause = workshop.pause_reply(ProjectFilesSources.name());
    workshop.replace_reply_when(
        ProjectFilesSources.name(),
        json!({}),
        &to_bytes(&sample("sources")),
    );
    let mut w = field_place(&here, &workshop, &shed);
    w.show(FIELD);
    w.until("the workshop asked", |_| {
        asked(&workshop, ProjectFilesSources) == 1
    });
    // It stops sharing everything before its answer arrives.
    workshop.offer(&[]);
    w.idle();
    let _ = pause.send(());
    w.idle();
    {
        let saved = Shown::peek(&w.rt.state.data.project_files)
            .saved(WORKSHOP, FIELD)
            .expect("the read asked");
        assert!(
            saved.pairs().is_none() && !saved.out(),
            "the answer of a computer no longer asked was kept: {saved:?}"
        );
    }
    assert_eq!(asked(&workshop, ProjectFilesSources), 1);
    // Shared again, over a new catalog: its pairs are read afresh.
    workshop.offer(&SHARES);
    w.until("the read over the new catalog", |_| {
        workshop.answered(ProjectFilesSources.name()) == 2
    });
    w.until("its pair kept", |rt| {
        Shown::peek(&rt.state.data.project_files)
            .saved(WORKSHOP, FIELD)
            .and_then(super::Saved::pairs)
            .is_some_and(|pairs| pairs.len() == 1)
    });
}
