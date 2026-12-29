//! Pictures of a chat whose model can't be used any more: the model under the
//! message box, the picker its press opens, and the message that couldn't go.
//! Nothing is sent. The end of the message is made by hand after the runner's
//! description of it; there is no recording of one yet.

use alfonso_core::panes::model_gone::Gone;
use alfonso_core::wire::details::Details;
use alfonso_core::wire::head_model::Selection;
use alfonso_core::wire::model_names::{self, ModelName};
use alfonso_core::wire::outbox::{self, SendState};
use alfonso_core::wire::transcript::QueuedSend;
use rune::Tx;
use serde_json::json;

use crate::dialog::{agent_scenes, model};
use crate::source::model_lists;
use crate::state::App;

const RUNNER: &str = "thalamus-harness";
const HARNESS: &str = "opencode2";
const PROVIDER: &str = "openai-platform";
const MODEL: &str = "gpt-6-luna";
const SENT: &str = "scene-model-gone";

pub(crate) const SCENES: &[crate::Scene] = &[
    ("chat-model-gone", |s| {
        chat(s, "GPT-6 Luna", Gone::NotSignedIn);
    }),
    ("chat-model-gone-long", |s| {
        let name = "Long Context Multispectral Observatory Calibration and Survey Family";
        chat(s, name, Gone::Unlisted);
        super::narrow_pane(s);
    }),
    ("chat-model-gone-picker", |s| picker(s, Gone::NotSignedIn)),
    ("chat-model-gone-picker-unlisted", |s| {
        picker(s, Gone::Unlisted)
    }),
    ("chat-model-gone-message", |s| {
        message(s, "provider_not_signed_in", Gone::NotSignedIn)
    }),
    ("chat-model-gone-message-retired", |s| {
        message(s, "model_unknown", Gone::Retired)
    }),
];

/// A chat whose Fonso is set to a model called `name`, which can't be used for
/// the reason `gone`.
fn chat(s: &mut App, name: &str, gone: Gone) -> Option<String> {
    let agent = super::show(s)?;
    let details = Details {
        head: Some((
            RUNNER.into(),
            Selection {
                variant: Some("high".into()),
                ..Selection::plain(PROVIDER, MODEL)
            },
        )),
        runner_harness: Some(HARNESS.into()),
        ..Details::default()
    };
    s.data.details.by_agent.insert(agent.clone(), details);
    s.data.model_names.extend(agent_scenes::sample_names());
    s.data.model_names.insert(
        model_names::id(MODEL, Some(PROVIDER)),
        Some(ModelName {
            name: name.into(),
            provider: None,
            variant: None,
        }),
    );
    model_lists::sample(s, &agent, gone);
    Some(agent)
}

fn picker(s: &mut App, gone: Gone) {
    s.windows.scene_mut().gate.look_only();
    let Some(agent) = chat(s, "GPT-6 Luna", gone) else {
        return;
    };
    s.data
        .agent_dialogs
        .known
        .remember(RUNNER, Some(HARNESS), agent_scenes::sample_choices());
    model::open(s, &agent, &mut Tx::default());
    model::say_gone(s, s.windows.first_id());
}

/// A message its host took, which ended with the runner's `code` when its turn
/// came.
fn message(s: &mut App, code: &str, gone: Gone) {
    let Some(agent) = chat(s, "GPT-6 Luna", gone) else {
        return;
    };
    let mut sent = outbox::new_sent(
        &agent,
        &("broca".into(), SENT.into()),
        "Did the printer script keep the old slips beside the new ones?".into(),
        Vec::new(),
        s.model.now,
        false,
        None,
    );
    sent.id = SENT.into();
    sent.state = SendState::Taken;
    s.data.outbox.sent.push(sent);
    let wall = s.clock.now();
    let ended: QueuedSend = serde_json::from_value(json!({
        "clientMessageId": SENT, "state": "unsent", "reason": "error",
        "endedAtMs": wall - 60_000, "runnerCode": code,
        "detail": {"provider": PROVIDER, "model": MODEL},
    }))
    .expect("the made-up end reads");
    s.data.outbox.apply_queue_entry(SENT, &ended, wall);
}
