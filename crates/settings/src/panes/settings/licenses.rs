//! Settings' Licenses page: the open-source projects inside Alfonso and
//! their license texts, as `THIRD-PARTY-NOTICES.md` in every download lists
//! them.
//!
//! The file is written for people by the shared `third-party-notices`
//! release action, so [`parse`] takes back apart exactly what that action
//! writes and nothing else. A file it can't follow to the last line counts
//! as unreadable as a whole: a list that silently lacks a project would be
//! wrong here.

use std::cmp::Ordering;
use std::fmt;
use std::io::{self, Read};
use std::path::Path;
use std::sync::Arc;

use super::Page;
use super::navigation::Anchor;

mod parse;
#[cfg(test)]
mod tests;

/// The file's name, in the app's bundle on macOS and beside the program on
/// Windows and Linux.
pub const FILE: &str = "THIRD-PARTY-NOTICES.md";
/// The folder that holds the file in a macOS application bundle.
pub const BUNDLE_FOLDER: &str = "Resources";

/// The page's title, and its entry in the list down the left.
pub const TITLE: &str = "Licenses";
/// The line under the title.
pub const ABOUT: &str = "Alfonso contains open-source software from these projects.";
/// What the page says, and nothing else, when the file is missing, too
/// large or can't be understood.
pub const FAILED: &str = "Couldn\u{2019}t load the licenses.";

/// What a row says in place of more than two licenses. The project's own
/// page lists them all.
pub const SEVERAL: &str = "Several licenses";

/// What stands in place of a license name that starts with [`PRIVATE_NAME`]:
/// the first where it ends in [`PUBLIC_DOMAIN_NAME`], else the second. Such a
/// name is made up for the file, for terms with no name of their own, and
/// tells a reader nothing. The text itself is on the project's page.
pub const PUBLIC_DOMAIN: &str = "Public domain";
pub const OWN_LICENSE: &str = "Its own license";
const PRIVATE_NAME: &str = "LicenseRef-";
const PUBLIC_DOMAIN_NAME: &str = "-Public-Domain";

/// The largest file read. The real one is under 2 MiB; anything far above
/// that isn't it.
pub const MAX_BYTES: u64 = 16 * 1024 * 1024;

/// Every project in the file, in the page's order: by name without regard
/// to case, then by version.
#[derive(Debug, PartialEq, Eq)]
pub struct Licenses {
    projects: Vec<Project>,
}

/// One version of one project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    pub name: String,
    /// The version as the file gives it, or empty for the few parts whose
    /// own source names none.
    pub version: String,
    /// The licenses it is under, as the file names them, not as the page
    /// shows them. All of them apply;
    /// one can be a choice of its own, such as "MIT OR Apache-2.0".
    pub licenses: Vec<String>,
    /// The project's own page and, for a part under the Mozilla license,
    /// its exact source code, where that is another address. None for the
    /// Rust standard library's own files, for which the file gives none.
    pub addresses: Vec<String>,
    /// Its license texts, each once.
    pub parts: Vec<Part>,
}

/// One license text of a project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// What the file says beside the text, such as who holds the copyright
    /// or which of the project's files it is, a line each.
    pub notes: Vec<String>,
    /// The text without the line break at its end. Many projects share one.
    pub text: Arc<str>,
}

/// Why the file can't be shown. Only the log says it.
#[derive(Debug)]
pub enum Unreadable {
    File(io::Error),
    TooLarge,
    NotText,
    /// The first place where the file isn't what the release action writes.
    Unexpected {
        line: usize,
        expected: &'static str,
    },
}

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(error) => write!(f, "{error}"),
            Self::TooLarge => write!(f, "it is larger than {MAX_BYTES} bytes"),
            Self::NotText => f.write_str("it isn’t UTF-8 text"),
            Self::Unexpected { line, expected } => {
                write!(f, "line {line}: expected {expected}")
            }
        }
    }
}

impl std::error::Error for Unreadable {}

impl Licenses {
    /// Reads the file at `path`. It reads the disk, so never on the
    /// window's thread.
    pub fn read(path: &Path) -> Result<Self, Unreadable> {
        Self::read_from(std::fs::File::open(path).map_err(Unreadable::File)?)
    }

    fn read_from(file: impl Read) -> Result<Self, Unreadable> {
        let mut bytes = Vec::new();
        // One byte past the limit tells a file that is too large from one
        // that just fits, without reading the rest.
        file.take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(Unreadable::File)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(Unreadable::TooLarge);
        }
        Self::parse(&String::from_utf8(bytes).map_err(|_| Unreadable::NotText)?)
    }

    /// The projects in `file`, the whole text of the notices file.
    pub fn parse(file: &str) -> Result<Self, Unreadable> {
        let mut projects = parse::projects(file)?;
        projects.sort_by(order);
        Ok(Self { projects })
    }

    pub fn projects(&self) -> &[Project] {
        &self.projects
    }

    /// Where the row a window is at ([`Project::anchor`]) stands.
    pub fn anchored(&self, anchor: &Anchor) -> Option<usize> {
        self.projects
            .iter()
            .position(|project| project.anchor() == *anchor)
    }

    /// Where the project called `name` at `version` stands in the list.
    pub fn position(&self, name: &str, version: &str) -> Option<usize> {
        self.projects
            .iter()
            .position(|project| project.name == name && project.version == version)
    }
}

impl Project {
    /// The project's own page.
    pub fn page(&self) -> Page {
        Page::License {
            name: self.name.clone(),
            version: self.version.clone(),
        }
    }

    /// The project's row as a window holds it, so going back to the list
    /// finds it. No module and no setting's pointer looks like it.
    pub fn anchor(&self) -> Anchor {
        Anchor {
            module: String::new(),
            path: format!("#licenses/{}\n{}", self.name, self.version),
        }
    }

    /// The line under its name in the list: "0.548.0 · ISC".
    pub fn detail(&self) -> String {
        if self.licenses.len() > 2 {
            joined(&self.version, SEVERAL)
        } else {
            joined(&self.version, &self.every_license())
        }
    }

    /// The line under its page's title: "Version 0.548.0 · ISC". A version
    /// that is a phrase of its own, such as "as packed in hayro-cmap 0.1.2",
    /// stands as the file gives it.
    pub fn heading_detail(&self) -> String {
        let version = if self.version.is_empty() || self.version.contains(' ') {
            self.version.clone()
        } else {
            format!("Version {}", self.version)
        };
        joined(&version, &self.every_license())
    }

    fn every_license(&self) -> String {
        if let [only] = self.licenses.as_slice() {
            return in_words(only);
        }
        let choice = |license: &str| license.contains(" OR ") || license.contains('/');
        // Without brackets, "A OR B AND C" would read as another choice.
        let mut line = String::new();
        for license in &self.licenses {
            if !line.is_empty() {
                line.push_str(" AND ");
            }
            let words = in_words(license);
            if choice(license) {
                line.push_str(&format!("({words})"));
            } else {
                line.push_str(&words);
            }
        }
        line
    }
}

/// A license, or a choice of several, with each name a reader can't know in
/// words.
fn in_words(license: &str) -> String {
    license
        .split_inclusive([' ', '(', ')', '/'])
        .map(|piece| {
            let name = piece.trim_end_matches([' ', '(', ')', '/']);
            if !name.starts_with(PRIVATE_NAME) {
                return piece.to_owned();
            }
            let words = if name.ends_with(PUBLIC_DOMAIN_NAME) {
                PUBLIC_DOMAIN
            } else {
                OWN_LICENSE
            };
            format!("{words}{}", &piece[name.len()..])
        })
        .collect()
}

/// An address as the page writes it, without the "https://" that every one
/// starts with.
pub fn address_words(address: &str) -> &str {
    address
        .split_once("://")
        .map_or(address, |(_, rest)| rest)
        .trim_end_matches('/')
}

/// The parts of a line that say something, with a dot between them.
fn joined(version: &str, license: &str) -> String {
    [version, license]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" \u{b7} ")
}

fn order(a: &Project, b: &Project) -> Ordering {
    a.name
        .to_lowercase()
        .cmp(&b.name.to_lowercase())
        .then_with(|| by_version(&a.version, &b.version))
        // Two names that differ only in case, or two versions that differ
        // only in leading zeros, still have one order.
        .then_with(|| a.name.cmp(&b.name))
        .then_with(|| a.version.cmp(&b.version))
}

/// Compares versions with their numbers read as numbers, so 0.9 comes
/// before 0.10.
fn by_version(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a, b);
    while !a.is_empty() && !b.is_empty() {
        let (x, y) = (run(a), run(b));
        (a, b) = (&a[x.len()..], &b[y.len()..]);
        let digits = |run: &str| run.starts_with(|c: char| c.is_ascii_digit());
        let order = if digits(x) && digits(y) {
            // Of two numbers without leading zeros the longer is larger. This
            // also holds for a number too long for any integer type.
            let (x, y) = (x.trim_start_matches('0'), y.trim_start_matches('0'));
            x.len().cmp(&y.len()).then_with(|| x.cmp(y))
        } else {
            x.cmp(y)
        };
        if order.is_ne() {
            return order;
        }
    }
    a.len().cmp(&b.len())
}

/// The digits, or the other characters, `text` starts with.
fn run(text: &str) -> &str {
    let digits = text.starts_with(|c: char| c.is_ascii_digit());
    let end = text
        .find(|c: char| c.is_ascii_digit() != digits)
        .unwrap_or(text.len());
    &text[..end]
}
