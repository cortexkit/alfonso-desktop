//! The name of a folder the computer makes for a new project. It is sent
//! exactly as typed: a name these rules refuse is never changed into one
//! they allow, not even by taking off spaces at its ends. The rules are
//! those of every system a computer may run, so a name that works on one
//! computer works on all of them.

use super::{Note, address::Address};

/// The first line of the notice for a name the rules refuse; the rule it
/// breaks follows it ([`NameRule::words`]).
pub const INVALID: &str = "Choose a valid folder name.";

/// The longest name, in bytes of UTF-8, that every system takes.
const LONGEST: usize = 255;

/// Characters no folder name may hold on Windows, the separators among them.
const FORBIDDEN: [char; 9] = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];

/// Names Windows keeps for its devices, with or without an extension.
const RESERVED: [&str; 28] = [
    "CON",
    "PRN",
    "AUX",
    "NUL",
    "COM1",
    "COM2",
    "COM3",
    "COM4",
    "COM5",
    "COM6",
    "COM7",
    "COM8",
    "COM9",
    "LPT1",
    "LPT2",
    "LPT3",
    "LPT4",
    "LPT5",
    "LPT6",
    "LPT7",
    "LPT8",
    "LPT9",
    "COM\u{b9}",
    "COM\u{b2}",
    "COM\u{b3}",
    "LPT\u{b9}",
    "LPT\u{b2}",
    "LPT\u{b3}",
];

/// The rule a name breaks. When it breaks several, the first in this order
/// is the one named.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameRule {
    Empty,
    /// It starts or ends with a space or other blank character.
    EdgeSpace,
    /// Longer than [`LONGEST`] bytes.
    TooLong,
    /// `.` or `..`.
    Dots,
    /// An ASCII control character, such as a tab or a line break.
    Control,
    /// One of `< > : " / \ | ? *`.
    Forbidden,
    /// It ends with a dot.
    TrailingDot,
    /// A name Windows keeps for a device, such as CON or `lpt1.txt`.
    Reserved,
}

impl NameRule {
    /// The rule in plain words, for the line under [`INVALID`].
    pub fn words(self) -> &'static str {
        match self {
            Self::Empty => "The name can\u{2019}t be empty.",
            Self::EdgeSpace => "The name can\u{2019}t start or end with a space.",
            Self::TooLong => "The name is too long for a folder.",
            Self::Dots => "The name can\u{2019}t be a single or double dot.",
            Self::Control => {
                "The name can\u{2019}t contain tabs, line breaks or other invisible characters."
            }
            Self::Forbidden => "The name can\u{2019}t contain < > : \" / \\ | ? or *.",
            Self::TrailingDot => "The name can\u{2019}t end with a dot.",
            Self::Reserved => "This name is reserved by Windows.",
        }
    }

    /// The notice for a refused name, styled like the notice for a folder
    /// that already exists.
    pub fn note(self) -> Note {
        Note::warning(INVALID, self.words())
    }
}

/// Whether `name` may be sent as it is, or the first rule it breaks.
pub fn check(name: &str) -> Result<(), NameRule> {
    let rule = if name.is_empty() {
        NameRule::Empty
    } else if name.starts_with(char::is_whitespace) || name.ends_with(char::is_whitespace) {
        NameRule::EdgeSpace
    } else if name.len() > LONGEST {
        NameRule::TooLong
    } else if name == "." || name == ".." {
        NameRule::Dots
    } else if name.chars().any(|ch| ch.is_ascii_control()) {
        NameRule::Control
    } else if name.contains(FORBIDDEN) {
        NameRule::Forbidden
    } else if name.ends_with('.') {
        NameRule::TrailingDot
    } else if reserved(name) {
        NameRule::Reserved
    } else {
        return Ok(());
    };
    Err(rule)
}

/// Whether Windows keeps `name` for a device: the part before its first
/// dot, regardless of ASCII case and of spaces before the dot, is one of
/// [`RESERVED`].
fn reserved(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end_matches(' ');
    RESERVED
        .iter()
        .any(|reserved| reserved.eq_ignore_ascii_case(stem))
}

/// The name a GitHub repository `owner/name` suggests: its own name, when
/// the rules allow it.
pub fn from_repository(full_name: &str) -> Option<String> {
    let (_, name) = full_name.rsplit_once('/')?;
    allowed(name)
}

/// The name a public address suggests: the last part of its path that
/// isn't empty, without a `.git` at its end, when the rules allow it.
pub fn from_address(address: &Address) -> Option<String> {
    let segment = address.last_segment();
    allowed(segment.strip_suffix(".git").unwrap_or(segment))
}

fn allowed(name: &str) -> Option<String> {
    check(name).is_ok().then(|| name.to_owned())
}

/// The Name field of a form whose folder the computer makes. A repository
/// or an address chosen suggests a name, which fills the field only while
/// the person hasn't made the name their own: while it is empty, or still
/// reads as the last suggestion. A suggestion the rules refuse leaves the
/// field empty instead.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NameField {
    text: String,
    suggested: Option<String>,
}

impl NameField {
    pub fn text(&self) -> &str {
        &self.text
    }

    /// What the person typed, kept exactly.
    pub fn edit(&mut self, text: impl Into<String>) {
        self.text = text.into();
    }

    /// A new suggestion, from [`from_repository`] or [`from_address`].
    pub fn suggest(&mut self, suggestion: Option<String>) {
        let follows = self.text.is_empty() || self.suggested.as_deref() == Some(&self.text);
        if follows {
            self.text = suggestion.clone().unwrap_or_default();
        }
        self.suggested = suggestion;
    }

    pub fn check(&self) -> Result<(), NameRule> {
        check(&self.text)
    }
}

#[cfg(test)]
mod tests;
