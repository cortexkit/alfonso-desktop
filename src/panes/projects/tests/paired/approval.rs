//! Only the two synthetic paired links may see these writes. Both carry the
//! same computer name and can expose the same folder path.

use super::*;
use crate::panes::projects::tests::keys::tab_to;
use Op::{ProjectApproveRootConfirmed, ProjectApproveWorkspaceRootConfirmed};

const EPOCH: &str = "00000000000000000000000000000001";
const OFFERS: [Op; 3] = [
    ProjectsEnumerate,
    ProjectApproveRootConfirmed,
    ProjectApproveWorkspaceRootConfirmed,
];

fn folders(path: &str) -> Value {
    let mut body = listing(
        false,
        &[("pj-field", "Field", path)],
        &[("wk-studio", Some(path))],
    );
    let root = &mut body["result"]["projects"][0]["rootRecords"][0];
    root["registrationEpoch"] = json!(EPOCH);
    root["approval"] = json!({"state":"unapproved"});
    let workspace = &mut body["result"]["workspaces"][0];
    workspace["fileId"] = json!("unix:1:103");
    workspace["approval"] = json!({"state":"unapproved"});
    body
}

fn show_pair(workshop: &Arc<Recorder>, shed: &Arc<Recorder>, workspace: bool) -> Window {
    let mut w = place(
        (1280., 800.),
        FLEET,
        &[
            pairing(WORKSHOP, WORKSHOP_BOX, "Studio", workshop),
            pairing(SHED, SHED_BOX, "Studio", shed),
        ],
        |_| {},
    );
    w.show(if workspace {
        Pick::Workspace("wk-studio".into())
    } else {
        Pick::Project("pj-field".into())
    });
    w.until("the current folder listing", |rt| {
        rt.state
            .data
            .project_computers
            .current(WORKSHOP_BOX)
            .is_some()
    });
    w
}

fn control(rt: &Runtime<App>, machine: &str) -> Option<Action> {
    let s = &rt.state;
    let window = s.windows.first_id();
    draw::controls(s, window, pane_of(s))
        .into_iter()
        .filter_map(|(_, action)| action)
        .find(|a| {
            matches!(a, Action::ApproveThere(f) if f.machine_for_test() == machine)
                && rect_of(rt, &a.id()).is_some()
        })
}

fn button(w: &mut Window) -> String {
    w.until("the Workshop approval button", |rt| {
        control(rt, WORKSHOP_BOX).is_some()
    });
    control(&w.rt, WORKSHOP_BOX).unwrap().id()
}

#[test]
fn paired_folder_approval_uses_the_named_computer_and_exact_offer_by_mouse_and_keyboard() {
    for (workspace, op) in [
        (false, ProjectApproveRootConfirmed),
        (true, ProjectApproveWorkspaceRootConfirmed),
    ] {
        let path = if workspace {
            "/fixture/studio"
        } else {
            "/fixture/single"
        };
        let workshop = paired(&folders(path), &OFFERS);
        let shed = paired(&folders(path), &OFFERS);
        let records: Vec<Value> = serde_json::from_str(include_str!(
            "../../../../../fixtures/projects-place-v1/paired-folder-approval.json"
        ))
        .unwrap();
        let case = if workspace {
            "desktop-approve-workspace-root"
        } else {
            "desktop-approve-root"
        };
        let recorded = records.iter().find(|row| row["case"] == case).unwrap();
        workshop.reply(op.name(), to_bytes(&recorded["reply"]));
        let mut w = show_pair(&workshop, &shed, workspace);
        let id = button(&mut w);
        let mut after = folders(path);
        let row = if workspace {
            &mut after["result"]["workspaces"][0]
        } else {
            &mut after["result"]["projects"][0]["rootRecords"][0]
        };
        row["approval"] = json!({"state":"approved"});
        workshop.replace_reply_when(ProjectsEnumerate.name(), json!({}), &to_bytes(&after));
        let reads = enumerates(&workshop);
        crate::gate::take_authorized();
        if workspace {
            tab_to(&mut w.rt, &id);
            key(&mut w.rt, Key::Enter);
        } else {
            press(&mut w.rt, &id);
        }
        w.until("the target's approval and updated list", |rt| {
            writes(&workshop).len() == 1
                && enumerates(&workshop) > reads
                && rt.state.panes.projects.sending.is_none()
                && rt
                    .state
                    .data
                    .project_computers
                    .current(WORKSHOP_BOX)
                    .is_some_and(|list| {
                        let a = if workspace {
                            list.workspaces.as_ref().unwrap()[0].approval.as_ref()
                        } else {
                            list.project("pj-field")
                                .unwrap()
                                .root_records
                                .as_ref()
                                .unwrap()[0]
                                .approval
                                .as_ref()
                        };
                        a.is_some_and(|a| {
                            a.state == alfonso_core::wire::projects::ApprovalState::Approved
                        })
                    })
        });
        assert!(control(&w.rt, WORKSHOP_BOX).is_none());
        assert!(writes(&shed).is_empty());
        assert!(w.calls.writes().is_empty());
        let sent = writes(&workshop);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].method, op.name());
        let expected = if workspace {
            json!({"workspaceId":"wk-studio","expected_file_id":"unix:1:103"})
        } else {
            json!({"root":path,"expected_registration_epoch":EPOCH})
        };
        assert_eq!(sent[0].params, expected);
        let admitted = crate::gate::take_authorized();
        assert_eq!(admitted.len(), 1);
        assert_eq!(admitted[0].kind, op.name());
    }
}

#[test]
fn no_approval_crosses_a_reconnection_or_a_changed_folder() {
    for workspace in [false, true] {
        let workshop = paired(&folders("/work/old"), &OFFERS);
        let shed = paired(&folders("/work/old"), &OFFERS);
        let mut w = show_pair(&workshop, &shed, workspace);
        let id = button(&mut w);
        let old = control(&w.rt, WORKSHOP_BOX).unwrap();
        let at = hold(&mut w, &id);
        crate::gate::take_authorized();
        let before = enumerates(&workshop);
        let mut replacement = folders("/work/old");
        replacement["result"]["workspaces"][0]["fileId"] = json!("unix:2:103");
        replacement["result"]["projects"][0]["rootRecords"][0]["registrationEpoch"] =
            json!("b".repeat(32));
        workshop.replace_reply_when(ProjectsEnumerate.name(), json!({}), &to_bytes(&replacement));
        workshop.replace_session();
        w.until("new listing and fresh button", |rt| {
            enumerates(&workshop) > before
                && control(rt, WORKSHOP_BOX).is_some_and(|a| a.id() != id)
        });
        release(&mut w, at);
        w.rt.update(move |s, tx| actions::activate(s, old, pane_of(s), tx));
        w.idle();
        assert!(writes(&workshop).is_empty() && writes(&shed).is_empty());
        assert!(w.calls.writes().is_empty());
        assert!(crate::gate::take_authorized().is_empty());
        let fresh = button(&mut w);
        let op = if workspace {
            ProjectApproveWorkspaceRootConfirmed
        } else {
            ProjectApproveRootConfirmed
        };
        workshop.answer_when(op.name(), json!({}), lost());
        let reads = enumerates(&workshop);
        press(&mut w.rt, &fresh);
        w.until("one read after the lost answer", |_| {
            enumerates(&workshop) > reads && writes(&workshop).len() == 1
        });
        w.idle();
        assert_eq!(writes(&workshop).len(), 1);
        assert_eq!(enumerates(&workshop), reads + 1);
        assert!(writes(&shed).is_empty() && w.calls.writes().is_empty());
    }
}

#[test]
fn no_approval_without_an_unambiguous_listing_and_both_offers() {
    for workspace in [false, true] {
        let mut missing = folders("/work/test");
        missing["result"]["workspaces"][0]["fileId"] = Value::Null;
        missing["result"]["projects"][0]["rootRecords"][0]["registrationEpoch"] = Value::Null;
        let mut duplicate = folders("/work/test");
        for field in ["projects", "workspaces"] {
            let rows = duplicate["result"][field].as_array_mut().unwrap();
            rows.push(rows[0].clone());
        }
        for (body, ops) in [
            (missing, &OFFERS[..]),
            (duplicate, &OFFERS[..]),
            (folders("/work/test"), &[ProjectsEnumerate][..]),
        ] {
            let workshop = paired(&body, ops);
            let shed = paired(&folders("/work/test"), &[ProjectsEnumerate]);
            let mut w = show_pair(&workshop, &shed, workspace);
            w.idle();
            assert!(control(&w.rt, WORKSHOP_BOX).is_none());
            assert!(writes(&workshop).is_empty() && writes(&shed).is_empty());
        }
    }
}

#[test]
fn earlier_approval_methods_never_enable_a_folder_button() {
    use alfonso_core::wire::conn::{CatalogKind, CatalogOp};
    for workspace in [false, true] {
        let body = folders("/work/test");
        let workshop = paired(&body, &[ProjectsEnumerate]);
        let shed = paired(&body, &[ProjectsEnumerate]);
        workshop.offer_catalog(vec![
            CatalogOp {
                module: "entorhinal",
                method: "enumerate",
                kind: CatalogKind::Query,
            },
            CatalogOp {
                module: "entorhinal",
                method: "approve_root",
                kind: CatalogKind::Mutate,
            },
            CatalogOp {
                module: "entorhinal",
                method: "approve_workspace_root",
                kind: CatalogKind::Mutate,
            },
        ]);
        let mut w = show_pair(&workshop, &shed, workspace);
        w.idle();
        assert!(control(&w.rt, WORKSHOP_BOX).is_none());
        assert!(
            writes(&workshop).is_empty() && writes(&shed).is_empty() && w.calls.writes().is_empty()
        );
        workshop.offer(&OFFERS);
        button(&mut w);
        assert!(
            writes(&workshop).is_empty() && writes(&shed).is_empty() && w.calls.writes().is_empty()
        );
    }
}
