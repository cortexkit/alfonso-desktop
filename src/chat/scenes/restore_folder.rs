//! Chat Views first retries a temporary refusal silently. A second refusal
//! makes the reason visible, as on a computer that is still restoring.
use crate::state::App;
use alfonso_core::wire::transcript::Key;

pub(crate) const SCENES: &[crate::Scene] = &[("chat-restore-project", project)];

fn project(s: &mut App) {
    let Some(agent) = super::show(s) else { return };
    s.chats.remove(&agent);
    let key: Key = ("claude-code".into(), "sample-restore".into());
    let row = serde_json::json!({"agentId":agent,"activity":"idle","residence":{"harness":key.0,"session":key.1,"state":"active"}});
    s.data
        .residences
        .rows
        .insert(agent, serde_json::from_value(row).unwrap());
    waiting(s, &key);
}

#[cfg(not(any(test, feature = "tooling")))]
pub(crate) fn waiting(_: &mut App, _: &Key) {}

#[cfg(any(test, feature = "tooling"))]
pub(crate) fn waiting(s: &mut App, key: &Key) {
    use alfonso_chat::list::follow::Failure;
    let reply: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/chat-list-restoring-v1/read-needs-folder.json"
    ))
    .unwrap();
    s.data.repeated_chat_refusal(
        key,
        Failure::Refused {
            code: reply["code"].as_str().unwrap().into(),
            message: reply["message"].as_str().unwrap().into(),
            detail: Some(reply["detail"].clone()),
        },
    );
}
