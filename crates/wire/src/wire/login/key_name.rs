//! The name a key or an account added from the Add dialog's list is kept
//! under. A catalog entry's key or account is kept under the entry's id,
//! such as `apikey:openai` or `antigravity:google`; a second one for the
//! same entry needs a name of its own, which the vault keeps it under as
//! `apikey:openai:<name>` or `antigravity:google:<name>`. The list offers
//! the first free name of the form `key-2`, `key-3`… (`account-2`… for a
//! browser or code sign-in) once the vault holds one for the entry, and
//! says why in one line. Nothing here holds a key.

use std::borrow::Cow;

use crate::wire::login::ProviderMode;

/// What a catalog entry adds, and so what its Name field names: a key, or
/// an account signed in to through the browser or with a code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Key,
    Account,
}

impl Kind {
    /// The kind an entry of `mode` adds; none for a mode this app doesn't
    /// know, which the list never offers.
    pub fn of(mode: ProviderMode) -> Option<Self> {
        match mode {
            ProviderMode::Key => Some(Self::Key),
            ProviderMode::Browser | ProviderMode::Device => Some(Self::Account),
            ProviderMode::Unknown => None,
        }
    }

    /// The word the free names begin with, as in `key-2` or `account-2`.
    fn stem(self) -> &'static str {
        match self {
            Self::Key => "key",
            Self::Account => "account",
        }
    }
}

/// The Name field's label, and its placeholder while nothing is typed.
pub const NAME: &str = "Name";
pub const PLACEHOLDER: &str = "Optional";
/// Under the Name field when the vault refused the name as one it doesn't
/// keep a key or an account under.
pub const NOT_ALLOWED: &str =
    "The vault didn’t accept this name. Use one without spaces, colons or |.";

/// The id `login.start` adds the key or the account under: the entry's own id, or the id
/// and the name after a colon. Every start from the list builds it here.
pub fn start_id(entry_id: &str, name: Option<&str>) -> String {
    match name {
        Some(name) => format!("{entry_id}:{name}"),
        None => entry_id.to_owned(),
    }
}

/// The name as typed into the Name field: `Ok(None)` for nothing typed, the
/// name without the spaces around it, or why the vault won't keep a key
/// or an account under it. The vault's rule for the name, the same for a
/// key and an account: not empty, and no colon, no `|`, no space and no
/// control character. Any length is allowed.
pub fn name(typed: &str) -> Result<Option<&str>, &'static str> {
    let name = typed.trim();
    if name.is_empty() {
        return Ok(None);
    }
    if name
        .chars()
        .any(|ch| matches!(ch, ':' | '|') || ch.is_whitespace() || ch.is_control())
    {
        return Err("Use a name without spaces, colons or |.");
    }
    Ok(Some(name))
}

/// Whether the vault's list `ids` already holds a key or an account for the
/// entry `entry_id`: under the entry's own id, or under it with a name.
pub fn holds_key<'a>(entry_id: &str, ids: impl IntoIterator<Item = &'a str>) -> bool {
    ids.into_iter().any(|id| under_entry(entry_id, id))
}

/// Whether the vault keeps `id` under the catalog entry `entry_id`: the
/// entry's own id, or the entry's id and a name after a colon. The id of
/// another entry that only begins the same way, such as
/// `apikey:openai-codex` beside `apikey:openai`, is not one.
pub fn under_entry(entry_id: &str, id: &str) -> bool {
    id == entry_id
        || id
            .strip_prefix(entry_id)
            .is_some_and(|rest| rest.starts_with(':'))
}

/// The name the Name field starts with: none while the vault's list holds
/// nothing for the entry, else the first of `key-2`, `key-3`… (for an
/// account `account-2`, `account-3`…) that nothing in the list is kept
/// under.
pub fn free_name<'a>(
    kind: Kind,
    entry_id: &str,
    ids: impl IntoIterator<Item = &'a str> + Clone,
) -> Option<String> {
    if !holds_key(entry_id, ids.clone()) {
        return None;
    }
    (2..).map(|n| format!("{}-{n}", kind.stem())).find(|name| {
        let id = start_id(entry_id, Some(name));
        !ids.clone().into_iter().any(|held| held == id)
    })
}

/// The line under the Name field while the vault holds a key or an account
/// for the entry, `provider` being the service's name.
pub fn caption(kind: Kind, provider: &str) -> String {
    match kind {
        Kind::Key => format!("Another {provider} key is already saved. Give this one a name."),
        Kind::Account => {
            format!("Another {provider} account is already signed in. Give this one a name.")
        }
    }
}

/// The line under the Name field when the vault already has a key or an
/// account under the name sent; with no name sent, the one under the
/// entry's own id.
pub fn taken(kind: Kind, name: Option<&str>, provider: &str) -> Cow<'static, str> {
    match (kind, name) {
        (Kind::Key, Some(name)) => {
            format!("A key named {name} already exists. Choose another name.").into()
        }
        (Kind::Account, Some(_)) => "An account with this name is already signed in.".into(),
        (_, None) => caption(kind, provider).into(),
    }
}

#[cfg(test)]
mod tests;
