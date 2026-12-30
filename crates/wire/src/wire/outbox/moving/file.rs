//! Only sends already authorized and deferred by a move survive a restart.

use super::{Key, Outbox, SendState, Sent, Wait};
use crate::{attachments::Staged, wire::outbox::Upload};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::{
    io::{ErrorKind, Write},
    path::Path,
    sync::Arc,
};

#[derive(Default, PartialEq, Serialize, Deserialize)]
pub struct MovingSends(Vec<Saved>);

#[derive(PartialEq, Serialize, Deserialize)]
struct Saved {
    id: String,
    agent: String,
    chat: Key,
    text: String,
    #[serde(with = "files")]
    files: Vec<Staged>,
    uploads: Vec<Upload>,
    steer: bool,
    at: i64,
    refused: Option<Key>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    repeat_after_lost: bool,
}

mod files {
    use super::*;

    #[derive(Serialize, Deserialize)]
    struct File<N, B> {
        name: N,
        mime: N,
        bytes: B,
    }

    pub(super) fn serialize<S: serde::Serializer>(
        files: &[Staged],
        s: S,
    ) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeSeq;
        let mut seq = s.serialize_seq(Some(files.len()))?;
        for file in files {
            seq.serialize_element(&File {
                name: &file.name,
                mime: &file.mime,
                bytes: STANDARD.encode(&file.bytes),
            })?;
        }
        seq.end()
    }

    pub(super) fn deserialize<'de, D: serde::Deserializer<'de>>(
        d: D,
    ) -> Result<Vec<Staged>, D::Error> {
        Vec::<File<String, String>>::deserialize(d)?
            .into_iter()
            .map(|file| {
                let bytes = STANDARD
                    .decode(file.bytes)
                    .map_err(serde::de::Error::custom)?;
                Ok(Staged {
                    name: file.name,
                    mime: file.mime,
                    bytes: Arc::from(bytes),
                })
            })
            .collect()
    }
}

impl MovingSends {
    pub fn from_outbox(outbox: &Outbox) -> Self {
        Self(
            outbox
                .sent
                .iter()
                .filter_map(|sent| {
                    let wait = sent.movement.as_ref()?;
                    Some(Saved {
                        id: sent.id.clone(),
                        agent: sent.agent.clone(),
                        chat: (sent.harness.clone(), sent.session.clone()),
                        text: sent.text.clone(),
                        files: sent.files.clone(),
                        uploads: sent.uploads.clone(),
                        steer: sent.steer,
                        at: sent.at,
                        refused: wait.refused.clone(),
                        repeat_after_lost: sent.uncertain || sent.repeat_after_lost,
                    })
                })
                .collect(),
        )
    }

    pub fn restore(&self, outbox: &mut Outbox) {
        for entry in &self.0 {
            let Saved {
                id,
                agent,
                chat,
                text,
                files,
                uploads,
                steer,
                at,
                refused,
                repeat_after_lost,
            } = entry;
            if outbox.sent.iter().any(|sent| &sent.id == id) {
                continue;
            }
            outbox.sent.push(Sent {
                binding: None,
                computer: None,
                id: id.clone(),
                agent: agent.clone(),
                harness: chat.0.clone(),
                session: chat.1.clone(),
                text: text.clone(),
                files: files.clone(),
                missing: Vec::new(),
                uploads: if uploads.len() == files.len() {
                    uploads.clone()
                } else {
                    vec![Upload::NotDone; files.len()]
                },
                state: SendState::DeferredByMove,
                steer: *steer,
                at: *at,
                ready: true,
                movement: Some(Wait {
                    refused: refused.clone(),
                    refresh_holder: refused.is_some(),
                    ..Wait::default()
                }),
                runner: None,
                attachment_model: None,
                readable: Default::default(),
                into_turn: false,
                refusal: None,
                evidence: None,
                not_before: None,
                renew: false,
                promote: Default::default(),
                attempted: None,
                waiting: None,
                model_list: None,
                uncertain: false,
                repeat_after_lost: *repeat_after_lost,
                resuming: None,
                listed: Default::default(),
                earlier_ids: Vec::new(),
                replacement: None,
                pressed: None,
            });
        }
    }

    pub fn read(file: &Path) -> Result<Self, String> {
        match std::fs::read(file) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| error.to_string()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error.to_string()),
        }
    }

    pub fn write(&self, file: &Path) -> Result<(), String> {
        fn save(held: &MovingSends, file: &Path) -> std::io::Result<()> {
            if let Some(dir) = file.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let temp = file.with_extension("pending");
            let mut options = std::fs::OpenOptions::new();
            options.create(true).write(true).truncate(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            let mut writer = std::io::BufWriter::new(options.open(&temp)?);
            serde_json::to_writer(&mut writer, held)?;
            writer.flush()?;
            drop(writer);
            std::fs::rename(temp, file)
        }
        save(self, file).map_err(|error| error.to_string())
    }
}
