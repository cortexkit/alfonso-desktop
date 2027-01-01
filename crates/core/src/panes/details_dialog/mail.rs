//! The receiving page's facts and review rules. The records here contain neither
//! drawing state nor a service's protocol.

mod draft;
mod reads;
mod review;
pub mod service;
mod words;

pub use draft::*;
pub use reads::*;
mod result_check;
pub use result_check::ResultCheck;
pub use review::*;
pub use words::*;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source {
    Gmail,
    AppleMail,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Computer {
    pub id: String,
    pub name: String,
    pub here: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Agent {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Revision {
    pub assignment_id: String,
    pub revision: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owner {
    pub agent: Agent,
    pub assignment: Revision,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mailbox {
    pub address: String,
    pub source: Source,
    pub computer: Computer,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assignment {
    pub key: Revision,
    pub mailbox: Mailbox,
    pub rule: Rule,
    pub last_checked: Option<i64>,
    pub checks_less_often: bool,
    pub state: Status,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gap {
    pub id: String,
    pub span: Option<(i64, i64)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignIn {
    Here {
        credential: String,
    },
    Copy(Computer),
    /// The account is gone from CortexKit or, for Apple Mail, from Mail: it was
    /// removed there, switched off, or its address stands in two accounts.
    Removed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unreachable {
    Asleep,
    Off,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Ok,
    Pending,
    Starting,
    Unknown,
    MailClosed,
    SignInNeeded(SignIn),
    LimitReached { resumes: Option<i64> },
    Unreachable(Unreachable),
    Missed(Gap),
    FonsoElsewhere(Computer),
    PermissionMissing(Option<PermissionState>),
    TooOld,
    ClockWrong,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionState {
    NotRequested,
    Denied,
}

/// In the order that gives the person the first useful thing to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum WaitingFor {
    Update,
    Off,
    Unreachable,
    Confirmation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waiting {
    pub computer: Computer,
    pub for_what: WaitingFor,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Limit {
    pub active: bool,
    pub revision: String,
    pub waiting: Vec<Waiting>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Limits {
    pub assignments: Option<usize>,
    pub from: Option<usize>,
    pub subject: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Overview {
    pub assignments: Vec<Assignment>,
    pub limit: Limit,
    pub limits: Limits,
}

impl Overview {
    pub fn assignment(&self, id: &str) -> Option<&Assignment> {
        self.assignments
            .iter()
            .find(|row| row.key.assignment_id == id)
    }

    /// Keep surviving rows in place when a refresh gives them in a different order.
    pub fn refresh(&self, mut next: Self) -> Self {
        let mut ordered = Vec::with_capacity(next.assignments.len());
        for held in &self.assignments {
            if let Some(at) = next
                .assignments
                .iter()
                .position(|row| row.key.assignment_id == held.key.assignment_id)
            {
                ordered.push(next.assignments.remove(at));
            }
        }
        ordered.append(&mut next.assignments);
        next.assignments = ordered;
        next
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Availability {
    Available,
    UseGmail,
    Twice {
        accounts: Vec<String>,
    },
    MailClosed,
    NotReadable,
    Unreachable,
    TooOld,
    /// A later version of this source can give the address to a Fonso.
    NotYet,
    Elsewhere,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    pub id: String,
    pub mailbox: Mailbox,
    pub account_name: Option<String>,
    pub owner: Option<Owner>,
    pub availability: Availability,
}

impl Address {
    pub fn selectable(&self, agent: &str) -> bool {
        self.mailbox.computer.here
            && matches!(
                self.availability,
                Availability::Available | Availability::Twice { .. }
            )
            && self
                .owner
                .as_ref()
                .is_none_or(|owner| owner.agent.id != agent)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Addresses {
    pub rows: Vec<Address>,
    pub incomplete: Vec<Computer>,
    /// The source as a whole gives no address to a Fonso yet.
    pub not_yet: bool,
}

impl Addresses {
    pub fn same_address_account<'a>(&self, address: &'a Address) -> Option<&'a str> {
        (address.mailbox.source == Source::AppleMail
            && self.rows.iter().any(|other| {
                other.id != address.id
                    && other.mailbox.source == address.mailbox.source
                    && other.mailbox.computer.id == address.mailbox.computer.id
                    && other
                        .mailbox
                        .address
                        .eq_ignore_ascii_case(&address.mailbox.address)
                    && other.account_name != address.account_name
            }))
        .then_some(address.account_name.as_deref())
        .flatten()
    }

    pub fn sort(&mut self) {
        self.rows.sort_by_cached_key(|row| {
            (
                row.mailbox.address.to_ascii_lowercase(),
                row.mailbox.source,
                row.id.clone(),
            )
        });
    }

    pub fn get(&self, id: &str) -> Option<&Address> {
        self.rows.iter().find(|row| row.id == id)
    }

    pub fn matching<'a>(&'a self, query: &str) -> impl Iterator<Item = &'a Address> {
        let query = query.trim().to_ascii_lowercase();
        self.rows
            .iter()
            .filter(move |row| row.mailbox.address.to_ascii_lowercase().contains(&query))
    }
}
