use std::path::PathBuf;

use alfonso_core::gate::Gate;
use alfonso_core::wire::Op;
use alfonso_core::wire::archive::{CHUNK_BYTES, Stage, Status};
use rune::{Key, Runtime};
use serde_json::{Value, json};

use super::*;
use crate::dialog::agent_scenes::value;
use crate::dialog::details::{scenes, tests as details};
use crate::screen_tests::{rect_of, settle};

const EMPTY_WORK: &str = include_str!("../../../../fixtures/agent-open-work-v1/empty.json");
const WORK: &str = include_str!("../../../../fixtures/agent-open-work-v1/all-kinds.json");
const TICKET: &str = include_str!("../../../../fixtures/engram-archive-v1/ticket-archive.json");
const CHUNK: &str = include_str!("../../../../fixtures/engram-archive-v1/read-chunk.json");
const ARCHIVED: &str =
    include_str!("../../../../fixtures/agent-sessions-v1/where-many-archived.json");

fn starting_status(fixture: &str, check: impl Fn(&Stage) -> bool) -> Status {
    scenes::archive_statuses(fixture)
        .into_iter()
        .find(|status| check(&status.state))
        .unwrap()
}

fn fixture_reply(fixture: &str) -> Value {
    value(fixture)["reply"].clone()
}

fn window(
    password: bool,
    work: &'static str,
    status: Status,
    extra: impl FnMut(Op, &Value) -> Option<Value> + 'static,
) -> (Runtime<App>, String, details::Calls) {
    let (rt, id, calls) = details::window();
    recorded(rt, id, calls, password, work, status, extra)
}

fn recorded(
    mut rt: Runtime<App>,
    id: String,
    calls: details::Calls,
    password: bool,
    work: &'static str,
    mut status: Status,
    mut extra: impl FnMut(Op, &Value) -> Option<Value> + 'static,
) -> (Runtime<App>, String, details::Calls) {
    let agent = id.clone();
    let sent = calls.clone();
    status.agent_id = agent.clone();
    let prepared = value(scenes::ROUNDTRIP);
    let mut starting = prepared[0]["reply"].clone();
    starting["result"]["cut_id"] = json!(status.cut_id);
    let status_reply = value(if matches!(status.state, Stage::WaitingForTurn(_)) {
        scenes::ADMISSION
    } else {
        scenes::ROUNDTRIP
    });
    let mut status_reply = status_reply.as_array().unwrap().iter()
        .find(|row| row["op"] == "agent.archive_status" && row["reply"]["result"]["cut_id"] == status.cut_id && matches!(wire::body::<Status>(row["reply"].to_string().as_bytes()), Ok(decoded) if decoded.state == status.state))
        .unwrap()["reply"].clone();
    status_reply["result"]["agent_id"] = json!(agent);
    rt.update(|s, _| {
        *s.data.this_computer = Some("mac-garden".into());
        s.data.agent_dialogs.calls = Some(Box::new(move |op, mut params| {
            if op == Op::ArchiveTicket {
                params["password"] = json!("[not recorded]");
            }
            let response = extra(op, &params).or_else(|| {
                Some(match op {
                    Op::CoreAgentOpenWork => fixture_reply(work),
                    Op::AgentArchiveTargets => json!({"result":{"agent_id":agent,"targets":[]}}),
                    Op::ArchiveList => fixture_reply(if password {
                        scenes::PASSWORD_LIST
                    } else {
                        scenes::ACCOUNT_LIST
                    }),
                    Op::ArchiveTicket => fixture_reply(TICKET),
                    Op::AgentArchive => starting.clone(),
                    Op::AgentArchiveStatus => status_reply.clone(),
                    Op::OccipitalStop => json!({"result":{"state":"stopped"}}),
                    Op::AgentWhereMany => {
                        let mut reply = value(ARCHIVED)[0]["reply"].clone();
                        reply["result"]["agents"][0]["agent_id"] = json!(agent);
                        reply
                    }
                    _ => return None,
                })
            });
            if let Some(response) = response {
                sent.borrow_mut().push((op, params));
                Ok(response.to_string().into_bytes())
            } else {
                details::default_reply(&sent, op, params)
            }
        }));
    });
    (rt, id, calls)
}

fn freezing() -> Status {
    starting_status(scenes::ROUNDTRIP, |stage| *stage == Stage::Freezing)
}
fn waiting() -> Status {
    starting_status(scenes::ADMISSION, |stage| {
        matches!(stage, Stage::WaitingForTurn(_))
    })
}

fn open_form(rt: &mut Runtime<App>, id: &str) {
    details::show(rt, id);
    details::press(rt, ROW);
}

fn type_word(rt: &mut Runtime<App>, field: &str, word: &str) {
    details::press(rt, field);
    details::key(rt, Key::Text(word.into()));
}

#[test]
fn an_unread_archive_status_cannot_be_mistaken_for_a_lost_start() {
    let (mut rt, id, calls) = window(false, EMPTY_WORK, freezing(), |op, _| {
        (op == Op::AgentArchiveTargets)
            .then(|| json!({"result":{"agent_id":"another", "targets":[]}}))
    });
    open_form(&mut rt, &id);
    settle(&mut rt, 4);
    assert!(
        crate::screen_tests::top_of(
            &rt,
            "Alfonso couldn’t check whether an archive is in progress."
        )
        .is_some()
    );
    details::press(&mut rt, START);
    assert!(details::sent(&calls, Op::AgentArchive).is_empty());
    assert!(details::sent(&calls, Op::AgentArchiveCancel).is_empty());
}

#[test]
fn reopening_archive_follows_the_existing_operation_without_starting_again() {
    let rows = value(include_str!(
        "../../../../fixtures/agent-archive-v1.5/admission.json"
    ));
    let cut = rows[22]["reply"]["result"]["open_archive"]["cut_id"].clone();
    let (rt, id, calls) = details::window();
    let mut targets = rows[22]["reply"].clone();
    targets["result"]["agent_id"] = json!(id);
    let mut status = rows[20]["reply"].clone();
    status["result"]["agent_id"] = json!(id);
    let (mut rt, id, calls) =
        recorded(
            rt,
            id,
            calls,
            true,
            EMPTY_WORK,
            waiting(),
            move |op, _| match op {
                Op::AgentArchiveTargets => Some(targets.clone()),
                Op::AgentArchiveStatus => Some(status.clone()),
                Op::AgentArchiveCancel => Some(rows[30]["reply"].clone()),
                _ => None,
            },
        );
    open_form(&mut rt, &id);
    settle(&mut rt, 4);
    assert_eq!(
        details::sent(&calls, Op::AgentArchiveStatus),
        [json!({"cut_id":cut})]
    );
    assert!(details::sent(&calls, Op::AgentArchive).is_empty());
    assert!(details::sent(&calls, Op::AgentArchiveCancel).is_empty());
    assert!(rect_of(&rt, PASSWORD).is_none());
    assert!(rect_of(&rt, START).is_none());
    details::press(&mut rt, CANCEL);
    let cancels = details::sent(&calls, Op::AgentArchiveCancel);
    assert_eq!(cancels.len(), 1);
    assert_eq!(cancels[0]["cut_id"], cut);
    assert!(rect_of(&rt, CANCEL).is_none());
}

#[test]
fn archive_setup_offer_keeps_both_password_fields_without_restarting() {
    use crate::dialog::setup::operator_prompt_scenes as setup;
    const OFFER: &str = "details-archive-setup-operator-prompt";
    for reason in ["setup_required", "timeout"] {
        let (mut rt, id, calls) =
            window(true, EMPTY_WORK, freezing(), move |op, _| {
                (op == Op::AgentArchive).then(|| json!({
                "code": "operator_presence_unavailable", "message": "Verification unavailable",
                "detail": {"reason": reason}
            }))
            });
        rt.update(|s, _| setup::service_setup_required(s));
        open_form(&mut rt, &id);
        type_word(&mut rt, PASSWORD, "used-once");
        type_word(&mut rt, AGAIN, "used-once");
        details::press(&mut rt, START);
        setup::wait_for(&mut rt, |rt| {
            matches!(
                rt.state.data.archives.get(&id).map(|entry| &entry.state),
                Some(State::Rejected(_))
            )
        });
        if reason == "timeout" {
            assert!(rect_of(&rt, OFFER).is_none());
        } else {
            let (_, form) = visible(&rt.state, crate::state::FIRST).unwrap();
            assert!(form.password.text.is_empty() && form.again.text.is_empty());
            type_word(&mut rt, PASSWORD, "still-typed");
            type_word(&mut rt, AGAIN, "still-typed");
            setup::visit_sheet(&mut rt, OFFER);
            let (_, form) = visible(&rt.state, crate::state::FIRST).unwrap();
            assert_eq!(form.password.text, "still-typed");
            assert_eq!(form.again.text, "still-typed");
            rt.update(|s, _| setup::service_ready(s));
            setup::wait_for(&mut rt, |rt| rt.state.data.archives.get(&id).is_none());
            assert!(rect_of(&rt, OFFER).is_none());
            let (_, form) = visible(&rt.state, crate::state::FIRST).unwrap();
            assert_eq!(form.password.text, "still-typed");
            assert_eq!(form.again.text, "still-typed");
            assert!(rect_of(&rt, START).is_some());
        }
        assert_eq!(details::sent(&calls, Op::AgentArchive).len(), 1);
    }
}

#[test]
fn details_archive_row_opens_the_step_and_groups_open_work() {
    let (mut rt, id, calls) = window(false, WORK, freezing(), |_, _| None);
    open_form(&mut rt, &id);
    assert!(details::text(
        &rt,
        &rules::archive_title(&rt.state.agent(&id).unwrap().name)
    ));
    assert!(details::text(&rt, rules::FINISH_FIRST));
    assert!(details::text(&rt, "1 campaign is running"));
    assert!(details::text(&rt, "1 piece of delegated work is running"));
    assert!(!details::text(&rt, "Update the parser"));
    details::press(&mut rt, START);
    assert!(details::sent(&calls, Op::AgentArchive).is_empty());
    assert!(
        crate::gate::take_attempted()
            .iter()
            .all(|op| *op != wire::archive_operation(&id))
    );
}

#[test]
fn details_archive_rereads_work_after_a_start_refusal() {
    let mut reads = 0;
    let (mut rt, id, calls) = window(false, EMPTY_WORK, freezing(), move |op, _| match op {
        Op::AgentArchive => Some(
            value(scenes::ADMISSION)
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["reply"]["code"] == "delegated_work_open")
                .unwrap()["reply"]
                .clone(),
        ),
        Op::CoreAgentOpenWork => {
            reads += 1;
            (reads == 2).then(|| fixture_reply(WORK))
        }
        _ => None,
    });
    open_form(&mut rt, &id);
    details::press(&mut rt, START);
    assert_eq!(details::sent(&calls, Op::CoreAgentOpenWork).len(), 2);
    assert!(details::text(&rt, rules::FINISH_FIRST));
    assert!(details::text(&rt, "1 campaign is running"));
    details::press(&mut rt, START);
    assert_eq!(details::sent(&calls, Op::AgentArchive).len(), 1);
}

#[test]
fn details_archive_matching_password_sends_one_ticket_then_one_start() {
    let (mut rt, id, calls) = window(true, EMPTY_WORK, freezing(), |_, _| None);
    rt.update(|s, _| s.data.archives.2 = Some(Vec::new()));
    open_form(&mut rt, &id);
    type_word(&mut rt, PASSWORD, "matching-example");
    type_word(&mut rt, AGAIN, "different");
    details::press(&mut rt, START);
    assert!(details::sent(&calls, Op::ArchiveTicket).is_empty());
    assert!(details::sent(&calls, Op::AgentArchive).is_empty());
    rt.update(|s, _| {
        form_mut(s, crate::state::FIRST).unwrap().again = TextEdit::default().secure()
    });
    type_word(&mut rt, AGAIN, "matching-example");
    details::press(&mut rt, START);
    details::press(&mut rt, START);
    let writes: Vec<_> = calls
        .borrow()
        .iter()
        .filter_map(|(op, _)| matches!(op, Op::ArchiveTicket | Op::AgentArchive).then_some(*op))
        .collect();
    assert_eq!(writes, [Op::ArchiveTicket, Op::AgentArchive]);
    assert_eq!(
        details::sent(&calls, Op::AgentArchive)[0]["protection"]["ticket"],
        fixture_reply(TICKET)["result"]["ticket"]
    );
    assert_eq!(
        crate::gate::take_authorized(),
        [wire::archive_operation(&id)]
    );
    rt.update(|s, _| source::release_starts(&mut s.data));
    settle(&mut rt, 4);
    assert!(accepted(&rt.state, &id).is_some());
}

/// A computer in no account has no name of its own. The archive starts all
/// the same, and its words call the computer "this computer".
#[test]
fn details_archive_starts_on_a_computer_without_a_name() {
    let (mut rt, id, calls) = window(true, EMPTY_WORK, freezing(), |_, _| None);
    let named = id.clone();
    rt.update(move |s, _| {
        *s.data.this_computer = None;
        s.data.archives.2 = Some(Vec::new());
        for agent in s.model.agents.iter_mut().filter(|agent| agent.id == named) {
            if let Some(place) = agent.place.as_mut() {
                place.holder_name = None;
            }
        }
    });
    open_form(&mut rt, &id);
    type_word(&mut rt, PASSWORD, "matching-example");
    type_word(&mut rt, AGAIN, "matching-example");
    details::press(&mut rt, START);
    assert_eq!(details::sent(&calls, Op::AgentArchive).len(), 1);
    rt.update(|s, _| source::release_starts(&mut s.data));
    settle(&mut rt, 4);
    let kept = rt
        .state
        .data
        .archives
        .get(&id)
        .expect("the archive is under way");
    assert_eq!(kept.computer, "this computer");
}

fn start_waiting() -> (Runtime<App>, String, details::Calls) {
    let (mut rt, id, calls) = window(false, EMPTY_WORK, waiting(), |_, _| None);
    open_form(&mut rt, &id);
    details::press(&mut rt, START);
    assert!(details::text(&rt, "Finishing its current turn"));
    assert!(rect_of(&rt, STOP).is_some());
    (rt, id, calls)
}

fn hold_stop(rt: &mut Runtime<App>) -> (f32, f32) {
    let [x, y, w, h] = rect_of(rt, STOP).unwrap();
    let at = (x + w / 2., y + h / 2.);
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    rt.frame(0.);
    at
}

fn step_to_freezing(rt: &mut Runtime<App>, id: &str) {
    let mut next = freezing();
    next.agent_id = id.to_owned();
    next.cut_id = waiting().cut_id;
    let cut = next.cut_id.clone();
    rt.update(|s, _| source::frame(&mut s.data, id, &cut, next));
}

#[test]
fn archive_format_requires_an_update_instead_of_an_immediate_retry() {
    let (mut rt, id, calls) = start_waiting();
    step_to_freezing(&mut rt, &id);
    let cut = waiting().cut_id;
    let next: Status = wire::body(&serde_json::to_vec(&json!({"result": {
        "cut_id":cut,"agent_id":id,"state":{"kind":"failed","step":"freezing",
        "code":"archive_format_unconfirmed","detail":{"module_id":"prefrontal","ref_kind":"agent"}}
    }})).unwrap()).unwrap();
    rt.update(|s, _| source::frame(&mut s.data, &id, &cut, next));
    settle(&mut rt, 4);
    let name = &rt.state.agent(&id).unwrap().name;
    assert!(details::text(
        &rt,
        &format!(
            "Stopping {name}: Agent Coordination couldn’t confirm the archive format. Check for updates before trying again."
        )
    ));
    assert!(rect_of(&rt, START).is_none());
    assert!(rect_of(&rt, CANCEL).is_none());
    assert_eq!(details::sent(&calls, Op::AgentArchive).len(), 1);
}

#[test]
fn details_archive_stop_uses_one_held_stop_of_the_reported_turn() {
    let (mut rt, _, calls) = start_waiting();
    let at = hold_stop(&mut rt);
    // Stop's hold is a second and a half.
    rt.frame(1.45);
    assert!(details::sent(&calls, Op::OccipitalStop).is_empty());
    for _ in 0..6 {
        rt.frame(0.05);
    }
    rt.pointer_up(at.0, at.1);
    settle(&mut rt, 3);
    let stops = details::sent(&calls, Op::OccipitalStop);
    assert_eq!(stops.len(), 1);
    assert_eq!(stops[0]["runId"], "run-one");
    assert_eq!(stops[0]["session"], "session-1");
    assert_eq!(stops[0]["harness"], "host");
}

#[test]
fn details_archive_a_new_status_frame_disarms_stop_and_survives_reopening() {
    let (mut rt, id, calls) = start_waiting();
    let at = hold_stop(&mut rt);
    rt.frame(1.45);
    step_to_freezing(&mut rt, &id);
    rt.frame(0.3);
    rt.pointer_up(at.0, at.1);
    settle(&mut rt, 3);
    assert!(details::sent(&calls, Op::OccipitalStop).is_empty());

    details::key(&mut rt, Key::Escape);
    assert!(opened(&rt.state, crate::state::FIRST).is_none());
    let mut next = starting_status(scenes::ROUNDTRIP, |stage| *stage == Stage::Writing);
    next.agent_id = id.clone();
    next.cut_id = waiting().cut_id;
    let cut = next.cut_id.clone();
    rt.update(|s, _| source::frame(&mut s.data, &id, &cut, next));
    details::show(&mut rt, &id);
    assert!(details::text(&rt, "Writing the file"));
    assert!(rect_of(&rt, STOP).is_none());
}

struct Config(PathBuf);

impl Config {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "alfonso-archive-test-{}",
            alfonso_core::wire::outbox::new_id()
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Config {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn details_archive_password_is_absent_from_drafts_views_logs_and_debug() {
    const SECRET: &str = "fixture-exclusive-archive-secret";
    let config = Config::new();
    let path = config.0.clone();
    let options = crate::state::Options {
        sample: true,
        ..Default::default()
    };
    let _ = crate::state::OPTIONS.set(options.clone());
    let mut rt = crate::app()
        .init(move || App::with_config(options.clone(), Some(&path), false))
        .headless_runtime((1400., 1000.), rune::Env::new(false, 1.));
    rt.frame(0.);
    let mut id = String::new();
    rt.update(|s, _| {
        id = crate::dialog::agent_scenes::agent(s, true);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.drafts
            .set_text("ordinary-test-draft", "ordinary test draft".into());
    });
    let (mut rt, id, _) = recorded(
        rt,
        id,
        details::Calls::default(),
        true,
        EMPTY_WORK,
        freezing(),
        |_, _| None,
    );
    let lines = alfonso_core::log::capture(|| {
        open_form(&mut rt, &id);
        type_word(&mut rt, PASSWORD, SECRET);
        type_word(&mut rt, AGAIN, SECRET);
        let form = visible(&rt.state, crate::state::FIRST).unwrap().1;
        assert_eq!(form.password.text, SECRET);
        assert!(
            !format!("{form:?}").contains(SECRET),
            "Debug exposed the archive password"
        );
        assert!(
            !rt.elements()
                .iter()
                .any(|e| e.text.as_deref().is_some_and(|text| text.contains(SECRET))),
            "the password was exposed in the element tree"
        );
        details::press(&mut rt, START);
        rt.update(|s, _| s.drafts.flush_pending(false));
    });
    assert!(
        !lines.iter().any(|line| line.contains(SECRET)),
        "the log contains the archive password"
    );
    let drafts = std::fs::read_to_string(config.0.join("drafts.json")).unwrap();
    assert!(
        drafts.contains("ordinary test draft"),
        "the drafts file must have been written"
    );
    assert!(
        !drafts.contains(SECRET),
        "the drafts file contains the archive password"
    );
    for file in std::fs::read_dir(&config.0).unwrap().flatten() {
        if let Ok(bytes) = std::fs::read(file.path()) {
            assert!(
                !String::from_utf8_lossy(&bytes).contains(SECRET),
                "a saved app file contains the archive password"
            );
        }
    }
}

#[test]
fn archive_kept_chat_copy_remains_when_receipt_reopens() {
    let done = starting_status(scenes::ROUNDTRIP, |stage| *stage == Stage::Done);
    let (rt, id, calls) = details::window();
    let rows = value(include_str!(
        "../../../../fixtures/agent-archive-v1/kept-chat-copy.json"
    ));
    let mut reply = rows[1]["reply"].clone();
    reply["result"]["cut_id"] = json!(done.cut_id);
    reply["result"]["agent_id"] = json!(id);
    let (mut rt, id, calls) = recorded(rt, id, calls, false, EMPTY_WORK, done, move |op, _| {
        (op == Op::AgentArchiveStatus).then(|| reply.clone())
    });
    open_form(&mut rt, &id);
    details::press(&mut rt, START);
    let wait_for_line = |rt: &mut Runtime<App>| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            rt.frame(1. / 60.);
            if rect_of(rt, "details-archive-kept-copy").is_some() {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "kept-copy line did not appear"
            );
        }
    };
    wait_for_line(&mut rt);
    details::press(&mut rt, "details-archive-close");
    rt.update(|s, _| {
        let agent = s
            .model
            .agents
            .iter_mut()
            .find(|agent| agent.id == id)
            .unwrap();
        agent.place = Some(
            serde_json::from_value(json!({
                "agent_id": id, "status": "archived", "stale": false,
            }))
            .unwrap(),
        );
    });
    details::show(&mut rt, &id);
    wait_for_line(&mut rt);
    assert_eq!(details::sent(&calls, Op::AgentArchive).len(), 1);
}

#[test]
fn a_returned_fonso_opens_details_instead_of_the_previous_archive_receipt() {
    let done = starting_status(scenes::ROUNDTRIP, |stage| *stage == Stage::Done);
    let (mut rt, id, calls) = window(false, EMPTY_WORK, done, |_, _| None);
    open_form(&mut rt, &id);
    details::press(&mut rt, START);
    settle(&mut rt, 5);
    assert!(
        rect_of(&rt, SAVE).is_some(),
        "the original receipt offers a copy"
    );
    details::press(&mut rt, "details-archive-close");
    assert!(opened(&rt.state, crate::state::FIRST).is_none());

    // Another computer can bring the same Fonso back without a local Restore dialog.
    let place = |status: &str| {
        serde_json::from_value(json!({
            "agent_id": id, "status": status, "stale": false,
        }))
        .unwrap()
    };
    let set = |rt: &mut Runtime<App>, status: &str| {
        rt.update(|s, _| {
            let agent = s
                .model
                .agents
                .iter_mut()
                .find(|agent| agent.id == id)
                .unwrap();
            agent.place = Some(place(status));
        });
    };
    set(&mut rt, "archived");
    details::show(&mut rt, &id);
    assert!(rect_of(&rt, SAVE).is_some(), "still archived");
    details::press(&mut rt, "details-archive-close");
    set(&mut rt, "held_here");
    details::show(&mut rt, &id);
    assert!(
        visible(&rt.state, crate::state::FIRST).is_none(),
        "Details reopened a finished archive"
    );
    assert!(rect_of(&rt, ROW).is_some());
    details::press(&mut rt, ROW);
    assert!(
        rect_of(&rt, START).is_some(),
        "a new archive needs a new review"
    );
    assert!(rect_of(&rt, SAVE).is_none());
    assert_eq!(details::sent(&calls, Op::AgentArchive).len(), 1);
    assert!(details::sent(&calls, Op::AgentArchiveCancel).is_empty());
}

#[test]
fn details_archive_save_copy_only_publishes_after_digest_matches() {
    const DIGEST: &str = "f5e25b6b994188fdb721357d459785dc479934edfd40f95658a45ab2ce2d8027";
    for valid in [false, true] {
        let config = Config::new();
        let path = config.0.join("chosen archive");
        std::fs::write(&path, b"keep the original").unwrap();
        let check = path.clone();
        let done = starting_status(scenes::ROUNDTRIP, |stage| *stage == Stage::Done);
        let (mut rt, id, calls) = window(false, EMPTY_WORK, done, move |op, params| {
            if op != Op::ArchiveRead {
                return None;
            }
            assert_eq!(
                std::fs::read(&check).unwrap(),
                b"keep the original",
                "published before the reads ended"
            );
            let offset = params["offset"].as_u64().unwrap() as usize;
            let mut reply = fixture_reply(CHUNK);
            reply["result"]["sha256"] = json!(DIGEST);
            reply["result"]["totalSize"] = json!(CHUNK_BYTES + 3);
            reply["result"]["bytes"] = match offset {
                0 => json!(hex::encode(vec![b'a'; CHUNK_BYTES])),
                CHUNK_BYTES => json!(if valid { "616161" } else { "616162" }),
                _ => panic!("unexpected offset {offset}"),
            };
            Some(reply)
        });
        open_form(&mut rt, &id);
        details::press(&mut rt, START);
        settle(&mut rt, 5);
        details::press(&mut rt, SAVE);
        rt.resolve_file_dialog(Some(path.clone())).unwrap();
        settle(&mut rt, 6);
        let ranges = details::sent(&calls, Op::ArchiveRead);
        assert_eq!(
            ranges
                .iter()
                .map(|p| p["offset"].as_u64().unwrap())
                .collect::<Vec<_>>(),
            [0, CHUNK_BYTES as u64]
        );
        assert!(ranges.iter().all(|p| p["length"] == CHUNK_BYTES));
        if valid {
            assert_eq!(std::fs::read(&path).unwrap(), vec![b'a'; CHUNK_BYTES + 3]);
            assert!(details::text(
                &rt,
                &rules::copy_saved_to(&path.display().to_string())
            ));
        } else {
            assert!(
                std::fs::read(&path).unwrap() == b"keep the original",
                "a wrong digest must leave the chosen path unchanged"
            );
            assert!(details::text(&rt, rules::COPY_FAILED));
        }
        assert_eq!(std::fs::read_dir(&config.0).unwrap().count(), 1);
    }
}
