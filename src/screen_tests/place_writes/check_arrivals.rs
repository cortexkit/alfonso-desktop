//! What ends a waiting computer check between two polls of its window, even
//! when it is put back before the next one, and what leaves it to finish.

use alfonso_core::wire::{Link, flows};
use rune::Runtime;
use serde_json::{Value, json};

use super::checks::{
    answer, asks, checked_window, confirmed, open_check, spoken, summaries, uninstalled,
};
use super::{FLOW, Folder, Recorded, change_under, flows_read, pane_id, settle, top_of};
use crate::dialog::Dialog;
use crate::source::Data;
use crate::source::connection::testing::LinkControl;
use crate::state::{App, FIRST};
use crate::views::Component;

/// The window of [`checked_window`] with a connection that takes queued
/// arrivals, as a live window's does.
fn live_window(folder: &Folder, calls: &Recorded) -> (Runtime<App>, LinkControl) {
    let mut rt = checked_window(folder, calls);
    let (live, link) = LinkControl::start();
    rt.update(move |s, _| *s.live = Some(live));
    link.attempt()
        .send(Link::Connected {
            modules: 4,
            ready: 4,
        })
        .unwrap();
    link.wait_for_wake();
    rt.frame(0.);
    settle(&mut rt, 4);
    assert!(rt.state.data.link.is_connected());
    (rt, link)
}

/// Queues a change from the connection; the window's next poll takes it.
fn queue(rt: &Runtime<App>, change: impl FnOnce(&mut Data) + Send + 'static) {
    rt.state.live.as_ref().unwrap().queue_for_test(change);
}

/// The pinned flow list with `edit` applied to its flows, landed as a list
/// read lands.
fn flows_landed(data: &mut Data, edit: impl FnOnce(&mut Vec<Value>)) {
    let mut overview: Value = serde_json::from_str(include_str!(
        "../../../fixtures/flows-phone-v1/overview.json"
    ))
    .unwrap();
    edit(overview["flows"].as_array_mut().unwrap());
    data.flows
        .apply_list(None, Ok(flows::overview(&overview).unwrap()));
}

fn set_version(version: u64) -> impl FnOnce(&mut Data) + Send + 'static {
    move |data| {
        flows_landed(data, |flows| {
            for flow in flows.iter_mut().filter(|flow| flow["flow_id"] == FLOW) {
                flow["version"] = version.into();
            }
        })
    }
}

// The window went to another page and back, or a dialog, a reader or a
// menu opened over it and closed, all between two polls: the check ends,
// silently, though the window looks as it did at the press. So does a
// change of the Flows scope and back, which lets go of the pick.
#[test]
fn a_page_dialog_reader_or_menu_come_and_gone_between_polls_ends_the_check() {
    for case in ["page", "dialog", "reader", "menu", "scope"] {
        let folder = Folder::new();
        let calls = Recorded::default();
        let mut rt = checked_window(&folder, &calls);
        open_check(&mut rt);
        let page = rt.state.view_of(FIRST).id.clone();
        rt.update(|s, tx| match case {
            "page" => {
                s.show_view_keyed("Rooms");
                s.show_view_keyed("Flows");
            }
            "dialog" => {
                s.open_dialog(FIRST, Dialog::SettingsChange);
                s.close_dialog(FIRST);
            }
            "reader" => {
                s.cover_with_reader(FIRST, Dialog::SettingsChange, None);
                s.close_dialog(FIRST);
            }
            "scope" => {
                let scope = s.data.flows.scope.clone();
                alfonso_core::panes::flows::change_scope(
                    &mut s.data.flows,
                    Some("agent_phone_owner".into()),
                );
                alfonso_core::panes::flows::change_scope(&mut s.data.flows, scope);
            }
            _ => {
                crate::menu::Opened::new(
                    "flow-test-anchor".into(),
                    "Test menu",
                    vec![crate::menu::Item::action("Nothing", |_, _| {})],
                )
                .show(s, tx);
                *s.windows.get_mut(FIRST).menu = None;
            }
        });
        let window = rt.state.windows.get(FIRST);
        assert!(window.dialog.is_none() && window.menu.is_none(), "{case}");
        assert_eq!(rt.state.view_of(FIRST).id, page, "{case}");
        answer(&mut rt, 0, confirmed());
        settle(&mut rt, 4);
        assert!(calls.requests().is_empty(), "{case} sent");
        assert_eq!(crate::gate::take_authorized(), [], "{case}");
        assert_eq!(spoken(&mut rt), [], "{case}");
        assert!(asks(&mut rt)[0].closed(), "{case}");
    }
}

// Two arrivals taken in one poll, the first changing what was reviewed and
// the second putting it back, still end the check: the flow's copy, its
// owner, the link, and the connection's epoch.
#[test]
fn a_change_undone_within_one_batch_of_arrivals_ends_the_check() {
    for case in ["flow copy", "owner", "link", "connection"] {
        let folder = Folder::new();
        let calls = Recorded::default();
        let (mut rt, _link) = live_window(&folder, &calls);
        open_check(&mut rt);
        match case {
            "flow copy" => {
                queue(&rt, set_version(2));
                queue(&rt, set_version(1));
            }
            "owner" => {
                queue(&rt, |data| {
                    flows_landed(data, |flows| {
                        for flow in flows.iter_mut().filter(|flow| flow["flow_id"] == FLOW) {
                            flow["owner"] = "agent_phone_other".into();
                        }
                    })
                });
                queue(&rt, |data| flows_landed(data, |_| {}));
            }
            "link" => {
                queue(&rt, |data| data.apply_link_answer(Link::Connecting));
                queue(&rt, |data| {
                    data.apply_link_answer(Link::Connected {
                        modules: 4,
                        ready: 4,
                    })
                });
            }
            _ => {
                queue(&rt, |data| data.sign_ins_transport_epoch = Some(0));
                queue(&rt, |data| data.sign_ins_transport_epoch = Some(8));
            }
        }
        rt.frame(0.);
        assert_eq!(rt.state.data.sign_ins_transport_epoch, Some(8), "{case}");
        assert!(rt.state.data.link.is_connected(), "{case}");
        assert!(
            asks(&mut rt)[0].cancelled(),
            "{case}: the check still waits"
        );
        answer(&mut rt, 0, confirmed());
        settle(&mut rt, 4);
        assert!(calls.requests().is_empty(), "{case} sent");
        assert_eq!(crate::gate::take_authorized(), [], "{case}");
        assert_eq!(spoken(&mut rt), [], "{case}");
    }
}

// A fleet update can change the name in Reaches without replacing the
// flow row. The next update can put it back before the window redraws.
#[test]
fn a_flow_owners_name_changed_and_restored_in_one_poll_ends_only_its_check() {
    use cortexkit_agent_identity::{AgentFleetIdentityReply, Presence};
    const OWNER: &str = "agent_phone_owner";
    const OTHER: &str = "agent_phone_other";
    for changed_owner in [false, true] {
        let folder = Folder::new();
        let calls = Recorded::default();
        let (mut rt, _link) = live_window(&folder, &calls);
        // Give the two owners in the flow samples names through the same
        // identity list the window uses to build its model.
        queue(&rt, |data| {
            let fixture: Value = serde_json::from_str(include_str!(
                "../../../fixtures/agent-identity-reads-v1/fleet-identity.json"
            ))
            .unwrap();
            let mut reply = fixture[0]["reply"]["result"].clone();
            let entry = reply["agents"][2].clone();
            reply["agents"] = json!([(OWNER, "Dana"), (OTHER, "Riley")].map(|(id, name)| {
                let mut row = entry.clone();
                row["agentId"] = json!(id);
                row["displayName"] = json!(name);
                row
            }));
            let reply: AgentFleetIdentityReply = serde_json::from_value(reply).unwrap();
            let Presence::Present(agents) = reply.agents else {
                panic!("expected two identities")
            };
            data.fleet.replace(agents);
        });
        settle(&mut rt, 4);
        assert_eq!(rt.state.data.fleet.name(OWNER), Some("Dana"));
        assert!(top_of(&rt, "Dana, its owner").is_some());
        open_check(&mut rt);
        let id = if changed_owner { OWNER } else { OTHER };
        let name = rt.state.data.fleet.name(id).unwrap().to_owned();
        queue(&rt, move |data| {
            let agent = data.fleet.agents.get_mut(id).unwrap();
            assert_ne!(agent.display_name, "Interim name");
            agent.display_name = "Interim name".into();
        });
        queue(&rt, move |data| {
            let agent = data.fleet.agents.get_mut(id).unwrap();
            assert_eq!(agent.display_name, "Interim name");
            agent.display_name = name;
        });
        rt.frame(0.);
        answer(&mut rt, 0, confirmed());
        settle(&mut rt, 4);
        if changed_owner {
            assert!(
                calls.requests().is_empty(),
                "the old check sent after the owner changed"
            );
            assert_eq!(crate::gate::take_authorized(), []);
            assert!(asks(&mut rt)[0].cancelled());
        } else {
            assert_eq!(calls.requests(), uninstalled());
        }
    }
}

// What doesn't change the reviewed flow leaves the check to finish: the
// same list read again, another flow changing, the keyboard moving to
// another part of the window, and a pick moved away and back between polls.
#[test]
fn a_reread_another_flow_a_focus_move_or_a_pick_put_back_leave_the_check_to_finish() {
    for case in [
        "same list again",
        "another flow changes",
        "focus moves",
        "pick away and back",
    ] {
        let folder = Folder::new();
        let calls = Recorded::default();
        let (mut rt, _link) = live_window(&folder, &calls);
        open_check(&mut rt);
        match case {
            "same list again" => {
                queue(&rt, |data| flows_landed(data, |_| {}));
                queue(&rt, |data| flows_landed(data, |_| {}));
            }
            "another flow changes" => queue(&rt, |data| {
                flows_landed(data, |flows| {
                    for flow in flows
                        .iter_mut()
                        .filter(|flow| flow["flow_id"] == "flow-phone-other")
                    {
                        flow["title"] = "Another title".into();
                        flow["version"] = 7.into();
                    }
                })
            }),
            "focus moves" => {
                let list = pane_id(&rt.state, Component::Flows);
                rt.update(|_, tx| tx.focus(crate::holder::pane_key(list), false));
            }
            _ => rt.update(|s, _| {
                alfonso_core::panes::flows::pick(&mut s.data.flows, "flow-phone-other".into());
                alfonso_core::panes::flows::pick(&mut s.data.flows, FLOW.into());
            }),
        }
        rt.frame(0.);
        assert!(!asks(&mut rt)[0].closed(), "{case} ended the check");
        assert!(answer(&mut rt, 0, confirmed()));
        rt.frame(0.);
        assert_eq!(calls.requests(), uninstalled(), "{case}");
        assert_eq!(
            crate::gate::take_authorized(),
            [alfonso_core::panes::flows::uninstall_operation(FLOW)],
            "{case}"
        );
        assert_eq!(spoken(&mut rt), [], "{case}");
    }
}

// A flow named with a time is worded again when the day turns (“tomorrow”
// becomes the day itself) while its check waits; the name is the same, so
// the check still finishes, with the words it was asked in.
#[test]
fn a_name_worded_for_a_new_day_while_the_check_waits_does_not_end_it() {
    const HOUR: i64 = 3_600_000;
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = checked_window(&folder, &calls);
    let now = rt.state.fleet_model().now;
    change_under(&mut rt, Component::FlowDetails, |s| {
        flows_read(s, |flows| {
            for flow in flows.iter_mut().filter(|flow| flow["flow_id"] == FLOW) {
                flow["name"] = json!({
                    "text": "Remind Alma",
                    "parts": [{"text": "Remind Alma at "}, {"time_ms": now + 36 * HOUR}],
                });
            }
        })
    });
    open_check(&mut rt);
    let (summary, _) = summaries(&mut rt).remove(0);
    let title = summary
        .strip_prefix("Uninstall the automation ")
        .unwrap()
        .to_owned();
    assert!(title.starts_with("Remind Alma at "), "{summary}");
    assert!(top_of(&rt, &title).is_some(), "the details show {title}");
    rt.update(|s, _| {
        // The app's clock and the model's both move a day on.
        let later = now + 24 * HOUR;
        s.test_clock = Some(std::rc::Rc::new(std::cell::Cell::new(later)));
        s.model.now = later;
    });
    settle(&mut rt, 4);
    assert!(
        top_of(&rt, &title).is_none(),
        "the day turned but the details still say {title}"
    );
    assert!(answer(&mut rt, 0, confirmed()));
    rt.frame(0.);
    assert_eq!(calls.requests(), uninstalled());
    assert_eq!(summaries(&mut rt), [(summary, false)]);
    assert_eq!(spoken(&mut rt), []);
}
