//! Sudo passwords that work only on another of the person's computers.
//!
//! The vault keeps a sealed copy of each and can't use it here. It lists them
//! in `programs_elsewhere`, by computer, so that the password of a computer
//! that is gone can still be deleted. A password there and one of the same
//! name here are two secrets: nothing but the computer tells them apart.
//!
//! The member stands on its own, in either mode and while this computer
//! catches up. A vault without such passwords leaves it out, and one this app
//! can't read costs only itself.

use serde::Deserialize;
use serde_json::Value;

use super::super::sync::Synced;
use super::{Kind, UserTarget};

/// Another computer, by the vault's member id for it, and the passwords that
/// work only on it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct There {
    /// `fed-computer:` and the id of its pairing, or its machine id once it
    /// isn't paired any more.
    pub computer: String,
    pub passwords: Vec<Password>,
}

/// One sudo password of another computer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Password {
    pub name: String,
    /// The accounts sudo may run as with it.
    pub targets: Vec<UserTarget>,
    /// The values this vault holds, by which the person reviews the password
    /// before it is deleted. There is always one.
    pub sync: Synced,
    /// The vault needs an update before it can delete every value of this password.
    pub update_needed: bool,
}

/// The member as sent, or nothing where it is absent. What can't be read is
/// logged and left out: a list of the wrong shape, a computer, or one row.
pub(super) fn decode(member: Option<Value>) -> Vec<There> {
    let computers = match member {
        None => return Vec::new(),
        Some(Value::Array(computers)) => computers,
        Some(_) => {
            crate::log_line!("secrets: programs_elsewhere is not a list");
            return Vec::new();
        }
    };
    computers
        .into_iter()
        .filter_map(computer)
        .filter(|there| !there.passwords.is_empty())
        .collect()
}

fn computer(value: Value) -> Option<There> {
    #[derive(Deserialize)]
    struct Computer {
        computer: String,
        secrets: Vec<Value>,
    }
    let read = match serde_json::from_value::<Computer>(value) {
        Ok(read) => read,
        Err(error) => {
            crate::log_line!("secrets: skipped a computer with programs of its own: {error}");
            return None;
        }
    };
    if !is_member(&read.computer) {
        crate::log_line!("secrets: skipped a computer with programs of its own: no member id");
        return None;
    }
    let passwords = read
        .secrets
        .into_iter()
        .filter_map(|row| match password(row) {
            Ok(password) => Some(password),
            Err(why) => {
                crate::log_line!(
                    "secrets: skipped a program's secret on {}: {why}",
                    read.computer
                );
                None
            }
        })
        .collect();
    Some(There {
        computer: read.computer,
        passwords,
    })
}

pub(super) fn is_member(id: &str) -> bool {
    id.strip_prefix("fed-computer:")
        .is_some_and(crate::wire::vault_approval::is_fingerprint)
}

/// One row. The page words it as a password for sudo, and the person reviews
/// its values, so a row for anything else, or without a value, isn't readable.
fn password(row: Value) -> Result<Password, String> {
    #[derive(Deserialize)]
    struct Sync {
        #[serde(flatten)]
        values: Synced,
        #[serde(default)]
        update_needed: bool,
    }

    #[derive(Deserialize)]
    struct Row {
        name: String,
        kind: Kind,
        program: String,
        #[serde(rename = "use")]
        purpose: String,
        targets: Vec<UserTarget>,
        sync: Sync,
    }
    let row: Row = serde_json::from_value(row).map_err(|error| error.to_string())?;
    if row.kind != Kind::LocalProgram || row.program != "sudo" || row.purpose != "sudo_password" {
        return Err(format!("{} isn't a password for sudo", row.name));
    }
    if row.sync.values.items.is_empty() {
        return Err(format!("{} names no value", row.name));
    }
    Ok(Password {
        name: row.name,
        targets: row.targets,
        sync: row.sync.values,
        update_needed: row.sync.update_needed,
    })
}

#[cfg(test)]
mod tests;
