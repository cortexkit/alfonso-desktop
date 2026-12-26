use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::*;
use crate::wire::{
    Op,
    quick_sessions::{Candidate, SlotState},
};

mod reads;
mod save;

const COMPUTER: &str = "example-computer";
const CHAT: &str = "@cortexkit/persona-session-chat";
const CODE: &str = "@cortexkit/persona-session-code";
const WEB: &str = "@cortexkit/persona-session-code-web";
const CUSTOM: &str = "@example/session-custom";
const DIGEST: &str = "5a2415f826c53a0bd2474d05f515444ade545b7e633701b05832d16ba5fc64fb";
const PRIVATE: &str = concat!(
    "local:persona-private-session@",
    "5a2415f826c53a0bd2474d05f515444ade545b7e633701b05832d16ba5fc64fb"
);

fn recording(archive: &str, name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(archive)
        .join(name);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn personas_recording(name: &str) -> Value {
    recording("session-personas-v1.3", name)
}

/// The recorded success body of a persona read or save.
fn reply(name: &str) -> Value {
    personas_recording(name)["reply"].clone()
}

fn bytes(body: &Value) -> Vec<u8> {
    serde_json::to_vec(body).unwrap()
}

fn connected() -> (Personas, OwnerKey) {
    let owner = OwnerKey::new(COMPUTER);
    let mut personas = Personas::new();
    personas.connect(&owner, Generation::new(1));
    (personas, owner)
}

fn read(personas: &mut Personas, owner: &OwnerKey, body: &Value) -> ReadOutcome {
    let (ticket, request) = personas.request_read(owner).unwrap();
    assert_eq!(request.op(), Op::CoreSessionPersonas);
    assert_eq!(request.params(), &json!({}));
    personas.read_reply(&ticket, Ok(&bytes(body))).unwrap()
}

/// A connected owner whose choices come from read-default.json.
fn ready() -> (Personas, OwnerKey) {
    let (mut personas, owner) = connected();
    assert_eq!(
        read(&mut personas, &owner, &reply("read-default.json")),
        ReadOutcome::Applied
    );
    (personas, owner)
}

fn choices<'a>(personas: &'a Personas, owner: &OwnerKey) -> &'a AppliedChoices {
    personas.choices(owner).unwrap()
}

fn candidate(personas: &Personas, owner: &OwnerKey, selector: &str) -> Candidate {
    choices(personas, owner)
        .candidates()
        .iter()
        .find(|c| c.candidate.persona == selector)
        .unwrap()
        .candidate
        .clone()
}

fn slot_selectors(personas: &Personas, owner: &OwnerKey) -> Vec<String> {
    choices(personas, owner)
        .slots()
        .iter()
        .map(|slot| slot.slot.persona.clone())
        .collect()
}

/// read-default.json with its slots replaced by copies of its own slots, in
/// the order given by `order`.
fn default_with_slots(order: [usize; 3]) -> Value {
    let mut body = reply("read-default.json");
    let slots = body["result"]["slots"].clone();
    body["result"]["slots"] = json!(order.map(|index| slots[index].clone()));
    body
}

fn module_error(code: &str, detail: Option<Value>) -> CallError {
    let mut error = ErrorBody::new(code, "provider prose that is never read");
    error.detail = detail;
    CallError::Module(error)
}

fn recorded_refusal(name: &str) -> CallError {
    let reply = &personas_recording(name)["reply"];
    module_error(
        reply["code"].as_str().unwrap(),
        reply.get("detail").cloned(),
    )
}

/// Review and press in one step, as a window does after the person confirms.
fn save(
    personas: &mut Personas,
    draft: &mut SaveDraft,
) -> Result<(SaveTicket, Request), SaveBlock> {
    let press = personas.review(draft)?;
    personas.press(draft, &press)
}

fn saved_selectors(request: &Request) -> Value {
    assert_eq!(request.op(), Op::CoreSessionSetPersonas);
    request.params()["personas"].clone()
}

fn draft_slots(draft: &SaveDraft) -> Vec<String> {
    (0..3)
        .map(|position| format!("{:?}", draft.slot(position).unwrap()))
        .collect()
}
