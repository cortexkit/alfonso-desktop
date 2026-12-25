//! Permissions that count on several of the person's computers at once, as
//! an approval card and a package's review show them before the press that
//! gives them. The person signs such a permission, so what stands beside
//! the button is the sentence of what gets signed and the computers it
//! counts on, never only the asking module's own label.
//!
//! These are plain values: the sentences and the computers' names are given
//! to this module, which says how they stand together and when a button may
//! be pressed. Nothing here asks for them, signs or sends.

use std::collections::{BTreeMap, BTreeSet};

use crate::wire::card_picks::Selections;

/// Whether the app shows permissions that count on several computers. Off:
/// nothing reads or signs them yet. A test or a named picture shows its own
/// made-up ones ([`Switched::sample`]).
pub const OFFERED: bool = false;

/// Something shown only while [`OFFERED`], or as a sample.
#[derive(Clone, Debug)]
pub struct Switched<T> {
    held: Option<T>,
    sample: bool,
}

impl<T> Default for Switched<T> {
    fn default() -> Self {
        Self {
            held: None,
            sample: false,
        }
    }
}

impl<T> Switched<T> {
    /// Made-up content, shown whether or not the app offers the real one.
    pub fn sample(held: T) -> Self {
        Self {
            held: Some(held),
            sample: true,
        }
    }

    pub fn get(&self) -> Option<&T> {
        self.held.as_ref().filter(|_| OFFERED || self.sample)
    }

    pub fn get_mut(&mut self) -> Option<&mut T> {
        self.held.as_mut().filter(|_| OFFERED || self.sample)
    }
}

/// `items` as a sentence lists them: "a", "a and b", "a, b and c".
fn listed(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [before @ .., last] => format!("{} and {last}", before.join(", ")),
    }
}

/// The computers a permission counts on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Computers {
    /// The names of those `asked` knows.
    pub names: Vec<String>,
    /// How many more there are, which `asked` has no name for.
    pub unknown: usize,
    /// The computer whose names these are.
    pub asked: String,
}

impl Computers {
    /// The computers in words: "studio and laptop", or "studio, laptop and
    /// 1 computer that studio doesn't know". Every computer is named or
    /// counted; none is folded into "all computers".
    pub fn words(&self) -> String {
        let mut items = self.names.clone();
        if self.unknown > 0 {
            let computers = if self.unknown == 1 {
                "computer"
            } else {
                "computers"
            };
            items.push(format!(
                "{} {computers} that {} doesn\u{2019}t know",
                self.unknown, self.asked
            ));
        }
        listed(&items)
    }
}

/// Whom a permission is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Who {
    /// The Fonsos with these ids, in the order the sentence names them.
    Fonsos(Vec<String>),
    /// Every Fonso, now and later.
    Everyone,
}

impl Who {
    /// The most Fonsos that stand with their pictures before a sentence.
    const PICTURED: usize = 3;

    /// The ids of the Fonsos to picture, and how many more there are. For
    /// every Fonso there is nobody to picture.
    pub fn pictured(&self) -> (&[String], usize) {
        match self {
            Self::Fonsos(ids) => {
                let shown = ids.len().min(Self::PICTURED);
                (&ids[..shown], ids.len() - shown)
            }
            Self::Everyone => (&[], 0),
        }
    }
}

/// One permission in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sentence {
    pub words: String,
    /// None where it isn't known, so no picture stands for a wrong Fonso.
    pub who: Option<Who>,
    /// The full name of the plugin for the service the words name; none
    /// when they name none.
    pub service: Option<String>,
}

/// One line of what gets signed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    /// A sentence, with whom it is about.
    Permission { words: String, who: Option<Who> },
    /// The computers that all the sentences above it count on.
    Computers(String),
}

impl Line {
    pub fn words(&self) -> &str {
        match self {
            Self::Permission { words, .. } | Self::Computers(words) => words,
        }
    }
}

/// What gets signed: a sentence for each permission, and the computers they
/// count on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Said {
    pub sentences: Vec<Sentence>,
    pub computers: Computers,
}

impl Said {
    /// The lines this stands in. One sentence and its computers share one
    /// line. Several stand under each other, and the computers, the same
    /// for all of them, once on a line of their own.
    pub fn lines(&self) -> Vec<Line> {
        let computers = self.computers.words();
        match self.sentences.as_slice() {
            [] => Vec::new(),
            [one] => vec![Line::Permission {
                words: format!("{} \u{b7} on {computers}", one.words.trim_end_matches('.')),
                who: one.who.clone(),
            }],
            several => several
                .iter()
                .map(|one| Line::Permission {
                    words: one.words.clone(),
                    who: one.who.clone(),
                })
                .chain([Line::Computers(format!("On {computers}"))])
                .collect(),
        }
    }
}

/// Why a lasting answer can't be signed right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocked {
    /// This computer can't approve anything yet.
    NotSetUp {
        /// The card has an answer that allows it once, which sets this
        /// computer up as well.
        once_sets_up: bool,
    },
}

impl Blocked {
    fn words(self) -> &'static str {
        match self {
            Self::NotSetUp {
                once_sets_up: false,
            } => "Approvals aren\u{2019}t set up on this computer yet.",
            Self::NotSetUp { once_sets_up: true } => {
                "Approvals aren\u{2019}t set up on this computer yet. Allow it once, and that sets \
                 them up."
            }
        }
    }
}

/// The end of the line under the first everyday permission: the check that
/// gives it also lets later ones be given by the press alone.
pub const PRESS_ENOUGH: &str = "From then on, a press is enough for everyday permissions.";

/// One answer of a card that gives lasting permissions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub said: Said,
    /// The press asks this computer to check that it's the person.
    pub checks: bool,
    /// This check also lets later everyday permissions go without one.
    pub press_enough_after: bool,
    pub blocked: Option<Blocked>,
}

/// What stands under a lasting answer's label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Under {
    pub lines: Vec<String>,
    /// The lines say why the answer can't be pressed, so they stay readable
    /// while the rest of the row is dimmed.
    pub reason: bool,
}

impl Answer {
    /// Whether the row carries the mark for the computer's check.
    pub fn shows_check(&self) -> bool {
        self.checks && self.blocked.is_none()
    }

    pub fn under(&self) -> Under {
        if let Some(blocked) = self.blocked {
            return Under {
                lines: vec![blocked.words().into()],
                reason: true,
            };
        }
        let mut lines: Vec<String> = self
            .said
            .lines()
            .iter()
            .map(|line| line.words().to_owned())
            .collect();
        if self.press_enough_after
            && let Some(last) = lines.last_mut()
        {
            last.push_str(". ");
            last.push_str(PRESS_ENOUGH);
        }
        Under {
            lines,
            reason: false,
        }
    }
}

/// What the block says while its first sentences are being prepared.
pub const PREPARING: &str = "Preparing the permissions\u{2026}";
/// What it says when they couldn't be.
pub const NOT_PREPARED: &str = "Couldn\u{2019}t prepare the permissions.";
pub const TRY_AGAIN: &str = "Try again";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Step {
    /// Nothing that signs is ticked.
    #[default]
    Nothing,
    /// The sentences for the ticks as they stand are being prepared.
    Reading,
    Ready,
    Failed,
}

/// What a card's or a review's ticks sign, for lists whose ticks give
/// lasting permissions, such as "Which Fonsos may use Gmail?".
///
/// The sentences are prepared again after every change of a tick. Until
/// those for exactly the ticks on screen are there, the main button waits,
/// so it never signs words the person hasn't had before them.
#[derive(Clone, Debug, Default)]
pub struct Signs {
    /// The keys of the lists whose ticks sign.
    lists: BTreeSet<String>,
    /// The ticks the sentences are for, with the digest that tells the
    /// lists they were made on from later ones.
    ticked: Option<(String, BTreeSet<(String, String)>)>,
    /// The number of the latest preparation: an answer to an earlier one
    /// says nothing about the ticks as they stand.
    asked: u64,
    step: Step,
    said: Option<Said>,
}

/// The block under the lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    /// The sentences; `dimmed` while new ones are being prepared.
    Said {
        lines: Vec<Line>,
        dimmed: bool,
    },
    /// The first sentences are being prepared, so there are none to keep.
    Preparing,
    Failed,
}

impl Signs {
    pub fn new(lists: impl IntoIterator<Item = String>) -> Self {
        Self {
            lists: lists.into_iter().collect(),
            ..Self::default()
        }
    }

    /// Takes what is ticked now, on the lists with `digest`. Returns the
    /// number of the preparation this calls for; none when the signing
    /// lists' ticks are as they were, or none of theirs is left.
    pub fn choose(&mut self, digest: &str, picked: &Selections) -> Option<u64> {
        let ticks: BTreeSet<(String, String)> = picked
            .iter()
            .filter(|(list, _)| self.lists.contains(*list))
            .flat_map(|(list, ids)| ids.iter().map(move |id| (list.clone(), id.clone())))
            .collect();
        if ticks.is_empty() {
            if self.ticked.take().is_some() {
                self.asked += 1;
            }
            self.said = None;
            self.step = Step::Nothing;
            return None;
        }
        let ticked = Some((digest.to_owned(), ticks));
        if self.ticked == ticked {
            return None;
        }
        self.ticked = ticked;
        self.ask()
    }

    /// Try again, after a preparation failed.
    pub fn again(&mut self) -> Option<u64> {
        (self.step == Step::Failed).then(|| self.ask()).flatten()
    }

    fn ask(&mut self) -> Option<u64> {
        self.asked += 1;
        self.step = Step::Reading;
        Some(self.asked)
    }

    /// Takes the answer to preparation `asked`: the sentences, or none when
    /// they couldn't be prepared. Returns whether anything changed; an
    /// answer for earlier ticks changes nothing.
    pub fn answered(&mut self, asked: u64, said: Option<Said>) -> bool {
        if self.step != Step::Reading || self.asked != asked {
            return false;
        }
        self.step = if said.is_some() {
            Step::Ready
        } else {
            Step::Failed
        };
        // Words kept from other ticks never stand beside a failure.
        self.said = said;
        true
    }

    /// Whether the ticks of the list `key` sign. Such a list asks which
    /// Fonsos may use something, so each of its options is a Fonso.
    pub fn covers(&self, key: &str) -> bool {
        self.lists.contains(key)
    }

    /// Whether the main button waits. With nothing ticked that signs it
    /// never does, so a person can always go on without the permissions.
    pub fn waits(&self) -> bool {
        matches!(self.step, Step::Reading | Step::Failed)
    }

    /// Whether the main button's press would sign something.
    pub fn signs(&self) -> bool {
        self.ticked.is_some()
    }

    pub fn block(&self) -> Option<Block> {
        match self.step {
            Step::Nothing => None,
            Step::Failed => Some(Block::Failed),
            Step::Reading | Step::Ready => {
                let dimmed = self.step == Step::Reading;
                match &self.said {
                    Some(said) => {
                        let lines = said.lines();
                        // Ticks can also stand for no permission at all.
                        (!lines.is_empty()).then_some(Block::Said { lines, dimmed })
                    }
                    None => dimmed.then_some(Block::Preparing),
                }
            }
        }
    }
}

/// The lasting permissions of one approval card.
#[derive(Clone, Debug, Default)]
pub struct OnCard {
    /// By the id of the option that gives them.
    pub answers: BTreeMap<String, Answer>,
    /// What the card's ticks sign.
    pub signs: Signs,
}

impl OnCard {
    /// Whether a press on the option `id`, one that allows, would have to
    /// be signed.
    pub fn signed(&self, id: Option<&str>) -> bool {
        self.signs.signs() || id.is_some_and(|id| self.answers.contains_key(id))
    }
}

#[cfg(test)]
mod tests;
