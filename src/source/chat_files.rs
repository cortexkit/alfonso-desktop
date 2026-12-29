//! The facts the chat box needs from the model catalog and the chat host.

use std::time::Instant;

use alfonso_core::attachments::{self, Bounds};
use alfonso_core::wire::catalog;
use alfonso_core::wire::media;
use alfonso_core::wire::quick_chat::listed_session;
use alfonso_core::wire::transcript::{Key, Readable};

use super::{Data, Live};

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
    let chat = data.chat_now(key)?;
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

fn hosted(data: &Data, agent: &str, key: &Key) -> bool {
    data.chat_list(key).is_some() && data.fonso_readable(agent, key) == Readable::Ready
}

pub fn bounds(data: &Data, agent: &str) -> Bounds {
    let key = data.chat_of(agent);
    let now = key.as_ref().and_then(|key| data.chat_now(key));
    // What the chat itself says of the model and the runner it has now.
    let limits = now.and_then(|now| now.attachments);
    let catalog =
        model(data, agent, key.as_ref()).and_then(|model| data.catalog.attachments(&model));
    let mut bounds = match &key {
        Some(key) if hosted(data, agent, key) => attachments::occipital_bounds(limits),
        Some(_) => attachments::bounds(catalog),
        None => attachments::bounds(None),
    };
    bounds.document_bytes_per_request = attachments::document_budget(limits, catalog);
    bounds
}

impl Live {
    /// Reads picture `id` a `say` sends, from the computer that stores it, and
    /// says of a failed read whether it may go through later.
    pub(crate) fn read_say_picture(
        &self,
        data: &Data,
        id: &str,
    ) -> Option<crate::chat::say_media::Read> {
        use crate::chat::say_media;
        use alfonso_core::wire::artifacts::{self, Address};
        let conn = self.files_conn(data, data.artifact_computer(id))?;
        let address = Address::Artifact(id.to_owned());
        Some(self.document_task(async move {
            let result = artifacts::read_bytes(conn, &address).await;
            tokio::task::spawn_blocking(move || say_media::read(result))
                .await
                .unwrap_or(Err(say_media::Missing::ForGood))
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
                    } else if listed_session(&key) != key.1 {
                        // No window shows the quick session any more. A picture
                        // is held by its digest for every chat, so the next one
                        // that shows it must be able to ask.
                        data.chat_thumbs.let_go(&digest);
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
                    } else if listed_session(&key) != key.1 {
                        // No window shows the quick session any more. A picture
                        // is held by its digest for every chat, so the next one
                        // that shows it must be able to ask.
                        data.chat_thumbs.let_go(&digest);
                    }
                });
            });
        }
    }

    /// Reads what the catalog says of the model of each chat in `shown` that isn't
    /// hosted yet. One that is says its own limits.
    pub fn read_chat_attachment_limits<'a>(
        &self,
        data: &mut Data,
        shown: impl IntoIterator<Item = (&'a str, &'a Key)>,
    ) {
        if self.here_conn().is_none() {
            return;
        }
        for (agent, key) in shown {
            let readable = data.fonso_readable(agent, key);
            if readable != Readable::NotReadable
                && !hosted(data, agent, key)
                && let Some(model) = model(data, agent, Some(key))
            {
                self.read_catalog(data, model);
            }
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
