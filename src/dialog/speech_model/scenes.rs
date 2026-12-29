//! Pictures of "Speech model on this computer" in every state, over a chat.
//! The models are the engine's recorded rows
//! (`fixtures/models-catalog-speech-v1-pretag`). How a download stands comes
//! from samples written by hand (`fixtures/speech-models-made-up`), because no
//! recording holds one that runs or fails. The pictures send no request.

use alfonso_core::panes::speech_model::{Choice, Next};
use alfonso_core::wire::speech_models::{
    Answer, Followed, Model, Models, Refusal, Status, Unread, catalog, status_reply,
};
use serde_json::Value;

use super::{Dialog, Opened};
use crate::source::speech_models as source;
use crate::state::App;

/// A made-up reply of the engine.
macro_rules! reply {
    ($name:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/speech-models-made-up/",
            $name,
            ".json"
        ))
    };
}

/// A recorded read of the list, as the request and its reply.
macro_rules! listed {
    ($name:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/models-catalog-speech-v1-pretag/",
            $name,
            ".json"
        ))
    };
}

const LIST: &str = listed!("nothing-installed");
const BOTH: &str = listed!("both-installed-with-speeds");
const SMALL_MAC: &str = listed!("small-mac");
pub(crate) const QUEUED: &str = reply!("status-queued");
pub(crate) const DOWNLOADING: &str = reply!("status-downloading");
const VERIFYING: &str = reply!("status-verifying");
pub(crate) const CANCELLED: &str = reply!("status-cancelled");
const STORAGE_FULL: &str = reply!("status-failed-storage-full");
pub(crate) const NETWORK: &str = reply!("status-failed-network");
const DAMAGED: &str = reply!("status-failed-artifact-invalid");

pub(crate) const QWEN: &str = "qwen3-asr-1.7b";
pub(crate) const PARAKEET: &str = "parakeet-tdt-0.6b-v3";

/// The engine a picture names as the one that takes voice messages without a
/// model.
const SYSTEM: &str = "this computer’s own speech recognition";

pub(crate) const SCENES: &[crate::Scene] = &[
    ("speech-model-nothing-chosen", |s| {
        show(s, plain(), Choice::Nothing, Opened::default())
    }),
    ("speech-model-only-parakeet", |s| {
        let models = Models::shown(rows_of(SMALL_MAC, |_, _| {}));
        show(s, models, Choice::Nothing, Opened::default());
    }),
    ("speech-model-none-runs", |s| {
        let models = none_runs("device_missing");
        show(s, models, Choice::Nothing, Opened::default());
    }),
    ("speech-model-needs-a-driver", |s| {
        let models = none_runs("driver_missing");
        show(s, models, Choice::Nothing, Opened::default());
    }),
    ("speech-model-getting-ready", |s| {
        show(s, with(QUEUED), chosen(), Opened::default())
    }),
    ("speech-model-downloading", |s| {
        show(s, with(DOWNLOADING), chosen(), Opened::default())
    }),
    ("speech-model-checking", |s| {
        show(s, with(VERIFYING), chosen(), Opened::default())
    }),
    ("speech-model-installed", |s| {
        show(s, installed(&[QWEN]), chosen(), Opened::default())
    }),
    ("speech-model-other-marked", |s| {
        show(s, installed(&[QWEN]), chosen(), marked(PARAKEET))
    }),
    ("speech-model-both-installed", |s| {
        show(s, both(), chosen(), marked(PARAKEET))
    }),
    ("speech-model-no-space", |s| {
        show(s, with(STORAGE_FULL), chosen(), Opened::default())
    }),
    ("speech-model-no-connection", |s| {
        let models = with(DOWNLOADING).with_job(QWEN, status(NETWORK));
        show(s, models, chosen(), Opened::default());
    }),
    ("speech-model-damaged", |s| {
        show(s, with(DAMAGED), chosen(), Opened::default())
    }),
    ("speech-model-stopped", |s| {
        show(s, with(CANCELLED), chosen(), Opened::default())
    }),
    ("speech-model-removing-asks", |s| {
        let opened = Opened {
            asks: Some(QWEN.into()),
            ..Opened::default()
        };
        show(s, installed(&[QWEN]), chosen(), opened);
    }),
    ("speech-model-in-use", |s| {
        let mut models = both();
        models.remove(PARAKEET);
        models.answered(PARAKEET, Answer::Refused(Refusal::InUse(Some(QWEN.into()))));
        show(s, models, chosen(), Opened::default());
    }),
    ("speech-model-unread", |s| {
        let mut models = Models::default();
        models.look();
        for ask in models.next_reads(true, crate::gate::now(s)) {
            if let alfonso_core::wire::speech_models::Ask::List(ticket) = ask {
                models.list_answered(ticket, Err(Unread));
            }
        }
        show(s, models, Choice::Nothing, Opened::default());
    }),
    ("speech-model-all-languages", |s| {
        let opened = Opened {
            all_languages: [QWEN.to_owned()].into(),
            ..Opened::default()
        };
        show(s, plain(), Choice::Nothing, opened);
    }),
    // Long words in every place that takes some.
    ("speech-model-long-words", |s| {
        let models = Models::shown(rows(|id, row| {
            row["install_state"] = "installed".into();
            if id == QWEN {
                row["name"] = "Qwen3-ASR 1.7B for meetings, interviews and very long recordings, \
                               second edition with punctuation"
                    .into();
                row["note"] = "Makes the fewest mistakes of all models that run on a computer \
                               like this one, takes a little longer for that, and needs more \
                               memory while it works than the other."
                    .into();
            }
        }));
        show(s, models, chosen(), Opened::default());
    }),
];

/// The two models with neither installed, and `edit` made to each row.
pub(crate) fn rows(edit: impl Fn(&str, &mut Value)) -> Vec<Model> {
    rows_of(LIST, edit)
}

fn rows_of(exchange: &str, edit: impl Fn(&str, &mut Value)) -> Vec<Model> {
    let mut exchange: Value = serde_json::from_str(exchange).expect("the recording reads");
    let mut reply = exchange["response"].take();
    let rows = reply["result"]["models"].as_array_mut();
    for row in rows.into_iter().flatten() {
        let id = row["id"].as_str().unwrap_or_default().to_owned();
        edit(&id, row);
    }
    catalog(reply.to_string().as_bytes()).expect("the changed list reads")
}

fn plain() -> Models {
    Models::shown(rows(|_, _| {}))
}

fn both() -> Models {
    Models::shown(rows_of(BOTH, |_, _| {}))
}

fn installed(ids: &[&str]) -> Models {
    Models::shown(rows(|id, row| {
        if ids.contains(&id) {
            row["install_state"] = "installed".into();
        }
    }))
}

pub(crate) fn cannot_run(row: &mut Value, reason: &str) {
    for backend in row["backends"].as_array_mut().into_iter().flatten() {
        if backend["runnable"] == true {
            backend["runnable"] = false.into();
            backend["reason"] = reason.into();
        }
    }
    row["download_bytes"] = 0.into();
}

fn none_runs(reason: &str) -> Models {
    Models::shown(rows(|_, row| cannot_run(row, reason)))
}

pub(crate) fn status(body: &str) -> Status {
    match status_reply(Ok(body.as_bytes().to_vec())) {
        Followed::Stands(status) => status,
        other => panic!("the sample status reads: {other:?}"),
    }
}

/// Qwen3-ASR with a download that stands as `body` says.
fn with(body: &str) -> Models {
    plain().with_job(QWEN, status(body))
}

fn chosen() -> Choice {
    Choice::Model(QWEN.into())
}

fn marked(id: &str) -> Opened {
    Opened {
        picked: Some(id.into()),
        ..Opened::default()
    }
}

/// The dialog over a chat, look-only. The disk has less room than Qwen3-ASR
/// takes, and without a model the system's own recognizer takes the voice
/// messages.
fn show(s: &mut App, models: Models, choice: Choice, opened: Opened) {
    crate::chat::scenes::show(s);
    let next = Next::Engine(SYSTEM.into());
    source::scene(s, models, choice, Some(next), Some(2_300_000_000));
    s.windows.scene_mut().gate.look_only();
    s.open_dialog(s.windows.first_id(), Dialog::SpeechModel(Box::new(opened)));
}
