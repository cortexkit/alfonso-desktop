//! The trusted desktop's agent-secret inventory and changes.

pub mod delete;
pub mod edit;
mod fleet;
pub mod put;
mod reported;
pub mod there;

use serde::Deserialize;
use serde_json::{Value, json};

use super::secret_rule::Port;
use super::{Op, Request, request, result_or_bare};

pub use delete::{DeleteStatement, decode_delete, delete_preview};
pub use fleet::{
    Computer, Copied, Fleet, FleetGrant, GrantState, Holder, Listing, LocalTarget, LocalUse, SshKey,
};
pub use put::{HostRule, Put, PutBody, PutRequest, PutScope, PutValues};
pub use reported::{Report, ReportRemoval, decode_report_revoke};
pub use there::There;

pub fn home_request() -> Request {
    request(Op::VaultSecretHome, &json!({}))
}

pub fn list_request() -> Request {
    request(Op::VaultSecretList, &json!({}))
}

pub fn revoke_request(grant_id: &str) -> Request {
    request(
        Op::VaultOperator,
        &json!({
            // In the order the vault's recorded request lists them, so the
            // body matches the recording byte for byte.
            "grant_id": grant_id, "op": "admin.secret_revoke_grant", "v": 2,
        }),
    )
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    AgentApiKey,
    SiteLogin,
    LocalProgram,
    #[serde(other)]
    Unknown,
}

impl Kind {
    pub fn wire_name(self) -> &'static str {
        match self {
            Self::AgentApiKey => "agent_api_key",
            Self::SiteLogin => "site_login",
            Self::LocalProgram => "local_program",
            Self::Unknown => "",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct UserTarget {
    pub user: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum SecretState {
    Active,
    Corrupt,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Entry {
    pub name: String,
    pub kind: Kind,
    pub incarnation: String,
    pub state: SecretState,
    pub host: Option<String>,
    pub path_prefix: Option<String>,
    #[serde(default, deserialize_with = "Port::member")]
    pub port: Option<Port>,
    #[serde(default)]
    pub rules: Vec<HostRule>,
    pub location: Option<String>,
    pub origin: Option<String>,
    #[serde(default)]
    pub origins: Vec<String>,
    #[serde(default)]
    pub targets: Vec<UserTarget>,
    pub grants: Vec<Grant>,
    pub flow_grants: Vec<FlowGrant>,
    /// The values behind a synced secret, which deleting it names. Older
    /// vaults, and secrets kept on this computer alone, send none.
    #[serde(default)]
    pub sync: Option<super::sync::Synced>,
    /// Two or more computers saved different values under this name: the
    /// person keeps one before the vault takes any other change to it.
    #[serde(default)]
    pub sync_conflict: Option<super::sync::Conflict>,
    /// In fleet mode, the grants that serve on this computer. Absent in
    /// forwarded mode, where `grants` and `flow_grants` hold them.
    #[serde(default, deserialize_with = "fleet::own_grants")]
    pub fleet_grants: Option<Vec<FleetGrant>>,
    /// The person keeps this secret on this computer alone while keys and
    /// secrets sync. The vault sends it only when set.
    #[serde(default)]
    pub this_computer_only: bool,
    /// The computers that don't hold this secret yet because the vault there
    /// is too old to read its rule, by the vault's member id for each. The
    /// vault sends the list only while there is one.
    #[serde(default)]
    pub waiting_computers: Vec<String>,
    /// Why the vault can't use a secret it can read, sent beside the state
    /// [`SecretState::Corrupt`]; absent when it can't be read at all.
    #[serde(default)]
    pub unusable_reason: Option<Unusable>,
    #[serde(flatten)]
    pub edit: edit::Details,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Unusable {
    /// The vault no longer allows a key for the address its rule names.
    AddressRefused,
    /// A sudo password that was kept on another computer alone, and came here
    /// with that computer's vault. It works only there.
    OtherComputer,
    #[serde(other)]
    Unknown,
}

impl Entry {
    /// Every rule of a saved key, in the vault's order. The vault lists a
    /// key's only rule in the entry itself, and several as a list.
    pub fn key_rules(&self) -> Vec<HostRule> {
        if !self.rules.is_empty() {
            return self.rules.clone();
        }
        let only = self.host.clone().map(|host| HostRule {
            host,
            path_prefix: self.path_prefix.clone(),
            port: self.port,
        });
        only.into_iter().collect()
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Grant {
    pub grant_id: String,
    pub scope: Scope,
    pub coverage: String,
    pub duration: String,
    pub agent_id: Option<String>,
    pub expires_at_ms: Option<i64>,
    pub last_use_ms: Option<i64>,
    pub covers: Option<edit::Coverage>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Scope {
    pub kind: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct FlowGrant {
    pub flow: Flow,
    #[serde(default)]
    pub methods: Vec<String>,
    pub last_use_ms: Option<i64>,
    pub covers: Option<edit::Coverage>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Flow {
    pub flow_id: String,
    pub version: u64,
    pub install_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Failure {
    Refused {
        code: String,
        remedy_member: Option<String>,
        /// Set only on `secret_key_unusable` whose `reason` (and, for
        /// `too_short`, `min_length`) the app words. An unknown reason or a
        /// missing `min_length` leaves this None, so the refusal keeps its
        /// general words.
        key_unusable: Option<KeyUnusable>,
    },
    Unreadable,
    Unanswered,
    /// The vault's request names a set of the secret's values other than
    /// the one the list showed: the secret changed since it was read.
    SetChanged,
}

/// Why the vault refused a new service key as unusable. The refusal never
/// carries the key or its length, only this reason and the byte floor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyUnusable {
    TooShort { min_length: u64 },
    PlaceholderText,
    UnsendableCharacter,
}

impl Failure {
    /// When saving or deleting a secret, a storage error can mean the vault
    /// lost the result after the write. A delete preview makes no write.
    pub fn write_uncertain(&self) -> bool {
        matches!(self, Self::Unreadable | Self::Unanswered) || self.code() == Some("store_error")
    }

    pub fn code(&self) -> Option<&str> {
        match self {
            Self::Refused { code, .. } => Some(code),
            _ => None,
        }
    }

    pub fn key_unusable(&self) -> Option<KeyUnusable> {
        match self {
            Self::Refused { key_unusable, .. } => *key_unusable,
            _ => None,
        }
    }

    pub fn from_call(error: &subc_client_rs::CallError) -> Self {
        match error {
            subc_client_rs::CallError::Module(error) => Self::Refused {
                key_unusable: error
                    .detail
                    .as_ref()
                    .and_then(|detail| key_unusable(&error.code, detail)),
                code: error.code.clone(),
                remedy_member: error.detail.as_ref().and_then(remedy),
            },
            _ => Self::Unanswered,
        }
    }
}

fn remedy(error: &Value) -> Option<String> {
    let id = error.get("remedy_member")?.as_str()?;
    super::vault_approval::is_fingerprint(id.strip_prefix("fed-computer:")?).then(|| id.to_owned())
}

fn key_unusable(code: &str, error: &Value) -> Option<KeyUnusable> {
    if code != "secret_key_unusable" {
        return None;
    }
    match error.get("reason").and_then(Value::as_str)? {
        "too_short" => {
            let min_length = error.get("min_length")?.as_u64()?;
            (min_length > 0).then_some(KeyUnusable::TooShort { min_length })
        }
        "placeholder_text" => Some(KeyUnusable::PlaceholderText),
        "unsendable_character" => Some(KeyUnusable::UnsendableCharacter),
        _ => None,
    }
}

fn check_refusal(value: &Value) -> Result<(), Failure> {
    if let Some(error) = value
        .get("error")
        .or_else(|| value.get("code").map(|_| value))
    {
        let code = error["code"]
            .as_str()
            .ok_or(Failure::Unreadable)?
            .to_owned();
        let key_unusable = key_unusable(&code, error);
        return Err(Failure::Refused {
            code,
            remedy_member: remedy(error),
            key_unusable,
        });
    }
    Ok(())
}

pub fn result(body: &[u8]) -> Result<Value, Failure> {
    let value = result_or_bare(body).map_err(|_| Failure::Unreadable)?;
    check_refusal(&value)?;
    Ok(value)
}

pub fn decode_home(body: &[u8]) -> Result<super::vault_cards::home::Home, Failure> {
    let value = result_or_bare(body).map_err(|_| Failure::Unreadable)?;
    // Only replies without an explicit mode can carry a refusal.
    if value.get("mode").is_none() {
        check_refusal(&value)?;
    }
    super::vault_cards::home::decode_result(&value).ok_or(Failure::Unreadable)
}

pub fn decode_list(body: &[u8]) -> Result<Listing, Failure> {
    #[derive(Deserialize)]
    struct List {
        secrets: Vec<Entry>,
        rule_ports: Option<Value>,
        programs_elsewhere: Option<Value>,
        #[serde(flatten)]
        fleet: fleet::Members,
    }
    let list: List = serde_json::from_value(result(body)?).map_err(|_| Failure::Unreadable)?;
    Ok(Listing {
        secrets: list.secrets,
        rule_ports: list.rule_ports == Some(Value::Bool(true)),
        there: there::decode(list.programs_elsewhere),
        fleet: list.fleet.decode()?,
    })
}

pub fn decode_put(body: &[u8]) -> Result<(), Failure> {
    let value = result(body)?;
    if value["status"] == "stored" && value["incarnation"].as_str().is_some_and(incarnation) {
        Ok(())
    } else {
        Err(Failure::Unreadable)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Revoked {
    Now,
    AlreadyEnded,
}

pub fn decode_revoke(body: &[u8]) -> Result<Revoked, Failure> {
    match result(body)?["outcome"].as_str() {
        Some("revoked") => Ok(Revoked::Now),
        Some("not_found") => Ok(Revoked::AlreadyEnded),
        _ => Err(Failure::Unreadable),
    }
}

fn incarnation(value: &str) -> bool {
    super::vault_approval::is_fingerprint(value)
}

#[cfg(test)]
mod tests;
