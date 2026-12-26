//! Permissions that count on several of the person's computers at once, as
//! an approval card and a package's review show them before the press that
//! gives them. The person signs such a permission, so what stands beside
//! the button is the sentence of what gets signed and the computers it
//! counts on, never only the asking module's own label.
//!
//! These are plain values: the sentences and the computers' names are given
//! to this module, which says how they stand together and when a button may
//! be pressed. They come from the bytes that get signed ([`said`]). Nothing
//! here asks for them, signs or sends.

use std::collections::{BTreeMap, BTreeSet};

use crate::approval_registration::{LocalState, Permission as Registered};
use crate::panes::approval_key::{self, vault_kept::NO_PASSWORD};
use crate::panes::permissions::everywhere::asked;
use crate::panes::projects::removal::served::serves;
use crate::permission_sign::{Refusal, SignError, TICKED_AT_ONCE};
use crate::phrases::and_list;
use crate::second_key::Served;
use crate::wire::Op;
use crate::wire::card_picks::Selections;
use crate::wire::paired_approval::tap_key;

mod said;
pub use said::said;

/// Whether the app shows permissions that count on several computers, on
/// cards, in reviews and on the Permissions page. A test or a named picture
/// shows its own made-up ones ([`Switched::sample`]).
pub use crate::permission_sign::{OFFERED, offered};

/// Whether the services on this computer know a second key, by the list of
/// its modules: the Credential Vault, which keeps one, and Connected Devices,
/// which registers it.
pub fn second_key_served(catalog: &subc_client_rs::CatalogList) -> Served {
    Served {
        vault: tap_key::served(catalog),
        devices: serves(catalog, Op::CallosumLocalTapKeyRegister),
    }
}

/// Something shown only while [`offered`], or as a sample.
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

    /// What the app itself holds, shown only while it offers it.
    pub fn real(held: T) -> Self {
        Self {
            held: Some(held),
            sample: false,
        }
    }

    pub fn is_sample(&self) -> bool {
        self.sample
    }

    pub fn get(&self) -> Option<&T> {
        self.held.as_ref().filter(|_| offered() || self.sample)
    }

    pub fn get_mut(&mut self) -> Option<&mut T> {
        self.held.as_mut().filter(|_| offered() || self.sample)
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
        and_list(&items)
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
    /// The computers that all the sentences above it count on, and how long.
    Computers(String),
    /// What the person should know beside it.
    Note(String),
}

impl Line {
    pub fn words(&self) -> &str {
        match self {
            Self::Permission { words, .. } | Self::Computers(words) | Self::Note(words) => words,
        }
    }
}

/// What gets signed: a sentence for each permission, and the computers they
/// count on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Said {
    pub sentences: Vec<Sentence>,
    pub computers: Computers,
    /// How long all of them last, such as "Until you revoke it".
    pub lasts: String,
    /// How many earlier permissions they end.
    pub replaces: usize,
    /// Whom of this app's Fonsos a name in them stands for, where the card
    /// calls that Fonso otherwise.
    pub also: Vec<String>,
}

impl Said {
    /// The lines this stands in. One sentence and its computers share one
    /// line. Several stand under each other, and the computers, the same
    /// for all of them, once on a line of their own.
    pub fn lines(&self) -> Vec<Line> {
        let mut on = self.computers.words();
        let replaces = match self.replaces {
            0 => None,
            1 => Some("Replaces an earlier permission".to_owned()),
            count => Some(format!("Replaces {count} earlier permissions")),
        };
        let lasts = Some(&self.lasts).filter(|lasts| !lasts.is_empty());
        for more in lasts.into_iter().chain(&replaces) {
            on.push_str(" \u{b7} ");
            on.push_str(more);
        }
        let lines = match self.sentences.as_slice() {
            [] => return Vec::new(),
            [one] => vec![Line::Permission {
                words: format!("{} \u{b7} on {on}", one.words.trim_end_matches('.')),
                who: one.who.clone(),
            }],
            several => several
                .iter()
                .map(|one| Line::Permission {
                    words: one.words.clone(),
                    who: one.who.clone(),
                })
                .chain([Line::Computers(format!("On {on}"))])
                .collect(),
        };
        let also = self.also.iter().cloned().map(Line::Note);
        lines.into_iter().chain(also).collect()
    }
}

/// Why a lasting answer can't be signed right now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Blocked {
    /// This computer can't approve anything yet.
    NotSetUp {
        /// The card has an answer that allows it once, which sets this
        /// computer up as well.
        once_sets_up: bool,
    },
    /// Any other reason, in these words.
    Says(String),
}

/// What gets signed is more than one press can sign.
pub const TOO_MANY: &str = "These are too many permissions at once. Untick some of them.";

/// Under the sentences, once as much is ticked as one press can sign. No more
/// can be ticked then.
pub fn full() -> String {
    format!(
        "{TICKED_AT_ONCE} permissions are the most you can give at once. Untick one to tick \
         another."
    )
}

/// Beside Install, where the service asks whether it's the person for the
/// plugin itself, too.
pub const ASKS_TWICE: &str = "CortexKit asks twice: for the plugin and for the permissions.";

impl Blocked {
    /// Why a press that would sign comes to `refusal` before it is made, on a
    /// card or a review of the computer `on`. None while that is only
    /// something that is about to be read again.
    pub fn before(refusal: Refusal, on: &At<'_>) -> Option<Self> {
        let says = |words: &str| Some(Self::Says(words.to_owned()));
        match refusal {
            Refusal::NoKey => Some(on.no_key()),
            Refusal::TooMany => says(TOO_MANY),
            Refusal::NoList => says(&crate::permission_words::needs_update_on(on.name)),
            Refusal::Expired => says(asked::EXPIRED),
            Refusal::Unaskable => says(NOT_PREPARED),
            Refusal::VaultTooOld => says(asked::VAULT_TOO_OLD),
            Refusal::Changed
            | Refusal::Gate(_)
            | Refusal::Unsigned(_)
            | Refusal::SignatureDoesNotVerify => None,
        }
    }

    pub fn words(&self) -> &str {
        match self {
            Self::NotSetUp {
                once_sets_up: false,
            } => "Approvals aren\u{2019}t set up on this computer yet.",
            Self::NotSetUp { once_sets_up: true } => {
                "Approvals aren\u{2019}t set up on this computer yet. Allow it once, and that sets \
                 them up."
            }
            Self::Says(words) => words,
        }
    }
}

/// The computer that takes what is signed, and how this desktop's approval
/// key stands there.
#[derive(Clone, Copy, Debug)]
pub struct At<'a> {
    pub name: &'a str,
    pub key: KeyAt,
}

/// See [`At`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAt {
    /// On this computer.
    Here(Option<LocalState>),
    /// On a paired computer; none for one that this app holds no pairing of.
    There(Option<Registered>),
}

impl At<'_> {
    /// Why no approval key of this app can sign for it.
    fn no_key(&self) -> Blocked {
        let says = |words: &str| Blocked::Says(words.to_owned());
        match self.key {
            KeyAt::Here(Some(LocalState::Off)) => Blocked::NotSetUp {
                once_sets_up: false,
            },
            // Registered: the key itself is still being looked up.
            KeyAt::Here(
                None
                | Some(
                    LocalState::Reading
                    | LocalState::SettingUp
                    | LocalState::Confirming
                    | LocalState::TurningOff
                    | LocalState::On,
                ),
            )
            | KeyAt::There(Some(Registered::Reading | Registered::Eligible)) => {
                says(approval_key::READING)
            }
            KeyAt::There(Some(Registered::Off)) => says(&approval_key::not_set_up_on(self.name)),
            KeyAt::Here(Some(_)) | KeyAt::There(_) => says(approval_key::CANT_CONFIRM_NOW),
        }
    }
}

/// What a card or a review says once a press on it signed nothing, or what it
/// signed couldn't be sent. Nothing went out.
pub fn unsigned(why: Refusal, on: &At<'_>) -> String {
    match why {
        Refusal::Unsigned(SignError::Cancelled) => approval_key::DECLINED_APPROVAL,
        Refusal::Unsigned(SignError::Unavailable | SignError::KeyGone) => {
            approval_key::CANT_CONFIRM_NOW
        }
        Refusal::Unsigned(SignError::NoPassword) => NO_PASSWORD,
        Refusal::Unsigned(SignError::NotSignable) => asked::VAULT_TOO_OLD,
        Refusal::Unsigned(SignError::Failed)
        | Refusal::SignatureDoesNotVerify
        | Refusal::Gate(_) => asked::NOT_SIGNED,
        Refusal::Changed => asked::CHANGED,
        before => {
            let blocked = Blocked::before(before, on);
            return blocked.map_or_else(
                || asked::NOT_SIGNED.to_owned(),
                |blocked| blocked.words().to_owned(),
            );
        }
    }
    .to_owned()
}

/// The end of the line under the first everyday permission: the check that
/// gives it also lets later ones be given by the press alone.
pub const PRESS_ENOUGH: &str = "From then on, a press is enough for everyday permissions.";

/// On the card, once a press alone turned out not to be enough. Its row shows
/// the mark for the check from then on.
pub const CHECK_NOW: &str = concat!(
    "Nothing was allowed yet. This needs \u{201c}",
    crate::computer_check::verify_its_you!(),
    "\u{201d} now, so press again."
);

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
        if let Some(blocked) = &self.blocked {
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
        if self.press_enough_after {
            match lines.last_mut() {
                Some(last) => {
                    last.push_str(". ");
                    last.push_str(PRESS_ENOUGH);
                }
                // An answer that gives only what is ticked on the card's lists
                // has no sentence of its own: those stand under the lists.
                None => lines.push(PRESS_ENOUGH.to_owned()),
            }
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
    /// Those that count on the same computers for as long stand together.
    said: Option<Vec<Said>>,
    /// Why what is ticked can't be prepared at all, however often it's tried.
    refused: Option<&'static str>,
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
    /// These ticks can't be signed, for the reason in these words. Trying
    /// again changes nothing; other ticks do.
    Refused(&'static str),
}

impl Signs {
    pub fn new(lists: impl IntoIterator<Item = String>) -> Self {
        Self {
            lists: lists.into_iter().collect(),
            ..Self::default()
        }
    }

    /// What is ticked on the lists whose ticks sign.
    fn ticks(&self, picked: &Selections) -> BTreeSet<(String, String)> {
        picked
            .iter()
            .filter(|(list, _)| self.lists.contains(*list))
            .flat_map(|(list, ids)| ids.iter().map(move |id| (list.clone(), id.clone())))
            .collect()
    }

    /// Whether `picked`, on the lists with `digest`, is what was last taken.
    pub fn is_ticked(&self, digest: &str, picked: &Selections) -> bool {
        let ticks = self.ticks(picked);
        match &self.ticked {
            None => ticks.is_empty(),
            Some((lists, held)) => lists == digest && *held == ticks,
        }
    }

    /// Takes what is ticked now, on the lists with `digest`. Returns the
    /// number of the preparation this calls for; none when the signing
    /// lists' ticks are as they were, or none of theirs is left.
    pub fn choose(&mut self, digest: &str, picked: &Selections) -> Option<u64> {
        let ticks = self.ticks(picked);
        if ticks.is_empty() {
            if self.ticked.take().is_some() {
                self.asked += 1;
            }
            self.said = None;
            self.refused = None;
            self.step = Step::Nothing;
            return None;
        }
        let ticked = Some((digest.to_owned(), ticks));
        if self.ticked == ticked {
            return None;
        }
        self.ticked = ticked;
        let number = self.ask();
        if self.count(picked) > TICKED_AT_ONCE {
            // Lists can start with more ticked than one press can sign.
            self.step = Step::Failed;
            self.said = None;
            self.refused = Some(TOO_MANY);
            return None;
        }
        number
    }

    /// How many permissions `picked` gives: one for each tick.
    pub fn count(&self, picked: &Selections) -> usize {
        self.ticks(picked).len()
    }

    /// Whether a tick that brought their number from `before` to what `picked`
    /// has now is one too many to sign, and is taken back.
    pub fn one_too_many(&self, before: usize, picked: &Selections) -> bool {
        let now = self.count(picked);
        now > before && now > TICKED_AT_ONCE
    }

    /// Whether as much is ticked as one press can sign.
    fn is_full(&self) -> bool {
        let ticked = self.ticked.as_ref();
        ticked.is_some_and(|(_, ticks)| ticks.len() >= TICKED_AT_ONCE)
    }

    /// Try again, after a preparation failed.
    pub fn again(&mut self) -> Option<u64> {
        (self.step == Step::Failed && self.refused.is_none())
            .then(|| self.ask())
            .flatten()
    }

    fn ask(&mut self) -> Option<u64> {
        self.asked += 1;
        self.step = Step::Reading;
        self.refused = None;
        Some(self.asked)
    }

    /// Takes the answer to preparation `asked`: the sentences, or none when
    /// they couldn't be prepared. Returns whether anything changed; an
    /// answer for earlier ticks changes nothing.
    pub fn answered(&mut self, asked: u64, said: Option<Vec<Said>>) -> bool {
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

    /// Takes the answer to preparation `asked`, that these ticks can't be
    /// signed at all, for the reason in `words`.
    pub fn refused(&mut self, asked: u64, words: &'static str) -> bool {
        let refused = self.answered(asked, None);
        if refused {
            self.refused = Some(words);
        }
        refused
    }

    /// Says what the latest answer said as this app names things now.
    pub fn says(&mut self, said: Vec<Said>) {
        if self.step == Step::Ready {
            self.said = Some(said);
        }
    }

    /// Whether what stands in the block is for the ticks as they stand.
    pub fn ready(&self) -> bool {
        self.step == Step::Ready
    }

    /// Whether these are the lists whose ticks sign.
    pub fn is_for<'a>(&self, lists: impl IntoIterator<Item = &'a str>) -> bool {
        lists
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .eq(self.lists.iter().map(String::as_str))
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
            Step::Failed => Some(self.refused.map_or(Block::Failed, Block::Refused)),
            Step::Reading | Step::Ready => {
                let dimmed = self.step == Step::Reading;
                match &self.said {
                    Some(said) => {
                        let mut lines: Vec<Line> = said.iter().flat_map(Said::lines).collect();
                        // Ticks can also stand for no permission at all.
                        if self.is_full() {
                            lines.push(Line::Note(full()));
                        }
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
