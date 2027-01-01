//! The side's one action in a window: "Install" opens the review and asks
//! for nothing else, the review's Install goes out only at a press the
//! input gate lets through, with no Alfonso, every state reads as the rules
//! say, and a package Fonsos and Projects lists as installed offers no
//! review of installing it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use alfonso_core::gate::Gate;
use alfonso_core::panes::catalog::install as install_rules;
use alfonso_core::wire::Op;
use rune::Runtime;
use serde_json::Value;
use subc_client_rs::CallError;

use super::tests::{Host, key, list_pane, press, until};
use super::*;
use crate::screen_tests::{rect_of, settle, top_of, window_of};

/// Fonsos and Projects' recorded review of a skill, prepared and applied.
const SKILL_REVIEW: &str = include_str!("../../../fixtures/catalog-review-v2/plain-skill.json");

/// The recorded review of a skill, `case`, for the catalog's own sample
/// skill: only its name differs from the recording.
fn skill_review(case: &str) -> Answer {
    recorded(SKILL_REVIEW, case).map(|bytes| {
        String::from_utf8(bytes)
            .unwrap()
            .replace("@example/hello-skill", "@cortexkit/skill-sample")
            .into_bytes()
    })
}

/// The reply Fonsos and Projects served for `case` in the sample file
/// `file` , as the call returns it. A refusal is recorded either as its
/// bytes or as the `error` object.
pub(super) fn recorded(file: &str, case: &str) -> Answer {
    let all: Vec<Value> = serde_json::from_str(file).unwrap();
    let record = all
        .iter()
        .find(|record| record["case"] == case)
        .unwrap_or_else(|| panic!("no case {case}"));
    if record["outcome"] == "error" {
        let refusal = match record["reply_bytes"].as_str() {
            Some(bytes) => serde_json::from_str(bytes).unwrap(),
            None => serde_json::from_value(record["error"].clone()).unwrap(),
        };
        Err(CallError::Module(refusal))
    } else {
        Ok(record["reply_bytes"].as_str().unwrap().as_bytes().to_vec())
    }
}

/// A reply as a call returns it.
pub(super) type Answer = Result<Vec<u8>, CallError>;

/// Fonsos and Projects as these tests have it: every request kept in order,
/// and each install answered by the next reply queued for it.
#[derive(Clone, Default)]
pub(super) struct Entorhinal {
    sent: Arc<Mutex<Vec<(Op, Value)>>>,
    installs: Arc<Mutex<Vec<Answer>>>,
    /// The packages the record of what's installed names, which an install
    /// adds to.
    here: Arc<Mutex<Vec<String>>>,
    /// Whole rows the record also lists, as Fonsos and Projects reports the
    /// fleet's selected memory packs with their verified manifests.
    rows: Arc<Mutex<Vec<Value>>>,
    /// The reply to the project context read of each folder; a folder not
    /// here gets its pinned reply.
    contexts: Arc<Mutex<HashMap<String, Value>>>,
}

impl Entorhinal {
    pub(super) fn install(&self, s: &mut App) {
        let held = self.clone();
        Shown::quiet(&mut s.data.cloud_catalog).calls = Some(Arc::new(move |request| {
            let body: Value = serde_json::from_slice(&request.body()).unwrap();
            held.sent
                .lock()
                .unwrap()
                .push((request.op(), body["params"].clone()));
            match request.op() {
                Op::CatalogInstalled => {
                    let packages: Vec<Value> = held
                        .here
                        .lock()
                        .unwrap()
                        .iter()
                        .map(|name| {
                            serde_json::json!({"kind": "skill", "name": name, "version": "1.0.0",
                                "publisher": {"scope": "@cortexkit", "first_party": true},
                                "used_by": {"agents": [], "projects": [], "computer": []}})
                        })
                        .chain(held.rows.lock().unwrap().iter().cloned())
                        .collect();
                    Ok(
                        serde_json::to_vec(&serde_json::json!({"result": {"packages": packages}}))
                            .unwrap(),
                    )
                }
                Op::CatalogReviewPrepare
                | Op::CatalogReviewApply
                | Op::CatalogReviewCompare
                | Op::CatalogReviewStatus
                | Op::CatalogReviewSource => held.installs.lock().unwrap().remove(0),
                // A package once installed has its uses read when picked;
                // nothing uses one here.
                Op::CatalogUsedBy => Ok(serde_json::to_vec(&serde_json::json!({
                    "result": {"package": body["params"]["package"], "users": []}
                }))
                .unwrap()),
                Op::ProjectContext => {
                    let folder = body["params"]["folder"].as_str().unwrap_or_default();
                    let reply = held.contexts.lock().unwrap().get(folder).cloned();
                    reply.or_else(|| pinned_context(folder)).map_or_else(
                        || Err(refusal("root_not_found")),
                        |reply| Ok(serde_json::to_vec(&reply).unwrap()),
                    )
                }
                other => panic!("Entorhinal wasn't expected to get {other:?}"),
            }
        }));
    }

    /// Queues the reply recorded for `case` in `file` for the next review
    /// request.
    pub(super) fn answer(&self, file: &str, case: &str) {
        self.installs.lock().unwrap().push(recorded(file, case));
    }

    /// Queues `answer` for the next review request.
    fn queue(&self, answer: Answer) {
        self.installs.lock().unwrap().push(answer);
    }

    pub(super) fn sent(&self, op: Op) -> Vec<Value> {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .filter(|(sent, _)| *sent == op)
            .map(|(_, params)| params.clone())
            .collect()
    }
}

/// The Catalog place in a settled window, with Fonsos and Projects standing
/// by and the package `name` picked.
pub(super) fn picked(entorhinal: &Entorhinal, name: &str) -> Runtime<App> {
    let host = Host::default();
    let mut rt = window_of((1400., 900.));
    rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        host.install(s);
        entorhinal.install(s);
        s.show_view_keyed(rules::TITLE);
    });
    until(&mut rt, |rt| top_of(rt, "@cortexkit/memory-swe").is_some());
    let pane = list_pane(&rt);
    press(&mut rt, &format!("catalog-{pane}-package-{name}"));
    until(&mut rt, |rt| top_of(rt, name).is_some());
    rt
}

fn side_pane(rt: &Runtime<App>) -> u64 {
    rt.state
        .view_of(crate::state::FIRST)
        .root
        .panes()
        .into_iter()
        .find(|(_, kind)| *kind == Component::Package)
        .unwrap()
        .0
}

pub(super) fn button(rt: &Runtime<App>) -> String {
    install::button_key(side_pane(rt))
}

/// The Alfonso the rail lists first, by id and name.
pub(super) fn first_alfonso(rt: &Runtime<App>) -> (String, String) {
    let agent = crate::rail::order(&rt.state.model, None)[0];
    (agent.id.clone(), agent.name.clone())
}

/// Presses the side's Install as the person would: a second after the last
/// press, so it isn't the second click of a double click.
pub(super) fn press_install(rt: &mut Runtime<App>) {
    rt.frame(1.);
    let control = button(rt);
    press(rt, &control);
}

pub(super) fn shows(rt: &Runtime<App>, words: &str) -> bool {
    top_of(rt, words).is_some()
}

/// Whether the control keyed `key` holds the keyboard.
pub(super) fn holds(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|element| element.focused && !element.exiting && element.key.as_deref() == Some(key))
}

/// Whether the window shows the review of an install.
fn reviewing(rt: &Runtime<App>) -> bool {
    matches!(
        &*rt.state.windows.first().dialog,
        Some(crate::dialog::Dialog::CatalogReview(_))
    )
}

#[test]
fn waiting_controls_catalog_install_until_the_reply_is_lost() {
    let service = Entorhinal::default();
    service.queue(skill_review("phone-prepare-skill"));
    service.queue(Err(CallError::OutcomeUnknown("lost receipt".into())));
    let mut rt = picked(&service, "@cortexkit/skill-sample");
    until(&mut rt, |rt| shows(rt, install_rules::SKILL_NOTE));
    press_install(&mut rt);
    let install = super::review::INSTALL;
    waits(&mut rt, "ready", |rt| {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.key.as_deref() == Some(install) && !e.disabled)
    });
    rt.update(|s, tx| {
        crate::source::catalog_reads::hold_test_reply(s, Op::CatalogReviewApply);
        crate::ui::focus(tx, install);
        crate::test_support::gate_later(s, 1.);
    });
    settle(&mut rt, 3);
    let seen = crate::test_support::waiting::observe(
        &mut rt,
        install,
        |_| !service.sent(Op::CatalogReviewApply).is_empty(),
        |rt| rt.update(|s, _| crate::source::catalog_reads::release_test_reply(s)),
        |rt| shows(rt, "Check status"),
    );
    assert!(
        seen.while_waiting().is_empty(),
        "{:?}",
        seen.while_waiting()
    );
    assert_eq!(seen.focus_problem(), None);
    assert_eq!(service.sent(Op::CatalogReviewApply).len(), 1);
}

#[test]
fn a_lost_install_stays_reachable_after_the_list_shows_the_package() {
    let service = Entorhinal::default();
    service.queue(skill_review("phone-prepare-skill"));
    service.queue(Err(CallError::OutcomeUnknown("lost receipt".into())));
    let package = "@cortexkit/skill-sample";
    let mut rt = picked(&service, package);
    until(&mut rt, |rt| shows(rt, install_rules::SKILL_NOTE));
    press_install(&mut rt);
    let install = super::review::INSTALL;
    waits(&mut rt, "ready", |rt| {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.key.as_deref() == Some(install) && !e.disabled)
    });
    service.here.lock().unwrap().push(package.to_owned());
    rt.frame(1.);
    press(&mut rt, install);
    waits(&mut rt, "lost answer", |rt| shows(rt, "Check status"));
    let applied = service.sent(Op::CatalogReviewApply);
    assert_eq!(applied.len(), 1);
    key(&mut rt, rune::Key::Escape);
    waits(&mut rt, "dialog closed", |rt| !reviewing(rt));
    settle(&mut rt, 5);
    let inventory = &rt.state.data.cloud_catalog.installed;
    assert!(
        alfonso_core::panes::catalog::selection(package, inventory.as_ref())
            .selected()
            .is_some()
    );
    assert!(
        shows(&rt, "Check status"),
        "no way back to the pending approval from the package"
    );
    assert_eq!(service.sent(Op::CatalogReviewPrepare).len(), 1);
    assert_eq!(service.sent(Op::CatalogReviewApply), applied);
}

/// A lost answer, an unknown request key and an unreadable status are not
/// evidence that a package needs a second installation.
#[test]
fn checking_an_unknown_or_unreadable_status_never_repeats_install() {
    let service = Entorhinal::default();
    service.queue(skill_review("phone-prepare-skill"));
    service.queue(Err(CallError::OutcomeUnknown("lost receipt".into())));
    service.queue(skill_review("phone-status-unknown"));
    service.queue(Ok(br#"{"result":{"state":"applied"}}"#.to_vec()));
    let package = "@cortexkit/skill-sample";
    let mut rt = picked(&service, package);
    until(&mut rt, |rt| shows(rt, install_rules::SKILL_NOTE));
    press_install(&mut rt);
    let install = super::review::INSTALL;
    waits(&mut rt, "ready", |rt| {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.key.as_deref() == Some(install) && !e.disabled)
    });
    service.here.lock().unwrap().push(package.to_owned());
    rt.frame(1.);
    press(&mut rt, install);
    waits(&mut rt, "lost answer", |rt| shows(rt, "Check status"));
    let applied = service.sent(Op::CatalogReviewApply);
    assert_eq!(applied.len(), 1);
    let request = &applied[0]["request_key"];
    assert!(request.as_str().is_some_and(|id| !id.is_empty()));
    for read in 1..=2 {
        key(&mut rt, rune::Key::Escape);
        waits(&mut rt, "review closed", |rt| !reviewing(rt));
        let side = install::status_key(side_pane(&rt));
        waits(&mut rt, "status on the side", |rt| {
            rect_of(rt, &side).is_some()
        });
        rt.frame(1.);
        press(&mut rt, &side);
        let check = super::review::ACT;
        waits(&mut rt, "check again", |rt| {
            reviewing(rt) && rect_of(rt, check).is_some()
        });
        assert_eq!(service.sent(Op::CatalogReviewStatus).len(), read - 1);
        rt.frame(1.);
        press(&mut rt, check);
        waits(&mut rt, "still unresolved", |rt| {
            service.sent(Op::CatalogReviewStatus).len() == read
                && reviewing(rt)
                && shows(rt, "Check status")
        });
        assert_eq!(
            service.sent(Op::CatalogReviewStatus),
            vec![serde_json::json!({"request_key":request}); read]
        );
        assert_eq!(service.sent(Op::CatalogReviewPrepare).len(), 1);
        assert_eq!(service.sent(Op::CatalogReviewApply), applied);
        assert!(rect_of(&rt, install).is_none());
    }
}

/// Check status on the side reopens the approval whose answer was lost,
/// on its own status view: its Check status reads that approval's status
/// under the key the approval went out under, once, and nothing is prepared
/// or approved again, though the list now says the package is installed.
#[test]
fn check_status_on_the_side_reopens_the_lost_approval_and_reads_its_own_key() {
    let service = Entorhinal::default();
    service.queue(skill_review("phone-prepare-skill"));
    service.queue(Err(CallError::OutcomeUnknown("lost receipt".into())));
    service.queue(Err(CallError::OutcomeUnknown("lost again".into())));
    let package = "@cortexkit/skill-sample";
    let mut rt = picked(&service, package);
    until(&mut rt, |rt| shows(rt, install_rules::SKILL_NOTE));
    press_install(&mut rt);
    let install = super::review::INSTALL;
    waits(&mut rt, "ready", |rt| {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.key.as_deref() == Some(install) && !e.disabled)
    });
    service.here.lock().unwrap().push(package.to_owned());
    rt.frame(1.);
    press(&mut rt, install);
    waits(&mut rt, "lost answer", |rt| shows(rt, "Check status"));
    let applied = service.sent(Op::CatalogReviewApply);
    assert_eq!(applied.len(), 1);
    key(&mut rt, rune::Key::Escape);
    waits(&mut rt, "dialog closed", |rt| !reviewing(rt));
    let side = install::status_key(side_pane(&rt));
    waits(&mut rt, "the side offers Check status", |rt| {
        rect_of(rt, &side).is_some()
    });
    assert!(service.sent(Op::CatalogReviewStatus).is_empty());
    rt.frame(1.);
    press(&mut rt, &side);
    waits(&mut rt, "the approval's status view", reviewing);
    assert!(
        service.sent(Op::CatalogReviewStatus).is_empty(),
        "opening the view reads nothing"
    );
    let act = super::review::ACT;
    waits(&mut rt, "the view offers Check status", |rt| {
        rect_of(rt, act).is_some()
    });
    rt.frame(1.);
    press(&mut rt, act);
    waits(&mut rt, "the status was read", |_| {
        !service.sent(Op::CatalogReviewStatus).is_empty()
    });
    settle(&mut rt, 3);
    assert_eq!(
        service.sent(Op::CatalogReviewStatus),
        [serde_json::json!({"request_key": applied[0]["request_key"]})]
    );
    assert_eq!(service.sent(Op::CatalogReviewPrepare).len(), 1);
    assert_eq!(service.sent(Op::CatalogReviewApply), applied);
}

/// Check status, offered on the side while an approval's answer is lost,
/// is the side's main command: primary, at the form height, in the Ask
/// dialog's button style. A press let go away from it opens nothing.
#[test]
fn check_status_on_the_side_is_the_primary_command_at_the_form_height() {
    use crate::screen_tests::buttons::{FORM, assert_flat};

    let service = Entorhinal::default();
    service.queue(skill_review("phone-prepare-skill"));
    service.queue(Err(CallError::OutcomeUnknown("lost receipt".into())));
    let package = "@cortexkit/skill-sample";
    let mut rt = picked(&service, package);
    until(&mut rt, |rt| shows(rt, install_rules::SKILL_NOTE));
    // Install itself is the primary command at that height.
    let action = button(&rt);
    assert_flat(&mut rt, &action, crate::ui::action::Weight::Primary, FORM);
    press_install(&mut rt);
    let install = super::review::INSTALL;
    waits(&mut rt, "ready", |rt| {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.key.as_deref() == Some(install) && !e.disabled)
    });
    service.here.lock().unwrap().push(package.to_owned());
    rt.frame(1.);
    press(&mut rt, install);
    waits(&mut rt, "lost answer", |rt| shows(rt, "Check status"));
    key(&mut rt, rune::Key::Escape);
    waits(&mut rt, "dialog closed", |rt| !reviewing(rt));
    let side = install::status_key(side_pane(&rt));
    waits(&mut rt, "the side offers Check status", |rt| {
        rect_of(rt, &side).is_some()
    });
    assert_flat(&mut rt, &side, crate::ui::action::Weight::Primary, FORM);
    settle(&mut rt, 3);
    assert!(!reviewing(&rt), "a press let go away opened the review");
    assert!(service.sent(Op::CatalogReviewStatus).is_empty());
}

/// "Install" on a CortexKit skill opens the review at once and
/// asks this computer to prepare it, and nothing else: no approval, no
/// install and nothing past the input gate. Only the review's own Install,
/// once it reads in full, saves the choice, at one press through the gate,
/// naming exactly the review and digest shown.
#[test]
fn review_installation_asks_only_for_the_review_and_install_saves_it_once() {
    let entorhinal = Entorhinal::default();
    entorhinal.queue(skill_review("phone-prepare-skill"));
    entorhinal.queue(skill_review("phone-apply"));
    let mut rt = picked(&entorhinal, "@cortexkit/skill-sample");
    until(&mut rt, |rt| shows(rt, install_rules::SKILL_NOTE));
    assert!(shows(&rt, "Install"));
    settle(&mut rt, 5);
    assert!(entorhinal.sent(Op::CatalogReviewPrepare).is_empty());
    crate::gate::take_authorized();
    press_install(&mut rt);
    waits(&mut rt, "the review opened", reviewing);
    assert!(!rt.state.windows.first().picker.is_open());
    let prepared = entorhinal.sent(Op::CatalogReviewPrepare);
    assert_eq!(
        prepared,
        [serde_json::json!({
            "change": {"add": {"name": "@cortexkit/skill-sample", "version": "1.0.0"}},
            "review": "v2",
        })]
    );
    assert!(entorhinal.sent(Op::CatalogReviewApply).is_empty());
    assert!(
        crate::gate::take_authorized().is_empty(),
        "opening a review is no write"
    );
    let install = crate::panes::catalog::review::INSTALL;
    waits(&mut rt, "Install can be pressed", |rt| {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.key.as_deref() == Some(install) && !e.disabled)
    });
    rt.frame(1.);
    let (id, drawn) = match &*rt.state.windows.first().dialog {
        Some(crate::dialog::Dialog::CatalogReview(opened)) => (
            opened.opening_id(),
            opened.drawn.clone().expect("a drawn frame"),
        ),
        _ => panic!("the review is open"),
    };
    press(&mut rt, install);
    waits(&mut rt, "the approval went out", |_| {
        entorhinal.sent(Op::CatalogReviewApply).len() == 1
    });
    let applied = entorhinal.sent(Op::CatalogReviewApply);
    assert_eq!(applied[0]["review_id"], "<review-1>");
    assert!(applied[0].get("selections").is_none());
    assert_eq!(crate::gate::take_authorized().len(), 1);
    // The same press delivered again, as drawn before the approval went
    // out, sends nothing more and asks the gate for nothing.
    rt.frame(1.);
    rt.update(move |s, tx| super::review::install_pressed(s, id, &drawn, tx));
    settle(&mut rt, 3);
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(entorhinal.sent(Op::CatalogReviewApply).len(), 1);
    assert_eq!(entorhinal.sent(Op::CatalogReviewPrepare).len(), 1);
}

/// A window a script drives sends nothing: Install there saves nothing.
#[test]
fn catalog_in_a_look_only_window_sends_no_install() {
    let entorhinal = Entorhinal::default();
    entorhinal.queue(skill_review("phone-prepare-skill"));
    let mut rt = picked(&entorhinal, "@cortexkit/skill-sample");
    until(&mut rt, |rt| shows(rt, install_rules::SKILL_NOTE));
    press_install(&mut rt);
    waits(&mut rt, "the review opened", reviewing);
    let install = crate::panes::catalog::review::INSTALL;
    waits(&mut rt, "Install is drawn", |rt| {
        rect_of(rt, install).is_some()
    });
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    crate::gate::take_authorized();
    rt.frame(1.);
    press(&mut rt, install);
    settle(&mut rt, 5);
    assert!(entorhinal.sent(Op::CatalogReviewApply).is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

/// A computer whose Fonsos and Projects doesn't offer reviews says
/// CortexKit there needs an update, not that the connection failed, and
/// Install never stands ready.
#[test]
fn an_older_entorhinal_asks_for_an_update_of_cortexkit() {
    let entorhinal = Entorhinal::default();
    entorhinal.queue(Err(refusal("unknown_method")));
    let mut rt = picked(&entorhinal, "@cortexkit/skill-sample");
    until(&mut rt, |rt| shows(rt, install_rules::SKILL_NOTE));
    press_install(&mut rt);
    waits(&mut rt, "the review says CortexKit needs an update", |rt| {
        shows(rt, "Update CortexKit on this computer to review packages.")
    });
    assert!(reviewing(&rt));
    assert!(
        rect_of(&rt, crate::panes::catalog::review::INSTALL).is_none_or(|_| {
            rt.elements().iter().any(|e| {
                e.key.as_deref() == Some(crate::panes::catalog::review::INSTALL) && e.disabled
            })
        })
    );
    assert!(entorhinal.sent(Op::CatalogReviewApply).is_empty());
}

/// A package Fonsos and Projects' record lists as installed offers no
/// Install: what uses it and its removal stand in the button's place.
#[test]
fn catalog_an_installed_package_offers_no_install() {
    let entorhinal = Entorhinal::default();
    entorhinal
        .here
        .lock()
        .unwrap()
        .push("@cortexkit/skill-sample".into());
    let mut rt = picked(&entorhinal, "@cortexkit/skill-sample");
    until(&mut rt, |rt| {
        shows(rt, alfonso_core::panes::catalog::remove::REMOVE)
    });
    assert!(read_out(&rt, "Here: Installed"));
    assert!(rect_of(&rt, &button(&rt)).is_none());
    assert!(!shows(&rt, install_rules::SKILL_NOTE));
}

/// The review opens from the keyboard: Return on "Install"
/// asks for the review, and Return on the dialog's focused Install saves
/// the choice once.
#[test]
fn catalog_installs_from_the_keyboard() {
    let entorhinal = Entorhinal::default();
    entorhinal.queue(skill_review("phone-prepare-skill"));
    entorhinal.queue(skill_review("phone-apply"));
    let mut rt = picked(&entorhinal, "@cortexkit/skill-sample");
    let control = button(&rt);
    until(&mut rt, |rt| rect_of(rt, &control).is_some());
    let focus = control.clone();
    rt.update(move |_, tx| crate::ui::focus(tx, focus));
    waits(&mut rt, "the button took the keyboard", |rt| {
        holds(rt, &control)
    });
    key(&mut rt, Key::Enter);
    waits(&mut rt, "Return asked for the review", |_| {
        entorhinal.sent(Op::CatalogReviewPrepare).len() == 1
    });
    let install = crate::panes::catalog::review::INSTALL;
    waits(&mut rt, "Install can be pressed", |rt| {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.key.as_deref() == Some(install) && !e.disabled)
    });
    rt.update(move |_, tx| crate::ui::focus(tx, install));
    waits(&mut rt, "Install took the keyboard", |rt| {
        holds(rt, install)
    });
    rt.frame(1.);
    key(&mut rt, Key::Enter);
    waits(&mut rt, "Return saved the choice", |_| {
        entorhinal.sent(Op::CatalogReviewApply).len() == 1
    });
    settle(&mut rt, 3);
    assert_eq!(entorhinal.sent(Op::CatalogReviewApply).len(), 1);
}

/// From the list Tab goes to the side's first control and through the rest,
/// then to the next pane; Shift+Tab goes back the same way. The pane's and the
/// window's single keys work there as they do on the pane.
#[test]
fn tab_goes_from_the_list_to_install_and_return_presses_it() {
    let entorhinal = Entorhinal::default();
    entorhinal.queue(skill_review("phone-prepare-skill"));
    let mut rt = picked(&entorhinal, "@cortexkit/skill-sample");
    let (list, side) = (
        crate::holder::pane_key(list_pane(&rt)),
        crate::holder::pane_key(side_pane(&rt)),
    );
    let control = button(&rt);
    until(&mut rt, |rt| rect_of(rt, &control).is_some());
    let tab = |rt: &mut Runtime<App>, shift| {
        rt.key(rune::KeyEvent {
            key: Key::Tab,
            mods: Mods {
                shift,
                ..Mods::default()
            },
        });
        settle(rt, 3);
    };
    assert!(holds(&rt, &list), "a pick leaves the keyboard in the list");
    tab(&mut rt, false);
    assert!(holds(&rt, &control), "the side's first control");
    assert!(shows(&rt, "Next or previous control") && !shows(&rt, "Next pane"));
    tab(&mut rt, true);
    assert!(holds(&rt, &list), "before the first one, the list");
    assert!(shows(&rt, "Next pane"));
    tab(&mut rt, false);
    tab(&mut rt, false);
    assert!(holds(&rt, &list), "past the last one, the next pane");
    // On the side itself, as a click on its words leaves it.
    let focus = side.clone();
    rt.update(move |_, tx| crate::ui::focus(tx, focus));
    settle(&mut rt, 3);
    tab(&mut rt, false);
    assert!(holds(&rt, &control));

    key(&mut rt, Key::Text("g".into()));
    assert!(*rt.state.windows.first().pane_letters, "Jump to a pane");
    key(&mut rt, Key::Escape);
    tab(&mut rt, true);
    tab(&mut rt, false);
    assert!(holds(&rt, &control));
    rt.frame(1.);
    key(&mut rt, Key::Enter);
    waits(&mut rt, "Return asked for the review", |_| {
        entorhinal.sent(Op::CatalogReviewPrepare).len() == 1
    });

    // A side with nothing to press takes the keyboard as a whole.
    let mut rt = picked(&Entorhinal::default(), "@cortexkit/skill-sample");
    rt.update(|s, _| s.windows.first_mut().panes.catalog.pick = None);
    let focus = list.clone();
    rt.update(move |_, tx| crate::ui::focus(tx, focus));
    settle(&mut rt, 3);
    tab(&mut rt, false);
    assert!(holds(&rt, &side));
    assert!(shows(&rt, "Next pane"));
    tab(&mut rt, false);
    assert!(holds(&rt, &list));
}

/// Draws frames until `ready`, or fails naming `what` and where the
/// keyboard is.
pub(super) fn waits(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while !ready(rt) {
        let held = rt
            .elements()
            .into_iter()
            .find(|element| element.focused && !element.exiting)
            .and_then(|element| element.key);
        assert!(
            std::time::Instant::now() < deadline,
            "{what}: not reached; the keyboard is at {held:?}"
        );
        rt.frame(0.01);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// "Use for a project…" lists the projects; picking one opens it in the
/// Projects place with its pack picker open and the pack picked, since the
/// fleet selected it and its verified manifest serves the project's kind,
/// so the person goes on with "Use memory-swe…" there. Nothing is sent.
#[test]
fn catalog_hands_a_memory_pack_over_to_the_projects_place() {
    handed_over(Some("@cortexkit/domain-software"), true);
}

/// For a project of a kind the pack doesn't serve, nothing is picked and
/// the picker says whom the pack is for.
#[test]
fn catalog_hands_a_pack_for_another_kind_over_with_nothing_picked() {
    handed_over(None, true);
}

/// A pack the catalog lists for the project's kind, but which the fleet
/// hasn't selected with a verified manifest, opens the picker with nothing
/// picked: the catalog's own list never qualifies a pack.
#[test]
fn catalog_hands_over_a_pack_not_installed_with_nothing_picked() {
    handed_over(Some("@cortexkit/domain-software"), false);
}

fn handed_over(domain: Option<&'static str>, pinned: bool) {
    let calls: Arc<Mutex<Vec<Op>>> = Arc::default();
    let entorhinal = Entorhinal::default();
    if pinned {
        entorhinal.rows.lock().unwrap().push(serde_json::json!({
            "kind": "memory-profile", "name": "@cortexkit/memory-swe", "version": "1.0.0",
            "publisher": {"scope": "@cortexkit", "first_party": true},
            "used_by": {"agents": [], "projects": [], "computer": []},
            "pinned": true, "here": "active",
            "memory_profile": {"role": "project", "serves": ["@cortexkit/domain-software"],
                "default_for": ["@cortexkit/domain-software"], "summary": "Memory for software."}
        }));
    }
    let host = Host::default();
    let mut rt = window_of((1400., 900.));
    let held = calls.clone();
    rt.update(move |s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        host.install(s);
        entorhinal.install(s);
        s.data.projects.calls = Some(Arc::new(move |request| {
            held.lock().unwrap().push(request.op());
            projects_reply(request.op(), domain)
        }));
        s.show_view_keyed(rules::TITLE);
    });
    until(&mut rt, |rt| top_of(rt, "@cortexkit/memory-swe").is_some());
    let pane = list_pane(&rt);
    press(
        &mut rt,
        &format!("catalog-{pane}-package-@cortexkit/memory-swe"),
    );
    until(&mut rt, |rt| shows(rt, install_rules::USE_NOTE));
    let control = button(&rt);
    press(&mut rt, &control);
    let row = crate::panes::projects::projects(&rt.state)
        .unwrap()
        .iter()
        .position(|(id, _)| id == "pj-atlas")
        .unwrap();
    press(&mut rt, &format!("picker-row-{row}"));
    until(&mut rt, |rt| rect_of(rt, "projects-pack-picker").is_some());
    match domain {
        Some(_) if pinned => {
            waits(&mut rt, "the picked pack was offered", |rt| {
                shows(rt, "Use memory-swe\u{2026}")
            });
            assert!(rect_of(&rt, "projects-pack-other-kind").is_none());
        }
        Some(_) => {
            waits(&mut rt, "the picker read what is installed", |rt| {
                rt.state.data.cloud_catalog.installed.is_some()
            });
            settle(&mut rt, 5);
            assert!(rect_of(&rt, "projects-button-pack-use").is_none());
            assert!(!shows(&rt, "Use memory-swe\u{2026}"));
            assert!(rect_of(&rt, "projects-pack-choice:@cortexkit/memory-swe").is_none());
        }
        None => {
            let line = rt
                .elements()
                .into_iter()
                .find(|element| element.key.as_deref() == Some("projects-pack-other-kind"))
                .and_then(|element| element.text)
                .expect("the picker says whom the pack is for");
            assert!(
                line.starts_with(
                    "memory-swe is for Software engineering projects. This project is "
                ),
                "{line}"
            );
            assert!(rect_of(&rt, "projects-button-pack-use").is_none());
        }
    }
    // Handing over changes nothing: no pack is set until the person
    // answers the Projects place's question.
    assert!(
        !calls
            .lock()
            .unwrap()
            .iter()
            .any(|op| matches!(op, Op::ProjectSetPack | Op::ProjectClearPack))
    );
}

const PROJECTS: &str = include_str!("../../../fixtures/projects-place-v1/list.json");

/// The Projects place's reads as its pinned samples answer them, the
/// project's kind being `domain` when one is given.
fn projects_reply(op: Op, domain: Option<&str>) -> Result<Vec<u8>, CallError> {
    let rows: Vec<Value> = serde_json::from_str(PROJECTS).unwrap();
    let pinned = |case: &str| rows.iter().find(|row| row["case"] == case).unwrap()["reply"].clone();
    let reply = match op {
        Op::ProjectsEnumerate => pinned("list"),
        Op::ProjectContext => {
            let mut reply = pinned("domain");
            if let Some(domain) = domain {
                reply["result"]["domain"] = domain.into();
            }
            reply
        }
        Op::ProjectGetPack => pinned("memory-pack"),
        Op::ProjectCatalogDefaults => serde_json::json!({"result": {"defaults": []}}),
        Op::ProjectKinds => {
            return Err(CallError::Module(
                serde_json::from_value(serde_json::json!({"code": "unknown_op", "message": "no"}))
                    .unwrap(),
            ));
        }
        Op::ProjectPackChangePreview => {
            return Err(CallError::Module(
                serde_json::from_value(serde_json::json!({"code": "unknown_op", "message": "no"}))
                    .unwrap(),
            ));
        }
        other => panic!("the Projects place wasn't expected to send {other:?}"),
    };
    Ok(serde_json::to_vec(&reply).unwrap())
}

const FIELD_NOTES: &str = include_str!("../../../fixtures/projects-place-v1/field-notes.json");
const KINDS: &str = include_str!("../../../fixtures/project-kinds-v1/both.json");

/// A refusal by Fonsos and Projects with `code` .
fn refusal(code: &str) -> CallError {
    CallError::Module(
        serde_json::from_value(serde_json::json!({"code": code, "message": "refused"})).unwrap(),
    )
}

/// The pinned reply of the project context read of `folder`: Atlas's, which
/// set a pack of its own, or Field Notes', which has none and no kind.
fn pinned_context(folder: &str) -> Option<Value> {
    [PROJECTS, FIELD_NOTES]
        .into_iter()
        .flat_map(|file| serde_json::from_str::<Vec<Value>>(file).unwrap())
        .find(|row| {
            row["request"]["method"] == "context.project"
                && row["request"]["params"]["folder"] == folder
        })
        .map(|row| row["reply"].clone())
}

/// The pinned row of `case` in the pinned project list's records.
fn pinned(case: &str) -> Value {
    let rows: Vec<Value> = serde_json::from_str(PROJECTS).unwrap();
    rows.into_iter().find(|row| row["case"] == case).unwrap()["reply"].clone()
}

/// The projects of the marks, by id, name and kind, and the pack each set:
/// atlas is on a pack of its own, plexus set memory-swe, xurl is a software
/// project on its kind's default (memory-swe), and zephyr has neither a
/// kind nor a pack. Atlas keeps its pinned context.
const MARKED: [(&str, &str, Option<&str>, Option<&str>); 4] = [
    ("pj-atlas", "atlas", None, None),
    (
        "pj-plexus",
        "plexus",
        Some("@cortexkit/domain-research"),
        Some("@cortexkit/memory-swe"),
    ),
    ("pj-xurl", "xurl", Some("@cortexkit/domain-software"), None),
    ("pj-zephyr", "zephyr", None, None),
];

fn folder(name: &str) -> String {
    format!("/fixture/{name}")
}

/// The pinned list of projects, its Atlas row standing for each project of
/// [`MARKED`].
fn marked_list() -> Value {
    let mut reply = pinned("list");
    let atlas = reply["result"]["projects"][0].clone();
    let rows: Vec<Value> = MARKED
        .iter()
        .map(|(id, name, _, _)| {
            let mut row = atlas.clone();
            row["projectId"] = (*id).into();
            row["name"] = (*name).into();
            row["roots"] = serde_json::json!([folder(name)]);
            row["rootRecords"][0]["root"] = folder(name).into();
            row
        })
        .collect();
    reply["result"]["projects"] = rows.into();
    reply
}

/// The project context of each project of [`MARKED`] but Atlas, in the
/// pinned reply's shape.
fn marked_contexts() -> HashMap<String, Value> {
    MARKED
        .iter()
        .skip(1)
        .map(|(id, name, domain, pack)| {
            let mut reply = pinned("domain");
            let result = &mut reply["result"];
            result["project_id"] = (*id).into();
            result["domain"] = (*domain).into();
            result["project_pack"] = match pack {
                Some(pack) => {
                    let mut set = result["project_pack"].clone();
                    set["project_id"] = (*id).into();
                    set["pack"]["name"] = (*pack).into();
                    set
                }
                None => serde_json::json!({"project_id": id, "state": "unset"}),
            };
            (folder(name), reply)
        })
        .collect()
}

/// The requests the Projects place sent, each with its parameters.
type Sent = Arc<Mutex<Vec<(Op, Value)>>>;

/// What the Projects place read of [`MARKED`] and their kinds, answered
/// from the same samples: each request is kept in `sent`.
fn marked_projects(entorhinal: &Entorhinal, sent: Sent) -> crate::source::projects::Calls {
    let contexts = entorhinal.contexts.clone();
    Arc::new(move |request: alfonso_core::wire::projects::Request| {
        let body: Value = serde_json::from_slice(&request.body()).unwrap();
        let params = body["params"].clone();
        sent.lock().unwrap().push((request.op(), params.clone()));
        let reply = match request.op() {
            Op::ProjectsEnumerate => marked_list(),
            Op::ProjectKinds => {
                let rows: Vec<Value> = serde_json::from_str(KINDS).unwrap();
                rows[0]["reply"].clone()
            }
            Op::ProjectContext => {
                let folder = params["folder"].as_str().unwrap();
                let reply = contexts.lock().unwrap().get(folder).cloned();
                reply.or_else(|| pinned_context(folder)).unwrap()
            }
            Op::ProjectGetPack => {
                serde_json::json!({"result": {"project_id": params["project_id"], "state": "unset"}})
            }
            Op::ProjectCatalogDefaults => serde_json::json!({"result": {"defaults": []}}),
            Op::ProjectPackChangePreview => return Err(refusal("unknown_op")),
            other => panic!("the Projects place wasn't expected to send {other:?}"),
        };
        Ok(serde_json::to_vec(&reply).unwrap())
    })
}

/// The projects the Projects place opened, by the pack read it sends for
/// the project it shows.
fn opened(sent: &Mutex<Vec<(Op, Value)>>) -> Vec<String> {
    sent.lock()
        .unwrap()
        .iter()
        .filter(|(op, _)| *op == Op::ProjectGetPack)
        .map(|(_, params)| params["project_id"].as_str().unwrap().to_owned())
        .collect()
}

/// The Catalog place with memory-swe picked, once every project's context
/// has answered and the side counts the projects on it.
fn on_the_pack() -> (Runtime<App>, Sent) {
    let entorhinal = Entorhinal::default();
    *entorhinal.contexts.lock().unwrap() = marked_contexts();
    let sent = Sent::default();
    let host = Host::default();
    let mut rt = window_of((1400., 900.));
    let calls = marked_projects(&entorhinal, sent.clone());
    rt.update(move |s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        host.install(s);
        entorhinal.install(s);
        s.data.projects.calls = Some(calls);
        s.show_view_keyed(rules::TITLE);
    });
    until(&mut rt, |rt| top_of(rt, "@cortexkit/memory-swe").is_some());
    let pane = list_pane(&rt);
    press(
        &mut rt,
        &format!("catalog-{pane}-package-@cortexkit/memory-swe"),
    );
    waits(&mut rt, "the side counted the projects on the pack", |rt| {
        shows(
            rt,
            "In use by 2 projects (default for Software engineering)",
        )
    });
    (rt, sent)
}

/// The project picker's row a screen reader calls `name`.
fn option(rt: &Runtime<App>, name: &str) -> rune::accesskit::Node {
    rt.accessibility_tree()
        .nodes
        .into_iter()
        .find(|(_, node)| {
            node.role() == rune::accesskit::Role::ListBoxOption && node.label() == Some(name)
        })
        .map(|(_, node)| node)
        .unwrap_or_else(|| panic!("the picker lists {name}"))
}

/// A project already on memory-swe, set or by its kind's default, is marked
/// in the picker, and a screen reader hears it disabled, with the mark. A
/// press on it picks nothing; a project on another pack still hands the
/// pack over to the Projects place.
#[test]
fn catalog_marks_the_projects_already_on_a_pack_and_picks_only_the_others() {
    let (mut rt, sent) = on_the_pack();
    assert!(shows(
        &rt,
        "Memory pack \u{00b7} 1.0.0 \u{00b7} In use by 2 projects"
    ));
    let control = button(&rt);
    press(&mut rt, &control);
    until(&mut rt, |rt| rect_of(rt, "picker-row-3").is_some());
    let xurl = option(&rt, "xurl");
    assert!(xurl.is_disabled());
    assert_eq!(
        xurl.description(),
        Some("In use \u{00b7} default for Software engineering")
    );
    let plexus = option(&rt, "plexus");
    assert!(plexus.is_disabled());
    assert_eq!(plexus.description(), Some("In use"));
    for name in ["atlas", "zephyr"] {
        let row = option(&rt, name);
        assert!(!row.is_disabled(), "{name} can be picked");
        assert_eq!(row.description(), None);
    }
    assert!(shows(
        &rt,
        "In use \u{00b7} default for Software engineering"
    ));
    // The rows are in the order of their names: a press on xurl leaves the
    // picker open and opens no project.
    press(&mut rt, "picker-row-2");
    settle(&mut rt, 5);
    assert!(rt.state.windows.first().picker.is_open());
    assert!(opened(&sent).is_empty());
    // Atlas is on a pack of its own, so it is picked as before.
    rt.frame(1.);
    press(&mut rt, "picker-row-0");
    until(&mut rt, |rt| rect_of(rt, "projects-pack-picker").is_some());
    assert_eq!(opened(&sent), ["pj-atlas"]);
}

/// The arrows pass over the projects already on the pack: from atlas, the
/// first row, Down goes to zephyr, and Return picks it.
#[test]
fn catalog_arrows_pass_over_the_projects_already_on_a_pack() {
    let (mut rt, sent) = on_the_pack();
    let control = button(&rt);
    let focus = control.clone();
    rt.update(move |_, tx| crate::ui::focus(tx, focus));
    waits(&mut rt, "the button took the keyboard", |rt| {
        holds(rt, &control)
    });
    key(&mut rt, Key::Enter);
    waits(&mut rt, "Return opened the picker", |rt| {
        holds(rt, crate::ui::picker::FIELD) && rect_of(rt, "picker-row-3").is_some()
    });
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Enter);
    waits(&mut rt, "Return picked zephyr", |_| {
        !opened(&sent).is_empty()
    });
    assert_eq!(opened(&sent), ["pj-zephyr"]);
}

const BROWSE_ABILITY: &str =
    include_str!("../../../fixtures/catalog-browse-v1/browse-ability.json");

/// The catalog's recorded page of two abilities and a skill, with the
/// third-party ability moved to the two systems this computer doesn't run,
/// so it reads as one for another computer on every system the tests run
/// on.
fn ability_page() -> alfonso_core::wire::cloud_catalog::Reply {
    let all: Value = serde_json::from_str(BROWSE_ABILITY).unwrap();
    let mut body: Value = serde_json::from_str(all["mixed"]["body"].as_str().unwrap()).unwrap();
    let others: Vec<&str> = ["macos", "windows", "linux"]
        .into_iter()
        .filter(|system| *system != rules::THIS_SYSTEM)
        .collect();
    body["packages"][2]["ability"]["platforms"] = others.into();
    alfonso_core::wire::cloud_catalog::Reply {
        status: 200,
        etag: None,
        body: serde_json::to_vec(&body).unwrap(),
    }
}

/// Whether something a screen reader calls `label` is drawn, such as one of
/// the side's facts ("Here: Installed").
fn read_out(rt: &Runtime<App>, label: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|element| element.label.as_deref() == Some(label) && !element.exiting)
}

/// A supported ability's review shows its module's own report beside the
/// ability, and only the review's Install, a second press after the one
/// that opened it, saves the choice: through the gate, once, for exactly
/// the review shown.
#[test]
fn a_supported_ability_shows_its_report_and_only_a_second_press_approves_it() {
    const FILE: &str = include_str!("../../../fixtures/catalog-review-v2/sections.json");
    const PACKAGE: &str = "@cortexkit/ability-install-check";
    let service = Entorhinal::default();
    service.answer(FILE, "app-ability");
    service.queue(skill_review("phone-apply"));
    let report: Value = serde_json::from_slice(&recorded(FILE, "app-ability").unwrap()).unwrap();
    let report = report["result"]["sections"][0]["text"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut rt = window_of((980., 640.));
    rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        let mut page = ability_page();
        let mut browse: Value = serde_json::from_slice(&page.body).unwrap();
        let package = &mut browse["packages"][0];
        package["name"] = PACKAGE.into();
        // The version the recorded review is of, so the review answers
        // this opening.
        package["latest_version"] = "1.1.0".into();
        package["ability"]["acts"] = 0.into();
        package["ability"]["reads"] = 1.into();
        page.body = serde_json::to_vec(&browse).unwrap();
        Shown::quiet(&mut s.data.cloud_catalog).fetch = Some(Arc::new(move |_| Ok(page.clone())));
        service.install(s);
        s.show_view_keyed(rules::TITLE);
    });
    until(&mut rt, |rt| shows(rt, "@cortexkit/skill-ability-guide"));
    let pane = list_pane(&rt);
    press(&mut rt, &format!("catalog-{pane}-package-{PACKAGE}"));
    until(&mut rt, |rt| {
        read_out(rt, "Here: Not installed") && rect_of(rt, &button(rt)).is_some()
    });
    crate::gate::take_authorized();
    press_install(&mut rt);
    waits(&mut rt, "the ability's own report", |rt| shows(rt, &report));
    settle(&mut rt, 5);
    assert_eq!(service.sent(Op::CatalogReviewPrepare).len(), 1);
    assert!(service.sent(Op::CatalogReviewApply).is_empty());
    assert!(crate::gate::take_authorized().is_empty());
    rt.frame(1.);
    press(&mut rt, super::review::INSTALL);
    waits(&mut rt, "the approval went out", |_| {
        service.sent(Op::CatalogReviewApply).len() == 1
    });
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

/// An installed ability offers no Install. One this computer can't run
/// says so even when the record of installed packages names it.
#[test]
fn catalog_hides_install_for_installed_and_incompatible_abilities() {
    let entorhinal = Entorhinal::default();
    entorhinal.here.lock().unwrap().extend([
        "@cortexkit/ability-calendar-demo".to_owned(),
        "@example-lab/ability-calendar-read".to_owned(),
    ]);
    let mut rt = window_of((1400., 900.));
    rt.update(|s, _| {
        let page = ability_page();
        Shown::quiet(&mut s.data.cloud_catalog).fetch = Some(Arc::new(move |_| Ok(page.clone())));
        entorhinal.install(s);
        s.show_view_keyed(rules::TITLE);
    });
    until(&mut rt, |rt| {
        top_of(rt, "@cortexkit/skill-ability-guide").is_some()
    });
    let pane = list_pane(&rt);
    rt.update(|_, tx| crate::ui::focus(tx, crate::holder::pane_key(pane)));
    rt.frame(0.);
    let chip = |rt: &Runtime<App>| rt.state.windows.get(crate::state::FIRST).panes.catalog.chip;
    for _ in 1..Chip::ALL.len() {
        key(&mut rt, Key::Right);
    }
    until(&mut rt, |rt| chip(rt) == Chip::Abilities);
    until(&mut rt, |rt| {
        top_of(rt, "@cortexkit/skill-ability-guide").is_none()
    });
    // Abilities is the last chip: a further press keeps it.
    key(&mut rt, Key::Right);
    assert_eq!(chip(&rt), Chip::Abilities);
    assert!(shows(
        &rt,
        "Reads and acts \u{00b7} macOS, Windows and Linux"
    ));

    key(&mut rt, Key::Down);
    until(&mut rt, |rt| {
        super::tests::side_names(rt, "@cortexkit/ability-calendar-demo")
    });
    until(&mut rt, |rt| read_out(rt, "Here: Installed"));
    assert!(read_out(
        &rt,
        "Can: Read (2 tools); press, fill and type (1 tool)"
    ));
    assert!(read_out(&rt, "Works on: macOS, Windows and Linux"));
    let side = side_pane(&rt);
    let elsewhere = format!("catalog-{side}-elsewhere");
    assert!(rect_of(&rt, &button(&rt)).is_none());
    assert!(rect_of(&rt, &elsewhere).is_none());

    key(&mut rt, Key::Down);
    until(&mut rt, |rt| {
        super::tests::side_names(rt, "@example-lab/ability-calendar-read")
    });
    // The record of what's installed has already been read (the side showed
    // "Here: Installed" for the first ability), so this ability's "Here"
    // is drawn now.
    assert!(read_out(&rt, "Here: Not for this computer"));
    assert!(!read_out(&rt, "Here: Installed"));
    let (row, words) = match rules::THIS_SYSTEM {
        "macos" => (
            "Reads only \u{00b7} Not for this computer (Windows and Linux)",
            "It works only on Windows and Linux. Install it from a computer that runs Windows or Linux.",
        ),
        "windows" => (
            "Reads only \u{00b7} Not for this computer (macOS and Linux)",
            "It works only on macOS and Linux. Install it from a computer that runs macOS or Linux.",
        ),
        _ => (
            "Reads only \u{00b7} Not for this computer (macOS and Windows)",
            "It works only on macOS and Windows. Install it from a computer that runs macOS or Windows.",
        ),
    };
    assert!(shows(&rt, row));
    assert!(shows(&rt, words));
    assert!(rect_of(&rt, &elsewhere).is_some());
    assert!(rect_of(&rt, &button(&rt)).is_none());
    assert!(entorhinal.sent(Op::CatalogReviewPrepare).is_empty());
}

/// The same page contains an ability for this computer and one only for
/// other systems. Neither is installed. Only the former has an action.
#[test]
fn a_compatible_ability_offers_install_but_never_turns_itself_on() {
    let entorhinal = Entorhinal::default();
    entorhinal.queue(Err(refusal("consumer_unavailable")));
    let mut rt = window_of((980., 640.));
    rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        let page = ability_page();
        Shown::quiet(&mut s.data.cloud_catalog).fetch = Some(Arc::new(move |_| Ok(page.clone())));
        entorhinal.install(s);
        s.show_view_keyed(rules::TITLE);
    });
    until(&mut rt, |rt| {
        top_of(rt, "@cortexkit/skill-ability-guide").is_some()
    });
    let pane = list_pane(&rt);
    press(
        &mut rt,
        &format!("catalog-{pane}-package-@example-lab/ability-calendar-read"),
    );
    until(&mut rt, |rt| read_out(rt, "Here: Not for this computer"));
    assert!(rect_of(&rt, &button(&rt)).is_none());
    press(
        &mut rt,
        &format!("catalog-{pane}-package-@cortexkit/ability-calendar-demo"),
    );
    until(&mut rt, |rt| read_out(rt, "Here: Not installed"));
    let control = button(&rt);
    assert!(
        rect_of(&rt, &control).is_some(),
        "missing Install for a supported ability"
    );
    assert!(shows(&rt, "Install"));
    assert!(entorhinal.sent(Op::CatalogReviewPrepare).is_empty());
    crate::gate::take_authorized();
    press_install(&mut rt);
    waits(
        &mut rt,
        "one request to review the selected ability",
        |_| entorhinal.sent(Op::CatalogReviewPrepare).len() == 1,
    );
    settle(&mut rt, 5);
    assert_eq!(
        entorhinal.sent(Op::CatalogReviewPrepare),
        [serde_json::json!({
            "change": {"add": {"name": "@cortexkit/ability-calendar-demo", "version": "1.0.0"}},
            "review": "v2",
        })]
    );
    // Opening the review turns nothing on and saves nothing.
    assert!(entorhinal.sent(Op::CatalogReviewApply).is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}
