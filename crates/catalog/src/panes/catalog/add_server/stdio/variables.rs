//! The environment variables of a new program: their rows on the page the
//! program is set up on, which of them are secret and kept in the vault, and the
//! `env` they come to in the settings entry
//! ([`super::entry::Entry::env`]).
//!
//! A row is secret until the person unticks Secret, whether they added it or
//! an import brought it. A secret's text is never held here: it sits in the
//! window's protected field for that row, which tells this page only that it
//! changed ([`Variables::key_edited`]). Save program ([`super::save`]) takes
//! the text from there, keeps it in the vault under a name made of the
//! server and the variable, and writes only the vault's id in the settings.
//!
//! The vault lets a program read a key only while the approved settings name
//! it, which this computer can tell the vault only when settings changes
//! need approval here. Subconscious says whether they do (`config.status`).
//! Where they don't, no row can be secret: whatever was held as a secret is
//! erased, never turned into a value the settings would show.
//!
//! A key this opening of the dialog kept stays in the vault when the save
//! then stops. The next press uses it again only for the same row, text,
//! variable and server, and only when a read of the vault's list sent after
//! the stop shows exactly that key. Other text under the same name can't be
//! saved while the vault still holds the key.
//!
//! # Joining it to the window
//!
//! - The window keeps one protected field for each secret row, by its
//!   [`RowId`], and drops the field when the row goes, stops being secret,
//!   or the dialog closes. A field stays as it is while a press is out, so
//!   that a save that stopped can be pressed again.
//! - Opening the dialog, and each new daemon link, sends the read of
//!   [`Variables::ask_status`]. Try again sends it once more.
//! - While [`Variables::needs_vault`] says so, each change of the vault's
//!   list, a new link and Check again send the read of
//!   [`Variables::ask_vault`].

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Map, Value};
use subc_client_rs::CallError;
use subc_control::config::ConfigStatus;
use zeroize::Zeroizing;

use super::super::import::{self, variable_name_ok};
use super::super::receipt::{Receipt, Saved};
use super::{Asked, Latest, Reading};
use crate::wire::connectors::{self, Connector};

/// The state `config.status` reports when settings changes need approval on
/// this computer.
const APPROVAL_ON: &str = "stamped";
/// The start of the vault's name for a variable's key.
const KEY_PREFIX: &str = "mcp-env-";
/// The start of the vault's id of any key kept under a name.
const ID_PREFIX: &str = "apikey:";
/// What the vault keeps for gateways inside such a name.
const GATEWAYS: &str = "-gw-";
/// How many different keys all local servers together may name.
pub const MOST_KEYS: usize = 32;

/// What the page says where a program can't be given a saved key.
pub const NO_SECRETS: &str = "This computer can\u{2019}t give a program a saved key yet. That comes with a CortexKit update. Don\u{2019}t enter a password or key here: values are saved in this computer\u{2019}s settings.";
/// What it says when it can't find out. Try again reads once more.
pub const SECRETS_UNCHECKED: &str =
    "Couldn\u{2019}t check whether this computer can give a program a saved key.";
/// What it says of a server's name under which the vault keeps no key.
pub const NAME_HOLDS_NO_KEY: &str =
    "Give the server another name. This one can\u{2019}t hold a saved key.";
/// What it says once the local servers would name more than [`MOST_KEYS`].
pub const TOO_MANY_KEYS: &str = "The programs on this computer can use 32 saved keys in all. Remove a secret variable to save this program.";
/// What the page says while it finds out.
pub const SECRETS_UNREAD: &str =
    "Checking whether this computer can give a program a saved key\u{2026}";
/// What a row says while it has no name, and while it has no value.
pub const NAME_EMPTY: &str = "Name the variable, or remove it.";
pub const VALUE_EMPTY: &str = "Enter a value, or remove the variable.";
/// What a row says of a name no variable can have.
pub const NAME_RULE: &str = "A variable\u{2019}s name can\u{2019}t have an equals sign in it.";
/// What a row says when another row has the same name.
pub const SAME_NAME: &str = "Another variable already has this name. Choose another name.";
/// What a row says while the vault is asked for the key kept before.
pub const CHECKING_KEY: &str = "Checking the saved key in the vault\u{2026}";
/// What it says when the vault's list couldn't be read. Check again reads it
/// once more.
pub const KEY_UNCHECKED: &str = "Couldn\u{2019}t check the saved key in the vault.";

/// What became of a row's key after a save that stopped.
pub const STOP_NOTHING: &str = "Nothing was saved. The server wasn\u{2019}t installed.";
pub const STOP_MAYBE: &str = "The key may have been saved. The server wasn\u{2019}t installed.";
pub const STOP_NOT_USED: &str =
    "The key was saved but not used. The server wasn\u{2019}t installed.";
pub const STOP_ALREADY: &str = "A key for this server is already saved. You can remove it in Sign-ins & keys. The server wasn\u{2019}t installed.";

/// The words for what became of a key.
pub fn key_words(saved: Saved) -> &'static str {
    match saved {
        Saved::Nothing => STOP_NOTHING,
        Saved::Maybe => STOP_MAYBE,
        Saved::NotUsed => STOP_NOT_USED,
        Saved::Already => STOP_ALREADY,
    }
}

/// The vault's name for the key of the variable `name` of the server `slug`.
fn vault_name(slug: &str, name: &str) -> String {
    format!("{KEY_PREFIX}{slug}:{name}")
}

/// The vault's id of the key it keeps under `vault_name`.
pub(super) fn vault_id(vault_name: &str) -> String {
    format!("{ID_PREFIX}{vault_name}")
}

/// Whether the vault keeps a variable's key for the server `slug`. It keeps
/// names with [`GATEWAYS`] in them for gateways.
fn slug_holds_keys(slug: &str) -> bool {
    !format!("{KEY_PREFIX}{slug}").contains(GATEWAYS)
}

/// The vault ids that the variables of `servers` name, each once.
fn named_keys(servers: &Map<String, Value>) -> BTreeSet<String> {
    servers
        .values()
        .filter_map(|entry| entry.get("env")?.as_object())
        .flat_map(Map::values)
        .filter_map(|variable| variable.pointer("/credential_ref/vault_ref")?.as_str())
        .map(str::to_owned)
        .collect()
}

/// A number no row and no text of a row in this run of the app has had.
fn next() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// One row, wherever it stands in the list. No other row in this run of the
/// app has the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RowId(u64);

#[derive(Clone, Debug, PartialEq, Eq)]
enum Held {
    /// The value as typed, which the settings show as it is.
    Plain(String),
    /// A secret, whose text only the row's protected field holds; `filled`
    /// when that isn't blank.
    Secret { filled: bool },
}

/// One variable as the page shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    id: RowId,
    name: String,
    held: Held,
    /// Changes with every change of the value, so that two equal ones mean
    /// the same text.
    revision: u64,
    /// The row isn't secret because this computer can't keep one, not
    /// because the person said so.
    forced: bool,
}

impl Row {
    fn new(name: String, held: Held) -> Self {
        Self {
            id: RowId(next()),
            name,
            held,
            revision: next(),
            forced: false,
        }
    }

    fn hold(&mut self, held: Held) {
        self.held = held;
        self.revision = next();
    }

    pub fn id(&self) -> RowId {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether Secret is ticked.
    pub fn secret(&self) -> bool {
        matches!(self.held, Held::Secret { .. })
    }

    /// The value of a row that isn't secret.
    pub fn value(&self) -> Option<&str> {
        match &self.held {
            Held::Plain(value) => Some(value),
            Held::Secret { .. } => None,
        }
    }

    /// Its line on the review ([`Variable::line`]), which stands while
    /// something stops the save too.
    pub fn line(&self) -> String {
        line(&self.name, self.value())
    }

    fn empty(&self) -> bool {
        match &self.held {
            Held::Plain(value) => value.is_empty(),
            Held::Secret { filled } => !filled,
        }
    }
}

/// How the review shows the variable `name`: with its value, or without one
/// as a secret, which never shows, not even its length.
fn line(name: &str, value: Option<&str>) -> String {
    format!("{name} \u{b7} {}", value.unwrap_or("kept in the vault"))
}

/// Whether this computer can give a program a saved key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Secrets {
    /// Not read yet.
    Unread,
    /// Couldn't be read ([`SECRETS_UNCHECKED`]).
    Unchecked,
    /// It can't ([`NO_SECRETS`]): Secret is off and disabled for every row.
    Off,
    /// It can.
    On,
}

/// How a reviewed variable gets its value in the settings entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// Written as it is.
    Plain(String),
    /// A secret to keep in the vault under this name first.
    New { vault_name: String },
    /// A secret an earlier press of this opening kept under this name, as
    /// the vault's list still shows it.
    Kept {
        vault_name: String,
        receipt: Receipt,
    },
}

/// One variable as the person reviews it. Two equal ones hold the same text
/// in the same row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variable {
    pub row: RowId,
    pub revision: u64,
    pub name: String,
    pub source: Source,
}

impl Variable {
    /// Its line on the review.
    pub fn line(&self) -> String {
        let value = match &self.source {
            Source::Plain(value) => Some(value.as_str()),
            Source::New { .. } | Source::Kept { .. } => None,
        };
        line(&self.name, value)
    }
}

/// Why the variables stop Continue and Save program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocked {
    /// The row has no name yet.
    NameEmpty(RowId),
    /// No variable can have the row's name.
    Name(RowId),
    /// A row above it has the same name.
    SameName(RowId),
    /// The row has no value yet.
    ValueEmpty(RowId),
    /// Whether a secret can be kept hasn't been read yet.
    SecretsUnread,
    /// That couldn't be read. Try again reads it once more.
    SecretsUnchecked,
    /// The vault keeps no key under the server's name.
    NameHoldsNoKey,
    /// The local servers would name too many keys.
    TooManyKeys,
    /// The vault is being asked for the key kept for the row before.
    CheckingKey(RowId),
    /// It couldn't be asked. Check again asks once more.
    KeyUnchecked(RowId),
    /// The vault holds a key under the row's name that isn't this text.
    KeyInUse(RowId),
}

impl Blocked {
    /// What the page says of it. A read still out says nothing here: the page
    /// says what it waits for itself.
    pub fn words(self) -> Option<&'static str> {
        match self {
            Self::SecretsUnread => None,
            Self::NameEmpty(_) => Some(NAME_EMPTY),
            Self::ValueEmpty(_) => Some(VALUE_EMPTY),
            Self::Name(_) => Some(NAME_RULE),
            Self::SameName(_) => Some(SAME_NAME),
            Self::SecretsUnchecked => Some(SECRETS_UNCHECKED),
            Self::NameHoldsNoKey => Some(NAME_HOLDS_NO_KEY),
            Self::TooManyKeys => Some(TOO_MANY_KEYS),
            Self::CheckingKey(_) => Some(CHECKING_KEY),
            Self::KeyUnchecked(_) => Some(KEY_UNCHECKED),
            Self::KeyInUse(_) => Some(STOP_ALREADY),
        }
    }

    /// The row it is said of, or none when it is said of the page.
    pub fn row(self) -> Option<RowId> {
        match self {
            Self::NameEmpty(row)
            | Self::Name(row)
            | Self::SameName(row)
            | Self::ValueEmpty(row)
            | Self::CheckingKey(row)
            | Self::KeyUnchecked(row)
            | Self::KeyInUse(row) => Some(row),
            Self::SecretsUnread
            | Self::SecretsUnchecked
            | Self::NameHoldsNoKey
            | Self::TooManyKeys => None,
        }
    }
}

/// What an answer to a read of `config.status` did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatusTaken {
    /// Whether anything shown changed.
    pub changed: bool,
    /// The rows that were secret and no longer are: the window erases the
    /// protected field of each.
    pub erased: Vec<RowId>,
}

/// What became of one secret variable's key in a press that stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyFate {
    pub row: RowId,
    pub revision: u64,
    pub vault_name: String,
    pub saved: Saved,
    /// The key as the vault kept it, when that is known.
    pub receipt: Option<Receipt>,
}

/// A name under which the vault holds, or may hold, a key this opening sent
/// or found there.
#[derive(Clone, Debug)]
struct Used {
    row: RowId,
    revision: u64,
    receipt: Option<Receipt>,
}

/// The variables of one opening of the dialog.
#[derive(Debug, Default)]
pub struct Variables {
    rows: Vec<Row>,
    /// Whether settings changes need approval on this computer.
    approval: Latest<bool>,
    /// The names used so far, by the vault's name.
    used: BTreeMap<String, Used>,
    /// The vault's list as last read since the last press stopped.
    vault: Latest<Vec<Connector>>,
    /// What the last press that stopped says of each row's key.
    said: BTreeMap<RowId, Saved>,
}

impl Variables {
    /// The dialog moved to another window, or opened again in place of this
    /// one: the names and the values that aren't secret. A secret is entered
    /// anew, and no kept key is used again.
    pub fn moved(&self) -> Self {
        let rows = self
            .rows
            .iter()
            .map(|row| {
                let held = match &row.held {
                    Held::Plain(value) => Held::Plain(value.clone()),
                    Held::Secret { .. } => Held::Secret { filled: false },
                };
                Row {
                    forced: row.forced,
                    ..Row::new(row.name.clone(), held)
                }
            })
            .collect();
        Self {
            rows,
            ..Self::default()
        }
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    fn row(&mut self, id: RowId) -> Option<&mut Row> {
        self.rows.iter_mut().find(|row| row.id == id)
    }

    /// Whether settings changes need approval on this computer, once known.
    pub fn approval_on(&self) -> Option<bool> {
        self.approval.value().copied()
    }

    pub fn secrets(&self) -> Secrets {
        match (self.approval.reading(), self.approval.value()) {
            (Reading::Waiting, _) | (Reading::Read, None) => Secrets::Unread,
            (Reading::Failed, _) => Secrets::Unchecked,
            (Reading::Read, Some(false)) => Secrets::Off,
            (Reading::Read, Some(true)) => Secrets::On,
        }
    }

    /// Adds a variable: one more row, empty, and secret unless this computer
    /// can't keep one.
    pub fn add(&mut self) -> RowId {
        self.push(String::new(), false)
    }

    fn push(&mut self, name: String, filled: bool) -> RowId {
        let off = self.secrets() == Secrets::Off;
        let mut row = Row::new(name, Held::Secret { filled });
        if off {
            row.held = Held::Plain(String::new());
            row.forced = true;
        }
        let id = row.id;
        self.rows.push(row);
        id
    }

    pub fn remove(&mut self, id: RowId) -> bool {
        let before = self.rows.len();
        self.rows.retain(|row| row.id != id);
        self.rows.len() != before
    }

    /// An imported program's variables take the place of the rows. Every one
    /// is a secret: what comes back is the text each row's protected field
    /// takes. Where this computer can't keep a secret the texts are erased
    /// here, and the rows stay empty.
    pub fn import(&mut self, variables: Vec<import::Variable>) -> Vec<(RowId, Zeroizing<String>)> {
        self.rows.clear();
        let off = self.secrets() == Secrets::Off;
        variables
            .into_iter()
            .filter_map(|variable| {
                let text = variable.value.into_text();
                let id = self.push(variable.name, filled(&text));
                (!off).then_some((id, text))
            })
            .collect()
    }

    /// Each edit is true when it changed the row.
    pub fn edit_name(&mut self, id: RowId, name: &str) -> bool {
        match self.row(id) {
            Some(row) if row.name != name => {
                name.clone_into(&mut row.name);
                true
            }
            _ => false,
        }
    }

    /// The value of a row that isn't secret, as typed now.
    pub fn edit_value(&mut self, id: RowId, value: &str) -> bool {
        match self.row(id) {
            Some(row) if row.value().is_some_and(|held| held != value) => {
                row.hold(Held::Plain(value.to_owned()));
                true
            }
            _ => false,
        }
    }

    /// The protected field of a secret row changed to `text`, which isn't
    /// kept: only whether it is blank, as the vault reads it.
    pub fn key_edited(&mut self, id: RowId, text: &str) -> bool {
        match self.row(id) {
            Some(row) if row.secret() => {
                row.hold(Held::Secret {
                    filled: filled(text),
                });
                true
            }
            _ => false,
        }
    }

    /// The person clicked Secret. Unticking it erases the row's value, so
    /// what was typed as a secret never shows; ticking it moves the value
    /// into the protected field. What comes back is the text that field
    /// holds from now on, or none when nothing changed: while this computer
    /// can't keep a secret, nothing can be ticked.
    pub fn set_secret(&mut self, id: RowId, secret: bool) -> Option<Zeroizing<String>> {
        if self.secrets() == Secrets::Off {
            return None;
        }
        let row = self.row(id).filter(|row| row.secret() != secret)?;
        row.forced = false;
        let text = match std::mem::replace(&mut row.held, Held::Plain(String::new())) {
            Held::Plain(value) => Zeroizing::new(value),
            Held::Secret { .. } => Zeroizing::default(),
        };
        if secret {
            row.hold(Held::Secret {
                filled: filled(&text),
            });
        } else {
            row.hold(Held::Plain(String::new()));
        }
        Some(text)
    }

    /// A read of `config.status` is being sent.
    pub fn ask_status(&mut self) -> Asked {
        self.approval.ask()
    }

    /// The status read as `asked` answered, or failed (none). Where it says
    /// that no secret can be kept, every secret is erased and its row left
    /// empty. Where it says again that one can, a row still empty since then
    /// is secret again.
    pub fn status_answered(&mut self, asked: Asked, status: Option<&ConfigStatus>) -> StatusTaken {
        let mut taken = StatusTaken {
            changed: self
                .approval
                .answer(asked, status.map(|status| status.state == APPROVAL_ON)),
            erased: Vec::new(),
        };
        if !taken.changed {
            return taken;
        }
        match self.secrets() {
            Secrets::Off => {
                for row in self.rows.iter_mut().filter(|row| row.secret()) {
                    row.hold(Held::Plain(String::new()));
                    row.forced = true;
                    taken.erased.push(row.id);
                }
            }
            Secrets::On => {
                for row in self.rows.iter_mut().filter(|row| row.forced) {
                    row.forced = false;
                    if row.empty() {
                        row.hold(Held::Secret { filled: false });
                    }
                }
            }
            Secrets::Unread | Secrets::Unchecked => {}
        }
        taken
    }

    /// Whether the vault's list says anything about these variables: a key
    /// was, or may have been, kept for one of them.
    pub fn needs_vault(&self) -> bool {
        !self.used.is_empty()
    }

    /// A read of the vault's list (`connectors.list`) is being sent.
    pub fn ask_vault(&mut self) -> Asked {
        self.vault.ask()
    }

    /// The vault's list read as `asked` answered. True when anything shown
    /// changed.
    pub fn vault_answered(&mut self, asked: Asked, reply: Result<&[u8], &CallError>) -> bool {
        let rows = reply
            .ok()
            .and_then(|body| connectors::decode_list(body).ok());
        self.vault.answer(asked, rows)
    }

    /// The daemon link changed or went: whether a secret can be kept, and
    /// what the vault holds, are read again on the new one. The rows stay.
    pub fn link_changed(&mut self) {
        self.approval.retire();
        self.vault.retire();
    }

    /// A press went out: what the last one said of the keys goes.
    pub fn pressed(&mut self) {
        self.said.clear();
    }

    /// A press stopped, and `keys` is what became of each secret's key. A
    /// key kept is used again only once the vault's list, read from now on,
    /// shows it.
    pub fn stopped(&mut self, keys: &[KeyFate]) {
        self.said = keys.iter().map(|key| (key.row, key.saved)).collect();
        for key in keys.iter().filter(|key| key.saved != Saved::Nothing) {
            self.used.insert(
                key.vault_name.clone(),
                Used {
                    row: key.row,
                    revision: key.revision,
                    receipt: key.receipt.clone(),
                },
            );
        }
        self.vault.retire();
    }

    /// What the last press that stopped says of the row's key.
    pub fn said(&self, id: RowId) -> Option<&'static str> {
        self.said.get(&id).copied().map(key_words)
    }

    /// Where the secret row's value comes from for the server `slug`.
    fn secret(&self, row: &Row, slug: &str) -> Result<Source, Blocked> {
        let vault_name = vault_name(slug, &row.name);
        let Some(used) = self.used.get(&vault_name) else {
            return Ok(Source::New { vault_name });
        };
        let rows = match (self.vault.reading(), self.vault.value()) {
            (Reading::Read, Some(rows)) => rows,
            (Reading::Failed, _) => return Err(Blocked::KeyUnchecked(row.id)),
            _ => return Err(Blocked::CheckingKey(row.id)),
        };
        let id = vault_id(&vault_name);
        if rows.iter().all(|listed| listed.id != id) {
            // The person removed the key, or it was never kept.
            return Ok(Source::New { vault_name });
        }
        match &used.receipt {
            Some(receipt)
                if (used.row, used.revision) == (row.id, row.revision)
                    && receipt.listed_in(rows) =>
            {
                Ok(Source::Kept {
                    vault_name,
                    receipt: receipt.clone(),
                })
            }
            _ => Err(Blocked::KeyInUse(row.id)),
        }
    }

    /// What is wrong with what stands in the row's own fields: its name, or
    /// its value.
    pub fn row_problem(&self, id: RowId) -> Option<Blocked> {
        let at = self.rows.iter().position(|row| row.id == id)?;
        let row = &self.rows[at];
        if row.name.is_empty() {
            Some(Blocked::NameEmpty(id))
        } else if !variable_name_ok(&row.name) {
            Some(Blocked::Name(id))
        } else if self.rows[..at].iter().any(|above| above.name == row.name) {
            Some(Blocked::SameName(id))
        } else {
            row.empty().then_some(Blocked::ValueEmpty(id))
        }
    }

    /// Whether a row waits for an answer that hasn't come or couldn't be
    /// read: whether this computer keeps secrets, or whether the vault still
    /// holds a row's key.
    pub fn waits(&self, stopped: Option<Blocked>) -> bool {
        (self.rows.iter().any(Row::secret) && self.secrets() != Secrets::On)
            || matches!(
                stopped,
                Some(Blocked::CheckingKey(_) | Blocked::KeyUnchecked(_))
            )
    }

    /// The variables the server `slug` is given, in row order, or what stops
    /// Continue and Save program. `servers` are the local servers already in
    /// the settings. What has words is found first, so that a row still
    /// being filled in doesn't hide it.
    pub fn check(
        &self,
        slug: &str,
        servers: &Map<String, Value>,
    ) -> Result<Vec<Variable>, Blocked> {
        let named = || self.rows.iter().filter(|row| !row.name.is_empty());
        let mut names = BTreeSet::new();
        for row in named() {
            if !variable_name_ok(&row.name) {
                return Err(Blocked::Name(row.id));
            }
            if !names.insert(row.name.as_str()) {
                return Err(Blocked::SameName(row.id));
            }
        }
        let secret = self.rows.iter().any(Row::secret);
        if secret {
            if self.secrets() == Secrets::Unchecked {
                return Err(Blocked::SecretsUnchecked);
            }
            if !slug_holds_keys(slug) {
                return Err(Blocked::NameHoldsNoKey);
            }
            let mut keys = named_keys(servers);
            keys.extend(
                named()
                    .filter(|row| row.secret())
                    .map(|row| vault_id(&vault_name(slug, &row.name))),
            );
            if keys.len() > MOST_KEYS {
                return Err(Blocked::TooManyKeys);
            }
        }
        let variables = named()
            .map(|row| {
                let source = match &row.held {
                    Held::Plain(value) => Source::Plain(value.clone()),
                    Held::Secret { .. } => self.secret(row, slug)?,
                };
                Ok(Variable {
                    row: row.id,
                    revision: row.revision,
                    name: row.name.clone(),
                    source,
                })
            })
            .collect::<Result<_, _>>()?;
        if secret && self.secrets() != Secrets::On {
            return Err(Blocked::SecretsUnread);
        }
        for row in &self.rows {
            if row.name.is_empty() {
                return Err(Blocked::NameEmpty(row.id));
            }
            if row.empty() {
                return Err(Blocked::ValueEmpty(row.id));
            }
        }
        Ok(variables)
    }
}

/// Whether `text` is a key the vault would keep: it leaves out surrounding
/// spaces and refuses an empty one.
fn filled(text: &str) -> bool {
    !text.trim().is_empty()
}

#[cfg(test)]
mod tests;
