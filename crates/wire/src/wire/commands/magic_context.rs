//! Build Magic Context previews for the existing Occipital command model.
//! Only the model's normal list and preview checks can make a command runnable.

use std::collections::HashSet;

use serde_json::Value;

use super::{AppPreviewRequest, Commands, Subject};

pub const MODULE: &str = "magic-context";
pub const MAX_MEMORY_IDS: usize = 200;
pub const PROJECT_LEFTOVERS_DELETE: &str = "project_leftovers_delete";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvalidArgs {
    MemorySubject,
    ZeroId,
    IdCount,
    DuplicateId,
    Importance,
}

impl Commands {
    /// Ask Magic Context to edit one memory ID in the given subject.
    pub fn memory_edit(
        subject: &Subject,
        id: u64,
        content: Option<&str>,
        category: Option<&str>,
        importance: Option<u8>,
    ) -> Result<AppPreviewRequest, InvalidArgs> {
        let mut args = vec![("id", positive(id)?)];
        if let Some(content) = content {
            args.push(("content", content.into()));
        }
        if let Some(category) = category {
            args.push(("category", category.into()));
        }
        if let Some(importance) = importance {
            if importance > 100 {
                return Err(InvalidArgs::Importance);
            }
            args.push(("importance", importance.into()));
        }
        memory_preview(subject, "edit", args)
    }

    /// Ask Magic Context to archive 1–200 memory IDs in the given subject.
    pub fn memory_archive(
        subject: &Subject,
        ids: &[u64],
    ) -> Result<AppPreviewRequest, InvalidArgs> {
        memory_preview(subject, "archive", [("ids", bulk_ids(ids)?)])
    }

    /// Ask Magic Context to restore one memory ID in the given subject.
    pub fn memory_restore(subject: &Subject, id: u64) -> Result<AppPreviewRequest, InvalidArgs> {
        memory_preview(subject, "restore", [("ids", one_id(id)?)])
    }

    /// Ask Magic Context to delete 1–200 memory IDs in the given subject.
    pub fn memory_delete(subject: &Subject, ids: &[u64]) -> Result<AppPreviewRequest, InvalidArgs> {
        memory_preview(subject, "delete", [("ids", bulk_ids(ids)?)])
    }

    /// Ask Magic Context to undo one revision of one memory ID in the given subject.
    pub fn memory_undo(
        subject: &Subject,
        id: u64,
        revision: u64,
    ) -> Result<AppPreviewRequest, InvalidArgs> {
        memory_preview(
            subject,
            "undo",
            [("id", positive(id)?), ("revision", positive(revision)?)],
        )
    }

    /// Ask Magic Context to keep one observation ID as a memory in the chosen category.
    pub fn observation_promote(id: u64, category: &str) -> Result<AppPreviewRequest, InvalidArgs> {
        Ok(preview(
            Subject::Computer {},
            "observation_promote",
            [("id", positive(id)?), ("category", category.into())],
        ))
    }

    /// Ask Magic Context to dismiss one observation ID.
    pub fn observation_dismiss(id: u64) -> Result<AppPreviewRequest, InvalidArgs> {
        Ok(preview(
            Subject::Computer {},
            "observation_dismiss",
            [("ids", one_id(id)?)],
        ))
    }

    /// Ask Magic Context to start the task ID in the given project.
    pub fn dreamer_run_now(project_id: &str, task: &str) -> AppPreviewRequest {
        preview(
            project(project_id),
            "dreamer_run_now",
            [("task", task.into())],
        )
    }

    /// Ask Magic Context to undo one run ID in the given project.
    pub fn dreamer_undo_run(
        project_id: &str,
        run_id: u64,
    ) -> Result<AppPreviewRequest, InvalidArgs> {
        Ok(preview(
            project(project_id),
            "dreamer_undo_run",
            [("run_id", positive(run_id)?)],
        ))
    }

    /// Ask Magic Context to dismiss one note ID in the given project.
    pub fn note_dismiss(project_id: &str, id: u64) -> Result<AppPreviewRequest, InvalidArgs> {
        Ok(preview(
            project(project_id),
            "note_dismiss",
            [("ids", one_id(id)?)],
        ))
    }

    /// Ask Magic Context to delete one note ID in the given project.
    pub fn note_delete(project_id: &str, id: u64) -> Result<AppPreviewRequest, InvalidArgs> {
        Ok(preview(
            project(project_id),
            "note_delete",
            [("ids", one_id(id)?)],
        ))
    }

    pub fn project_leftovers_delete(
        project_id: &str,
        review_digest: &str,
        groups: &str,
    ) -> AppPreviewRequest {
        preview(
            project(project_id),
            PROJECT_LEFTOVERS_DELETE,
            [
                ("review_digest", review_digest.into()),
                ("groups", groups.into()),
            ],
        )
    }
}

fn memory_preview(
    subject: &Subject,
    verb: &str,
    args: impl IntoIterator<Item = (&'static str, Value)>,
) -> Result<AppPreviewRequest, InvalidArgs> {
    let level = match subject {
        Subject::Computer {} => "global",
        Subject::Workspace { .. } => "workspace",
        Subject::Project { .. } => "project",
        Subject::Agent { .. } => "agent",
        _ => return Err(InvalidArgs::MemorySubject),
    };
    Ok(preview(
        subject.clone(),
        &format!("{level}_memory_{verb}"),
        args,
    ))
}

fn project(project_id: &str) -> Subject {
    Subject::Project {
        project_id: project_id.into(),
    }
}

fn preview(
    subject: Subject,
    id: &str,
    args: impl IntoIterator<Item = (&'static str, Value)>,
) -> AppPreviewRequest {
    AppPreviewRequest::new(
        MODULE,
        id,
        subject,
        args.into_iter()
            .map(|(key, value)| (key.into(), value))
            .collect(),
    )
}

fn positive(id: u64) -> Result<Value, InvalidArgs> {
    if id == 0 {
        return Err(InvalidArgs::ZeroId);
    }
    Ok(id.into())
}

// Some commands use the same comma-separated wire field as bulk commands,
// even though the app only acts on one item at a time for those commands.
fn one_id(id: u64) -> Result<Value, InvalidArgs> {
    Ok(positive(id)?.to_string().into())
}

fn bulk_ids(ids: &[u64]) -> Result<Value, InvalidArgs> {
    if !(1..=MAX_MEMORY_IDS).contains(&ids.len()) {
        return Err(InvalidArgs::IdCount);
    }
    let mut seen = HashSet::with_capacity(ids.len());
    let mut parts = Vec::with_capacity(ids.len());
    for &id in ids {
        if !seen.insert(id) {
            return Err(InvalidArgs::DuplicateId);
        }
        parts.push(positive(id)?.to_string());
    }
    Ok(parts.join(",").into())
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path, time::Instant};

    use cortexkit_role_user_commands::DescribeReply;
    use serde_json::json;
    use subc_protocol::RouteTarget;

    use super::*;
    use crate::wire::{
        Op,
        commands::{Failure, Preview, RunReply, decode, decode_list},
        request,
    };

    const DESCRIBE: &str = fixture!("mc-user-commands-samples-v4/describe.json");
    const VERSION: &str = "desktop-example-version";
    const PROJECT: &str = r#"{"kind":"project","project_id":"pj-sample"}"#;
    const COMPUTER: &str = r#"{"kind":"computer"}"#;

    // Magic Context records the inner success body, not Occipital's envelope.
    fn wrapped(body: &str) -> Vec<u8> {
        format!(r#"{{"result":{body}}}"#).into_bytes()
    }

    #[test]
    fn leftovers_delete_recordings_use_the_live_command_readers() {
        macro_rules! sample {
            ($file:literal) => {
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../fixtures/mc-user-commands-leftovers-delete-v1-pretag/",
                    $file,
                    ".json"
                ))
            };
        }
        let described: DescribeReply = serde_json::from_str(sample!("describe")).unwrap();
        let declared = described
            .commands
            .iter()
            .find(|row| row.id == PROJECT_LEFTOVERS_DELETE);
        let listed = json!({"commands":[{"module": MODULE, "command": declared.unwrap()}]});
        let listed = decode_list(&wrapped(&listed.to_string())).unwrap();
        let [row] = listed.commands.as_slice() else {
            panic!("expected one command")
        };
        assert_eq!(row.command.effects, ["destroys"]);
        let params =
            Commands::project_leftovers_delete("pj-sample", "abc123", "memories_local,notes");
        params.check(&row.command).unwrap();
        assert_eq!(
            serde_json::to_value(&params).unwrap(),
            json!({
                "module": "magic-context", "id": "project_leftovers_delete",
                "subject": {"kind": "project", "project_id": "pj-sample"},
                "args": {"review_digest": "abc123", "groups": "memories_local,notes"}
            })
        );

        let preview: Preview = decode(&wrapped(sample!("preview"))).unwrap();
        assert!(preview.available);
        assert_eq!(preview.facts.as_ref().unwrap().len(), 3);
        assert_eq!(
            preview.effect.as_deref(),
            Some(
                "Deletes 7 memories, 2 observations and 2 notes for good on this computer only, not on other computers."
            )
        );
        for (body, reason) in [
            (sample!("preview-project-exists"), "project_exists"),
            (sample!("preview-review-expired"), "review_expired"),
        ] {
            let preview: Preview = decode(&wrapped(body)).unwrap();
            assert!(!preview.available);
            assert_eq!(preview.reason.as_deref(), Some(reason));
        }
        for (body, outcome) in [
            (sample!("run-applied"), "applied"),
            (sample!("run-started"), "started"),
            (sample!("run-declined"), "approval_declined"),
        ] {
            let run: RunReply = decode(&wrapped(body)).unwrap();
            assert_eq!(run.outcome, outcome);
        }
    }

    #[test]
    fn v4_module_responses_use_the_existing_command_decoders() {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/mc-user-commands-samples-v4");
        let mut count = 0;
        for entry in fs::read_dir(fixtures).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                continue;
            }
            count += 1;
            let name = path.file_stem().unwrap().to_str().unwrap();
            let body = fs::read_to_string(&path).unwrap();
            match name {
                "describe" => {
                    // Describe is module-side only; its declarations are the
                    // same Command type the app reads in Occipital's list.
                    let description: DescribeReply =
                        serde_json::from_str(&body).unwrap_or_else(|err| panic!("{name}: {err}"));
                    assert_eq!(description.commands.len(), 31);
                }
                "unknown-subject" | "not-in-subject" => {
                    let err = decode::<Preview>(body.as_bytes()).unwrap_err();
                    let Failure::Refused(err) = err else {
                        panic!("{name}: {err:?}");
                    };
                    if name == "not-in-subject" {
                        assert_eq!(err.code, "invalid_params");
                        assert_eq!(err.detail, Some(json!({"field":"args.ids", "ids":[1]})));
                    } else {
                        assert_eq!(err.code, "unknown_subject");
                    }
                }
                "dreamer-run-now-preview-locked" => {
                    let preview: Preview =
                        decode(&wrapped(&body)).unwrap_or_else(|err| panic!("{name}: {err:?}"));
                    assert!(!preview.available);
                    assert_eq!(preview.reason.as_deref(), Some("locked"));
                }
                name if name.ends_with("-preview") => {
                    let preview: Preview =
                        decode(&wrapped(&body)).unwrap_or_else(|err| panic!("{name}: {err:?}"));
                    assert!(preview.available, "{name}");
                    assert_eq!(preview.version.len(), 64, "{name}");
                    assert!(
                        matches!(decode::<Preview>(body.as_bytes()), Err(Failure::Invalid(_))),
                        "{name} was accepted without the Occipital envelope"
                    );
                }
                name if name.ends_with("-run") || name == "preview-stale" => {
                    let reply: RunReply =
                        decode(&wrapped(&body)).unwrap_or_else(|err| panic!("{name}: {err:?}"));
                    let outcome = match name {
                        "preview-stale" => "preview_stale",
                        "dreamer-run-now-run" => "started",
                        _ => "applied",
                    };
                    assert_eq!(reply.outcome, outcome, "{name}");
                }
                _ => panic!("no decoder for {name}"),
            }
        }
        assert_eq!(count, 37);
    }

    #[test]
    fn v10_describe_keeps_the_memory_keeper_choice_and_new_digest() {
        let body = fixture!("mc-user-commands-samples-v10/describe.json");
        let description: DescribeReply = serde_json::from_str(body).unwrap();
        assert_eq!(
            description.digest,
            "55327c4accfc2a152004bc8e1a235481aafc8185b035f882ca53cf3ba5b13b23"
        );
        let command = description
            .commands
            .iter()
            .find(|command| command.id == "dreamer_run_now")
            .unwrap();
        let [task] = command.args.as_slice() else {
            panic!("expected one task setting");
        };
        assert_eq!(task.key, "task");
        let options = task.options.as_deref().unwrap();
        let keeper = options
            .iter()
            .find(|option| option.value == "keeper")
            .unwrap();
        assert_eq!(keeper.label, "Memory keeper");
        assert_eq!(
            crate::wire::commands::settings(
                &command.args,
                &[crate::wire::commands::Given::Choice(Some("keeper".into()))],
            )
            .unwrap()["task"],
            "keeper"
        );
    }

    #[test]
    fn v10_dreamer_previews_keep_the_returned_versions_and_availability() {
        let available: Preview = decode(&wrapped(fixture!(
            "mc-user-commands-samples-v10/dreamer-run-now-preview.json"
        )))
        .unwrap();
        assert!(available.available);
        assert_eq!(available.reason, None);
        assert_eq!(
            available.version,
            "9951326bf63a31143f6cf0332e0c2c63f9ed84e382fdf86e881d983314d9c95d"
        );
        assert_eq!(available.facts.unwrap().len(), 1);

        let locked: Preview = decode(&wrapped(fixture!(
            "mc-user-commands-samples-v10/dreamer-run-now-preview-locked.json"
        )))
        .unwrap();
        assert!(!locked.available);
        assert_eq!(locked.reason.as_deref(), Some("locked"));
        assert_eq!(
            locked.version,
            "1726e54188db8de5da0c2ca275f56810c5cfdfbaac2df137aacc8e30336176de"
        );
        assert_eq!(locked.effect, None);
        assert_eq!(locked.facts, None);
    }

    fn subjects() -> [(Subject, &'static str, &'static str, &'static str); 4] {
        [
            (
                Subject::Computer {},
                COMPUTER,
                "global",
                "base:communication",
            ),
            (
                Subject::Workspace {
                    workspace_id: "ws-sample".into(),
                },
                r#"{"kind":"workspace","workspace_id":"ws-sample"}"#,
                "workspace",
                "base:preferences",
            ),
            (
                Subject::Project {
                    project_id: "pj-sample".into(),
                },
                PROJECT,
                "project",
                "swe:project-rules",
            ),
            (
                Subject::Agent {
                    agent_id: "agent-sample".into(),
                },
                r#"{"kind":"agent","agent_id":"agent-sample"}"#,
                "agent",
                "base:communication",
            ),
        ]
    }

    fn assert_request_bytes(op: Op, params: &impl serde::Serialize, expected: &str, id: &str) {
        let (target, _, bytes) = request(op, params);
        assert!(matches!(target, RouteTarget::ManagementSurface { .. }));
        assert_eq!(op.module(), "occipital");
        assert_eq!(String::from_utf8(bytes).unwrap(), expected, "{id} {op:?}");
    }

    fn assert_generated_requests(params: AppPreviewRequest, id: &str, subject: &str, args: &str) {
        let mut commands = Commands::default();
        let now = Instant::now();
        let list = commands.list_request(&params.subject, now).unwrap();
        assert_request_bytes(
            Op::OccipitalCommandsList,
            &list,
            &format!(r#"{{"method":"commands.list","params":{{"subject":{subject}}}}}"#),
            id,
        );
        let describe: Value = serde_json::from_str(DESCRIBE).unwrap();
        let declaration = describe["commands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|cmd| cmd["id"] == id)
            .unwrap_or_else(|| panic!("no v4 declaration for {id}"));
        // Occipital lists a command with its module name beside it. The
        // declaration itself is unchanged from the module's description.
        let listed = json!({"commands":[{"module":"magic-context","command":declaration}]});
        commands.begin_list(&list);
        commands.apply_list(&list, decode_list(&wrapped(&listed.to_string())), now);

        let read = commands.preview_request(&params, now).unwrap();
        let fields =
            format!(r#""module":"magic-context","id":"{id}","subject":{subject},"args":{args}"#);
        assert_request_bytes(
            Op::OccipitalCommandsPreview,
            &read.params,
            &format!(r#"{{"method":"commands.preview","params":{{{fields}}}}}"#),
            id,
        );
        commands.begin_preview(&read, now);
        commands.apply_preview(&read, Ok(Preview::new(VERSION, true)));
        let run = commands
            .run_request(&params)
            .unwrap_or_else(|| panic!("{id} did not become runnable"));
        assert!(run.request_id.starts_with("desktop-"), "{id}");
        assert_request_bytes(
            Op::OccipitalCommandsRun,
            &run,
            &format!(
                r#"{{"method":"commands.run","params":{{{fields},"preview_version":"{VERSION}","request_id":"{}"}}}}"#,
                run.request_id
            ),
            id,
        );
    }

    #[test]
    fn generated_occipital_requests_match_v4_argument_shapes_byte_for_byte() {
        // A literal expected vector keeps the wire spelling, order, and
        // endpoints independent of the builder's comma-joining code.
        let all_args = concat!(
            r#"{"ids":"1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,"#,
            "26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,",
            "51,52,53,54,55,56,57,58,59,60,61,62,63,64,65,66,67,68,69,70,71,72,73,74,75,",
            "76,77,78,79,80,81,82,83,84,85,86,87,88,89,90,91,92,93,94,95,96,97,98,99,100,",
            "101,102,103,104,105,106,107,108,109,110,111,112,113,114,115,116,117,118,119,120,121,122,123,124,125,",
            "126,127,128,129,130,131,132,133,134,135,136,137,138,139,140,141,142,143,144,145,146,147,148,149,150,",
            "151,152,153,154,155,156,157,158,159,160,161,162,163,164,165,166,167,168,169,170,171,172,173,174,175,",
            r#"176,177,178,179,180,181,182,183,184,185,186,187,188,189,190,191,192,193,194,195,196,197,198,199,200"}"#,
        );
        let ids: Vec<_> = (1..=200).collect();
        let single = r#"{"ids":"43"}"#;
        for (subject, wire, level, category) in subjects() {
            let edit =
                Commands::memory_edit(&subject, 43, Some("New text"), Some(category), Some(80));
            let edit_args = format!(
                r#"{{"id":43,"content":"New text","category":"{category}","importance":80}}"#
            );
            for (verb, params, args) in [
                ("edit", edit, edit_args.as_str()),
                ("archive", Commands::memory_archive(&subject, &[43]), single),
                (
                    "archive",
                    Commands::memory_archive(&subject, &ids),
                    all_args,
                ),
                ("restore", Commands::memory_restore(&subject, 43), single),
                ("delete", Commands::memory_delete(&subject, &[43]), single),
                ("delete", Commands::memory_delete(&subject, &ids), all_args),
                (
                    "undo",
                    Commands::memory_undo(&subject, 43, 3),
                    r#"{"id":43,"revision":3}"#,
                ),
            ] {
                let id = format!("{level}_memory_{verb}");
                assert_generated_requests(params.unwrap(), &id, wire, args);
            }
        }
        for (id, params, wire, args) in [
            (
                "observation_promote",
                Commands::observation_promote(43, "base:communication").unwrap(),
                COMPUTER,
                r#"{"id":43,"category":"base:communication"}"#,
            ),
            (
                "observation_dismiss",
                Commands::observation_dismiss(43).unwrap(),
                COMPUTER,
                single,
            ),
            (
                "dreamer_run_now",
                Commands::dreamer_run_now("pj-sample", "maintain-docs"),
                PROJECT,
                r#"{"task":"maintain-docs"}"#,
            ),
            (
                "dreamer_undo_run",
                Commands::dreamer_undo_run("pj-sample", 43).unwrap(),
                PROJECT,
                r#"{"run_id":43}"#,
            ),
            (
                "note_dismiss",
                Commands::note_dismiss("pj-sample", 43).unwrap(),
                PROJECT,
                single,
            ),
            (
                "note_delete",
                Commands::note_delete("pj-sample", 43).unwrap(),
                PROJECT,
                single,
            ),
        ] {
            assert_generated_requests(params, id, wire, args);
        }
    }

    #[test]
    fn invalid_bulk_ids_are_refused_before_building_a_preview() {
        let too_many: Vec<_> = (1..=201).collect();
        for (subject, _, level, _) in subjects() {
            for build in [Commands::memory_archive, Commands::memory_delete] {
                assert_eq!(
                    build(&subject, &too_many).err(),
                    Some(InvalidArgs::IdCount),
                    "{level}: 201 ids must be refused"
                );
                assert_eq!(
                    build(&subject, &[]).err(),
                    Some(InvalidArgs::IdCount),
                    "{level}: empty ids must be refused"
                );
                assert_eq!(
                    build(&subject, &[2, 2]).err(),
                    Some(InvalidArgs::DuplicateId)
                );
                assert_eq!(build(&subject, &[1, 0]).err(), Some(InvalidArgs::ZeroId));
            }
        }
    }
}
