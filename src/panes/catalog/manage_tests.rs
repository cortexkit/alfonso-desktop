//! An installed package's parts in a window: what uses it is read once and
//! drawn as links, "Review update…" opens the review of the update, and a
//! removal goes out only at a press the input gate lets through, naming
//! exactly the plan shown, and is never sent again by the app on its own.

use std::sync::{Arc, Mutex};

use alfonso_core::gate::Gate;
use alfonso_core::panes::catalog::remove as removal;
use alfonso_core::wire::Op;
use rune::Runtime;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::install_tests::{first_alfonso, holds, shows};
use super::tests::{Host, key, list_pane, press, until};
use super::*;
use crate::screen_tests::{rect_of, window_of};

const USES: &str = include_str!("../../../fixtures/catalog-use-v1.1/served.json");
const REMOVALS: &str = include_str!("../../../fixtures/catalog-remove-v1/fleet.json");

type Answer = Result<Vec<u8>, CallError>;

/// The served sample `case` of `file`, its reply's JSON changed by
/// `change`, as the call returns it.
fn served(file: &str, case: &str, change: impl FnOnce(&mut Value)) -> Answer {
    let all: Vec<Value> = serde_json::from_str(file).unwrap();
    let record = all.iter().find(|record| record["case"] == case).unwrap();
    if record["outcome"] == "error" {
        let mut error = match &record["error"] {
            Value::String(text) => serde_json::from_str(text).unwrap(),
            error => error.clone(),
        };
        change(&mut error);
        return Err(CallError::Module(serde_json::from_value(error).unwrap()));
    }
    let mut reply: Value = serde_json::from_str(record["reply_bytes"].as_str().unwrap()).unwrap();
    change(&mut reply);
    Ok(serde_json::to_vec(&reply).unwrap())
}

/// Fonsos and Projects as these tests have it: one package installed at an
/// older version than the catalog's, what uses it the sample's one Alfonso
/// standing for the fleet's first, and the replies to each write and
/// preview queued by the test.
#[derive(Clone, Default)]
struct Entorhinal {
    sent: Arc<Mutex<Vec<(Op, Value)>>>,
    queued: Arc<Mutex<Vec<(Op, Answer)>>>,
    installed: Arc<Mutex<Vec<(String, String)>>>,
    alfonso: Arc<Mutex<String>>,
}

impl Entorhinal {
    fn install(&self, s: &mut App) {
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
                        .installed
                        .lock()
                        .unwrap()
                        .iter()
                        .map(|(name, kind)| {
                            json!({"kind": kind, "name": name, "version": "0.9.0",
                                "publisher": {"scope": "@cortexkit", "first_party": true},
                                "used_by": {"agents": [], "projects": []}})
                        })
                        .collect();
                    Ok(serde_json::to_vec(&json!({"result": {"packages": packages}})).unwrap())
                }
                Op::CatalogUsedBy => {
                    let mut queued = held.queued.lock().unwrap();
                    if let Some(at) = queued.iter().position(|(op, _)| *op == Op::CatalogUsedBy) {
                        return queued.remove(at).1;
                    }
                    let alfonso = held.alfonso.lock().unwrap().clone();
                    served(USES, "read-from-peer", |reply| {
                        reply["result"]["package"] = body["params"]["package"].clone();
                        reply["result"]["users"][0]["user"]["id"] = alfonso.into();
                    })
                }
                Op::ProjectContext => Err(CallError::Module(
                    serde_json::from_value(json!({"code": "root_not_found", "message": "none"}))
                        .unwrap(),
                )),
                op => {
                    let mut queued = held.queued.lock().unwrap();
                    let at = queued
                        .iter()
                        .position(|(queued, _)| *queued == op)
                        .unwrap_or_else(|| panic!("Entorhinal had no reply queued for {op:?}"));
                    queued.remove(at).1
                }
            }
        }));
    }

    fn queue(&self, op: Op, answer: Answer) {
        self.queued.lock().unwrap().push((op, answer));
    }

    fn sent(&self, op: Op) -> Vec<Value> {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .filter(|(sent, _)| *sent == op)
            .map(|(_, params)| params.clone())
            .collect()
    }
}

/// The Catalog place in a window whose gate is `settled` or not, with
/// `name` installed as a package of `kind` and picked, and this computer's
/// Fonsos and Projects offering 1.0.0 of it.
fn picked(entorhinal: &Entorhinal, name: &str, kind: &str, settled: bool) -> Runtime<App> {
    entorhinal
        .installed
        .lock()
        .unwrap()
        .push((name.into(), kind.into()));
    let host = Host::default();
    let mut rt = window_of((1400., 900.));
    rt.update(|s, _| {
        if settled {
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        }
        host.install(s);
        entorhinal.install(s);
        s.show_view_keyed(rules::TITLE);
    });
    let (alfonso, _) = first_alfonso(&rt);
    *entorhinal.alfonso.lock().unwrap() = alfonso;
    until(&mut rt, |rt| shows(rt, "@cortexkit/memory-swe"));
    let pane = list_pane(&rt);
    press(&mut rt, &format!("catalog-{pane}-package-{name}"));
    until(&mut rt, |rt| shows(rt, removal::REMOVE));
    rt.update(|s, _| lifecycle_scenes::offer(s, name, "1.0.0"));
    let update = manage::review_key(side(&rt));
    until(&mut rt, |rt| rect_of(rt, &update).is_some());
    rt
}

fn side(rt: &Runtime<App>) -> u64 {
    rt.state
        .view_of(crate::state::FIRST)
        .root
        .panes()
        .into_iter()
        .find(|(_, kind)| *kind == Component::Package)
        .unwrap()
        .0
}

#[test]
fn catalog_remove_setup_offer_keeps_the_plan_without_resending() {
    use crate::dialog::setup::operator_prompt_scenes as setup;
    const PACKAGE: &str = "@cortexkit/plugin-sample";
    for reason in ["setup_required", "timeout"] {
        let service = Entorhinal::default();
        service.queue(
            Op::CatalogRemovePreview,
            served(REMOVALS, "preview", |_| {}),
        );
        service.queue(
            Op::CatalogRemoveFromAll,
            Err(CallError::Module(
                serde_json::from_value(json!({
                    "code": "operator_presence_unavailable", "message": "Verification unavailable",
                    "detail": {"reason": reason}
                }))
                .unwrap(),
            )),
        );
        let mut rt = picked(&service, PACKAGE, "plugin", true);
        rt.update(|s, _| setup::service_setup_required(s));
        let pane = side(&rt);
        press(&mut rt, &manage::remove_key(pane));
        until(&mut rt, |rt| shows(rt, removal::UNINSTALLS));
        let confirm = format!("catalog-{pane}-remove-confirm");
        let offer = format!("catalog-{pane}-remove-setup-operator-prompt");
        press(&mut rt, &confirm);
        let removal = |rt: &Runtime<App>| {
            rt.state
                .data
                .cloud_catalog
                .removals
                .of(PACKAGE)
                .unwrap()
                .write
                .is_some()
        };
        setup::wait_for(&mut rt, |rt| {
            rt.state
                .data
                .cloud_catalog
                .removals
                .of(PACKAGE)
                .unwrap()
                .write
                .as_ref()
                .is_some_and(|write| {
                    matches!(
                        write.stage,
                        removal::Stage::Failed(_) | removal::Stage::CannotAsk(_)
                    )
                })
        });
        if reason == "timeout" {
            assert!(rect_of(&rt, &offer).is_none());
        } else {
            setup::wait_for(&mut rt, |rt| rect_of(rt, &offer).is_some());
            setup::visit_sheet(&mut rt, &offer);
            rt.update(|s, _| setup::service_ready(s));
            setup::wait_for(&mut rt, |rt| !removal(rt));
            assert!(rect_of(&rt, &offer).is_none());
            assert!(rect_of(&rt, &confirm).is_some());
        }
        assert_eq!(service.sent(Op::CatalogRemoveFromAll).len(), 1);
    }
}

#[test]
fn a_pending_update_or_removal_is_not_offered_again() {
    let entorhinal = Entorhinal::default();
    let name = "@cortexkit/plugin-sample";
    let mut rt = picked(&entorhinal, name, "plugin", true);
    let pane = side(&rt);
    assert!(rect_of(&rt, &manage::review_key(pane)).is_some());
    let refresh = |rt: &mut Runtime<App>, newer: bool| {
        rt.update(|s, _| {
            lifecycle_scenes::installed(s, |rows| {
                rows[0]["pinned"] = false.into();
                rows[0]["here"] = "active".into();
                if newer {
                    let mut updated = rows[0].clone();
                    updated["pinned"] = true.into();
                    updated["here"] = "waiting".into();
                    updated["version"] = "1.0.0".into();
                    rows.push(updated);
                } else {
                    rows.truncate(1);
                }
            });
        });
    };
    refresh(&mut rt, true);
    until(&mut rt, |rt| shows(rt, "Not ready yet"));
    assert!(rect_of(&rt, &manage::review_key(pane)).is_none());
    assert!(rect_of(&rt, &manage::remove_key(pane)).is_some());
    assert!(rect_of(&rt, &install::button_key(pane)).is_none());
    refresh(&mut rt, false);
    until(&mut rt, |rt| {
        shows(rt, "Removal pending. 0.9.0 is still active.")
    });
    for key in [
        manage::review_key(pane),
        manage::remove_key(pane),
        install::button_key(pane),
    ] {
        assert!(rect_of(&rt, &key).is_none(), "{key}");
    }
    for op in [
        Op::CatalogReviewPrepare,
        Op::CatalogRemovePreview,
        Op::CatalogReviewApply,
        Op::CatalogRemoveFromAll,
    ] {
        assert!(entorhinal.sent(op).is_empty());
    }
}

/// What uses a picked package is read once, and each Alfonso in it is a
/// link to that Alfonso.
#[test]
fn catalog_used_by_is_read_once_and_links_to_each_alfonso() {
    let entorhinal = Entorhinal::default();
    let mut rt = picked(&entorhinal, "@cortexkit/skill-sample", "skill", true);
    let (id, _) = first_alfonso(&rt);
    let pane = side(&rt);
    let chip = format!("catalog-{pane}-user-agent-{id}");
    until(&mut rt, |rt| rect_of(rt, &chip).is_some());
    assert!(shows(&rt, "Pinned for"));
    for _ in 0..5 {
        rt.frame(1.);
    }
    let reads = entorhinal.sent(Op::CatalogUsedBy);
    assert_eq!(reads, [json!({"package": "@cortexkit/skill-sample"})]);
    press(&mut rt, &chip);
    until(&mut rt, |rt| {
        rt.state.windows.get(crate::state::FIRST).focus.to_string() == id
    });
}

#[test]
fn waiting_controls_catalog_remove_until_its_plan_changes() {
    let service = Entorhinal::default();
    service.queue(
        Op::CatalogRemovePreview,
        served(REMOVALS, "preview", |_| {}),
    );
    service.queue(
        Op::CatalogRemoveFromAll,
        served(REMOVALS, "stale_confirmation", |_| {}),
    );
    let mut rt = picked(&service, "@cortexkit/plugin-sample", "plugin", true);
    let (alfonso, name) = first_alfonso(&rt);
    service.queue(
        Op::CatalogRemovePreview,
        served(REMOVALS, "preview_detach", |reply| {
            reply["result"]["uses"][0]["user"]["id"] = alfonso.into();
        }),
    );
    let pane = side(&rt);
    press(&mut rt, &manage::remove_key(pane));
    until(&mut rt, |rt| shows(rt, removal::UNINSTALLS));
    let confirm = format!("catalog-{pane}-remove-confirm");
    rt.update(|s, tx| {
        crate::source::catalog_reads::hold_test_reply(s, Op::CatalogRemoveFromAll);
        crate::ui::focus(tx, &confirm);
        crate::test_support::gate_later(s, 1.);
    });
    rt.frame(1.);
    let seen = crate::test_support::waiting::observe(
        &mut rt,
        &confirm,
        |_| !service.sent(Op::CatalogRemoveFromAll).is_empty(),
        |rt| rt.update(|s, _| crate::source::catalog_reads::release_test_reply(s)),
        |rt| shows(rt, &format!("Remove from {name} and uninstall")),
    );
    assert!(
        seen.while_waiting().is_empty(),
        "{:?}",
        seen.while_waiting()
    );
    assert_eq!(seen.focus_problem(), None);
    assert_eq!(service.sent(Op::CatalogRemoveFromAll).len(), 1);
}

/// The removal names the plan the box showed. When Fonsos and Projects says
/// that plan changed, the plan is read again and nothing is sent until the
/// person confirms the new one, under a new key.
#[test]
fn catalog_remove_confirms_the_plan_shown_and_reads_a_stale_one_again() {
    let entorhinal = Entorhinal::default();
    entorhinal.queue(
        Op::CatalogRemovePreview,
        served(REMOVALS, "preview", |_| {}),
    );
    entorhinal.queue(
        Op::CatalogRemoveFromAll,
        served(REMOVALS, "stale_confirmation", |_| {}),
    );
    let mut rt = picked(&entorhinal, "@cortexkit/plugin-sample", "plugin", true);
    // The plan read again names one use, the sample's Alfonso standing for
    // this fleet's first.
    let (alfonso, name) = first_alfonso(&rt);
    entorhinal.queue(
        Op::CatalogRemovePreview,
        served(REMOVALS, "preview_detach", |reply| {
            reply["result"]["uses"][0]["user"]["id"] = alfonso.into();
        }),
    );
    entorhinal.queue(
        Op::CatalogRemoveFromAll,
        served(REMOVALS, "removed", |_| {}),
    );
    let pane = side(&rt);
    press(&mut rt, &manage::remove_key(pane));
    until(&mut rt, |rt| shows(rt, removal::UNINSTALLS));
    rt.frame(1.);
    press(&mut rt, &format!("catalog-{pane}-remove-confirm"));
    until(&mut rt, |rt| shows(rt, removal::STALE));
    let first = entorhinal.sent(Op::CatalogRemoveFromAll);
    assert_eq!(first.len(), 1);
    assert_eq!(
        first[0]["plan_digest"],
        "198ae36c35b4df95b8d4fb49f08768c53292fc95e41ec051dbc4531948a356b7"
    );
    until(&mut rt, |rt| {
        shows(rt, &format!("Remove from {name} and uninstall"))
    });
    assert_eq!(entorhinal.sent(Op::CatalogRemovePreview).len(), 2);
    for _ in 0..5 {
        rt.frame(1.);
    }
    assert_eq!(entorhinal.sent(Op::CatalogRemoveFromAll).len(), 1);
    press(&mut rt, &format!("catalog-{pane}-remove-confirm"));
    until(&mut rt, |rt| shows(rt, "plugin-sample is removed"));
    let sent = entorhinal.sent(Op::CatalogRemoveFromAll);
    assert_eq!(sent.len(), 2);
    assert_eq!(
        sent[1]["plan_digest"],
        "f5e0aeac263bcc6e61016c7c505956c628b9c3c766763faa4aa490d6672d046b"
    );
    assert_ne!(sent[1]["request_key"], sent[0]["request_key"]);
}

#[test]
fn an_enabled_plugin_is_not_unused_while_the_main_computer_catches_up() {
    const PLUGIN: &str = "@cortexkit/plugin-sample";
    let service = Entorhinal::default();
    service.queue(
        Op::CatalogUsedBy,
        Ok(serde_json::to_vec(&json!({"result":{"package":PLUGIN,"users":[]}})).unwrap()),
    );
    service.queue(
        Op::CatalogRemovePreview,
        served(REMOVALS, "preview", |_| {}),
    );
    let mut rt = picked(&service, PLUGIN, "plugin", true);
    let count_here = |s: &mut App, count| {
        let recorded: Value = serde_json::from_str(include_str!(
            "../../../fixtures/connections-app-v1.26/plugin-sign-in-watch.json"
        ))
        .unwrap();
        let mut body = recorded["overview"]["reply"]["body"].clone();
        let mut plugin = body["connections"][0].clone();
        assert!(plugin["credential"].is_null());
        assert_eq!(plugin["state"], "auth_required");
        plugin["plugin"] = json!(PLUGIN);
        plugin["enabled_for"] = json!(count);
        body["connections"] = json!([plugin]);
        let (overview, targets) = alfonso_core::wire::connections::overview_and_targets(Ok(
            serde_json::to_vec(&body).unwrap(),
        ))
        .unwrap();
        s.data.connections.overview = Some(overview);
        s.data.connections.targets = targets;
        assert_eq!(plugin_enabled_for(s, PLUGIN), Some(count));
    };
    rt.update(|s, _| count_here(s, 1));
    until(&mut rt, |rt| {
        shows(rt, "Enabled for 1 Fonso on this computer.")
    });
    assert!(!shows(&rt, "No Fonso enabled"));
    assert!(shows(&rt, "Sign in…"));
    assert!(!shows(&rt, "Sign in again…"));
    let pane = side(&rt);
    let confirm = format!("catalog-{pane}-remove-confirm");
    let names_consequences = |rt: &Runtime<App>| {
        rt.elements().iter().any(|e| {
            !e.exiting
                && e.text.as_deref().is_some_and(|s| {
                    s.contains("Also removes") || s.contains("What you allowed or blocked")
                })
        })
    };
    press(&mut rt, &manage::remove_key(pane));
    until(&mut rt, |rt| shows(rt, removal::INCOMPLETE));
    assert!(!shows(&rt, removal::NOTHING));
    assert!(!names_consequences(&rt));
    assert!(rect_of(&rt, &confirm).is_none());

    // A grant can arrive after the button was drawn, before the next frame.
    rt.update(|s, _| count_here(s, 0));
    until(&mut rt, |rt| rect_of(rt, &confirm).is_some());
    assert!(names_consequences(&rt));
    rt.update(|_, tx| crate::ui::focus(tx, confirm.clone()));
    until(&mut rt, |rt| holds(rt, &confirm));
    rt.frame(1.);
    count_here(&mut rt.state, 1);
    crate::gate::take_authorized();
    key(&mut rt, rune::Key::Enter);
    assert!(crate::gate::take_authorized().is_empty());
    assert!(service.sent(Op::CatalogRemoveFromAll).is_empty());
    until(&mut rt, |rt| shows(rt, removal::INCOMPLETE));
    let (agent, _) = first_alfonso(&rt);
    service.queue(
        Op::CatalogRemovePreview,
        served(REMOVALS, "preview_detach", |reply| {
            reply["result"]["uses"][0]["package"] = json!(PLUGIN);
            reply["result"]["uses"][0]["user"]["id"] = json!(agent);
        }),
    );
    service.queue(
        Op::CatalogRemoveFromAll,
        Err(CallError::Module(
            serde_json::from_value(json!({"code":"hub_unavailable","message":"offline"})).unwrap(),
        )),
    );
    key(&mut rt, rune::Key::Escape);
    until(&mut rt, |rt| {
        rect_of(rt, &manage::remove_key(pane)).is_some()
    });
    rt.frame(1.);
    press(&mut rt, &manage::remove_key(pane));
    until(&mut rt, |rt| rect_of(rt, &confirm).is_some());
    rt.frame(1.);
    press(&mut rt, &confirm);
    until(&mut rt, |rt| {
        shows(
            rt,
            "The main computer didn’t confirm the removal. Check that it’s online, then check the Catalog.",
        )
    });
    assert_eq!(service.sent(Op::CatalogRemoveFromAll).len(), 1);
    assert!(rect_of(&rt, &confirm).is_none());
    assert!(!names_consequences(&rt));
    key(&mut rt, rune::Key::Enter);
    assert_eq!(service.sent(Op::CatalogRemoveFromAll).len(), 1);
}

#[test]
fn a_new_dependency_closes_removal_even_for_a_directly_selected_package() {
    let service = Entorhinal::default();
    let name = "@cortexkit/plugin-sample";
    let mut rt = picked(&service, name, "plugin", true);
    let pane = side(&rt);
    service.queue(
        Op::CatalogRemovePreview,
        served(REMOVALS, "preview", |_| {}),
    );
    // The older listing omits the dependency graph. Its normal preview
    // is still available, but a new requirement invalidates that preview.
    press(&mut rt, &manage::remove_key(pane));
    let confirm = format!("catalog-{pane}-remove-confirm");
    until(&mut rt, |rt| rect_of(rt, &confirm).is_some());
    rt.update(|_, tx| crate::ui::focus(tx, confirm.clone()));
    until(&mut rt, |rt| holds(rt, &confirm));
    rt.frame(1.);
    lifecycle_scenes::installed(&mut rt.state, |rows| {
        let row = rows.iter_mut().find(|row| row["name"] == name).unwrap();
        row["pinned"] = true.into();
        row["here"] = "active".into();
        row["selected"] = true.into();
        row["required_by"] = json!(["@example/another-package"]);
    });
    crate::gate::take_authorized();
    key(&mut rt, rune::Key::Enter);
    until(&mut rt, |rt| shows(rt, "@example/another-package"));
    assert!(rect_of(&rt, &confirm).is_none());
    assert!(rect_of(&rt, &manage::remove_key(pane)).is_none());
    assert!(crate::gate::take_authorized().is_empty());
    assert!(service.sent(Op::CatalogRemoveFromAll).is_empty());
}

/// The list changes after the review was drawn, before the next press.
/// The other computer has already requested the change.
fn confirm_review(activation: rune::Key, changed_elsewhere: bool) {
    use super::install_tests::waits;
    let entorhinal = Entorhinal::default();
    let name = "@cortexkit/plugin-sample";
    let mut rt = picked(&entorhinal, name, "plugin", true);
    let pane = side(&rt);
    let (control, op, before) = {
        entorhinal.queue(
            Op::CatalogRemovePreview,
            served(REMOVALS, "preview", |_| {}),
        );
        entorhinal.queue(
            Op::CatalogRemoveFromAll,
            served(REMOVALS, "removed", |_| {}),
        );
        press(&mut rt, &manage::remove_key(pane));
        waits(&mut rt, "removal preview", |rt| {
            shows(rt, removal::UNINSTALLS)
        });
        (
            format!("catalog-{pane}-remove-confirm"),
            Op::CatalogRemoveFromAll,
            0,
        )
    };
    waits(&mut rt, "confirmation available", |rt| {
        rect_of(rt, &control).is_some()
    });
    rt.update(|_, tx| crate::ui::focus(tx, control.clone()));
    waits(&mut rt, "confirmation focused", |rt| holds(rt, &control));
    rt.frame(1.);
    assert_eq!(entorhinal.sent(op).len(), before);
    let tap = |rt: &mut Runtime<App>, activation: rune::Key| {
        key(rt, activation.clone());
        rt.key_up(rune::KeyEvent::from(activation));
        rt.frame(0.);
    };
    crate::gate::take_authorized();
    if !changed_elsewhere {
        tap(&mut rt, activation);
        assert_eq!(
            crate::gate::take_authorized().len(),
            1,
            "activation of a current {op:?} control"
        );
        assert_eq!(entorhinal.sent(op).len(), before + 1);
        return;
    }
    let original = rt.state.data.cloud_catalog.installed.clone();
    lifecycle_scenes::installed(&mut rt.state, |rows| {
        rows[0]["pinned"] = false.into();
        rows[0]["here"] = "active".into();
    });
    crate::gate::take_authorized();
    tap(&mut rt, activation);
    assert!(
        crate::gate::take_authorized().is_empty(),
        "a stale {op:?} control authorized a write"
    );
    waits(&mut rt, "old confirmation closed", |rt| {
        rect_of(rt, &control).is_none()
    });
    // Another change makes the same action possible again. It must not
    // resurrect the earlier review or its confirmation button.
    rt.update(|s, _| s.data.cloud_catalog.installed = original.clone());
    waits(&mut rt, "fresh action available", |rt| {
        rect_of(rt, &manage::review_key(pane)).is_some()
            && rect_of(rt, &manage::remove_key(pane)).is_some()
    });
    assert!(rect_of(&rt, &control).is_none());
    assert_eq!(entorhinal.sent(op).len(), before);
}

#[test]
fn return_and_space_approve_only_the_current_removal() {
    for activation in [rune::Key::Enter, rune::Key::Text(" ".into())] {
        for changed in [false, true] {
            confirm_review(activation.clone(), changed);
        }
    }
}

/// Escape closes the box and gives the keyboard back to "Remove…".
#[test]
fn catalog_escape_closes_the_removal() {
    let entorhinal = Entorhinal::default();
    entorhinal.queue(
        Op::CatalogRemovePreview,
        served(REMOVALS, "preview", |_| {}),
    );
    let mut rt = picked(&entorhinal, "@cortexkit/plugin-sample", "plugin", true);
    let pane = side(&rt);
    press(&mut rt, &manage::remove_key(pane));
    until(&mut rt, |rt| shows(rt, removal::UNINSTALLS));
    until(&mut rt, |rt| {
        holds(rt, &format!("catalog-{pane}-remove-close"))
    });
    key(&mut rt, rune::Key::Escape);
    until(&mut rt, |rt| holds(rt, &manage::remove_key(pane)));
    assert!(!shows(&rt, removal::UNINSTALLS));
}

/// The box names the packages that go along with the one removed, three of
/// them at first, and the button beside them names the rest.
#[test]
fn the_removal_names_what_goes_along_and_its_button_names_the_rest() {
    let mut rt = crate::screen_tests::buttons::scene("catalog-remove-along", (1280., 900.));
    let pane = super::scenes::side_pane(&rt.state);
    let inside = |rt: &Runtime<App>, key: &str| {
        let part = rect_of(rt, key).unwrap_or_else(|| panic!("no {key}"));
        let whole = rect_of(rt, &format!("catalog-{pane}-remove-box")).unwrap();
        assert!(
            part[0] >= whole[0] && part[0] + part[2] <= whole[0] + whole[2],
            "{key} stays inside the box: {part:?} in {whole:?}"
        );
    };
    let more = format!("catalog-{pane}-remove-leaving");
    assert!(shows(&rt, "and 2 more"));
    assert!(shows(&rt, "which nothing else uses."));
    inside(&rt, &more);
    let named = |rt: &Runtime<App>, title: &str| {
        rt.elements()
            .iter()
            .filter_map(|e| e.text.as_deref())
            .any(|text| text.starts_with("Also removes Memory base,") && text.contains(title))
    };
    assert!(named(&rt, "People"));
    assert!(!named(&rt, "Dates"));
    press(&mut rt, &more);
    until(&mut rt, |rt| named(rt, "Dates"));
    assert!(named(&rt, "Places and Dates, which nothing else uses."));
    assert!(rect_of(&rt, &more).is_none());
}
