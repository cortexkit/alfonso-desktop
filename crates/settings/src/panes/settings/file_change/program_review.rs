//! Words for a program change. Hidden text is only handed to the renderer
//! after that particular value has been revealed.

use crate::visible_text;
use crate::wire::settings::file_change::programs::{Capture, Difference, Kind, Program};

pub const PLAN_CHANGED: &str = "This change has changed. Read it again.";
pub const UNCHECKED: &str = "Alfonso couldn’t check this file.";
pub const READ_TO_END: &str = "Scroll to the end to approve";
pub const MIXED_UNDO: &str = "Undo doesn’t change the programs above.";
pub const MIXED_POLICY_UNDO: &str = "Undo doesn’t change CortexKit’s own settings.";
pub const UNDO_POLICY: &str = "To undo this, change subc.jsonc back.";
pub const UNDO_FILE: &str = "Alfonso can’t put the old file back. The running version goes on until the next restart. After that, it starts only once you approve the new file.";
pub const RIGHTS: &str = "CortexKit runs this program with your rights. It can read and change your files and use the network. Approve it only if you know where it comes from.";
pub const HIDDEN: &str = "Hidden value";

#[derive(Clone, PartialEq, Eq)]
pub struct Text {
    words: String,
    pub hidden: bool,
}

impl std::fmt::Debug for Text {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.shown(false).fmt(out)
    }
}

impl Text {
    fn new(words: impl Into<String>, hidden: bool) -> Self {
        Self {
            words: words.into(),
            hidden,
        }
    }

    pub fn shown(&self, reveal: bool) -> &str {
        if self.hidden && !reveal {
            HIDDEN
        } else {
            &self.words
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Also used to name the Show buttons, without including their values.
    pub name: String,
    pub old: Option<Text>,
    pub new: Option<Text>,
    pub compare: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub name: String,
    pub badge: Option<&'static str>,
    pub program: Option<Row>,
    pub same_path: bool,
    pub options: Vec<Row>,
    pub variables: Vec<Row>,
    pub starts: Option<&'static str>,
    pub connects: Option<&'static str>,
    pub other: Vec<Row>,
    pub rights: bool,
    pub unchecked: bool,
}

pub(super) fn title(capture: &Capture) -> String {
    match capture.programs.as_slice() {
        [] => "CortexKit’s own settings were changed outside Alfonso".into(),
        [program] => match program.kind {
            Kind::Added => "A program was added outside Alfonso",
            Kind::Removed => "A program was removed outside Alfonso",
            Kind::Changed if program.file_only() => "A program’s file was replaced outside Alfonso",
            Kind::Changed => "A program was changed outside Alfonso",
        }
        .into(),
        many => format!("{} programs were changed outside Alfonso", many.len()),
    }
}

pub(super) fn approve_name(capture: &Capture) -> String {
    match capture.programs.as_slice() {
        [] => super::APPROVE.into(),
        [program] => {
            let name = visible(&program.name);
            if program.kind == Kind::Removed
                || program.new.as_ref().is_some_and(|entry| !entry.enabled)
            {
                format!("Approve: stop {name} on this computer")
            } else {
                format!("Approve: let {name} run on this computer")
            }
        }
        many => format!("Approve: change {} programs of CortexKit", many.len()),
    }
}

pub(super) fn blocks(capture: &Capture) -> Vec<Block> {
    let mut blocks: Vec<_> = capture.programs.iter().map(block).collect();
    if !capture.other.is_empty() {
        blocks.push(Block {
            name: "Other settings of CortexKit".into(),
            badge: None,
            program: None,
            same_path: false,
            options: Vec::new(),
            variables: Vec::new(),
            starts: None,
            connects: None,
            other: capture.other.iter().map(setting).collect(),
            rights: false,
            unchecked: false,
        });
    }
    blocks
}

fn block(program: &Program) -> Block {
    let old = program.old.as_ref();
    let new = program.new.as_ref();
    let old_path = old
        .map(|entry| &entry.program)
        .or_else(|| program.old_file.as_ref().map(|file| &file.path));
    let new_path = new
        .map(|entry| &entry.program)
        .or_else(|| program.new_file.as_ref().map(|file| &file.path));
    let compare = old_path.zip(new_path).is_some_and(|(a, b)| a != b);
    let path = Row {
        name: "Program".into(),
        old: old_path
            .filter(|_| compare)
            .map(|path| Text::new(visible(path), false)),
        new: new_path
            .or(old_path)
            .map(|path| Text::new(visible(path), false)),
        compare,
    };
    let same_path = old_path == new_path
        && program
            .old_file
            .as_ref()
            .zip(program.new_file.as_ref())
            .is_some_and(|(a, b)| a.raw != b.raw);
    let is_added = program.kind == Kind::Added;
    let options = if let Some(new) = new {
        let a = old.map_or(&[][..], |entry| entry.args.as_slice());
        let b = new.args.as_slice();
        (0..a.len().max(b.len()))
            .filter(|&at| a.get(at) != b.get(at))
            .map(|at| Row {
                name: format!("Option {}", at + 1),
                old: argument(a, at),
                new: argument(b, at),
                compare: !is_added,
            })
            .collect()
    } else {
        Vec::new()
    };
    let variables = if let Some(new) = new {
        let empty = Default::default();
        let a = old.map_or(&empty, |entry| &entry.env);
        let b = &new.env;
        a.keys()
            .chain(b.keys())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .filter(|name| a.get(*name) != b.get(*name))
            .map(|name| Row {
                name: visible(name),
                old: a.get(name).map(|value| Text::new(visible(value), true)),
                new: b.get(name).map(|value| Text::new(visible(value), true)),
                compare: !is_added,
            })
            .collect()
    } else {
        Vec::new()
    };
    let starts = match (program.kind, old, new) {
        (Kind::Removed, _, _) => Some("Stops as soon as you approve"),
        (_, old, Some(new)) if old.is_none_or(|old| old.enabled != new.enabled) => {
            Some(if new.enabled {
                "Starts as soon as you approve"
            } else {
                "Switched off"
            })
        }
        _ => None,
    };
    let connects = new
        .filter(|new| {
            old.map_or(!new.registration_channel, |old| {
                old.registration_channel != new.registration_channel
            })
        })
        .map(|new| {
            if new.registration_channel {
                "Yes"
            } else {
                "No"
            }
        });
    Block {
        name: visible(&program.name),
        badge: Some(match program.kind {
            Kind::Added => "New",
            Kind::Changed => "Changed",
            Kind::Removed => "Removed",
        }),
        program: Some(path),
        same_path,
        options,
        variables,
        starts,
        connects,
        other: program.other.iter().map(setting).collect(),
        rights: program.file_only() || new.is_some_and(|entry| entry.enabled),
        unchecked: program.unchecked_file,
    }
}

/// `value` with every character that can reorder a path or can't be seen
/// written as its code, so that no other path looks the same.
fn visible(value: &str) -> String {
    let mut shown = String::new();
    for ch in visible_text::confirmation(value).chars() {
        if visible_text::shows(ch) {
            shown.push(ch);
        } else {
            shown.push_str(&format!("\\u{{{:04X}}}", ch as u32));
        }
    }
    shown
}

fn setting(diff: &Difference) -> Row {
    let value = |value: &serde_json::Value| Text::new(visible(&value.to_string()), false);
    Row {
        name: diff
            .path
            .iter()
            .map(|part| format!("/{}", visible(part).replace('~', "~0").replace('/', "~1")))
            .collect(),
        old: diff.old.as_ref().map(value),
        new: diff.new.as_ref().map(value),
        compare: true,
    }
}

fn argument(args: &[String], at: usize) -> Option<Text> {
    let arg = args.get(at)?;
    let is_value = at
        .checked_sub(1)
        .and_then(|at| args.get(at))
        .is_some_and(|prev| !prev.contains(['=', ' ']) && secret_name(prev));
    let inline = arg
        .split_once(['=', ' '])
        .is_some_and(|(name, _)| secret_name(name));
    let secret = is_value
        || inline
        || arg.eq_ignore_ascii_case("password")
        || arg
            .split(|ch: char| !ch.is_ascii_alphanumeric() && !matches!(ch, '_' | '-'))
            .any(|word| {
                word.len() >= 24
                    && (word.bytes().any(|byte| byte.is_ascii_digit())
                        || word
                            .bytes()
                            .collect::<std::collections::BTreeSet<_>>()
                            .len()
                            >= 12)
            });
    Some(Text::new(
        if arg.is_empty() {
            "\"\"".into()
        } else {
            visible(arg)
        },
        secret,
    ))
}

fn secret_name(arg: &str) -> bool {
    arg.to_ascii_lowercase()
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .any(|part| {
            matches!(
                part,
                "token" | "key" | "password" | "passwd" | "secret" | "credential"
            )
        })
}

#[cfg(test)]
mod tests;
