use super::removals::{Item, Source};
use super::{
    Bounds, ChatFiles, Stage, Staged, Target, attachments, document_bytes, quick_file_refusal,
};
use std::sync::Arc;

pub struct Restore<'a> {
    pub target: Target<'a>,
    pub bounds: Bounds,
    pub model: &'a str,
    pub quick: bool,
}

pub(super) fn count_note(bounds: Bounds, image: bool, n: usize) -> String {
    let limit = if image {
        bounds.images
    } else {
        bounds.other_files
    };
    let kind = if bounds.images == bounds.other_files {
        "files"
    } else if image {
        "images"
    } else {
        "other files"
    };
    format!(
        "A message carries up to {limit} {kind}, so {n} {} left out.",
        if n == 1 { "was" } else { "were" }
    )
}

impl ChatFiles {
    /// Takes a tray item by its displayed position: ready, missing, then waiting.
    pub fn take_item(&mut self, index: usize) -> Option<Item> {
        if index < self.staged.len() {
            self.note = None;
            return Some(Item::File {
                index,
                file: self.staged.remove(index),
            });
        }
        let index = index - self.staged.len();
        if index < self.lost.len() {
            return Some(Item::Lost {
                index,
                file: self.lost.remove(index),
            });
        }
        let place = self.waiting.get(index - self.lost.len())?.id;
        self.take_waiting(place)
    }

    pub fn take_waiting(&mut self, place: u64) -> Option<Item> {
        let at = self.waiting.iter().position(|held| held.id == place)?;
        let held = self.waiting.remove(at);
        self.note = None;
        Some(Item::Waiting {
            index: self.staged.len() + at,
            source: held.source,
        })
    }

    /// Redo names the restored file by its bytes, not a possibly re-used slot.
    pub fn take_again(&mut self, item: &Item) -> Option<Item> {
        match item {
            Item::File { index, file } => {
                let same = |other: &Staged| Arc::ptr_eq(&other.bytes, &file.bytes);
                let at = self
                    .staged
                    .get(*index)
                    .filter(|other| same(other))
                    .map(|_| *index)
                    .or_else(|| self.staged.iter().position(same))?;
                self.take_item(at)
            }
            Item::Lost { index, file } => {
                let at = self
                    .lost
                    .get(*index)
                    .filter(|other| *other == file)
                    .map(|_| *index)
                    .or_else(|| self.lost.iter().position(|other| other == file))?;
                self.take_item(self.staged.len() + at)
            }
            Item::Restoring { place, .. } => self.take_waiting(*place),
            _ => None,
        }
    }

    fn check_count(&mut self, bounds: Bounds, image: bool) -> bool {
        let (images, others) = self.occupied();
        if (image && images >= bounds.images) || (!image && others >= bounds.other_files) {
            self.note = Some(count_note(bounds, image, 1));
            false
        } else {
            true
        }
    }

    fn check_type(&mut self, rules: &Restore<'_>, name: &str, mime: &str, prepared: bool) -> bool {
        if rules.target.accepts.is_some_and(|types| {
            !types.iter().any(|kind| {
                kind == mime
                    || ((!prepared || rules.quick)
                        && kind.starts_with("image/")
                        && mime.starts_with("image/"))
            })
        }) {
            self.note = Some(if rules.quick {
                quick_file_refusal(name)
            } else {
                rules.target.type_note(name)
            });
            false
        } else {
            true
        }
    }

    pub fn restore_file(&mut self, index: usize, file: Staged, rules: &Restore<'_>) -> bool {
        if !self.check_type(rules, &file.name, &file.mime, true)
            || !self.check_count(rules.bounds, file.mime.starts_with("image/"))
        {
            return false;
        }
        if let Some(limit) = rules.bounds.document_bytes_per_request
            && let Some(size) = document_bytes(&file)
            && self.staged.iter().filter_map(document_bytes).sum::<u128>() + size
                > u128::from(limit)
        {
            self.note = Some(attachments::document_budget_note(limit, rules.model));
            return false;
        }
        self.staged.insert(index.min(self.staged.len()), file);
        self.note = None;
        true
    }

    pub fn restore_pending_file(
        &mut self,
        index: usize,
        source: Source,
        rules: &Restore<'_>,
    ) -> Option<u64> {
        let name = source.name();
        let mime = attachments::mime_of(&name);
        let image = mime.starts_with("image/");
        if !self.check_type(rules, &name, mime, false) || !self.check_count(rules.bounds, image) {
            return None;
        }
        let at = index
            .saturating_sub(self.staged.len())
            .min(self.waiting.len());
        let place = self.wait_for(name, Stage::Preparing { image }, source);
        let held = self.waiting.pop().expect("just reserved");
        self.waiting.insert(at, held);
        self.note = None;
        Some(place)
    }

    pub fn finish_restore(
        &mut self,
        place: u64,
        index: usize,
        file: Result<Staged, String>,
        rules: &Restore<'_>,
    ) -> bool {
        let Some(waiting) = self.take_waiting(place) else {
            return false;
        };
        let restored = match file {
            Ok(file) if self.restore_file(index, file.clone(), rules) => {
                Some(Item::File { index, file })
            }
            Ok(_) => None,
            Err(reason) => {
                self.note = Some(reason);
                None
            }
        };
        let ready = restored.is_some();
        self.removals
            .prepared(place, restored.unwrap_or(waiting), ready);
        true
    }
}
