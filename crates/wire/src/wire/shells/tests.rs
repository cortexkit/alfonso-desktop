use serde_json::json;

use super::*;
use crate::wire::{Reach, decode, request};

fn bytes(v: &Value) -> Vec<u8> {
    serde_json::to_vec(v).unwrap()
}

fn watch_sample(sample: &str) -> Vec<WatchFrame> {
    let value: Value = serde_json::from_str(sample).unwrap();
    value["reply"]
        .as_array()
        .unwrap()
        .iter()
        .map(|frame| watch_frame(&bytes(frame)).unwrap())
        .collect()
}

fn output_sample(sample: &str) -> Vec<(Value, Vec<OutputFrame>)> {
    let value: Value = serde_json::from_str(sample).unwrap();
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|record| {
            (
                record["request"].clone(),
                record["reply"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|frame| output_frame(&bytes(frame)).unwrap())
                    .collect(),
            )
        })
        .collect()
}

const RUNNING_WATCH: &str =
    include_str!("../../../../../fixtures/shells-v1-samples-3/running-watch.json");
const RUNNING_OUTPUT: &str =
    include_str!("../../../../../fixtures/shells-v1-samples-3/running-output.json");
const WATCH: &str = include_str!("../../../../../fixtures/shells-v1-samples-3/watch.json");
const OUTPUT: &str = include_str!("../../../../../fixtures/shells-v1-samples-3/output.json");
const LIST: &str = include_str!("../../../../../fixtures/shells-v1-samples-3/list.json");
const ERRORS: &str = include_str!("../../../../../fixtures/shells-v1-samples-3/errors.json");

fn select_call(call_id: &str) -> Selection {
    Selection::new(Target::Call {
        session: "session-alf".into(),
        message: "message-alf".into(),
        call_id: call_id.into(),
    })
}

/// An OpenCode chat names a call by its tool call id, while the shell
/// module's (AFT's) row keeps the key the harness runner (Thalamus) sent,
/// `<message id>/<tool call id>`, as for this real call:
/// before both forms matched, a running command's output never showed.
#[test]
fn a_message_qualified_call_key_matches_only_its_own_message() {
    let mut row = watch_sample(RUNNING_WATCH)
        .into_iter()
        .find_map(|frame| match frame {
            WatchFrame::Resync { rows, .. } => rows.into_iter().next(),
            _ => None,
        })
        .unwrap();
    row.session = Some("ses_Example000000000000000001".into());
    row.call_id = Some("msg_Example000000000000000001/toolu_Example00000000000000001".into());
    let session = "ses_Example000000000000000001";
    let message = "msg_Example000000000000000001";
    assert!(row.matches(session, message, "toolu_Example00000000000000001"));
    assert!(row.matches(
        session,
        message,
        "msg_Example000000000000000001/toolu_Example00000000000000001"
    ));
    assert!(!row.matches(session, "msg_other", "toolu_Example00000000000000001"));
    assert!(!row.matches(session, message, "toolu_other"));
    assert!(!row.matches("ses_other", message, "toolu_Example00000000000000001"));
}

#[test]
fn decodes_recorded_lists_and_error_frames() {
    let list: Value = serde_json::from_str(LIST).unwrap();
    let list: List = decode(&bytes(&json!({"result": list["reply"]}))).unwrap();
    assert_eq!(list.rows.len(), 7);
    assert!(list.unknown_agent_ids.is_empty());
    assert_eq!(list.rows[0].holder.kind, "agent");
    assert_eq!(list.rows[1].holder.kind, "worker");
    assert_eq!(list.rows[4].holder.kind, "unattributed");
    assert_eq!(list.rows[4].session, None);

    let errors: Value = serde_json::from_str(ERRORS).unwrap();
    for (name, code) in [
        ("agent_scoped_route", "shells_operator_required"),
        ("shell_not_found", "shell_not_found"),
        ("invalid_params", "invalid_params"),
        ("shells_read_only", "shells_read_only"),
    ] {
        let body: subc_protocol::ErrorBody = serde_json::from_value(errors[name].clone()).unwrap();
        assert_eq!(body.code, code);
    }
    let reply: List = decode(&bytes(&json!({"result": errors["unknown_agent"]}))).unwrap();
    assert!(reply.rows.is_empty());
    assert_eq!(reply.unknown_agent_ids, ["agent-never-seen"]);
}

#[test]
fn watch_applies_only_final_resync_and_matches_session_and_call_id() {
    let mut selected = select_call("call-bash-0123456789abcdef");
    let mut frames = watch_sample(WATCH).into_iter();
    let first = frames.next().unwrap();
    assert_eq!(first.cursor(), None);
    assert_eq!(selected.apply(first), SelectionChange::None);
    assert!(selected.row().is_none());
    let final_part = frames.next().unwrap();
    assert_eq!(final_part.cursor(), Some("watch-1"));
    assert_eq!(selected.apply(final_part), SelectionChange::Found);
    assert_eq!(selected.row().unwrap().task_id, "bash-0123456789abcdef");
    let held = selected.row().unwrap().clone();
    assert!(!held.matches(
        "session-other",
        "message-alf",
        held.call_id.as_deref().unwrap()
    ));
    assert!(!held.matches(
        held.session.as_deref().unwrap(),
        "message-alf",
        "call-other"
    ));
    for frame in frames {
        selected.apply(frame);
    }
}

#[test]
fn watch_by_task_id_selects_and_removes_only_the_named_task() {
    let task = "bash-9123456789abcdef";
    let other_task = "bash-0123456789abcdef";
    let mut selected = Selection::new(Target::Task(task.into()));
    let mut frames = watch_sample(RUNNING_WATCH).into_iter();
    let mut initial = frames.next().unwrap();
    let WatchFrame::Resync { rows, .. } = &mut initial else {
        panic!("expected a recorded resync");
    };
    let mut other = rows[0].clone();
    other.task_id = other_task.into();
    rows.insert(0, other.clone());
    assert_eq!(
        selected.apply(initial),
        SelectionChange::Found,
        "the named task must be selected by its task id"
    );
    assert_eq!(selected.row().unwrap().task_id, task);

    other.revision += 1;
    assert_eq!(
        selected.apply(WatchFrame::Upsert {
            row: Some(Box::new(other)),
            cursor: "other-upsert".into()
        }),
        SelectionChange::None
    );
    assert_eq!(
        selected.apply(frames.next().unwrap()),
        SelectionChange::Found
    );
    let (request, _) = &output_sample(RUNNING_OUTPUT)[0];
    assert_eq!(request["task_id"], selected.row().unwrap().task_id);

    let remove = |id| {
        watch_frame(&bytes(
            &json!({"type":"remove","task_id":id,"cursor":"remove"}),
        ))
        .unwrap()
    };
    assert_eq!(selected.apply(remove(other_task)), SelectionChange::None);
    assert_eq!(selected.row().unwrap().task_id, task);
    assert_eq!(selected.apply(remove(task)), SelectionChange::Missing);
    assert!(selected.row().is_none());
}

#[test]
fn a_bad_row_does_not_hide_the_good_rows() {
    let mut capture: Value = serde_json::from_str(RUNNING_WATCH).unwrap();
    let rows = capture["reply"][0]["rows"].as_array_mut().unwrap();
    rows.insert(0, json!({"task_id": "bad-row", "revision": "not a number"}));
    let frame = watch_frame(&bytes(&capture["reply"][0])).unwrap();
    assert!(matches!(frame, WatchFrame::Resync { rows, .. } if rows.len() == 1));
}

#[test]
fn reopens_output_at_each_streams_delivered_end_offset() {
    let mut state = (Offsets::default(), false);
    let mut printed = Printed::default();
    let mut selected = select_call("call-bash-9123456789abcdef");
    let task = "bash-9123456789abcdef";
    for (frame, (recorded, chunks)) in watch_sample(RUNNING_WATCH)
        .into_iter()
        .zip(output_sample(RUNNING_OUTPUT))
    {
        assert_eq!(selected.apply(frame), SelectionChange::Found);
        assert!(selected.row().unwrap().running());
        assert_eq!(selected.row().unwrap().task_id, task);
        let params = OutputParams::new(task, state.0);
        assert_eq!(
            serde_json::to_value(params.from_offset).unwrap(),
            recorded["from_offset"],
            "output must resume after the last delivered raw byte"
        );
        assert_eq!(params.ansi, "strip");
        for frame in chunks {
            advance_output(&mut state, &frame);
            if let OutputFrame::Chunk {
                stream,
                end_offset,
                text,
                ..
            } = frame
            {
                assert!(printed.append(stream, end_offset, &text));
            }
        }
    }
    assert_eq!(selected.row().unwrap().output_bytes.stdout, 91);
    assert_eq!(state.0.stdout, 59);
    assert_eq!(
        printed.text(),
        "Starting… Preparing the foreground build.\nStill running: "
    );
    let stderr = OutputFrame::Chunk {
        stream: Stream::Stderr,
        offset: 0,
        end_offset: 19,
        text: "note\n".into(),
    };
    assert!(advance_output(&mut state, &stderr));
    assert_eq!(
        OutputParams::new(task, state.0).from_offset,
        Offsets {
            stdout: 59,
            stderr: 19
        }
    );
}

#[test]
fn ending_uses_the_exit_code_or_the_reason_when_no_code_is_given() {
    let mut outputs = output_sample(OUTPUT);
    assert_eq!(outputs.len(), 4);
    assert!(
        outputs[2]
            .1
            .iter()
            .any(|frame| matches!(frame, OutputFrame::Screen))
    );
    let OutputFrame::End { row: Some(mut row) } = outputs[1].1.pop().unwrap() else {
        panic!("expected a terminal row")
    };
    assert_eq!(row.ending(), Some(Ending::Code(0)));
    row.exit = None;
    row.end_reason = Some("killed".into());
    assert_eq!(row.ending(), Some(Ending::Stopped));
}

#[test]
fn requests_use_the_local_management_route_and_only_the_supported_parameters() {
    let watch = |workers| WatchParams {
        agent_ids: ["agent-alf"],
        include_workers: workers,
        cursor: None,
    };
    let (target, _, body) = request(Op::ShellsWatch, &watch(None));
    let subc_protocol::RouteTarget::ManagementSurface { module_id } = target else {
        panic!("expected management route")
    };
    assert_eq!(module_id, "aft");
    assert_eq!(Op::ShellsWatch.reach(), Reach::ThisComputer);
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        json!({"method": "shells.watch", "params": {"agent_ids": ["agent-alf"]}})
    );
    assert_eq!(
        serde_json::to_value(watch(Some(true))).unwrap()["include_workers"],
        true
    );
    assert_eq!(Op::ShellsOutput.name(), "shells.output");
}

/// The rows a Shells pane draws from: the call's description, the command,
/// a build server's job and host, and a worker's run, as the pinned list
/// gives them.
#[test]
fn decodes_each_rows_description_command_build_server_and_worker_run() {
    let list: Value = serde_json::from_str(LIST).unwrap();
    let list: List = decode(&bytes(&json!({"result": list["reply"]}))).unwrap();
    let own = &list.rows[0];
    assert_eq!(own.title.as_deref(), Some("Run focused tests"));
    assert_eq!(
        own.command.as_deref(),
        Some("TOKEN=<REDACTED_SECRET> cargo test")
    );
    assert_eq!(own.remote, None);
    assert_eq!(own.holder.execution_id, None);

    let worker = &list.rows[1];
    assert_eq!(worker.holder.kind, "worker");
    assert_eq!(worker.holder.agent_id.as_deref(), Some("agent-alf"));
    assert_eq!(
        worker.holder.scope_ref.as_deref(),
        Some("scope:worker-cedar")
    );
    assert_eq!(
        worker.holder.execution_id.as_deref(),
        Some("bg_worker_cedar")
    );

    let on_server = &list.rows[5];
    assert_eq!(
        on_server.remote,
        Some(Remote {
            job_id: "019a667b-1733-7b62-8291-e39d84af4567".into(),
            host: Some("ovh-1".into()),
            phase: "running".into(),
        })
    );
    let queued = &list.rows[6];
    assert_eq!(queued.state, "queued");
    assert!(queued.in_progress() && !queued.running());
    assert_eq!(queued.remote.as_ref().unwrap().host, None);

    let unattributed = &list.rows[4];
    assert_eq!(unattributed.title, None);
    assert_eq!(
        unattributed.command.as_deref(),
        Some("printf 'plain session\\n'")
    );
}

/// The pinned watch as one shared list: nothing before the final part of
/// the first resync, then each upsert, a newer revision replacing an older
/// one, a removal, and a later resync replacing the whole list.
#[test]
fn a_shared_list_follows_the_recorded_watch() {
    let mut listed = Listed::default();
    let mut frames = watch_sample(WATCH).into_iter();
    assert!(!listed.apply(frames.next().unwrap()));
    assert!(!listed.answered() && listed.rows().is_empty());

    assert!(listed.apply(frames.next().unwrap()));
    assert!(listed.answered());
    let ids = |listed: &Listed| {
        listed
            .rows()
            .iter()
            .map(|row| row.task_id.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        ids(&listed),
        [
            "bash-0123456789abcdef",
            "bash-1123456789abcdef",
            "bash-2123456789abcdef",
            "bash-3123456789abcdef"
        ]
    );

    // A new worker command.
    assert!(listed.apply(frames.next().unwrap()));
    assert_eq!(listed.rows().len(), 5);
    // The queued build is sent to its server, then ends.
    assert!(listed.apply(frames.next().unwrap()));
    assert!(listed.apply(frames.next().unwrap()));
    let built = listed
        .rows()
        .iter()
        .find(|row| row.task_id == "bash-3123456789abcdef")
        .unwrap()
        .clone();
    assert_eq!(built.revision, 3);
    assert_eq!(built.ending(), Some(Ending::Code(0)));
    assert_eq!(
        built.remote.as_ref().unwrap().host.as_deref(),
        Some("ovh-1")
    );

    // An older revision arriving late changes nothing.
    let mut stale = built.clone();
    stale.revision = 2;
    stale.state = "running".into();
    assert!(!listed.apply(WatchFrame::Upsert {
        row: Some(Box::new(stale)),
        cursor: "late".into()
    }));

    // AFT stops listing it.
    assert!(listed.apply(frames.next().unwrap()));
    assert_eq!(listed.rows().len(), 4);
    // A status frame changes no row.
    assert!(!listed.apply(frames.next().unwrap()));
    // A later resync replaces the list.
    assert!(listed.apply(frames.next().unwrap()));
    assert_eq!(ids(&listed), ["bash-0123456789abcdef"]);
    assert!(frames.next().is_none());
}

/// A resync whose parts come out of order is dropped rather than shown
/// half.
#[test]
fn a_resync_whose_parts_come_out_of_order_lists_nothing() {
    let mut listed = Listed::default();
    let mut frames = watch_sample(WATCH).into_iter();
    let first = frames.next().unwrap();
    let last = frames.next().unwrap();
    assert!(!listed.apply(last));
    assert!(!listed.answered());
    assert!(!listed.apply(first));
    assert!(!listed.answered());
}

#[test]
fn a_list_kept_for_revisit_has_only_a_complete_snapshot() {
    let mut listed = Listed::default();
    let frame = |at| watch_sample(WATCH).remove(at);
    assert!(!listed.apply(frame(0)));
    assert!(listed.for_revisit().is_none());

    let mut listed = Listed::default();
    listed.apply(frame(0));
    listed.apply(frame(1));
    listed.apply(frame(0));
    let mut kept = listed.for_revisit().unwrap();
    assert!(kept.answered());
    assert!(
        !kept.apply(frame(1)),
        "the old watch's partial resync must be gone"
    );
    assert_eq!(kept.rows().len(), 4);
}

/// The open call picks its row from the shared list: nothing before the
/// list answers, then its row, then missing once AFT no longer lists it.
#[test]
fn an_open_call_follows_its_row_in_the_shared_list() {
    let mut listed = Listed::default();
    let mut selected = select_call("call-bash-3123456789abcdef");
    let mut frames = watch_sample(WATCH).into_iter();
    listed.apply(frames.next().unwrap());
    assert_eq!(selected.follow(&listed), SelectionChange::None);
    listed.apply(frames.next().unwrap());
    assert_eq!(selected.follow(&listed), SelectionChange::Found);
    assert_eq!(selected.row().unwrap().state, "queued");
    assert_eq!(selected.follow(&listed), SelectionChange::None);
    for _ in 0..3 {
        listed.apply(frames.next().unwrap());
    }
    assert_eq!(selected.follow(&listed), SelectionChange::Found);
    assert_eq!(selected.row().unwrap().revision, 3);
    listed.apply(frames.next().unwrap());
    assert_eq!(selected.follow(&listed), SelectionChange::Missing);
    assert!(selected.row().is_none());
}
