//! Check the author's lines against the prepared release. The Catalog's
//! independent preview checks the files on disk, but does not echo the text.

use super::{ExactVersion, Object, ReleaseFile, read};
use semver::Version;
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;

const MAX_FILE: usize = 32 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notes(Vec<String>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeProblem {
    Missing,
    TooMany,
    Entry(usize),
    NotPlain(usize),
}

impl Notes {
    pub fn from_lines(text: &str) -> Result<Self, ChangeProblem> {
        let lines: Vec<_> = text.lines().take(11).map(|s| s.trim().to_owned()).collect();
        validate(&lines)?;
        Ok(Self(lines))
    }

    pub fn lines(&self) -> &[String] {
        &self.0
    }
}

fn validate(lines: &[String]) -> Result<(), ChangeProblem> {
    if lines.is_empty() || lines.iter().all(|s| s.is_empty()) {
        return Err(ChangeProblem::Missing);
    }
    if lines.len() > 10 {
        return Err(ChangeProblem::TooMany);
    }
    for (i, line) in lines.iter().enumerate() {
        if line.is_empty() || line.trim() != line || line.chars().count() > 200 {
            return Err(ChangeProblem::Entry(i));
        }
        if line.chars().any(|c| c.is_control() || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
            || line.match_indices('<').any(|(at,_)| line[at+1..].starts_with(|c: char| c.is_alphabetic() || matches!(c, '/' | '!')))
            || ["](", "![", "http://", "https://"].iter().any(|marker| line.contains(marker)) {
            return Err(ChangeProblem::NotPlain(i));
        }
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Entry {
    version: ExactVersion,
    changes: Vec<String>,
}

pub(super) fn matches(
    notes: &Notes,
    version: &ExactVersion,
    entries: &[Object<Entry>],
    file: &ReleaseFile,
) -> bool {
    let Some(Object(newest)) = entries.first() else {
        return false;
    };
    if &newest.version != version || newest.changes != notes.0 || file.bytes > MAX_FILE as u64 {
        return false;
    }
    let mut previous: Option<Version> = None;
    let mut text = String::new();
    for Object(entry) in entries {
        let Ok(next) = Version::parse(entry.version.as_str()) else {
            return false;
        };
        if validate(&entry.changes).is_err() {
            return false;
        }
        if let Some(before) = previous {
            if !before.cmp_precedence(&next).is_gt() {
                return false;
            }
            text.push('\n');
        }
        writeln!(text, "## {}", entry.version.as_str()).unwrap();
        for line in &entry.changes {
            writeln!(text, "- {line}").unwrap();
        }
        if text.len() > MAX_FILE {
            return false;
        }
        previous = Some(next);
    }
    text.len() as u64 == file.bytes && hex::encode(Sha256::digest(text.as_bytes())) == file.sha256
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Detail {
    field: String,
    reason: String,
}

pub(super) fn refusal(value: Option<&Value>) -> Option<ChangeProblem> {
    let detail = read::<Detail>(value)?;
    let reason = detail.reason.as_str();
    if detail.field == "changes" {
        return match reason {
            "missing" => Some(ChangeProblem::Missing),
            "too_many_entries" => Some(ChangeProblem::TooMany),
            _ => None,
        };
    }
    let index = detail.field.strip_prefix("changes[")?.strip_suffix(']')?;
    if index.len() != 1 {
        return None;
    }
    let index = index.parse().ok()?;
    match reason {
        "entry" => Some(ChangeProblem::Entry(index)),
        "text_not_plain" => Some(ChangeProblem::NotPlain(index)),
        _ => None,
    }
}
