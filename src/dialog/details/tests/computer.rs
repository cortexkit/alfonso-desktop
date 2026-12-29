//! The Computer row in a window: choosing a computer, the one start a press
//! sends through the input gate, the move's steps read again at each notice
//! of Entorhinal's location watch, a busy refusal, Stop, a stop that got
//! stuck and its Try again, a move found under way, and the rail's line.

use alfonso_core::panes::details_dialog::computer::{self as rules, Here};

use super::*;
use crate::dialog::details::computer as row;
use crate::dialog::details::scenes::computer as samples;

const HERE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const CUT: &str = "00000000000000000000000000000001";

/// Which recorded case each of Entorhinal's operations answers with now.
struct Answers {
    start: &'static str,
    status: &'static str,
    abort: &'static str,
}

impl Default for Answers {
    fn default() -> Self {
        Self {
            start: "move-accepted",
            status: "status-preparing",
            abort: "abort-accepted",
        }
    }
}

/// A recorded case's reply, its move renamed to the one these tests follow,
/// of the Alfonso `agent`.
fn reply_of(name: &str, agent: &str) -> Result<Vec<u8>, CallError> {
    if name == "participant-refused" {
        // The text is service data, not Markdown, even when it contains markup.
        let mut body: Value =
            serde_json::from_slice(&reply_of("status-participant-refused", agent)?).unwrap();
        body["result"]["detail"]["message"] = json!("A service declined.  **Unchanged** <Notice>");
        return Ok(body.to_string().into_bytes());
    }
    // The different import outcomes reuse the same case names. Pick the
    // recording first, then the status the app follows from either computer.
    let case = match name {
        "diverged-import-local-advanced"
        | "diverged-import-local-advanced-no-ref"
        | "import-participant-failed"
        | "diverged-unknown" => {
            let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join(format!("fixtures/agent-move-v1/{name}.json"));
            let cases: Vec<Value> = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
            cases
                .into_iter()
                .find(|row| row["case"].as_str().unwrap().starts_with("source-status-"))
                .unwrap()
        }
        _ => samples::case(name),
    };
    let mut body: Value = serde_json::from_str(case["reply_bytes"].as_str().unwrap()).unwrap();
    if case["outcome"] == "error" {
        return Err(scenes::refusal(body));
    }
    let result = &mut body["result"];
    let records: Vec<&mut Value> = if result["moves"].is_array() {
        result["moves"].as_array_mut().unwrap().iter_mut().collect()
    } else {
        vec![result]
    };
    for record in records {
        if record["cut_id"].is_string() {
            record["cut_id"] = json!(CUT);
        }
        if record["agent_id"].is_string() {
            record["agent_id"] = json!(agent);
        }
    }
    Ok(body.to_string().into_bytes())
}

/// Entorhinal's list of computers: this one, Computer B, which can take
/// the Alfonso, and one whose memory module can't read it yet.
fn targets(agent: &str) -> Value {
    json!({"result": {"agent_id": agent, "targets": [
        {"box": HERE, "can_take": true, "name": "mac-garden", "reasons": [], "record_written_at": 700},
        {"box": B, "can_take": true, "name": "Computer B", "reasons": [], "record_written_at": 700},
        {"box": "c".repeat(32), "can_take": false, "name": "MacBook Air", "reasons": [
            {"kind": "version_pair_untested", "module": "magic-context", "ref_kind": "agent",
             "writes": "v3", "reads": ["v2"]},
        ], "record_written_at": 700},
    ]}})
}

/// The details window over Clio, held on mac-garden, whose calls to
/// Entorhinal answer as `answers` says.
fn computer_window() -> (Runtime<App>, String, Calls, Rc<RefCell<Answers>>) {
    let (mut rt, id, calls) = window();
    let sent = calls.clone();
    let answers = Rc::new(RefCell::new(Answers::default()));
    let held = answers.clone();
    let agent = id.clone();
    rt.update(|s, _| {
        if let Some(agent) = s.model.agents.iter_mut().find(|agent| agent.id == id) {
            agent.name = "Clio".into();
            agent.place = Some(place("held_here", HERE, None));
        }
        *s.data.this_computer = Some("mac-garden".into());
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            let answers = held.borrow();
            let reply = match op {
                Op::AgentArchiveTargets => Ok(targets(&agent).to_string().into_bytes()),
                Op::AgentMove => reply_of(answers.start, &agent),
                Op::AgentMoveStatus => reply_of(answers.status, &agent),
                Op::AgentMoveAbort => reply_of(answers.abort, &agent),
                Op::AgentMoves => reply_of("moves-preparing", &agent),
                _ => return default_reply(&sent, op, params),
            };
            sent.borrow_mut().push((op, params));
            reply
        }));
    });
    settle(&mut rt, 2);
    (rt, id, calls, answers)
}

fn place(status: &str, holder: &str, moving: Option<&str>) -> alfonso_core::model::Place {
    serde_json::from_value(json!({
        "agent_id": "scene", "status": status, "holder_name": null, "holder_box": holder,
        "archive_id": null, "archived_on": null, "archived_on_name": null, "stale": false,
        "moving": moving.map(|side| json!({"side": side, "peer_name": "Computer B"})),
    }))
    .unwrap()
}

fn set_place(rt: &mut Runtime<App>, id: &str, place: alfonso_core::model::Place) {
    let id = id.to_owned();
    rt.update(move |s, _| {
        if let Some(agent) = s.model.agents.iter_mut().find(|agent| agent.id == id) {
            agent.place = Some(place);
        }
    });
}

fn shows(rt: &Runtime<App>, key: &str) -> bool {
    element(rt, |e| e.key.as_deref() == Some(key)).is_some()
}

fn spoken(rt: &Runtime<App>, key: &str) -> Option<String> {
    element(rt, |e| e.key.as_deref() == Some(key)).and_then(|e| e.label)
}

/// Waits, a few frames at a time and no longer than a limit, until `test`
/// holds.
fn until(rt: &mut Runtime<App>, what: &str, test: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..60 {
        if test(rt) {
            return;
        }
        settle(rt, 1);
    }
    panic!("never saw {what}");
}

/// A second on the window's clock. Two presses of one control that follow at
/// once in the same place are a double click, which the input gate refuses;
/// whether the control has moved between them depends on the system's font.
/// So a press meant as a press of its own is made after this.
fn apart(rt: &mut Runtime<App>) {
    for _ in 0..20 {
        rt.frame(0.05);
    }
}

/// One notice of the location watch, after which `status` answers.
fn notice(rt: &mut Runtime<App>, answers: &Rc<RefCell<Answers>>, status: &'static str) {
    answers.borrow_mut().status = status;
    rt.update(|s, _| s.data.where_notices += 1);
    settle(rt, 2);
}

fn picker_open(rt: &Runtime<App>) -> bool {
    matches!(
        opened(&rt.state, crate::state::FIRST).map(|opened| &opened.page),
        Some(Page::Computer(_))
    )
}

/// Opens the row's choice and waits for the list of computers.
fn open_choice(rt: &mut Runtime<App>, id: &str) {
    show(rt, id);
    assert!(text(rt, "mac-garden"), "the row names this computer");
    assert!(text(
        rt,
        alfonso_core::panes::details_dialog::window::computer_line(true)
    ));
    press(rt, row::MOVE);
    until(rt, "the tiles", |rt| shows(rt, &row::tile_key(1)));
}

/// Starts a move to Computer B and waits until its steps show.
fn start(rt: &mut Runtime<App>, id: &str) {
    open_choice(rt, id);
    press(rt, row::START);
    until(rt, "the move's steps", |rt| {
        shows(rt, "details-computer-step-0")
    });
}

/// Agents and Projects has no name for the computer, and Connected Devices
/// knows it by its other id: the choice, its button and every step of the move
/// name it all the same.
#[test]
fn a_move_names_its_computer_as_connected_devices_does() {
    use crate::source::moved_away::BIRCH;

    let unnamed = |rt: &Runtime<App>| {
        element(rt, |e| {
            let words = [&e.text, &e.label];
            words.into_iter().flatten().any(|words| {
                // The choice's own title says "to another computer".
                words.contains("no name")
                    || words.to_lowercase().contains("another computer")
                        && !(words.starts_with("Move ") && words.ends_with(" to another computer"))
            })
        })
        .is_some()
    };
    let mut rt = window_of((1440., 1050.));
    rt.update(|s, _| samples::named_here(s));
    settle(&mut rt, 5);
    assert!(spoken(&rt, &row::tile_key(0)).is_some_and(|said| said.starts_with("Birch")));
    let button = element(&rt, |e| e.key.as_deref() == Some(row::START)).expect("the start");
    assert!(
        text(&rt, "Move to Birch")
            || button
                .label
                .as_deref()
                .is_some_and(|said| said.contains("Birch")),
        "{:?}",
        button.label
    );
    assert!(!unnamed(&rt));

    for case in [
        "status-preparing",
        "status-published",
        "status-released-unenforced",
    ] {
        let mut rt = window_of((1440., 1050.));
        rt.update(|s, _| {
            samples::named_here(s);
            let id = opened(s, crate::state::SCENE).unwrap().agent().to_owned();
            let mut record = samples::record(case, &id);
            record.peer = Some(BIRCH[0].into());
            record.peer_name = None;
            let dialog = opened_mut(s, crate::state::SCENE).unwrap();
            dialog.change_page(Page::Rows);
            dialog.computer = rules::Follow::showing(record);
        });
        settle(&mut rt, 5);
        let named = element(&rt, |e| {
            e.text
                .as_deref()
                .is_some_and(|words| words.contains("Birch"))
        });
        assert!(named.is_some(), "{case}");
        assert!(!unnamed(&rt), "{case}");
    }
}

#[test]
fn a_move_retry_uses_the_line_below_its_step() {
    for (module, service) in [
        ("entorhinal", "Fonsos and Projects"),
        ("prefrontal", "Agent Coordination"),
    ] {
        for size in [(980., 640.), (1440., 1050.)] {
            let mut rt = window_of(size);
            rt.update(|s, _| {
                scenes::start(s, false, false);
                let id = opened(s, crate::state::SCENE).unwrap().agent().to_owned();
                let mut record = samples::record("status-lease-acquiring", &id);
                record.hold.as_mut().unwrap().module_id = Some(module.into());
                let agent = s.model.agents.iter_mut().find(|a| a.id == id).unwrap();
                agent.name = "EXAMPLE-TEST".into();
                agent.place = Some(place("held_here", HERE, None));
                let dialog = opened_mut(s, crate::state::SCENE).unwrap();
                dialog.original.name = "EXAMPLE-TEST".into();
                dialog.computer = rules::Follow::showing(record);
            });
            settle(&mut rt, 5);
            let rect = |value: &str| {
                element(&rt, |e| e.text.as_deref() == Some(value))
                    .unwrap_or_else(|| panic!("missing {value} at {size:?}"))
                    .rect
            };
            let title = "Pausing EXAMPLE-TEST and gathering what moves";
            let reason = format!("Waiting for {service} to get ready. Trying again…");
            let step = rect(title);
            let wait = rect(&reason);
            let next = rect("Sealing it for the trip");
            eprintln!("{service} {size:?}: step {step:?}, wait {wait:?}, next {next:?}");
            assert!(
                wait[1] >= step[1] + step[3] && (wait[0] - step[0]).abs() < 1.,
                "the retry belongs below the step, aligned with its text"
            );
            assert!(step[3] <= next[3] + 1., "the title fits on one line");
            assert!(next[1] >= wait[1] + wait[3]);
            assert_eq!(
                spoken(&rt, "details-computer-step-0"),
                Some(format!("{title}, waiting, {reason}"))
            );
        }
    }
}

#[test]
fn a_move_refusal_replaces_the_wait_and_discloses_the_exact_message_only_on_request() {
    refusal_detail(
        "status-participant-refused",
        "Agent Coordination couldn’t prepare Clio’s data for the move.",
        "Agent agent_0000000000000042 can't move: no_runner_head_binding.",
    );
    refusal_detail(
        "participant-refused",
        "Agent Coordination couldn’t prepare Clio’s data for the move.",
        "A service declined.  **Unchanged** <Notice>",
    );
}

#[test]
fn the_plugin_refusal_on_either_computer_is_final_and_keeps_the_services_name() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/agent-move-v1/import-participant-failed.json");
    let replies: Vec<Value> = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    for (side, here) in [("source", "Computer A"), ("receiver", "Computer B")] {
        let case = replies
            .iter()
            .find(|r| r["case"] == format!("{side}-status-participant-failed"))
            .unwrap();
        let body = case["reply_bytes"].as_str().unwrap();
        // The service can name a plugin by package ID or by display name.
        // Details must keep the original spelling, not look it up locally.
        for plugin in ["Word Guard", "word-guard"] {
            let bytes = body.replace("Word Guard", plugin).into_bytes();
            let mut record = alfonso_core::wire::agent_move::status_reply(Ok(bytes)).unwrap();
            assert_eq!(record.side, side);
            let message = record.refusal().unwrap().message.unwrap().to_owned();
            assert!(message.contains(plugin));
            let mut rt = window_of((1440., 1050.));
            rt.update(|s, _| {
                scenes::start(s, false, false);
                *s.data.this_computer = Some(here.into());
                let id = opened(s, crate::state::SCENE).unwrap().agent().to_owned();
                record.agent_id = id.clone();
                let agent = s.model.agents.iter_mut().find(|a| a.id == id).unwrap();
                agent.place = Some(place(
                    if side == "source" {
                        "held_here"
                    } else {
                        "held_elsewhere"
                    },
                    HERE,
                    None,
                ));
                let dialog = opened_mut(s, crate::state::SCENE).unwrap();
                dialog.change_page(Page::Rows);
                dialog.computer = rules::Follow::showing(record);
            });
            settle(&mut rt, 5);
            assert!(text(&rt, rules::STOPPED), "{side}");
            assert!(!text(&rt, &message));
            assert!(!shows(&rt, "details-computer-step-0"));
            press(&mut rt, row::REFUSAL);
            assert!(text(&rt, &message), "{side}: {message}");
        }
    }
}

#[test]
fn a_stopped_import_explains_the_missing_messages_or_plugin_in_details() {
    for name in [
        "diverged-import-local-advanced",
        "diverged-import-local-advanced-no-ref",
    ] {
        let reply: Value = serde_json::from_slice(&reply_of(name, "test").unwrap()).unwrap();
        let message = reply["result"]["detail"]["message"].as_str().unwrap();
        assert!(message.contains("messages"));
        refusal_detail(
            name,
            "Runner has newer data for Clio on Computer B.",
            message,
        );
    }
    let name = "import-participant-failed";
    let reply: Value = serde_json::from_slice(&reply_of(name, "test").unwrap()).unwrap();
    let message = reply["result"]["detail"]["message"].as_str().unwrap();
    assert!(message.contains("Word Guard"));
    refusal_detail(
        name,
        "Agent Coordination refused the move to Computer B.",
        message,
    );
    let (mut rt, id, _, answers) = computer_window();
    start(&mut rt, &id);
    notice(&mut rt, &answers, "diverged-unknown");
    until(&mut rt, "unverified, not newer", |rt| {
        text(rt, "Automations couldn’t verify Clio’s data on Computer B.")
    });
    assert!(!shows(&rt, row::REFUSAL));
}

fn refusal_detail(status: &'static str, summary: &str, message: &str) {
    let (mut rt, id, calls, answers) = computer_window();
    answers.borrow_mut().status = "status-lease-acquiring";
    start(&mut rt, &id);
    until(&mut rt, "the temporary wait", |rt| {
        element(rt, |e| {
            e.text.as_deref().is_some_and(|t| {
                t.starts_with("Waiting for ") && t.ends_with("to get ready. Trying again…")
            })
        })
        .is_some()
    });
    notice(&mut rt, &answers, status);
    until(&mut rt, "the final status", |rt| text(rt, rules::STOPPED));
    assert!(
        element(&rt, |e| e
            .text
            .as_deref()
            .is_some_and(|t| t.contains("Trying again…")))
        .is_none()
    );
    assert!(!shows(&rt, "details-computer-step-0"));
    assert!(text(&rt, summary), "{summary}");
    assert!(!text(&rt, message));
    let details = "details-computer-refusal";
    assert_eq!(spoken(&rt, details).as_deref(), Some("Details"));
    rt.update(|_, tx| tx.focus(row::MOVE, true));
    key(&mut rt, Key::Up);
    key(&mut rt, Key::Enter);
    assert!(text(&rt, message));
    press(&mut rt, details);
    assert!(!text(&rt, message));
    assert!(shows(&rt, row::MOVE));
    assert_eq!(sent(&calls, Op::AgentMove).len(), 1);
    assert!(sent(&calls, Op::AgentMoveAbort).is_empty());
}

#[test]
fn a_pick_and_one_press_start_a_move_whose_steps_follow_each_notice_to_its_end() {
    let (mut rt, id, calls, answers) = computer_window();
    open_choice(&mut rt, &id);
    assert!(text(&rt, "Computer B"));
    assert!(text(&rt, rules::CAN_TAKE));
    assert!(text(&rt, "MacBook Air"));
    assert!(
        text(&rt, "Can’t read its memory yet"),
        "greyed with its reason"
    );
    assert!(!shows(&rt, &row::tile_key(2)), "this computer is no tile");
    // ← and → step over the greyed tile; nothing is sent.
    key(&mut rt, Key::Right);
    key(&mut rt, Key::Left);
    assert!(sent(&calls, Op::AgentMove).is_empty());
    assert!(text(&rt, "Move to Computer B"));

    crate::gate::take_authorized();
    press(&mut rt, row::START);
    until(&mut rt, "the move's steps", |rt| {
        shows(rt, "details-computer-step-0")
    });
    let starts = sent(&calls, Op::AgentMove);
    assert_eq!(starts.len(), 1, "one press, one start");
    assert_eq!(starts[0]["agent_id"], json!(id));
    assert_eq!(
        starts[0]["to"],
        json!(B),
        "the member id names the computer"
    );
    assert!(
        starts[0]["request_key"]
            .as_str()
            .is_some_and(|key| !key.is_empty())
    );
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1, "the gate admitted one operation");
    assert!(!picker_open(&rt), "an accepted start closes the choice");
    assert!(text(&rt, "Moving to Computer B"));
    assert!(shows(&rt, row::STOP));

    let here = Here::this().place;
    for (status, at, state) in [
        ("status-exported", 0, "under way"),
        ("status-sealed", 1, "under way"),
        ("status-published", 2, "under way"),
    ] {
        notice(&mut rt, &answers, status);
        let step = format!("details-computer-step-{at}");
        until(&mut rt, status, |rt| {
            spoken(rt, &step).is_some_and(|spoken| spoken.ends_with(state))
        });
        assert!(shows(&rt, row::STOP), "{status}: still stoppable");
    }
    // Computer B takes it over: too late to stop.
    set_place(&mut rt, &id, place("held_elsewhere", B, Some("source")));
    notice(&mut rt, &answers, "status-published");
    until(&mut rt, "the handoff", |rt| {
        spoken(rt, "details-computer-step-3").as_deref()
            == Some("Handing Clio over to Computer B, under way")
    });
    assert!(!shows(&rt, row::STOP));
    assert!(text(
        &rt,
        "It can’t be stopped now: Computer B has started taking it over. It finishes on \
         Computer B."
    ));
    notice(&mut rt, &answers, "status-releasing");
    until(&mut rt, "clearing its copy", |rt| {
        spoken(rt, "details-computer-step-4")
            == Some(format!("Clearing its copy on {here}, under way"))
    });
    notice(&mut rt, &answers, "status-released-unenforced");
    until(&mut rt, "the ending", |rt| text(rt, "Moved to Computer B"));
    assert!(text(&rt, "Clio now lives on Computer B."));
    // The record warns that a module here couldn't lock its old copy. That
    // is for whoever runs the modules, not the person, so the ending shows
    // no notice for it.
    assert!(!text(&rt, &format!("Don’t use Clio on {here}")));
    assert!(!shows(&rt, "details-computer-losses"));
    assert!(
        opened(&rt.state, crate::state::FIRST).is_some(),
        "the dialog stays open on its ending"
    );
    assert_eq!(
        sent(&calls, Op::AgentMove).len(),
        1,
        "nothing is sent again on its own"
    );
    assert_eq!(
        sent(&calls, Op::AgentMoveStatus),
        vec![json!({"cut_id": CUT}); 7],
        "one read after the start, and one at each notice"
    );
    assert!(sent(&calls, Op::AgentMoveAbort).is_empty());
}

/// A computer that isn't connected is picked: its tile says so in the words of
/// Computers, and the line over the button what a move there means. Both follow
/// the connection in their places, before the press and while the move waits. The
/// name is Connected Devices', not the one the list of targets gives it.
#[test]
fn a_computer_that_isnt_connected_is_said_before_the_press_and_while_the_move_waits() {
    const GONE: &str = "Not connected";
    const HEARD: &str = "Last heard from 3 h ago";
    const MEANS: &str = "Test VM isn’t connected. Until it is, Clio can’t answer. You can \
                         stop the move at any time.";
    let (mut rt, id, calls, answers) = computer_window();
    let connection = |rt: &mut Runtime<App>, tunnel: &'static str| {
        rt.update(move |s, _| samples::connection(s, tunnel));
        settle(rt, 3);
    };
    open_choice(&mut rt, &id);
    assert!(text(&rt, rules::CAN_TAKE) && !shows(&rt, row::AWAY));

    connection(&mut rt, "closed:not_running");
    assert!(text(&rt, GONE) && text(&rt, HEARD) && !text(&rt, rules::CAN_TAKE));
    assert_eq!(
        spoken(&rt, &row::tile_key(0)),
        Some(format!("Test VM, {GONE}, {HEARD}"))
    );
    let line = |rt: &Runtime<App>| element(rt, |e| e.key.as_deref() == Some(row::AWAY)).unwrap();
    assert_eq!(line(&rt).text.as_deref(), Some(MEANS));
    assert_eq!(line(&rt).opacity, 1.);
    let places = |rt: &Runtime<App>| {
        let keys = [
            row::tile_key(0),
            row::AWAY.into(),
            row::START.into(),
            row::CANCEL.into(),
        ];
        keys.map(|key| rect_of(rt, &key).unwrap_or_else(|| panic!("no {key}")))
    };
    let before = places(&rt);

    // The computer comes: nothing moves. A state this app doesn't know isn't
    // "not connected".
    for tunnel in ["established", "warming"] {
        connection(&mut rt, tunnel);
        assert!(text(&rt, rules::CAN_TAKE), "{tunnel}");
        assert!(!text(&rt, GONE) && !text(&rt, HEARD), "{tunnel}");
        assert_eq!(line(&rt).opacity, 0., "{tunnel}: still said");
        assert_eq!(places(&rt), before, "{tunnel}: something moved");
    }

    connection(&mut rt, "closed:not_running");
    assert_eq!((line(&rt).opacity, places(&rt)), (1., before));
    answers.borrow_mut().status = "status-published";
    press(&mut rt, row::START);
    let step = |rt: &Runtime<App>| spoken(rt, "details-computer-step-2");
    until(&mut rt, "the wait for the computer", |rt| {
        step(rt).as_deref()
            == Some(
                "Waiting for Test VM, waiting, It isn’t connected, and Clio can’t answer until \
                 it is.",
            )
    });
    assert_eq!(sent(&calls, Op::AgentMove).len(), 1);
    assert!(shows(&rt, row::STOP), "it can be stopped meanwhile");
    connection(&mut rt, "established");
    assert_eq!(
        step(&rt).as_deref(),
        Some("Waiting for Test VM to take it, under way")
    );
}

/// The connections of the paired computers are read for this page only while
/// it says something of them.
#[test]
fn the_connections_are_followed_while_the_choice_or_a_move_shows() {
    use crate::source::computer_reads::Demand;
    let (mut rt, id, _, _) = computer_window();
    let wanted = |rt: &mut Runtime<App>| {
        let mut wanted = false;
        rt.update(|s, _| {
            let source = std::mem::replace(&mut s.model.source, alfonso_core::model::Source::Live);
            wanted = Demand::in_sight(s) == Demand::Names;
            s.model.source = source;
        });
        wanted
    };
    rt.update(|s, _| {
        s.data.approvals.cards.clear();
        crate::pane_alone(s, alfonso_core::views::Component::Quotas);
    });
    show(&mut rt, &id);
    assert!(!wanted(&mut rt), "the row at rest names one computer");
    press(&mut rt, row::MOVE);
    until(&mut rt, "the tiles", |rt| shows(rt, &row::tile_key(1)));
    assert!(wanted(&mut rt));
    press(&mut rt, row::START);
    until(&mut rt, "the move's steps", |rt| {
        shows(rt, "details-computer-step-0")
    });
    assert!(wanted(&mut rt));
}

#[test]
fn a_start_cannot_leave_without_the_gate() {
    let (mut rt, id, calls, _) = computer_window();
    open_choice(&mut rt, &id);
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::just_activated(crate::gate::now(s)));
    press(&mut rt, row::START);
    settle(&mut rt, 3);
    assert!(sent(&calls, Op::AgentMove).is_empty());
}

#[test]
fn a_busy_refusal_keeps_the_choice_and_a_second_press_sends_the_same_key() {
    let (mut rt, id, calls, answers) = computer_window();
    answers.borrow_mut().start = "participant-run-active";
    open_choice(&mut rt, &id);
    press(&mut rt, row::START);
    let busy = "Clio is busy, so it can’t move now: its chat is writing a reply. Try again \
                once it’s idle.";
    until(&mut rt, "the refusal", |rt| text(rt, busy));
    assert!(
        !text(&rt, "agent is not idle"),
        "Entorhinal's own message is never shown"
    );
    assert!(picker_open(&rt), "the choice stays open");
    assert!(shows(&rt, row::CANCEL));
    assert!(shows(&rt, row::START));
    answers.borrow_mut().start = "move-accepted";
    apart(&mut rt);
    press(&mut rt, row::START);
    until(&mut rt, "the move", |rt| !picker_open(rt));
    let starts = sent(&calls, Op::AgentMove);
    assert_eq!(starts.len(), 2);
    assert_eq!(
        starts[0]["request_key"], starts[1]["request_key"],
        "the try again is the same move"
    );
}

#[test]
fn a_stop_cannot_leave_without_the_gate() {
    let (mut rt, id, calls, answers) = computer_window();
    start(&mut rt, &id);
    notice(&mut rt, &answers, "status-exported");
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::just_activated(crate::gate::now(s)));
    press(&mut rt, row::STOP);
    settle(&mut rt, 3);
    assert!(
        sent(&calls, Op::AgentMoveAbort).is_empty(),
        "a stop left while the gate refused its press"
    );
}

#[test]
fn stop_sends_one_abort_and_the_move_ends_stopped() {
    let (mut rt, id, calls, answers) = computer_window();
    start(&mut rt, &id);
    notice(&mut rt, &answers, "status-exported");
    crate::gate::take_authorized();
    press(&mut rt, row::STOP);
    until(&mut rt, "stopping", |rt| text(rt, rules::STOPPING));
    let stops = sent(&calls, Op::AgentMoveAbort);
    assert_eq!(stops.len(), 1);
    assert_eq!(stops[0]["cut_id"], json!(CUT));
    assert_eq!(crate::gate::take_authorized().len(), 1);
    assert!(!shows(&rt, row::STOP), "asked once");
    notice(&mut rt, &answers, "status-aborted");
    until(&mut rt, "the stopped ending", |rt| text(rt, rules::STOPPED));
    let here = Here::this().place;
    assert!(text(
        &rt,
        &format!("Clio stays on {here} and works as before.")
    ));
    assert!(text(
        &rt,
        "You stopped the move before Computer B took it over."
    ));
    assert!(
        shows(&rt, row::MOVE),
        "Move to another computer… shows again"
    );
    assert_eq!(sent(&calls, Op::AgentMoveAbort).len(), 1);
}

#[test]
fn a_stuck_stop_offers_try_again_and_each_press_sends_one_retry() {
    let (mut rt, id, calls, answers) = computer_window();
    start(&mut rt, &id);
    notice(&mut rt, &answers, "status-abort-stuck");
    let here = Here::this().place;
    until(&mut rt, "the stuck stop", |rt| {
        text(
            rt,
            &format!("Stopping the move is stuck, so Clio stays paused on {here}."),
        )
    });
    assert!(text(
        &rt,
        "Runner wouldn’t undo its part. Once it’s fixed, try again."
    ));
    assert!(shows(&rt, row::TRY_AGAIN));
    assert!(!shows(&rt, row::STOP));
    assert!(
        sent(&calls, Op::AgentMoveAbort).is_empty(),
        "nothing on its own"
    );

    answers.borrow_mut().abort = "abort-retry-declined";
    crate::gate::take_authorized();
    press(&mut rt, row::TRY_AGAIN);
    until(&mut rt, "the declined check", |rt| {
        text(
            rt,
            "Verifying it’s you didn’t complete, so nothing changed.",
        )
    });
    assert_eq!(crate::gate::take_authorized().len(), 1);
    answers.borrow_mut().abort = "abort-retry-after-repair";
    apart(&mut rt);
    press(&mut rt, row::TRY_AGAIN);
    settle(&mut rt, 3);
    let retries = sent(&calls, Op::AgentMoveAbort);
    assert_eq!(retries.len(), 2, "one per press");
    assert_eq!(
        retries[0]["request_key"], retries[1]["request_key"],
        "a declined try is sent again under its key"
    );
    notice(&mut rt, &answers, "status-aborted");
    until(&mut rt, "the stopped ending", |rt| text(rt, rules::STOPPED));
    assert!(!shows(&rt, row::TRY_AGAIN));
}

#[test]
fn a_dialog_opened_on_a_move_under_way_follows_it_and_the_rail_names_where_it_goes() {
    let (mut rt, id, calls, answers) = computer_window();
    answers.borrow_mut().status = "status-sealed";
    set_place(&mut rt, &id, place("held_here", HERE, Some("source")));
    settle(&mut rt, 2);
    assert_eq!(
        rt.state
            .model
            .agents
            .iter()
            .find(|agent| agent.id == id)
            .and_then(|agent| rules::rail_line(agent.place.as_ref())),
        Some("Moving to Computer B".into())
    );
    assert!(text(&rt, "Moving to Computer B"), "the rail's line");
    show(&mut rt, &id);
    until(&mut rt, "the move found", |rt| {
        spoken(rt, "details-computer-step-0").is_some_and(|spoken| spoken.ends_with("under way"))
    });
    assert_eq!(sent(&calls, Op::AgentMoves).len(), 1);
    notice(&mut rt, &answers, "status-sealed");
    until(&mut rt, "sealing", |rt| {
        spoken(rt, "details-computer-step-1").is_some_and(|spoken| spoken.ends_with("under way"))
    });
    assert!(sent(&calls, Op::AgentMove).is_empty());
}
