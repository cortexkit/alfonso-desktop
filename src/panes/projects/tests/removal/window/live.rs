//! The review run on the app's own source, from Remove project… in the
//! project's menu to the results. This computer's modules are answered by
//! recorded and synthetic replies ([`Calls`]) and each paired computer by
//! a link that records what it was asked ([`Peer`]); no daemon is
//! contacted. The switch that opens the review is on for each test's
//! thread alone.

use std::{cell::Cell, rc::Rc, sync::Mutex};

use alfonso_core::{
    one_holder::Activation,
    panes::projects::removal::served::Served,
    wire::{
        computers::{Device, Inventory},
        conn::{PairedError, PairedFailure, PairedFuture, PairedLink, PairedStream},
    },
};

use super::*;
use crate::{
    dialog::one_holder::{answer_raises, take_raised},
    panes::projects::{
        removal::switch_records_review,
        tests::computers::{FLEET, Window, listing, place},
    },
    screen_tests::quiet_motion,
    shown::Shown as Tracked,
    source::projects::{Event, removal_review::Event as ReviewEvent},
};

const C: &str = "cccccccccccccccccccccccccccccccc";
/// The registration-only review's own buttons, which the dialog also has
/// while it still reads and when the review couldn't open.
const TODAY_CONFIRM: &str = "remove-registration-confirm";
const TODAY_CLOSE: &str = "remove-registration-close";
const NOT_CONFIRMED: &str = "Not all deletions were confirmed";

type Reply = Result<Vec<u8>, CallError>;

/// A paired computer's name, its machine id, and its link if it has one.
type Linked<'a> = (&'a str, &'static str, Option<Arc<dyn PairedLink>>);

/// What this computer serves, and the connection it was learned over.
type Known = Option<(u64, Served)>;

/// The reply one of the review's first reads gets instead of its usual one.
type Failing = fn() -> Reply;

/// How a paired computer answers a request, by its module and operation.
type Answers = fn(&str, &str, &str) -> Result<Vec<u8>, PairedError>;

/// A paired computer that records each request with the module it went to:
/// two services name their reviews alike.
struct Peer {
    machine: &'static str,
    asked: Mutex<Vec<(&'static str, String)>>,
    answers: Answers,
}

impl Peer {
    fn new(machine: &'static str, answers: Answers) -> Arc<Self> {
        Arc::new(Self {
            machine,
            asked: Mutex::default(),
            answers,
        })
    }

    /// How often it was asked for something of a removal, by module and
    /// operation.
    fn asked(&self, module: &str, op: &str) -> usize {
        self.asked
            .lock()
            .unwrap()
            .iter()
            .filter(|(to, method)| *to == module && method == op)
            .count()
    }

    fn reviews(&self) -> [usize; 2] {
        ["magic-context", "prefrontal"].map(|module| self.asked(module, "project.removal_review"))
    }

    fn removal_reads(&self) -> usize {
        self.asked
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, method)| method.contains("removal"))
            .count()
    }

    fn statuses(&self) -> usize {
        self.asked("magic-context", "project.removal_status")
            + self.asked("prefrontal", "project.removal_status")
    }
}

impl PairedLink for Peer {
    fn call(
        &self,
        module: &'static str,
        body: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        let body: Value = serde_json::from_slice(&body).unwrap();
        let method = body["method"].as_str().unwrap_or_default().to_owned();
        let reply = if method.contains("removal") {
            (self.answers)(module, &method, self.machine)
        } else {
            unreachable_computer()
        };
        self.asked.lock().unwrap().push((module, method));
        Box::pin(async move { reply })
    }

    fn watch(
        &self,
        _: &'static str,
        _: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        Box::pin(async { Err(PairedError::Failed(PairedFailure::CannotBeReached)) })
    }
}

fn unreachable_computer() -> Result<Vec<u8>, PairedError> {
    Err(PairedError::Failed(PairedFailure::CannotBeReached))
}

/// Recorded reviews, and a removal the computer hasn't heard of yet.
fn answering(module: &str, method: &str, machine: &str) -> Result<Vec<u8>, PairedError> {
    Ok(match method {
        "project.removal_review" => reviewed_by(module, machine),
        "project.removal_status" => no_receipt(machine).unwrap(),
        other => panic!("not asked in these tests: {other}"),
    })
}

/// The hub's member list as this computer reads it.
fn members(ids: &[&str]) -> Reply {
    let rows: Vec<Value> = ids
        .iter()
        .map(|id| json!({"machine_id": id, "on_roster": true, "removed": false}))
        .collect();
    bytes(&json!({"result": {
        "installed_hub_id": "hub", "members": rows, "stale": false,
        "this_machine_id": A, "verified_through": 2,
    }}))
}

/// `node.self` as Entorhinal serves it, with this computer's machine id.
fn node() -> Reply {
    bytes(&json!({"result": {
        "author": "1111111111111111", "display_name": "Studio", "sharing": "enabled", "box_id": A,
    }}))
}

/// The registry's list with "field-notes" in no workspace.
fn registry(named: bool) -> Value {
    let mut list = listing(true, &[("notes", "field-notes", "/Users/ada/notes")], &[]);
    let rows = list["result"]["projects"].as_array_mut().unwrap();
    if named {
        rows.last_mut().unwrap()["workspaceId"] = Value::Null;
    } else {
        rows.pop();
    }
    list
}

/// What a test changes of this computer's own answers.
type Here = Box<dyn FnMut(Op, &Value) -> Option<Reply> + Send>;

/// The Projects place with "field-notes" picked, this computer's answers
/// and its paired computers.
struct Desk {
    w: Window,
    /// The time, which the test moves.
    clock: Rc<Cell<i64>>,
}

impl Desk {
    fn new(peers: &[(&str, &Arc<Peer>)], here: Here) -> Self {
        let linked: Vec<_> = peers
            .iter()
            .map(|(name, peer)| {
                (
                    *name,
                    peer.machine,
                    Some((*peer).clone() as Arc<dyn PairedLink>),
                )
            })
            .collect();
        Self::linked(linked, here)
    }

    /// As [`Self::new`], with each paired computer's name, machine id and
    /// link, if it has one now.
    fn linked(paired: Vec<Linked<'_>>, mut here: Here) -> Self {
        switch_records_review(true);
        answer_raises(Activation::Activated);
        take_raised();
        let clock = Rc::new(Cell::new(NOW as i64));
        let time = clock.clone();
        let mut w = place((1280., 900.), FLEET, &[], |s| {
            s.test_clock = Some(time);
            let entries: Vec<(&str, Option<&str>)> = paired
                .iter()
                .map(|(_, machine, _)| (*machine, Some(*machine)))
                .collect();
            let links: Vec<_> = paired
                .iter()
                .map(|(_, machine, link)| ((*machine).to_owned(), link.clone()))
                .collect();
            s.data.links.stand_in_entries(&entries, links);
            s.data.computers.inventory = Some(Inventory {
                fingerprint: None,
                name: Some("Studio".into()),
                devices: paired
                    .iter()
                    .map(|(name, machine, _)| Device {
                        fingerprint: (*machine).to_owned(),
                        name: Some((*name).to_owned()),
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
            });
        });
        let everyone: Vec<&'static str> = std::iter::once(A)
            .chain(paired.iter().map(|(_, machine, _)| *machine))
            .collect();
        let calls = w.calls.clone();
        w.rt.update(|s, _| {
            Tracked::quiet(&mut s.data.projects).removal_served = Some((1, Served::ALL));
            calls.install_answers(s, move |op, params| {
                if let Some(reply) = here(op, &params) {
                    return Some(reply);
                }
                Some(match op {
                    Op::ProjectsEnumerate => bytes(&registry(true)),
                    Op::ProjectRemovePreview if params.get("owners").is_some() => {
                        Ok(previewed_for(&params))
                    }
                    Op::ProjectRemovePreview => bytes(&registration()),
                    Op::NodeSelf => node(),
                    Op::HubMembers => members(&everyone),
                    Op::McProjectRemovalReview => Ok(reviewed_by("magic-context", A)),
                    Op::CoreProjectRemovalReview => Ok(reviewed_by("prefrontal", A)),
                    Op::McProjectRemovalStatus | Op::CoreProjectRemovalStatus => no_receipt(A),
                    Op::ProjectRemove if params.get("owners").is_none() => {
                        bytes(&json!({"result": {"generation": 11, "project_id": "notes"}}))
                    }
                    Op::ProjectRemove => receipt(),
                    _ => return None,
                })
            });
            // The list this place opened with has no "field-notes" yet.
            Tracked::quiet(&mut s.data.projects).refresh_due = true;
        });
        w.until("the project in the list", |rt| {
            rt.state
                .data
                .projects
                .registry
                .as_ref()
                .is_some_and(|list| list.project("notes").is_some())
                && rt.state.data.projects.list_pending.is_none()
                && !rt.state.data.projects.refresh_due
        });
        w.show(Pick::Project("notes".into()));
        w.until("the project's page", |rt| {
            rect_of(rt, "projects-button-more").is_some()
        });
        w.idle();
        crate::gate::take_authorized();
        Self { w, clock }
    }

    /// Presses More, then Remove project… in its menu.
    fn open(&mut self) {
        later(&mut self.w.rt);
        press(&mut self.w.rt, "projects-button-more");
        self.w.until("the removal menu", |rt| {
            top_of(rt, "Remove project…").is_some()
        });
        let entry = {
            let elements = self.w.rt.elements();
            let words = elements
                .iter()
                .find(|e| !e.exiting && e.text.as_deref() == Some("Remove project…"))
                .unwrap();
            words.rect
        };
        click(&mut self.w.rt, entry);
    }

    /// Opens the review and waits until Remove may be pressed.
    fn ready(&mut self) {
        self.open();
        self.w.until("Remove offered", |rt| enabled(rt, CONFIRM));
    }

    /// Checks the shared memories and waits for their preview.
    fn choose(&mut self) {
        later(&mut self.w.rt);
        press(&mut self.w.rt, SHARED_MEMORIES);
        self.w.until("the choice previewed", |rt| {
            words_of(rt, COUNT).as_deref() == Some("1 group selected for deletion")
                && enabled(rt, CONFIRM)
        });
    }

    fn confirm(&mut self) {
        later(&mut self.w.rt);
        press(&mut self.w.rt, CONFIRM);
    }

    /// From here on, what this computer answers waits for [`Self::release`].
    fn hold(&mut self) {
        self.w.rt.update(|s, _| {
            Tracked::quiet(&mut s.data.projects).delayed_removals = Some(Vec::new());
        });
    }

    /// Hands over the answers held back, and holds none back any more.
    fn release(&mut self) -> usize {
        let mut count = 0;
        self.w.rt.update(|s, _| {
            let held = Tracked::quiet(&mut s.data.projects);
            let delayed: Vec<Event> = held.delayed_removals.take().unwrap_or_default();
            count = delayed.len();
            held.events.extend(delayed);
        });
        self.w.rt.frame(0.);
        count
    }

    /// The daemon connection was replaced by the one numbered `epoch`.
    fn connection(&mut self, epoch: u64) {
        self.w
            .rt
            .update(move |s, _| s.data.sign_ins_transport_epoch = Some(epoch));
        self.w.rt.frame(0.);
    }

    /// Moves the time on by `ms`, for the app and for the window's wakes.
    fn pass(&mut self, ms: u64) {
        self.clock.set(self.clock.get() + ms as i64);
        self.w.rt.frame(ms as f64 / 1000.);
        self.w.idle();
    }

    fn shows(&self, words: &str) -> bool {
        top_of(&self.w.rt, words).is_some()
    }

    fn until(&mut self, words: &str) {
        self.w.until(words, |rt| top_of(rt, words).is_some());
    }

    fn asked(&self, op: Op) -> usize {
        self.w.calls.ops().iter().filter(|o| **o == op).count()
    }

    fn removals(&self) -> usize {
        self.asked(Op::ProjectRemove)
    }

    /// Nothing can be confirmed, nothing was sent and nothing was let
    /// through the input gate.
    fn nothing_offered(&self) {
        for button in [CONFIRM, TODAY_CONFIRM, RETRY_BUTTON] {
            assert!(rect_of(&self.w.rt, button).is_none(), "{button} is offered");
        }
        assert_eq!(self.removals(), 0);
        assert!(crate::gate::take_authorized().is_empty());
    }

    fn closed(&self) -> bool {
        self.w.rt.state.windows.first().dialog.is_none()
    }

    fn close(&mut self) {
        key(&mut self.w.rt, Key::Escape);
        self.w.until("the dialog closed", |rt| {
            rt.state.windows.first().dialog.is_none()
        });
    }
}

/// The switch is one test's own, also where tests share a thread.
impl Drop for Desk {
    fn drop(&mut self) {
        switch_records_review(false);
    }
}

fn as_usual() -> Here {
    Box::new(|_, _| None)
}

#[test]
fn off_or_with_a_service_missing_the_registrations_own_review_opens_as_before() {
    let workshop = Peer::new(B, answering);
    let cases: [(&str, bool, Known); 5] = [
        ("switched off", false, Some((1, Served::ALL))),
        ("not known", true, None),
        ("a service missing", true, Some((1, Served::default()))),
        ("known of another connection", true, Some((9, Served::ALL))),
        ("no member list", true, Some((1, Served::WITHOUT_MEMBERS))),
    ];
    for (case, on, served) in cases {
        let mut desk = Desk::new(&[("Workshop", &workshop)], as_usual());
        switch_records_review(on);
        desk.w.rt.update(move |s, _| {
            Tracked::quiet(&mut s.data.projects).removal_served = served;
        });
        desk.open();
        desk.w
            .until(case, |rt| rect_of(rt, TODAY_CONFIRM).is_some());
        assert!(!desk.shows("Also delete"), "{case}");
        assert_eq!(desk.asked(Op::HubMembers), 0, "{case}");
        assert_eq!(desk.asked(Op::McProjectRemovalReview), 0, "{case}");
        assert_eq!(workshop.reviews(), [0, 0], "{case}");
        // It still removes the registration alone, in one press.
        later(&mut desk.w.rt);
        press(&mut desk.w.rt, TODAY_CONFIRM);
        desk.w
            .until(case, |rt| rt.state.panes.projects.sending.is_none());
        assert_eq!(desk.removals(), 1, "{case}");
        let sent = &desk.w.calls.writes()[0].1["params"];
        assert!(sent.get("owners").is_none(), "{case}");
    }
}

/// A window that a script drives opens the wider review so that its reads can
/// be checked against real records. It removes nothing.
#[test]
fn a_window_no_person_is_in_reads_the_review_while_it_is_off_and_removes_nothing() {
    let workshop = Peer::new(B, answering);
    let mut desk = Desk::new(&[("Workshop", &workshop)], as_usual());
    switch_records_review(false);
    desk.w
        .rt
        .update(|s, _| s.windows.first_mut().gate.look_only());
    desk.open();
    desk.w
        .until("the wider review", |rt| top_of(rt, "Also delete").is_some());
    desk.w.idle();
    assert_eq!(desk.asked(Op::McProjectRemovalReview), 1);
    assert_eq!(workshop.reviews(), [1, 1]);
    if rect_of(&desk.w.rt, CONFIRM).is_some() {
        desk.confirm();
        desk.w.idle();
    }
    assert_eq!(desk.removals(), 0);
    assert!(desk.w.calls.writes().is_empty());
}

#[test]
fn one_press_reads_every_computer_once_removes_once_and_follows_the_results() {
    let workshop = Peer::new(B, answering);
    let mut desk = Desk::new(&[("Workshop", &workshop)], as_usual());
    desk.ready();
    assert_eq!(workshop.reviews(), [1, 1]);
    for op in [
        Op::NodeSelf,
        Op::HubMembers,
        Op::McProjectRemovalReview,
        Op::CoreProjectRemovalReview,
    ] {
        assert_eq!(desk.asked(op), 1, "{op:?}");
    }
    desk.choose();
    crate::gate::take_authorized();
    let lists = desk.asked(Op::ProjectsEnumerate);
    desk.confirm();
    desk.until("Project removed: field-notes");

    let writes = desk.w.calls.writes();
    assert_eq!(writes.len(), 1);
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1);
    assert_eq!(
        serde_json::from_str::<Value>(&authorized[0].choice).unwrap(),
        writes[0].1,
        "the gate let exactly the bytes sent through"
    );
    let chosen = &writes[0].1["params"]["owners"];
    assert!(
        chosen
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["selected"] == json!(["memories_shared"]))
    );
    desk.w.until("the list read again", |rt| {
        rt.state.panes.projects.sending.is_none() && !rt.state.data.projects.refresh_due
    });
    assert_eq!(desk.asked(Op::ProjectsEnumerate), lists + 1);
    // Both computers of the shared memories are followed.
    desk.w.idle();
    assert_eq!(desk.asked(Op::McProjectRemovalStatus), 1);
    assert_eq!(workshop.statuses(), 1);
    desk.pass(INTERVAL_MS);
    assert_eq!(desk.asked(Op::McProjectRemovalStatus), 2);
    assert_eq!(workshop.statuses(), 2);
    assert_eq!(desk.removals(), 1, "nothing is sent again");
}

#[test]
fn nothing_opens_when_the_computers_to_review_cannot_be_worked_out() {
    let cases: [(&str, Op, Failing, &str); 7] = [
        (
            "members refused",
            Op::HubMembers,
            || refusal("unavailable"),
            ROSTER_STOP,
        ),
        (
            "members unanswered",
            Op::HubMembers,
            || Err(CallError::OutcomeUnknown("lost".into())),
            ROSTER_STOP,
        ),
        (
            "this computer left",
            Op::HubMembers,
            || members(&[B]),
            ROSTER_STOP,
        ),
        (
            "no machine id",
            Op::NodeSelf,
            || {
                bytes(&json!({"result": {
                    "author": "1111111111111111", "display_name": "Studio", "sharing": "enabled",
                }}))
            },
            ROSTER_STOP,
        ),
        (
            "this computer unknown",
            Op::NodeSelf,
            || refusal("unknown_op"),
            ROSTER_STOP,
        ),
        (
            "preview unreadable",
            Op::ProjectRemovePreview,
            || bytes(&json!({"result": {}})),
            STUDIO_REFUSED,
        ),
        (
            "preview of a renamed project",
            Op::ProjectRemovePreview,
            || {
                let mut plan = registration();
                plan["result"]["project"]["name"] = json!("other");
                bytes(&plan)
            },
            CHANGED_STOP,
        ),
    ];
    for (case, op, reply, words) in cases {
        let workshop = Peer::new(B, answering);
        let mut desk = Desk::new(
            &[("Workshop", &workshop)],
            Box::new(move |asked, _| (asked == op).then(reply)),
        );
        desk.open();
        desk.w.until(case, |rt| top_of(rt, words).is_some());
        desk.nothing_offered();
        if words == CHANGED_STOP {
            assert_eq!(foot_controls(&desk.w.rt), [TODAY_CLOSE], "{case}");
        } else {
            assert_eq!(foot_controls(&desk.w.rt), NEW_REVIEW_ACTIONS, "{case}");
        }
        assert_eq!(workshop.reviews(), [0, 0], "{case}");
        // Return on the dialog closes it and sends nothing.
        key(&mut desk.w.rt, Key::Enter);
        desk.w.idle();
        assert_eq!(desk.removals(), 0, "{case}");
    }
}

/// A computer is found by its machine id, never by its name.
#[test]
fn two_computers_of_one_name_are_each_asked_over_their_own_link() {
    let (first, second) = (Peer::new(B, answering), Peer::new(C, answering));
    let mut desk = Desk::new(&[("Workshop", &first), ("Workshop", &second)], as_usual());
    desk.open();
    desk.until("Also delete");
    assert_eq!(first.reviews(), [1, 1]);
    assert_eq!(second.reviews(), [1, 1]);
    for digits in ["bbbbbbbb", "cccccccc"] {
        assert!(
            desk.w.rt.elements().iter().any(|e| !e.exiting
                && e.text
                    .as_deref()
                    .is_some_and(|t| t.starts_with("Workshop") && t.contains(digits))),
            "the computers are told apart by {digits}"
        );
    }
}

#[test]
fn a_computer_that_cannot_be_checked_is_never_read_as_having_nothing() {
    let silent: Answers = |_, _, _| unreachable_computer();
    let unshared: Answers = |_, _, _| Err(PairedError::NotSent(PairedFailure::ReadNotShared));
    let half: Answers = |module, method, machine| {
        if module == "prefrontal" {
            unreachable_computer()
        } else {
            answering(module, method, machine)
        }
    };
    let older: Answers = |_, _, _| {
        Err(PairedError::Refused {
            code: "unknown_method".into(),
            message: "unknown".into(),
            detail: None,
        })
    };
    for (case, answers, words) in [
        ("silent", silent, UNANSWERED_STOP),
        ("one service silent", half, UNANSWERED_STOP),
        ("not shared", unshared, UNANSWERED_STOP),
        ("an older service", older, WORKSHOP_REFUSED),
    ] {
        let workshop = Peer::new(B, answers);
        let mut desk = Desk::new(&[("Workshop", &workshop)], as_usual());
        desk.open();
        desk.w.until(case, |rt| top_of(rt, words).is_some());
        assert!(!desk.shows("Also delete"), "{case}");
        desk.nothing_offered();
        assert_eq!(foot_controls(&desk.w.rt), NEW_REVIEW_ACTIONS, "{case}");
    }
}

#[test]
fn a_computer_without_a_link_stops_the_review() {
    let mut desk = Desk::linked(vec![("Workshop", B, None)], as_usual());
    desk.open();
    desk.until(UNANSWERED_STOP);
    desk.nothing_offered();
}

fn unanswered_desk() -> Desk {
    let mut desk = Desk::linked(vec![("Workshop", B, None)], as_usual());
    desk.open();
    desk.until(UNANSWERED_STOP);
    assert_eq!(foot_controls(&desk.w.rt), NEW_REVIEW_ACTIONS);
    assert_eq!(keys::focused(&desk.w.rt).as_deref(), Some(STOP_CLOSE));
    desk
}

fn use_stop_button(desk: &mut Desk, control: &str, keyboard: bool) {
    if keyboard {
        keys::tab_to(&mut desk.w.rt, control);
        key(&mut desk.w.rt, Key::Enter);
    } else {
        press(&mut desk.w.rt, control);
    }
}

#[test]
fn list_only_opens_the_existing_confirmation_without_sending_by_key_or_pointer() {
    for keyboard in [true, false] {
        let mut desk = unanswered_desk();
        let before = desk.asked(Op::ProjectRemovePreview);
        use_stop_button(&mut desk, LIST_ONLY, keyboard);
        desk.w.until("the registration-only confirmation", |rt| {
            enabled(rt, TODAY_CONFIRM)
        });
        assert_eq!(desk.asked(Op::ProjectRemovePreview), before + 1);
        assert_eq!(desk.asked(Op::McProjectRemovalReview), 1);
        assert_eq!(desk.removals(), 0);
        assert!(crate::gate::take_attempted().is_empty());
        assert!(desk.w.calls.writes().is_empty());
        // Only a separate press on the normal confirmation removes anything.
        later(&mut desk.w.rt);
        press(&mut desk.w.rt, TODAY_CONFIRM);
        desk.until("Project removed. No files were deleted.");
        let writes = desk.w.calls.writes();
        assert_eq!(writes.len(), 1);
        assert!(writes[0].1["params"].get("owners").is_none());
        assert_eq!(crate::gate::take_authorized().len(), 1);
        crate::gate::take_attempted();
    }
}

#[test]
fn try_again_restarts_the_same_records_review_by_key_or_pointer() {
    for keyboard in [true, false] {
        let mut desk = unanswered_desk();
        let before = desk.w.rt.state.panes.projects.serial;
        use_stop_button(&mut desk, TRY_REVIEW, keyboard);
        desk.w.until("the new reads answered", |rt| {
            rt.state.panes.projects.serial > before && top_of(rt, UNANSWERED_STOP).is_some()
        });
        assert_eq!(desk.asked(Op::NodeSelf), 2);
        assert_eq!(desk.asked(Op::HubMembers), 2);
        assert_eq!(desk.asked(Op::McProjectRemovalReview), 2);
        desk.nothing_offered();
    }
}

#[test]
fn close_has_initial_focus_and_closes_by_return_escape_or_pointer() {
    for how in [Some(Key::Enter), Some(Key::Escape), None] {
        let mut desk = unanswered_desk();
        let reads = desk.asked(Op::ProjectRemovePreview);
        if let Some(how) = how {
            key(&mut desk.w.rt, how);
        } else {
            press(&mut desk.w.rt, STOP_CLOSE);
        }
        desk.w.until("the review closed", closed);
        assert_eq!(desk.asked(Op::ProjectRemovePreview), reads);
        assert!(desk.w.calls.writes().is_empty());
    }
}

#[test]
fn neither_button_starts_a_review_if_the_project_changed_or_is_gone() {
    for (control, gone) in [
        (LIST_ONLY, false),
        (LIST_ONLY, true),
        (TRY_REVIEW, false),
        (TRY_REVIEW, true),
    ] {
        let mut desk = unanswered_desk();
        desk.w.rt.update(move |s, _| {
            let mut list = registry(!gone);
            if !gone {
                list["result"]["projects"]
                    .as_array_mut()
                    .unwrap()
                    .last_mut()
                    .unwrap()["name"] = json!("renamed");
            }
            s.data.projects.registry = Some(serde_json::from_value(list["result"].take()).unwrap());
            Tracked::quiet(&mut s.data.projects).lists += 1;
        });
        let reads = desk.asked(Op::ProjectRemovePreview);
        use_stop_button(&mut desk, control, false);
        desk.until(if gone {
            "This item is no longer in the list."
        } else {
            CHANGED_STOP
        });
        assert_eq!(foot_controls(&desk.w.rt), [TODAY_CLOSE]);
        assert_eq!(desk.asked(Op::ProjectRemovePreview), reads);
        desk.nothing_offered();
    }
}

#[test]
fn a_new_review_keeps_neither_old_choices_nor_their_late_answer() {
    let workshop = Peer::new(B, answering);
    let mut desk = Desk::new(
        &[("Workshop", &workshop)],
        Box::new(|op, _| (op == Op::OccipitalRemovalPreview).then(|| refusal("unavailable"))),
    );
    desk.ready();
    desk.hold();
    later(&mut desk.w.rt);
    press(&mut desk.w.rt, SHARED_MEMORIES);
    desk.w
        .until("the checked memories' preview answered", |rt| {
            rt.state
                .data
                .projects
                .delayed_removals
                .as_ref()
                .is_some_and(|events| !events.is_empty())
        });
    let mut old = Vec::new();
    desk.w.rt.update(|s, _| {
        old = Tracked::quiet(&mut s.data.projects)
            .delayed_removals
            .take()
            .unwrap()
    });
    assert!(matches!(
        old.as_slice(),
        [Event::Review(ReviewEvent::Read(_, _, Ok(_)))]
    ));

    later(&mut desk.w.rt);
    press(&mut desk.w.rt, QUICK_HERE);
    desk.until(STUDIO_REFUSED);
    use_stop_button(&mut desk, TRY_REVIEW, false);
    desk.w.until("the new review has no choices", |rt| {
        enabled(rt, CONFIRM)
            && words_of(rt, COUNT).as_deref() == Some("No data selected for deletion")
    });
    let preview_reads = desk.asked(Op::ProjectRemovePreview);
    desk.w
        .rt
        .update(|s, _| Tracked::quiet(&mut s.data.projects).events.append(&mut old));
    desk.w.rt.frame(0.);
    assert!(old.is_empty());
    assert!(enabled(&desk.w.rt, CONFIRM));
    assert_eq!(
        words_of(&desk.w.rt, COUNT).as_deref(),
        Some("No data selected for deletion")
    );
    assert_eq!(desk.asked(Op::ProjectRemovePreview), preview_reads);
    assert_eq!(desk.removals(), 0);
}

#[test]
fn a_replaced_connection_ends_the_review_before_anything_is_sent() {
    // While the first reads are out.
    let workshop = Peer::new(B, answering);
    let mut desk = Desk::new(&[("Workshop", &workshop)], as_usual());
    desk.hold();
    desk.open();
    desk.until(CHECKING_CHANGES);
    desk.connection(8);
    desk.until(ROSTER_STOP);
    assert!(desk.release() > 0);
    desk.w.idle();
    assert!(desk.shows(ROSTER_STOP));
    desk.nothing_offered();
    assert_eq!(workshop.reviews(), [0, 0]);

    // While the services' reviews are out.
    let mut desk = Desk::new(&[("Workshop", &workshop)], as_usual());
    desk.open();
    desk.until("Also delete");
    desk.connection(8);
    desk.until(ROSTER_STOP);
    desk.nothing_offered();

    // With Remove offered, and pressed before any frame saw the change.
    let mut desk = Desk::new(&[("Workshop", &workshop)], as_usual());
    desk.ready();
    later(&mut desk.w.rt);
    let button = rect_of(&desk.w.rt, CONFIRM).unwrap();
    desk.w
        .rt
        .update(|s, _| s.data.sign_ins_transport_epoch = Some(8));
    click(&mut desk.w.rt, button);
    desk.until(ROSTER_STOP);
    desk.nothing_offered();
}

#[test]
fn an_answer_over_a_replaced_connection_is_not_taken_and_nothing_is_sent_again() {
    let workshop = Peer::new(B, answering);
    let mut desk = Desk::new(&[("Workshop", &workshop)], as_usual());
    desk.ready();
    desk.choose();
    desk.hold();
    desk.confirm();
    desk.until("Waiting for you to verify it\u{2019}s you…");
    // The answer and the new connection reach the window together.
    desk.w.rt.update(|s, _| {
        s.data.sign_ins_transport_epoch = Some(8);
        let held = Tracked::quiet(&mut s.data.projects);
        let delayed = held.delayed_removals.take().unwrap();
        held.events.extend(delayed);
    });
    desk.until(UNKNOWN);
    desk.w.idle();
    assert!(desk.shows(UNKNOWN));
    assert!(!desk.shows("Project removed: field-notes"));
    assert!(rect_of(&desk.w.rt, RETRY_BUTTON).is_none());
    assert_eq!(foot_controls(&desk.w.rt), [CLOSE]);
    assert_eq!(desk.removals(), 1);
    assert_eq!(desk.asked(Op::McProjectRemovalStatus), 0);
    // The place no longer waits for it, and the list says what became of
    // the registration.
    assert!(desk.w.rt.state.panes.projects.sending.is_none());
}

#[test]
fn a_connection_replaced_after_the_answer_stops_the_status_reads() {
    let workshop = Peer::new(B, answering);
    let mut desk = Desk::new(&[("Workshop", &workshop)], as_usual());
    desk.ready();
    desk.choose();
    desk.confirm();
    desk.until("Project removed: field-notes");
    desk.w.idle();
    let before = (desk.asked(Op::McProjectRemovalStatus), workshop.statuses());
    desk.connection(8);
    desk.until(NOT_CONFIRMED);
    desk.pass(3 * INTERVAL_MS);
    assert_eq!(
        (desk.asked(Op::McProjectRemovalStatus), workshop.statuses()),
        before
    );
}

#[test]
fn a_lost_answer_is_sent_again_only_by_a_new_press_with_the_same_bytes() {
    let workshop = Peer::new(B, answering);
    let mut lost = true;
    let mut desk = Desk::new(
        &[("Workshop", &workshop)],
        Box::new(move |op, _| {
            (op == Op::ProjectRemove && std::mem::take(&mut lost))
                .then(|| Err(CallError::OutcomeUnknown("lost".into())))
        }),
    );
    desk.ready();
    desk.confirm();
    desk.until(UNKNOWN);
    desk.pass(20_000);
    assert_eq!(desk.removals(), 1, "the app never sends it again itself");
    later(&mut desk.w.rt);
    press(&mut desk.w.rt, RETRY_BUTTON);
    desk.until("Project removed: field-notes");
    let writes = desk.w.calls.writes();
    assert_eq!(writes.len(), 2);
    assert_eq!(writes[0], writes[1]);
}

#[test]
fn removal_setup_offer_reads_a_new_preview_and_leaves_the_write_to_the_person() {
    use crate::dialog::setup::operator_prompt_scenes::{
        complete_on_open, service_ready, service_setup_required,
    };

    for (records, reason) in [
        (true, "setup_required"),
        (false, "setup_required"),
        (true, "timeout"),
        (false, "timeout"),
    ] {
        let workshop = Peer::new(B, answering);
        let mut first = true;
        let mut desk =
            Desk::new(
                &[("Workshop", &workshop)],
                Box::new(move |op, _| {
                    (op == Op::ProjectRemove && std::mem::take(&mut first)).then(|| {
                        Err(CallError::Module(serde_json::from_value(json!({
                    "code": "operator_presence_unavailable", "message": "could not confirm",
                    "detail": {"reason": reason}
                })).unwrap()))
                    })
                }),
            );
        switch_records_review(records);
        desk.w.rt.update(|s, _| service_setup_required(s));
        let (remove, setup) = if records {
            (CONFIRM, "removal-review-setup-operator-prompt")
        } else {
            (TODAY_CONFIRM, "remove-registration-setup-operator-prompt")
        };
        desk.open();
        desk.w.until("Remove offered", |rt| enabled(rt, remove));
        if records {
            desk.choose();
        }
        let previews = desk.asked(Op::ProjectRemovePreview);
        later(&mut desk.w.rt);
        press(&mut desk.w.rt, remove);
        desk.w.until("the refusal", |rt| {
            !enabled(rt, remove) && rt.state.panes.projects.sending.is_none()
        });
        assert_eq!(desk.removals(), 1);
        if reason == "timeout" {
            assert!(rect_of(&desk.w.rt, setup).is_none());
            continue;
        }

        desk.w
            .until("Set up offered", |rt| rect_of(rt, setup).is_some());
        desk.w.rt.update(|s, _| complete_on_open(s));
        later(&mut desk.w.rt);
        press(&mut desk.w.rt, setup);
        desk.w.until("setup over the removal", |rt| {
            matches!(&*rt.state.windows.first().dialog, Some(Dialog::Setup(_)))
        });
        desk.w
            .until("setup can close", |rt| rect_of(rt, "setup-close").is_some());
        press(&mut desk.w.rt, "setup-close");
        desk.w.until("back at the refusal", |rt| {
            !matches!(&*rt.state.windows.first().dialog, Some(Dialog::Setup(_)))
                && rect_of(rt, setup).is_some()
        });
        desk.w.rt.update(|s, _| service_ready(s));
        desk.w.until("fresh review offered", |rt| {
            enabled(rt, remove) && rect_of(rt, setup).is_none()
        });
        assert_eq!(desk.asked(Op::ProjectRemovePreview), previews + 1);
        assert_eq!(desk.removals(), 1);
        if records {
            assert_eq!(
                words_of(&desk.w.rt, COUNT).as_deref(),
                Some("1 group selected for deletion")
            );
        }

        later(&mut desk.w.rt);
        press(&mut desk.w.rt, remove);
        let calls = desk.w.calls.clone();
        desk.w
            .until("a second explicit write", |_| calls.writes().len() == 2);
        let writes = desk.w.calls.writes();
        assert_ne!(
            writes[0].1["params"]["request_key"],
            writes[1].1["params"]["request_key"]
        );
        assert_eq!(
            writes[0].1["params"]["owners"],
            writes[1].1["params"]["owners"]
        );
    }
}

#[test]
fn a_second_click_and_a_second_press_send_nothing_more() {
    let workshop = Peer::new(B, answering);
    let mut desk = Desk::new(&[("Workshop", &workshop)], as_usual());
    desk.ready();
    desk.hold();
    later(&mut desk.w.rt);
    let button = rect_of(&desk.w.rt, CONFIRM).unwrap();
    let (x, y) = (button[0] + button[2] / 2., button[1] + button[3] / 2.);
    // A double click, then a press where the button was.
    for _ in 0..2 {
        desk.w.rt.pointer_move(x, y);
        desk.w.rt.pointer_down(x, y);
        desk.w.rt.pointer_up(x, y);
    }
    later(&mut desk.w.rt);
    click(&mut desk.w.rt, button);
    desk.w.idle();
    assert_eq!(desk.removals(), 1);
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

/// A window at rest is polled about once a minute, so a press can be the
/// first to see that the review expired.
#[test]
fn a_press_after_the_review_expired_sends_nothing() {
    let workshop = Peer::new(B, answering);
    let mut desk = Desk::new(&[("Workshop", &workshop)], as_usual());
    desk.ready();
    later(&mut desk.w.rt);
    let button = rect_of(&desk.w.rt, CONFIRM).unwrap();
    desk.clock.set(EXPIRES as i64);
    click(&mut desk.w.rt, button);
    desk.until(EXPIRED_STOP);
    desk.nothing_offered();
}

/// What was served when Remove project… was pressed decides which review
/// opens. A catalog read again meanwhile never turns it into the other.
#[test]
fn a_catalog_read_again_while_reading_never_offers_the_registration_alone() {
    let workshop = Peer::new(B, answering);
    let mut desk = Desk::new(&[("Workshop", &workshop)], as_usual());
    desk.hold();
    desk.open();
    desk.until(CHECKING_CHANGES);
    desk.w.rt.update(|s, _| {
        Tracked::quiet(&mut s.data.projects).removal_served = None;
    });
    desk.release();
    desk.until("Also delete");
    assert!(rect_of(&desk.w.rt, TODAY_CONFIRM).is_none());
}

/// One removal is out at a time: closing its dialog doesn't let the same
/// project be removed again before the first answer came.
#[test]
fn a_closed_review_still_holds_back_a_second_removal_until_it_is_answered() {
    let workshop = Peer::new(B, answering);
    let mut desk = Desk::new(&[("Workshop", &workshop)], as_usual());
    desk.ready();
    desk.hold();
    desk.confirm();
    desk.until("Waiting for you to verify it\u{2019}s you…");
    let mut waiting = Vec::new();
    desk.w.rt.update(|s, _| {
        let held = Tracked::quiet(&mut s.data.projects);
        waiting = held.delayed_removals.take().unwrap();
    });
    desk.close();
    desk.w.idle();
    desk.w.rt.update(|s, tx| {
        let pane = visible(s, s.windows.first_id()).unwrap();
        let pick = Pick::Project("notes".into());
        crate::panes::projects::removal::open(s, pane, pick, "field-notes".into(), tx);
    });
    desk.w.idle();
    assert!(desk.closed(), "a second removal could be pressed");
    assert_eq!(desk.removals(), 1);
    let lists = desk.asked(Op::ProjectsEnumerate);
    desk.w.rt.update(|s, _| {
        Tracked::quiet(&mut s.data.projects).events.extend(waiting);
    });
    desk.w.until("the place free again", |rt| {
        rt.state.panes.projects.sending.is_none() && !rt.state.data.projects.refresh_due
    });
    desk.w.idle();
    assert_eq!(desk.asked(Op::ProjectsEnumerate), lists + 1);
    assert!(desk.closed());
    assert_eq!(desk.removals(), 1);
}

#[test]
fn closing_at_any_stage_ends_its_reads_and_leaves_no_timer() {
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum At {
        FirstReads,
        Review,
        Ready,
        Results,
    }
    for at in [At::FirstReads, At::Review, At::Ready, At::Results] {
        let workshop = Peer::new(B, answering);
        let mut desk = Desk::new(&[("Workshop", &workshop)], as_usual());
        quiet_motion(&mut desk.w.rt);
        if at == At::FirstReads {
            desk.hold();
        }
        desk.open();
        match at {
            At::FirstReads => desk.until(CHECKING_CHANGES),
            At::Review => desk.until("Also delete"),
            At::Ready | At::Results => desk.w.until("Remove offered", |rt| enabled(rt, CONFIRM)),
        }
        if at == At::Results {
            desk.choose();
            desk.confirm();
            desk.until("Project removed: field-notes");
            desk.w.idle();
            assert_eq!(
                desk.w.rt.state.panes.projects.removal_timers.len(),
                1,
                "one timer for the next status read"
            );
        }
        desk.close();
        desk.w.idle();
        desk.release();
        // The window has timers of its own, so this looks at the review's.
        assert!(
            desk.w.rt.state.panes.projects.removal_timers.is_empty(),
            "{at:?}"
        );
        // Other panes may read the paired computer in their own time.
        let asked = (desk.w.calls.ops().len(), workshop.removal_reads());
        desk.pass(3 * INTERVAL_MS);
        assert_eq!(
            (desk.w.calls.ops().len(), workshop.removal_reads()),
            asked,
            "{at:?} still read after closing"
        );
        assert!(desk.closed(), "{at:?}");
        assert_eq!(desk.removals(), usize::from(at == At::Results));
    }
}

/// While another dialog covers the results nothing is read for them, and
/// one timer stands again once they show.
#[test]
fn covered_results_read_nothing_until_they_show_again() {
    let workshop = Peer::new(B, answering);
    let mut desk = Desk::new(&[("Workshop", &workshop)], as_usual());
    desk.ready();
    desk.choose();
    desk.confirm();
    desk.until("Project removed: field-notes");
    desk.w.idle();
    let before = workshop.statuses();
    desk.w.rt.update(|s, tx| {
        s.cover_with_reader(
            tx.window_key(),
            Dialog::SettingsProtection("lock".into()),
            None,
        );
    });
    desk.pass(3 * INTERVAL_MS);
    assert_eq!(workshop.statuses(), before);
    assert!(desk.w.rt.state.panes.projects.removal_timers.is_empty());
    desk.w.rt.update(|s, tx| s.close_dialog(tx.window_key()));
    desk.w.idle();
    assert_eq!(workshop.statuses(), before + 1);
}

#[test]
fn another_window_brings_the_review_forward_and_opens_no_second_one() {
    let workshop = Peer::new(B, answering);
    let mut desk = Desk::new(&[("Workshop", &workshop)], as_usual());
    desk.ready();
    let asked = desk.w.calls.ops().len();
    desk.w.rt.update(|s, _| {
        s.open_test_window("b");
        s.show_view_in(Some("b"), rules::TITLE);
        let window = s.windows.id_of(Some("b"));
        crate::panes::projects::pick_project_in(s, window, "notes");
    });
    desk.w.rt.set_window_key(Some("b"));
    desk.w.rt.update(|s, tx| {
        let window = s.windows.id_of(tx.window_key());
        let pane = visible(s, window).expect("the second window shows Projects");
        let pick = Pick::Project("notes".into());
        crate::panes::projects::removal::open(s, pane, pick, "field-notes".into(), tx);
        assert!(s.windows.get(window).dialog.is_none());
    });
    desk.w.rt.set_window_key(None);
    assert_eq!(take_raised().len(), 1);
    assert_eq!(desk.w.calls.ops().len(), asked, "a second review was read");
    desk.w.rt.frame(0.);
    assert!(
        enabled(&desk.w.rt, CONFIRM),
        "the first one stands as it was"
    );
}

#[test]
fn a_look_only_window_reads_the_review_but_sends_nothing() {
    let workshop = Peer::new(B, answering);
    let mut desk = Desk::new(&[("Workshop", &workshop)], as_usual());
    desk.w
        .rt
        .update(|s, _| s.windows.first_mut().gate.look_only());
    desk.ready();
    desk.confirm();
    desk.w.idle();
    assert_eq!(desk.removals(), 0);
    assert!(crate::gate::take_authorized().is_empty());
    assert!(desk.w.rt.state.panes.projects.sending.is_none());
}

/// The projects list changed under an open review: a list without the
/// project ends it, and any other change has the members read again, once.
#[test]
fn a_changed_projects_list_reads_the_members_again_and_a_changed_membership_ends_the_review() {
    fn list_again(desk: &mut Desk, change: &Arc<Mutex<Change>>, to: Change) {
        *change.lock().unwrap() = to;
        desk.w.rt.update(|s, _| {
            Tracked::quiet(&mut s.data.projects).refresh_due = true;
        });
        desk.w.idle();
    }
    #[derive(Clone, Copy, PartialEq)]
    enum Change {
        None,
        /// Another project was renamed.
        Other,
        /// Another project was renamed, and Workshop left the hub.
        Left,
        Gone,
    }
    for last in [Change::Left, Change::Gone] {
        let workshop = Peer::new(B, answering);
        let change = Arc::new(Mutex::new(Change::None));
        let now = change.clone();
        let mut desk = Desk::new(
            &[("Workshop", &workshop)],
            Box::new(move |op, _| {
                let now = *now.lock().unwrap();
                match op {
                    Op::ProjectsEnumerate => {
                        let mut list = registry(now != Change::Gone);
                        let name = &mut list["result"]["projects"][0]["name"];
                        match now {
                            Change::None | Change::Gone => {}
                            Change::Other => *name = json!("Other"),
                            Change::Left => *name = json!("Left"),
                        }
                        Some(bytes(&list))
                    }
                    Op::HubMembers if now == Change::Left => Some(members(&[A])),
                    _ => None,
                }
            }),
        );
        desk.ready();
        assert_eq!(desk.asked(Op::HubMembers), 1);
        // The same list again changes nothing.
        list_again(&mut desk, &change, Change::None);
        assert_eq!(desk.asked(Op::HubMembers), 1);
        list_again(&mut desk, &change, Change::Other);
        assert_eq!(desk.asked(Op::HubMembers), 2);
        assert!(
            enabled(&desk.w.rt, CONFIRM),
            "the same members change nothing"
        );
        list_again(&mut desk, &change, last);
        desk.until(if last == Change::Left {
            ROSTER_STOP
        } else {
            CHANGED_STOP
        });
        desk.nothing_offered();
    }
}

/// The registration is gone from the next list because of the removal
/// itself: the results stand and are still followed.
#[test]
fn the_list_read_after_the_removal_leaves_the_results_followed() {
    let workshop = Peer::new(B, answering);
    let removed = Arc::new(Mutex::new(false));
    let now = removed.clone();
    let mut desk = Desk::new(
        &[("Workshop", &workshop)],
        Box::new(move |op, _| {
            let mut now = now.lock().unwrap();
            match op {
                Op::ProjectRemove => {
                    *now = true;
                    None
                }
                Op::ProjectsEnumerate => Some(bytes(&registry(!*now))),
                // The hub can't be read right after the removal.
                Op::HubMembers if *now => Some(refusal("unavailable")),
                _ => None,
            }
        }),
    );
    desk.ready();
    desk.choose();
    desk.confirm();
    desk.until("Project removed: field-notes");
    desk.w.until("the list without the project", |rt| {
        rt.state
            .data
            .projects
            .registry
            .as_ref()
            .is_some_and(|list| list.project("notes").is_none())
    });
    desk.w.idle();
    assert_eq!(desk.asked(Op::HubMembers), 2);
    assert!(!desk.shows(NOT_CONFIRMED));
    let before = workshop.statuses();
    desk.pass(INTERVAL_MS);
    assert_eq!(workshop.statuses(), before + 1);
}
