//! The facts the chat box needs from the model catalog and the chat host.

use std::collections::HashSet;
use std::time::Instant;

use alfonso_core::attachments::{self, Bounds};
use alfonso_core::wire::catalog;
use alfonso_core::wire::media;
use alfonso_core::wire::transcript::{self, AttachmentRequest, ChatDetails, Key, Readable};

use super::{Data, Live};
use crate::shown::Shown;

fn model(data: &Data, agent: &str, key: Option<&Key>) -> Option<(String, String)> {
    if let Some((_, selection)) = data
        .details
        .by_agent
        .get(agent)
        .and_then(|details| details.head.as_ref())
    {
        return Some(catalog::key(&selection.provider, &selection.model));
    }
    let key = key?;
    let chat = data.transcripts.of(key)?;
    if let Some(next) = &chat.model {
        return Some(catalog::key(&next.provider, &next.model));
    }
    let step = data
        .steps
        .summary
        .sessions
        .iter()
        .find(|step| step.session == key.1)?;
    Some(catalog::key(
        step.provider.as_deref().unwrap_or_default(),
        step.model.as_deref()?,
    ))
}

fn hosted(data: &Data, key: &Key) -> bool {
    data.transcripts
        .of(key)
        .is_some_and(|chat| chat.readable == Readable::Ready)
}

pub fn bounds(data: &Data, agent: &str) -> Bounds {
    let key = data.chat_of(agent);
    let limits = key.as_ref().and_then(|key| data.attachment_details.of(key));
    let catalog =
        model(data, agent, key.as_ref()).and_then(|model| data.catalog.attachments(&model));
    let mut bounds = match &key {
        Some(key) if hosted(data, key) => attachments::occipital_bounds(limits),
        Some(_) => attachments::bounds(catalog),
        None => attachments::bounds(None),
    };
    bounds.document_bytes_per_request = attachments::document_budget(limits, catalog);
    bounds
}

impl Data {
    pub(crate) fn apply_chat_details(
        &mut self,
        key: &Key,
        request: &AttachmentRequest,
        answer: Result<ChatDetails, String>,
    ) {
        Shown::apply(&mut self.attachment_details, |details| {
            let before = details.of(key);
            details.apply(key, request, answer);
            // The composer draws the attachment limits. The chat update
            // loop reads the message tool separately to rebuild its items.
            details.of(key) != before
        });
    }
}

impl Live {
    pub(crate) fn read_say_picture(&self, id: &str) -> Option<crate::chat::say_media::Read> {
        use alfonso_core::wire::artifacts::{self, Address};
        let consumer = self.document_consumer()?;
        let address = Address::Artifact(id.to_owned());
        Some(self.document_task(async move {
            let content =
                artifacts::read_bytes(alfonso_core::wire::conn::Conn::Here(consumer), &address)
                    .await
                    .ok()?;
            tokio::task::spawn_blocking(move || crate::chat::say_media::preview(content))
                .await
                .ok()
                .flatten()
        }))
    }

    /// Reads the thumbnails `due` names that are still due: the poll
    /// decides which pictures and videos in sight want one
    /// (`chat::files::thumbs_due`).
    pub fn read_chat_thumbs(&self, data: &mut Data, due: Vec<(Key, media::Name)>) {
        for (key, name) in due {
            let digest = name.held_as().to_owned();
            if !data.chat_thumbs.due(&digest, Instant::now()) {
                continue;
            }
            let Some(reached) = self.reach_chat(data, &key) else {
                continue;
            };
            data.chat_thumbs.reading(&digest);
            let (guard, out) = (reached.clone(), self.out.clone());
            self.spawn_reached(data, &reached, async move {
                let result = media::thumb(&guard.conn, &key, &name).await;
                out.change(move |data| {
                    if guard.current(data) {
                        data.chat_thumbs.landed(&digest, result, Instant::now());
                    }
                });
            });
        }
    }

    /// Reads the thumbnails of pictures returned by the call whose View tab is
    /// open, from the computer its chat is read from. The cache marks each
    /// digest before spawning, as for chat pictures.
    pub fn read_call_thumbs(&self, data: &mut Data, due: Vec<(Key, String)>) {
        for (key, digest) in due {
            if !data.chat_thumbs.due(&digest, Instant::now()) {
                continue;
            }
            let Some(reached) = self.reach_chat(data, &key) else {
                continue;
            };
            data.chat_thumbs.reading(&digest);
            let (guard, out) = (reached.clone(), self.out.clone());
            let name = media::Name::Digest(digest.clone());
            self.spawn_reached(data, &reached, async move {
                let result = media::thumb(&guard.conn, &key, &name).await;
                out.change(move |data| {
                    if guard.current(data) {
                        data.chat_thumbs.landed(&digest, result, Instant::now());
                    }
                });
            });
        }
    }

    /// Asks once per opening or model change for a hosted chat's own limits.
    /// A chat not yet hosted uses the catalog's facts instead.
    pub fn read_chat_attachment_limits<'a>(
        &self,
        data: &mut Data,
        shown: impl IntoIterator<Item = (&'a str, &'a Key)>,
    ) {
        if self.here_conn().is_none() {
            return;
        }
        let mut showing = HashSet::new();
        for (agent, key) in shown {
            if !showing.insert(key.clone()) {
                continue;
            }
            if data.transcripts.is_not_readable(key) {
                continue;
            }
            let model = model(data, agent, Some(key));
            if hosted(data, key) {
                if !data.attachment_details.due(key, &model) {
                    continue;
                }
                let Some(reached) = self.reach(data, agent) else {
                    continue;
                };
                // The details' fallback round is taken only if no newer
                // facts arrive while they are read.
                let Some(mark) = data.transcripts.facts_mark(key) else {
                    continue;
                };
                let request = Shown::quiet(&mut data.attachment_details).begin(key, model);
                let (guard, key, out) = (reached.clone(), key.clone(), self.out.clone());
                self.spawn_reached(data, &reached, async move {
                    let result = transcript::read_attachment_details(&guard.conn, &key).await;
                    out.change(move |data| {
                        if guard.current(data) {
                            data.apply_chat_read(&key, result, |data, result| {
                                if let Ok(details) = &result {
                                    let round = details.fallback.clone();
                                    data.update_transcript(&key, |held| {
                                        held.apply_fallback_read(&mark, round)
                                    });
                                }
                                data.apply_chat_details(&key, &request, result);
                            });
                        }
                    });
                });
            } else if let Some(model) = model {
                self.read_catalog(data, model);
            }
        }
        for key in data.chat_file_sessions.difference(&showing) {
            Shown::quiet(&mut data.attachment_details).released(key);
        }
        // Stored only when it changed: storing an equal set is a write.
        if *data.chat_file_sessions != showing {
            *data.chat_file_sessions = showing;
        }
    }

    /// Reads a model's catalog entry, whose limits say what a chat not yet
    /// hosted may attach.
    fn read_catalog(&self, data: &mut Data, model: (String, String)) {
        let Some(consumer) = self.consumer.get() else {
            return;
        };
        if model.0.is_empty() || model.1.is_empty() || !data.catalog.due(&model, Instant::now()) {
            return;
        }
        data.catalog.reading(model.clone());
        let (consumer, out) = (consumer.clone(), self.out.clone());
        self.runtime.spawn(async move {
            let result = catalog::read(&consumer, &model).await;
            out.change(move |data| data.catalog.read(model, result, Instant::now()));
        });
    }
}
