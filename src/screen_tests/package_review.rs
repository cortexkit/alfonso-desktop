//! The Catalog's review of an install or an update in a real window, at two window
//! widths: what each press, key and answer sends, counted by a stand-in for this
//! computer's Fonsos and Projects service (Entorhinal), and what the window says
//! after each. Every review is a recorded service reply
//! (`fixtures/catalog-review-v2`) read through the live decoder; nothing reaches a
//! real service.

mod approving;
mod facts;
mod keys;
mod lifetime;
mod pick_note;
mod readiness;
mod states;
mod unchecked;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use alfonso_core::gate::Gate;
use alfonso_core::panes::catalog::review::Drawn;
use alfonso_core::wire::Op;
use alfonso_core::wire::cloud_catalog::browse::Package;
use alfonso_core::wire::projects::kinds::{Answer as Listed, Installed};
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::{click, rect_of, settle, top_of, window_of};
use crate::dialog::Dialog;
use crate::shown::Shown;
use crate::state::App;

/// The narrow width, where the review takes its compact measures, and a
/// regular one: two of the three sizes the review was drawn at.
pub(super) const WIDTHS: [(f32, f32); 2] = [(980., 640.), (1280., 800.)];

/// A reply as a call returns it.
pub(super) type Answer = Result<Vec<u8>, CallError>;

/// The reply recorded for `case` in the recording `file`, as the call
/// returns it. A refusal is recorded either as its bytes or as the `error`
/// object.
pub(super) fn recorded(file: &str, case: &str) -> Answer {
    let all: Vec<Value> = serde_json::from_str(file).expect("a recording");
    let record = all
        .iter()
        .find(|record| record["case"] == case)
        .unwrap_or_else(|| panic!("no recorded case {case}"));
    if record["outcome"] == "error" {
        let refusal = match record["reply_bytes"].as_str() {
            Some(bytes) => serde_json::from_str(bytes).expect("a recorded refusal"),
            None => serde_json::from_value(record["error"].clone()).expect("a recorded refusal"),
        };
        Err(CallError::Module(refusal))
    } else {
        Ok(record["reply_bytes"]
            .as_str()
            .expect("recorded reply bytes")
            .as_bytes()
            .to_vec())
    }
}

/// This computer's Entorhinal as these tests have it: every request kept in
/// order with its parameters, each answered by the next answer queued for
/// its operation, and any other refused as never sent.
#[derive(Clone, Default)]
pub(super) struct Service {
    sent: Arc<Mutex<Vec<(Op, Value)>>>,
    queued: Arc<Mutex<Vec<(Op, Answer)>>>,
}

impl Service {
    /// Stands in for Entorhinal in the window, whose input gate has settled
    /// as a window the person has been looking at for a while has.
    pub(super) fn install(&self, rt: &mut Runtime<App>) {
        let held = self.clone();
        rt.update(move |s, _| {
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
            Shown::quiet(&mut s.data.cloud_catalog).calls = Some(Arc::new(move |request| {
                let body: Value = serde_json::from_slice(&request.body()).unwrap_or_default();
                held.sent
                    .lock()
                    .unwrap()
                    .push((request.op(), body["params"].clone()));
                let mut queued = held.queued.lock().unwrap();
                match queued.iter().position(|(op, _)| *op == request.op()) {
                    Some(at) => queued.remove(at).1,
                    // Nothing is installed, and nothing uses a package.
                    None if request.op() == Op::CatalogInstalled => {
                        Ok(br#"{"result":{"packages":[]}}"#.to_vec())
                    }
                    None if request.op() == Op::CatalogUsedBy => Ok(serde_json::to_vec(
                        &json!({"result": {"package": body["params"]["package"], "users": []}}),
                    )
                    .unwrap_or_default()),
                    None => Err(CallError::NotSent("not in this test".into())),
                }
            }));
        });
        settle(rt, 2);
        crate::gate::take_authorized();
    }

    /// Answers the next request for `op` with `answer`.
    pub(super) fn queue(&self, op: Op, answer: Answer) {
        self.queued.lock().unwrap().push((op, answer));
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

    /// How many approvals went out.
    pub(super) fn applies(&self) -> usize {
        self.count(Op::CatalogReviewApply)
    }

    /// Every request sent, by operation, in order.
    pub(super) fn ops(&self) -> Vec<Op> {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .map(|(op, _)| *op)
            .collect()
    }
}

/// A window `size` points big showing what `scene` sets up, settled.
pub(super) fn showing(size: (f32, f32), scene: impl FnOnce(&mut App) + 'static) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(move |s, _| scene(s));
    settle(&mut rt, 3);
    rt
}

/// Whether the first window shows a review.
pub(super) fn reviewing(rt: &Runtime<App>) -> bool {
    matches!(
        &*rt.state.windows.first().dialog,
        Some(Dialog::CatalogReview(_))
    )
}

/// The review over the first window: its opening, and what its last frame
/// drew, which a press on Install approves.
pub(super) fn drawn(rt: &Runtime<App>) -> (u64, Drawn) {
    match &*rt.state.windows.first().dialog {
        Some(Dialog::CatalogReview(opened)) => (
            opened.opening_id(),
            opened.drawn.clone().expect("a drawn frame"),
        ),
        _ => panic!("no review is open"),
    }
}

/// The opening of the review over the first window: its number, and the
/// package and version it reviews.
pub(super) fn opening(rt: &Runtime<App>) -> (u64, String, String) {
    match &*rt.state.windows.first().dialog {
        Some(Dialog::CatalogReview(opened)) => {
            let opening = opened.dialog.opening();
            (opening.id, opening.package.clone(), opening.version.clone())
        }
        _ => panic!("no review is open"),
    }
}

/// Draws frames until `ready`, or fails naming `what` and where the
/// keyboard is.
pub(super) fn until(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while !ready(rt) {
        assert!(
            Instant::now() < deadline,
            "{what}: not reached; the keyboard is at {:?}",
            focused(rt)
        );
        rt.frame(0.01);
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Presses the control keyed `key` with the pointer once it is drawn, a
/// second after the last press so it isn't the second click of a double
/// click.
pub(super) fn press(rt: &mut Runtime<App>, key: &str) {
    rt.frame(1.);
    until(rt, &format!("{key} is drawn"), |rt| {
        rect_of(rt, key).is_some()
    });
    let at = rect_of(rt, key).unwrap();
    click(rt, at);
    settle(rt, 3);
}

/// One key press with no modifier, and a few frames after it.
pub(super) fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

/// The element that has the keyboard: its key, and its path, which tells
/// apart controls that share a key.
pub(super) fn focused(rt: &Runtime<App>) -> Option<(Option<String>, String)> {
    rt.elements()
        .into_iter()
        .find(|element| element.focused && !element.exiting)
        .map(|element| (element.key, element.path))
}

/// Gives the dialog itself the keyboard, with no control of it focused.
pub(super) fn focus_surface(rt: &mut Runtime<App>) {
    rt.update(|_, tx| crate::ui::focus(tx, crate::dialog::SURFACE));
    until(rt, "the dialog has the keyboard", |rt| {
        focused(rt).is_some_and(|(key, _)| key.as_deref() == Some(crate::dialog::SURFACE))
    });
}

pub(super) fn shows(rt: &Runtime<App>, words: &str) -> bool {
    top_of(rt, words).is_some()
}

/// Every line of words the window draws.
pub(super) fn lines(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|element| !element.exiting)
        .filter_map(|element| element.text)
        .collect()
}

/// The control keyed `key`, as drawn.
pub(super) fn control(rt: &Runtime<App>, key: &str) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|element| !element.exiting && element.key.as_deref() == Some(key))
}

/// Whether Install (or Update) is drawn and can be pressed.
pub(super) fn ready(rt: &Runtime<App>) -> bool {
    control(rt, crate::panes::catalog::review::INSTALL).is_some_and(|install| !install.disabled)
}

/// Sets what this computer's list of what's installed holds, as an answer
/// to its read would.
pub(super) fn installed(rt: &mut Runtime<App>, listed: Option<Listed<Vec<Installed>>>) {
    rt.update(move |s, _| {
        Shown::apply(&mut s.data.cloud_catalog, |held| {
            held.installed = listed;
            true
        });
    });
    settle(rt, 3);
}

/// One row of an installed list: `name` at `version`, the fleet's
/// selection, and `here` (`active`, `waiting`…) on this computer.
pub(super) fn row(kind: &str, name: &str, version: &str) -> Installed {
    row_here(kind, name, version, "active")
}

pub(super) fn row_here(kind: &str, name: &str, version: &str, here: &str) -> Installed {
    serde_json::from_value(json!({
        "kind": kind, "name": name, "version": version,
        "publisher": {"scope": name.split('/').next().unwrap_or_default()},
        "pinned": true, "here": here,
        "used_by": {"agents": [], "projects": []},
    }))
    .expect("an installed row")
}

/// The catalog's entry for the recorded skill, as the side would hand it
/// to the review.
pub(super) fn skill_package() -> Package {
    serde_json::from_value(json!({
        "name": "@example/hello-skill", "kind": "skill", "latest_version": "1.0.0",
        "summary": "A skill.", "first_party": false, "published_at": "2026-12-06T09:00:00Z",
    }))
    .expect("a catalog entry")
}

/// The design sample started as the real start starts it, its window
/// `size` points big, with a second window opened from the first by the
/// shortcut for a new window. Returns the second window's key.
pub(super) fn two_windows_of(size: (f32, f32)) -> (Runtime<App>, String) {
    let _ = crate::state::OPTIONS.set(crate::state::Options {
        sample: true,
        ..crate::state::Options::default()
    });
    crate::windows::let_tests_open_windows();
    let file = crate::placement::WindowFile::chosen(None, Vec::new());
    let app = crate::placement::start(crate::app(), file, &[], false);
    let mut rt = app.headless_runtime(size, rune::Env::new(false, 1.));
    rt.set_wheel_glide(false);
    rt.frame(0.);
    rt.key(KeyEvent {
        key: Key::Command('n'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    settle(&mut rt, 2);
    let keys = rt.shared_window_keys();
    assert_eq!(keys.len(), 1, "the shortcut opened one window: {keys:?}");
    let other = keys[0].to_owned();
    (rt, other)
}

/// The request key each approval went out under, in order.
pub(super) fn keys_sent(service: &Service) -> Vec<String> {
    service
        .sent(Op::CatalogReviewApply)
        .iter()
        .map(|params| {
            params["request_key"]
                .as_str()
                .unwrap_or_default()
                .to_owned()
        })
        .collect()
}

/// Whether the dialog over the first window draws exactly `words`.
pub(super) fn in_dialog(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements().into_iter().any(|element| {
        !element.exiting
            && element.path.contains(crate::dialog::SURFACE)
            && element.text.as_deref() == Some(words)
    })
}

/// Whether some line the dialog draws holds `words`.
pub(super) fn dialog_says(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements().into_iter().any(|element| {
        !element.exiting
            && element.path.contains(crate::dialog::SURFACE)
            && element
                .text
                .as_deref()
                .is_some_and(|text| text.contains(words))
    })
}

/// The words of the control keyed `key`.
pub(super) fn words_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .filter(|element| !element.exiting && element.path.contains(key))
        .find_map(|element| element.text)
}
