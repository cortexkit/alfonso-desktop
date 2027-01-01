//! Requests and replies for quick sessions and persona choices. Sessions belong
//! to the computer that starts them, and each computer keeps its own choices.

use serde_json::{Value, json};

use super::{Op, head_model::Selection};

pub mod driver;
mod model;
mod outcomes;
mod rename;
mod replies;
mod selectors;

pub use model::{ModelFailure, ModelWords, set_model, set_model_at, set_model_outcome};
pub use outcomes::{
    Failure, Refusal, RefusalCode, RefusalSlot, delete_outcome, list_outcome, open_outcome,
    personas_outcome, set_personas_outcome,
};
pub use rename::{RENAME_CAPABILITY, rename, rename_outcome};
pub use replies::{
    Activity, Candidate, Computer, Cursor, DroppedRow, Host, HostState, MalformedNotice, Notice,
    Page, PersonaChoices, PersonaReason, Row, RowError, SET_MODEL, Slot, SlotState,
    WITHOUT_PROJECT, decode_delete, decode_hosts, decode_list, decode_notice, decode_open,
    decode_personas, decode_set_model, decode_set_personas,
};
pub use selectors::{Selector, classify_selector};

pub mod described;
#[cfg(test)]
mod reply_tests;

/// A quick-session operation and its parameters, before any transport is chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    op: Op,
    params: Value,
}

impl Request {
    fn new(op: Op, mut params: Value) -> Self {
        params.sort_all_objects();
        Self { op, params }
    }

    /// The operation to send to the computer that owns the session or choices.
    pub fn op(&self) -> Op {
        self.op
    }

    /// The exact JSON parameters for the operation.
    pub fn params(&self) -> &Value {
        &self.params
    }
}

/// The first message and the selections for a new session.
pub struct Open<'a> {
    /// The runner module that will host the session.
    pub runner: &'a str,
    /// The chat harness to use within that runner.
    pub harness: &'a str,
    /// The exact text of the first message.
    pub text: &'a str,
    /// The caller's ID for the first message.
    pub client_message_id: &'a str,
    /// The selected model, with any requested variant and service tier.
    pub model: &'a Selection,
    /// The exact persona selector returned by the owning computer.
    pub persona: &'a str,
    /// The project to which the session belongs. `None` leaves it out of the
    /// request.
    pub project_id: Option<&'a str>,
    /// The exact absolute folder picked from the project's approved folders.
    /// `None` makes the service use the project's first approved folder;
    /// a first-message draft must pass its explicit pick. Without a project it
    /// is any folder of that computer, and with `None` the service makes the
    /// session an empty folder of its own.
    pub folder: Option<&'a str>,
}

/// Build `session.open`, copying the caller's attempt key into `request_key`.
pub fn open(open: &Open<'_>, request_key: &str) -> Request {
    let mut params = json!({
        "host": { "runner": open.runner, "harness": open.harness },
        "message": { "text": open.text, "client_message_id": open.client_message_id },
        "model": open.model,
        "persona": open.persona,
        "request_key": request_key,
    });
    if let Some(project_id) = open.project_id {
        params["project_id"] = json!(project_id);
    }
    if let Some(folder) = open.folder {
        params["folder"] = json!(folder);
    }
    Request::new(Op::CoreSessionOpen, params)
}

/// Build `session.list` for an optional project. Omit the cursor for the first
/// page; for a continuation, pass back the cursor from the preceding page.
pub fn list(limit: u32, project_id: Option<&str>, cursor: Option<&str>) -> Request {
    let mut params = json!({ "limit": limit });
    if let Some(project_id) = project_id {
        params["project_id"] = json!(project_id);
    }
    if let Some(cursor) = cursor {
        params["cursor"] = json!(cursor);
    }
    Request::new(Op::CoreSessionList, params)
}

/// Build `session.watch` to subscribe to changes. The request has no resume cursor.
pub fn watch() -> Request {
    Request::new(Op::CoreSessionWatch, json!({}))
}

/// Build `session.delete` with the row ID and the caller's deletion attempt key.
pub fn delete(id: &str, request_key: &str) -> Request {
    Request::new(
        Op::CoreSessionDelete,
        json!({ "id": id, "request_key": request_key }),
    )
}

/// Build `session.personas` to read the three configured picker choices and
/// their replacement candidates.
pub fn personas() -> Request {
    Request::new(Op::CoreSessionPersonas, json!({}))
}

/// Both new-chat forms read the chosen computer's program list. The read is
/// optional, not part of the operations required for existing sessions.
pub fn hosts() -> Request {
    Request::new(Op::CoreChatHosts, json!({}))
}

/// Build `session.set_personas` to replace the three choices in picker order.
pub fn set_personas(personas: [&str; 3]) -> Request {
    Request::new(Op::CoreSessionSetPersonas, json!({ "personas": personas }))
}

#[cfg(test)]
fn recording(archive: &str, name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(archive)
        .join(name);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::{PREFRONTAL, request};
    use subc_protocol::RouteTarget;

    fn assert_request(actual: Request, recording: &Value) {
        let expected = &recording["request"];
        assert_eq!(actual.op().name(), expected["method"].as_str().unwrap());
        assert_eq!(actual.op().far_module(), Some("prefrontal"));
        let (target, _, bytes) = request(actual.op(), actual.params());
        assert_eq!(
            target,
            RouteTarget::ManagementSurface {
                module_id: PREFRONTAL.into(),
            }
        );
        assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), *expected);
    }

    #[test]
    fn opens_match_the_four_recorded_requests() {
        let model = Selection {
            provider: "example".into(),
            model: "example-model".into(),
            variant: None,
            service_tier: None,
        };
        let chat = Open {
            runner: "broca",
            harness: "broca",
            text: "Hello",
            client_message_id: "message-example",
            model: &model,
            persona: "@cortexkit/persona-session-chat",
            project_id: Some("proj_example"),
            folder: None,
        };
        let code = Open {
            persona: "@cortexkit/persona-session-code",
            ..chat
        };
        let web = Open {
            runner: "thalamus-harness",
            harness: "opencode2",
            persona: "@cortexkit/persona-session-code-web",
            ..chat
        };
        let second_folder = Open {
            project_id: Some("proj_two_roots"),
            folder: Some("/Projects/Second"),
            ..code
        };
        for (file, input, key) in [
            ("open-chat.json", chat, "open-chat"),
            ("open-code.json", code, "open-code"),
            ("open-code-web.json", web, "open-code_web"),
            ("open-folder.json", second_folder, "open-folder"),
        ] {
            assert_request(open(&input, key), &recording("quick-sessions-v1.4", file));
        }
    }

    #[test]
    fn open_preserves_the_model_path_and_options_and_sends_only_text() {
        let model = Selection {
            provider: "provider".into(),
            model: "vendor/family/model".into(),
            variant: Some("high".into()),
            service_tier: Some("fast".into()),
        };
        let input = Open {
            runner: "Runner",
            harness: "Harness",
            text: " hello\nworld ",
            client_message_id: "message-1",
            model: &model,
            persona: "@example/session-custom",
            project_id: Some("project-1"),
            folder: Some("/Projects/Other"),
        };
        let actual = open(&input, "key-1");
        assert_eq!(
            actual.params(),
            &json!({
                "host": { "runner": "Runner", "harness": "Harness" },
                "message": { "text": " hello\nworld ", "client_message_id": "message-1" },
                "model": {
                    "provider": "provider", "model": "vendor/family/model",
                    "variant": "high", "service_tier": "fast",
                },
                "persona": "@example/session-custom",
                "project_id": "project-1",
                "request_key": "key-1",
                "folder": "/Projects/Other",
            })
        );
    }

    #[test]
    fn an_open_without_a_project_names_a_folder_only_when_one_was_picked() {
        let model = Selection {
            provider: "example".into(),
            model: "example-model".into(),
            variant: None,
            service_tier: None,
        };
        let own = Open {
            runner: "broca",
            harness: "broca",
            text: "Hello",
            client_message_id: "message-example",
            model: &model,
            persona: "@cortexkit/persona-session-chat",
            project_id: None,
            folder: None,
        };
        let picked = Open {
            folder: Some("/Projects/Picked"),
            ..own
        };
        for (file, input, key) in [
            ("open-without-project.json", own, "open-without-project"),
            ("open-picked-folder.json", picked, "open-picked-folder"),
        ] {
            assert_request(open(&input, key), &recording("quick-sessions-v1.4", file));
        }
    }

    #[test]
    fn lists_match_the_recorded_first_and_final_pages() {
        let first = recording("quick-sessions-v1.4", "list.json");
        assert_request(list(2, Some("proj_example"), None), &first);
        let cursor = first["reply"]["result"]["next_cursor"].as_str().unwrap();
        assert_request(
            list(2, Some("proj_example"), Some(cursor)),
            &recording("quick-sessions-v1.4", "list-final-page.json"),
        );
    }

    #[test]
    fn lists_without_a_project_omit_the_filter() {
        assert_eq!(list(3, None, None).params(), &json!({ "limit": 3 }));
        assert_eq!(
            list(3, None, Some(" A+/= ")).params(),
            &json!({ "limit": 3, "cursor": " A+/= " }),
        );
    }

    #[test]
    fn delete_matches_the_recorded_request() {
        assert_request(
            delete("qs_chat", "delete-chat"),
            &recording("quick-sessions-v1.4", "delete.json"),
        );
    }

    #[test]
    fn changes_of_a_model_match_the_recorded_requests() {
        let recorded = recording("quick-sessions-v1.4", "set-model.json");
        let refused = recorded["refusals"].as_array().unwrap();
        for exchange in [&recorded["changed"], &recorded["same_model"]]
            .into_iter()
            .chain(refused)
        {
            let params = &exchange["request"]["params"];
            // One refusal is of a model that isn't one, which nothing here sends.
            let Ok(model) = serde_json::from_value::<Selection>(params["model"].clone()) else {
                assert_eq!(exchange["reply"]["code"], "invalid_params");
                continue;
            };
            assert_request(set_model(params["id"].as_str().unwrap(), &model), exchange);
        }
    }

    #[test]
    fn watch_matches_the_recorded_request() {
        assert_request(watch(), &recording("quick-sessions-v1.4", "watch.json"));
    }

    #[test]
    fn personas_matches_the_recorded_request() {
        assert_request(
            personas(),
            &recording("session-personas-v1.3", "read-default.json"),
        );
    }

    #[test]
    fn set_personas_preserves_the_recorded_selector_order() {
        for (first, file) in [
            ("@example/session-custom", "set-accepted.json"),
            (
                concat!(
                    "local:persona-private-session@",
                    "5a2415f826c53a0bd2474d05f515444ade545b7e633701b05832d16ba5fc64fb"
                ),
                "set-private.json",
            ),
        ] {
            assert_request(
                set_personas([
                    first,
                    "@cortexkit/persona-session-code-web",
                    "@cortexkit/persona-session-code",
                ]),
                &recording("session-personas-v1.3", file),
            );
        }
    }
}
