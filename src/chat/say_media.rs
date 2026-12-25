//! Inline previews keep display copies, in the app's one store of stored
//! pictures ([`crate::stored_pictures`]); pressing an item opens its
//! original.

use std::sync::mpsc::Receiver;

use alfonso_core::{
    attachments,
    history::Document,
    panes::say_media::{self as rules, Opens},
    wire::{artifacts::Content, transcript::SayMedia},
};
use rune::Tx;

use crate::{panes::document, shown::Shown, state::App, stored_pictures::PIXELS};

pub(crate) struct Preview {
    pub png: Vec<u8>,
    pub size: [u32; 2],
}

pub(crate) type Read = Receiver<Option<Preview>>;

#[cfg(test)]
pub(crate) type ReadFn = Box<dyn FnMut(&str) -> Read>;

pub(crate) fn preview(content: Content) -> Option<Preview> {
    let Content::Bytes { bytes, .. } = content else {
        return None;
    };
    let (png, size) = attachments::display_thumbnail_with_size(&bytes, PIXELS.0, PIXELS.1)?;
    Some(Preview { png, size })
}

/// A synthetic sample picture goes through the same display cache as a read.
pub(super) fn scene_picture(s: &mut App, id: &str, png: Vec<u8>, size: [u32; 2]) {
    Shown::quiet(&mut s.chat_files)
        .by_artifact
        .scene(id, png, size);
}

#[cfg(test)]
pub(crate) fn test_reads(s: &mut App, read: impl FnMut(&str) -> Read + 'static) {
    Shown::quiet(&mut s.chat_files).by_artifact.stand_in.said = Some(Box::new(read));
}

pub(super) fn open(s: &mut App, media: &SayMedia, tx: &mut Tx) {
    match rules::opens(media) {
        Some(Opens::Artifact(id)) => {
            document::open(s, Document::Artifact { id: id.into() }, Some(tx))
        }
        Some(Opens::Browser(url)) => document::web(s, url.into(), tx),
        None => {}
    }
}
