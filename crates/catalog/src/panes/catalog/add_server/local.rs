//! Installing a program that is already set up in this computer's MCP
//! server settings, which CortexKit hasn't taken in yet. The overview lists
//! each such program ([`NotAdded`]); the Catalog's MCP servers tab shows it
//! as Not installed, and Install… opens the Install MCP server dialog
//! straight at its review, in local mode.
//!
//! One press sends one `connections.add_mcp {name, server, server_digest,
//! picks}`, naming exactly the slug, the reviewed digest, the name and the
//! picked Alfonsos, and nothing is ever sent again without another press.
//! The picks may be left empty: Service Connections then installs it and
//! asks nothing. With picks this computer asks the person to confirm once.
//! Only the Catalog's own list, which is always this computer's, offers
//! these rows.

use std::collections::BTreeMap;

use crate::gate::Operation;
use crate::wire::Op;
use crate::wire::connections::add_mcp::{self, Adopt, Refusal};
use crate::wire::connections::{NotAdded, Overview};

/// What the side says the row is.
pub const META: &str = "Local MCP server";
/// The label of the side's row that shows the program.
pub const PROGRAM: &str = "Program";
/// The side's button that opens the dialog.
pub const INSTALL: &str = "Install\u{2026}";
/// The dialog's button that sends the install.
pub const INSTALL_NOW: &str = "Install";
/// The dialog's button after the program that runs local servers didn't
/// answer: a fresh press of the same install.
pub const TRY_AGAIN: &str = "Try again";
/// The name field's label.
pub const NAME: &str = "Server name";
/// What the name field says when the name breaks the service's rule.
pub const NAME_RULE: &str =
    "Use lowercase letters and digits, with single hyphens between words, up to 64 characters.";
/// The heading over the Fonsos that may be picked, which may be left empty.
pub const PICKS: &str = "Enable for these Fonsos";
/// What the dialog says under the picks when some Fonso is picked.
pub const WITH_PICKS: &str = "This computer asks you to verify it\u{2019}s you. The selected Fonsos can use read-only tools at once. Your settings decide whether changes ask you first.";
/// What the dialog says under the picks when none is.
pub const NO_PICKS: &str = "No Fonso enabled. Installing it asks nothing.";
/// The refusals' words.
pub const CHANGED: &str = "This program\u{2019}s settings changed after Catalog listed it, so nothing was installed. Check the program in this computer\u{2019}s MCP server settings, then install it again.";
pub const UNAVAILABLE: &str = "The program that runs local servers isn\u{2019}t answering, so nothing was installed. Try again in a moment.";
pub const ALREADY_INSTALLED: &str = "A connection already uses this server.";
pub const NAME_IN_USE: &str = "Another server already uses this name. Choose another name.";
pub const NOT_CONFIGURED: &str = "This program is no longer in this computer\u{2019}s MCP server settings, so nothing was installed.";

/// The row's last line: where the program is set up.
pub const ROW_ORIGIN: &str = "Set up in this computer\u{2019}s MCP server settings";
/// The side's sentence about the program.
pub const BODY: &str = "This program is set up in this computer\u{2019}s MCP server settings. No Fonso can use it until you install it.";

/// The dialog's title.
pub fn title(server: &str) -> String {
    format!("Install {server}")
}

/// The words for a refusal of a local add, or none where the dialog says
/// what any add's refusal says.
pub fn refused(refusal: &Refusal) -> Option<&'static str> {
    Some(match refusal {
        Refusal::ServerChanged => CHANGED,
        Refusal::AdapterUnavailable => UNAVAILABLE,
        Refusal::AlreadyAdded { .. } => ALREADY_INSTALLED,
        Refusal::NameInUse => NAME_IN_USE,
        Refusal::ServerNotConfigured => NOT_CONFIGURED,
        _ => return None,
    })
}

/// The program not added yet that the overview lists as `server`.
pub fn listed<'a>(overview: &'a Overview, server: &str) -> Option<&'a NotAdded> {
    overview.not_added.iter().find(|row| row.server == server)
}

/// The programs not added yet that a search for `query` shows: all of them
/// for no words, otherwise those whose slug or program holds the words,
/// letter case aside.
pub fn matching<'a>(overview: &'a Overview, query: &str) -> Vec<&'a NotAdded> {
    let query = query.trim().to_lowercase();
    overview
        .not_added
        .iter()
        .filter(|row| {
            query.is_empty()
                || row.server.to_lowercase().contains(&query)
                || row.program().to_lowercase().contains(&query)
        })
        .collect()
}

/// The plugin package Service Connections gives a local server once it is
/// added: `@local/plugin-` and its slug.
pub fn plugin(server: &str) -> String {
    format!("@local/plugin-{server}")
}

/// What one press asks for: the add as the person reviewed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalPlan {
    /// The name the server takes, exactly as typed.
    pub name: String,
    /// The server's slug in the adapter's settings.
    pub server: String,
    /// The digest of the settings entry the person reviewed.
    pub server_digest: String,
    /// The ids of the Alfonsos picked, in the list's order.
    pub picks: Vec<String>,
}

impl LocalPlan {
    /// The add's request. An add this app would refuse to send is never
    /// built.
    pub fn request(&self) -> Result<crate::wire::Request, add_mcp::Invalid> {
        add_mcp::adopt_request(&Adopt {
            name: &self.name,
            server: &self.server,
            server_digest: &self.server_digest,
            picks: &self.picks,
        })
    }
}

/// One press's approval of a local add: the opening it was made in, what
/// it asks for, and the gate's operation for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalApproval {
    pub opening: u64,
    pub plan: LocalPlan,
    pub operation: Operation,
}

/// The gate's operation for `plan`: the add of exactly this slug, at this
/// digest, under this name, for these Alfonsos. A press drawn for another
/// digest, name or picks approves another operation.
pub fn operation(plan: &LocalPlan) -> Operation {
    let mut choice = String::new();
    super::field(&mut choice, "local");
    super::field(&mut choice, &plan.server_digest);
    super::field(&mut choice, &plan.name);
    for pick in &plan.picks {
        super::field(&mut choice, pick);
    }
    Operation {
        kind: Op::ConnectionsAddMcp.name(),
        target: plan.server.clone(),
        choice,
    }
}

/// The adds out now, by the slug they name, apart from any dialog: while
/// one is out no other press may add the same slug, from any opening.
#[derive(Debug, Default)]
pub struct Adopts {
    next: u64,
    out: BTreeMap<String, u64>,
}

impl Adopts {
    /// Holds `server` for a new press, and returns the press's number; none
    /// while another press holds it.
    pub fn start(&mut self, server: &str) -> Option<u64> {
        if self.out.contains_key(server) {
            return None;
        }
        self.next += 1;
        self.out.insert(server.to_owned(), self.next);
        Some(self.next)
    }

    /// The press numbered `attempt` ended, however: its slug is free.
    pub fn ended(&mut self, attempt: u64) {
        self.out.retain(|_, held| *held != attempt);
    }

    /// Whether a press holds `server` now.
    pub fn held(&self, server: &str) -> bool {
        self.out.contains_key(server)
    }
}

/// What the window does after a local add's answer reached its opening.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum After {
    /// Nothing more.
    Nothing,
    /// Added: the dialog closes.
    Close,
    /// Read the overview once, so what it lists shows what Service
    /// Connections has now.
    ReadOverview,
    /// The add's outcome is unknown: read the overview once to settle it,
    /// and hand the read's stamp back.
    Settle,
}

#[cfg(test)]
mod tests;
