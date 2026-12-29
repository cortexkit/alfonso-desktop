//! The one settings entry a new program comes to, at `/servers/<slug>` in
//! the adapter's settings, and the rules for its slug, its program and its
//! paths. The settings schema that takes it is pinned by
//! `fixtures/config-settings-v1/schema-mcp-access.reply.json`.
//!
//! `access` is always written: the adapter reads an entry without one as no
//! sandbox at all, so leaving it out would remove the sandbox without telling
//! anyone. The other members are written only when they say something: the
//! adapter's timing, size and cache members when they differ from what it does
//! by itself ([`Limits`]), and `disabled` never.
//!
//! Paths are judged by their spelling alone, whatever system this app runs
//! on. Whether one leads somewhere else through a link is the adapter's to
//! check.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use super::advanced::Limits;
use crate::wire::mcp_adapter::{Access, MODULE_ID};
use crate::wire::settings::{Edit, EditAction};

/// The settings layer that is the person's own.
const PERSON_LAYER: &str = "user";

/// The slug the server named `name` gets in the settings: lowercase, each run
/// of characters other than ASCII letters and digits as one hyphen, and none
/// at either end. Empty when the name holds no such letter or digit.
pub fn slug(name: &str) -> String {
    let mut slug = String::with_capacity(name.len());
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    if slug.ends_with('-') {
        slug.pop();
    }
    slug
}

/// Where the settings keep the server with the slug `slug`.
pub fn path(slug: &str) -> String {
    format!("/servers/{slug}")
}

/// Whether `program` may be started: a program's name, with no space, slash
/// or backslash, or an absolute path, which may hold spaces. A command line
/// is neither, and nothing here ever splits one.
pub fn program_ok(program: &str) -> bool {
    absolute(program)
        || (!program.is_empty()
            && !program.contains(|ch: char| ch.is_whitespace() || matches!(ch, '/' | '\\')))
}

/// Whether `path` is absolute as the settings schema's `folders` pattern has
/// it: from the root, from a Windows drive's root, or on a Windows network.
pub fn absolute(path: &str) -> bool {
    Parts::of(path).is_some()
}

/// Whether `path` may be a selected folder or the working folder: absolute,
/// with no part named `.` or `..`, which would lead out of the folder it
/// seems to be in.
pub fn folder_ok(path: &str) -> bool {
    // Both separators, whichever system the path is for: a backslash inside
    // a name is so rare that reading `..` strictly costs nothing.
    absolute(path)
        && !path
            .split(['/', '\\'])
            .any(|part| matches!(part, "." | ".."))
}

/// Whether `path` is `folder` or lies below it, by whole parts of the path.
/// A separator at the end means nothing, nor does the case of ASCII letters
/// in a Windows path.
pub fn inside(path: &str, folder: &str) -> bool {
    let (Some(path), Some(folder)) = (Parts::of(path), Parts::of(folder)) else {
        return false;
    };
    path.root == folder.root
        && path.parts.len() >= folder.parts.len()
        && path
            .parts
            .iter()
            .zip(&folder.parts)
            .all(|(part, of)| match path.root {
                Root::Unix => part == of,
                Root::Drive(_) | Root::Network => part.eq_ignore_ascii_case(of),
            })
}

/// Whether `one` and `other` name the same folder, as [`inside`] reads them.
pub fn same_folder(one: &str, other: &str) -> bool {
    inside(one, other) && inside(other, one)
}

/// What an absolute path starts from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Root {
    Unix,
    /// A Windows drive, by its lowercase letter.
    Drive(u8),
    /// A Windows network path, or one for a device.
    Network,
}

/// An absolute path taken apart.
struct Parts<'a> {
    root: Root,
    parts: Vec<&'a str>,
}

impl<'a> Parts<'a> {
    fn of(path: &'a str) -> Option<Self> {
        let (root, rest, separators): (_, _, &[char]) = match path.as_bytes() {
            // A backslash is a letter like any other in such a path.
            [b'/', ..] => (Root::Unix, &path[1..], &['/']),
            [drive, b':', b'/' | b'\\', ..] if drive.is_ascii_alphabetic() => (
                Root::Drive(drive.to_ascii_lowercase()),
                &path[2..],
                &['/', '\\'],
            ),
            [b'\\', b'\\', ..] => (Root::Network, &path[2..], &['/', '\\']),
            _ => return None,
        };
        Some(Self {
            root,
            parts: rest
                .split(separators)
                .filter(|part| !part.is_empty())
                .collect(),
        })
    }
}

/// What one environment variable is set to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EnvValue {
    /// A value that isn't secret, written in the settings as it is.
    Plain(String),
    /// The vault's id of the key that holds a secret value.
    Vault(String),
}

/// A program as the settings hold it. [`super::form::Form::check`] makes it
/// from what the person filled in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The program's name, or its absolute path.
    pub command: String,
    /// Its arguments, each exactly as typed.
    pub args: Vec<String>,
    /// Its environment variables by name.
    pub env: BTreeMap<String, EnvValue>,
    pub access: Access,
    /// The folders a program in a limited sandbox may write to.
    pub folders: Vec<String>,
    /// The folder the program starts in, when one is set and used. A program
    /// in a limited sandbox with no folder has none: it starts in its
    /// temporary folder.
    pub cwd: Option<String>,
    /// The limits the person changed.
    pub limits: Limits,
}

impl Entry {
    /// Whether a limited sandbox has no folder. The adapter then starts the
    /// program in its temporary folder, and refuses one with a working
    /// folder.
    fn no_folder(&self) -> bool {
        self.access.limited() && self.folders.is_empty()
    }

    /// The entry exactly as the settings take it.
    pub fn value(&self) -> Value {
        let mut entry = Map::new();
        entry.insert("command".into(), json!(self.command));
        if !self.args.is_empty() {
            entry.insert("args".into(), json!(self.args));
        }
        if !self.env.is_empty() {
            let env: Map<_, _> = self
                .env
                .iter()
                .map(|(name, value)| {
                    let value = match value {
                        EnvValue::Plain(value) => json!({ "value": value }),
                        EnvValue::Vault(id) => json!({ "credential_ref": { "vault_ref": id } }),
                    };
                    (name.clone(), value)
                })
                .collect();
            entry.insert("env".into(), Value::Object(env));
        }
        entry.insert("access".into(), json!(self.access.word()));
        if self.access.limited() && !self.folders.is_empty() {
            entry.insert("folders".into(), json!(self.folders));
        }
        if let Some(cwd) = &self.cwd
            && !self.no_folder()
        {
            entry.insert("cwd".into(), json!(cwd));
        }
        self.limits.write(&mut entry);
        Value::Object(entry)
    }

    /// The one settings edit that writes the entry as the server `slug`.
    pub fn edit(&self, slug: &str) -> Edit {
        Edit {
            module_id: MODULE_ID.into(),
            layer: PERSON_LAYER.into(),
            path: path(slug),
            workspace_id: None,
            project_id: None,
            action: EditAction::Set(self.value()),
        }
    }

    /// The program and its arguments as the review shows them on one line,
    /// joined by single spaces. A part that is empty or holds a space or a
    /// double quote stands in double quotes, so two parts never read as one.
    /// For reading only: what is written is each part as typed.
    pub fn program_line(&self) -> String {
        std::iter::once(&self.command)
            .chain(&self.args)
            .map(|part| shown(part))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// One part of the program line. Inside the quotes a double quote has a
/// backslash before it, and backslashes just before a quote are doubled, as
/// on a Windows command line, so an ordinary Windows path keeps its look.
pub(super) fn shown(part: &str) -> String {
    if !part.is_empty() && !part.contains(|ch: char| ch.is_whitespace() || ch == '"') {
        return part.to_owned();
    }
    let mut line = String::with_capacity(part.len() + 2);
    line.push('"');
    let mut backslashes = 0;
    for ch in part.chars() {
        if ch == '"' {
            line.extend(std::iter::repeat_n('\\', backslashes + 1));
        }
        backslashes = if ch == '\\' { backslashes + 1 } else { 0 };
        line.push(ch);
    }
    line.extend(std::iter::repeat_n('\\', backslashes));
    line.push('"');
    line
}
