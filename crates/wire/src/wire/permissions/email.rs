use std::collections::BTreeSet;
use std::fmt;

use serde_json::Value;

/// The sending computer, account, allowed senders and recipient rule of a grant.
#[derive(Clone, PartialEq, Eq)]
pub struct EmailScope {
    pub computer: String,
    pub account: EmailAccount,
    pub from: Vec<String>,
    pub recipients: EmailRecipients,
}

impl EmailScope {
    /// The exact sending method token. The account variant identifies the method.
    pub fn method(&self) -> &'static str {
        match self.account {
            EmailAccount::Gmail { .. } => "gmail",
            EmailAccount::AppleMail { .. } => "apple_mail",
        }
    }
}

/// An exact sending account, with the identifiers its provider uses.
#[derive(Clone, PartialEq, Eq)]
pub enum EmailAccount {
    Gmail {
        /// Two connections can use the same sign-in and sending account.
        connection_id: String,
        address: String,
        credential_id: String,
        account_id: String,
    },
    AppleMail {
        address: String,
        mail_account_id: String,
    },
}

/// Who the grant allows the account to send to.
#[derive(Clone, PartialEq, Eq)]
pub enum EmailRecipients {
    Exact(String),
    Domain(String),
    Anyone,
    Replies,
}

// Derived grant diagnostics include the scope. Keep addresses and account
// identifiers out of that output, even when a caller inspects an account alone.
impl fmt::Debug for EmailScope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EmailScope")
            .field("account", &self.account)
            .field("recipients", &self.recipients)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for EmailAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Gmail { .. } => "Gmail { .. }",
            Self::AppleMail { .. } => "AppleMail { .. }",
        })
    }
}

impl fmt::Debug for EmailRecipients {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Exact(_) => "Exact(..)",
            Self::Domain(_) => "Domain(..)",
            Self::Anyone => "Anyone",
            Self::Replies => "Replies",
        })
    }
}

pub(in crate::wire) fn read(scope: &Value, module: &str) -> Option<EmailScope> {
    // The objects are closed: the member count and required names also rule
    // out forbidden members sent as null, not just ones with string values.
    let scope = scope.as_object()?;
    let method = scope.get("method")?.as_str()?;
    let computer = scope.get("computer")?.as_str()?;
    if computer.len() != 32
        || !computer
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    {
        return None;
    }
    let account = scope.get("account")?.as_object()?;
    let account_address = address(account.get("address")?)?;
    let account = match (module, method, scope.len(), account.len()) {
        ("plexus", "gmail", 6, 3) => EmailAccount::Gmail {
            connection_id: identifier(scope.get("connection_id")?)?,
            address: account_address.into(),
            credential_id: identifier(account.get("credential_id")?)?,
            account_id: identifier(account.get("account_id")?)?,
        },
        ("cerebellum", "apple_mail", 5, 2) => EmailAccount::AppleMail {
            address: account_address.into(),
            mail_account_id: identifier(account.get("mail_account_id")?)?,
        },
        _ => return None,
    };
    let recipients = recipients(scope.get("recipients")?)?;
    let from = scope.get("from")?.as_array()?;
    let replies = recipients == EmailRecipients::Replies;
    if !(1..=64).contains(&from.len()) || (replies && from.len() != 1) {
        return None;
    }
    let mut senders = BTreeSet::new();
    let mut exact_from = Vec::with_capacity(from.len());
    for sender in from {
        let sender = address(sender)?;
        if !senders.insert(sender) {
            return None;
        }
        exact_from.push(sender.to_owned());
    }
    if !replies && !senders.contains(account_address) {
        return None;
    }
    Some(EmailScope {
        computer: computer.into(),
        account,
        from: exact_from,
        recipients,
    })
}

fn address(value: &Value) -> Option<&str> {
    let text = value.as_str()?;
    let (local, domain) = text.split_once('@')?;
    ((3..=254).contains(&text.len())
        && !local.is_empty()
        && !domain.is_empty()
        && !domain.contains('@')
        && !text.chars().any(|c| c.is_whitespace() || c.is_control()))
    .then_some(text)
}

fn identifier(value: &Value) -> Option<String> {
    let id = value.as_str()?;
    ((1..=256).contains(&id.len()) && !id.chars().any(char::is_control)).then(|| id.to_owned())
}

fn recipients(value: &Value) -> Option<EmailRecipients> {
    let value = value.as_object()?;
    match (value.get("kind")?.as_str()?, value.len()) {
        ("exact", 2) => Some(EmailRecipients::Exact(address(value.get("value")?)?.into())),
        ("domain", 2) => {
            let domain = value.get("value")?.as_str()?;
            ((1..=253).contains(&domain.len()) && domain.split('.').all(domain_label))
                .then(|| EmailRecipients::Domain(domain.into()))
        }
        ("anyone", 1) => Some(EmailRecipients::Anyone),
        ("replies", 1) => Some(EmailRecipients::Replies),
        _ => None,
    }
}

fn domain_label(label: &str) -> bool {
    (1..=63).contains(&label.len())
        && !label.starts_with('-')
        && !label.ends_with('-')
        && label
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

#[cfg(test)]
mod tests;
