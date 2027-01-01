//! The review of removing a project with a choice of its records, hosted in one
//! offline window from the services' first reads to the results. Every read and
//! the one write go to an in-memory recorder: nothing is sent anywhere, and
//! every answer is handed back by the test. Time is passed in by the test too;
//! nothing here reads a clock.
//!
//! The tests press the dialog's own controls by pointer and keyboard. They pin
//! the words of each way the review stops and the controls beside them; the
//! shared records' heading; a shared group the computers report differently;
//! the count of checked groups; and an outcome that can't be confirmed. They
//! check each request the review hands out and each operation the window's
//! input gate lets through, the dialog's width and place at the three reference
//! window sizes, and the contrast of everything it draws in both looks the app
//! offers (Light and Warm). The ignored `capture_every_state` draws each state
//! into PNG files for looking at.

use std::{
    cell::RefCell,
    collections::HashMap,
    mem,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use alfonso_core::{
    gate::Gate,
    panes::projects::removal::{
        editor::{
            Answered, CHECKING_CHANGES, CHECKING_RECORDS, Completed, Control, INTERVAL_MS, Link,
            Member, Opening, Pressed, RETRY as TRY_AGAIN, Read, Records, Roster, Row, Shown,
            Toggle, UNKNOWN, Write,
        },
        outcome::words,
    },
    wire::{
        Op,
        projects::{
            Listing, Request,
            removal::{Target, preview, review::GroupId},
        },
    },
};
use rune::{Color, ElementInfo, Runtime};
use serde_json::{Value, json};

use super::*;
use crate::{
    dialog::{Dialog, FOOT, MARGIN, SURFACE},
    palette::Theme,
    panes::projects::removal::review::{
        self, CLOSE, CONFIRM, Hosted, LIST_ONLY, Port, RETRY as RETRY_BUTTON, STOP_CLOSE,
        TRY_REVIEW,
    },
    screen_tests::{rect_of, top_of, window_at_scale, window_of},
    state::App,
};

mod live;

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
/// Within the life of the recorded reviews, which were made at
/// 1_800_000_000_000 and expire at 1_802_592_000_000.
const NOW: u64 = 1_800_000_060_000;
const RECEIPT: &str = "e406b4d621bd4ce9b8cb6196ecb90c5d";
const MAGIC_CONTEXT: &str =
    include_str!("../../../../../fixtures/mc-project-removal-v2/review-sharing-on.json");
const AGENT_COORDINATION: &str =
    include_str!("../../../../../fixtures/prefrontal-project-removal-v1.1/review.json");

/// What the review asked to send, kept in memory.
#[derive(Clone, Default)]
struct Recorder(Rc<RefCell<(Vec<Read>, Vec<Write>)>>);

impl Port for Recorder {
    fn read(&mut self, read: Read) {
        self.0.borrow_mut().0.push(read);
    }

    fn write(&mut self, write: Write) {
        self.0.borrow_mut().1.push(write);
    }
}

impl Recorder {
    fn reads(&self) -> Vec<Read> {
        mem::take(&mut self.0.borrow_mut().0)
    }

    fn writes(&self) -> Vec<Write> {
        mem::take(&mut self.0.borrow_mut().1)
    }
}

/// The project "field-notes", shared between Studio, which serves the
/// review and has its folder, and Workshop, a member without folders.
fn opening() -> Opening {
    opening_of(
        1,
        vec![member(A, "Studio"), member(B, "Workshop")],
        keys(&Arc::default()),
    )
}

fn member(id: &str, name: &str) -> Member {
    Member {
        id: id.into(),
        name: Some(name.into()),
    }
}

/// Request keys counted on `made`: openings that share it never get the
/// same key twice, as the app's own source of keys never does.
fn keys(made: &Arc<AtomicU64>) -> Box<dyn FnMut() -> String + Send> {
    let made = made.clone();
    Box::new(move || format!("key-{}", made.fetch_add(1, Ordering::SeqCst) + 1))
}

/// The registration-only preview of "field-notes".
fn registration() -> Value {
    json!({"result": {
        "project": {"project_id": "notes", "name": "field-notes"},
        "shared": true,
        "computers": [{"machine_id": A, "name": "Studio", "folders": 1}],
        "effects": [{"code": "registration_removed"}, {"code": "folders_kept"}],
        "plan_digest": "a".repeat(64),
    }})
}

/// The opening `id` of the review of "field-notes", served by Studio over
/// connection 7, for the project's complete membership `members`.
fn opening_of(id: u64, members: Vec<Member>, keys: Box<dyn FnMut() -> String + Send>) -> Opening {
    let body = registration();
    let plan = preview(
        &Target::Project("notes".into()),
        Ok(serde_json::to_vec(&body).unwrap()),
    )
    .unwrap();
    let link = Link {
        computer: A.into(),
        epoch: 7,
    };
    Opening {
        id,
        plan,
        link: link.clone(),
        roster: Roster { link, members },
        keys,
    }
}

fn module(request: &Request) -> &'static str {
    request.op().far_module().unwrap()
}

/// The recorded review of the service `read` goes to, as its computer's.
fn reviewed(read: &Read) -> Vec<u8> {
    reviewed_by(module(&read.request), &read.computer)
}

/// The recorded review of `service`, as `computer`'s.
fn reviewed_by(service: &str, computer: &str) -> Vec<u8> {
    let mut answer: Value = match service {
        "magic-context" => serde_json::from_str(MAGIC_CONTEXT).unwrap(),
        "prefrontal" => serde_json::from_str::<Value>(AGENT_COORDINATION).unwrap()["reply"].take(),
        other => panic!("no recorded review from {other}"),
    };
    answer["result"]["computer"] = json!(computer);
    serde_json::to_vec(&answer).unwrap()
}

/// The registry's reply to the combined preview. A synthetic reply in the
/// shape of the recorded reviewed preview (`fixtures/project-removal-v1/
/// served.json`, case `preview-reviewed-groups`): the registration of
/// `opening`, a digest of its own and one affected row for each entry of
/// the request.
fn previewed(request: &Request) -> Vec<u8> {
    previewed_for(request.params())
}

fn previewed_for(params: &Value) -> Vec<u8> {
    let name = |id: &Value| if id == A { "Studio" } else { "Workshop" };
    let rows: Vec<Value> = params["owners"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            let ids = match entry.get("shared_with") {
                Some(list) => list.as_array().unwrap().clone(),
                None => vec![entry["computer"].clone()],
            };
            json!({
                "computers": ids.iter().map(|id| json!({"id": id, "name": name(id)})).collect::<Vec<_>>(),
                "module": entry["module"],
                "scope": entry["scope"],
                "selected_groups": entry["selected"].as_array().unwrap().len(),
            })
        })
        .collect();
    serde_json::to_vec(&json!({"result": {
        "project": {"project_id": "notes", "name": "field-notes"},
        "shared": true,
        "computers": [{"machine_id": A, "name": "Studio", "folders": 1}],
        "effects": [{"code": "registration_removed"}, {"code": "folders_kept"}],
        "plan_digest": "b".repeat(64),
        "affected": rows,
        "operator_summary": "Remove project \"field-notes\" and delete the selected groups on ‹Studio›",
    }}))
    .unwrap()
}

fn control<'a>(elements: &'a [ElementInfo], key: &str) -> Option<&'a ElementInfo> {
    elements
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

/// The words of the element `key`, or of the first words inside it.
fn words_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    let elements = rt.elements();
    let at = elements
        .iter()
        .position(|e| !e.exiting && e.key.as_deref() == Some(key))?;
    let path = &elements[at].path;
    elements[at..]
        .iter()
        .filter(|e| !e.exiting && e.path.starts_with(path.as_str()))
        .find_map(|e| e.text.clone())
}

fn enabled(rt: &Runtime<App>, key: &str) -> bool {
    control(&rt.elements(), key).is_some_and(|e| !e.disabled)
}

/// Hands each read's answer to the review open in the window.
fn answer(rt: &mut Runtime<App>, reads: Vec<Read>, reply: impl Fn(&Read) -> Vec<u8>) {
    rt.update(|s, tx| {
        let hosted = review::in_window(s, tx.window_key()).expect("the review is open");
        for read in reads {
            let bytes = reply(&read);
            assert_eq!(
                hosted.answer(read.ticket, Ok(bytes), NOW),
                Answered::Accepted
            );
        }
    });
    rt.frame(0.);
}

/// The one preview due now.
fn preview_read(recorder: &Recorder) -> Read {
    let mut reads = recorder.reads();
    assert_eq!(reads.len(), 1, "the combined preview alone is due");
    let read = reads.pop().unwrap();
    assert_eq!(read.request.op(), Op::ProjectRemovePreview);
    assert_eq!(read.computer, A, "the serving computer previews");
    read
}

#[test]
fn a_review_with_records_reads_previews_removes_and_follows_in_one_offline_window() {
    let recorder = Recorder::default();
    let mut rt = window_of((980., 640.));
    let port = recorder.clone();
    crate::gate::take_authorized();
    rt.update(move |s, tx| {
        let now = crate::gate::now(s);
        *s.windows.first_mut().gate = Gate::settled(now);
        let hosted = Hosted::open(opening(), 0, NOW, Box::new(port));
        s.open_dialog(tx.window_key(), Dialog::RemovalReview(Box::new(hosted)));
    });
    until(&mut rt, |rt| top_of(rt, CHECKING_CHANGES).is_some());
    assert!(rect_of(&rt, CONFIRM).is_none(), "nothing to confirm yet");

    // Both services on both members, Workshop included though it has no
    // folders.
    let reads = recorder.reads();
    let mut asked: Vec<_> = reads
        .iter()
        .map(|read| (read.computer.as_str(), module(&read.request)))
        .collect();
    asked.sort_unstable();
    assert_eq!(
        asked,
        [
            (A, "magic-context"),
            (A, "prefrontal"),
            (B, "magic-context"),
            (B, "prefrontal")
        ]
    );
    answer(&mut rt, reads, reviewed);

    // The preview of nothing checked is out: Remove is shown, but disabled.
    let read = preview_read(&recorder);
    until(&mut rt, |rt| top_of(rt, "Also delete").is_some());
    for words in [
        "On both computers",
        "Studio · This computer",
        "Workshop",
        "This removes the project from CortexKit on Studio and Workshop. Its folders and files stay on disk.",
        "Future backups no longer include these folders as part of this project.",
        "1 memory",
        CHECKING_CHANGES,
        "Only what you check is deleted. You can’t undo it.",
        "What stays",
    ] {
        assert!(top_of(&rt, words).is_some(), "the review shows {words}");
    }
    assert_eq!(
        count_of(&rt).as_deref(),
        Some("No data selected for deletion")
    );
    assert_eq!(words_of(&rt, CONFIRM).as_deref(), Some("Remove project"));
    assert!(!enabled(&rt, CONFIRM), "Remove waits for the preview");
    answer(&mut rt, vec![read], |read| previewed(&read.request));
    until(&mut rt, |rt| enabled(rt, CONFIRM));

    // Checking the shared memory asks for a new preview, and Remove waits
    // for it again.
    let check = "removal-check-0-MemoriesShared";
    press(&mut rt, check);
    until(&mut rt, |rt| {
        count_of(rt).as_deref() == Some("1 group selected for deletion")
    });
    assert_eq!(
        words_of(&rt, CONFIRM).as_deref(),
        Some("Remove and delete selected")
    );
    assert!(!enabled(&rt, CONFIRM));
    let read = preview_read(&recorder);
    answer(&mut rt, vec![read], |read| previewed(&read.request));
    until(&mut rt, |rt| enabled(rt, CONFIRM));
    assert_eq!(
        control(&rt.elements(), CONFIRM).unwrap().label.as_deref(),
        Some(
            "Remove and delete selected. 1 group selected for deletion. This computer asks you to verify it’s you."
        )
    );
    for words in [
        "1 group selected for deletion",
        "This computer asks you to verify it’s you.",
        "Studio · This computer · 1 folder",
    ] {
        assert!(top_of(&rt, words).is_none(), "not drawn: {words}");
    }
    assert!(recorder.writes().is_empty(), "choosing writes nothing");
    assert!(crate::gate::take_authorized().is_empty());

    // One press, one write, through the window's gate.
    press(&mut rt, CONFIRM);
    until(&mut rt, |rt| {
        top_of(rt, alfonso_core::panes::computer_check::WAITING).is_some()
    });
    let mut writes = recorder.writes();
    assert_eq!(writes.len(), 1);
    let write = writes.pop().unwrap();
    assert_eq!(write.computer, A);
    assert_eq!(write.request.op(), Op::ProjectRemove);
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1);
    assert_eq!(authorized[0].kind, Op::ProjectRemove.name());

    // The receipt starts the status reads, which here fail: nothing is
    // confirmed, and the next read waits its turn.
    let receipt =
        json!({"result": {"generation": 11, "project_id": "notes", "removal_id": RECEIPT}});
    rt.update(|s, tx| {
        let hosted = review::in_window(s, tx.window_key()).unwrap();
        assert_eq!(
            hosted.complete(
                write.ticket,
                Ok(serde_json::to_vec(&receipt).unwrap()),
                None
            ),
            Completed::Removed
        );
    });
    until(&mut rt, |rt| {
        top_of(rt, "Project removed: field-notes").is_some()
    });
    assert!(top_of(&rt, "Your files and folders are unchanged.").is_some());
    let reads = recorder.reads();
    assert!(!reads.is_empty());
    assert!(
        reads
            .iter()
            .all(|read| read.request.op() == Op::McProjectRemovalStatus)
    );
    let count = reads.len();
    let failed = json!({"code": "unavailable", "message": "unavailable"});
    rt.update(|s, tx| {
        let hosted = review::in_window(s, tx.window_key()).unwrap();
        for read in reads {
            assert_eq!(
                hosted.answer(read.ticket, bytes(&failed), NOW),
                Answered::Accepted
            );
        }
        assert_eq!(
            hosted.update(|editor| editor.next_read_ms()),
            Some(NOW + INTERVAL_MS)
        );
        hosted.tick(NOW + INTERVAL_MS - 1);
    });
    until(&mut rt, |rt| {
        top_of(rt, "Not all deletions were confirmed").is_some()
    });
    assert!(recorder.reads().is_empty(), "no read before its turn");
    rt.update(|s, tx| {
        review::in_window(s, tx.window_key())
            .unwrap()
            .tick(NOW + INTERVAL_MS)
    });
    assert_eq!(recorder.reads().len(), count);

    press(&mut rt, CLOSE);
    until(&mut rt, |rt| rt.state.windows.first().dialog.is_none());
    assert!(recorder.writes().is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

// What follows drives the review's states one by one. The services'
// reviews are the recorded ones, changed only where a test says so; every
// other reply is synthetic, in the shape of its recording, for this test's
// project and computers.

/// When the recorded reviews expire.
const EXPIRES: u64 = 1_802_592_000_000;
const SHARING_OFF: &str =
    include_str!("../../../../../fixtures/mc-project-removal-v2/review-sharing-off.json");
/// A Chat Views review digest, as its recordings spell one.
const RECORDS_DIGEST: &str = "f8d83359c204999b2f8f575d82273ee9b5fb1462d40e617662399a3631a93bb3";
/// The dialog's body, which scrolls between its head and its foot.
const BODY: &str = "dialog-content";

// The checkboxes the tests press. Section 0 is the shared records, 1 is
// Studio (this computer) and 2 is Workshop.
const SHARED: &str = "removal-check-0-Shared";
const SHARED_MEMORIES: &str = "removal-check-0-MemoriesShared";
const SHARED_ANSWERS: &str = "removal-check-0-AnswersShared";
const QUICK_HERE: &str = "removal-check-1-QuickSessions";
const WORKERS_HERE: &str = "removal-check-1-WorkerChats";
const TOOLS_HERE: &str = "removal-check-1-RecordsDisplay";
const NOTES_HERE: &str = "removal-check-1-Notes";
const NOTES_THERE: &str = "removal-check-2-Notes";

const ROSTER_STOP: &str = "The computers with records of this project can’t be listed right now. You can still take the project off your lists. Its records stay on every computer.";
const EXPIRED_STOP: &str =
    "This review expired. Close it and review the project again. Nothing was removed.";
const CHANGED_STOP: &str =
    "The project changed. Close this review and check the list again. Nothing was removed.";
const WORKSHOP_REFUSED: &str = "The records on Workshop can’t be reviewed right now. You can still take the project off your lists. Its records stay on every computer.";
const STUDIO_REFUSED: &str = "The records on Studio can’t be reviewed right now. You can still take the project off your lists. Its records stay on every computer.";
const UNANSWERED_STOP: &str = "Workshop didn’t answer, so its records of this project can’t be reviewed. You can still take the project off your lists. Its records stay on every computer.";
const STUDIO_UNANSWERED: &str = "Studio didn’t answer, so its records of this project can’t be reviewed. You can still take the project off your lists. Its records stay on every computer.";
const NEW_REVIEW_ACTIONS: [&str; 3] = [LIST_ONLY, TRY_REVIEW, STOP_CLOSE];

/// The digest of the recorded review of `service`.
fn digest(service: &str) -> Value {
    let recorded: Value = match service {
        "magic-context" => serde_json::from_str::<Value>(MAGIC_CONTEXT).unwrap(),
        "prefrontal" => serde_json::from_str::<Value>(AGENT_COORDINATION).unwrap()["reply"].take(),
        other => panic!("no recorded review from {other}"),
    };
    recorded["result"]["review_digest"].clone()
}

/// One entry of a preview's or removal's `owners`, as the selection writes
/// it: Chat Views' entry carries the digest of its count.
fn owner(computer: &str, service: &str, scope: &str, selected: &[&str]) -> Value {
    let digest = if service == "occipital" {
        json!(RECORDS_DIGEST)
    } else {
        digest(service)
    };
    json!({
        "computer": computer,
        "module": service,
        "review_digest": digest,
        "scope": scope,
        "selected": selected,
    })
}

/// The shared entry, issued by Studio, deleting `selected` on `with`.
fn shared_owner(selected: &[&str], with: &[&str]) -> Value {
    let mut entry = owner(A, "magic-context", "all_computers", selected);
    entry["shared_with"] = json!(with);
    entry
}

/// A module's refusal with the error code `code`.
fn refusal(code: &str) -> Result<Vec<u8>, CallError> {
    bytes(&json!({"code": code, "message": "refused"}))
}

/// The registry's receipt for the removal: a synthetic reply in the shape
/// of the recorded `remove-reviewed-groups` reply in
/// `fixtures/project-removal-v1/served.json`.
fn receipt() -> Result<Vec<u8>, CallError> {
    bytes(&json!({"result": {"generation": 11, "project_id": "notes", "removal_id": RECEIPT}}))
}

/// Chat Views' count of the records of the chats a read asks about, as
/// [tool cards, notices, messages still waiting, delivery records]. A
/// synthetic reply in the shape of Chat Views' recorded preview reply
/// (`fixtures/phone-reader-project-removal-v1/01-preview.json`).
fn counted(read: &Read, [cards, notices, held, records]: [u64; 4]) -> Result<Vec<u8>, CallError> {
    let any = |n: u64| u64::from(n != 0);
    bytes(&json!({"result": {
        "computer": read.computer,
        "projectId": "notes",
        "reviewDigest": RECORDS_DIGEST,
        "groups": [
            {"group": "display", "chats": any(cards + notices), "cards": cards,
             "outputs": 0, "outputBytes": 0, "notices": notices},
            {"group": "send_records", "chats": any(held + records), "held": held,
             "records": records},
        ],
    }}))
}

/// A status reply from Magic Context or Agent Coordination on `computer`
/// that knows the removal's receipt. Synthetic, in the shape of
/// `fixtures/mc-project-removal-v2/status-*.json`.
fn known(computer: &str, groups: Value) -> Result<Vec<u8>, CallError> {
    bytes(&json!({"result": {
        "computer": computer, "groups": groups, "receipt": "known", "removal_id": RECEIPT,
    }}))
}

/// A status reply from a computer that hasn't received the removal yet.
fn no_receipt(computer: &str) -> Result<Vec<u8>, CallError> {
    bytes(&json!({"result": {
        "computer": computer, "groups": [], "receipt": "none", "removal_id": RECEIPT,
    }}))
}

/// A shared group as the computer that issued its deletion reports it
/// done: [deleted, kept because changed, deletion records sent, not sent].
fn issued(group: &str, [deleted, kept, sent, not_sent]: [u64; 4]) -> Value {
    json!({"group": group, "scope": "all_computers", "status": "done", "deleted": deleted,
        "kept_changed": kept, "tombstones_sent": sent, "not_sent": not_sent})
}

/// A shared group as a computer that received its deletion reports it.
fn received(group: &str, deleted: u64, kept: u64) -> Value {
    json!({"group": group, "scope": "all_computers", "status": "received",
        "deleted": deleted, "kept_changed": kept})
}

/// One of a computer's own groups, done.
fn deleted(group: &str, deleted: u64, kept: u64) -> Value {
    json!({"group": group, "scope": "this_computer", "status": "done",
        "deleted": deleted, "kept_changed": kept})
}

/// One of a computer's own groups with a verdict and no counts.
fn verdict(group: &str, status: &str) -> Value {
    json!({"group": group, "scope": "this_computer", "status": status})
}

/// The group `id` of a review's `result`.
fn group<'a>(result: &'a mut Value, id: &str) -> &'a mut Value {
    result["groups"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|g| g["group"] == id)
        .unwrap()
}

/// Changes a recorded review before it is answered: given the computer,
/// the service and the reply's `result`.
type Tweak = fn(&str, &str, &mut Value);

fn as_recorded(_: &str, _: &str, _: &mut Value) {}

/// Both computers share the same 26 memories and 3 saved answers.
fn shared_more(_: &str, service: &str, result: &mut Value) {
    if service == "magic-context" {
        let memories = group(result, "memories_shared");
        memories["counts"]["memories"] = json!(26);
        memories["shared_view"]["count"] = json!(26);
        let answers = group(result, "answers_shared");
        answers["counts"]["answers"] = json!(3);
        answers["shared_view"]["count"] = json!(3);
    }
}

/// As [`shared_more`], but Workshop reports other saved answers.
fn answers_differ(computer: &str, service: &str, result: &mut Value) {
    shared_more(computer, service, result);
    if computer == B && service == "magic-context" {
        group(result, "answers_shared")["shared_view"]["ids_digest"] = json!("0".repeat(64));
    }
}

/// As [`shared_more`], but Workshop reports other memories.
fn memories_differ(computer: &str, service: &str, result: &mut Value) {
    shared_more(computer, service, result);
    if computer == B && service == "magic-context" {
        group(result, "memories_shared")["shared_view"]["ids_digest"] = json!("0".repeat(64));
    }
}

/// Workshop has sharing off: its Magic Context answers the recorded review
/// with sharing off.
fn workshop_alone(computer: &str, service: &str, result: &mut Value) {
    if computer == B && service == "magic-context" {
        let mut off: Value = serde_json::from_str(SHARING_OFF).unwrap();
        off["result"]["computer"] = json!(B);
        *result = off["result"].take();
    }
}

/// The two looks the app offers.
#[derive(Clone, Copy, Debug)]
enum Look {
    Light,
    Warm,
}

impl Look {
    const BOTH: [Look; 2] = [Look::Light, Look::Warm];

    fn theme(self) -> Theme {
        match self {
            Look::Light => Theme::DEFAULT_LIGHT,
            Look::Warm => Theme::WARM_LIGHT,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Look::Light => "light",
            Look::Warm => "warm",
        }
    }
}

/// The three reference window sizes.
const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];

/// One offline window with the review open in it, its requests going to
/// `recorder`.
struct Host {
    rt: Runtime<App>,
    recorder: Recorder,
}

impl Host {
    /// A window of `size` points in `look`, drawn at `scale` pixels to the
    /// point, whose input gate takes presses as a person's.
    fn new(size: (f32, f32), look: Look, scale: f32) -> Self {
        let mut rt = window_at_scale(size, scale);
        rt.update(move |s, _| {
            // As choosing the look in Settings does, without saving it.
            if let Some((palette, kit)) =
                crate::theme::window(&look.theme(), s.palette.accent, Some(&s.palette))
            {
                *s.palette = palette;
                *s.kit = kit;
            }
            let now = crate::gate::now(s);
            *s.windows.first_mut().gate = Gate::settled(now);
        });
        rt.frame(0.);
        crate::gate::take_authorized();
        Self {
            rt,
            recorder: Recorder::default(),
        }
    }

    /// Opens the review of `opening` in the window.
    fn open(&mut self, opening: Opening) {
        let port = self.recorder.clone();
        self.rt.update(move |s, tx| {
            let hosted = Hosted::open(opening, 0, NOW, Box::new(port));
            s.open_dialog(tx.window_key(), Dialog::RemovalReview(Box::new(hosted)));
        });
        self.rt.frame(0.);
    }

    /// Runs `f` on the review in the window, on top or covered, then draws
    /// a frame.
    fn hosted<R>(&mut self, f: impl FnOnce(&mut Hosted) -> R) -> R {
        let mut out = None;
        self.rt.update(|s, tx| {
            let hosted = review::in_window(s, tx.window_key()).expect("the review is open");
            out = Some(f(hosted));
        });
        self.rt.frame(0.);
        out.expect("the update ran")
    }

    /// Answers each of `reads` with `reply`. Every one must be current.
    fn answer(&mut self, reads: Vec<Read>, reply: impl Fn(&Read) -> Result<Vec<u8>, CallError>) {
        self.hosted(|hosted| {
            for read in reads {
                let result = reply(&read);
                assert_eq!(hosted.answer(read.ticket, result, NOW), Answered::Accepted);
            }
        });
    }

    /// Answers the four reviews, both services on both computers, each as
    /// recorded and then changed by `tweak`.
    fn reviews(&mut self, tweak: Tweak) {
        let reads = self.recorder.reads();
        let mut asked: Vec<_> = reads
            .iter()
            .map(|read| (read.computer.clone(), module(&read.request)))
            .collect();
        asked.sort_unstable();
        let want = |c: &str, m| (c.to_owned(), m);
        assert_eq!(
            asked,
            [
                want(A, "magic-context"),
                want(A, "prefrontal"),
                want(B, "magic-context"),
                want(B, "prefrontal"),
            ],
            "both services are read on every member, Workshop included"
        );
        self.answer(reads, |read| {
            let mut body: Value = serde_json::from_slice(&reviewed(read)).unwrap();
            tweak(&read.computer, module(&read.request), &mut body["result"]);
            Ok(serde_json::to_vec(&body).unwrap())
        });
    }

    /// The combined previews due now, newest last. Each later one replaced
    /// the one before it.
    fn previews(&mut self) -> Vec<Read> {
        let reads = self.recorder.reads();
        for read in &reads {
            assert_eq!(read.request.op(), Op::ProjectRemovePreview);
            assert_eq!(read.computer, A, "the serving computer previews");
        }
        reads
    }

    /// Answers the newest combined preview with its matching reply and
    /// waits for Remove. Returns the request it answered.
    fn preview(&mut self) -> Request {
        let read = self.previews().pop().expect("a preview is due");
        let request = read.request.clone();
        self.answer(vec![read], |read| Ok(previewed(&read.request)));
        until(&mut self.rt, |rt| enabled(rt, CONFIRM));
        request
    }

    /// Answers the newest Chat Views count, due on `computer`, with
    /// [tool cards, notices, messages still waiting, delivery records].
    /// Previews asked before the chats changed were given up; they stay
    /// unanswered.
    fn count(&mut self, computer: &str, counts: [u64; 4]) {
        let (mut reads, given_up): (Vec<Read>, Vec<Read>) = self
            .recorder
            .reads()
            .into_iter()
            .partition(|read| read.request.op().name() == "chats.removal_preview");
        for read in &given_up {
            assert_eq!(read.request.op(), Op::ProjectRemovePreview);
        }
        for read in &reads {
            assert_eq!(read.computer, computer, "chats are counted where they are");
        }
        let read = reads.pop().expect("a count is due");
        self.answer(vec![read], |read| counted(read, counts));
    }

    /// A pointer press on the control `key`, brought wholly into sight
    /// first by the wheel.
    fn press(&mut self, key: &str) {
        reveal(&mut self.rt, key);
        press(&mut self.rt, key);
    }

    /// A pointer press on Remove, which must send exactly one write and
    /// have the input gate authorise exactly its bytes.
    fn remove(&mut self) -> Write {
        later(&mut self.rt);
        press(&mut self.rt, CONFIRM);
        let mut writes = self.recorder.writes();
        assert_eq!(writes.len(), 1, "one press, one write");
        let write = writes.pop().unwrap();
        assert_eq!(write.computer, A, "the serving computer removes");
        assert_authorized(&write);
        write
    }

    fn complete(&mut self, write: Write, result: Result<Vec<u8>, CallError>) -> Completed {
        self.hosted(|hosted| hosted.complete(write.ticket, result, None))
    }

    /// Answers every status read due now with `reply`, given the read's
    /// operation and computer. Returns each read's operation, computer and
    /// parameters.
    fn statuses(
        &mut self,
        reply: impl Fn(Op, &str) -> Result<Vec<u8>, CallError>,
    ) -> Vec<(Op, String, Value)> {
        let reads = self.recorder.reads();
        let mut asked: Vec<_> = reads
            .iter()
            .map(|r| {
                (
                    r.request.op(),
                    r.computer.clone(),
                    r.request.params().clone(),
                )
            })
            .collect();
        asked.sort_by_key(|(op, computer, _)| (op.name(), computer.clone()));
        self.answer(reads, |read| reply(read.request.op(), &read.computer));
        asked
    }

    /// The editor's model as the review draws it now.
    fn shown(&mut self) -> Shown {
        self.hosted(|hosted| hosted.update(|editor| editor.draw(NOW)).shown)
    }
}

/// Moves the gate's clock and the window's on by more than a double
/// click's time, so the next click on a control clicked a moment ago is a
/// press of its own: the gate takes a double click's second click for no
/// press.
fn later(rt: &mut Runtime<App>) {
    rt.update(|s, _| s.gate_clock += 1.);
    rt.frame(1.);
}

/// The input gate let exactly `write` through, once: the operation names
/// the removal of this project and exactly the bytes that left.
fn assert_authorized(write: &Write) {
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1, "one authorisation for one write");
    assert_eq!(authorized[0].kind, Op::ProjectRemove.name());
    assert_eq!(authorized[0].target, "notes");
    assert_eq!(authorized[0].choice.as_bytes(), write.request.body());
}

/// Wholly in sight: nothing around it cuts any of it off.
fn whole(e: &ElementInfo) -> bool {
    e.rect[2] > 0. && e.rect[3] > 0. && (0..4).all(|i| (e.visible[i] - e.rect[i]).abs() < 0.5)
}

/// The keys of the controls in the dialog's foot that take a press.
fn foot_controls(rt: &Runtime<App>) -> Vec<String> {
    let elements = rt.elements();
    let foot = control(&elements, FOOT).expect("the dialog has a foot");
    let inside = format!("{}/", foot.path);
    elements
        .iter()
        .filter(|e| !e.exiting && e.focusable && e.path.starts_with(&inside))
        .filter_map(|e| e.key.clone())
        .collect()
}

/// The keys of the checkboxes drawn, in the order they are drawn.
fn checkboxes(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.role == "checkbox")
        .filter_map(|e| e.key)
        .collect()
}

/// The states of the dialog drawn here, by their pictures' names: nine of the
/// review and four of the results.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// Every service answered and nothing is checked.
    Initial,
    /// This computer's quick sessions are checked and counted, and their
    /// tool records are checked too.
    Quick,
    /// Both kinds of this computer's chats are checked and counted.
    Both,
    /// Chat Views is still counting the checked chats' records.
    Loading,
    /// The checked chats have a message still waiting to send.
    Held,
    /// The shared memories and saved answers, under one checkbox, checked.
    Combined,
    /// Workshop reports other saved answers; the shared memories are
    /// checked on their own.
    Divergent,
    /// Workshop didn't answer its Magic Context read.
    Stopped,
    /// The removal was sent and its answer was lost.
    Unknown,
    /// Removed; this computer has deleted the shared records and is still
    /// at its quick sessions, and Workshop hasn't received the request.
    Progress,
    /// Removed; one deletion of each shared group couldn't be sent.
    NotSent,
    /// Removed; both computers' reviews of their notes expired first.
    NothingThere,
    /// Removed; one changed memory was kept, and Workshop's read failed.
    Results,
}

impl State {
    const ALL: [State; 13] = [
        State::Initial,
        State::Quick,
        State::Both,
        State::Loading,
        State::Held,
        State::Combined,
        State::Divergent,
        State::Stopped,
        State::Unknown,
        State::Progress,
        State::NotSent,
        State::NothingThere,
        State::Results,
    ];

    fn name(self) -> &'static str {
        match self {
            State::Initial => "initial",
            State::Quick => "quick",
            State::Both => "both",
            State::Loading => "loading",
            State::Held => "held",
            State::Combined => "combined-choice",
            State::Divergent => "divergent",
            State::Stopped => "stopped",
            State::Unknown => "unknown-retry",
            State::Progress => "progress",
            State::NotSent => "not-sent",
            State::NothingThere => "nothing-there",
            State::Results => "result",
        }
    }

    /// The results of a confirmed removal, drawn 620 points wide.
    fn removed(self) -> bool {
        matches!(
            self,
            State::Progress | State::NotSent | State::NothingThere | State::Results
        )
    }

    /// Where the dialog stands down the window in this state.
    fn down(self) -> Down {
        if matches!(self, State::Stopped | State::Unknown) {
            Down::Tenth
        } else {
            Down::Centred
        }
    }

    /// The review with Remove offered.
    fn ready(self) -> bool {
        matches!(
            self,
            State::Initial
                | State::Quick
                | State::Both
                | State::Held
                | State::Combined
                | State::Divergent
        )
    }
}

/// A window of `size` in `look` at `scale`, brought to `state` the way a
/// person and the services would: every choice is a pointer press on its
/// checkbox, and every answer goes back through the review's own tickets.
fn stage(state: State, size: (f32, f32), look: Look, scale: f32) -> Host {
    let mut host = Host::new(size, look, scale);
    host.open(opening());
    if state == State::Stopped {
        reviews_but(&mut host, B, "magic-context", |_| {
            Err(CallError::NotSent("lost".into()))
        });
        until(&mut host.rt, |rt| top_of(rt, UNANSWERED_STOP).is_some());
        return host;
    }
    host.reviews(match state {
        State::Divergent => answers_differ,
        State::Combined | State::Unknown => shared_more,
        _ if state.removed() => shared_more,
        _ => as_recorded,
    });
    host.preview();
    match state {
        State::Initial | State::Stopped => {}
        State::Quick => {
            host.press(QUICK_HERE);
            host.count(A, [4, 2, 0, 3]);
            host.press(TOOLS_HERE);
            host.preview();
        }
        State::Both => {
            host.press(QUICK_HERE);
            host.press(WORKERS_HERE);
            host.count(A, [6, 3, 0, 4]);
            host.preview();
        }
        State::Loading => {
            host.press(QUICK_HERE);
            until(&mut host.rt, |rt| top_of(rt, CHECKING_RECORDS).is_some());
        }
        State::Held => {
            host.press(QUICK_HERE);
            host.count(A, [5, 1, 1, 0]);
            host.press(TOOLS_HERE);
            host.preview();
        }
        State::Combined => {
            host.press(SHARED);
            host.preview();
        }
        State::Divergent => {
            host.press(SHARED_MEMORIES);
            host.preview();
        }
        State::Unknown => {
            host.press(SHARED);
            host.preview();
            let write = host.remove();
            let lost = Err(CallError::OutcomeUnknown("lost".into()));
            assert_eq!(host.complete(write, lost), Completed::Unknown);
            until(&mut host.rt, |rt| top_of(rt, UNKNOWN).is_some());
        }
        State::Progress | State::NotSent | State::NothingThere | State::Results => {
            host.press(SHARED);
            if state == State::Progress {
                host.press(QUICK_HERE);
                host.count(A, [4, 2, 0, 3]);
            }
            if state == State::NothingThere {
                host.press(NOTES_HERE);
            }
            host.press(NOTES_THERE);
            host.preview();
            let write = host.remove();
            assert_eq!(host.complete(write, receipt()), Completed::Removed);
            let (heading, reply) = match state {
                State::Progress => ("Deleting selected records", in_progress as Reply),
                State::NotSent => ("Check your other computers", not_sent as Reply),
                State::NothingThere => ("Two computers kept their local records", expired as Reply),
                _ => ("Not all deletions were confirmed", unconfirmed as Reply),
            };
            host.statuses(reply);
            until(&mut host.rt, |rt| top_of(rt, heading).is_some());
        }
    }
    host
}

/// A service's status reply on a computer, given the read's operation and
/// the computer.
type Reply = fn(Op, &str) -> Result<Vec<u8>, CallError>;

/// Studio deleted the shared records and is still at its quick sessions;
/// Workshop hasn't received the request.
fn in_progress(op: Op, computer: &str) -> Result<Vec<u8>, CallError> {
    match (op, computer) {
        (Op::McProjectRemovalStatus, A) => known(
            A,
            json!([
                issued("memories_shared", [26, 0, 26, 0]),
                issued("answers_shared", [3, 0, 3, 0]),
            ]),
        ),
        (Op::CoreProjectRemovalStatus, A) => {
            known(A, json!([verdict("quick_sessions", "pending")]))
        }
        _ => no_receipt(computer),
    }
}

/// Studio couldn't send one deletion record of each shared group, and
/// Workshop applied the others and deleted its notes.
fn not_sent(_: Op, computer: &str) -> Result<Vec<u8>, CallError> {
    if computer == A {
        known(
            A,
            json!([
                issued("memories_shared", [26, 0, 25, 1]),
                issued("answers_shared", [3, 0, 2, 1]),
            ]),
        )
    } else {
        known(
            B,
            json!([
                received("memories_shared", 25, 0),
                received("answers_shared", 2, 0),
                deleted("notes", 2, 0),
            ]),
        )
    }
}

/// The shared records went everywhere, but both computers' reviews of
/// their notes expired before the request came.
fn expired(_: Op, computer: &str) -> Result<Vec<u8>, CallError> {
    if computer == A {
        known(
            A,
            json!([
                issued("memories_shared", [26, 0, 26, 0]),
                issued("answers_shared", [3, 0, 3, 0]),
                verdict("notes", "review_expired"),
            ]),
        )
    } else {
        known(
            B,
            json!([
                received("memories_shared", 26, 0),
                received("answers_shared", 3, 0),
                verdict("notes", "review_expired"),
            ]),
        )
    }
}

/// Studio kept one memory that changed since the review, and Workshop's
/// read got no answer.
fn unconfirmed(_: Op, computer: &str) -> Result<Vec<u8>, CallError> {
    if computer == A {
        known(
            A,
            json!([
                issued("memories_shared", [25, 1, 25, 0]),
                issued("answers_shared", [3, 0, 3, 0]),
            ]),
        )
    } else {
        Err(CallError::NotSent("lost".into()))
    }
}

/// The surface of the dialog is `width` points wide, centred across the
/// window, standing `down` it, and inside the frame's margin on every side.
fn assert_framed(rt: &Runtime<App>, size: (f32, f32), width: f32, down: Down, what: &str) {
    let surface = rect_of(rt, SURFACE).expect("the dialog is drawn");
    let [x, y, w, h] = surface;
    assert!(
        (w - width).abs() < 0.5,
        "{what}: the dialog is {w} wide, not {width}"
    );
    assert!(
        (x + w / 2. - size.0 / 2.).abs() < 1.,
        "{what}: {surface:?} is not centred across"
    );
    match down {
        Down::Centred => assert!(
            (y + h / 2. - size.1 / 2.).abs() < 1.,
            "{what}: {surface:?} is not centred down"
        ),
        Down::Tenth => assert!(
            (y - size.1 / 10.).abs() < 1.,
            "{what}: {surface:?} does not stand a tenth of the window down"
        ),
    }
    let margin = (size.0 - 2. * MARGIN, size.1 - 2. * MARGIN);
    assert!(
        inside([x - MARGIN, y - MARGIN, w, h], margin),
        "{what}: {surface:?} runs into the window's margin"
    );
}

/// Where a dialog stands down the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Down {
    /// Its middle at the window's middle: the review and the results.
    Centred,
    /// Its top a tenth of the window's height down, as the app's other
    /// short dialogs stand: a stop and an unknown outcome.
    Tenth,
}

/// `rect` lies within a window of `size`.
fn inside([x, y, w, h]: [f32; 4], (width, height): (f32, f32)) -> bool {
    x >= -0.5 && y >= -0.5 && x + w <= width + 0.5 && y + h <= height + 0.5
}

/// Picks one element out of the window's elements.
type Find = Box<dyn Fn(&[ElementInfo]) -> Option<usize>>;

fn by_key(key: &str) -> Find {
    let key = key.to_owned();
    Box::new(move |elements| {
        elements
            .iter()
            .position(|e| !e.exiting && e.key.as_deref() == Some(key.as_str()))
    })
}

/// The last element showing `words`: equal words in two computers'
/// sections name the later one.
fn by_words(words: &str) -> Find {
    let words = words.to_owned();
    Box::new(move |elements| {
        elements
            .iter()
            .rposition(|e| !e.exiting && e.text.as_deref() == Some(words.as_str()))
    })
}

/// Scrolls the dialog's body by the wheel until the element `key` is
/// wholly in sight.
fn reveal(rt: &mut Runtime<App>, key: &str) {
    reveal_found(rt, key, &by_key(key));
}

/// Scrolls the dialog's body by the wheel until the element `find` picks,
/// called `what`, is wholly in sight, and returns where it is drawn.
fn reveal_found(rt: &mut Runtime<App>, what: &str, find: &Find) -> [f32; 4] {
    for _ in 0..160 {
        let elements = rt.elements();
        let shown = &elements[find(&elements).unwrap_or_else(|| panic!("{what} is drawn"))];
        if whole(shown) {
            return shown.rect;
        }
        let body = control(&elements, BODY).expect("the dialog's body").rect;
        let below = shown.rect[1] + shown.rect[3] > body[1] + body[3];
        let (x, y) = (body[0] + body[2] / 2., body[1] + body[3] / 2.);
        rt.wheel(x, y, if below { -40. } else { 40. });
        settle(rt, 2);
    }
    panic!("{what} never came wholly into sight");
}

/// The last of the review's warnings, as drawn: records that stay
/// whatever is chosen, or messages still waiting to send.
fn last_warning(shown: &Shown) -> Option<String> {
    let Shown::Review { sections, .. } = shown else {
        return None;
    };
    sections
        .iter()
        .flat_map(|s| &s.rows)
        .filter_map(|row| match row {
            Row::Warning(words) => Some(words.clone()),
            Row::Records(Records::Counted {
                notice: Some(words),
                ..
            }) => Some(words.clone()),
            _ => None,
        })
        .next_back()
}

/// At the smallest window: the foot is wholly in the window from the
/// start, and each end of the body (what stays, the last
/// warning, the last checkbox, the last group of the results or the words
/// of a stop) can be scrolled wholly into sight above it.
fn assert_ends_in_sight(host: &mut Host, state: State, size: (f32, f32), what: &str) {
    let elements = host.rt.elements();
    let foot = control(&elements, FOOT)
        .expect("the dialog has a foot")
        .clone();
    assert!(
        whole(&foot) && inside(foot.rect, size),
        "{what}: the foot is cut off at {:?}",
        foot.rect
    );
    let mut ends: Vec<(String, Find)> = Vec::new();
    let shown = host.shown();
    match &shown {
        Shown::Review { .. } => {
            if state.ready() {
                ends.push(("what stays".into(), by_words("What its chats cost, your answers to its Fonsos’ questions, and their boards. A chat that changes before it’s deleted stays, too.")));
            }
            if let Some(warning) = last_warning(&shown) {
                ends.push((
                    format!("the last warning \"{warning}\""),
                    by_words(&warning),
                ));
            }
            let last = checkboxes(&host.rt)
                .pop()
                .expect("the review offers a choice");
            ends.push((format!("the last checkbox {last}"), by_key(&last)));
        }
        Shown::Removed(results) => {
            let last = format!("removal-results-section-{}", results.sections.len() - 1);
            ends.push((last.clone(), by_key(&last)));
        }
        Shown::Stopped { text, .. } => ends.push((text.clone(), by_words(text))),
        Shown::Unknown { text, .. } => ends.push(((*text).into(), by_words(text))),
        other => panic!("{what}: no state to check in {other:?}"),
    }
    for (end, find) in ends {
        let rect = reveal_found(&mut host.rt, &end, &find);
        assert!(inside(rect, size), "{what}: {end} lies outside the window");
        assert!(
            rect[1] + rect[3] <= foot.rect[1] + 0.5,
            "{what}: {end} at {rect:?} runs under the foot at {:?}",
            foot.rect
        );
        assert_eq!(
            rect_of(&host.rt, FOOT),
            Some(foot.rect),
            "{what}: the foot moved while the body scrolled"
        );
    }
}

/// One colour drawn on the dialog, against what is drawn behind it.
struct Measure {
    what: String,
    /// Text, an icon, a checkbox's edge, or a control the person can't
    /// press now, whose words WCAG leaves out of its contrast rule.
    kind: &'static str,
    /// The colour as the element names it, before it is laid over what is
    /// behind it.
    drawn: Color,
    ink: Color,
    ground: Color,
    ratio: f32,
    need: f32,
}

/// Every colour drawn on the dialog's surface that must stand out from
/// what is behind it: words at 4.5:1, icons and checkbox edges at 3:1, as
/// WCAG asks of text and of the parts of controls and pictures. A
/// translucent colour is laid over what is behind it by mixing the
/// channels in proportion to its alpha, in linear light (see `over`).
fn measure(rt: &Runtime<App>, what: &str) -> Vec<Measure> {
    let elements = rt.elements();
    let by_path: HashMap<&str, &ElementInfo> = elements
        .iter()
        .filter(|e| !e.exiting)
        .map(|e| (e.path.as_str(), e))
        .collect();
    let surface = control(&elements, SURFACE).expect("the dialog is drawn");
    let inside = format!("{}/", surface.path);
    let boxes: Vec<String> = elements
        .iter()
        .filter(|e| !e.exiting && e.role == "checkbox")
        .map(|e| format!("{}/", e.path))
        .collect();
    let mut measured = Vec::new();
    let mut push = |e: &ElementInfo, kind, ink: Color, ground: Color, need| {
        let name = e
            .text
            .clone()
            .or_else(|| e.key.clone())
            .unwrap_or_else(|| e.path.rsplit('/').next().unwrap_or_default().to_owned());
        let drawn = ink;
        let ink = over(ink, ground);
        measured.push(Measure {
            what: format!("{what}: {name}"),
            kind,
            drawn,
            ink,
            ground,
            ratio: contrast(ink, ground),
            need,
        });
    };
    for e in elements
        .iter()
        .filter(|e| !e.exiting && e.path.starts_with(&inside) && e.rect[2] > 0.5 && e.rect[3] > 0.5)
    {
        if let Some(ink) = e.text_color {
            let ground = ground(&by_path, &e.path, true);
            let (kind, need) = match (&e.text, e.disabled) {
                (_, true) => ("disabled", 0.),
                (Some(_), false) => ("text", 4.5),
                (None, false) => ("icon", 3.),
            };
            push(e, kind, ink.alpha(ink.a * e.opacity), ground, need);
        }
        if boxes.iter().any(|b| e.path.starts_with(b.as_str())) {
            let outside = ground(&by_path, &e.path, false);
            // An unchecked box is its edge; a checked one is its fill.
            match (e.border_color, e.effective_fill) {
                (Some(edge), _) => push(e, "checkbox edge", edge, outside, 3.),
                (None, Some(fill)) => push(e, "checkbox fill", fill, outside, 3.),
                (None, None) => {}
            }
        }
    }
    measured
}

/// What is drawn behind the element at `path`: the fills of its ancestors,
/// and its own with `own`, laid over one another down to the nearest one
/// that is opaque.
fn ground(by_path: &HashMap<&str, &ElementInfo>, path: &str, own: bool) -> Color {
    let parent = |p: &str| p.rfind('/').map(|at| p[..at].to_owned());
    let mut at = if own {
        Some(path.to_owned())
    } else {
        parent(path)
    };
    let mut layers = Vec::new();
    while let Some(p) = at {
        if let Some(e) = by_path.get(p.as_str())
            && let Some(fill) = e.effective_fill
        {
            let fill = fill.alpha(fill.a * e.opacity);
            if fill.a > 0. {
                layers.push(fill);
                if fill.a >= 0.999 {
                    break;
                }
            }
        }
        at = parent(&p);
    }
    layers
        .into_iter()
        .rev()
        .fold(Color::WHITE, |behind, layer| over(layer, behind))
}

/// `top` laid over `ground` in linear light.
fn over(top: Color, ground: Color) -> Color {
    let t = top.a.clamp(0., 1.);
    let mix = |a: f32, b: f32| b + (a - b) * t;
    Color {
        r: mix(top.r, ground.r),
        g: mix(top.g, ground.g),
        b: mix(top.b, ground.b),
        a: 1.,
    }
}

/// The WCAG contrast ratio of two opaque colours.
fn contrast(a: Color, b: Color) -> f32 {
    let (a, b) = (a.luminance(), b.luminance());
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The lowest ratio of each kind of colour on each ground, for the record.
fn lowest(measured: &[Measure]) -> Vec<String> {
    let mut lowest: Vec<(String, f32, String)> = Vec::new();
    for m in measured {
        let pair = format!("{} {} on {}", m.kind, m.ink.hex(), m.ground.hex());
        match lowest.iter_mut().find(|(p, _, _)| *p == pair) {
            Some(held) if m.ratio < held.1 => *held = (pair, m.ratio, m.what.clone()),
            Some(_) => {}
            None => lowest.push((pair, m.ratio, m.what.clone())),
        }
    }
    lowest.sort_by(|a, b| a.1.total_cmp(&b.1));
    lowest
        .into_iter()
        .map(|(pair, ratio, what)| format!("{ratio:5.2}:1  {pair}  ({what})"))
        .collect()
}

/// A review with Remove offered for nothing checked: the services answered
/// as recorded and then changed by `tweak`, and the preview of nothing
/// checked matched.
fn ready(size: (f32, f32), tweak: Tweak) -> Host {
    let mut host = Host::new(size, Look::Light, 1.);
    host.open(opening());
    host.reviews(tweak);
    host.preview();
    host
}

/// Answers the four reviews as recorded, except the one of `service` on
/// `computer`, which gets `odd`.
fn reviews_but(
    host: &mut Host,
    computer: &str,
    service: &str,
    odd: fn(&Read) -> Result<Vec<u8>, CallError>,
) {
    let (odd_ones, reads): (Vec<Read>, Vec<Read>) = host
        .recorder
        .reads()
        .into_iter()
        .partition(|read| read.computer == computer && module(&read.request) == service);
    assert_eq!(reads.len(), 3, "both services on both computers");
    host.answer(reads, |read| Ok(reviewed(read)));
    host.answer(odd_ones, odd);
}

/// The parameters of the removal built from `preview`'s request, with the
/// combined preview's own digest and `key`.
fn removal(preview: &Request, key: &str) -> Value {
    json!({
        "project_id": "notes",
        "owners": preview.params()["owners"],
        "plan_digest": "b".repeat(64),
        "request_key": key,
    })
}

/// The count is spoken with Remove, but isn't drawn next to it.
fn count_of(rt: &Runtime<App>) -> Option<String> {
    let elements = rt.elements();
    let label = control(&elements, CONFIRM)?.label.as_deref()?;
    let (_, count) = label.split_once(". ")?;
    count
        .strip_suffix(". This computer asks you to verify it’s you.")
        .map(str::to_owned)
}

/// The spoken count and the visible words of Remove.
fn footer(rt: &Runtime<App>) -> (String, String) {
    (
        count_of(rt).expect("Remove names the count and verification"),
        words_of(rt, CONFIRM).expect("Remove is drawn"),
    )
}

fn closed(rt: &Runtime<App>) -> bool {
    rt.state.windows.first().dialog.is_none()
}

fn tab(rt: &mut Runtime<App>) {
    rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods::default(),
    });
    settle(rt, 2);
}

/// Space, down and up, on whatever holds the keyboard.
fn space(rt: &mut Runtime<App>) {
    let space = || KeyEvent {
        key: Key::Text(" ".into()),
        mods: Mods::default(),
    };
    rt.key(space());
    rt.key_up(space());
    rt.frame(0.);
}

/// Another dialog opens over the review, and the window tells the review.
fn cover(host: &mut Host) {
    host.rt.update(|s, tx| {
        s.cover_with_reader(
            tx.window_key(),
            Dialog::SettingsProtection("lock".into()),
            None,
        );
        review::in_window(s, tx.window_key())
            .expect("the review is under the cover")
            .update(|editor| editor.cover());
    });
    host.rt.frame(0.);
}

/// The dialog over the review closes, and the window tells the review.
fn uncover(host: &mut Host) {
    host.rt.update(|s, tx| {
        s.close_dialog(tx.window_key());
        assert!(matches!(
            s.windows.first().dialog.as_ref(),
            Some(Dialog::RemovalReview(_))
        ));
        review::in_window(s, tx.window_key())
            .expect("the review is on top again")
            .update(|editor| editor.uncover());
    });
    host.rt.frame(0.);
}

/// Each status read as its operation, computer and parameters, in one order.
fn sorted(mut reads: Vec<(Op, String, Value)>) -> Vec<(Op, String, Value)> {
    reads.sort_by_key(|(op, computer, _)| (op.name(), computer.clone()));
    reads
}

fn status_reads(reads: &[Read]) -> Vec<(Op, String, Value)> {
    sorted(
        reads
            .iter()
            .map(|r| {
                (
                    r.request.op(),
                    r.computer.clone(),
                    r.request.params().clone(),
                )
            })
            .collect(),
    )
}

/// The review stopped with `text`: the project's name, the words, and
/// the expected actions in the foot. Close shuts it, and nothing was ever sent or
/// authorised.
fn assert_stopped(host: &mut Host, text: &str, actions: &[&str]) {
    until(&mut host.rt, |rt| top_of(rt, text).is_some());
    assert!(
        top_of(&host.rt, "field-notes").is_some(),
        "{text}: the project is named"
    );
    assert_eq!(foot_controls(&host.rt), actions, "{text}: footer actions");
    let close = actions.last().unwrap();
    assert_eq!(words_of(&host.rt, close).as_deref(), Some("Close"));
    assert!(checkboxes(&host.rt).is_empty(), "{text}: nothing to choose");
    assert!(
        host.recorder.reads().is_empty(),
        "{text}: nothing more is read"
    );
    press(&mut host.rt, close);
    until(&mut host.rt, closed);
    assert!(
        host.recorder.writes().is_empty(),
        "{text}: nothing was sent"
    );
    assert!(
        crate::gate::take_authorized().is_empty(),
        "{text}: nothing was authorised"
    );
}

/// Every group of the results is drawn in the words the results model
/// gives (`words::status` for each line): the title, each section's
/// heading, each group's status line and its mark.
fn assert_lines(host: &mut Host, what: &str) {
    let Shown::Removed(results) = host.shown() else {
        panic!("{what}: the results are shown");
    };
    assert!(top_of(&host.rt, &results.title).is_some());
    assert!(top_of(&host.rt, results.subtitle).is_some());
    let elements = host.rt.elements();
    let drawn = |words: &str| {
        elements
            .iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some(words))
    };
    for section in &results.sections {
        assert!(drawn(&section.heading), "{what}: {}", section.heading);
        for entry in &section.entries {
            let line = words::status(entry);
            assert!(drawn(&line), "{what}: the line \"{line}\" is drawn");
            if let Some(mark) = entry.mark.text() {
                assert!(drawn(&mark), "{what}: the mark \"{mark}\" is drawn");
            }
        }
    }
}

#[test]
fn a_records_review_without_choices_does_not_show_what_stays() {
    let host = ready(SIZES[0], |_, service, result| {
        result["groups"] = json!([]);
        if service == "magic-context" {
            result["sharing"] = json!("off");
        }
    });
    assert!(top_of(&host.rt, "1 quick session is still in use and will stay.").is_some());
    assert!(checkboxes(&host.rt).is_empty());
    assert!(top_of(&host.rt, "What stays").is_none());
    assert_eq!(
        footer(&host.rt),
        (
            "No data selected for deletion".into(),
            "Remove project".into()
        )
    );
}

#[test]
fn every_state_stands_centred_at_its_width_with_its_foot_and_ends_in_sight() {
    for size in SIZES {
        for state in State::ALL {
            let mut host = stage(state, size, Look::Light, 1.);
            let what = format!("{} at {}x{}", state.name(), size.0, size.1);
            let width = if state.removed() { 620. } else { 520. };
            assert_framed(&host.rt, size, width, state.down(), &what);
            let elements = host.rt.elements();
            let foot = control(&elements, FOOT).expect("the dialog has a foot");
            assert!(
                whole(foot) && inside(foot.rect, size),
                "{what}: the foot is cut off"
            );
            if size == SIZES[0] {
                assert_ends_in_sight(&mut host, state, size, &what);
            }
        }
    }
    // A window narrower than the dialog and the frame's margins narrows it.
    for (state, size) in [
        (State::Initial, (540., 640.)),
        (State::Results, (640., 640.)),
    ] {
        let host = stage(state, size, Look::Light, 1.);
        let what = format!("{} at {}x{}", state.name(), size.0, size.1);
        assert_framed(&host.rt, size, size.0 - 2. * MARGIN, Down::Centred, &what);
    }
}

#[test]
fn a_stop_and_an_unknown_outcome_stand_near_the_top_with_their_words_under_the_head() {
    let size = SIZES[0];
    for (state, words) in [(State::Stopped, UNANSWERED_STOP), (State::Unknown, UNKNOWN)] {
        let host = stage(state, size, Look::Light, 1.);
        let what = state.name();
        let [_, top, _, _] = rect_of(&host.rt, SURFACE).expect("the dialog is drawn");
        // A tenth of 640 points down, not the 200-odd points a centred short dialog
        // would stand at.
        assert!(
            (top - 64.).abs() < 1.,
            "{what}: the dialog's top is at {top}, not 64"
        );
        let [_, head_y, _, head_h] = rect_of(&host.rt, "dialog-head").expect("the head");
        let name = top_of(&host.rt, "field-notes").expect("the project is named");
        // The body's 16-point padding and the heading's own leading.
        let gap = name - (head_y + head_h);
        assert!(
            (0. ..=24.).contains(&gap),
            "{what}: the project's name stands {gap} below the head"
        );
        let sentence = top_of(&host.rt, words).expect("the stop's words are drawn");
        assert!(sentence > name, "{what}: the words follow the name");
    }
}

#[test]
fn everything_on_the_dialog_stands_out_from_its_ground_in_both_looks() {
    let mut measured = Vec::new();
    for look in Look::BOTH {
        for state in State::ALL {
            let host = stage(state, SIZES[1], look, 1.);
            let found = measure(&host.rt, &format!("{} {}", look.name(), state.name()));
            // A known shortfall, kept apart: an unchecked box's edge is the
            // app's one checkbox style, ink at a quarter of its strength
            // (`Palette::control_rule`), and stands out about 1.3:1 where
            // 3:1 is asked. Every other screen with a checkbox draws the
            // same edge, so it is changed for all of them at once, not
            // here. Once it changes, these assertions fail: then check the
            // edge with everything else below.
            let edge = host.rt.state.palette.control_rule;
            for m in found.iter().filter(|m| m.kind == "checkbox edge") {
                assert_eq!(m.drawn, edge, "{}: the edge's colour changed", m.what);
                assert!(
                    m.ratio < m.need,
                    "{}: the edge now stands out {:.2}:1",
                    m.what,
                    m.ratio
                );
            }
            measured.extend(found);
        }
    }
    for kind in ["text", "icon", "checkbox edge", "checkbox fill"] {
        assert!(
            measured.iter().any(|m| m.kind == kind),
            "no {kind} was measured"
        );
    }
    println!(
        "The lowest contrast of each colour on each ground:\n{}",
        lowest(&measured).join("\n")
    );
    let faint: Vec<Measure> = measured
        .into_iter()
        .filter(|m| m.kind != "checkbox edge" && m.ratio < m.need)
        .collect();
    assert!(
        faint.is_empty(),
        "these colours stand out too little:\n{}",
        lowest(&faint).join("\n")
    );
}

/// The words a review stops with, and how a test brings it there.
type StopCase = (&'static str, fn(&mut Host));

#[test]
fn every_stop_says_why_beside_its_actions_and_sends_nothing() {
    let cases: [StopCase; 13] = [
        // This computer, which serves the review, isn't among the members.
        (ROSTER_STOP, |host| {
            let members = vec![member(B, "Workshop")];
            host.open(opening_of(1, members, keys(&Arc::default())));
        }),
        // Workshop's name can't be read.
        (ROSTER_STOP, |host| {
            let nameless = Member {
                id: B.into(),
                name: None,
            };
            let members = vec![member(A, "Studio"), nameless];
            host.open(opening_of(1, members, keys(&Arc::default())));
        }),
        // Workshop's Magic Context refuses, answers for another computer,
        // or doesn't answer.
        (WORKSHOP_REFUSED, |host| {
            host.open(opening());
            reviews_but(host, B, "magic-context", |_| refusal("unknown_op"));
        }),
        (WORKSHOP_REFUSED, |host| {
            host.open(opening());
            reviews_but(host, B, "magic-context", |read| {
                let mut body: Value = serde_json::from_slice(&reviewed(read)).unwrap();
                body["result"]["computer"] = json!(A);
                Ok(serde_json::to_vec(&body).unwrap())
            });
        }),
        (UNANSWERED_STOP, |host| {
            host.open(opening());
            reviews_but(host, B, "magic-context", |_| {
                Err(CallError::NotSent("lost".into()))
            });
        }),
        // Once Remove was offered: the review expires, the registry no
        // longer lists the project, the connection or the membership
        // changes.
        (EXPIRED_STOP, |host| {
            host.open(opening());
            host.reviews(as_recorded);
            host.preview();
            host.hosted(|hosted| hosted.tick(EXPIRES));
        }),
        (CHANGED_STOP, |host| {
            host.open(opening());
            host.reviews(as_recorded);
            host.preview();
            let gone: Listing =
                serde_json::from_value(json!({"workspaces": [], "projects": []})).unwrap();
            host.hosted(|hosted| hosted.update(|editor| editor.registry(&gone)));
        }),
        (ROSTER_STOP, |host| {
            host.open(opening());
            host.reviews(as_recorded);
            host.preview();
            let link = Link {
                computer: A.into(),
                epoch: 8,
            };
            host.hosted(|hosted| hosted.update(|editor| editor.link(link)));
        }),
        (ROSTER_STOP, |host| {
            host.open(opening());
            host.reviews(as_recorded);
            host.preview();
            let roster = Roster {
                link: Link {
                    computer: A.into(),
                    epoch: 7,
                },
                members: vec![member(A, "Studio"), member(B, "Garage")],
            };
            host.hosted(|hosted| hosted.update(|editor| editor.roster(roster)));
        }),
        // The registry's answers to the combined preview: a Fonso works
        // on the project, no one can confirm here, a reply missing what
        // the confirmation shows, and no answer.
        (
            "A Fonso still works here. Move or retire it before removing this registration.",
            |host| {
                host.open(opening());
                host.reviews(as_recorded);
                let read = host.previews().pop().unwrap();
                host.answer(vec![read], |_| {
                    bytes(&json!({"code": "bound_by_live_agent", "message": "busy",
                        "detail": {"agent_ids": ["agent_0000000000000011"]}}))
                });
            },
        ),
        (
            "This computer couldn’t ask you to verify it’s you. Nothing was removed.",
            |host| {
                host.open(opening());
                host.reviews(as_recorded);
                let read = host.previews().pop().unwrap();
                host.answer(vec![read], |_| refusal("operator_presence_unavailable"));
            },
        ),
        (STUDIO_REFUSED, |host| {
            host.open(opening());
            host.reviews(as_recorded);
            let read = host.previews().pop().unwrap();
            host.answer(vec![read], |read| {
                let mut reply: Value = serde_json::from_slice(&previewed(&read.request)).unwrap();
                reply["result"]
                    .as_object_mut()
                    .unwrap()
                    .remove("operator_summary");
                Ok(serde_json::to_vec(&reply).unwrap())
            });
        }),
        (STUDIO_UNANSWERED, |host| {
            host.open(opening());
            host.reviews(as_recorded);
            let read = host.previews().pop().unwrap();
            host.answer(vec![read], |_| {
                Err(CallError::OutcomeUnknown("lost".into()))
            });
        }),
    ];
    for (text, drive) in cases {
        let mut host = Host::new(SIZES[0], Look::Light, 1.);
        drive(&mut host);
        let actions = if [
            ROSTER_STOP,
            WORKSHOP_REFUSED,
            STUDIO_REFUSED,
            UNANSWERED_STOP,
            STUDIO_UNANSWERED,
        ]
        .contains(&text)
        {
            &NEW_REVIEW_ACTIONS[..]
        } else {
            &[CLOSE]
        };
        assert_stopped(&mut host, text, actions);
    }
}

#[test]
fn shared_records_name_their_computers_only_when_fewer_than_all_share() {
    let host = ready(SIZES[1], as_recorded);
    assert!(top_of(&host.rt, "On both computers").is_some());
    drop(host);

    // Workshop has sharing off. It is still read and offers its own
    // records, but it receives no shared deletion.
    let mut host = ready(SIZES[1], workshop_alone);
    let heading = "Shared records · Studio · This computer";
    assert!(top_of(&host.rt, heading).is_some());
    assert!(top_of(&host.rt, "On both computers").is_none());
    host.press(SHARED_MEMORIES);
    host.press(NOTES_THERE);
    let request = host.preview();
    let off: Value = serde_json::from_str(SHARING_OFF).unwrap();
    let mut notes = owner(B, "magic-context", "this_computer", &["notes"]);
    notes["review_digest"] = off["result"]["review_digest"].clone();
    assert_eq!(
        request.params(),
        &json!({"project_id": "notes", "owners": [
            shared_owner(&["memories_shared"], &[A]),
            owner(A, "magic-context", "this_computer", &[]),
            owner(A, "prefrontal", "this_computer", &[]),
            notes,
            owner(B, "prefrontal", "this_computer", &[]),
        ]})
    );
    let write = host.remove();
    assert_eq!(write.request.params(), &removal(&request, "key-2"));
    assert_eq!(host.complete(write, receipt()), Completed::Removed);
    let receipt_id = json!({"removal_id": RECEIPT});
    let asked = host.statuses(|_, computer| {
        if computer == A {
            known(A, json!([issued("memories_shared", [1, 0, 0, 0])]))
        } else {
            known(B, json!([deleted("notes", 2, 0)]))
        }
    });
    assert_eq!(
        asked,
        sorted(vec![
            (Op::McProjectRemovalStatus, A.into(), receipt_id.clone()),
            (Op::McProjectRemovalStatus, B.into(), receipt_id),
        ])
    );
    until(&mut host.rt, |rt| {
        top_of(rt, "Selected records removed").is_some()
    });
    assert!(top_of(&host.rt, heading).is_some());
    assert_lines(&mut host, "sharing on Studio alone");
    let Shown::Removed(results) = host.shown() else {
        panic!("the results are shown");
    };
    let shared = words::status(&results.sections[0].entries[0]);
    assert!(
        !shared.contains("Workshop"),
        "Workshop received nothing: {shared}"
    );
}

#[test]
fn a_shared_group_the_computers_report_differently_has_no_checkbox_and_stops_nothing_else() {
    let cases: [(Tweak, &str, &str, &str, &str); 2] = [
        (
            answers_differ,
            "saved answers",
            SHARED_MEMORIES,
            "26 memories",
            "memories_shared",
        ),
        (
            memories_differ,
            "memories",
            SHARED_ANSWERS,
            "3 saved answers",
            "answers_shared",
        ),
    ];
    for (tweak, kind, other, label, id) in cases {
        let mut host = ready(SIZES[1], tweak);
        let text =
            format!("The computers report different {kind}. These records can’t be selected.");
        assert!(top_of(&host.rt, &text).is_some(), "{text}");
        assert!(rect_of(&host.rt, SHARED).is_none(), "no box for both");
        let shared: Vec<String> = checkboxes(&host.rt)
            .into_iter()
            .filter(|key| key.starts_with("removal-check-0-"))
            .collect();
        assert_eq!(shared, [other], "the agreeing half has a box of its own");
        assert_eq!(words_of(&host.rt, other).as_deref(), Some(label));
        host.press(other);
        assert_eq!(footer(&host.rt).0, "1 group selected for deletion");
        host.press(NOTES_THERE);
        assert_eq!(
            footer(&host.rt),
            (
                "2 groups selected for deletion".into(),
                "Remove and delete selected".into()
            )
        );
        let request = host.preview();
        assert_eq!(request.params()["owners"][0], shared_owner(&[id], &[A, B]));
    }
}

#[test]
fn the_footer_counts_checked_groups_with_the_combined_box_as_two() {
    let mut host = ready(SIZES[1], shared_more);
    let none = (
        "No data selected for deletion".to_owned(),
        "Remove project".to_owned(),
    );
    let some = |count: &str| (count.to_owned(), "Remove and delete selected".to_owned());
    assert_eq!(footer(&host.rt), none);
    assert_eq!(
        words_of(&host.rt, SHARED).as_deref(),
        Some("26 memories and 3 saved answers")
    );
    host.press(NOTES_HERE);
    assert_eq!(footer(&host.rt), some("1 group selected for deletion"));
    assert!(!enabled(&host.rt, CONFIRM), "Remove waits for its preview");
    host.press(SHARED);
    assert_eq!(footer(&host.rt), some("3 groups selected for deletion"));
    host.press(NOTES_HERE);
    assert_eq!(footer(&host.rt), some("2 groups selected for deletion"));
    let request = host.preview();
    assert_eq!(
        request.params()["owners"][0],
        shared_owner(&["memories_shared", "answers_shared"], &[A, B])
    );
    host.press(SHARED);
    assert_eq!(footer(&host.rt), none);
}

#[test]
fn an_unknown_outcome_offers_try_removal_again_only_while_the_same_removal_can_go() {
    let mut host = ready(SIZES[0], shared_more);
    host.press(SHARED);
    let request = host.preview();
    assert_eq!(
        request.params()["owners"],
        json!([
            shared_owner(&["memories_shared", "answers_shared"], &[A, B]),
            owner(A, "magic-context", "this_computer", &[]),
            owner(A, "prefrontal", "this_computer", &[]),
            owner(B, "magic-context", "this_computer", &[]),
            owner(B, "prefrontal", "this_computer", &[]),
        ])
    );
    let first = host.remove();
    assert_eq!(first.request.params(), &removal(&request, "key-2"));
    let sent = first.request.body();
    let lost = || Err(CallError::OutcomeUnknown("lost".into()));
    assert_eq!(host.complete(first, lost()), Completed::Unknown);
    until(&mut host.rt, |rt| {
        top_of(rt, "The removal could not be confirmed.").is_some()
    });
    assert_eq!(UNKNOWN, "The removal could not be confirmed.");
    assert_eq!(foot_controls(&host.rt), [CLOSE, RETRY_BUTTON]);
    assert_eq!(words_of(&host.rt, RETRY_BUTTON).as_deref(), Some(TRY_AGAIN));
    assert_eq!(TRY_AGAIN, "Try removal again");
    // Nothing is sent again on its own, however long the dialog waits.
    host.hosted(|hosted| hosted.tick(NOW + 10 * INTERVAL_MS));
    assert!(host.recorder.writes().is_empty());
    assert!(host.recorder.reads().is_empty());

    // A new press sends the same removal again: the same bytes and key.
    later(&mut host.rt);
    press(&mut host.rt, RETRY_BUTTON);
    let mut writes = host.recorder.writes();
    assert_eq!(writes.len(), 1, "one press, one write");
    let again = writes.pop().unwrap();
    assert_eq!(again.request.body(), sent);
    assert_authorized(&again);
    assert_eq!(host.complete(again, lost()), Completed::Unknown);
    until(&mut host.rt, |rt| rect_of(rt, RETRY_BUTTON).is_some());

    // Over a new connection the same removal can't be sent again: Close
    // alone, and the outcome is still unknown.
    let link = Link {
        computer: A.into(),
        epoch: 8,
    };
    host.hosted(|hosted| hosted.update(|editor| editor.link(link)));
    until(&mut host.rt, |rt| rect_of(rt, RETRY_BUTTON).is_none());
    assert!(top_of(&host.rt, "The removal could not be confirmed.").is_some());
    assert_eq!(foot_controls(&host.rt), [CLOSE]);
    press(&mut host.rt, CLOSE);
    until(&mut host.rt, closed);
    assert!(host.recorder.writes().is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn a_refused_removal_is_final_and_sends_nothing_more() {
    let mut host = ready(SIZES[0], as_recorded);
    let write = host.remove();
    assert_eq!(
        host.complete(write, refusal("operator_declined")),
        Completed::Refused
    );
    let text = "Removal cancelled. Nothing was removed.";
    until(&mut host.rt, |rt| top_of(rt, text).is_some());
    assert_eq!(foot_controls(&host.rt), [CLOSE]);
    press(&mut host.rt, CLOSE);
    until(&mut host.rt, closed);
    assert!(host.recorder.writes().is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

fn removal_blocked_by(host: &mut Host, ids: Vec<String>) {
    host.open(opening());
    host.reviews(as_recorded);
    let read = host.previews().pop().unwrap();
    host.answer(vec![read], |_| {
        bytes(&json!({"code": "bound_by_live_agent", "message": "busy",
            "detail": {"agent_ids": ids}}))
    });
}

#[test]
fn removal_blocked_details_return_tab_and_escape() {
    let mut host = Host::new(SIZES[0], Look::Light, 1.);
    let ids: Vec<_> = host
        .rt
        .state
        .model
        .agents
        .iter()
        .take(2)
        .map(|a| a.id.clone())
        .collect();
    assert_eq!(ids.len(), 2);
    let duplicate = ids[1].clone();
    host.rt.update(|s, _| {
        let name = s
            .model
            .agents
            .iter()
            .find(|a| a.id == ids[0])
            .unwrap()
            .name
            .clone();
        s.model
            .agents
            .iter_mut()
            .find(|a| a.id == ids[1])
            .unwrap()
            .name = name;
    });
    removal_blocked_by(&mut host, vec![duplicate.clone()]);
    until(&mut host.rt, |rt| rect_of(rt, review::DETAILS).is_some());
    until(&mut host.rt, |rt| {
        keys::focused(rt).as_deref() == Some(review::DETAILS)
    });
    tab_to(&mut host.rt, CLOSE);
    tab(&mut host.rt);
    until(&mut host.rt, |rt| {
        keys::focused(rt).as_deref() == Some(review::DETAILS)
    });
    key(&mut host.rt, Key::Enter);
    until(&mut host.rt, |rt| {
        crate::dialog::details::shown_agent(&rt.state, rt.state.windows.first_id())
            == Some(duplicate.as_str())
    });
    until(&mut host.rt, |rt| {
        rect_of(rt, crate::dialog::details::RENAME).is_some()
    });
    assert!(host.recorder.writes().is_empty());
    assert!(crate::gate::take_authorized().is_empty());

    let mut host = Host::new(SIZES[0], Look::Light, 1.);
    removal_blocked_by(&mut host, vec![duplicate]);
    until(&mut host.rt, |rt| rect_of(rt, review::DETAILS).is_some());
    key(&mut host.rt, Key::Escape);
    until(&mut host.rt, closed);
    assert!(host.recorder.writes().is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn removal_blocked_by_a_paired_fonso_opens_its_details() {
    let mut host = Host::new(SIZES[0], Look::Light, 1.);
    let id = host.rt.state.model.agents[0].id.clone();
    host.rt.update(|s, _| {
        let place = crate::source::reach::tests::elsewhere(&id, "paired-box", "Workshop");
        s.data
            .links
            .stand_in(&[("paired", "paired-box")], vec![("paired".into(), None)]);
        s.data.places.by_agent.insert(id.clone(), place);
    });
    removal_blocked_by(&mut host, vec![id.clone()]);
    until(&mut host.rt, |rt| rect_of(rt, review::DETAILS).is_some());
    press(&mut host.rt, review::DETAILS);
    until(&mut host.rt, |rt| {
        crate::dialog::details::shown_agent(&rt.state, rt.state.windows.first_id())
            == Some(id.as_str())
    });
    assert!(host.recorder.writes().is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn removal_archived_blocker_opens_its_exact_fleet_card() {
    let mut host = Host::new(SIZES[0], Look::Light, 1.);
    let id = host.rt.state.model.agents[0].id.clone();
    let name = host.rt.state.model.agents[0].name.clone();
    host.rt.update(|s, _| {
        s.windows.first_mut().rail_list.choices = vec![alfonso_core::panes::rail::Choice::Project(
            "a-different-project".into(),
        )];
        let agent = s
            .model
            .agents
            .iter_mut()
            .find(|agent| agent.id == id)
            .unwrap();
        let place = alfonso_core::model::Place {
            agent_id: id.clone(),
            status: "archived".into(),
            holder_name: None,
            holder_box: None,
            archive_id: Some("the-exact-archive".into()),
            archived_on: None,
            archived_on_name: Some("Workshop".into()),
            stale: false,
            moving: None,
        };
        agent.place = Some(place.clone());
        s.data.places.by_agent.insert(id.clone(), place);
    });
    removal_blocked_by(&mut host, vec![id.clone()]);
    let message = format!(
        "{name} is archived, but still belongs to this project. Bring {name} back to move it, or retire it. Nothing was removed."
    );
    until(&mut host.rt, |rt| top_of(rt, &message).is_some());
    assert!(top_of(&host.rt, &format!("Show {name} in Fleet")).is_some());
    until(&mut host.rt, |rt| {
        keys::focused(rt).as_deref() == Some(review::DETAILS)
    });
    key(&mut host.rt, Key::Enter);
    until(&mut host.rt, |rt| {
        let window = rt.state.windows.first_id();
        rt.state
            .shown_panes(window)
            .into_iter()
            .any(|(pane, component)| {
                component == crate::views::Component::Fleet
                    && crate::panes::fleet::archived::picked_in(
                        &rt.state,
                        window,
                        pane,
                        "the-exact-archive",
                    )
            })
    });
    assert!(host.rt.state.windows.first().rail_list.is_all());
    assert!(host.recorder.writes().is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn removal_with_multiple_or_unknown_blockers_offers_no_details() {
    for multiple in [false, true] {
        let mut host = Host::new(SIZES[0], Look::Light, 1.);
        let ids = if multiple {
            host.rt
                .state
                .model
                .agents
                .iter()
                .take(2)
                .map(|agent| agent.id.clone())
                .collect()
        } else {
            vec!["unknown".to_owned()]
        };
        removal_blocked_by(&mut host, ids);
        until(&mut host.rt, |rt| {
            top_of(
                rt,
                "A Fonso still works here. Move or retire it before removing this registration.",
            )
            .is_some()
        });
        assert!(rect_of(&host.rt, review::DETAILS).is_none());
        assert_eq!(foot_controls(&host.rt), [CLOSE]);
    }
}

#[test]
fn a_return_on_the_dialog_itself_closes_it_and_removes_nothing() {
    let mut host = ready(SIZES[0], as_recorded);
    host.rt.update(|_, tx| crate::ui::focus(tx, SURFACE));
    settle(&mut host.rt, 2);
    assert_eq!(keys::focused(&host.rt).as_deref(), Some(SURFACE));
    key(&mut host.rt, Key::Enter);
    until(&mut host.rt, closed);
    assert!(host.recorder.writes().is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn the_keyboard_reaches_every_checkbox_in_order_and_presses_the_one_it_holds() {
    let mut host = Host::new(SIZES[0], Look::Light, 1.);
    host.open(opening());
    host.reviews(as_recorded);
    // The preview of nothing checked is out, and stays unanswered for now.
    let first = host.previews().pop().expect("the first preview");
    until(&mut host.rt, |rt| !checkboxes(rt).is_empty());
    let drawn = checkboxes(&host.rt);

    // Tab goes round the dialog: every checkbox in the order drawn, each
    // scrolled wholly into sight as it takes the keyboard, then Cancel.
    // Remove waits for its preview and takes no keyboard.
    let mut reached: Vec<String> = Vec::new();
    for _ in 0..80 {
        tab(&mut host.rt);
        let Some(at) = keys::focused(&host.rt) else {
            continue;
        };
        if at.starts_with("removal-check-") {
            let elements = host.rt.elements();
            let held = control(&elements, &at).unwrap();
            assert!(whole(held), "{at} holds the keyboard out of sight");
        }
        if reached.contains(&at) {
            break;
        }
        reached.push(at);
    }
    let stops: Vec<&String> = reached
        .iter()
        .filter(|key| key.starts_with("removal-check-") || *key == CLOSE || *key == CONFIRM)
        .collect();
    let mut want = drawn.clone();
    want.push(CLOSE.into());
    assert_eq!(stops, want.iter().collect::<Vec<_>>());

    // Space checks the box that holds the keyboard and Return unchecks it;
    // the keyboard stays on it though the box is drawn anew each time.
    tab_to(&mut host.rt, SHARED_MEMORIES);
    space(&mut host.rt);
    until(&mut host.rt, |rt| {
        count_of(rt).as_deref() == Some("1 group selected for deletion")
    });
    let checked = |host: &mut Host| {
        host.hosted(|hosted| hosted.update(|editor| editor.checked(A, GroupId::MemoriesShared)))
    };
    assert!(checked(&mut host));
    assert_eq!(keys::focused(&host.rt).as_deref(), Some(SHARED_MEMORIES));
    key(&mut host.rt, Key::Enter);
    until(&mut host.rt, |rt| {
        count_of(rt).as_deref() == Some("No data selected for deletion")
    });
    assert!(!checked(&mut host));
    assert_eq!(keys::focused(&host.rt).as_deref(), Some(SHARED_MEMORIES));

    // Each change asked again. The replies to the previews given up come
    // first, the first one looking just like the reply the newest expects:
    // neither arms Remove.
    let mut previews = host.previews();
    assert_eq!(previews.len(), 2, "each change asked for a new preview");
    let newest = previews.pop().unwrap();
    let middle = previews.pop().unwrap();
    assert_ne!(middle.request, first.request);
    assert_eq!(newest.request, first.request);
    for given_up in [first, middle] {
        let reply = previewed(&given_up.request);
        assert_eq!(
            host.hosted(|hosted| hosted.answer(given_up.ticket, Ok(reply), NOW)),
            Answered::Stale
        );
        assert!(!enabled(&host.rt, CONFIRM), "a reply given up arms nothing");
    }
    let request = newest.request.clone();
    host.answer(vec![newest], |read| Ok(previewed(&read.request)));
    until(&mut host.rt, |rt| enabled(rt, CONFIRM));

    // Return on Remove sends the removal of exactly what was previewed.
    tab_to(&mut host.rt, CONFIRM);
    key(&mut host.rt, Key::Enter);
    let mut writes = host.recorder.writes();
    assert_eq!(writes.len(), 1, "one press, one write");
    let write = writes.pop().unwrap();
    assert_authorized(&write);
    assert_eq!(write.request.params(), &removal(&request, "key-1"));
}

#[test]
fn a_press_held_across_a_new_preview_or_a_cover_or_refused_by_the_gate_sends_nothing() {
    let mut host = ready(SIZES[0], as_recorded);
    let rect = rect_of(&host.rt, CONFIRM).unwrap();
    let (x, y) = (rect[0] + rect[2] / 2., rect[1] + rect[3] / 2.);
    let nothing_sent = |host: &mut Host, why: &str| {
        assert!(host.recorder.writes().is_empty(), "{why}: nothing was sent");
        assert!(
            crate::gate::take_authorized().is_empty(),
            "{why}: nothing was authorised"
        );
    };

    // Down on one draw. Meanwhile a choice changes and changes back (the
    // window reports it as a host would), and a new preview of the same
    // choices offers Remove again in the very same place. The release
    // sends nothing.
    host.rt.pointer_move(x, y);
    host.rt.pointer_down(x, y);
    host.rt.frame(0.);
    host.hosted(|hosted| {
        hosted.update(|editor| {
            for checked in [true, false] {
                let press = Toggle {
                    opening: editor.opening(),
                    revision: editor.revision(),
                    control: Control::Group {
                        computer: B.into(),
                        group: GroupId::Notes,
                    },
                    checked,
                };
                assert_eq!(editor.toggle(press, NOW), Pressed::Changed);
            }
        })
    });
    let request = host.preview();
    assert_eq!(rect_of(&host.rt, CONFIRM), Some(rect));
    assert_eq!(footer(&host.rt).1, "Remove project");
    host.rt.pointer_up(x, y);
    host.rt.frame(0.);
    nothing_sent(&mut host, "a press begun before the new preview");
    assert!(enabled(&host.rt, CONFIRM));

    // Down, then a dialog covers the review and the release comes under
    // it; the cover closes again.
    host.rt.pointer_down(x, y);
    host.rt.frame(0.);
    cover(&mut host);
    host.rt.pointer_up(x, y);
    host.rt.frame(0.);
    uncover(&mut host);
    until(&mut host.rt, |rt| enabled(rt, CONFIRM));
    nothing_sent(&mut host, "a press begun before a cover");

    // A window only looked at, and one raised under the press, take none.
    host.rt
        .update(|s, _| s.windows.first_mut().gate.look_only());
    later(&mut host.rt);
    press(&mut host.rt, CONFIRM);
    nothing_sent(&mut host, "a look-only window");
    assert!(
        enabled(&host.rt, CONFIRM),
        "a refused press changes nothing"
    );
    later(&mut host.rt);
    host.rt.update(|s, _| {
        let now = crate::gate::now(s);
        *s.windows.first_mut().gate = Gate::just_activated(now);
    });
    press(&mut host.rt, CONFIRM);
    nothing_sent(&mut host, "a window raised under the press");
    assert!(enabled(&host.rt, CONFIRM));

    // A fresh press on a settled window sends the removal, once.
    host.rt.update(|s, _| {
        let now = crate::gate::now(s);
        *s.windows.first_mut().gate = Gate::settled(now);
    });
    let write = host.remove();
    assert_eq!(write.request.params(), &removal(&request, "key-2"));
}

#[test]
fn reopening_the_same_project_builds_a_new_removal_with_a_new_key() {
    let made = Arc::new(AtomicU64::new(0));
    let mut host = Host::new(SIZES[0], Look::Light, 1.);
    let mut sent = Vec::new();
    for id in [1, 2] {
        let members = vec![member(A, "Studio"), member(B, "Workshop")];
        host.open(opening_of(id, members, keys(&made)));
        host.reviews(as_recorded);
        let request = host.preview();
        let write = host.remove();
        sent.push((request, write.request.params().clone()));
        assert_eq!(host.complete(write, receipt()), Completed::Removed);
        until(&mut host.rt, |rt| {
            top_of(rt, "Project removed: field-notes").is_some()
        });
        assert!(top_of(&host.rt, "Project removed. No files were deleted.").is_some());
        assert!(
            host.recorder.reads().is_empty(),
            "nothing checked, nothing to follow"
        );
        press(&mut host.rt, CLOSE);
        until(&mut host.rt, closed);
    }
    assert_eq!(sent[0].0, sent[1].0, "the same choices were previewed");
    assert_eq!(sent[0].1, removal(&sent[0].0, "key-1"));
    assert_eq!(sent[1].1, removal(&sent[1].0, "key-2"));
}

#[test]
fn status_reads_go_to_each_checked_service_where_it_deletes_one_at_a_time_while_shown() {
    let mut host = ready(SIZES[1], shared_more);
    host.press(SHARED);
    host.press(QUICK_HERE);
    host.count(A, [4, 2, 0, 3]);
    host.press(NOTES_THERE);
    let request = host.preview();
    assert_eq!(
        request.params()["owners"],
        json!([
            shared_owner(&["memories_shared", "answers_shared"], &[A, B]),
            owner(A, "magic-context", "this_computer", &[]),
            owner(A, "occipital", "this_computer", &[]),
            owner(A, "prefrontal", "this_computer", &["quick_sessions"]),
            owner(B, "magic-context", "this_computer", &["notes"]),
            owner(B, "prefrontal", "this_computer", &[]),
        ])
    );
    let write = host.remove();
    assert_eq!(write.request.params(), &removal(&request, "key-2"));
    assert_eq!(host.complete(write, receipt()), Completed::Removed);

    // The first reads go out at once, each for this removal alone: Magic
    // Context on both computers, Agent Coordination on Studio, and nothing
    // to Chat Views, none of whose groups was checked.
    let receipt_id = json!({"removal_id": RECEIPT});
    let first = host.recorder.reads();
    assert_eq!(
        status_reads(&first),
        sorted(vec![
            (Op::McProjectRemovalStatus, A.into(), receipt_id.clone()),
            (Op::McProjectRemovalStatus, B.into(), receipt_id.clone()),
            (Op::CoreProjectRemovalStatus, A.into(), receipt_id.clone()),
        ])
    );
    // While they are out, their turn coming again asks nothing more.
    host.hosted(|hosted| hosted.tick(NOW + INTERVAL_MS));
    assert!(
        host.recorder.reads().is_empty(),
        "one read per service and computer at a time"
    );
    host.answer(first, |read| in_progress(read.request.op(), &read.computer));
    until(&mut host.rt, |rt| {
        top_of(rt, "Deleting selected records").is_some()
    });
    assert!(top_of(&host.rt, words::CLOSE_TIP).is_some());
    assert!(
        top_of(
            &host.rt,
            "Workshop hasn’t received the request to delete 2 notes yet."
        )
        .is_some()
    );
    assert_lines(&mut host, "in progress");

    // The next turn comes an interval after the replies. Under a covering
    // dialog no read goes out even then; once the cover closes they do,
    // only for what hasn't settled: Studio's Magic Context has.
    let next = host
        .hosted(|hosted| hosted.update(|editor| editor.next_read_ms()))
        .expect("reads are left");
    host.hosted(|hosted| hosted.tick(next - 1));
    assert!(host.recorder.reads().is_empty(), "no read before its turn");
    cover(&mut host);
    host.hosted(|hosted| hosted.tick(next));
    assert!(host.recorder.reads().is_empty(), "no read while covered");
    uncover(&mut host);
    let again = host.recorder.reads();
    assert_eq!(
        status_reads(&again),
        sorted(vec![
            (Op::McProjectRemovalStatus, B.into(), receipt_id.clone()),
            (Op::CoreProjectRemovalStatus, A.into(), receipt_id),
        ])
    );
    host.answer(again, |read| match read.request.op() {
        Op::CoreProjectRemovalStatus => known(A, json!([deleted("quick_sessions", 1, 0)])),
        _ => known(
            B,
            json!([
                received("memories_shared", 26, 0),
                received("answers_shared", 3, 0),
                deleted("notes", 2, 0),
            ]),
        ),
    });
    until(&mut host.rt, |rt| {
        top_of(rt, "Selected records removed").is_some()
    });
    assert!(top_of(&host.rt, words::CLOSE_TIP).is_none());
    assert!(top_of(&host.rt, "2 notes deleted.").is_some());
    assert_lines(&mut host, "settled");

    // Nothing is left to read, however long the results stay open.
    assert_eq!(
        host.hosted(|hosted| hosted.update(|editor| editor.next_read_ms())),
        None
    );
    host.hosted(|hosted| hosted.tick(next + 10 * INTERVAL_MS));
    assert!(host.recorder.reads().is_empty());
    press(&mut host.rt, CLOSE);
    until(&mut host.rt, closed);
    assert!(host.recorder.writes().is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn the_wheel_brings_the_last_row_wholly_into_sight_above_the_foot() {
    let mut host = ready(SIZES[0], as_recorded);
    let last = checkboxes(&host.rt).pop().unwrap();
    assert_eq!(last, "removal-check-2-Records", "Workshop's last group");
    let elements = host.rt.elements();
    assert!(
        !whole(control(&elements, &last).unwrap()),
        "at 980 by 640 the last row starts out of sight"
    );
    let foot = rect_of(&host.rt, FOOT).unwrap();
    let body = rect_of(&host.rt, BODY).unwrap();
    let row = reveal_found(&mut host.rt, &last, &by_key(&last));
    assert!(
        row[1] >= body[1] - 0.5 && row[1] + row[3] <= foot[1] + 0.5,
        "the last row {row:?} lies between the head and the foot {foot:?}"
    );
    assert_eq!(rect_of(&host.rt, FOOT), Some(foot), "the foot stays put");
    press(&mut host.rt, &last);
    assert_eq!(footer(&host.rt).0, "1 group selected for deletion");
    assert!(host.hosted(|hosted| hosted.update(|editor| editor.checked(B, GroupId::Records))));
}

#[test]
fn each_result_shows_the_registration_its_heading_and_every_group_in_cores_words() {
    let pins: [(State, &[&str]); 4] = [
        (
            State::Progress,
            &[
                "Deleting selected records",
                words::CLOSE_TIP,
                "26 memories deleted here. Waiting for Workshop.",
                // This computer is the one deleting its quick sessions, so
                // it names them rather than waiting for itself.
                "Still deleting 1 quick session.",
                "Workshop hasn’t received the request to delete 2 notes yet.",
            ],
        ),
        (
            State::NotSent,
            &[
                "Check your other computers",
                "Two deletions couldn’t be sent and won’t be retried. If you still see \
                 field-notes on another computer, remove it there too.",
                "2 notes deleted.",
            ],
        ),
        (
            State::NothingThere,
            &[
                "Two computers kept their local records",
                "The review expired before Workshop received the request.",
            ],
        ),
        (
            State::Results,
            &[
                "Not all deletions were confirmed",
                "Workshop hasn’t confirmed whether it deleted 2 notes.",
            ],
        ),
    ];
    for (state, pinned) in pins {
        let mut host = stage(state, SIZES[1], Look::Light, 1.);
        for words in [
            "Project removed: field-notes",
            "Your files and folders are unchanged.",
        ]
        .iter()
        .chain(pinned)
        {
            assert!(
                top_of(&host.rt, words).is_some(),
                "{}: {words}",
                state.name()
            );
        }
        let working = top_of(&host.rt, words::CLOSE_TIP).is_some();
        assert_eq!(working, state == State::Progress, "{}", state.name());
        assert_lines(&mut host, state.name());
    }
}
