//! The computers that hold a project's folders, read the way the window
//! reads them: this computer's directory of computers answered from the
//! recorded `project-computers-v1` replies, and each paired computer's own
//! list of projects read over its link (`fake::Recorder`). What each
//! computer was asked is what the tests count; nothing here writes.

use std::sync::Arc;

use alfonso_core::model::Place;
use alfonso_core::wire::Link;
use alfonso_core::wire::Op::ProjectsEnumerate;
use alfonso_core::wire::computers::{Device, Inventory};
use alfonso_core::wire::conn::PairedLink;

use super::*;
use crate::screen_tests::window_starting;
use crate::shown::Shown;
use crate::source::connection::testing::LinkControl;
use crate::source::project_computers::Folders;
use crate::source::reach::fake::Recorder;

pub(super) const FLEET: &str =
    include_str!("../../../../fixtures/project-computers-v1/fleet-v1.1.json");
const OLD_MEMBER: &str =
    include_str!("../../../../fixtures/project-computers-v1/old-member-v1.1.json");
/// This computer's id in both recorded directories.
const HERE_BOX: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
/// The paired computer the recorded directory lists beside this one.
pub(super) const WORKSHOP: &str = "workshop-fingerprint";
pub(super) const WORKSHOP_BOX: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
/// A second paired computer, which the directory doesn't list.
pub(super) const SHED: &str = "shed-fingerprint";
pub(super) const SHED_BOX: &str = "cccccccccccccccccccccccccccccccc";
/// The sample fleet's project head, its hire, and its workspace's head.
pub(super) const MIRA: &str = "agent_0000000000000001";
const NERI: &str = "agent_0000000000000011";
const MORGAN: &str = "agent_0000000000000010";

/// A list of projects in the recorded shape: the sample's own projects and
/// workspace when `sample`, then each of `projects` (id, name, folder) in
/// the workspace `wk-studio`, and each of `workspaces` (id, folder).
pub(super) fn listing(
    sample: bool,
    projects: &[(&str, &str, &str)],
    workspaces: &[(&str, Option<&str>)],
) -> Value {
    let mut reply = pin(SAMPLE, "list");
    let project = reply["result"]["projects"][0].clone();
    let workspace = reply["result"]["workspaces"][0].clone();
    let mut rows: Vec<Value> = if sample {
        reply["result"]["projects"].as_array().unwrap().clone()
    } else {
        Vec::new()
    };
    for (id, name, folder) in projects {
        let mut row = project.clone();
        row["projectId"] = json!(id);
        row["name"] = json!(name);
        row["roots"] = json!([folder]);
        row["rootRecords"][0]["root"] = json!(folder);
        rows.push(row);
    }
    let mut spaces: Vec<Value> = if sample {
        reply["result"]["workspaces"].as_array().unwrap().clone()
    } else {
        Vec::new()
    };
    for (id, folder) in workspaces {
        let mut row = workspace.clone();
        row["workspaceId"] = json!(id);
        row["root"] = json!(folder);
        spaces.push(row);
    }
    reply["result"]["projects"] = json!(rows);
    reply["result"]["workspaces"] = json!(spaces);
    reply
}

/// This computer's list: the sample's, with two more projects in its
/// workspace, the ones the recorded directory names.
fn here_listing() -> Value {
    listing(
        true,
        &[
            ("pj-field", "Field", "/Users/ada/field"),
            ("pj-plain", "Plain", "/Users/ada/plain"),
        ],
        &[],
    )
}

/// The workshop's own list: both projects and the workspace, with
/// folders of its own. The directory says nothing of its `pj-plain`.
pub(super) fn workshop_listing() -> Value {
    listing(
        false,
        &[
            ("pj-field", "Field", "D:\\Work\\field"),
            ("pj-plain", "Plain", "D:\\Work\\plain"),
        ],
        &[("wk-studio", Some("D:\\Work\\studio"))],
    )
}

/// A paired computer answering `listing` to every read of its projects,
/// and sharing that read.
pub(super) fn computer(listing: &Value) -> Arc<Recorder> {
    let recorder = Recorder::new();
    recorder.reply(
        ProjectsEnumerate.name(),
        serde_json::to_vec(listing).unwrap(),
    );
    recorder.offer(&[ProjectsEnumerate]);
    recorder
}

/// How many times `computer` was asked for its projects.
pub(super) fn enumerates(computer: &Recorder) -> usize {
    computer
        .asked()
        .iter()
        .filter(|asked| asked.method == ProjectsEnumerate.name())
        .count()
}

/// One entry of the paired inventory: its fingerprint, box id, name in
/// the Computers inventory, and link (`None` for one that hasn't answered).
pub(super) struct Pairing<'a> {
    pub(super) fingerprint: &'a str,
    pub(super) box_id: Option<&'a str>,
    pub(super) name: Option<&'a str>,
    pub(super) link: Option<&'a Arc<Recorder>>,
}

pub(super) fn pairing<'a>(
    fingerprint: &'a str,
    box_id: &'a str,
    name: &'a str,
    link: &'a Arc<Recorder>,
) -> Pairing<'a> {
    Pairing {
        fingerprint,
        box_id: Some(box_id),
        name: Some(name),
        link: Some(link),
    }
}

fn inventory(pairings: &[Pairing<'_>]) -> Inventory {
    Inventory {
        fingerprint: None,
        name: Some("Desk".into()),
        devices: pairings
            .iter()
            .map(|pairing| Device {
                fingerprint: pairing.fingerprint.into(),
                name: pairing.name.map(Into::into),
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
            .collect(),
        unpaired_hub: None,
        local_network_refused: false,
        ..Inventory::default()
    }
}

/// Gives the window the paired inventory `pairings`, in place of the
/// account's.
pub(super) fn pair(s: &mut App, pairings: &[Pairing<'_>]) {
    let entries: Vec<(&str, Option<&str>)> = pairings
        .iter()
        .map(|pairing| (pairing.fingerprint, pairing.box_id))
        .collect();
    let links: Vec<(String, Option<Arc<dyn PairedLink>>)> = pairings
        .iter()
        .map(|pairing| {
            (
                pairing.fingerprint.to_owned(),
                pairing.link.map(|link| link.link()),
            )
        })
        .collect();
    s.data.links.stand_in_entries(&entries, links);
    s.data.computers.inventory = Some(inventory(pairings));
}

pub(super) struct Window {
    pub(super) rt: Runtime<App>,
    /// What this computer was asked of its projects.
    pub(super) calls: Calls,
    /// How many times this computer's directory was read.
    directory: Arc<Mutex<usize>>,
    _link: LinkControl,
}

/// The Projects place in a window `size` big, connected, with this
/// computer's directory answering `directory`'s recorded reply and the
/// paired inventory `pairings`; `before` runs before its first frame.
pub(super) fn place(
    size: (f32, f32),
    directory: &'static str,
    pairings: &[Pairing<'_>],
    before: impl FnOnce(&mut App),
) -> Window {
    let calls = Calls::default();
    let (live, link) = LinkControl::start();
    live.stand_in_here(Recorder::new().conn("this-computer"));
    let reads = Arc::new(Mutex::new(0));
    let counted = reads.clone();
    let rt = window_starting(size, |s| {
        setup(s, &calls, |op, _| {
            (op == Op::ProjectsEnumerate).then(here_listing)
        });
        let rows: Vec<Value> = serde_json::from_str(directory).unwrap();
        let reply = serde_json::to_vec(&rows[0]["reply"]).unwrap();
        Shown::quiet(&mut s.data.project_computers).calls = Some(Arc::new(move |request| {
            assert_eq!(request.op(), Op::ProjectComputers);
            *counted.lock().unwrap() += 1;
            Ok(reply.clone())
        }));
        pair(s, pairings);
        before(s);
        s.show_view_keyed(rules::TITLE);
        *s.live = Some(live);
    });
    link.attempt()
        .send(Link::Connected {
            modules: 4,
            ready: 4,
        })
        .unwrap();
    link.wait_for_wake();
    let mut window = Window {
        rt,
        calls,
        directory: reads,
        _link: link,
    };
    window.until("the list of projects", |rt| {
        rect_of(rt, "projects-list-column").is_some() || rect_of(rt, "projects-head").is_some()
    });
    window
}

impl Window {
    /// Draws frames until `ready` holds, for at most ten seconds: a paired
    /// computer's reads run on the connection's own threads.
    pub(super) fn until(&mut self, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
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

    /// Draws frames for a while, so a read that would go out has gone.
    pub(super) fn idle(&mut self) {
        for _ in 0..40 {
            self.rt.frame(0.);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn directory_reads(&self) -> usize {
        *self.directory.lock().unwrap()
    }

    /// Shows `pick` in the window's Projects pane, as an arrow key does.
    pub(super) fn show(&mut self, pick: Pick) {
        self.rt.update(|s, tx| {
            let pane = visible(s, s.windows.first_id()).expect("the Projects pane");
            show_pick(s, pick, true, pane, tx);
        });
    }
}

pub(super) fn drawn(rt: &Runtime<App>, words: &str) -> bool {
    top_of(rt, words).is_some()
}

/// Whether `words` are drawn inside the element keyed `key`.
pub(super) fn drawn_in(rt: &Runtime<App>, key: &str, words: &str) -> bool {
    let Some([x, y, w, h]) = rect_of(rt, key) else {
        return false;
    };
    rt.elements().into_iter().any(|element| {
        let [ex, ey, ew, eh] = element.rect;
        !element.exiting
            && element.text.as_deref() == Some(words)
            && ex >= x
            && ey >= y
            && ex + ew <= x + w + 0.5
            && ey + eh <= y + h + 0.5
    })
}

fn project(id: &str) -> Pick {
    Pick::Project(id.into())
}

#[test]
fn withdrawing_a_listing_discards_the_paired_paths_before_it_is_offered_again() {
    let workshop = computer(&workshop_listing());
    let mut w = place(
        (1400., 1000.),
        FLEET,
        &[pairing(WORKSHOP, WORKSHOP_BOX, "Workshop", &workshop)],
        |_| {},
    );
    w.show(project("pj-field"));
    w.until("original folder", |rt| drawn(rt, "D:\\Work\\field"));
    assert_eq!(enumerates(&workshop), 1);
    workshop.offer(&[]);
    w.until("the listing withdrawn", |rt| {
        drawn(rt, "Workshop · Folders not shared")
    });
    assert!(
        matches!(
            w.rt.state.data.project_computers.folders(WORKSHOP_BOX),
            Folders::Unknown
        ),
        "the withdrawn listing must be forgotten, not just hidden"
    );
    assert!(!drawn(&w.rt, "D:\\Work\\field"));
    workshop.replace_reply_when(
        ProjectsEnumerate.name(),
        json!({}),
        &serde_json::to_vec(&listing(
            false,
            &[("pj-field", "Field", "D:\\Moved\\field")],
            &[],
        ))
        .unwrap(),
    );
    workshop.offer(&[ProjectsEnumerate]);
    w.until("the fresh folder", |rt| drawn(rt, "D:\\Moved\\field"));
    assert!(!drawn(&w.rt, "D:\\Work\\field"));
    assert_eq!(enumerates(&workshop), 2);
}

#[test]
fn a_new_session_on_the_same_link_needs_a_fresh_listing_even_with_same_offer_number() {
    let workshop = computer(&workshop_listing());
    let mut w = place(
        (1400., 1000.),
        FLEET,
        &[pairing(WORKSHOP, WORKSHOP_BOX, "Workshop", &workshop)],
        |_| {},
    );
    w.show(project("pj-field"));
    w.until("original folder", |rt| drawn(rt, "D:\\Work\\field"));
    assert_eq!(enumerates(&workshop), 1);
    workshop.replace_reply_when(
        ProjectsEnumerate.name(),
        json!({}),
        &serde_json::to_vec(&listing(
            false,
            &[("pj-field", "Field", "D:\\Session\\field")],
            &[],
        ))
        .unwrap(),
    );
    workshop.replace_session();
    w.until("the same link enumerated after its session changed", |rt| {
        drawn(rt, "D:\\Session\\field")
    });
    assert_eq!(enumerates(&workshop), 2);
    assert!(!drawn(&w.rt, "D:\\Work\\field"));
    workshop.offer(&[ProjectsEnumerate, Op::CoreFolderBrowse]);
    w.until("the other offer", |rt| {
        let data = &rt.state.data;
        data.details_actions.offers.offer(
            WORKSHOP,
            data.computer_bindings.get(WORKSHOP),
            Op::CoreFolderBrowse,
        ) == alfonso_core::panes::details_dialog::remote_actions::Offer::Shared
    });
    settle(&mut w.rt, 3);
    assert_eq!(
        enumerates(&workshop),
        2,
        "a change to unrelated offers isn't a reconnect"
    );
}

#[test]
fn a_listing_answered_after_withdrawal_cannot_become_current_on_reoffer() {
    let workshop = computer(&workshop_listing());
    workshop.hold();
    let mut w = place(
        (1400., 1000.),
        FLEET,
        &[pairing(WORKSHOP, WORKSHOP_BOX, "Workshop", &workshop)],
        |_| {},
    );
    w.show(project("pj-field"));
    w.until("the original read", |_| enumerates(&workshop) == 1);
    workshop.offer(&[]);
    w.until("the listing withdrawn", |rt| {
        drawn(rt, "Workshop · Folders not shared")
    });
    workshop.replace_reply_when(
        ProjectsEnumerate.name(),
        json!({}),
        &serde_json::to_vec(&listing(
            false,
            &[("pj-field", "Field", "D:\\Again\\field")],
            &[],
        ))
        .unwrap(),
    );
    workshop.offer(&[ProjectsEnumerate]);
    w.until("the listing offered again", |rt| {
        drawn_in(
            rt,
            &format!("projects-folders-on:{WORKSHOP_BOX}"),
            "Workshop",
        )
    });
    workshop.answer();
    w.until("only the new folder", |rt| {
        assert!(
            !drawn(rt, "D:\\Work\\field"),
            "late answer from the withdrawn offer"
        );
        drawn(rt, "D:\\Again\\field")
    });
    assert_eq!(enumerates(&workshop), 2);
}

/// The workshop's list answering with `folder` for Field from now on.
fn answers_field_in(workshop: &Recorder, folder: &str) {
    workshop.replace_reply_when(
        ProjectsEnumerate.name(),
        json!({}),
        &serde_json::to_vec(&listing(false, &[("pj-field", "Field", folder)], &[])).unwrap(),
    );
}

#[test]
fn a_listing_withdrawn_and_offered_again_between_two_frames_is_forgotten_and_read_once() {
    let workshop = computer(&workshop_listing());
    let mut w = place(
        (1400., 1000.),
        FLEET,
        &[pairing(WORKSHOP, WORKSHOP_BOX, "Workshop", &workshop)],
        |_| {},
    );
    w.show(project("pj-field"));
    w.until("original folder", |rt| drawn(rt, "D:\\Work\\field"));
    answers_field_in(&workshop, "D:\\Twice\\field");
    // No frame sees the listing unoffered: only its offer's token says it
    // was withdrawn, so its folders are forgotten, never shown out of date.
    workshop.offer(&[]);
    workshop.offer(&[ProjectsEnumerate]);
    w.until("the fresh folder", |rt| {
        assert!(!drawn(rt, "Workshop · Out of date"));
        drawn(rt, "D:\\Twice\\field")
    });
    assert!(!drawn(&w.rt, "D:\\Work\\field"));
    assert_eq!(enumerates(&workshop), 2);
}

#[test]
fn losing_the_session_before_the_new_offer_arrives_is_not_a_withdrawal() {
    let workshop = computer(&workshop_listing());
    let mut w = place(
        (1400., 1000.),
        FLEET,
        &[pairing(WORKSHOP, WORKSHOP_BOX, "Workshop", &workshop)],
        |_| {},
    );
    w.show(project("pj-field"));
    w.until("original folder", |rt| drawn(rt, "D:\\Work\\field"));
    // The offers change on another thread. Poll this window before the
    // new catalog has crossed back to it, while the old token has lapsed.
    w.rt.update(move |s, _| {
        workshop.replace_session();
        super::super::computers::poll(s);
        assert!(
            matches!(
                s.data.project_computers.folders(WORKSHOP_BOX),
                Folders::Stale(_)
            ),
            "the reconnect erased the stale folders before the new catalog arrived"
        );
    });
}

#[test]
fn a_lost_session_leaves_the_folders_out_of_date_until_the_new_one_is_read() {
    let workshop = computer(&workshop_listing());
    let mut w = place(
        (1400., 1000.),
        FLEET,
        &[pairing(WORKSHOP, WORKSHOP_BOX, "Workshop", &workshop)],
        |_| {},
    );
    w.show(project("pj-field"));
    w.until("original folder", |rt| drawn(rt, "D:\\Work\\field"));
    answers_field_in(&workshop, "D:\\Session\\field");
    workshop.hold();
    workshop.replace_session();
    // Reconnecting isn't withdrawing: the folders stay, marked out of
    // date, while the new session's read is out.
    w.until("the folders out of date", |rt| {
        drawn(rt, "Workshop · Out of date") && enumerates(&workshop) == 2
    });
    assert!(drawn(&w.rt, "D:\\Work\\field"));
    assert!(matches!(
        w.rt.state.data.project_computers.folders(WORKSHOP_BOX),
        Folders::Stale(_)
    ));
    workshop.answer();
    w.until("the new session's folder", |rt| {
        drawn(rt, "D:\\Session\\field")
    });
    assert!(!drawn(&w.rt, "Workshop · Out of date"));
    assert_eq!(enumerates(&workshop), 2);
}

#[test]
fn the_poll_that_forgets_withdrawn_folders_also_requests_a_draw() {
    let workshop = computer(&workshop_listing());
    let mut w = place(
        (1400., 1000.),
        FLEET,
        &[pairing(WORKSHOP, WORKSHOP_BOX, "Workshop", &workshop)],
        |_| {},
    );
    w.show(project("pj-field"));
    w.until("original folder", |rt| drawn(rt, "D:\\Work\\field"));
    w.rt.update(move |s, _| {
        // The paired computer stops sharing before the window receives
        // the next catalog, which already offers the folders again.
        assert!(!super::super::computers::poll(s));
        workshop.offer(&[]);
        workshop.offer(&[ProjectsEnumerate]);
        let changed = super::super::computers::poll(s);
        assert!(matches!(
            s.data.project_computers.folders(WORKSHOP_BOX),
            Folders::Unknown
        ));
        assert!(changed, "the withdrawn path is still on the screen");
        assert!(
            !super::super::computers::poll(s),
            "one redraw per withdrawal"
        );
    });
}

#[test]
fn an_unmeasured_project_detail_does_not_read_folders_for_hidden_cards() {
    let workshop = computer(&workshop_listing());
    let mut w = place(
        (900., 900.),
        FLEET,
        &[pairing(WORKSHOP, WORKSHOP_BOX, "Workshop", &workshop)],
        |_| {},
    );
    w.until("a known directory and project", |rt| {
        rt.state.data.project_computers.directory().is_some() && drawn(rt, "Plain")
    });
    w.rt.update(|s, _| {
        // A newly restored detail has a selection before its first draw.
        // Only a wide layout shows the other projects beside it.
        *s.windows.first_mut().panes.projects = super::super::Views {
            cursor: Some(project("pj-plain")),
            opened: true,
            ..Default::default()
        };
        super::super::computers::poll(s);
        assert!(
            !s.data.project_computers.offers().any(|id| id == WORKSHOP),
            "a hidden card caused a folder read"
        );
    });
    w.until("Plain on its own", |rt| drawn(rt, "/Users/ada/plain"));
    w.show(project("pj-field"));
    w.until("a shown project asks for its own folder", |rt| {
        drawn(rt, "D:\\Work\\field")
    });
}

#[test]
fn a_failed_read_waits_for_its_offer_to_change_and_other_offers_read_nothing() {
    let workshop = computer(&workshop_listing());
    let mut w = place(
        (1400., 1000.),
        FLEET,
        &[pairing(WORKSHOP, WORKSHOP_BOX, "Workshop", &workshop)],
        |_| {},
    );
    w.show(project("pj-field"));
    w.until("original folder", |rt| drawn(rt, "D:\\Work\\field"));
    // A new session, whose read is refused.
    workshop.replace_with_refusal(
        ProjectsEnumerate.name(),
        json!({}),
        br#"{"code":"busy","message":"busy"}"#,
    );
    workshop.replace_session();
    w.until("the failed read", |rt| {
        workshop.answered(ProjectsEnumerate.name()) == 2 && drawn(rt, "Workshop · Out of date")
    });
    w.idle();
    assert_eq!(
        enumerates(&workshop),
        2,
        "a failed read isn't tried again over the same offer"
    );
    // Another operation offered on the same session changes nothing of
    // the listing's: no read, and its folders stay out of date.
    workshop.offer(&[ProjectsEnumerate, Op::CoreFolderBrowse]);
    w.until("the other offer", |rt| {
        let data = &rt.state.data;
        data.details_actions.offers.offer(
            WORKSHOP,
            data.computer_bindings.get(WORKSHOP),
            Op::CoreFolderBrowse,
        ) == alfonso_core::panes::details_dialog::remote_actions::Offer::Shared
    });
    w.idle();
    assert_eq!(enumerates(&workshop), 2);
    assert!(drawn(&w.rt, "Workshop · Out of date"));
    assert!(drawn(&w.rt, "D:\\Work\\field"));
    // Withdrawn and offered again: its folders are forgotten and it is
    // read once more.
    answers_field_in(&workshop, "D:\\Again\\field");
    workshop.offer(&[Op::CoreFolderBrowse]);
    workshop.offer(&[ProjectsEnumerate, Op::CoreFolderBrowse]);
    w.until("the fresh folder", |rt| {
        assert!(!drawn(rt, "D:\\Work\\field"), "withdrawn folders shown");
        drawn(rt, "D:\\Again\\field")
    });
    assert!(!drawn(&w.rt, "Workshop · Out of date"));
    w.idle();
    assert_eq!(enumerates(&workshop), 3);
}

#[test]
fn a_paired_computers_folders_show_under_its_name_and_the_computers_are_counted() {
    let workshop = computer(&workshop_listing());
    let mut w = place(
        (1400., 1000.),
        FLEET,
        &[pairing(WORKSHOP, WORKSHOP_BOX, "Workshop", &workshop)],
        |_| {},
    );
    w.show(project("pj-field"));
    w.until("the workshop's folder", |rt| drawn(rt, "D:\\Work\\field"));
    // Each folder names its computer: this one first, then the workshop.
    assert!(drawn(&w.rt, "Desk · This computer"));
    assert!(drawn(&w.rt, "/Users/ada/field"));
    assert!(drawn_in(
        &w.rt,
        &format!("projects-folders-on:{WORKSHOP_BOX}"),
        "Workshop"
    ));
    assert!(top_of(&w.rt, "Desk · This computer") < top_of(&w.rt, "Workshop"));
    // Both computers hold a folder of it, so the detail and its card say so.
    assert!(drawn(&w.rt, "In Studio · Folders on 2 computers"));
    assert!(drawn(&w.rt, "2 computers"));

    // The workshop's own list holds Plain with a folder the directory
    // doesn't list yet: its folder is shown, read by the same read.
    w.show(project("pj-plain"));
    w.until("the workshop's folder of Plain", |rt| {
        drawn(rt, "D:\\Work\\plain")
    });
    assert!(drawn(&w.rt, "In Studio · Folders on 2 computers"));
    // The sample's Atlas is held here alone: one folder, and no count.
    w.show(project("pj-atlas"));
    w.until("Atlas", |rt| drawn(rt, "/fixture/atlas"));
    assert!(drawn(&w.rt, "In Studio · 1 folder"));
    assert!(!drawn(&w.rt, "Workshop"));
    w.idle();
    assert_eq!(enumerates(&workshop), 1, "one read serves every record");
    assert_eq!(w.directory_reads(), 1);
    // This computer reads its own list once for the place, then once for
    // each of the three project pages. The Workshop's list is still shared.
    let here = w.calls.ops();
    assert_eq!(
        here.iter()
            .filter(|op| **op == Op::ProjectsEnumerate)
            .count(),
        4
    );
}

#[test]
fn drawing_picking_focus_and_scrolling_that_leave_the_need_read_nothing_more() {
    let workshop = computer(&workshop_listing());
    let mut w = place(
        (1400., 1000.),
        FLEET,
        &[pairing(WORKSHOP, WORKSHOP_BOX, "Workshop", &workshop)],
        |_| {},
    );
    // The cards show Field, which the workshop holds: it is read once.
    w.until("the workshop's list", |rt| {
        matches!(
            rt.state.data.project_computers.folders(WORKSHOP_BOX),
            Folders::Current(_)
        )
    });
    w.idle();
    assert_eq!(enumerates(&workshop), 1);
    w.show(project("pj-plain"));
    w.idle();
    w.show(project("pj-field"));
    w.idle();
    press(&mut w.rt, "projects-project:pj-atlas");
    key(&mut w.rt, Key::Down);
    key(&mut w.rt, Key::Right);
    w.rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods::default(),
    });
    let [x, y, width, height] = rect_of(&w.rt, LIST).expect("the cards");
    w.rt.wheel(x + width / 2., y + height / 2., -120.);
    w.idle();
    assert_eq!(enumerates(&workshop), 1);
    assert_eq!(w.directory_reads(), 1);
}

#[test]
fn showing_a_record_the_workshop_holds_reads_it_once_and_leaving_lets_it_go() {
    let workshop = computer(&workshop_listing());
    let mut w = place(
        (900., 900.),
        FLEET,
        &[pairing(WORKSHOP, WORKSHOP_BOX, "Workshop", &workshop)],
        |s| {
            // Narrow, Plain's page stands alone: no record the workshop
            // holds is in sight.
            let own = &mut s.windows.first_mut().panes.projects;
            own.cursor = Some(project("pj-plain"));
            own.opened = true;
        },
    );
    w.until("Plain's page", |rt| drawn(rt, "/Users/ada/plain"));
    w.idle();
    assert!(rect_of(&w.rt, LIST).is_none(), "the cards are out of sight");
    assert_eq!(enumerates(&workshop), 0);
    assert_eq!(w.directory_reads(), 1);

    // Field, which the directory says the workshop holds, comes into sight.
    w.show(project("pj-field"));
    w.until("the workshop's folder", |rt| drawn(rt, "D:\\Work\\field"));
    w.idle();
    assert_eq!(enumerates(&workshop), 1);

    // Another place covers the pane: the read and the directory's watch
    // are let go, and nothing more is read while it stays covered.
    w.rt.update(|s, _| s.show_view_keyed("Computers"));
    w.idle();
    assert!(matches!(
        w.rt.state.data.project_computers.folders(WORKSHOP_BOX),
        Folders::Unknown
    ));
    assert_eq!(enumerates(&workshop), 1);
    assert_eq!(w.directory_reads(), 1);

    // Back in sight, both are read afresh.
    w.rt.update(|s, _| s.show_view_keyed(rules::TITLE));
    w.until("the workshop's folder again", |rt| {
        drawn(rt, "D:\\Work\\field")
    });
    w.idle();
    assert_eq!(enumerates(&workshop), 2);
    assert_eq!(w.directory_reads(), 2);
}

#[test]
fn another_tab_over_the_last_projects_pane_lets_its_reads_go_and_coming_back_reads_afresh() {
    let workshop = computer(&workshop_listing());
    let mut w = place(
        (900., 900.),
        FLEET,
        &[pairing(WORKSHOP, WORKSHOP_BOX, "Workshop", &workshop)],
        |s| {
            let own = &mut s.windows.first_mut().panes.projects;
            own.cursor = Some(project("pj-field"));
            own.opened = true;
        },
    );
    w.until("the workshop's folder", |rt| drawn(rt, "D:\\Work\\field"));
    w.idle();
    assert_eq!(enumerates(&workshop), 1);
    assert_eq!(w.directory_reads(), 1);

    // Another tab takes the window, with no form open: no Projects pane is
    // drawn anywhere, so the listing, its offers and the directory's watch
    // are let go, and nothing is read while it stays so.
    w.rt.update(|s, _| s.show_page("Focus"));
    w.idle();
    let s = &w.rt.state;
    assert!(visible(s, s.windows.first_id()).is_none());
    assert!(s.panes.projects.form.is_none());
    assert!(matches!(
        s.data.project_computers.folders(WORKSHOP_BOX),
        Folders::Unknown
    ));
    assert_eq!(s.data.project_computers.offers().count(), 0);
    assert_eq!(enumerates(&workshop), 1);
    assert_eq!(w.directory_reads(), 1);

    // Back on the place, each is read afresh, once.
    w.rt.update(|s, _| s.show_view_keyed(rules::TITLE));
    w.until("the workshop's folder again", |rt| {
        drawn(rt, "D:\\Work\\field")
    });
    w.idle();
    assert_eq!(enumerates(&workshop), 2);
    assert_eq!(w.directory_reads(), 2);
}

#[test]
fn two_windows_share_one_read_and_one_left_alone_lets_it_go_when_it_closes() {
    let workshop = computer(&workshop_listing());
    let mut w = place(
        (900., 900.),
        FLEET,
        &[pairing(WORKSHOP, WORKSHOP_BOX, "Workshop", &workshop)],
        |s| {
            let own = &mut s.windows.first_mut().panes.projects;
            own.cursor = Some(project("pj-plain"));
            own.opened = true;
        },
    );
    w.until("Plain's page", |rt| drawn(rt, "/Users/ada/plain"));
    w.idle();
    assert_eq!(enumerates(&workshop), 0);
    // A second window shows the cards, Field's among them.
    workshop.hold();
    w.rt.update(|s, _| s.open_test_window("b"));
    w.idle();
    assert_eq!(enumerates(&workshop), 1);
    // This window comes to Field too: the read out serves both.
    w.show(project("pj-field"));
    w.idle();
    assert_eq!(enumerates(&workshop), 1);
    workshop.answer();
    w.until("the workshop's folder", |rt| drawn(rt, "D:\\Work\\field"));

    // Back on Plain, the other window alone needs the workshop; closing it
    // lets it go.
    w.show(project("pj-plain"));
    w.idle();
    assert!(matches!(
        w.rt.state.data.project_computers.folders(WORKSHOP_BOX),
        Folders::Current(_)
    ));
    w.rt.update(|s, _| {
        let b = s.windows.id_of(Some("b"));
        s.windows.remove(b);
    });
    w.idle();
    assert!(matches!(
        w.rt.state.data.project_computers.folders(WORKSHOP_BOX),
        Folders::Unknown
    ));
    assert_eq!(enumerates(&workshop), 1);
    // The next need reads afresh.
    w.show(project("pj-field"));
    w.until("the workshop's folder", |rt| drawn(rt, "D:\\Work\\field"));
    assert_eq!(enumerates(&workshop), 2);
}

#[test]
fn a_reply_after_the_last_need_went_is_dropped_and_the_next_need_reads_afresh() {
    let workshop = computer(&workshop_listing());
    let mut w = place(
        (900., 900.),
        FLEET,
        &[pairing(WORKSHOP, WORKSHOP_BOX, "Workshop", &workshop)],
        |s| {
            let own = &mut s.windows.first_mut().panes.projects;
            own.cursor = Some(project("pj-plain"));
            own.opened = true;
        },
    );
    w.until("Plain's page", |rt| drawn(rt, "/Users/ada/plain"));
    w.idle();
    let detail = rect_of(&w.rt, DETAIL).expect("Plain's detail");
    let kind = rect_of(&w.rt, "projects-fact:domain").expect("Plain's kind");
    workshop.hold();
    w.show(project("pj-field"));
    w.idle();
    assert_eq!(enumerates(&workshop), 1);
    let folder = format!("projects-folders-on:{WORKSHOP_BOX}");
    // Reading: the workshop's name, and nothing said of its folders.
    assert!(drawn_in(&w.rt, &folder, "Workshop"));
    assert!(!drawn(&w.rt, "D:\\Work\\field"));
    w.show(project("pj-plain"));
    w.until(
        "Plain remains selected while Field's folders are read",
        |rt| drawn(rt, "/Users/ada/plain"),
    );
    w.idle();
    assert_eq!(rect_of(&w.rt, DETAIL), Some(detail));
    assert_eq!(rect_of(&w.rt, "projects-fact:domain"), Some(kind));
    assert!(rect_of(&w.rt, &folder).is_none());
    workshop.answer();
    w.idle();
    assert_eq!(rect_of(&w.rt, DETAIL), Some(detail));
    assert_eq!(rect_of(&w.rt, "projects-fact:domain"), Some(kind));
    assert!(!drawn(&w.rt, "D:\\Work\\field"));
    assert!(matches!(
        w.rt.state.data.project_computers.folders(WORKSHOP_BOX),
        Folders::Unknown
    ));
    w.show(project("pj-field"));
    w.until("the workshop's folder", |rt| drawn(rt, "D:\\Work\\field"));
    assert_eq!(enumerates(&workshop), 2);
}

#[test]
fn a_new_link_reads_afresh_and_unpairing_takes_the_computers_rows_away() {
    let workshop = computer(&workshop_listing());
    // The first link's read waits, and is still out when the link changes.
    workshop.hold();
    let mut w = place(
        (1400., 1000.),
        FLEET,
        &[pairing(WORKSHOP, WORKSHOP_BOX, "Workshop", &workshop)],
        |_| {},
    );
    w.show(project("pj-field"));
    w.until("the read over the first link", |_| {
        enumerates(&workshop) == 1
    });
    // The workshop reconnects over another link, whose list differs.
    let again = computer(&listing(
        false,
        &[("pj-field", "Field", "D:\\Moved\\field")],
        &[],
    ));
    w.rt.update(|s, _| pair(s, &[pairing(WORKSHOP, WORKSHOP_BOX, "Workshop", &again)]));
    w.until("the folder over the new link", |rt| {
        drawn(rt, "D:\\Moved\\field")
    });
    assert_eq!(enumerates(&again), 1);
    // The first link's answer comes late, and is never taken.
    workshop.answer();
    w.idle();
    assert!(drawn(&w.rt, "D:\\Moved\\field"));
    assert!(!drawn(&w.rt, "D:\\Work\\field"));
    assert_eq!(enumerates(&workshop), 1, "nothing more over the old link");

    // Unpaired, it has no row, no count and no read.
    w.rt.update(|s, _| pair(s, &[]));
    w.until("no workshop", |rt| !drawn(rt, "Workshop"));
    w.idle();
    assert!(!drawn(&w.rt, "D:\\Moved\\field"));
    assert!(!drawn(&w.rt, "In Studio · Folders on 2 computers"));
    assert_eq!(enumerates(&again), 1);
}

#[test]
fn a_failed_initial_listing_recovers_once_when_the_same_link_reconnects() {
    let workshop = Recorder::new();
    workshop.refuse_when(
        ProjectsEnumerate.name(),
        json!({}),
        br#"{"code":"busy","message":"busy"}"#,
    );
    workshop.offer(&[ProjectsEnumerate]);
    let mut w = place(
        (1400., 1000.),
        FLEET,
        &[pairing(WORKSHOP, WORKSHOP_BOX, "Workshop", &workshop)],
        |_| {},
    );
    w.show(project("pj-field"));
    w.until("failed enumeration", |_| {
        workshop.answered(ProjectsEnumerate.name()) == 1
    });
    w.idle();
    assert_eq!(enumerates(&workshop), 1);
    answers_field_in(&workshop, "D:\\Reconnected\\field");
    workshop.replace_session();
    w.until(
        "a reconnect retries even a failed first enumeration",
        |rt| drawn(rt, "D:\\Reconnected\\field"),
    );
    w.idle();
    assert_eq!(enumerates(&workshop), 2);
}

#[test]
fn a_failed_refresh_does_not_prevent_a_later_reconnect_from_reading() {
    let workshop = computer(&workshop_listing());
    let mut w = place(
        (1400., 1000.),
        FLEET,
        &[pairing(WORKSHOP, WORKSHOP_BOX, "Workshop", &workshop)],
        |_| {},
    );
    w.show(project("pj-field"));
    w.until("original folder", |rt| drawn(rt, "D:\\Work\\field"));
    workshop.replace_with_refusal(
        ProjectsEnumerate.name(),
        json!({}),
        br#"{"code":"busy","message":"busy"}"#,
    );
    workshop.replace_session();
    w.until("failed refresh", |rt| {
        workshop.answered(ProjectsEnumerate.name()) == 2 && drawn(rt, "Workshop · Out of date")
    });
    w.idle();
    assert_eq!(enumerates(&workshop), 2);
    answers_field_in(&workshop, "D:\\Reconnected\\field");
    workshop.replace_session();
    w.until("a new session retries the stale listing", |rt| {
        drawn(rt, "D:\\Reconnected\\field")
    });
    assert!(!drawn(&w.rt, "Workshop · Out of date"));
    w.idle();
    assert_eq!(enumerates(&workshop), 3);
}

#[test]
fn an_unreadable_computer_is_named_and_never_said_to_have_no_folder() {
    let workshop = Recorder::new();
    workshop.refuse_when(
        ProjectsEnumerate.name(),
        json!({}),
        br#"{"code":"busy","message":"busy"}"#,
    );
    workshop.offer(&[ProjectsEnumerate]);
    let mut w = place(
        (1400., 1000.),
        FLEET,
        &[pairing(WORKSHOP, WORKSHOP_BOX, "Workshop", &workshop)],
        |_| {},
    );
    w.show(project("pj-field"));
    w.until("the failed read", |_| {
        workshop.answered(ProjectsEnumerate.name()) == 1
    });
    w.idle();
    let row = format!("projects-folders-on:{WORKSHOP_BOX}");
    assert!(drawn_in(&w.rt, &row, "Workshop"));
    assert!(!drawn(&w.rt, rules::no_folder::NO_FOLDER));
    assert!(!drawn(&w.rt, "D:\\Work\\field"));
    // The directory's own word that it has a folder there still counts.
    assert!(drawn(&w.rt, "In Studio · Folders on 2 computers"));
    // Plain, which the directory doesn't list there, has no row for it and
    // no count: nothing says whether the workshop holds it.
    w.show(project("pj-plain"));
    w.until("Plain", |rt| drawn(rt, "/Users/ada/plain"));
    assert!(rect_of(&w.rt, &row).is_none());
    assert!(drawn(&w.rt, "In Studio · 1 folder"));
    w.idle();
    assert_eq!(enumerates(&workshop), 1, "a failed read isn't tried again");
}

#[test]
fn an_away_computer_or_one_that_doesnt_share_its_list_says_so_by_name() {
    let workshop = Recorder::new();
    workshop.offer(&[]);
    let mut w = place(
        (1400., 1000.),
        FLEET,
        &[pairing(WORKSHOP, WORKSHOP_BOX, "Workshop", &workshop)],
        |_| {},
    );
    w.show(project("pj-field"));
    w.until("not shared", |rt| {
        drawn(rt, "Workshop · Folders not shared")
    });
    w.rt.update(|s, _| {
        pair(
            s,
            &[Pairing {
                fingerprint: WORKSHOP,
                box_id: Some(WORKSHOP_BOX),
                name: Some("Workshop"),
                link: None,
            }],
        )
    });
    w.until("away", |rt| drawn(rt, "Workshop (away)"));
    w.idle();
    assert_eq!(enumerates(&workshop), 0);
}

#[test]
fn one_label_per_computer_on_folders_and_heads_and_same_names_get_their_ids() {
    let workshop = computer(&workshop_listing());
    let shed = computer(&listing(
        false,
        &[],
        &[("wk-studio", Some("E:\\Shared\\studio"))],
    ));
    // The workshop's answer waits; the shed's comes.
    workshop.hold();
    let mut w = place(
        (1400., 1000.),
        FLEET,
        &[
            pairing(WORKSHOP, WORKSHOP_BOX, "Workshop", &workshop),
            pairing(SHED, SHED_BOX, "workshop ", &shed),
        ],
        |s| {
            let here = Place {
                status: "held_here".into(),
                holder_box: Some(HERE_BOX.into()),
                ..crate::source::reach::tests::elsewhere(MIRA, HERE_BOX, "Desk")
            };
            s.data.places.by_agent.insert(MIRA.into(), here);
            for agent in [NERI, MORGAN] {
                let there = crate::source::reach::tests::elsewhere(agent, WORKSHOP_BOX, "W");
                s.data.places.by_agent.insert(agent.into(), there);
            }
        },
    );
    // Two computers go by the same name: each is told by its id.
    let workshop_label = "Workshop · workshop";
    let shed_label = "workshop · shed-fin";
    // The workspace's page needs every paired computer: the shed, which the
    // directory doesn't list, is read too.
    w.show(Pick::Workspace("wk-studio".into()));
    w.until("the shed's folder", |rt| drawn(rt, "E:\\Shared\\studio"));
    let workshop_row = format!("projects-fact:folder-on:{WORKSHOP_BOX}");
    let shed_row = format!("projects-fact:folder-on:{SHED_BOX}");
    assert!(drawn_in(&w.rt, &shed_row, shed_label));
    assert!(drawn_in(&w.rt, &shed_row, "E:\\Shared\\studio"));
    assert!(drawn_in(&w.rt, &workshop_row, workshop_label));
    assert!(!drawn(&w.rt, "D:\\Work\\studio"));
    workshop.answer();
    w.until("the workshop's folder", |rt| drawn(rt, "D:\\Work\\studio"));
    assert!(drawn_in(&w.rt, &workshop_row, "D:\\Work\\studio"));
    assert!(!drawn_in(&w.rt, &shed_row, "D:\\Work\\studio"));
    assert!(drawn(&w.rt, "Desk · Here"));
    // The workspace's list of projects names Atlas's head with the
    // computer its place names.
    let head =
        w.rt.state
            .data
            .fleet
            .agents
            .get(MIRA)
            .map(|agent| format!("Head: {} · Desk · This computer", agent.display_name))
            .expect("Atlas's head");
    assert!(
        w.rt.elements().iter().any(|element| element
            .text
            .as_deref()
            .is_some_and(|text| text.starts_with(&head))),
        "{head}"
    );
    // The workspace's head is on the workshop, as its place says.
    assert!(drawn_in(
        &w.rt,
        &format!("projects-head:{MORGAN}"),
        workshop_label
    ));

    // On Atlas's page, the same labels name its heads.
    w.show(project("pj-atlas"));
    w.until("Atlas's Fonsos", |rt| {
        rect_of(rt, &Action::Agent(NERI.into()).id()).is_some()
    });
    assert!(drawn_in(
        &w.rt,
        &Action::Agent(MIRA.into()).id(),
        "Desk · This computer"
    ));
    assert!(drawn_in(
        &w.rt,
        &Action::Agent(NERI.into()).id(),
        workshop_label
    ));
    assert!(drawn(&w.rt, "Desk · This computer"));
    assert_eq!(enumerates(&workshop), 1);
    assert_eq!(enumerates(&shed), 1);
}

#[test]
fn with_the_older_members_directory_a_computers_own_list_alone_names_its_folders() {
    let workshop = computer(&workshop_listing());
    let mut w = place(
        (1400., 1000.),
        OLD_MEMBER,
        &[pairing(WORKSHOP, WORKSHOP_BOX, "Workshop", &workshop)],
        |_| {},
    );
    // The directory lists no folder anywhere, so the cards need no paired
    // computer and none is read.
    w.show(project("pj-field"));
    w.until("Field", |rt| drawn(rt, "/Users/ada/field"));
    w.idle();
    assert_eq!(enumerates(&workshop), 0);
    assert!(drawn(&w.rt, "In Studio · 1 folder"));
    assert!(!drawn(&w.rt, "Workshop"));
    // The workspace's page reads every paired computer; the workshop's own
    // list then shows its folder of the workspace, and lets the cards count
    // the computers its list shows Field and Plain on.
    w.show(Pick::Workspace("wk-studio".into()));
    w.until("the workshop's folder", |rt| drawn(rt, "D:\\Work\\studio"));
    assert!(drawn(&w.rt, "Workshop"));
    assert!(drawn(&w.rt, "2 computers"));
    // Leaving the workspace lets the workshop go: Field's page then can't
    // say where else it is.
    w.show(project("pj-field"));
    w.idle();
    assert!(drawn(&w.rt, "In Studio · 1 folder"));
    assert!(!drawn(&w.rt, "Workshop"));
    assert_eq!(enumerates(&workshop), 1);
}

#[test]
fn the_forms_offer_this_computer_alone_and_read_nothing_of_another() {
    let workshop = computer(&workshop_listing());
    let mut w = place(
        (1400., 1000.),
        FLEET,
        &[pairing(WORKSHOP, WORKSHOP_BOX, "Workshop", &workshop)],
        |_| {},
    );
    w.idle();
    let before = enumerates(&workshop);
    press(&mut w.rt, "projects-button-workspace-add");
    w.idle();
    assert!(rect_of(&w.rt, "projects-button-add").is_some());
    assert!(!drawn(&w.rt, "Workshop"));
    assert_eq!(enumerates(&workshop), before);
}

#[test]
fn a_page_adds_its_computers_to_the_observed_offers_and_lets_go_of_only_those() {
    let workshop = computer(&workshop_listing());
    let shed = computer(&listing(false, &[], &[]));
    let mut w = place(
        (1400., 1000.),
        FLEET,
        &[
            pairing(WORKSHOP, WORKSHOP_BOX, "Workshop", &workshop),
            pairing(SHED, SHED_BOX, "Shed", &shed),
        ],
        |s| {
            // The list of quick sessions looks at every paired computer.
            s.data.quick_sessions.need_nothing();
            // Atlas's head is held on the shed.
            let there = crate::source::reach::tests::elsewhere(MIRA, SHED_BOX, "Shed");
            s.data.places.by_agent.insert(MIRA.into(), there);
        },
    );
    let watched = |rt: &Runtime<App>| rt.state.data.details_actions.offers.watched();
    // Its details are open: Details needs the shed's offers.
    w.rt.update(|s, tx| crate::dialog::details::open(s, MIRA, tx));
    w.until("the shed's offers observed", |rt| {
        watched(rt).contains(SHED)
    });
    // The cards show Field, which the directory says the workshop holds.
    w.until("the workshop's offers observed", |rt| {
        watched(rt).contains(WORKSHOP)
    });
    // Covered, the page lets the workshop's offers go; Details keeps the
    // shed's.
    w.rt.update(|s, _| s.show_view_keyed("Computers"));
    w.until("the workshop let go", |rt| !watched(rt).contains(WORKSHOP));
    w.idle();
    assert_eq!(
        watched(&w.rt).into_iter().collect::<Vec<_>>(),
        [SHED.to_owned()]
    );
    // Observing the shed's offers for Details reads no list of its
    // projects for this place.
    assert!(matches!(
        w.rt.state.data.project_computers.folders(SHED_BOX),
        Folders::Unknown
    ));
    w.rt.update(|s, _| s.show_view_keyed(rules::TITLE));
    w.until("the workshop observed again", |rt| {
        watched(rt).contains(WORKSHOP) && watched(rt).contains(SHED)
    });
}
