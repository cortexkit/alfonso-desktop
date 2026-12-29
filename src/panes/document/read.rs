//! A document read starts only once the view displaying it has drawn.

use std::{
    sync::{Arc, mpsc},
    time::Instant,
};

use alfonso_core::panes::document as rules;
use alfonso_core::panes::reader_timing::ReadSpan;
use alfonso_core::wire::{
    artifacts::{self, Address, Content, Described, ReadContent},
    conn::Conn,
    files, folders, media,
};
use alfonso_core::{history::Document, model::Ask};
use subc_client_rs::SubcConsumer;

use crate::source::reader_reads::ReadReply;

#[derive(Clone)]
pub(super) enum Reply {
    File(Arc<Vec<u8>>),
    Folder,
    ChatFile(String, Vec<u8>),
    Stored(Option<artifacts::Described>, Content),
    Link(artifacts::Described),
    Failed(String, bool),
    Sourced(Original, Box<Reply>),
}

#[derive(Clone)]
pub(super) enum Original {
    Stored(artifacts::OriginalFile),
    Chat(String),
}

impl Reply {
    pub(super) fn with_original(self, original: Option<Original>) -> Self {
        match original {
            Some(original) => Self::Sourced(original, Box::new(self)),
            None => self,
        }
    }

    pub(super) fn preview(&self) -> &Self {
        match self {
            Self::Sourced(_, reply) => reply,
            reply => reply,
        }
    }

    pub(super) fn absent() -> Self {
        Self::Failed(
            files::Failure::Other(alfonso_core::wire::reconnect::THERE_IS_NO_LINK.into()).words(),
            true,
        )
    }
}

impl crate::source::Live {
    /// The caller has checked the exact link and frozen the ask's file id.
    pub(super) fn read_paired_persona(
        &self,
        conn: Conn,
        address: Address,
        document: Document,
    ) -> mpsc::Receiver<ReadReply<Reply>> {
        self.document_task(async move {
            let mut span = None;
            // Only the opening may receive these bytes, even if the transfer
            // finishes after the review or its link has gone away.
            let value = stored(
                conn,
                address,
                None,
                &document,
                |_, _| {},
                Instant::now(),
                &mut span,
            )
            .await;
            ReadReply { value, span }
        })
    }

    /// `conn` is the connection a chat's file is read through, from
    /// [`Self::document_conn`], and `stored` the one a stored file is read
    /// through: to the computer that listed it.
    pub(super) fn read_document(
        &self,
        document: Document,
        address: Option<Address>,
        conn: Option<alfonso_core::wire::conn::Conn>,
        stored: Option<alfonso_core::wire::conn::Conn>,
        probe_folder: bool,
    ) -> Option<mpsc::Receiver<ReadReply<Reply>>> {
        let consumer = self.document_consumer()?;
        let conn = conn?;
        let keep = self.keep_document_read();
        Some(self.document_task(async move {
            let mut span = None;
            let value = fetch(
                consumer,
                conn,
                stored,
                document,
                address,
                probe_folder,
                keep,
                &mut span,
            )
            .await;
            ReadReply { value, span }
        }))
    }

    /// Reads what stored artifact `id` is, from the computer that listed it.
    pub(super) fn describe_document(
        &self,
        data: &crate::source::Data,
        id: String,
    ) -> Option<mpsc::Receiver<Option<Described>>> {
        let conn = self.files_conn(data, data.artifact_computer(&id))?;
        Some(self.document_task(async move { artifacts::fetch_described(&conn, &id).await.ok() }))
    }

    pub(super) fn read_folder(
        &self,
        data: &mut crate::source::Data,
        document: &Document,
        path: String,
    ) -> Option<mpsc::Receiver<Result<folders::Listing, folders::Failure>>> {
        let consumer = self.document_consumer()?;
        self.document_conn(data, document)?;
        Some(self.document_task(async move { folders::fetch(consumer, &path).await }))
    }

    /// The connection `document` is read through: a chat's file comes from
    /// the computer its Alfonso is read from, anything else from this one.
    pub(super) fn document_conn(
        &self,
        data: &mut crate::source::Data,
        document: &Document,
    ) -> Option<alfonso_core::wire::conn::Conn> {
        match document {
            Document::ChatFile { chat, .. } => Some(self.reach_chat(data, chat)?.conn),
            _ => self.here_conn(),
        }
    }
}

/// `apart` as in [`rules::attachment_address`].
pub(super) fn address(document: &Document, asks: &[Ask], apart: bool) -> Option<Address> {
    match document {
        Document::Artifact { id } => Some(Address::Artifact(id.clone())),
        Document::Changes { media } => Some(Address::Artifact(media.artifact.clone()?)),
        _ => rules::attachment_address(document, asks, apart),
    }
}

/// A question supplies the file's title and path, so reading its attachment
/// skips artifact.get. Keep those facts with the verified bytes for an ID-only
/// link. The type and size come from the file itself, not the question.
pub(super) fn attachment_description(
    document: &Document,
    original: &artifacts::OriginalFile,
) -> Option<Described> {
    let Document::Attachment {
        title, source_path, ..
    } = document
    else {
        return None;
    };
    if title.trim().is_empty() {
        return None;
    }
    Some(Described {
        kind: "file".into(),
        title: title.clone(),
        source_path: source_path.clone(),
        mime: original.mime.clone(),
        byte_count: Some(original.size),
        made_by: None,
        url: None,
    })
}

pub(super) fn stored_reply(
    result: Result<ReadContent, String>,
    described: Option<Described>,
    document: &Document,
    keep: impl FnOnce(ReadContent, Option<Described>),
) -> Reply {
    match result {
        Ok(read) => {
            if read.verified() {
                let metadata = described.clone().or_else(|| {
                    read.original()
                        .and_then(|file| attachment_description(document, file))
                });
                keep(read.clone(), metadata);
            }
            let original = read.original().cloned().map(Original::Stored);
            Reply::Stored(described, read.into_content()).with_original(original)
        }
        Err(reason) => Reply::Failed(reason, true),
    }
}

async fn stored(
    conn: Conn,
    address: Address,
    described: Option<artifacts::Described>,
    document: &Document,
    keep: impl FnOnce(ReadContent, Option<Described>),
    sent: Instant,
    span: &mut Option<ReadSpan>,
) -> Reply {
    let result = match (&described, document) {
        (Some(file), _) => {
            artifacts::read_preview(conn, &address, &file.title, Some(&file.mime)).await
        }
        (None, Document::Attachment { title, mime, .. }) => {
            artifacts::read_preview(conn, &address, title, mime.as_deref()).await
        }
        _ => artifacts::read_content(conn, &address).await,
    };
    // The verified-cache update can wake the window too; timestamp the bytes
    // before either that update or the document's own reply leaves the worker.
    *span = Some(ReadSpan {
        sent,
        received: Instant::now(),
    });
    stored_reply(result, described, document, keep)
}

#[allow(clippy::too_many_arguments)]
async fn fetch(
    consumer: Arc<SubcConsumer>,
    conn: Conn,
    stored_conn: Option<Conn>,
    document: Document,
    address: Option<Address>,
    probe_folder: bool,
    keep: impl FnOnce(ReadContent, Option<Described>),
    span: &mut Option<ReadSpan>,
) -> Reply {
    if let Document::File { path, .. } = &document {
        return match files::fetch(consumer, path, None).await {
            Ok(file) => Reply::File(file.bytes),
            Err(files::Failure::NotAFile) if probe_folder => Reply::Folder,
            Err(failed) => {
                let (words, retry) = rules::file_failure(failed);
                Reply::Failed(words, retry)
            }
        };
    }
    if let Document::ChatFile {
        chat,
        sha256,
        name,
        mime,
    } = &document
    {
        return match media::full_for_reader(&conn, chat, sha256, media::FULL_LIMIT).await {
            Ok((stored_mime, (mime, bytes))) => {
                Reply::ChatFile(mime, bytes).with_original(Some(Original::Chat(stored_mime)))
            }
            Err(failed) => {
                let (words, retry) = rules::chat_file_failure(&failed, name, mime.as_deref());
                Reply::Failed(words, retry)
            }
        };
    }
    let Some(address) = address else {
        return Reply::absent();
    };
    let Some(from) = stored_conn else {
        return Reply::absent();
    };
    let sent = Instant::now();
    // The card names the diff already; no description read is needed.
    if matches!(document, Document::Changes { .. }) {
        return stored(from, address, None, &document, keep, sent, span).await;
    }
    let described = match &address {
        // The question has said what its file is.
        Address::Artifact(_) if matches!(document, Document::Attachment { .. }) => None,
        Address::Artifact(id) | Address::AskArtifact { artifact: id, .. } => {
            match artifacts::fetch_described(&from, id).await {
                Ok(described) if described.kind == "link" => return Reply::Link(described),
                Ok(described) => Some(described),
                Err(reason) => return Reply::Failed(reason, true),
            }
        }
        _ => None,
    };
    stored(from, address, described, &document, keep, sent, span).await
}
