//! Approving a release on this computer from Catalog, in real windows: what a
//! press, a key, a second window, a reconnect, a refusal or a lost answer sends,
//! and what the window says after each. Every request goes to a stand-in for this
//! computer's Fonsos and Projects service that answers with the recorded exchanges
//! of `fixtures/catalog-review-v2/approve-here.json` and the installed lists of
//! `fixtures/catalog-installed-v1/ approval-here.json`, and counts what it was
//! sent.
//!
//! The facts an approval rests on come from the window tests' stand-ins,
//! never from a production path: a simulated connection epoch on an
//! offline runtime, a verified running Fonsos and Projects whose pin that
//! epoch holds with a watch of what's installed that has delivered its
//! first cursor (`approval_ready_for_test`), and a complete directory of
//! computers that names this computer. Nothing reaches a real service.

mod freshness;
mod presses;
mod recovery;
mod refusals;
mod remote;
mod results;
mod updates;
mod windows;

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use alfonso_core::gate::Gate;
use alfonso_core::panes::catalog::Pick;
use alfonso_core::panes::catalog::review::Drawn;
use alfonso_core::wire::Op;
use alfonso_core::wire::cloud_catalog::{Failure, Get, Reply as Fetched};
use alfonso_core::wire::projects::review::PackageRef;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::{Answer, focus_surface, press, reviewing, settle};
use crate::panes::catalog::review::{self, INSTALL};
use crate::panes::catalog::review_scenes as scenes;
use crate::shown::Shown;
use crate::source::catalog_reads::{approval_ready_for_test, review_facts};
use crate::state::App;
use crate::views::Component;

const APPROVAL_HERE: &str =
    include_str!("../../../fixtures/catalog-installed-v1/approval-here.json");
const APPROVE: &str = include_str!("../../../fixtures/catalog-review-v2/approve-here.json");
const BROWSE: &str = include_str!("../../../fixtures/catalog-browse-v1/browse.json");
const DIRECTORY: &str = include_str!("../../../fixtures/connectors-directory-v1/replies.json");

/// Both personas depend on the same flow. The recorded approval of the
/// skill is separate, so approving the flow must not clear the skill.
pub(super) const PERSONA: &str = "@example/persona-cto";
pub(super) const SECOND: &str = "@example/persona-second-root";
pub(super) const FLOW: &str = "@example/flow-board-tidy";
pub(super) const SKILL: &str = "@example/hello-skill";

/// The recorded installed lists, by what each still asks this computer to
/// approve: the flow alone, and neither the persona nor the flow.
pub(super) const FLOW_ONLY: &str = "parent-approved-but-dependency-needs-approval";
pub(super) const NEITHER: &str = "release-and-dependency-approved";

/// This computer's machine id as the directory gives it, and another
/// computer's, which a reconnect may reach instead.
pub(super) const STUDIO: &str = "1234567890abcdef1234567890abcdef";
pub(super) const OTHER: &str = "fedcba0987654321fedcba0987654321";

/// The supervised spawn of Fonsos and Projects the window tests' pin
/// names; another number is a replacement service.
pub(super) const SPAWN: u64 = 7;

/// The window size these tests draw at: the regular one of the three the
/// approval was drawn at.
pub(super) const SIZE: (f32, f32) = (1280., 800.);

/// The installed list Fonsos and Projects answered in the recorded `case`.
pub(super) fn transition(case: &str) -> Value {
    let all: Vec<Value> = serde_json::from_str(APPROVAL_HERE).unwrap();
    all.into_iter()
        .find(|record| record["case"] == case)
        .unwrap_or_else(|| panic!("no recorded list {case}"))["reply"]
        .clone()
}

/// The recorded exchange `case` of approving a release here.
pub(super) fn exchange(case: &str) -> Value {
    let all: Vec<Value> = serde_json::from_str(APPROVE).unwrap();
    all.into_iter()
        .find(|record| record["case"] == case)
        .unwrap_or_else(|| panic!("no recorded exchange {case}"))
}

/// The recorded exchange `case`'s answer, as the call returns it.
pub(super) fn answer(case: &str) -> Answer {
    super::recorded(APPROVE, case)
}

/// A selected row at 1.0.0 in an installed list, as the recordings write
/// one, marked as needing approval here or not, with the parents given.
pub(super) fn installed(name: &str, kind: &str, marked: bool, parents: Option<&[&str]>) -> Value {
    let mut row = json!({
        "name": name, "version": "1.0.0", "kind": kind, "pinned": true,
        "here": "unknown", "publisher": {"scope": "@example"},
        "used_by": {"agents": [], "projects": []}
    });
    if marked {
        row["approval_here"] = json!("needed");
    }
    if let Some(parents) = parents {
        row["required_by"] = json!(parents);
    }
    row
}

pub(super) fn list(rows: Vec<Value>) -> Value {
    json!({"result": {"packages": rows}})
}

/// The rows of an installed list.
pub(super) fn rows(list: &mut Value) -> &mut Vec<Value> {
    list["result"]["packages"]
        .as_array_mut()
        .expect("an installed list")
}

/// The row of `name` in the installed list `list`.
pub(super) fn row_of<'a>(list: &'a mut Value, name: &str) -> &'a mut Value {
    rows(list)
        .iter_mut()
        .find(|row| row["name"] == name)
        .unwrap_or_else(|| panic!("no row of {name}"))
}

/// The recorded list in which only the flow needs approval, with the
/// flow's `required_by` set to the two personas the recorded reviews name
/// as its parents. That recording gives the flow no `required_by`; the
/// link is what lets the unmarked persona offer the flow's approval.
pub(super) fn linked() -> Value {
    let mut list = transition(FLOW_ONLY);
    row_of(&mut list, FLOW)["required_by"] = json!([PERSONA, SECOND]);
    list
}

/// A public listing of `name` at `version`, as the catalog's host lists
/// one. No recorded browse page lists these packages, so every field is
/// made up; the approval's target comes from what's installed, never from
/// this row.
pub(super) fn public(name: &str, kind: &str, version: &str) -> Value {
    json!({
        "name": name, "kind": kind, "latest_version": version,
        "summary": "Listed publicly.", "first_party": false,
        "published_at": "2030-10-08T09:00:00Z"
    })
}

/// A refusal with the typed `code` and the `detail` given, as the service
/// sends one.
pub(super) fn refused(code: &str, detail: Value) -> Answer {
    Err(CallError::Module(
        serde_json::from_value(json!({"code": code, "message": "refused", "detail": detail}))
            .expect("a refusal"),
    ))
}

/// An answer lost on its way back: the request may have been carried out.
pub(super) fn lost() -> Answer {
    Err(CallError::OutcomeUnknown(
        std::io::Error::other("reply lost").into(),
    ))
}

/// The status read's answer that the approval was saved.
pub(super) fn status_applied() -> Answer {
    Ok(br#"{"result":{"state":"applied","generation":9}}"#.to_vec())
}

/// The recorded answer to a successful approval of the flow.
pub(super) fn approved() -> Answer {
    answer("apply-dependency-only")
}

/// This computer as the directory names it: its machine id and display
/// name, if it has one.
#[derive(Clone)]
pub(super) struct Computer {
    pub(super) machine: &'static str,
    pub(super) name: Option<&'static str>,
}

/// An answer queued for the next request of an operation, with what the
/// installed list holds once it is given, if that changes.
type Queued = (Op, Answer, Option<Value>);

/// An answer held back for the next request of an operation (of a source
/// range, at the offset named), until the test lets it go.
type Held = (Op, Option<u64>, Receiver<()>);

/// This computer's Fonsos and Projects for these tests: the installed
/// list it holds now, the answers queued for each operation, the answers
/// held back until a test lets them go, the computer its directory names,
/// and every request it got, in order.
#[derive(Clone)]
pub(super) struct Here {
    installed: Arc<Mutex<Value>>,
    sent: Arc<Mutex<Vec<(Op, Value)>>>,
    queued: Arc<Mutex<Vec<Queued>>>,
    held: Arc<Mutex<Vec<Held>>>,
    computer: Arc<Mutex<Computer>>,
}

impl Here {
    /// Fonsos and Projects on Studio, holding `installed`.
    pub(super) fn new(installed: Value) -> Self {
        Self {
            installed: Arc::new(Mutex::new(installed)),
            sent: Arc::default(),
            queued: Arc::default(),
            held: Arc::default(),
            computer: Arc::new(Mutex::new(Computer {
                machine: STUDIO,
                name: Some("Studio"),
            })),
        }
    }

    /// What the installed list holds from now on.
    pub(super) fn set(&self, installed: Value) {
        *self.installed.lock().unwrap() = installed;
    }

    /// The computer the directory names from its next read on.
    pub(super) fn name(&self, computer: Computer) {
        *self.computer.lock().unwrap() = computer;
    }

    /// Answers the next request for `op` with `answer`.
    pub(super) fn queue(&self, op: Op, answer: Answer) {
        self.queued.lock().unwrap().push((op, answer, None));
    }

    /// Answers the next request for `op` with `answer`, and holds
    /// `installed` from then on, as a write that changed what's installed.
    pub(super) fn queue_then(&self, op: Op, answer: Answer, installed: Value) {
        self.queued
            .lock()
            .unwrap()
            .push((op, answer, Some(installed)));
    }

    /// Holds the answer to the next request for `op` until the returned
    /// sender is used or dropped, as an answer still on its way would be.
    /// Hold only the prepares, source reads, approvals and status reads of
    /// an approval here: those go through a connection opened for the
    /// approval alone and are answered off the window's thread, so holding
    /// one never stops the window.
    pub(super) fn hold(&self, op: Op) -> Sender<()> {
        let (release, wait) = channel();
        self.held.lock().unwrap().push((op, None, wait));
        release
    }

    /// Holds the answer to the next read of a source range at `offset`,
    /// as [`Here::hold`] does.
    pub(super) fn hold_range(&self, offset: u64) -> Sender<()> {
        let (release, wait) = channel();
        self.held
            .lock()
            .unwrap()
            .push((Op::CatalogReviewSource, Some(offset), wait));
        release
    }

    /// The parameters of every request for `op`, in order.
    pub(super) fn sent(&self, op: Op) -> Vec<Value> {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .filter(|(sent, _)| *sent == op)
            .map(|(_, params)| params.clone())
            .collect()
    }

    pub(super) fn count(&self, op: Op) -> usize {
        self.sent(op).len()
    }

    /// How many prepares, approvals and installed-list reads were sent.
    pub(super) fn counts(&self) -> (usize, usize, usize) {
        (
            self.count(Op::CatalogReviewPrepare),
            self.count(Op::CatalogReviewApply),
            self.count(Op::CatalogInstalled),
        )
    }

    /// The request key of every status read, in order.
    pub(super) fn status_keys(&self) -> Vec<String> {
        self.sent(Op::CatalogReviewStatus)
            .iter()
            .map(|params| {
                params["request_key"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned()
            })
            .collect()
    }

    /// The answer to `params` for `op` when nothing is queued: the
    /// installed list as held now, the recorded review of the release a
    /// prepare names when its request is exactly the recorded one, the
    /// recorded update of the flow, the recorded ranges of the flow's
    /// source, and no users of a package. Anything else is an operation
    /// this stand-in doesn't offer.
    fn default_answer(&self, op: Op, params: &Value) -> Answer {
        match op {
            Op::CatalogInstalled => {
                Ok(serde_json::to_vec(&*self.installed.lock().unwrap()).unwrap())
            }
            Op::CatalogReviewPrepare if params["change"].get("update").is_some() => Ok(
                scenes::compared_update(scenes::IN_USE, "app-prepare-two-users"),
            ),
            Op::CatalogReviewCompare
                if params["package"] == FLOW && params["review_id"] == "<review-1>" =>
            {
                super::recorded(
                    include_str!("../../../fixtures/catalog-review-v2/phone.json"),
                    "phone-compare-board-tidy-update",
                )
            }
            Op::CatalogReviewPrepare if params["change"]["add"]["name"] == PERSONA => {
                super::recorded(scenes::CTO, "prepare-cto")
            }
            Op::CatalogReviewPrepare => {
                let case = match params["change"]["approve_here"]["name"].as_str() {
                    Some(PERSONA) => "phone-prepare",
                    Some(SECOND) => "prepare-second-approved-root",
                    Some(FLOW) => "prepare-dependency-only",
                    Some(SKILL) => "prepare-before-selection-change",
                    _ => return Err(CallError::NotSent("no recorded review of that".into())),
                };
                let record = exchange(case);
                let asked: Value =
                    serde_json::from_str(record["request_bytes"].as_str().unwrap()).unwrap();
                if asked["params"] != *params {
                    return Err(CallError::NotSent("not the recorded request".into()));
                }
                answer(case)
            }
            Op::CatalogReviewSource => match params["offset"].as_u64() {
                Some(0) => super::recorded(scenes::CTO, "source-first-chunk"),
                Some(16_384) => super::recorded(scenes::CTO, "source-last-chunk"),
                _ => Err(CallError::NotSent("no recorded range there".into())),
            },
            Op::CatalogUsedBy => Ok(serde_json::to_vec(&json!({
                "result": {"package": params["package"], "users": []}
            }))
            .unwrap()),
            _ => refused("unknown_method", json!({})),
        }
    }

    /// Stands in for Fonsos and Projects and the directory in the window.
    fn install(&self, s: &mut App) {
        let here = self.clone();
        Shown::quiet(&mut s.data.cloud_catalog).calls = Some(Arc::new(move |request| {
            let (op, params) = (request.op(), request.params().clone());
            here.sent.lock().unwrap().push((op, params.clone()));
            let wait = {
                let mut held = here.held.lock().unwrap();
                held.iter()
                    .position(|(held, offset, _)| {
                        *held == op
                            && offset.is_none_or(|offset| params["offset"].as_u64() == Some(offset))
                    })
                    .map(|at| held.remove(at).2)
            };
            if let Some(wait) = wait {
                // A test that forgets to let an answer go fails on its own
                // deadline instead of holding this thread for good.
                let _ = wait.recv_timeout(Duration::from_secs(10));
            }
            let queued = {
                let mut queued = here.queued.lock().unwrap();
                queued
                    .iter()
                    .position(|(queued, _, _)| *queued == op)
                    .map(|at| queued.remove(at))
            };
            match queued {
                Some((_, answer, then)) => {
                    if let Some(installed) = then {
                        here.set(installed);
                    }
                    answer
                }
                None => here.default_answer(op, &params),
            }
        }));
        let here = self.clone();
        Shown::quiet(&mut s.data.project_computers).calls = Some(Arc::new(move |_| {
            let Computer { machine, name } = here.computer.lock().unwrap().clone();
            let mut computer = json!({"machine": machine});
            if let Some(name) = name {
                computer["name"] = json!(name);
            }
            Ok(serde_json::to_vec(&json!({"result": {
                "generation": 1, "thisComputer": machine, "projects": [],
                "workspaces": [{"workspaceId": "ws-here", "computers": [computer]}]
            }}))
            .unwrap())
        }));
    }
}

/// The catalog's host as its recording answers it, listing `extra` after
/// the recorded packages.
fn host(s: &mut App, extra: Vec<Value>) {
    fn recorded(file: &str, name: &str) -> Fetched {
        let all: Value = serde_json::from_str(file).unwrap();
        let record = &all[name];
        let body = match record.get("body_hex") {
            Some(hex) => hex::decode(hex.as_str().unwrap()).unwrap(),
            None => record["body"].as_str().unwrap().as_bytes().to_vec(),
        };
        Fetched {
            status: record["status"].as_u64().unwrap() as u16,
            etag: record["headers"]["etag"].as_str().map(str::to_owned),
            body,
        }
    }
    Shown::quiet(&mut s.data.cloud_catalog).fetch = Some(Arc::new(move |get: Get| {
        Ok::<Fetched, Failure>(match get.path() {
            "/v1/browse" => {
                let mut reply = recorded(BROWSE, "complete");
                if !extra.is_empty() {
                    let mut body: Value = serde_json::from_slice(&reply.body).unwrap();
                    body["packages"]
                        .as_array_mut()
                        .unwrap()
                        .extend(extra.iter().cloned());
                    reply.body = serde_json::to_vec(&body).unwrap();
                    reply.etag = None;
                }
                reply
            }
            "/v1/connectors/snapshot" => recorded(DIRECTORY, "snapshot"),
            path if path.starts_with("/v1/connectors/icons/") => recorded(DIRECTORY, "icon"),
            other => panic!("no recorded reply for {other}"),
        })
    }));
}

/// Makes the window `rt`'s app ready to approve here: `here` answers for
/// Fonsos and Projects and the directory, the catalog's host lists
/// `listed` after its recorded packages, the connection is epoch 1 of an
/// offline runtime, and Catalog is in sight.
fn stand_by(s: &mut App, here: &Here, listed: Vec<Value>) {
    host(s, listed);
    here.install(s);
    s.data.sign_ins_transport_epoch = Some(1);
    // Without this the window counts as still connecting, and the page for
    // that takes the whole window two seconds after a test pairs computers.
    *s.data.link = alfonso_core::wire::Link::Connected {
        modules: 4,
        ready: 4,
    };
    *s.live = Some(crate::source::Live::for_avatar_benchmark(Arc::new(|| {})));
}

/// Catalog in a window of `size` with everything an approval here needs,
/// `here` standing in for this computer, the catalog's host listing
/// `listed` after its recorded packages. The window has been in front
/// long enough for a press to count.
pub(super) fn window(size: (f32, f32), here: &Here, listed: Vec<Value>) -> Runtime<App> {
    window_with(size, here, listed, approval_ready_for_test)
}

/// As [`window`], with `facts` standing in for what Fonsos and Projects
/// has told the window of itself in place of its pin and its watch's first
/// cursor.
pub(super) fn window_with(
    size: (f32, f32),
    here: &Here,
    listed: Vec<Value>,
    facts: fn(&mut App),
) -> Runtime<App> {
    let mut rt = super::window_of(size);
    let here = here.clone();
    rt.update(move |s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        stand_by(s, &here, listed);
        s.show_view_keyed(alfonso_core::panes::catalog::TITLE);
    });
    settle(&mut rt, 2);
    rt.update(move |s, _| facts(s));
    settle(&mut rt, 2);
    rt
}

/// Fonsos and Projects tells the window what it holds changed, on the
/// same watch and the same pin, as its next notice does: the window reads
/// the installed list again.
pub(super) fn notice(rt: &mut Runtime<App>) {
    rt.update(|s, _| approval_ready_for_test(s));
}

/// The connection drops, as the transport reports it at the next poll.
pub(super) fn disconnect(rt: &mut Runtime<App>) {
    rt.update(|s, _| s.data.sign_ins_transport_epoch = Some(0));
    settle(rt, 3);
}

/// The connection comes back as epoch `epoch`, to the same Agents and
/// Projects at the same advertised spawn, which delivers its pin and the
/// watch's first cursor again.
pub(super) fn reconnect(rt: &mut Runtime<App>, epoch: u64) {
    rt.update(move |s, _| s.data.sign_ins_transport_epoch = Some(epoch));
    settle(rt, 2);
    rt.update(|s, _| approval_ready_for_test(s));
    settle(rt, 3);
}

/// Draws frames until `ready`, or fails naming `what` and the counts.
pub(super) fn until(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ready(rt) {
        assert!(
            Instant::now() < deadline,
            "the window never drew {what}; it draws {:?}",
            super::lines(rt)
        );
        rt.frame(0.01);
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The pane of the first window's page that shows `component`.
pub(super) fn pane_of(rt: &Runtime<App>, component: Component) -> u64 {
    rt.state
        .view_of(crate::state::FIRST)
        .root
        .panes()
        .into_iter()
        .find(|(_, kind)| *kind == component)
        .unwrap_or_else(|| panic!("the page shows {component:?}"))
        .0
}

/// The exact release `name` at 1.0.0, the version every recorded row has
/// selected.
pub(super) fn release(name: &str) -> PackageRef {
    PackageRef {
        package: name.into(),
        version: "1.0.0".into(),
    }
}

/// The row to pick for `name` at 1.0.0: a public row when the catalog's
/// host lists it, else the marked release's row of its own.
pub(super) fn pick_of(name: &str, listed: bool) -> Pick {
    if listed {
        Pick::Package(name.into())
    } else {
        Pick::LocalOnly {
            name: name.into(),
            version: "1.0.0".into(),
        }
    }
}

/// Whether the side names `name` as the package it shows.
pub(super) fn side_names(rt: &Runtime<App>, name: &str) -> bool {
    rt.elements().iter().any(|e| {
        !e.exiting
            && e.key.as_deref() == Some("catalog-side-name")
            && e.text.as_deref() == Some(name)
    })
}

/// The side's "Review and approve here" for `name` at 1.0.0, and whether
/// it can be pressed, while it is drawn.
pub(super) fn approve_button(rt: &Runtime<App>, name: &str) -> Option<(String, bool)> {
    let key = crate::panes::catalog::approve_key(pane_of(rt, Component::Package), &release(name));
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key.as_str()))
        .map(|e| (key, !e.disabled))
}

/// Whether an approval here can be opened from the first window now.
pub(super) fn enabled(rt: &Runtime<App>) -> bool {
    crate::panes::catalog::approval_enabled(&rt.state, crate::state::FIRST)
}

/// Picks `pick`, the row of `name`, so the side shows it with its
/// approval, as the arrows would: the row may stand out of sight.
pub(super) fn pick(rt: &mut Runtime<App>, name: &str, pick: Pick) {
    rt.update(move |s, _| s.windows.first_mut().panes.catalog.pick = Some(pick));
    until(rt, &format!("the side showing {name}"), |rt| {
        side_names(rt, name)
    });
}

/// Picks `name`'s row and presses the side's "Review and approve here"
/// once it can be pressed, opening the review of approving `name` at 1.0.0
/// here.
pub(super) fn open_here(rt: &mut Runtime<App>, name: &str, listed: bool) {
    pick(rt, name, pick_of(name, listed));
    until(rt, "an approval that can be opened", enabled);
    until(rt, "Review and approve here ready to press", |rt| {
        approve_button(rt, name).is_some_and(|(_, enabled)| enabled)
    });
    let (button, _) = approve_button(rt, name).expect("the side's button");
    super::press(rt, &button);
    until(rt, "the approval's review", super::reviewing);
}

/// Approve, and whether it can be pressed, while it is drawn.
pub(super) fn approve(rt: &Runtime<App>) -> Option<bool> {
    super::control(rt, INSTALL).map(|e| !e.disabled)
}

/// Opens the review of approving `name` here and waits until Approve can
/// be pressed.
pub(super) fn ready_review(rt: &mut Runtime<App>, name: &str, listed: bool) {
    open_here(rt, name, listed);
    until(rt, "Approve ready to press", |rt| approve(rt) == Some(true));
}

/// The review open over the first window, if one is.
pub(super) fn opened(rt: &Runtime<App>) -> Option<&review::Opened> {
    review::opened(&rt.state, rt.state.windows.id_of(crate::state::FIRST))
}

/// The opening of the review over the first window and what its last
/// frame drew, which a press on Approve approves.
pub(super) fn drawn(rt: &Runtime<App>) -> (u64, Drawn) {
    let opened = opened(rt).expect("a review is open");
    (
        opened.opening_id(),
        opened.drawn.clone().expect("a frame was drawn"),
    )
}

/// The key of the approval the dialog over the first window shows.
pub(super) fn attempt_key(rt: &Runtime<App>) -> Option<String> {
    opened(rt).and_then(|opened| opened.dialog.attempt_key().map(str::to_owned))
}

/// Whether the window draws exactly `words`.
pub(super) fn shows(rt: &Runtime<App>, words: &str) -> bool {
    super::shows(rt, words)
}

/// Whether some control or line is spoken as exactly `label`.
pub(super) fn spoken(rt: &Runtime<App>, label: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.label.as_deref() == Some(label))
}

/// Whether Check status is drawn.
pub(super) fn check_status_shown(rt: &Runtime<App>) -> bool {
    super::control(rt, review::ACT).is_some()
}

/// The words the dialog over the window gives an approval whose answer is
/// lost, on the computer named.
pub(super) fn lost_words(computer: &str) -> String {
    alfonso_core::panes::catalog::review::words::approval_unconfirmed(computer)
}

/// Return on the dialog itself, with no control focused, which approves
/// what the frame drew while Approve can be pressed.
pub(super) fn return_on_dialog(rt: &mut Runtime<App>) {
    rt.update(|_, tx| crate::ui::focus(tx, crate::dialog::SURFACE));
    rt.frame(0.);
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

/// Every way to approve the frame `before` drew: the press it carried, a
/// click on Approve where it is drawn now, and Return on the dialog.
pub(super) fn press_every_way(rt: &mut Runtime<App>, before: &(u64, Drawn)) {
    let (id, old) = before.clone();
    rt.update(move |s, tx| review::install_pressed(s, id, &old, tx));
    if let Some(at) = super::rect_of(rt, INSTALL) {
        rt.frame(1.);
        super::click(rt, at);
    }
    return_on_dialog(rt);
    settle(rt, 5);
}

/// Opens the review of approving the flow on its own row and presses
/// Approve, its answer `answer`; waits until the window shows `words`.
pub(super) fn approve_flow(rt: &mut Runtime<App>, here: &Here, answer: Answer, words: &str) {
    ready_review(rt, FLOW, false);
    here.queue(Op::CatalogReviewApply, answer);
    let before = here.count(Op::CatalogReviewApply);
    super::press(rt, INSTALL);
    until(rt, "the approval went out", |_| {
        here.count(Op::CatalogReviewApply) == before + 1
    });
    until(rt, words, |rt| shows(rt, words));
}

/// Whether the installed list the window holds is current.
pub(super) fn list_current(rt: &Runtime<App>) -> bool {
    review_facts(&rt.state.data.cloud_catalog).1
}
