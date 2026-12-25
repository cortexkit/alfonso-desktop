//! The facts and wording shown for a vault access approval.

use crate::clock::Zone;
use crate::code_text::CodeLine;
use crate::wire::consent::served_time::Clock;
use crate::wire::health::ModuleNames;
use crate::wire::vault_cards::{Access, AccessKind, AccessPrincipal, GrantKind, VaultCard};

pub const UNREADABLE: &str = "This request can’t be read here, so it can’t be approved.";
pub const UNREADABLE_TITLE: &str = "A request for the vault";
pub const EXPIRED: &str = "This request has expired. Start it again where you began it.";
pub const LOST: &str = "Couldn’t confirm the approval.";
pub const NOT_ACCEPTED: &str = "The computer didn’t accept the approval, so nothing changed.";
pub const REQUESTER: &str = concat!(crate::module_name!(CLAUSTRUM), " asks");
pub const APPROVE: &str = "Approve";
pub const DECLINE: &str = "Decline";
pub const SAME_APPROVAL: &str = "Sends the same approval again";
pub const GRANTS: &str = "It will be able to:";
pub const ZERO: &str = "It asks for no access. You can give it access later.";
pub const NOT_VAULT_HOME: &str =
    "This request didn't come from the computer that holds your vault.";
pub const KIND: &str = "vault_access";
pub const SHOW_ALL: &str = "Show all";
const CODE_NAME_LIMIT: usize = 120;

/// A sentence with an optional escaped value shown in a monospace font.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Words {
    pub before: String,
    pub code: Option<String>,
    pub after: &'static str,
    preview: Option<String>,
}

impl Words {
    fn plain(text: impl Into<String>) -> Self {
        Self {
            before: text.into(),
            code: None,
            after: "",
            preview: None,
        }
    }

    fn code(before: &str, value: &str, after: &'static str) -> Self {
        let escape = |code: &str| {
            CodeLine::read(code, false)
                .0
                .into_iter()
                .map(|token| token.text)
                .collect()
        };
        Self {
            before: before.into(),
            code: Some(escape(value)),
            after,
            preview: value
                .char_indices()
                .nth(CODE_NAME_LIMIT)
                .map(|(byte, _)| escape(&value[..byte])),
        }
    }

    pub fn can_expand(&self) -> bool {
        self.preview.is_some()
    }

    pub fn visible_code(&self, expanded: bool) -> Option<&str> {
        if expanded {
            self.code.as_deref()
        } else {
            self.preview.as_deref().or(self.code.as_deref())
        }
    }
}

impl std::fmt::Display for Words {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}{}{}",
            self.before,
            self.code.as_deref().unwrap_or(""),
            self.after
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessView {
    pub title: Words,
    pub names: Vec<Words>,
    /// Absent for an unreadable card, empty for an enrollment with no grants.
    pub grants: Option<Vec<Words>>,
    pub computer: Option<String>,
    pub expiry: Option<String>,
    pub expired: bool,
}

pub fn title(access: Option<&Access>, modules: &ModuleNames) -> Words {
    match access.map(|access| &access.kind) {
        None => Words::plain(UNREADABLE_TITLE),
        Some(AccessKind::Enroll {
            display_name,
            final_name,
            ..
        }) => match display_name {
            Some(display) => Words::plain(format!("Add the plugin “{display}”?")),
            None => Words::code("Add the plugin ", final_name, "?"),
        },
        Some(AccessKind::Grant(AccessPrincipal::Module(id))) => match modules.display_name(id) {
            Some(name) => Words::plain(format!("Give {name} more access?")),
            None => Words::code("Give the module ", id, " more access?"),
        },
        Some(AccessKind::Grant(AccessPrincipal::Plugin(name))) => {
            Words::code("Give the plugin ", name, " more access?")
        }
    }
}

/// What the card shows of `access` while this computer's clock says
/// `now_ms`. `clock` is the clock of the computer that asks, on which the
/// request ends; the hour shown is this computer's.
pub fn view(
    access: Option<&Access>,
    now_ms: i64,
    clock: Clock,
    zone: Zone,
    computer: impl FnOnce(&str) -> Option<String>,
    modules: &ModuleNames,
) -> AccessView {
    let title = title(access, modules);
    let Some(access) = access else {
        return AccessView {
            title,
            names: Vec::new(),
            grants: None,
            computer: None,
            expiry: None,
            expired: false,
        };
    };
    let names = match &access.kind {
        AccessKind::Enroll {
            final_name,
            proposed_name,
            ..
        } => {
            let mut names = vec![Words::code("Its name on this computer: ", final_name, "")];
            if proposed_name != final_name {
                names.push(Words::code("It asked for the name ", proposed_name, "."));
            }
            names
        }
        AccessKind::Grant(_) => Vec::new(),
    };
    let grants = access
        .grants
        .iter()
        .map(|grant| {
            let (before, after) = match grant.kind {
                GrantKind::ReadExact => ("Read ", ""),
                GrantKind::ListExact => ("See that ", " exists, without reading it"),
                GrantKind::ReadCategory => ("Read every secret in ", ""),
                GrantKind::ListCategory => ("See the secrets in ", ", without reading them"),
            };
            Words::code(before, &grant.selector, after)
        })
        .collect();
    let until_ms = clock.our_time(access.expires_at_ms);
    let expired = until_ms <= now_ms;
    let expiry = if expired {
        None
    } else {
        zone.at(until_ms).map(|until| {
            let today = zone
                .at(now_ms)
                .is_some_and(|now| now.date_naive() == until.date_naive());
            let format = if today { "%H:%M" } else { "%-d %b, %H:%M" };
            format!("Open until {}", until.format(format))
        })
    };
    AccessView {
        title,
        names,
        grants: Some(grants),
        computer: access.computer.as_deref().map(|id| {
            computer(id).map_or_else(
                || "On a computer this app doesn’t know".into(),
                |name| format!("On {name}"),
            )
        }),
        expiry,
        expired,
    }
}

pub fn approval_done(kind: &AccessKind) -> &'static str {
    match kind {
        AccessKind::Enroll { .. } => "Approved. The plugin can sign in now.",
        AccessKind::Grant(_) => "Approved. It can use this access now.",
    }
}

pub fn refusal(code: &str, kind: &AccessKind) -> Words {
    match code {
        "expired" => Words::plain(EXPIRED),
        "already_decided" => Words::plain("This request was already answered."),
        "statement_changed" | "principal_not_enrolled" | "not_found" => Words::plain(
            "Something changed on the computer since this card was made. Start it again where you began it.",
        ),
        "enrollment_name_in_use" | "enrollment_name_has_grants" => match kind {
            AccessKind::Enroll { final_name, .. } => Words::code(
                "Another plugin already has the name ",
                final_name,
                ". Start it again with another name.",
            ),
            AccessKind::Grant(_) => Words::plain(NOT_ACCEPTED),
        },
        _ => Words::plain(NOT_ACCEPTED),
    }
}

pub fn access(vault: Option<&Result<VaultCard, String>>) -> Option<&Access> {
    match vault {
        Some(Ok(VaultCard::Access(access))) => Some(access),
        _ => None,
    }
}
