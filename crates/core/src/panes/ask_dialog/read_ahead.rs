//! Which files of the asks that wait on the person are read before anybody
//! opens one, so that an ask opens with its pictures in place, and an
//! attached picture opens at once. Each app reads them and keeps them.

use std::collections::HashSet;

use crate::model::{Ask, Attached, Photo};
use crate::wire::artifacts::{Kind, MAX_BYTES, kind_for};

use super::photos::{Preview, Tile, tile, title};

/// At most this many files are read ahead for all waiting asks together. An
/// ask rarely has more than four pictures, so this covers the newest few
/// asks, and their small copies take about half of what the app keeps of
/// pictures in memory.
pub const FILES: usize = 12;
/// At most this many bytes, as the asks state them.
pub const BYTES: u64 = 24 * 1024 * 1024;
/// What a file counts for when its ask doesn't state its size: more than a
/// usual screenshot takes.
const UNSTATED: u64 = 2 * 1024 * 1024;
/// How many are read at the same time.
pub const AT_ONCE: usize = 2;

/// What of a file is needed before its ask is opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Needs {
    /// The dialog draws it: a small copy, which can come from the cache
    /// folder as well.
    Picture,
    /// The dialog names it, and a press opens the whole file, which is the
    /// ask's attachment at this place.
    Whole { index: usize },
}

/// One file to read ahead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    pub ask: String,
    pub artifact: String,
    pub name: String,
    pub needs: Needs,
}

/// When the ask last asked for attention: when it was filed, or when its
/// thread last grew.
fn newest(ask: &Ask) -> i64 {
    ask.thread
        .iter()
        .map(|entry| entry.at_ms)
        .chain([ask.at])
        .max()
        .unwrap_or(ask.at)
}

/// The files to read ahead for `asks`, the asks that wait on the person, in
/// the order to read them: the newest ask first, and in it the newest of the
/// thread first, because the dialog opens at the thread's end. The list ends
/// at the first file that would pass [`FILES`] or [`BYTES`], so an older ask
/// never takes the room of a newer one. A file larger than the app reads is
/// left out.
pub fn wanted(asks: &[Ask]) -> Vec<File> {
    let mut order: Vec<&Ask> = asks.iter().collect();
    order.sort_by(|a, b| newest(b).cmp(&newest(a)).then_with(|| b.id.cmp(&a.id)));
    let mut seen = HashSet::new();
    let mut files = Vec::new();
    let mut bytes = 0;
    for (file, size) in order.into_iter().flat_map(of) {
        let size = size.unwrap_or(UNSTATED);
        // The same file can stand in the thread and among the attachments:
        // each needs its own read.
        if size > MAX_BYTES || !seen.insert((file.artifact.clone(), file.needs == Needs::Picture)) {
            continue;
        }
        bytes += size;
        if files.len() == FILES || bytes > BYTES {
            break;
        }
        files.push(file);
    }
    files
}

/// What `ask` shows, with the size it states for each.
fn of(ask: &Ask) -> impl Iterator<Item = (File, Option<u64>)> {
    let drawn = ask
        .thread
        .iter()
        .rev()
        .flat_map(|entry| &entry.attachments)
        .chain(&ask.answer_attachments)
        .filter(|photo| tile(photo.mime.as_deref(), Preview::Unheld) == Tile::Frame)
        .map(|photo: &Photo| {
            let file = File {
                ask: ask.id.clone(),
                artifact: photo.artifact_id.clone(),
                name: title(photo).to_owned(),
                needs: Needs::Picture,
            };
            (file, photo.byte_count)
        });
    let attached = ask.attachments.iter().filter_map(|attachment| {
        let Attached::File {
            artifact,
            mime,
            bytes,
            ..
        } = &attachment.what
        else {
            return None;
        };
        let mime = mime.as_deref().unwrap_or_default();
        (kind_for("file", mime, &attachment.title) == Kind::Image).then(|| {
            let file = File {
                ask: ask.id.clone(),
                artifact: artifact.clone(),
                name: attachment.title.clone(),
                needs: Needs::Whole {
                    index: attachment.index,
                },
            };
            (file, *bytes)
        })
    });
    drawn.chain(attached)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Attachment, ThreadEntry};

    fn photo(id: &str, mime: Option<&str>, bytes: Option<u64>) -> Photo {
        Photo {
            artifact_id: id.into(),
            title: format!("{id}.png"),
            mime: mime.map(str::to_owned),
            byte_count: bytes,
            width: None,
            height: None,
        }
    }

    fn entry(at_ms: i64, photos: Vec<Photo>) -> ThreadEntry {
        ThreadEntry {
            who: "user".into(),
            text: "The map.".into(),
            at_ms,
            attachments: photos,
            delivered_ms: None,
        }
    }

    fn attached(index: usize, id: &str, mime: &str, bytes: u64) -> Attachment {
        Attachment {
            index,
            title: id.into(),
            what: Attached::File {
                artifact: id.into(),
                mime: Some(mime.into()),
                bytes: Some(bytes),
                source_path: None,
                attached_at_ms: None,
                earlier: Vec::new(),
            },
        }
    }

    fn ask(id: &str, at: i64) -> Ask {
        let mut ask = crate::model::Model::sample(0).asks[0].clone();
        ask.id = id.into();
        ask.at = at;
        ask.attachments = Vec::new();
        ask.thread = Vec::new();
        ask.answer_attachments = Vec::new();
        ask
    }

    fn ids(files: &[File]) -> Vec<&str> {
        files.iter().map(|file| file.artifact.as_str()).collect()
    }

    #[test]
    fn the_newest_ask_is_read_first_and_the_newest_of_its_thread() {
        let mut old = ask("old", 10);
        old.thread = vec![entry(20, vec![photo("old", None, None)])];
        // Filed first, and its thread grew last.
        let mut grown = ask("grown", 5);
        grown.thread = vec![
            entry(6, vec![photo("grown-first", Some("image/png"), Some(10))]),
            entry(90, vec![photo("grown-last", Some("image/jpeg"), Some(10))]),
        ];
        grown.answer_attachments = vec![photo("grown-answer", None, None)];
        let mut new = ask("new", 80);
        new.attachments = vec![
            attached(0, "notes", "text/markdown", 10),
            attached(3, "plan", "image/png", 10),
        ];
        let files = wanted(&[old, grown, new]);
        assert_eq!(
            ids(&files),
            ["grown-last", "grown-first", "grown-answer", "plan", "old"]
        );
        assert_eq!(files[0].needs, Needs::Picture);
        assert_eq!(files[3].needs, Needs::Whole { index: 3 });
        assert_eq!(files[3].ask, "new");
    }

    #[test]
    fn files_read_ahead_are_bounded_by_number_and_bytes() {
        let mut many = ask("many", 1);
        let photos = (0..FILES + 5).map(|at| photo(&format!("p{at}"), None, Some(1)));
        many.thread = vec![entry(2, photos.collect())];
        assert_eq!(wanted(std::slice::from_ref(&many)).len(), FILES);

        let mut large = ask("large", 50);
        let photos = (0..5).map(|at| photo(&format!("l{at}"), None, Some(7 * 1024 * 1024)));
        large.thread = vec![entry(51, photos.collect())];
        assert_eq!(
            ids(&wanted(&[many, large])),
            ["l0", "l1", "l2"],
            "an older ask doesn't fill the room a newer one left"
        );
    }

    #[test]
    fn a_file_is_left_out_when_no_picture_or_larger_than_the_app_reads() {
        let mut one = ask("one", 1);
        one.thread = vec![entry(
            2,
            vec![
                photo("letter", Some("application/pdf"), Some(10)),
                photo("huge", Some("image/png"), Some(MAX_BYTES + 1)),
                photo("shown", None, None),
                photo("shown", None, None),
            ],
        )];
        assert_eq!(ids(&wanted(&[one])), ["shown"]);
        assert!(wanted(&[]).is_empty());
    }
}
