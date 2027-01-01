use super::super::*;
use crate::wire::Op;
use crate::wire::head_model::{Choice, Choices, Selection};
use crate::wire::quick_sessions::Request;
use serde_json::{Value, json};
use subc_client_rs::CallError;

mod checks;
mod deletion;
mod model;
mod no_project;
mod opening;
mod presses;
mod renaming;

const PROJECT: &str = "proj_example";
const HELLO: &str = "Hello";
const CHAT: &str = STARTERS[0];
const CODE: &str = STARTERS[1];
const OPEN_KEY: &str = "open-chat";
const LIMIT: u32 = 7;

fn recording(archive: &str, file: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(archive)
        .join(file);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn personae(file: &str) -> Value {
    recording("session-personas-v1.3", file)["reply"].clone()
}

fn chat_row() -> Value {
    recording("quick-sessions-v1.4", "open-chat.json")["reply"]["result"]["session"].clone()
}

fn row_key(row: &Value) -> RowKey {
    RowKey {
        owner: OwnerKey::new(as_str(&row["computer"]["id"])),
        id: as_str(&row["id"]).into(),
    }
}

fn as_str(value: &Value) -> &str {
    value.as_str().unwrap()
}

fn body(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn not_sent() -> CallError {
    CallError::DaemonTooOld {
        daemon_ver: "0.38.0".into(),
    }
}

fn uncertain() -> CallError {
    CallError::OutcomeUnknown("lost reply".into())
}

fn refused() -> CallError {
    CallError::Module(subc_protocol::ErrorBody::new(
        "host_unavailable",
        "ignored provider prose",
    ))
}

struct Setup {
    sessions: Sessions,
    id: OpenDraftId,
    input: Input,
}

struct Input {
    owner: OwnerKey,
    picks: OpenPicks,
    models: Choices,
    folders: Vec<String>,
}

impl Input {
    fn new(row: &Value) -> Self {
        let model: Selection = serde_json::from_value(row["model"].clone()).unwrap();
        let runner = as_str(&row["runner"]).to_owned();
        let models = Choices {
            catalog_version: "example-catalog".into(),
            empty_reason: None,
            runner_module: runner.clone(),
            models: vec![Choice {
                provider: model.provider.clone(),
                model: model.model.clone(),
                variants: vec!["high".into()],
                default_variant: None,
                service_tiers: vec!["standard".into(), "fast".into()],
                pin_only: false,
                billing: Default::default(),
            }],
        };
        let folder = as_str(&row["folder"]).to_owned();
        Self {
            owner: row_key(row).owner,
            picks: OpenPicks {
                place: OpenPlace::Project {
                    id: as_str(&row["project_id"]).into(),
                    folder: Some(folder.clone()),
                },
                runner,
                harness: as_str(&row["harness"]).into(),
                model: Some(model),
                persona: Some(as_str(&row["persona"]).into()),
            },
            models,
            folders: vec![folder],
        }
    }

    fn snapshots(&self) -> OpenSnapshots<'_> {
        OpenSnapshots {
            models: ModelSnapshot {
                owner: &self.owner,
                runner: &self.picks.runner,
                harness: &self.picks.harness,
                revision: 1,
                read: ModelRead::Read(&self.models),
            },
            folders: FolderSnapshot {
                owner: &self.owner,
                project_id: self.picks.place.project_id().unwrap_or_default(),
                revision: 1,
                approved: &self.folders,
            },
        }
    }
}

impl Setup {
    fn chat() -> Self {
        Self::new(&chat_row())
    }

    fn new(row: &Value) -> Self {
        let input = Input::new(row);
        let mut sessions = Sessions::new(LIMIT);
        let id = create(&mut sessions, 1, &input, HELLO);
        sessions.connect(&input.owner, generation(1));
        read(&mut sessions, &input.owner, &personae("read-default.json"));
        Self {
            sessions,
            id,
            input,
        }
    }

    fn review(&mut self) -> OpenPress {
        self.sessions
            .review_open(self.id, self.input.snapshots())
            .unwrap()
    }

    fn send_with(
        &mut self,
        press: &OpenPress,
        key: &str,
    ) -> Result<(OpenTicket, Request), OpenBlock> {
        self.sessions.press_open(
            self.id,
            press,
            self.input.snapshots(),
            key,
            "message-example",
        )
    }

    fn send(&mut self, key: &str) -> (OpenTicket, Request) {
        let press = self.review();
        self.send_with(&press, key).unwrap()
    }

    fn open_reply(&mut self, ticket: &OpenTicket, row: &Value) -> bool {
        self.sessions
            .open_reply(ticket, Ok(&body(&json!({"result":{"session":row}}))))
    }

    fn lose(&mut self) {
        self.sessions.link_lost(&self.input.owner, generation(1));
    }

    fn assert_ambiguous(&self) {
        assert_eq!(
            self.sessions.open_state(self.id),
            Some(&OpenState::Ambiguous)
        );
        self.assert_pending();
        assert_eq!(self.text(), HELLO);
    }

    /// Nothing can be sent from this form until its last message is settled.
    fn assert_pending(&self) {
        let can = self.sessions.can_open(self.id, self.input.snapshots());
        assert_eq!(can, Err(OpenBlock::Pending));
    }

    fn text(&self) -> &str {
        self.sessions.open_draft(self.id).unwrap().text()
    }
}

fn create(sessions: &mut Sessions, id: u64, input: &Input, text: &str) -> OpenDraftId {
    let id = OpenDraftId::new(id);
    assert!(sessions.create_open_draft(id, input.owner.clone(), text.to_owned()));
    sessions.set_open_picks(id, input.picks.clone());
    id
}

fn generation(id: u64) -> Generation {
    Generation::new(id)
}

fn read(sessions: &mut Sessions, owner: &OwnerKey, response: &Value) {
    let (ticket, request) = sessions.request_personas(owner).unwrap();
    assert_eq!(request.op(), Op::CoreSessionPersonas);
    assert_eq!(
        sessions.personas_reply(&ticket, Ok(&body(response))),
        Some(ReadOutcome::Applied)
    );
}

fn watch(sessions: &mut Sessions) -> WatchId {
    let [demand] = sessions
        .subscribe_demand()
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    let (id, request) = sessions.take_subscribe(&demand).unwrap();
    assert_eq!(request.op(), Op::CoreSessionWatch);
    id
}

fn baseline(sessions: &mut Sessions, watch: &WatchId) {
    sessions.watch_notice(watch, br#"{"version":0,"changed":[]}"#);
}

fn take(sessions: &mut Sessions, purpose: ListPurpose) -> (PageTicket, Request) {
    let demand = sessions
        .list_demand()
        .find(|d| d.purpose() == purpose)
        .unwrap();
    sessions.take_list(&demand).unwrap()
}

fn page(
    sessions: &mut Sessions,
    ticket: &PageTicket,
    rows: &[Value],
    cursor: Option<&str>,
) -> Option<PageReport> {
    let mut result = json!({"result":{"sessions":rows}});
    if let Some(cursor) = cursor {
        result["result"]["next_cursor"] = json!(cursor);
    }
    sessions.list_reply(ticket, Ok(&body(&result)))
}

fn start_rail(s: &mut Setup, project: Option<&str>) -> (ConsumerId, WatchId, PageTicket) {
    let rail = s
        .sessions
        .acquire(&s.input.owner, project.map(str::to_owned));
    let id = watch(&mut s.sessions);
    baseline(&mut s.sessions, &id);
    let (ticket, _) = take(&mut s.sessions, ListPurpose::Rail);
    (rail, id, ticket)
}

fn check_page(s: &mut Setup) -> (PageTicket, Request) {
    take(&mut s.sessions, ListPurpose::CheckAgain(s.id))
}

fn ambiguous(s: &mut Setup) -> OpenTicket {
    let (ticket, _) = s.send(OPEN_KEY);
    assert!(s.sessions.open_reply(&ticket, Err(&uncertain())));
    s.assert_ambiguous();
    ticket
}
