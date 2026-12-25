//! Routing's list of the accounts a person can put in a preferred account
//! order (`route.account_choices`). The read only lists what Routing ranks;
//! it never chooses, adds or removes an account, and nothing here reads the
//! vault to name one.
//!
//! The reply is decoded closed: a field this app does not know, a null where
//! a string may be left out, or an entry that breaks the list's rules fails
//! the whole read, so a picker never offers an account from a reply it only
//! half understood.

use std::{collections::HashSet, fmt};

use serde::{Deserialize, Deserializer, Serialize};
use subc_client_rs::{CallError, SubcConsumer};

use super::{Op, call_options, call_routing_with_module, setting_status::Object};

/// One read of the account list: every provider for the global order, or
/// one provider for that provider's own order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Query {
    /// The provider id exactly as the settings path names it. Left out, the
    /// params are `{}` and Routing answers every provider.
    #[serde(skip_serializing_if = "Option::is_none")]
    provider: Option<String>,
}

impl Query {
    /// Every provider's accounts, for the order every provider inherits.
    pub fn every_provider() -> Self {
        Self { provider: None }
    }

    /// Only `provider`'s accounts, for that provider's own order. The id is
    /// sent byte for byte as given.
    pub fn provider(provider: impl Into<String>) -> Self {
        Self {
            provider: Some(provider.into()),
        }
    }

    /// The provider this read asks about, if it asks about one.
    pub fn provider_id(&self) -> Option<&str> {
        self.provider.as_deref()
    }

    /// Asks the module that provides routing. `expected_module` is the
    /// module that provided routing when the read was asked for: a reply
    /// from any other module, as when routing moved to another module
    /// between the request and the call, is refused.
    pub async fn read(
        &self,
        consumer: &SubcConsumer,
        expected_module: &str,
    ) -> Result<Choices, Failure> {
        let (module_id, bytes) =
            call_routing_with_module(consumer, Op::RoutingAccountChoices, self, call_options())
                .await
                .map_err(|error| Failure::of_call(&error))?;
        self.accept(expected_module, &module_id, &bytes)
    }

    /// The account list in a reply from `answered_by`, refused when that is
    /// not `expected_module`. Public so a window test can play a recorded
    /// reply through the same checks.
    pub fn accept(
        &self,
        expected_module: &str,
        answered_by: &str,
        bytes: &[u8],
    ) -> Result<Choices, Failure> {
        if answered_by != expected_module {
            return Err(Failure::OtherModule);
        }
        self.reply(bytes)
    }

    /// The account list in a `route.account_choices` success body, checked
    /// against this query. Public so a window test can play a recorded reply
    /// through the same decoder.
    pub fn reply(&self, bytes: &[u8]) -> Result<Choices, Failure> {
        let Object(Envelope { result }) = serde_json::from_slice(bytes)
            .map_err(|error| Failure::Malformed(Malformed::Shape(error.classify().into())))?;
        self.check(&result)?;
        Ok(result)
    }

    fn check(&self, choices: &Choices) -> Result<(), Failure> {
        let mut providers = HashSet::new();
        for listed in &choices.providers {
            if is_blank(&listed.provider) {
                return Err(Failure::Malformed(Malformed::BlankProvider));
            }
            if self
                .provider
                .as_deref()
                .is_some_and(|asked| asked != listed.provider)
            {
                return Err(Failure::Malformed(Malformed::OtherProvider));
            }
            if !providers.insert(listed.provider.as_str()) {
                return Err(Failure::Malformed(Malformed::RepeatedProvider));
            }
            let mut ids = HashSet::new();
            for account in &listed.accounts {
                if is_blank(&account.account_id) {
                    return Err(Failure::Malformed(Malformed::BlankAccountId));
                }
                if !ids.insert(account.account_id.as_str()) {
                    return Err(Failure::Malformed(Malformed::RepeatedAccountId));
                }
                if account.sign_ins.is_empty() {
                    return Err(Failure::Malformed(Malformed::NoSignIns));
                }
            }
        }
        Ok(())
    }
}

/// `{"result": …}`, the only shape a success body takes.
///
/// A derived decoder would also read each object below from a JSON array,
/// member by member in order. Every object in the reply is read through
/// [`Object`], which takes only a JSON object, so an array anywhere fails
/// the read.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    #[serde(deserialize_with = "object")]
    result: Choices,
}

/// The accounts Routing can rank, in the order it listed them. An empty
/// `providers` is an answer, not a failure: there is nothing to add.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choices {
    #[serde(deserialize_with = "objects")]
    pub providers: Vec<ProviderAccounts>,
}

/// One provider's accounts. The provider id is kept byte for byte.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderAccounts {
    pub provider: String,
    #[serde(deserialize_with = "objects")]
    pub accounts: Vec<Account>,
}

/// One account a preferred order can name. `account_id` is exactly what the
/// order stores: it is never trimmed, split or rebuilt from other fields.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Account {
    pub account_id: String,
    pub kind: Kind,
    /// Every sign-in behind the account, never empty. Two identical entries
    /// are two sign-ins.
    #[serde(deserialize_with = "objects")]
    pub sign_ins: Vec<SignIn>,
}

/// How the account signs in. Any other value fails the read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    SignIn,
    ApiKey,
    Gateway,
}

/// What Routing says about one sign-in. Each field may be left out; an
/// empty or whitespace-only value reads as left out, while `null` fails the
/// read. A value that is kept is kept byte for byte.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignIn {
    #[serde(default, deserialize_with = "present_text")]
    pub email: Option<String>,
    #[serde(default, deserialize_with = "present_text")]
    pub org_name: Option<String>,
    #[serde(default, deserialize_with = "present_text")]
    pub plan: Option<String>,
    /// Why this sign-in cannot be used now, as Routing words it. A sign-in
    /// with any condition is unavailable.
    #[serde(default, deserialize_with = "present_text")]
    pub condition: Option<String>,
}

impl SignIn {
    /// Whether Routing can use this sign-in now.
    pub fn usable(&self) -> bool {
        self.condition.is_none()
    }
}

/// A member that must be a JSON object, never an array.
fn object<'de, D: Deserializer<'de>, T: Deserialize<'de>>(deserializer: D) -> Result<T, D::Error> {
    Object::<T>::deserialize(deserializer).map(|Object(value)| value)
}

/// A list whose every entry must be a JSON object, never an array.
fn objects<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Vec<T>, D::Error> {
    let entries = Vec::<Object<T>>::deserialize(deserializer)?;
    Ok(entries.into_iter().map(|Object(value)| value).collect())
}

/// A string member that may be left out but never be `null`. Deserializing
/// a plain `String` refuses `null`; `#[serde(default)]` covers the member
/// being left out.
fn present_text<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    let text = String::deserialize(deserializer)?;
    Ok((!is_blank(&text)).then_some(text))
}

fn is_blank(text: &str) -> bool {
    text.trim().is_empty()
}

/// Why a read gave no account list. Each case leaves any list already shown
/// as it was. The words are for the log: they name no account, email,
/// organization or provider, and never quote the reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Routing has not listed the vault's logins yet.
    NotReady,
    /// Routing refused the read with this code.
    Refused(String),
    /// The call did not reach Routing, or its outcome is unknown.
    Unreachable,
    /// A module other than the one the read was asked of answered.
    OtherModule,
    /// The reply broke the list's rules.
    Malformed(Malformed),
}

/// What made a reply unreadable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Malformed {
    /// The JSON did not have the reply's shape: an unknown member, a
    /// `null`, a missing or mistyped member, or an unknown kind. Only the
    /// category of the error is kept, since its text can quote the reply.
    Shape(Category),
    BlankProvider,
    /// A provider other than the one asked about.
    OtherProvider,
    RepeatedProvider,
    BlankAccountId,
    /// One account id listed twice under one provider.
    RepeatedAccountId,
    /// An account with no sign-ins.
    NoSignIns,
}

/// [`serde_json::error::Category`] without the error text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Io,
    Syntax,
    Data,
    Eof,
}

impl From<serde_json::error::Category> for Category {
    fn from(category: serde_json::error::Category) -> Self {
        use serde_json::error::Category as C;
        match category {
            C::Io => Self::Io,
            C::Syntax => Self::Syntax,
            C::Data => Self::Data,
            C::Eof => Self::Eof,
        }
    }
}

impl Failure {
    /// A call that ended without a success body. Only the refusal's code is
    /// kept, never its message or detail.
    pub fn of_call(error: &CallError) -> Self {
        match error {
            CallError::Module(refusal) if refusal.code == "routing_not_ready" => Self::NotReady,
            CallError::Module(refusal) => Self::Refused(refusal.code.clone()),
            _ => Self::Unreachable,
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotReady => f.write_str("routing has not listed accounts yet"),
            Self::Refused(code) => write!(f, "routing refused the account list ({code})"),
            Self::Unreachable => f.write_str("routing could not be asked for the account list"),
            Self::OtherModule => {
                f.write_str("a different module answered the account list request")
            }
            Self::Malformed(why) => write!(f, "an account list this app cannot read: {why:?}"),
        }
    }
}

#[cfg(test)]
mod tests;
