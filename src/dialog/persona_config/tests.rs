use alfonso_core::panes::details_dialog::window::Part;
use alfonso_core::panes::persona_config::{self as rules, Item, Tab, workers};
use alfonso_core::wire::Op;
use alfonso_core::wire::agent_configuration::{Hint, HintKind};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::json;

use super::*;
use crate::dialog::details::tests::{Calls, default_reply, element, press, sent, show, text};
use crate::screen_tests::settle;

mod abilities;
mod flow_save;
mod flow_switches;
mod flow_window;
mod flows;
mod in_details;
mod plugin_sign;
mod plugins;
mod save_route;
mod served_by;
mod skills;
mod tabs;

fn hold_configuration(
    rt: &mut Runtime<App>,
    op: alfonso_core::wire::Op,
) -> impl FnOnce(&mut Runtime<App>) + use<> {
    rt.update(|s, _| s.data.agent_dialogs.held_configuration_replies = Some((op, Vec::new())));
    move |rt| {
        rt.update(|s, _| {
            let (_, replies) = s
                .data
                .agent_dialogs
                .held_configuration_replies
                .take()
                .unwrap();
            assert_eq!(replies.len(), 1, "one held reply for {op:?}");
            for reply in replies {
                reply(&mut s.data);
            }
        });
    }
}

/// What the page says when the change is refused because the Fonso is moving.
/// The sample window has read no fleet, so its Fonso has no name here.
const MOVING: &str = "This Fonso is moving to another computer. Try again in a moment.";

/// The details of the sample Alfonso, open, with Prefrontal answering a
/// save with `configure`'s sample reply.
fn window(configure: &'static str) -> (Runtime<App>, String, Calls) {
    let (mut rt, id, calls) = crate::dialog::details::tests::window();
    let seen = calls.clone();
    rt.update(|s, _| {
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            if op != Op::CoreAgentConfigure {
                return default_reply(&seen, op, params);
            }
            seen.borrow_mut().push((op, params));
            let reply = scenes::case(configure)["reply"].clone();
            if reply.get("code").is_some() {
                return Err(subc_client_rs::CallError::Module(
                    serde_json::from_value(reply).expect("a recorded refusal"),
                ));
            }
            Ok(reply.to_string().into_bytes())
        }));
    });
    show(&mut rt, &id);
    (rt, id, calls)
}

/// Draws frames until `done` holds, failing after a second's worth.
fn wait_for(rt: &mut Runtime<App>, what: &str, done: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..60 {
        if done(rt) {
            return;
        }
        settle(rt, 1);
    }
    panic!("waited in vain for {what}");
}

/// Whether what the Alfonso is made of is in sight: on a page of its details,
/// or as the dialog of its own.
fn page_open(rt: &Runtime<App>) -> bool {
    opened(&rt.state, crate::state::FIRST).is_some_and(|page| match page.stand {
        Stand::Dialog => true,
        Stand::Details { shown, .. } => shown,
    })
}

/// Whether the details say that everything of the last Save is saved.
fn page_done(rt: &Runtime<App>) -> bool {
    opened(&rt.state, crate::state::FIRST).is_some_and(Opened::saved)
}

/// Opens the details of the window's Alfonso, unless they are open.
fn open_details(rt: &mut Runtime<App>) {
    if rt.state.windows.first().dialog.is_none() {
        let id = rt.state.windows.first().focus.clone();
        show(rt, &id);
    }
}

/// The control that shows `tab`: in the strip, or in the details' list.
fn control_of(rt: &Runtime<App>, tab: Tab) -> String {
    let page = opened(&rt.state, crate::state::FIRST).expect("the page is open");
    if page.inside() {
        details::window::list_key(Part::of(tab))
    } else {
        tab_key(tab)
    }
}

/// Shows the Tools page of the details and waits for its rows.
fn open_page(rt: &mut Runtime<App>) {
    crate::dialog::details::tests::turn_to(
        rt,
        alfonso_core::panes::details_dialog::window::Part::Tools,
    );
    wait_for(rt, "the page's rows", |rt| {
        page_open(rt) && text(rt, "Code reading")
    });
}

/// The tab the page in the first window shows.
fn shown_tab(rt: &Runtime<App>) -> Tab {
    opened(&rt.state, crate::state::FIRST)
        .expect("the page is open")
        .tab
}

/// Shows the tab `tab` with a press on it, and waits for its panel.
fn show_tab(rt: &mut Runtime<App>, tab: Tab) {
    let control = control_of(rt, tab);
    press(rt, &control);
    wait_for(rt, "the tab's panel", |rt| {
        shown_tab(rt) == tab && crate::screen_tests::rect_of(rt, &list_key(tab)).is_some()
    });
}

/// Brings a control into the viewport of the shown tab's panel.
fn reveal(rt: &mut Runtime<App>, key: &str) {
    use crate::screen_tests::rect_of;
    let list = list_key(shown_tab(rt));
    let [x, y, w, h] = rect_of(rt, &list).expect("the shown tab's panel is drawn");
    let [_, row_y, _, row_h] =
        rect_of(rt, key).unwrap_or_else(|| panic!("the control {key} is drawn"));
    if row_y < y || row_y + row_h > y + h {
        let delta = y + h / 2. - (row_y + row_h / 2.);
        rt.wheel(x + w / 2., y + h / 2., delta);
        settle(rt, 1);
    }
}

fn press_row(rt: &mut Runtime<App>, key: &str) {
    reveal(rt, key);
    press(rt, key);
}

fn shell() -> Item {
    Item::capability("shell.exec/v1")
}

fn note(rt: &Runtime<App>) -> Option<String> {
    element(rt, |e| e.key.as_deref() == Some("persona-config-note")).and_then(|e| e.text)
}

/// The Tools page stands on the read that opening the details made, and
/// going to it asks for nothing more.
#[test]
fn the_tools_page_stands_on_the_one_read_of_the_opening() {
    let (mut rt, id, calls) = window("agent_moving");
    open_page(&mut rt);
    settle(&mut rt, 5);
    assert_eq!(
        sent(&calls, Op::CoreAgentConfiguration),
        [json!({"agentId": id})]
    );
    let name = rt.state.agent(&id).unwrap().name.clone();
    assert_eq!(shown_tab(&rt), Tab::Tools);
    assert!(text(&rt, "15 capabilities"));
    assert!(text(&rt, &rules::tools_about(&name).words));
    press(&mut rt, "persona-config-tools-about-sign");
    let details = rules::tools_about(&name).details;
    wait_for(&mut rt, "the tools explanation", |rt| {
        details.iter().all(|words| text(rt, words))
    });
}

#[test]
fn details_keep_what_was_read_when_reopened_before_a_fresh_answer() {
    let (mut rt, id, calls) = window("agent_moving");
    open_page(&mut rt);
    rt.key(KeyEvent::from(Key::Escape));
    wait_for(&mut rt, "Details to close", |rt| {
        rt.state.windows.first().dialog.is_none()
    });
    let seen = calls.clone();
    rt.update(move |s, _| {
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            if op == Op::CoreAgentConfiguration {
                seen.borrow_mut().push((op, params));
                return Err(subc_client_rs::CallError::NotSent(
                    std::io::Error::other("not ready").into(),
                ));
            }
            default_reply(&seen, op, params)
        }));
    });
    rt.update(|s, tx| crate::dialog::details::open(s, &id, tx));
    settle(&mut rt, 3);
    crate::dialog::details::tests::turn_to(&mut rt, Part::Tools);
    assert!(text(&rt, "Code reading"), "the rows went on return");
    wait_for(&mut rt, "the configuration refresh", |_| {
        sent(&calls, Op::CoreAgentConfiguration).len() == 2
    });
}

/// Checking a row only changes the draft. One press on Save authorizes
/// one send. When Prefrontal refuses because the configured Alfonso is
/// moving to another computer, the draft stays open and the app does not
/// retry on its own. A second press sends the same request and key.
#[test]
fn save_sends_the_batch_once_and_a_retry_keeps_its_key() {
    let (mut rt, id, calls) = window("agent_moving");
    open_page(&mut rt);
    press_row(&mut rt, &control_key(&shell(), "check"));
    wait_for(&mut rt, "one change", |rt| {
        note(rt).as_deref() == Some("1 change")
    });
    assert!(
        sent(&calls, Op::CoreAgentConfigure).is_empty(),
        "checking sends nothing"
    );
    let _ = crate::gate::take_authorized();
    press(&mut rt, SAVE);
    wait_for(&mut rt, "the move refusal's words", |rt| {
        note(rt).as_deref() == Some(MOVING)
    });
    settle(&mut rt, 30);
    let first = sent(&calls, Op::CoreAgentConfigure);
    assert_eq!(
        first.len(),
        1,
        "a refused batch is never sent again by the app"
    );
    assert_eq!(first[0]["agentId"], json!(id));
    assert_eq!(first[0]["expectedRevision"], json!(0));
    assert_eq!(
        first[0]["changes"],
        json!([{"kind": "capability", "id": "shell.exec/v1", "checked": true}])
    );
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1);
    assert_eq!(authorized[0].kind, "agent.configure");
    assert_eq!(authorized[0].target, id);
    assert!(page_open(&rt), "a refusal leaves the page as it was");
    press(&mut rt, SAVE);
    wait_for(&mut rt, "the second press's batch", |_| {
        sent(&calls, Op::CoreAgentConfigure).len() == 2
    });
    let again = sent(&calls, Op::CoreAgentConfigure);
    assert_eq!(
        again[1], again[0],
        "the retry is the same request, key and all"
    );
}

/// A pointer held on Save while the batch changes and then changes back,
/// over separate frames or within one update, does nothing when released:
/// the button it was pressed on was drawn for another batch. A fresh
/// press then sends the batch once, and so does Return on Save while it
/// holds the keyboard.
#[test]
fn a_held_save_across_a_changed_then_restored_batch_does_nothing() {
    let (mut rt, _, calls) = window("agent_moving");
    open_page(&mut rt);
    press_row(&mut rt, &control_key(&shell(), "check"));
    wait_for(&mut rt, "one change", |rt| {
        note(rt).as_deref() == Some("1 change")
    });
    let [x, y, width, height] = crate::screen_tests::rect_of(&rt, SAVE).expect("Save");
    let (x, y) = (x + width / 2., y + height / 2.);
    for frames in [true, false] {
        let _ = crate::gate::take_authorized();
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.update(|s, tx| toggle(s, &shell(), tx));
        if frames {
            settle(&mut rt, 3);
            assert_eq!(note(&rt), None, "the change undone");
        }
        rt.update(|s, tx| toggle(s, &shell(), tx));
        if frames {
            settle(&mut rt, 3);
        }
        rt.pointer_up(x, y);
        settle(&mut rt, 10);
        assert_eq!(note(&rt).as_deref(), Some("1 change"), "restored");
        assert!(
            sent(&calls, Op::CoreAgentConfigure).is_empty(),
            "frames between: {frames}: the held press saved"
        );
        assert!(crate::gate::take_authorized().is_empty());
    }
    press(&mut rt, SAVE);
    wait_for(&mut rt, "the fresh press's batch", |_| {
        sent(&calls, Op::CoreAgentConfigure).len() == 1
    });
    // The move refusal leaves the page open; Return on Save saves again.
    wait_for(&mut rt, "the move refusal's words", |rt| {
        note(rt).as_deref() == Some(MOVING)
    });
    rt.update(|_, tx| crate::ui::focus(tx, SAVE));
    settle(&mut rt, 3);
    rt.key(KeyEvent::from(Key::Enter));
    wait_for(&mut rt, "Return's batch", |_| {
        sent(&calls, Op::CoreAgentConfigure).len() == 2
    });
}

/// Once a batch is accepted the details say so, and the configuration is
/// read again: the change now waits as the next plan.
#[test]
fn an_accepted_save_says_so_and_reads_again() {
    let (mut rt, _, calls) = window("configure");
    open_page(&mut rt);
    press_row(&mut rt, &control_key(&shell(), "check"));
    let reads = sent(&calls, Op::CoreAgentConfiguration).len();
    press(&mut rt, SAVE);
    wait_for(&mut rt, "the bar's word that it is saved", page_done);
    wait_for(&mut rt, "a read after the save", |_| {
        sent(&calls, Op::CoreAgentConfiguration).len() == reads + 1
    });
}

/// From the keyboard: Space checks the row whose check holds the keyboard,
/// and Cmd+Return (Ctrl+Enter elsewhere) saves.
#[test]
fn space_checks_and_the_save_chord_saves() {
    let (mut rt, _, calls) = window("agent_moving");
    open_page(&mut rt);
    let check = control_key(&shell(), "check");
    reveal(&mut rt, &check);
    rt.update(|_, tx| crate::ui::focus(tx, check.clone()));
    settle(&mut rt, 3);
    rt.key(KeyEvent::from(Key::Text(" ".into())));
    wait_for(&mut rt, "the checked row", |rt| {
        note(rt).as_deref() == Some("1 change")
    });
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    wait_for(&mut rt, "the chord's batch", |_| {
        sent(&calls, Op::CoreAgentConfigure).len() == 1
    });
}

/// A mandatory row's check can't be pressed: the persona keeps it on.
#[test]
fn a_mandatory_row_stays_checked() {
    let (mut rt, _, calls) = window("agent_moving");
    open_page(&mut rt);
    let board = control_key(&Item::capability("board/v1"), "check");
    let check = element(&rt, |e| e.key.as_deref() == Some(board.as_str())).unwrap();
    assert_eq!(check.role, "checkbox");
    assert!(
        !check.focusable,
        "Tab passes a check the person can't change"
    );
    press_row(&mut rt, &board);
    assert_eq!(note(&rt), None, "nothing changed");
    assert!(sent(&calls, Op::CoreAgentConfigure).is_empty());
}

/// A window a script drives sends nothing, Save included.
#[test]
fn a_look_only_window_sends_no_save() {
    let (mut rt, _, calls) = window("configure");
    open_page(&mut rt);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press_row(&mut rt, &control_key(&shell(), "check"));
    press(&mut rt, SAVE);
    settle(&mut rt, 10);
    assert!(sent(&calls, Op::CoreAgentConfigure).is_empty());
    assert!(page_open(&rt));
}

/// Each of the watch's hints makes the app read again, whether it names a
/// newer revision or the one already held: the skills can change without a
/// new revision of the configuration.
#[test]
fn a_hint_of_the_held_or_a_newer_revision_reads_again() {
    let (mut rt, id, calls) = window("configure");
    open_page(&mut rt);
    settle(&mut rt, 5);
    let reads = sent(&calls, Op::CoreAgentConfiguration).len();
    let hint = |revision| Hint {
        agent: id.clone(),
        kind: HintKind::Changed,
        revision: Some(revision),
    };
    for (more, revision) in [(1, 0), (2, 1)] {
        let hint = hint(revision);
        rt.update(|s, _| source::hinted(&mut s.data, &hint));
        settle(&mut rt, 5);
        assert_eq!(
            sent(&calls, Op::CoreAgentConfiguration).len(),
            reads + more,
            "one read for the hint of revision {revision}"
        );
    }
}

#[test]
fn always_on_tools_join_a_later_read_without_a_control_or_moving_the_persona_rows() {
    use crate::screen_tests::rect_of;

    let (mut rt, id, calls) = crate::dialog::details::tests::window();
    let seen = calls.clone();
    rt.update(|s, _| {
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            if op != Op::CoreAgentConfiguration {
                return default_reply(&seen, op, params);
            }
            let mut reply = scenes::tools_read();
            if !sent(&seen, op).is_empty() {
                reply["result"]["alwaysOn"] = scenes::always_on_groups();
            }
            seen.borrow_mut().push((op, params));
            Ok(reply.to_string().into_bytes())
        }));
    });
    show(&mut rt, &id);
    open_page(&mut rt);
    let board = Item::capability("prefrontal:board/v1");
    let board_row = control_key(&board, "row");
    let existing = control_key(&Item::capability("code.read/v1"), "row");
    let headings = [
        "persona-config-section-tools",
        "persona-config-section-other-tools",
    ];
    let before = headings.map(|key| rect_of(&rt, key).unwrap());
    let existing_before = rect_of(&rt, &existing).unwrap();
    assert!(rect_of(&rt, &board_row).is_none());

    let hint = Hint {
        agent: id,
        kind: HintKind::Changed,
        revision: Some(0),
    };
    rt.update(|s, _| source::hinted(&mut s.data, &hint));
    wait_for(&mut rt, "the group and its warning", |rt| {
        text(rt, "Always on")
            && text(
                rt,
                "room_wait is missing in this chat for now. If it doesn’t come back by itself, update CortexKit.",
            )
    });
    assert_eq!(rect_of(&rt, &existing), Some(existing_before));
    assert_eq!(rect_of(&rt, headings[0]), Some(before[0]));
    let added = rect_of(&rt, "persona-config-section-always-on").unwrap();
    let after = rect_of(&rt, headings[1]).unwrap();
    assert_eq!(after[0], before[1][0]);
    assert!(before[0][1] < added[1] && added[1] < after[1]);
    let group = element(&rt, |e| e.key.as_deref() == Some(&board_row)).unwrap();
    assert_eq!(group.label.as_deref(), Some("Board, always on"));
    assert!(!group.focusable);
    for kind in ["check", "open", "delivery"] {
        assert!(rect_of(&rt, &control_key(&board, kind)).is_none());
    }
    crate::gate::take_attempted();
    press_row(&mut rt, &board_row);
    assert!(
        !draft_for_test(&rt.state, crate::state::FIRST)
            .unwrap()
            .dirty()
    );
    assert!(crate::gate::take_attempted().is_empty());
    assert!(sent(&calls, Op::CoreAgentConfigure).is_empty());
}

/// Opening a capability lists its single tools; unchecking one is a change.
#[test]
fn an_opened_capability_unchecks_a_single_tool() {
    let (mut rt, _, _) = window("configure");
    open_page(&mut rt);
    let read = Item::capability("code.read/v1");
    press_row(&mut rt, &control_key(&read, "open"));
    wait_for(&mut rt, "the opened tools", |rt| {
        element(rt, |e| {
            e.key.as_deref() == Some(tool_key(&read, "outline").as_str())
        })
        .is_some()
    });
    press_row(&mut rt, &tool_key(&read, "outline"));
    wait_for(&mut rt, "one change", |rt| {
        note(rt).as_deref() == Some("1 change")
    });
    assert!(text(&rt, "Off"));
    assert!(!text(&rt, "unchecked by you"));
}

fn worker_reads(calls: &Calls) -> usize {
    sent(calls, Op::CoreWorkerRoles).len()
}

/// The sample's sidekicks run a role the persona picked.
fn persona_role_shown(rt: &Runtime<App>) -> bool {
    text(rt, "persona-reader 1.0.0") && text(rt, workers::FROM_PERSONA)
}

/// Opening the details reads the worker roles with the Alfonso's id, and
/// their page shows them. Each opening reads them again: they change in the
/// Catalog, which nothing here watches.
#[test]
fn opening_the_details_reads_the_worker_roles() {
    let (mut rt, id, calls) = window("configure");
    show_tab(&mut rt, Tab::Workers);
    wait_for(&mut rt, "the persona's role", persona_role_shown);
    assert_eq!(sent(&calls, Op::CoreWorkerRoles), [json!({"agent_id": id})]);
    assert!(text(&rt, workers::WORKERS));
    assert!(text(&rt, workers::WORKERS_ABOUT));
    rt.update(crate::dialog::close);
    settle(&mut rt, 4);
    show(&mut rt, &id);
    wait_for(&mut rt, "a second read as the details open again", |_| {
        worker_reads(&calls) == 2
    });
}

/// A hint that makes the configuration due reads the worker roles again
/// too, while the page is open.
#[test]
fn a_hint_reads_the_worker_roles_again() {
    let (mut rt, id, calls) = window("configure");
    open_page(&mut rt);
    show_tab(&mut rt, Tab::Workers);
    wait_for(&mut rt, "the persona's role", persona_role_shown);
    assert_eq!(worker_reads(&calls), 1);
    let newer = Hint {
        agent: id.clone(),
        kind: HintKind::Changed,
        revision: Some(1),
    };
    rt.update(|s, _| source::hinted(&mut s.data, &newer));
    wait_for(&mut rt, "the roles read after the hint", |_| {
        worker_reads(&calls) == 2
    });
}

/// An Alfonso that moves to another computer starts its workers there,
/// and this computer's Prefrontal can't answer for it: the open page stops
/// showing what was read here and asks this computer no more. What it is
/// made of is read from that computer, once its link has answered.
#[test]
fn an_alfonso_read_elsewhere_shows_no_worker_roles() {
    const WORKSHOP: &str = "workshop-fingerprint";
    const WORKSHOP_BOX: &str = "0123456789abcdef0123456789abcdef";
    let (mut rt, id, calls) = window("configure");
    open_page(&mut rt);
    show_tab(&mut rt, Tab::Workers);
    wait_for(&mut rt, "the persona's role", persona_role_shown);
    let moved = id.clone();
    let workshop = crate::source::reach::fake::Recorder::new();
    rt.update(move |s, _| {
        s.data.links.stand_in(
            &[(WORKSHOP, WORKSHOP_BOX)],
            [(WORKSHOP.to_owned(), Some(workshop.link()))],
        );
        let place = crate::source::reach::tests::elsewhere(&moved, WORKSHOP_BOX, "Workshop");
        s.data.places.by_agent.insert(moved.clone(), place);
        s.data.decide_for_test(&moved);
    });
    settle(&mut rt, 3);
    assert!(rt.state.data.elsewhere(&id), "the Fonso moved");
    assert!(page_open(&rt), "the page stays open over the moved Fonso");
    wait_for(&mut rt, "rows not read", |rt| {
        !text(rt, "persona-reader 1.0.0") && text(rt, workers::NOT_READ_YET)
    });
    let newer = Hint {
        agent: id.clone(),
        kind: HintKind::Changed,
        revision: Some(1),
    };
    let reads = sent(&calls, Op::CoreAgentConfiguration).len();
    rt.update(|s, _| source::hinted(&mut s.data, &newer));
    wait_for(&mut rt, "the configuration read after the hint", |_| {
        sent(&calls, Op::CoreAgentConfiguration).len() == reads + 1
    });
    settle(&mut rt, 10);
    assert_eq!(
        worker_reads(&calls),
        1,
        "no roles read for a Fonso elsewhere"
    );
}
