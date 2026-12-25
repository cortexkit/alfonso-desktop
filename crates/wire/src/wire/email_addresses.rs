//! The addresses an email can be sent from and to, in the forms a rule
//! holds: an account exactly as its read gave it, and a recipient
//! normalized once, the way the service stores it.

use std::fmt;

use super::permissions::{EmailAccount, EmailRecipients};

/// A way of sending, by what the person knows it as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MethodKind {
    /// Gmail through Service Connections.
    Gmail,
    /// Apple Mail, drawn only in the form's pictures: there is no rule a
    /// live form could save for it yet, so [`Form::review`] gives none.
    AppleMail,
}

impl MethodKind {
    pub fn words(self) -> &'static str {
        match self {
            Self::Gmail => "Gmail",
            Self::AppleMail => "Apple Mail",
        }
    }
}

/// One address a way of sending can send from, by the whole account it
/// sends as.
#[derive(Clone, PartialEq, Eq)]
pub struct Sender {
    /// The account exactly as the read gave it: the address is never
    /// lowercased or trimmed, for drawing, comparing or saving.
    pub account: EmailAccount,
    /// The connection's own name, where a current view of the computer's
    /// connections gives one. It only tells a repeated address apart.
    pub name: Option<String>,
}

impl Sender {
    pub fn address(&self) -> &str {
        match &self.account {
            EmailAccount::Gmail { address, .. } | EmailAccount::AppleMail { address, .. } => {
                address
            }
        }
    }

    pub fn kind(&self) -> MethodKind {
        match self.account {
            EmailAccount::Gmail { .. } => MethodKind::Gmail,
            EmailAccount::AppleMail { .. } => MethodKind::AppleMail,
        }
    }

    /// The connection it sends through, for a way of sending that has them.
    pub fn connection_id(&self) -> Option<&str> {
        match &self.account {
            EmailAccount::Gmail { connection_id, .. } => Some(connection_id),
            EmailAccount::AppleMail { .. } => None,
        }
    }

    /// What no two senders of one read may share: the connection, or the
    /// mail account where a way of sending has no connections.
    pub fn key(&self) -> (MethodKind, &str) {
        match &self.account {
            EmailAccount::Gmail { connection_id, .. } => (MethodKind::Gmail, connection_id),
            EmailAccount::AppleMail {
                mail_account_id, ..
            } => (MethodKind::AppleMail, mail_account_id),
        }
    }

    /// Whether every identifier in its account is one a saved rule can
    /// carry, and its address one plain mailbox, as they stand.
    pub fn well_formed(&self) -> bool {
        match &self.account {
            EmailAccount::Gmail {
                connection_id,
                address,
                credential_id,
                account_id,
            } => {
                identifier(connection_id)
                    && identifier(credential_id)
                    && identifier(account_id)
                    && plain_mailbox(address)
            }
            EmailAccount::AppleMail {
                address,
                mail_account_id,
            } => identifier(mail_account_id) && plain_mailbox(address),
        }
    }
}

// An offer is kept in the form's state, which may be printed while
// debugging. Keep addresses, account identifiers and connection names out
// of that output.
impl fmt::Debug for Sender {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Sender")
            .field("account", &self.account)
            .finish_non_exhaustive()
    }
}

/// What one read of a way of sending's addresses gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Senders(Read);

#[derive(Clone, Debug, PartialEq, Eq)]
enum Read {
    Pending,
    Invalid,
    Answered(Vec<Sender>),
}

impl Senders {
    /// The read hasn't answered: nothing is offered yet, and nothing is
    /// said to be missing either.
    pub fn pending() -> Self {
        Self(Read::Pending)
    }

    /// The read failed, or its reply can't be trusted whole: nothing on it
    /// can be chosen.
    pub fn invalid() -> Self {
        Self(Read::Invalid)
    }

    /// The senders a read answered with, in its order; none is a read that
    /// found no address to offer, which is not a failed one. The whole
    /// list is refused, as [`Self::invalid`], when two senders share a
    /// connection (each sign-in sends from its one verified address), when
    /// an identifier is empty, longer than 256 bytes or holds a space or a
    /// control character, or when an address isn't one plain mailbox of at
    /// most 254 bytes with a local part of at most 64. Nothing is trimmed
    /// or lowercased to make a sender pass.
    pub fn read(senders: Vec<Sender>) -> Self {
        let unique = senders.iter().enumerate().all(|(at, sender)| {
            senders[..at]
                .iter()
                .all(|earlier| earlier.key() != sender.key())
        });
        if unique && senders.iter().all(Sender::well_formed) {
            Self(Read::Answered(senders))
        } else {
            Self::invalid()
        }
    }

    pub fn is_pending(&self) -> bool {
        self.0 == Read::Pending
    }

    pub fn is_invalid(&self) -> bool {
        self.0 == Read::Invalid
    }

    /// The senders, once a read answered with a list that can be trusted.
    pub fn list(&self) -> Option<&[Sender]> {
        match &self.0 {
            Read::Answered(senders) => Some(senders),
            Read::Pending | Read::Invalid => None,
        }
    }
}

/// Whom the rule lets the Fonso send to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToPick {
    Anyone,
    /// Anyone at the domain typed under it.
    Domain,
    /// Only the address typed under it.
    Exact,
}

impl ToPick {
    /// In the order the To menu lists them.
    pub const ALL: [ToPick; 3] = [ToPick::Anyone, ToPick::Domain, ToPick::Exact];

    pub fn words(self) -> &'static str {
        match self {
            Self::Anyone => "Anyone",
            Self::Domain => "Anyone at this domain",
            Self::Exact => "Only this address",
        }
    }

    /// The label of the row under To that holds what this choice needs
    /// typed, if it needs anything.
    pub fn typed_label(self) -> Option<&'static str> {
        match self {
            Self::Anyone => None,
            Self::Domain => Some("Domain"),
            Self::Exact => Some("Address"),
        }
    }
}

/// The recipients a To choice and the words typed under it allow,
/// normalized as the service stores them: a domain in lowercase ASCII, an
/// international one in its ASCII form, and an address with its local
/// part lowercased (plus tags and dots kept) at that domain. None while
/// the words aren't one plain domain or one plain address within the
/// bounds a saved rule holds: nothing is trimmed, so a space anywhere, a
/// list, a display name, quotes, a group or a bracketed address gives
/// none. Anyone needs nothing typed; nothing typed is never anyone.
pub fn recipients(to: ToPick, typed: &str) -> Option<EmailRecipients> {
    match to {
        ToPick::Anyone => Some(EmailRecipients::Anyone),
        ToPick::Domain => domain(typed).map(EmailRecipients::Domain),
        ToPick::Exact => exact_address(typed).map(EmailRecipients::Exact),
    }
}

/// One plain address as the service stores it: the local part lowercased
/// by Unicode's rules, at most 64 bytes after that, at the domain in
/// lowercase ASCII, and the whole 3 to 254 bytes.
fn exact_address(typed: &str) -> Option<String> {
    let (local, domain_part) = typed.split_once('@')?;
    if !dot_atom(local) {
        return None;
    }
    let local = local.to_lowercase();
    if local.len() > 64 || !dot_atom(&local) {
        return None;
    }
    // A second @ is left in the domain part, where it is refused.
    let address = format!("{local}@{}", domain(domain_part)?);
    (3..=254).contains(&address.len()).then_some(address)
}

/// Whether `address` is one plain mailbox within the bounds a saved rule's
/// scope holds, exactly as it stands: nothing in it is lowercased or
/// converted, and it is offered as it is.
pub fn plain_mailbox(address: &str) -> bool {
    address.split_once('@').is_some_and(|(local, domain_part)| {
        (3..=254).contains(&address.len())
            && local.len() <= 64
            && dot_atom(local)
            && domain(domain_part).is_some()
    })
}

/// Whether `local` is a mailbox's local part in its plain form: words of
/// atom characters joined by single dots, with no dot first or last.
fn dot_atom(local: &str) -> bool {
    !local.is_empty()
        && local
            .split('.')
            .all(|atom| !atom.is_empty() && atom.chars().all(atom_char))
}

/// An atom character of an address (RFC 5322) in ASCII, or any character
/// past ASCII that is neither a space nor a control character.
fn atom_char(c: char) -> bool {
    if c.is_ascii() {
        c.is_ascii_alphanumeric() || "!#$%&'*+-/=?^_`{|}~".contains(c)
    } else {
        !c.is_whitespace() && !c.is_control()
    }
}

/// One plain domain name as the service stores it: converted to lowercase
/// ASCII by the URL library's domain conversion (international labels in
/// their `xn--` form), each label 1 to 63 letters, digits and hyphens with
/// no hyphen first or last, at most 253 bytes in all, and not a number.
pub fn domain(typed: &str) -> Option<String> {
    // Only what a domain name can hold reaches the conversion. It is the
    // URL host parser's, which also decodes `%` escapes and reads brackets
    // as an IPv6 address; and in a URL a `:` or `@` would start a port or
    // end user info. None of them is part of a domain, so none can change
    // what the conversion makes of one.
    let plain = !typed.is_empty()
        && typed.chars().all(|c| {
            if c.is_ascii() {
                c.is_ascii_alphanumeric() || c == '-' || c == '.'
            } else {
                !c.is_whitespace() && !c.is_control()
            }
        });
    if !plain {
        return None;
    }
    // Empty where the conversion refuses the name, or reads it as an IPv4
    // address.
    let ascii = url::quirks::domain_to_ascii(typed);
    let labels: Vec<&str> = ascii.split('.').collect();
    let numeric = labels
        .last()
        .is_some_and(|label| label.bytes().all(|b| b.is_ascii_digit()));
    ((1..=253).contains(&ascii.len()) && labels.iter().all(|label| dns_label(label)) && !numeric)
        .then_some(ascii)
}

/// A label of a domain name as stored: 1 to 63 lowercase letters, digits
/// and hyphens, with no hyphen first or last.
pub fn dns_label(label: &str) -> bool {
    (1..=63).contains(&label.len())
        && !label.starts_with('-')
        && !label.ends_with('-')
        && label
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Whether `id` can stand for an account, a connection or a Fonso: 1 to
/// 256 bytes, with no space or control character.
pub fn identifier(id: &str) -> bool {
    (1..=256).contains(&id.len()) && !id.chars().any(|c| c.is_whitespace() || c.is_control())
}
