//! Approving a release on a paired computer from the Install's result, in
//! real windows. Office and Workshop are paired with Studio; each answers
//! its installed list, and each review, approval and status read sent to
//! it, through stand-ins that count what each computer was sent. They
//! answer with Entorhinal's own recorded replies from
//! `fixtures/catalog-review-v2/approve-here.json`: a paired desktop's
//! review and approval of `@example/hello-skill`, a target computer's
//! installed list before and after it approves, and the status read of an
//! approval whose reply was lost. Those are the replies a paired computer
//! gives this app, so the app is tested against the service as it answers. Studio, this computer, answers through the stand-in
//! the other approval tests use.
//!
//! Each computer that needs approval has its own Review…, which prepares
//! and applies only on that computer, over its own link; a link that comes
//! back retires the review and its press; a lost answer is read by its
//! status, never sent again; and a computer whose service predates remote
//! approval refuses plainly, once.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use alfonso_core::panes::catalog::review::words;
use alfonso_core::wire::Op;
use alfonso_core::wire::conn::PairedLink;
use alfonso_core::wire::projects::review::PackageRef;
use rune::Key;
use serde_json::json;

use super::*;
use crate::panes::catalog::review::results::{review_key, row_key};
use crate::panes::catalog::review::{ACT, CANCEL, INSTALL};
use alfonso_core::panes::catalog::review::Act;

/// The paired computers: the fingerprint their pairing is read over, the
/// box id of the daemon on each, and the name each was given. The
/// fingerprints and box ids are made up; each box id is a machine id, as
/// a pairing records one.
pub(super) const OFFICE: (&str, &str, &str) = (
    "test-device-office",
    "0ff1ce00000000000000000000000001",
    "Office",
);
pub(super) const WORKSHOP: (&str, &str, &str) = (
    "test-device-workshop",
    "b0b0b0b000000000000000000000000b",
    "Workshop",
);

/// The rows of the Install's result, in order: Studio, then Office and
/// Workshop by name.
const STUDIO_ROW: usize = 0;
const OFFICE_ROW: usize = 1;
const WORKSHOP_ROW: usize = 2;

/// The row of the computer `name` in the dialog on top, by what it says.
fn row_named(rt: &Runtime<App>, name: &str) -> Option<usize> {
    computer_rows(rt)
        .iter()
        .position(|row| row.starts_with(&format!("{name}: ")))
}

/// A paired computer as these tests pair it: its link's fingerprint, its
/// box id and its name.
type Paired = (&'static str, &'static str, &'static str);

/// What every paired computer was sent: the computer, the operation and its
/// parameters, in order.
type Sent = Arc<Mutex<Vec<(String, Op, Value)>>>;

/// The paired computers for these tests: the installed list each holds
/// now, the answers queued for each computer's next request of an
/// operation, every request each got, and the link each is reached over.
#[derive(Clone, Default)]
pub(super) struct Fleet {
    lists: Arc<Mutex<HashMap<String, Value>>>,
    queued: Arc<Mutex<Vec<(String, Op, Answer)>>>,
    sent: Sent,
    links: Arc<Mutex<HashMap<String, Arc<dyn PairedLink>>>>,
    /// The computers paired when the result opens, by fingerprint, box id
    /// and name; Office and Workshop when none are set.
    paired: Arc<Mutex<Option<Vec<Paired>>>>,
}

impl Fleet {
    /// What `computer` lists as installed from now on.
    pub(super) fn list(&self, computer: &str, list: Value) {
        self.lists.lock().unwrap().insert(computer.into(), list);
    }

    /// Answers `computer`'s next request for `op` with `answer`.
    pub(super) fn queue(&self, computer: &str, op: Op, answer: Answer) {
        self.queued
            .lock()
            .unwrap()
            .push((computer.into(), op, answer));
    }

    /// The parameters of every request for `op` sent to `computer`.
    fn sent(&self, computer: &str, op: Op) -> Vec<Value> {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .filter(|(to, sent, _)| to == computer && *sent == op)
            .map(|(_, _, params)| params.clone())
            .collect()
    }

    fn count(&self, computer: &str, op: Op) -> usize {
        self.sent(computer, op).len()
    }

    /// Every review, approval and status read sent to any paired computer.
    fn reviews_sent(&self) -> usize {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, op, _)| *op != Op::CatalogInstalled)
            .count()
    }

    /// Pairs Office and Workshop with this computer and stands in for
    /// their connections. The pairings name no link: links that send
    /// nothing would have the app rebuild the fleet from the empty test
    /// data and hide Catalog.
    fn pair(&self, s: &mut App) {
        let paired = self.paired.lock().unwrap().clone();
        self.pair_all(s, paired.as_deref().unwrap_or(&[OFFICE, WORKSHOP]));
    }

    /// Pairs `computers` in place of Office and Workshop when the result
    /// opens.
    fn pairing(&self, computers: &[Paired]) {
        *self.paired.lock().unwrap() = Some(computers.to_vec());
    }

    /// [`Fleet::pair`] with `computers` paired, by fingerprint, box id and
    /// name.
    pub(super) fn pair_all(&self, s: &mut App, computers: &[(&str, &str, &str)]) {
        let devices: Vec<Value> = computers
            .iter()
            .map(|(fingerprint, _, name)| {
                json!({
                    "fingerprint": fingerprint, "name": name,
                    "device_class": "computer", "tunnel": "established",
                })
            })
            .collect();
        let (inventory, errors) = alfonso_core::wire::computers::inventory(
            &serde_json::to_vec(&json!({"devices": devices})).unwrap(),
        )
        .unwrap();
        assert!(errors.is_empty());
        let boxes: Vec<(&str, &str)> = computers
            .iter()
            .map(|(fingerprint, box_id, _)| (*fingerprint, *box_id))
            .collect();
        s.data
            .links
            .stand_in(&boxes, Vec::<(String, Option<Arc<dyn PairedLink>>)>::new());
        s.data.computers.inventory = Some(inventory);
        // The pairings above are written as a test writes them, past what
        // a pane follows; a write the panes follow has them draw again.
        Shown::apply(&mut s.data.cloud_catalog, |_| true);
        let fleet = self.clone();
        Shown::quiet(&mut s.data.cloud_catalog).paired_calls = Some(Arc::new(move |computer| {
            fleet
                .sent
                .lock()
                .unwrap()
                .push((computer.to_owned(), Op::CatalogInstalled, json!({})));
            let list = fleet.lists.lock().unwrap().get(computer).cloned();
            Ok(serde_json::to_vec(&list.expect("a list for every computer")).unwrap())
        }));
        let fleet = self.clone();
        Shown::quiet(&mut s.data.cloud_catalog).paired_review_calls =
            Some(Arc::new(move |computer, request| {
                let (op, params) = (request.op(), request.params().clone());
                fleet
                    .sent
                    .lock()
                    .unwrap()
                    .push((computer.to_owned(), op, params));
                let mut queued = fleet.queued.lock().unwrap();
                match queued
                    .iter()
                    .position(|(to, queued, _)| to == computer && *queued == op)
                {
                    Some(at) => queued.remove(at).2,
                    None => refused("unknown_method", json!({})),
                }
            }));
    }

    /// Connects `computers` over new links that send nothing, keeping the
    /// link of every other connected computer, as the app takes in a link
    /// that came back. A computer left out is no longer connected.
    pub(super) fn connect(&self, s: &mut App, computers: &[&str], fresh: &[&str]) {
        let mut links = self.links.lock().unwrap();
        for computer in fresh {
            links.insert((*computer).into(), crate::source::reach::scene_link());
        }
        let ready: Vec<(String, Arc<dyn PairedLink>)> = computers
            .iter()
            .map(|computer| {
                let link = links
                    .entry((*computer).into())
                    .or_insert_with(crate::source::reach::scene_link);
                ((*computer).to_owned(), Arc::clone(link))
            })
            .collect();
        Shown::apply(&mut s.data.computer_bindings, |held| {
            !held.resolve(ready).is_empty()
        });
    }
}

/// The recorded list on a computer where the skill still needs approval.
pub(super) fn needs_approval() -> Value {
    serde_json::from_str(
        exchange("target-computer-still-needs-approval")["reply_bytes"]
            .as_str()
            .unwrap(),
    )
    .unwrap()
}

/// The recorded list on a computer where the skill no longer needs it.
fn approved_there(case: &str) -> Value {
    serde_json::from_str(exchange(case)["reply_bytes"].as_str().unwrap()).unwrap()
}

/// This computer's list once the skill is installed: selected, approved
/// and ready here.
fn ready_here() -> Value {
    let mut list = approved_there("other-computer-already-approved");
    rows(&mut list)[0]["here"] = json!("active");
    list
}

/// The recorded request of `case` as the computer got it: its parameters.
fn request_of(case: &str) -> Value {
    let asked: Value =
        serde_json::from_str(exchange(case)["request_bytes"].as_str().unwrap()).unwrap();
    asked["params"].clone()
}

/// What each computer row of the dialog on top says to a screen reader, in
/// order, as the result's tests read them.
pub(super) fn computer_rows(rt: &Runtime<App>) -> Vec<String> {
    let mut rows = Vec::new();
    for e in rt.elements().iter().filter(|e| !e.exiting) {
        let Some(at) = e
            .key
            .as_deref()
            .and_then(|key| key.strip_prefix("catalog-review-computer-"))
            .and_then(|at| at.parse::<usize>().ok())
        else {
            continue;
        };
        if at != rows.len() {
            break;
        }
        rows.push(e.label.clone().unwrap_or_default());
    }
    rows
}

/// Whether the row `at`'s Review… is drawn and can be pressed.
pub(super) fn review_ready(rt: &Runtime<App>, at: usize) -> bool {
    super::super::control(rt, &review_key(at)).is_some_and(|e| !e.disabled)
}

/// What Workshop's Review… was drawn for over the link numbered `number`,
/// shown by its own name.
fn workshop_offer(number: u64) -> crate::panes::catalog::review::remote::Offer {
    crate::panes::catalog::review::remote::Offer {
        subject: skill(),
        number,
        machine: WORKSHOP.1.into(),
        label: WORKSHOP.2.into(),
    }
}

/// The skill's exact release, the one every recording names.
fn skill() -> PackageRef {
    release(SKILL)
}

/// Installs the skill from its side as recorded, and waits until the
/// Install's result shows this computer's row.
fn install_skill(rt: &mut Runtime<App>, here: &Here) {
    pick(rt, SKILL, Pick::Package(SKILL.into()));
    let action = format!("catalog-{}-action", pane_of(rt, Component::Package));
    until(rt, "Install", |rt| {
        super::super::control(rt, &action).is_some_and(|e| !e.disabled)
    });
    here.queue(
        Op::CatalogReviewPrepare,
        super::super::recorded(scenes::SKILL, "phone-prepare-skill"),
    );
    press(rt, &action);
    until(rt, "Install ready", |rt| approve(rt) == Some(true));
    here.queue_then(
        Op::CatalogReviewApply,
        super::super::recorded(scenes::SKILL, "phone-apply"),
        ready_here(),
    );
    press(rt, INSTALL);
    until(rt, "the Install's result", |rt| {
        computer_rows(rt)
            .first()
            .is_some_and(|row| row.ends_with(": Ready to use"))
    });
}

/// Installs the skill from its side as recorded, with Office and Workshop
/// paired once the result is open, each listing `office` and `workshop`;
/// waits until every computer's row is drawn.
pub(super) fn install_with(
    rt: &mut Runtime<App>,
    here: &Here,
    fleet: &Fleet,
    office: Value,
    workshop: Value,
) {
    install_skill(rt, here);
    fleet.list(OFFICE.0, office);
    fleet.list(WORKSHOP.0, workshop);
    let paired = fleet.clone();
    rt.update(move |s, _| paired.pair(s));
    settle(rt, 3);
    let connected = fleet.clone();
    rt.update(move |s, _| connected.connect(s, &[OFFICE.0, WORKSHOP.0], &[]));
    until(rt, "every computer's row", |rt| {
        computer_rows(rt).len() == 3
            && !computer_rows(rt)[1..]
                .iter()
                .any(|row| row.ends_with("Status unknown") || row.ends_with("Offline"))
    });
}

/// A window with Studio standing in for this computer, its catalog listing
/// the skill.
pub(super) fn skill_window(here: &Here) -> Runtime<App> {
    window(SIZE, here, vec![public(SKILL, "skill", "1.0.0")])
}

/// Presses row `at`'s Review… once it can be pressed, and waits until the
/// review of approving the skill on `computer` can be approved.
pub(super) fn review_on(rt: &mut Runtime<App>, at: usize, computer: &str) {
    until(rt, "the row's Review\u{2026}", |rt| review_ready(rt, at));
    press(rt, &review_key(at));
    until(rt, "Approve ready", |rt| {
        approve(rt) == Some(true) && shows(rt, &words::approval_heading(computer, false))
    });
}

/// Workshop and Office both still need to approve the skill. Each row has
/// its own Review…; Workshop's prepares on Workshop alone, over its link,
/// with exactly the recorded request, and closing that review brings the
/// result back with Office's row as it was. Office's then prepares on
/// Office alone, and its Approve sends exactly one apply there, through
/// the window's input gate: Workshop, and this computer, get no approval.
/// Office's list, read again after, needs no approval there any more.
#[test]
fn each_computer_reviews_and_approves_on_its_own_link() {
    use crate::source::catalog_reads::{hold_test_reply, release_test_reply};
    use crate::test_support::waiting;

    let here = Here::new(list(Vec::new()));
    let fleet = Fleet::default();
    let mut rt = skill_window(&here);
    install_with(&mut rt, &here, &fleet, needs_approval(), needs_approval());
    assert_eq!(
        computer_rows(&rt)[1..],
        ["Office: Needs approval", "Workshop: Needs approval"]
    );
    assert!(shows(&rt, "@example/hello-skill \u{b7} 1.0.0"));
    assert!(shows(
        &rt,
        "Each approval covers one computer. You verify it\u{2019}s you on this device."
    ));
    assert!(spoken(&rt, "Review for Workshop") && spoken(&rt, "Review for Office"));
    assert!(super::super::control(&rt, &review_key(STUDIO_ROW)).is_none());
    let (here_prepares, here_applies, _) = here.counts();

    fleet.queue(
        WORKSHOP.0,
        Op::CatalogReviewPrepare,
        answer("remote-desktop-prepare"),
    );
    review_on(&mut rt, WORKSHOP_ROW, "Workshop");
    assert_eq!(
        fleet.sent(WORKSHOP.0, Op::CatalogReviewPrepare),
        [request_of("remote-desktop-prepare")]
    );
    assert_eq!(fleet.count(OFFICE.0, Op::CatalogReviewPrepare), 0);
    assert!(shows(&rt, &words::approve_on("Workshop")));
    assert!(shows(&rt, &"Needs approval on Workshop".to_uppercase()));
    assert!(shows(
        &rt,
        "This approval covers only the listed version on Workshop."
    ));
    press(&mut rt, CANCEL);
    until(&mut rt, "the result again", |rt| {
        !shows(rt, &words::approval_heading("Workshop", false)) && computer_rows(rt).len() == 3
    });
    assert_eq!(
        computer_rows(&rt)[1..],
        ["Office: Needs approval", "Workshop: Needs approval"]
    );

    fleet.queue(
        OFFICE.0,
        Op::CatalogReviewPrepare,
        answer("phone-prepare-on-target"),
    );
    review_on(&mut rt, OFFICE_ROW, "Office");
    assert_eq!(
        fleet.sent(OFFICE.0, Op::CatalogReviewPrepare),
        [request_of("phone-prepare-on-target")]
    );
    fleet.queue(
        OFFICE.0,
        Op::CatalogReviewApply,
        answer("remote-desktop-apply"),
    );
    fleet.list(OFFICE.0, approved_there("target-computer-now-approved"));
    crate::gate::take_authorized();
    rt.update(|s, _| hold_test_reply(s, Op::CatalogReviewApply));
    let seen = waiting::observe(
        &mut rt,
        INSTALL,
        |_| fleet.count(OFFICE.0, Op::CatalogReviewApply) == 1,
        |rt| rt.update(|s, _| release_test_reply(s)),
        |rt| shows(rt, "Approved @example/hello-skill 1.0.0 for Office."),
    );
    assert!(
        seen.while_waiting().is_empty(),
        "{:?}",
        seen.while_waiting()
    );
    assert_eq!(seen.focus_problem(), None);
    let applied = fleet.sent(OFFICE.0, Op::CatalogReviewApply);
    assert_eq!(applied.len(), 1, "one apply for one press");
    // The gate let through exactly this approval, on Office alone.
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1, "{authorized:?}");
    assert!(
        authorized[0].target.contains("paired:test-device-office"),
        "{authorized:?}"
    );
    assert_eq!(
        (&applied[0]["review_id"], &applied[0]["review_digest"]),
        (&json!("<review-7>"), &json!("<review-digest-7>"))
    );
    assert_eq!(fleet.count(WORKSHOP.0, Op::CatalogReviewApply), 0);
    assert_eq!(here.counts().0, here_prepares);
    assert_eq!(here.counts().1, here_applies);
    assert_eq!(here.count(Op::CatalogReviewStatus), 0);

    press(&mut rt, CANCEL);
    // Office no longer needs approval, so its row follows Workshop's.
    until(&mut rt, "the result, Office approved", |rt| {
        computer_rows(rt).len() == 3 && row_named(rt, "Office") == Some(2)
    });
    // The keyboard is back on Office's row, which offers no review now.
    until(&mut rt, "the keyboard on Office's row", |rt| {
        super::super::focused(rt).is_some_and(|(key, _)| key == Some(row_key(2)))
    });
    assert!(super::super::control(&rt, &review_key(2)).is_none());
    assert_eq!(
        computer_rows(&rt)[1],
        "Workshop: Needs approval",
        "Workshop's row unchanged"
    );
    assert!(review_ready(&rt, 1));
    assert_eq!(fleet.count(WORKSHOP.0, Op::CatalogReviewApply), 0);
}

/// A link that drops and comes back retires the review it rested on and
/// its press: the review says it is out of date because the computer or its
/// connection changed, claiming no new version, and neither
/// the press drawn before, a click on Approve, nor Return sends anything.
/// A Review… press drawn for the old link opens nothing either.
#[test]
fn a_link_that_comes_back_retires_the_review_and_its_press() {
    let here = Here::new(list(Vec::new()));
    let fleet = Fleet::default();
    let mut rt = skill_window(&here);
    install_with(&mut rt, &here, &fleet, needs_approval(), needs_approval());
    let saved = attempt_key(&rt).expect("the Install's saved result");
    let old = rt
        .state
        .data
        .computer_bindings
        .get(WORKSHOP.0)
        .unwrap()
        .number;
    fleet.queue(
        WORKSHOP.0,
        Op::CatalogReviewPrepare,
        answer("remote-desktop-prepare"),
    );
    review_on(&mut rt, WORKSHOP_ROW, "Workshop");
    let before = drawn(&rt);

    let back = fleet.clone();
    rt.update(move |s, _| back.connect(s, &[OFFICE.0, WORKSHOP.0], &[WORKSHOP.0]));
    until(&mut rt, "the review out of date", |rt| {
        shows(rt, words::APPROVAL_CHANGED) && shows(rt, words::APPROVAL_TARGET_CHANGED_ASIDE)
    });
    assert_eq!(approve(&rt), None, "Approve is gone");
    press_every_way(&mut rt, &before);
    assert_eq!(fleet.reviews_sent(), 1, "only the first prepare went out");

    // The result's Review… drawn over the old link opens nothing.
    press(&mut rt, CANCEL);
    until(&mut rt, "the result again", |rt| {
        computer_rows(rt).len() == 3
    });
    let pane = opened(&rt).unwrap().pane;
    let drawn_for = saved.clone();
    rt.update(move |s, tx| {
        crate::panes::catalog::review::remote::open(
            s,
            pane,
            review_key(WORKSHOP_ROW),
            WORKSHOP.0,
            &workshop_offer(old),
            &drawn_for,
            tx,
        )
    });
    settle(&mut rt, 5);
    assert_eq!(fleet.reviews_sent(), 1);
    assert_eq!(attempt_key(&rt).as_deref(), Some(saved.as_str()));
}

#[test]
fn the_review_expires_when_its_computer_name_moves_to_another_computer() {
    let here = Here::new(list(Vec::new()));
    let fleet = Fleet::default();
    let mut rt = skill_window(&here);
    install_with(&mut rt, &here, &fleet, needs_approval(), needs_approval());
    fleet.queue(
        WORKSHOP.0,
        Op::CatalogReviewPrepare,
        answer("remote-desktop-prepare"),
    );
    review_on(&mut rt, WORKSHOP_ROW, "Workshop");
    let before = drawn(&rt);
    let number = rt
        .state
        .data
        .computer_bindings
        .get(WORKSHOP.0)
        .unwrap()
        .number;
    rt.update(|s, _| {
        for device in &mut s.data.computers.inventory.as_mut().unwrap().devices {
            let name = if device.fingerprint == OFFICE.0 {
                WORKSHOP.2
            } else {
                OFFICE.2
            };
            device.name = Some(name.to_string());
        }
    });
    settle(&mut rt, 4);
    assert_eq!(
        rt.state
            .data
            .computer_bindings
            .get(WORKSHOP.0)
            .unwrap()
            .number,
        number
    );
    assert_eq!(rt.state.data.computer_label(WORKSHOP.0), Some("Office"));
    assert_ne!(
        approve(&rt),
        Some(true),
        "the old computer name still offers Approve"
    );
    press_every_way(&mut rt, &before);
    assert_eq!(
        fleet.count(WORKSHOP.0, Op::CatalogReviewApply),
        0,
        "approved Office under Workshop's old name"
    );
    assert_eq!(fleet.count(OFFICE.0, Op::CatalogReviewApply), 0);
}

/// A pairing that ends while the review is open retires it the same way.
#[test]
fn a_pairing_that_ends_retires_the_review() {
    let here = Here::new(list(Vec::new()));
    let fleet = Fleet::default();
    let mut rt = skill_window(&here);
    install_with(&mut rt, &here, &fleet, needs_approval(), needs_approval());
    fleet.queue(
        WORKSHOP.0,
        Op::CatalogReviewPrepare,
        answer("remote-desktop-prepare"),
    );
    review_on(&mut rt, WORKSHOP_ROW, "Workshop");
    let before = drawn(&rt);
    let gone = fleet.clone();
    rt.update(move |s, _| gone.connect(s, &[OFFICE.0], &[]));
    until(&mut rt, "the review out of date", |rt| {
        shows(rt, words::APPROVAL_CHANGED)
    });
    press_every_way(&mut rt, &before);
    assert_eq!(fleet.count(WORKSHOP.0, Op::CatalogReviewApply), 0);
}

/// The apply's answer is lost: the review says Workshop hasn't confirmed
/// the result, and offers Check status, which reads the status on Workshop
/// by the approval's own key once and sends the approval nowhere again.
/// The recorded status says it was saved, and Workshop's list, read again,
/// no longer needs approval.
#[test]
fn a_lost_answer_is_read_by_its_status_and_never_sent_again() {
    let here = Here::new(list(Vec::new()));
    let fleet = Fleet::default();
    let mut rt = skill_window(&here);
    install_with(&mut rt, &here, &fleet, needs_approval(), needs_approval());
    fleet.queue(
        WORKSHOP.0,
        Op::CatalogReviewPrepare,
        answer("phone-prepare-on-target"),
    );
    review_on(&mut rt, WORKSHOP_ROW, "Workshop");
    fleet.queue(WORKSHOP.0, Op::CatalogReviewApply, lost());
    press(&mut rt, INSTALL);
    until(&mut rt, "the result unconfirmed", |rt| {
        shows(rt, "Workshop hasn\u{2019}t confirmed the result.")
            && shows(rt, words::APPROVAL_STATUS_ASIDE)
            && check_status_shown(rt)
    });
    assert!(shows(&rt, &words::approval_heading("Workshop", true)));
    let key = attempt_key(&rt).expect("the approval sent");
    settle(&mut rt, 10);
    assert_eq!(
        fleet.count(WORKSHOP.0, Op::CatalogReviewApply),
        1,
        "sent again"
    );
    assert_eq!(fleet.count(WORKSHOP.0, Op::CatalogReviewStatus), 0);

    fleet.queue(
        WORKSHOP.0,
        Op::CatalogReviewStatus,
        answer("phone-check-lost-apply"),
    );
    fleet.list(WORKSHOP.0, approved_there("target-computer-now-approved"));
    press(&mut rt, ACT);
    until(&mut rt, "the receipt", |rt| {
        shows(rt, "Approved @example/hello-skill 1.0.0 for Workshop.")
    });
    assert_eq!(
        fleet.sent(WORKSHOP.0, Op::CatalogReviewStatus),
        [json!({"request_key": key})]
    );
    assert_eq!(fleet.count(WORKSHOP.0, Op::CatalogReviewApply), 1);
    assert_eq!(fleet.count(OFFICE.0, Op::CatalogReviewStatus), 0);
    assert_eq!(here.count(Op::CatalogReviewStatus), 0);
}

/// Workshop's service predates approving from another computer and
/// refuses the review with `approve_here_local_only`: the review says so
/// plainly, for Workshop, and nothing is asked of it again.
#[test]
fn an_older_service_refuses_plainly_and_is_asked_nothing_again() {
    let here = Here::new(list(Vec::new()));
    let fleet = Fleet::default();
    let mut rt = skill_window(&here);
    install_with(&mut rt, &here, &fleet, needs_approval(), needs_approval());
    fleet.queue(
        WORKSHOP.0,
        Op::CatalogReviewPrepare,
        refused(
            "caller_forbidden",
            json!({"reason": "approve_here_local_only"}),
        ),
    );
    until(&mut rt, "the row's Review\u{2026}", |rt| {
        review_ready(rt, WORKSHOP_ROW)
    });
    press(&mut rt, &review_key(WORKSHOP_ROW));
    let refusal = words::approval_local_only("Workshop");
    until(&mut rt, "the refusal", |rt| shows(rt, &refusal));
    settle(&mut rt, 10);
    assert_eq!(approve(&rt), None);
    assert!(!super::super::control(&rt, ACT).is_some_and(|e| !e.disabled));
    assert_eq!(fleet.reviews_sent(), 1);
}

/// From the keyboard alone: Tab reaches each row's Review…, Return on
/// Workshop's opens Workshop's review, and Esc brings the result back with
/// the keyboard on that Review…. Each row says its name and status, and
/// each Review… the computer it reviews for.
#[test]
fn the_keyboard_reaches_each_review_and_return_opens_it() {
    let here = Here::new(list(Vec::new()));
    let fleet = Fleet::default();
    let mut rt = skill_window(&here);
    install_with(&mut rt, &here, &fleet, needs_approval(), needs_approval());
    until(&mut rt, "both Review\u{2026} ready", |rt| {
        review_ready(rt, OFFICE_ROW) && review_ready(rt, WORKSHOP_ROW)
    });
    assert!(spoken(&rt, "Workshop: Needs approval") && spoken(&rt, "Office: Needs approval"));
    focus_surface(&mut rt);
    let mut reached = Vec::new();
    for _ in 0..8 {
        super::super::key(&mut rt, Key::Tab);
        if let Some((Some(key), _)) = super::super::focused(&rt) {
            reached.push(key);
        }
    }
    let office = review_key(OFFICE_ROW);
    let workshop = review_key(WORKSHOP_ROW);
    let first_office = reached.iter().position(|key| *key == office);
    let first_workshop = reached.iter().position(|key| *key == workshop);
    assert!(
        first_office.is_some_and(|office| first_workshop.is_some_and(|workshop| office < workshop)),
        "Tab reached {reached:?}"
    );
    assert!(
        !reached.contains(&row_key(OFFICE_ROW)),
        "Tab stops on a row: {reached:?}"
    );
    // A bounded walk: a Review… Tab never reaches fails here, not by
    // hanging.
    for _ in 0..12 {
        if super::super::focused(&rt)
            .is_some_and(|(key, _)| key.as_deref() == Some(workshop.as_str()))
        {
            break;
        }
        super::super::key(&mut rt, Key::Tab);
    }
    assert!(
        super::super::focused(&rt)
            .is_some_and(|(key, _)| key.as_deref() == Some(workshop.as_str())),
        "Tab never reached Workshop's Review\u{2026}"
    );
    fleet.queue(
        WORKSHOP.0,
        Op::CatalogReviewPrepare,
        answer("remote-desktop-prepare"),
    );
    super::super::key(&mut rt, Key::Enter);
    until(&mut rt, "Workshop's review", |rt| {
        approve(rt) == Some(true) && shows(rt, &words::approval_heading("Workshop", false))
    });
    super::super::key(&mut rt, Key::Escape);
    until(
        &mut rt,
        "the keyboard back on Workshop's Review\u{2026}",
        |rt| {
            super::super::focused(rt)
                .is_some_and(|(key, _)| key.as_deref() == Some(workshop.as_str()))
        },
    );
    assert_eq!(fleet.count(WORKSHOP.0, Op::CatalogReviewApply), 0);
}

/// A window a script drives lets no press through its input gate: Approve
/// on Workshop's review sends Workshop nothing, and nothing is authorized.
#[test]
fn a_press_the_gate_refuses_sends_nothing_to_the_computer() {
    let here = Here::new(list(Vec::new()));
    let fleet = Fleet::default();
    let mut rt = skill_window(&here);
    install_with(&mut rt, &here, &fleet, needs_approval(), needs_approval());
    fleet.queue(
        WORKSHOP.0,
        Op::CatalogReviewPrepare,
        answer("remote-desktop-prepare"),
    );
    review_on(&mut rt, WORKSHOP_ROW, "Workshop");
    fleet.queue(
        WORKSHOP.0,
        Op::CatalogReviewApply,
        answer("remote-desktop-apply"),
    );
    crate::gate::take_authorized();
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press(&mut rt, INSTALL);
    settle(&mut rt, 10);
    assert_eq!(fleet.count(WORKSHOP.0, Op::CatalogReviewApply), 0);
    assert!(crate::gate::take_authorized().is_empty());
}

/// Gives the paired computers the names in `names`, by fingerprint, as a
/// renaming in the Computers list does, with every pairing and link kept.
fn rename(s: &mut App, names: &[(&str, &str)]) {
    for device in &mut s.data.computers.inventory.as_mut().unwrap().devices {
        if let Some((_, name)) = names
            .iter()
            .find(|(fingerprint, _)| *fingerprint == device.fingerprint)
        {
            device.name = Some((*name).to_string());
        }
    }
}

/// Workshop is renamed Office and Office Workshop while Workshop's review
/// is open: the review ends as out of date because the computer changed,
/// claiming no new version, and stays ended once the names go back. A
/// fresh review of the same computer opens under its new name and
/// prepares on that same computer.
#[test]
fn a_renamed_computer_ends_its_review_for_good_and_a_new_one_takes_the_new_name() {
    let here = Here::new(list(Vec::new()));
    let fleet = Fleet::default();
    let mut rt = skill_window(&here);
    install_with(&mut rt, &here, &fleet, needs_approval(), needs_approval());
    fleet.queue(
        WORKSHOP.0,
        Op::CatalogReviewPrepare,
        answer("remote-desktop-prepare"),
    );
    review_on(&mut rt, WORKSHOP_ROW, "Workshop");
    let swapped = [(WORKSHOP.0, OFFICE.2), (OFFICE.0, WORKSHOP.2)];
    rt.update(move |s, _| rename(s, &swapped));
    until(&mut rt, "the review out of date", |rt| {
        shows(rt, words::APPROVAL_CHANGED) && shows(rt, words::APPROVAL_TARGET_CHANGED_ASIDE)
    });
    assert!(!shows(
        &rt,
        "Workshop now lists a different version. Nothing was approved."
    ));
    let back = [(WORKSHOP.0, WORKSHOP.2), (OFFICE.0, OFFICE.2)];
    rt.update(move |s, _| rename(s, &back));
    settle(&mut rt, 5);
    assert_eq!(approve(&rt), None, "the review came back with the name");
    assert!(shows(&rt, words::APPROVAL_TARGET_CHANGED_ASIDE));

    // Under its new name the same computer opens a fresh review.
    rt.update(move |s, _| rename(s, &swapped));
    press(&mut rt, CANCEL);
    until(&mut rt, "the result again", |rt| {
        computer_rows(rt).len() == 3
    });
    let at = row_named(&rt, "Office").expect("the row of the computer now called Office");
    let (office_prepares, workshop_prepares) = (
        fleet.count(OFFICE.0, Op::CatalogReviewPrepare),
        fleet.count(WORKSHOP.0, Op::CatalogReviewPrepare),
    );
    fleet.queue(
        WORKSHOP.0,
        Op::CatalogReviewPrepare,
        answer("remote-desktop-prepare"),
    );
    review_on(&mut rt, at, "Office");
    assert_eq!(
        fleet.count(WORKSHOP.0, Op::CatalogReviewPrepare),
        workshop_prepares + 1
    );
    assert_eq!(
        fleet.count(OFFICE.0, Op::CatalogReviewPrepare),
        office_prepares
    );
    assert_eq!(fleet.reviews_sent(), 2);
}

/// The rename and the press land in the same step, before any poll: the
/// press itself finds the review's name stale, sends nothing and ends the
/// review.
#[test]
fn a_press_after_a_rename_sends_nothing_even_before_the_next_poll() {
    let here = Here::new(list(Vec::new()));
    let fleet = Fleet::default();
    let mut rt = skill_window(&here);
    install_with(&mut rt, &here, &fleet, needs_approval(), needs_approval());
    fleet.queue(
        WORKSHOP.0,
        Op::CatalogReviewPrepare,
        answer("remote-desktop-prepare"),
    );
    review_on(&mut rt, WORKSHOP_ROW, "Workshop");
    fleet.queue(
        WORKSHOP.0,
        Op::CatalogReviewApply,
        answer("remote-desktop-apply"),
    );
    let (id, old) = drawn(&rt);
    rt.update(move |s, tx| {
        rename(s, &[(WORKSHOP.0, "Studio annex")]);
        crate::panes::catalog::review::install_pressed(s, id, &old, tx);
    });
    settle(&mut rt, 5);
    assert_eq!(fleet.count(WORKSHOP.0, Op::CatalogReviewApply), 0);
    assert!(shows(&rt, words::APPROVAL_TARGET_CHANGED_ASIDE));
}

/// An approval whose answer was lost keeps the computer it went to through
/// a rename: it still says Workshop hasn't confirmed the result, and Check
/// status reads that same computer by the approval's key.
#[test]
fn a_lost_approval_keeps_its_computer_through_a_rename() {
    let here = Here::new(list(Vec::new()));
    let fleet = Fleet::default();
    let mut rt = skill_window(&here);
    install_with(&mut rt, &here, &fleet, needs_approval(), needs_approval());
    fleet.queue(
        WORKSHOP.0,
        Op::CatalogReviewPrepare,
        answer("phone-prepare-on-target"),
    );
    review_on(&mut rt, WORKSHOP_ROW, "Workshop");
    fleet.queue(WORKSHOP.0, Op::CatalogReviewApply, lost());
    press(&mut rt, INSTALL);
    until(&mut rt, "the result unconfirmed", check_status_shown);
    let key = attempt_key(&rt).expect("the approval sent");
    let swapped = [(WORKSHOP.0, OFFICE.2), (OFFICE.0, WORKSHOP.2)];
    rt.update(move |s, _| rename(s, &swapped));
    settle(&mut rt, 5);
    assert!(shows(&rt, "Workshop hasn\u{2019}t confirmed the result."));
    assert!(check_status_shown(&rt));
    fleet.queue(
        WORKSHOP.0,
        Op::CatalogReviewStatus,
        answer("phone-check-lost-apply"),
    );
    press(&mut rt, ACT);
    until(&mut rt, "the receipt", |rt| {
        shows(rt, "Approved @example/hello-skill 1.0.0 for Workshop.")
    });
    assert_eq!(
        fleet.sent(WORKSHOP.0, Op::CatalogReviewStatus),
        [json!({"request_key": key})]
    );
    assert_eq!(fleet.count(OFFICE.0, Op::CatalogReviewStatus), 0);
    assert_eq!(fleet.count(WORKSHOP.0, Op::CatalogReviewApply), 1);
}

/// The row of the computer with exactly the label `label`, by what it says.
fn row_labelled(rt: &Runtime<App>, label: &str) -> Option<usize> {
    computer_rows(rt)
        .iter()
        .position(|row| row.split_once(": ").is_some_and(|(name, _)| name == label))
}

/// Office is renamed "  workshop " while Workshop's Review… is drawn and
/// its review is open: the names are the same once trimmed and compared
/// regardless of case, so each computer now goes by its name and the
/// shortest start of its pairing id, as on every other page.
/// The open review ends, a Review… press drawn before the rename opens
/// nothing, and a fresh review takes the new label and prepares on
/// Workshop alone.
#[test]
fn a_shared_name_labels_each_computer_by_its_pairing_id_and_needs_a_fresh_review() {
    let here = Here::new(list(Vec::new()));
    let fleet = Fleet::default();
    let mut rt = skill_window(&here);
    install_with(&mut rt, &here, &fleet, needs_approval(), needs_approval());
    let saved = attempt_key(&rt).expect("the Install's saved result");
    let number = rt
        .state
        .data
        .computer_bindings
        .get(WORKSHOP.0)
        .unwrap()
        .number;
    fleet.queue(
        WORKSHOP.0,
        Op::CatalogReviewPrepare,
        answer("remote-desktop-prepare"),
    );
    review_on(&mut rt, WORKSHOP_ROW, "Workshop");
    rt.update(|s, _| rename(s, &[(OFFICE.0, "  workshop ")]));
    until(&mut rt, "the review out of date", |rt| {
        shows(rt, words::APPROVAL_TARGET_CHANGED_ASIDE)
    });
    assert_eq!(approve(&rt), None);
    press(&mut rt, CANCEL);
    until(&mut rt, "both labelled by pairing id", |rt| {
        row_labelled(rt, "Workshop \u{b7} test-device-w").is_some()
            && row_labelled(rt, "workshop \u{b7} test-device-o").is_some()
    });
    assert!(spoken(&rt, "Review for Workshop \u{b7} test-device-w"));
    assert!(spoken(&rt, "Review for workshop \u{b7} test-device-o"));

    // A press drawn while Workshop was called "Workshop" opens nothing.
    let pane = opened(&rt).unwrap().pane;
    let drawn_for = saved.clone();
    rt.update(move |s, tx| {
        crate::panes::catalog::review::remote::open(
            s,
            pane,
            review_key(WORKSHOP_ROW),
            WORKSHOP.0,
            &workshop_offer(number),
            &drawn_for,
            tx,
        )
    });
    settle(&mut rt, 5);
    assert_eq!(attempt_key(&rt).as_deref(), Some(saved.as_str()));
    assert_eq!(fleet.reviews_sent(), 1);

    let at = row_labelled(&rt, "Workshop \u{b7} test-device-w").unwrap();
    fleet.queue(
        WORKSHOP.0,
        Op::CatalogReviewPrepare,
        answer("remote-desktop-prepare"),
    );
    review_on(&mut rt, at, "Workshop \u{b7} test-device-w");
    assert_eq!(fleet.count(WORKSHOP.0, Op::CatalogReviewPrepare), 2);
    assert_eq!(fleet.count(OFFICE.0, Op::CatalogReviewPrepare), 0);

    // The shared name going away changes the label again: the review ends.
    rt.update(|s, _| rename(s, &[(OFFICE.0, OFFICE.2)]));
    until(&mut rt, "the review out of date", |rt| {
        shows(rt, words::APPROVAL_TARGET_CHANGED_ASIDE)
    });
    assert_eq!(fleet.count(WORKSHOP.0, Op::CatalogReviewApply), 0);
}

/// A paired computer with no name goes by "Another computer" and the start
/// of its pairing id, in its row, its Review…'s spoken name and its review.
#[test]
fn a_computer_with_no_name_goes_by_the_start_of_its_pairing_id() {
    let here = Here::new(list(Vec::new()));
    let fleet = Fleet::default();
    let mut rt = skill_window(&here);
    install_with(&mut rt, &here, &fleet, needs_approval(), needs_approval());
    rt.update(|s, _| {
        for device in &mut s.data.computers.inventory.as_mut().unwrap().devices {
            if device.fingerprint == WORKSHOP.0 {
                device.name = None;
            }
        }
    });
    let label = "Another computer \u{b7} test-device-w";
    until(&mut rt, "the unnamed computer's row", |rt| {
        row_labelled(rt, label).is_some()
    });
    assert!(spoken(&rt, &format!("Review for {label}")));
    assert!(
        row_labelled(&rt, "Office").is_some(),
        "a unique name is kept"
    );
    let at = row_labelled(&rt, label).unwrap();
    fleet.queue(
        WORKSHOP.0,
        Op::CatalogReviewPrepare,
        answer("remote-desktop-prepare"),
    );
    review_on(&mut rt, at, label);
    assert!(shows(&rt, &format!("Approve for {label}")));
}

/// Two computers share a name and the first 8 digits of their pairing ids:
/// each label takes the shortest start that no other id has.
#[test]
fn ids_that_share_their_first_digits_take_longer_starts() {
    const FIRST: (&str, &str, &str) = (
        "abcdef12a0000000000000000000000a",
        "f1000000000000000000000000000001",
        "Workshop",
    );
    const SECOND: (&str, &str, &str) = (
        "abcdef12b0000000000000000000000b",
        "f2000000000000000000000000000002",
        "Workshop",
    );
    let here = Here::new(list(Vec::new()));
    let fleet = Fleet::default();
    fleet.pairing(&[FIRST, SECOND]);
    let mut rt = skill_window(&here);
    fleet.list(FIRST.0, needs_approval());
    fleet.list(SECOND.0, needs_approval());
    install_skill(&mut rt, &here);
    let paired = fleet.clone();
    rt.update(move |s, _| paired.pair(s));
    settle(&mut rt, 3);
    let connected = fleet.clone();
    rt.update(move |s, _| connected.connect(s, &[FIRST.0, SECOND.0], &[]));
    until(
        &mut rt,
        "both labelled, each with its Review\u{2026}",
        |rt| {
            row_labelled(rt, "Workshop \u{b7} abcdef12a").is_some()
                && row_labelled(rt, "Workshop \u{b7} abcdef12b").is_some()
                && review_ready(rt, 1)
                && review_ready(rt, 2)
        },
    );
    assert!(spoken(&rt, "Review for Workshop \u{b7} abcdef12a"));
    assert!(spoken(&rt, "Review for Workshop \u{b7} abcdef12b"));
}

/// While the directory of computers can't be read, no paired computer can
/// be told apart: its row keeps its name and its Review… can't be pressed.
#[test]
fn without_the_directory_no_paired_computer_offers_a_review() {
    let here = Here::new(list(Vec::new()));
    let fleet = Fleet::default();
    let mut rt = super::super::window_of(SIZE);
    let serving = here.clone();
    rt.update(move |s, _| {
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
        super::stand_by(s, &serving, vec![public(SKILL, "skill", "1.0.0")]);
        Shown::quiet(&mut s.data.project_computers).calls = Some(Arc::new(|_| {
            Err(subc_client_rs::CallError::NotSent("no directory".into()))
        }));
        s.show_view_keyed(alfonso_core::panes::catalog::TITLE);
    });
    settle(&mut rt, 2);
    rt.update(|s, _| crate::source::catalog_reads::approval_ready_for_test(s));
    settle(&mut rt, 2);
    install_with(&mut rt, &here, &fleet, needs_approval(), needs_approval());
    settle(&mut rt, 10);
    assert!(row_labelled(&rt, "Office").is_some() && row_labelled(&rt, "Workshop").is_some());
    for at in [OFFICE_ROW, WORKSHOP_ROW] {
        assert!(
            super::super::control(&rt, &review_key(at)).is_some_and(|e| e.disabled),
            "row {at}'s Review\u{2026} can be pressed"
        );
    }
    assert_eq!(fleet.reviews_sent(), 0);
}

/// An approval whose answer was lost is checked only on the machine it went
/// to: once Workshop's pairing names another machine id over the same
/// link, Check status reads nothing there.
#[test]
fn a_lost_approval_is_checked_only_on_its_own_machine() {
    let here = Here::new(list(Vec::new()));
    let fleet = Fleet::default();
    let mut rt = skill_window(&here);
    install_with(&mut rt, &here, &fleet, needs_approval(), needs_approval());
    fleet.queue(
        WORKSHOP.0,
        Op::CatalogReviewPrepare,
        answer("phone-prepare-on-target"),
    );
    review_on(&mut rt, WORKSHOP_ROW, "Workshop");
    fleet.queue(WORKSHOP.0, Op::CatalogReviewApply, lost());
    press(&mut rt, INSTALL);
    until(&mut rt, "Check status", check_status_shown);
    fleet.pairing(&[
        OFFICE,
        (WORKSHOP.0, "c0c0c0c000000000000000000000000d", WORKSHOP.2),
    ]);
    // Check status is pressed in the same step the pairing comes to name
    // another machine over the same link, before anything else follows it.
    fleet.queue(
        WORKSHOP.0,
        Op::CatalogReviewStatus,
        answer("phone-check-lost-apply"),
    );
    let id = opened(&rt).unwrap().opening_id();
    let repaired = fleet.clone();
    rt.update(move |s, tx| {
        repaired.pair(s);
        repaired.connect(s, &[OFFICE.0, WORKSHOP.0], &[]);
        crate::panes::catalog::review::act_pressed(s, id, Act::CheckStatus, tx);
    });
    settle(&mut rt, 5);
    assert_eq!(fleet.count(WORKSHOP.0, Op::CatalogReviewStatus), 0);
    assert_eq!(fleet.count(WORKSHOP.0, Op::CatalogReviewApply), 1);
}
