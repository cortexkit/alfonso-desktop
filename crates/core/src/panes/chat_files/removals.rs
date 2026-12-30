//! Unsaved undo and redo for the things taken out of a message box.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::attachments::Staged;
use crate::drafts::Draft;
use crate::panes::room::quote_box::{Quoted, join_words};
use crate::wire::outbox::SavedFile;

pub const COUNT: usize = 10;
const BYTES: usize = 64 * 1024 * 1024;

/// A pending file goes back through the same preparation as a new one.
#[derive(Clone, Debug)]
pub enum Source {
    Path(PathBuf),
    Paste { name: String, bytes: Arc<[u8]> },
}

impl Source {
    pub fn name(&self) -> String {
        match self {
            Self::Path(path) => super::file_name(path, "file"),
            Self::Paste { name, .. } => name.clone(),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Item {
    File { index: usize, file: Staged },
    Lost { index: usize, file: SavedFile },
    Waiting { index: usize, source: Source },
    Restoring { place: u64, source: Source },
    Quote(Quote),
}

impl Item {
    fn bytes(&self) -> usize {
        match self {
            Self::File { file, .. } => file.bytes.len(),
            Self::Lost { file, .. } => file.bytes().len(),
            Self::Waiting {
                source: Source::Paste { bytes, .. },
                ..
            }
            | Self::Restoring {
                source: Source::Paste { bytes, .. },
                ..
            } => bytes.len(),
            _ => 0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Quote {
    pub id: u64,
    pub index: usize,
    pub quoted: Quoted,
    pub right: String,
}

impl Quote {
    pub fn new(index: usize, quoted: Quoted, right: String) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            index,
            quoted,
            right,
        }
    }

    /// Splits the field at the removal's seam. If typing history couldn't
    /// take the words back to the seam, keep the current words, not an old copy.
    pub fn split(&self, joined: &str) -> (String, String) {
        let (original, seam) = join_words(&self.quoted.before, &self.right);
        if original == joined {
            return (self.quoted.before.clone(), self.right.clone());
        }
        let mut at = seam.min(joined.len());
        while !joined.is_char_boundary(at) {
            at -= 1;
        }
        (joined[..at].into(), joined[at..].into())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Undo,
    Redo,
}

#[derive(Debug)]
struct Entry {
    id: u64,
    words: Draft,
    item: Item,
}

/// Shared with the draft where several windows edit one message. Only the
/// typing history belongs to an editor; nothing here goes into the drafts file.
#[derive(Debug, Default)]
pub struct History {
    undone: Vec<Entry>,
    removed: VecDeque<Entry>,
    last: u64,
}

impl History {
    pub fn record(&mut self, words: Draft, item: Item) {
        self.undone.clear();
        self.last += 1;
        self.removed.push_back(Entry {
            id: self.last,
            words,
            item,
        });
        self.trim();
    }

    fn trim(&mut self) {
        while self.removed.len() + self.undone.len() > COUNT
            || self
                .removed
                .iter()
                .chain(&self.undone)
                .map(|entry| entry.item.bytes())
                .sum::<usize>()
                > BYTES
        {
            let redo = self
                .undone
                .iter()
                .enumerate()
                .min_by_key(|(_, entry)| entry.id);
            if let Some((at, entry)) = redo
                && self.removed.front().is_none_or(|first| first.id > entry.id)
            {
                self.undone.remove(at);
            } else {
                self.removed.pop_front();
            }
        }
    }

    /// A matching removal precedes a text edit. Only Undo falls back to a
    /// removal after the active field runs out of text history.
    pub fn next(&self, step: Step, words: &Draft, can_type: bool) -> Option<(u64, &Item)> {
        let entry = match step {
            Step::Undo => self.removed.back()?,
            Step::Redo => self.undone.last()?,
        };
        (&entry.words == words || (step == Step::Undo && !can_type))
            .then_some((entry.id, &entry.item))
    }

    /// Moves a step only after the box changed. A refused restore leaves the
    /// step where it was, so the person can make room and try Undo again.
    pub fn did(&mut self, step: Step, id: u64, words: Draft, item: Item) {
        let entry = Entry { id, words, item };
        match step {
            Step::Undo if self.removed.back().is_some_and(|top| top.id == id) => {
                self.removed.pop_back();
                self.undone.push(entry);
            }
            Step::Redo if self.undone.last().is_some_and(|top| top.id == id) => {
                self.undone.pop();
                self.removed.push_back(entry);
                self.trim();
            }
            _ => {}
        }
    }

    pub fn clear(&mut self) {
        self.undone.clear();
        self.removed.clear();
    }

    /// Once the file finishes, Redo takes the ready file rather than the
    /// placeholder. A failed preparation puts the original removal back.
    pub(super) fn prepared(&mut self, place: u64, item: Item, ready: bool) {
        let Some(at) = self.undone.iter().position(
            |entry| matches!(&entry.item, Item::Restoring { place: p, .. } if *p == place),
        ) else {
            return;
        };
        if ready {
            self.undone[at].item = item;
        } else {
            let mut entry = self.undone.remove(at);
            entry.item = item;
            let at = self.removed.partition_point(|other| other.id < entry.id);
            self.removed.insert(at, entry);
        }
        self.trim();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(text: &str) -> Draft {
        Draft {
            text: text.into(),
            ..Draft::default()
        }
    }

    fn waiting(index: usize, bytes: Arc<[u8]>) -> Item {
        Item::Waiting {
            index,
            source: Source::Paste {
                name: "photo.png".into(),
                bytes,
            },
        }
    }

    #[test]
    fn chat_files_history_evicts_the_oldest_removals_at_both_limits() {
        let mut history = History::default();
        let words = draft("Words");
        for index in 0..12 {
            history.record(words.clone(), waiting(index, Arc::from([])));
        }
        for index in (2..12).rev() {
            let (id, item) = history.next(Step::Undo, &words, true).unwrap();
            assert!(matches!(item, Item::Waiting { index: at, .. } if *at == index));
            history.did(Step::Undo, id, words.clone(), item.clone());
        }
        assert!(history.next(Step::Undo, &words, false).is_none());

        let bytes: Arc<[u8]> = vec![0; BYTES / 2].into();
        for index in 0..3 {
            history.record(words.clone(), waiting(index, bytes.clone()));
        }
        assert_eq!(history.removed.len(), 2);
        assert!(matches!(
            history.removed[0].item,
            Item::Waiting { index: 1, .. }
        ));
        assert!(history.undone.is_empty());
        history.clear();
        assert!(history.next(Step::Undo, &words, false).is_none());
        assert!(history.next(Step::Redo, &words, false).is_none());
    }

    #[test]
    fn chat_files_history_leaves_typing_first_until_the_words_match_or_the_editor_runs_out() {
        let mut history = History::default();
        let original = draft("Before");
        let edited = draft("Before and after");
        history.record(original.clone(), waiting(0, Arc::from([1])));
        assert!(history.next(Step::Undo, &edited, true).is_none());
        assert!(history.next(Step::Undo, &original, true).is_some());
        let (id, item) = history.next(Step::Undo, &edited, false).unwrap();
        // A refusal doesn't advance history. After restoring, the words of
        // the successful Undo, not those from the original click, guide Redo.
        assert_eq!(history.next(Step::Undo, &edited, false).unwrap().0, id);
        history.did(Step::Undo, id, edited.clone(), item.clone());
        assert!(history.next(Step::Undo, &edited, false).is_none());
        assert!(history.next(Step::Redo, &original, false).is_none());
        assert_eq!(history.next(Step::Redo, &edited, true).unwrap().0, id);
    }
}
