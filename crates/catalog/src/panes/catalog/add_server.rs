//! Install MCP server…: one page on which the person sets up either a server
//! at an exact address, which Service Connections on this computer then
//! gets with the Alfonsos they pick to use it, or a program that runs on this
//! computer and speaks over standard input and output. [`stdio`] is all of the
//! program's side; everything else here is for the server at an address, which
//! is reached over HTTP.
//!
//! - [`import`] reads what the person pastes or opens to fill the page in
//!   from: an `mcp.json`, a Codex configuration, a command or an address.
//! - [`picks`] lists the Alfonsos that may be picked and checks each pick
//!   again before the add goes.
//! - [`dialog`] is one opening of the dialog: its pages, the request the
//!   person reviews, what one press approves, and what the press came to.
//! - [`reserve`] holds each address while a press's writes are out, apart
//!   from any dialog: the key's create, then the add, then, when the add's
//!   outcome is unknown, the one overview read that settles it.
//! - [`receipt`] judges the key's create before the add may name the key.
//! - [`identity`] follows the added server in the overview, which alone
//!   lets a browser sign-in start.
//! - [`local`] installs a program that is already in this computer's MCP
//!   server settings.
//! - [`stdio`] puts a new program in those settings: its form, its sandbox
//!   and the settings entry it comes to.
//!
//! One press on Add server writes at most one create and one add, and
//! nothing is ever sent again without another press.
//!
//! # Joining it to the window
//!
//! What the window and the runtime must do so that only current reads count:
//!
//! - Every overview read, whoever sends it (the watch, a settling read, a
//!   Check again), is stamped from the one clock the tool lists use
//!   (`Shared::overview_sent`) when it is sent. Every answer, a failure
//!   included, goes with its stamp to
//!   [`reserve::Reservations::overview_answered`] and to each opening's
//!   [`dialog::Dialog::overview_answered`]. An answer is judged by when its
//!   read was sent, never by when it arrived.
//! - A [`reserve::Step::ReadOverview`] is sent at once. For a settling read
//!   its stamp goes to `settle_sent`, or `settle_unsent` is called when it
//!   can't go; after a success the stamp goes to the opening that pressed
//!   (`Dialog::overview_sent`). The sign-in page's Check again hands its
//!   read's stamp to `Dialog::checked_overview_sent`, or calls
//!   `Dialog::checked_overview_unsent`.
//! - When the daemon link changes or goes, `Reservations::link_changed` and
//!   every opening's `Dialog::link_changed` are called before any read is
//!   sent on the new link. Every read sent before that is then retired: its
//!   answer, if it still comes, counts for nothing. An add being settled
//!   shows unknown with Check again, and a server added for a browser
//!   sign-in can no longer offer Sign in… ([`UNCONFIRMED`]).
//! - A create or add in flight when the link changes still hands its
//!   completion to `Reservations::created` or `Reservations::added`, a lost
//!   one included, however its call ends. That completion is what ends the
//!   press's waiting state; nothing else does.

use std::fmt::Write as _;

use url::Url;

use crate::gate::Operation;
use crate::wire::Op;
use crate::wire::connections::add_mcp::{self, Auth};

pub mod dialog;
pub mod identity;
pub mod import;
pub mod local;
pub mod picks;
pub mod receipt;
pub mod reserve;
pub mod stdio;

pub use receipt::Receipt;

/// The gate's kind for a press that first keeps a key in the vault and
/// then adds the server with it: the two writes, in order.
pub const CREATE_AND_ADD: &str = "apikey.create+connections.add_mcp";

/// What the sign-in page says of a server added before the daemon link
/// changed: nothing can show it is still the same server, and nothing says
/// it was removed.
pub const UNCONFIRMED: &str =
    "Couldn\u{2019}t confirm this is still the same server. Open it in Sign-ins & keys.";

/// What the page says of an address no server may be added at
/// ([`add_mcp::address_ok`]).
pub const URL_RULE: &str =
    "Enter a full URL that starts with https://, or http:// for this computer.";
/// What it says of a name no server may have ([`add_mcp::name_ok`]).
pub const NAME_RULE: &str = "Name the server: up to 64 characters, with no spaces at either end.";
/// What it says of a header's name that isn't one.
pub const HEADER_RULE: &str =
    "Enter the header\u{2019}s name, such as X-API-Key. It can\u{2019}t have spaces in it.";
/// What it says while the key's field holds nothing that can be sent.
pub const KEY_RULE: &str = "Enter the key.";
/// What an add whose outcome was unknown says once the overview lists a
/// server added at its address, without saying the press added it.
pub const IN_LIST: &str = "This server is in your list";
/// What an add says when Service Connections already has a server at the
/// exact address. "Made of" is the Alfonso details row that lists what an
/// Alfonso may use.
pub const ALREADY_ADDED: &str = "This server was already installed. Check access in Made of.";

/// The name an imported server fills in: its own when a server may take
/// it, otherwise none, and Add waits for the person to name it.
pub fn imported_name(name: &str) -> String {
    if add_mcp::name_ok(name) {
        name.to_owned()
    } else {
        String::new()
    }
}

/// The name a typed address fills in: its host as the address parser
/// writes it (lower case, IPv6 in brackets) when a server may take that
/// name, otherwise none.
pub fn typed_name(url: &str) -> String {
    Url::parse(url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .filter(|host| add_mcp::name_ok(host))
        .unwrap_or_default()
}

/// How the added server is reached, as one press approved it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Way {
    /// Through a sign-in in the browser, which a later press starts.
    Browser,
    /// With no sign-in.
    Anonymous,
    /// With a key the person entered: it is kept in the vault first, then
    /// sent in `header_name`.
    NewKey { header_name: String },
    /// With the key an earlier press in the same opening kept, which the
    /// vault's list confirmed since that press's add was refused.
    SavedKey {
        header_name: String,
        receipt: Receipt,
    },
}

/// What one press asks for: the add as the person reviewed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// The server's name, exactly as typed.
    pub name: String,
    /// The exact address.
    pub url: String,
    pub way: Way,
    /// The ids of the Alfonsos picked, in the list's order.
    pub picks: Vec<String>,
}

impl Plan {
    /// The add's request, naming `credential_id` for a key. An add this
    /// app would refuse to send is never built.
    pub(crate) fn add_request(
        &self,
        credential_id: Option<&str>,
    ) -> Result<crate::wire::Request, add_mcp::Invalid> {
        add_mcp::request(&add_mcp::Add {
            name: &self.name,
            url: &self.url,
            auth: self.auth(credential_id)?,
            picks: &self.picks,
        })
    }

    /// The way the add names, with the key's id for a key.
    pub fn auth<'a>(
        &'a self,
        credential_id: Option<&'a str>,
    ) -> Result<Auth<'a>, add_mcp::Invalid> {
        Ok(match &self.way {
            Way::Browser => Auth::Browser,
            Way::Anonymous => Auth::Anonymous,
            Way::NewKey { header_name } => Auth::Key {
                header_name,
                credential_id: credential_id.ok_or(add_mcp::Invalid::Credential)?,
            },
            Way::SavedKey {
                header_name,
                receipt,
            } => Auth::Key {
                header_name,
                credential_id: receipt.credential_id(),
            },
        })
    }
}

/// One press's approval: the opening it was made in, what it asks for, and
/// the gate's operation for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approval {
    pub opening: u64,
    pub plan: Plan,
    pub operation: Operation,
}

/// The gate's operation for `plan`: exactly the address, name, way and
/// picks. For a new key it names the create and its header, and the
/// revision of the protected key field, so a key changed after the press
/// was drawn is never what the press approves; the key itself is never in
/// it. A saved key names the vault's id and incarnation it was confirmed
/// as.
pub fn operation(plan: &Plan, key_revision: u64) -> Operation {
    let mut choice = String::new();
    field(&mut choice, &plan.name);
    let kind = match &plan.way {
        Way::Browser => {
            field(&mut choice, "oauth");
            Op::ConnectionsAddMcp.name()
        }
        Way::Anonymous => {
            field(&mut choice, "none");
            Op::ConnectionsAddMcp.name()
        }
        Way::NewKey { header_name } => {
            field(&mut choice, "key");
            field(&mut choice, header_name);
            field(&mut choice, &key_revision.to_string());
            CREATE_AND_ADD
        }
        Way::SavedKey {
            header_name,
            receipt,
        } => {
            field(&mut choice, "saved key");
            field(&mut choice, header_name);
            field(&mut choice, receipt.credential_id());
            field(&mut choice, receipt.incarnation());
            Op::ConnectionsAddMcp.name()
        }
    };
    for pick in &plan.picks {
        field(&mut choice, pick);
    }
    Operation {
        kind,
        target: plan.url.clone(),
        choice,
    }
}

/// Appends `text` with its length before it, so no two lists of fields
/// write the same choice.
fn field(out: &mut String, text: &str) {
    let _ = write!(out, "{}:{text}", text.len());
}

#[cfg(test)]
mod tests;
