//! The rules of a key the vault keeps as several values, such as App Store
//! Connect's issuer, key id and private key, which `key.create` takes field
//! by field. An install card's key form and the Add dialog's form follow
//! the same rules: which catalog entries are such a key, which field lists
//! this app can fill in, the optional name the key is kept under, how a
//! chosen file is read, and what a press on the Add dialog's Add key
//! authorises. Nothing here holds a typed or read value except while a file
//! is being read into [`KeyText`].

use std::io::Read;
use std::path::Path;

use serde::Serialize;
use zeroize::Zeroizing;

use crate::gate::Operation;
use crate::wire::Op;
use crate::wire::connect::{Field, FieldKind};
use crate::wire::login::create::KeyText;
use crate::wire::login::{AccountId, Provider, ProviderMode};

/// The line under the Add dialog's form.
pub const NOTE: &str =
    "Use a different name for each key. Adding a key doesn\u{2019}t give any Fonso access to it.";
/// The placeholder of the form's Name field: a name may be left out.
pub const NAME_PLACEHOLDER: &str = "Optional";
/// The longest name a key can be kept under.
pub const NAME_MOST: usize = 64;

/// Only this standalone token-key form has an atomic local creation option.
pub fn offers_local(entry: &Provider) -> bool {
    entry.id == "tokenkey:appstoreconnect" && entry.provider == "appstoreconnect" && fillable(entry)
}

/// Whether `entry` is a key the vault keeps as several values: a key row
/// that lists the fields `key.create` takes. Such a key is never added by
/// a sign-in, whatever its fields are.
pub fn several_values(entry: &Provider) -> bool {
    entry.mode == ProviderMode::Key && !entry.fields.is_empty()
}

/// Whether the Add dialog can offer a form for `entry`, a key of several
/// values: each field is text or a file, named, labelled, with room for at
/// least one byte, and no two fields share a name. The key belongs to no
/// account, since `key.create` names none. Anything else is a shape this
/// app can't fill in, so the entry offers nothing rather than a sign-in.
pub fn fillable(entry: &Provider) -> bool {
    several_values(entry) && entry.account_id == AccountId::None && fields_fillable(&entry.fields)
}

fn fields_fillable(fields: &[Field]) -> bool {
    fields.iter().enumerate().all(|(at, field)| {
        matches!(field.kind, FieldKind::Text | FieldKind::File)
            && !field.name.trim().is_empty()
            && !field.label.trim().is_empty()
            && field.max_bytes > 0
            && fields[..at].iter().all(|before| before.name != field.name)
    })
}

/// The optional name a key is kept under, as the form's Name field holds
/// it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyName<'a> {
    /// Nothing typed, or only spaces: the key is kept without a name.
    Unnamed,
    /// The name, without the spaces around it.
    Named(&'a str),
    /// Not a name the vault keeps a key under, so nothing can be sent.
    NotAllowed,
}

/// The name typed into the Name field: 1 to 64 ASCII letters, digits,
/// dots, underscores or hyphens, or nothing at all.
pub fn name(typed: &str) -> KeyName<'_> {
    let name = typed.trim();
    if name.is_empty() {
        KeyName::Unnamed
    } else if name_problem(name).is_some() {
        KeyName::NotAllowed
    } else {
        KeyName::Named(name)
    }
}

/// Explain the first invalid character before counting bytes: a single
/// accented letter can take more than one byte but isn't a length error.
pub fn name_problem(typed: &str) -> Option<&'static str> {
    let name = typed.trim();
    for byte in name.bytes() {
        if byte.is_ascii_whitespace() {
            return Some("Use a hyphen instead of a space in the name.");
        }
        if !(byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-')) {
            return Some("Use only A–Z, a–z, 0–9, dots, hyphens and underscores in the name.");
        }
    }
    (name.len() > NAME_MOST).then_some("Use 64 characters or fewer for the name.")
}

impl<'a> KeyName<'a> {
    /// The name to send, if any; None too for a name that can't be sent.
    pub fn sent(self) -> Option<&'a str> {
        match self {
            Self::Named(name) => Some(name),
            Self::Unnamed | Self::NotAllowed => None,
        }
    }
}

/// Whether `text`, typed into a text field, fits the field's size in
/// bytes, as the vault counts them.
pub fn fits(field: &Field, text: &str) -> bool {
    text.len() as u64 <= field.max_bytes
}

/// What a press on the Add dialog's Add key authorises: one `key.create`
/// for `provider` from the form opened `form`th, under `name` or none. A
/// card's press names the card's reference and never a form, so neither
/// can stand for the other, and a press on one form authorises nothing for
/// a form opened later. No value of the key is part of it.
pub fn add_operation(
    provider: &str,
    form: u64,
    name: Option<&str>,
    this_computer_only: bool,
) -> Operation {
    #[derive(Serialize)]
    struct Choice<'a> {
        form: u64,
        name: Option<&'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        this_computer_only: Option<bool>,
    }

    Operation {
        kind: Op::VaultKeyCreate.name(),
        target: provider.into(),
        choice: serde_json::to_string(&Choice {
            form,
            name,
            this_computer_only: this_computer_only.then_some(true),
        })
        .expect("the choice encodes"),
    }
}

/// A file chosen for a file field, as read.
pub enum Chosen {
    /// The file's text, exactly as it is on disk.
    Text(KeyText),
    /// The file holds more than the field takes. Nothing of it is kept.
    TooLarge,
    /// The file isn't an ordinary file of text: a folder, a device, or
    /// bytes that aren't UTF-8 text. Nothing of it is kept.
    NotText,
    /// The file couldn't be opened or read, for this reason.
    Unreadable(std::io::ErrorKind),
}

/// Reads the file at `path` for a field that takes at most `max_bytes`.
/// Only an ordinary file is opened, and at most one byte more than the
/// field takes is read, however large the file says it is or grows to.
/// The text is kept exactly: bytes that aren't text are refused, never
/// rewritten. Every byte read lives only in memory erased when it goes.
pub fn read_file(path: &Path, max_bytes: u64) -> Chosen {
    match std::fs::metadata(path) {
        Ok(meta) if !meta.is_file() => return Chosen::NotText,
        Ok(meta) if meta.len() > max_bytes => return Chosen::TooLarge,
        Ok(_) => {}
        Err(error) => return Chosen::Unreadable(error.kind()),
    }
    let mut file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) => return Chosen::Unreadable(error.kind()),
    };
    // The file may have been swapped since it was looked at: what was
    // opened is checked again.
    match file.metadata() {
        Ok(meta) if !meta.is_file() => return Chosen::NotText,
        Ok(_) => {}
        Err(error) => return Chosen::Unreadable(error.kind()),
    }
    let Ok(room) = usize::try_from(max_bytes.saturating_add(1)) else {
        return Chosen::TooLarge;
    };
    // Sized once, so the buffer never moves and leaves a copy behind.
    let mut bytes = Zeroizing::new(vec![0u8; room]);
    let mut read = 0;
    while read < room {
        match file.read(&mut bytes[read..]) {
            Ok(0) => break,
            Ok(count) => read += count,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Chosen::Unreadable(error.kind()),
        }
    }
    if read == room {
        return Chosen::TooLarge;
    }
    bytes.truncate(read);
    let owned = std::mem::take(&mut *bytes);
    match String::from_utf8(owned) {
        Ok(text) if !text.contains('\0') => Chosen::Text(KeyText::new(text)),
        Ok(text) => {
            drop(KeyText::new(text));
            Chosen::NotText
        }
        Err(error) => {
            drop(Zeroizing::new(error.into_bytes()));
            Chosen::NotText
        }
    }
}

#[cfg(test)]
mod tests;
