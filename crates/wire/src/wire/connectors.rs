//! Names and references from the vault's connector inventory.

use serde::Deserialize;
use serde_json::{Value, json};

use super::Op;

pub mod cost;
pub mod manage;
pub mod moving;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Connector {
    pub id: String,
    pub incarnation: String,
    pub kind: Kind,
    pub name: String,
    pub category: Option<String>,
    /// Older vaults do not send the label given to this sign-in or key.
    #[serde(default)]
    pub label: Option<String>,
    /// Older vaults do not send when this computer first saw the entry.
    #[serde(default)]
    pub added_at_ms: Option<i64>,
    pub status: Status,
    pub setup: Vec<SetupStep>,
    pub permissions: Vec<String>,
    /// The permissions the person granted this sign-in, each by the
    /// service's own name for it. None when the vault doesn't know them, as
    /// an older vault never says, and when the app can't read them: neither
    /// says that any is missing.
    #[serde(default, deserialize_with = "scopes_or_unknown")]
    pub scopes: Option<Vec<String>>,
    pub identity: Option<String>,
    /// The provider's own id for the account. None when the vault leaves it
    /// out: the entry's own `id` then stands for the account, also where AI
    /// Model Routing lists the accounts of a plan.
    #[serde(default)]
    pub account_id: Option<String>,
    pub plan: Option<Plan>,
    pub condition: Option<Condition>,
    /// The vault's groups for this entry, such as `antigravity-native` for
    /// an Antigravity sign-in. Groups the app can't read leave the row
    /// without any rather than dropping it.
    #[serde(default, deserialize_with = "groups_or_none")]
    pub groups: Vec<String>,
    pub home_computer: Option<String>,
    pub fusiform_provider_id: Option<String>,
    /// The vault catalog's provider this entry is for, such as
    /// `appstoreconnect`; rows from an older vault have none, and neither
    /// may a generic MCP server's sign-in, which its id names instead.
    pub provider: Option<String>,
    /// The exact server address an MCP sign-in is for, as the vault keeps
    /// it: a generic server's own, or a hosted one's catalog address. Every
    /// other entry, and any entry from an older vault, has none.
    #[serde(default)]
    pub resource: Option<String>,
    /// Only a company AI gateway's row has this. A member the app can't
    /// read leaves the row as a plain key rather than dropping it.
    #[serde(default, deserialize_with = "gateway_or_none")]
    pub gateway: Option<Gateway>,
    /// The values behind a synced name, which a change to it names. Older
    /// vaults, and names kept on this computer alone, send none.
    #[serde(default)]
    pub sync: Option<super::sync::Synced>,
    /// The person keeps this key on this computer alone while keys and
    /// secrets sync. Only a positive declaration proves it: older vaults omit
    /// the flag, and a missing sync record alone proves nothing.
    #[serde(default)]
    pub this_computer_only: bool,
    /// Two or more computers saved different values under this name: the
    /// person keeps one before the vault takes any other change to it.
    #[serde(default)]
    pub sync_conflict: Option<super::sync::Conflict>,
    /// The sign-in is on its way to another of the person's computers, which
    /// keeps it from then on. Older vaults never send it. A member the app
    /// can't read leaves the row, as one that isn't on its way.
    #[serde(default, deserialize_with = "moving::or_none")]
    pub moving: Option<moving::Moving>,
    /// Cost settings may come from a newer vault. Unreadable settings must
    /// not hide the rest of the connector or be mistaken for an unset basis.
    #[serde(flatten, deserialize_with = "cost::decode_metadata")]
    pub cost: cost::Metadata,
}

/// A company AI gateway's fixed settings, as the vault reads them back. It
/// carries the fixed headers' names only: the vault never sends their values.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Gateway {
    pub name: String,
    pub vendor: String,
    pub base_url: String,
    pub auth: GatewayAuth,
    pub header_names: Vec<String>,
}

/// The header the gateway's key goes in, and whether it goes after `Bearer`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct GatewayAuth {
    pub header: String,
    pub scheme: Scheme,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scheme {
    /// Sent as `Bearer <key>`.
    Bearer,
    /// Sent as the key alone.
    Raw,
    #[serde(other)]
    Unknown,
}

impl Scheme {
    /// The word the vault reads, for the two ways it knows.
    pub fn wire_name(self) -> Option<&'static str> {
        match self {
            Self::Bearer => Some("bearer"),
            Self::Raw => Some("raw"),
            Self::Unknown => None,
        }
    }
}

fn groups_or_none<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<String>, D::Error> {
    let value = Option::<Value>::deserialize(deserializer)?;
    Ok(value
        .and_then(|value| Vec::<String>::deserialize(&value).ok())
        .unwrap_or_default())
}

fn scopes_or_unknown<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Vec<String>>, D::Error> {
    let value = Option::<Value>::deserialize(deserializer)?;
    Ok(value.and_then(|value| {
        let read = Vec::<String>::deserialize(&value).ok();
        if read.is_none() {
            crate::log_line!("connectors.list: unreadable granted permissions");
        }
        read
    }))
}

fn gateway_or_none<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Gateway>, D::Error> {
    let value = Option::<Value>::deserialize(deserializer)?;
    Ok(value.and_then(|value| match Gateway::deserialize(&value) {
        Ok(gateway) => Some(gateway),
        Err(_) => {
            crate::log_line!("connectors.list: unreadable gateway settings");
            None
        }
    }))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Account,
    ApiKey,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Status {
    // The provider's free-form reason is deliberately not retained.
    pub state: State,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Ok,
    NeedsSignIn,
    KeyRefused,
    SignedOut,
    Damaged,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct SetupStep {
    pub step: String,
    pub state: SetupState,
    pub remedy: Option<Remedy>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetupState {
    Done,
    Needed,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Remedy {
    SignInAgain,
    ReplaceKey,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Plan {
    pub tier: String,
    /// No name is sent for an unlisted tier or by older vaults.
    #[serde(default)]
    pub name: Option<String>,
    pub source: String,
}

#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct Condition {
    pub reason: ConditionReason,
    pub since_ms: u64,
    pub action_url: Option<String>,
}

impl std::fmt::Debug for Condition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // A provider link can carry account identifiers in its query.
        f.debug_struct("Condition")
            .field("reason", &self.reason)
            .field("since_ms", &self.since_ms)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConditionReason {
    ProviderVerificationRequired,
    ProviderIneligible,
    /// The provider suspended the account's access. The vault reports it
    /// with no page to open.
    ProviderSuspended,
    #[serde(other)]
    Unknown,
}

/// Keep every kind and the service's order: names are not unique.
/// A failed read must not be mistaken for an empty inventory.
pub fn decode_list(body: &[u8]) -> Result<Vec<Connector>, ReplyError> {
    decode_inventory(body).map(|inventory| inventory.rows)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inventory {
    pub rows: Vec<Connector>,
    pub lost_logins: Vec<LostLogin>,
    pub hidden_logins: Vec<HiddenLogin>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct LostLogin {
    pub id: String,
    pub home_computer: String,
    /// The vault need not know the name of the removed computer.
    pub home_computer_name: Option<String>,
    pub lost_at_ms: i64,
    /// Only sent when the vault can open a sign-in for this login.
    pub sign_in: Option<LostSignIn>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct LostSignIn {
    pub provider: String,
    /// The exact address for a login that needs one, such as an MCP server.
    pub resource: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct HiddenLogin {
    pub id: String,
    pub home_computer: String,
    /// The vault need not know the name of the other computer.
    pub home_computer_name: Option<String>,
}

pub fn decode_inventory(body: &[u8]) -> Result<Inventory, ReplyError> {
    #[derive(Deserialize)]
    struct Reply {
        rows: Vec<Value>,
        // An older vault or one with no such logins omits these lists.
        #[serde(default)]
        lost_logins: Value,
        #[serde(default)]
        hidden_logins: Value,
    }

    let inventory: Reply = decode_result(body)?;
    let had_rows = !inventory.rows.is_empty();
    let mut rows = Vec::with_capacity(inventory.rows.len());
    for (index, row) in inventory.rows.into_iter().enumerate() {
        match Connector::deserialize(&row) {
            Ok(row) => rows.push(row),
            Err(_) => {
                if let Some(id) = row
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|id| !id.is_empty())
                {
                    crate::log_line!("connectors.list: unreadable row {id:?}");
                } else {
                    crate::log_line!("connectors.list: unreadable row at index {index}");
                }
            }
        }
    }
    if had_rows && rows.is_empty() {
        return Err(ReplyError::AllRowsUnreadable);
    }
    Ok(Inventory {
        rows,
        lost_logins: decode_other_logins(&inventory.lost_logins, "lost_logins"),
        hidden_logins: decode_other_logins(&inventory.hidden_logins, "hidden_logins"),
    })
}

fn decode_other_logins<T: serde::de::DeserializeOwned>(list: &Value, field: &str) -> Vec<T> {
    let Some(rows) = list.as_array() else {
        if !list.is_null() {
            crate::log_line!("connectors.list: unreadable {field}");
        }
        return Vec::new();
    };
    rows.iter()
        .enumerate()
        .filter_map(|(index, row)| match T::deserialize(row) {
            Ok(row) => Some(row),
            Err(_) => {
                crate::log_line!("connectors.list: unreadable {field} row at index {index}");
                None
            }
        })
        .collect()
}

/// A refusal carries only the information the app needs, not provider text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplyError {
    Refused {
        code: RefusalCode,
        has_message: bool,
    },
    Unreadable,
    AllRowsUnreadable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefusalCode {
    BusKeyReserved,
    NotFound,
    InvalidParams,
    LoginProviderUnknown,
    LoginProviderUnsupported,
    ProviderRequired,
    OperatorOpNotAllowed,
    OpVersionUnsupported,
    LoginSessionLimit,
    LoginPortBusy,
    /// The vault doesn't allow a permission a sign-in asked for. Asking for
    /// the same permissions again can't help.
    ScopeNotAllowed,
    LoginSessionUnknown,
    LoginSessionClosed,
    CallbackInvalid,
    ProviderError,
    /// A server's own account of how to sign in to it couldn't be read for
    /// now.
    DiscoveryFailed,
    /// The same, but reading it again can't help: it is there and the vault
    /// can't use it. The vault gives both one code and tells them apart by
    /// the refusal's class.
    #[serde(skip)]
    DiscoveryUnusable,
    /// The server lets no new program sign people in by itself.
    RegistrationUnsupported,
    /// The server lets in only the programs it has approved.
    RegistrationRefused,
    PkceUnsupported,
    AddressRefused,
    /// CortexKit's own published sign-in details aren't the ones the vault
    /// was built with.
    McpClientDocumentChanged,
    LoginStartFailed,
    StoreError,
    Exists,
    /// The card's or automation's reference the key was to be saved under
    /// already has a key; nothing was saved.
    ConnectRefBound,
    Conflict,
    Fenced,
    FleetKeyReserved,
    GatewayFixed,
    GithubAppCompanionProtected,
    Corrupt,
    NeedsReauth,
    InvalidPlanTier,
    InvalidCategoryName,
    InvalidPrincipal,
    InvalidProviderId,
    DeclaredGrant,
    MemberGrantSharingSwitch,
    ConditionHomeOwned,
    RemoteRecordHomeWatch,
    CredentialIdIsRemote,
    PhoneAccessOff,
    PolicyRootProtected,
    TransferKeyProtected,
    TransferKeyReserved,
    /// A synced name whose computers hold different values takes no change
    /// until the person keeps one of them.
    SyncConflictUnresolved,
    /// A change to a synced name did not name the reviewed set of versions.
    StatementOutdated,
    /// The sign-in is on its way to another computer and takes no other
    /// change until it is there or the person stops it.
    CredentialMoving,
    #[serde(other)]
    Unknown,
}

pub(super) fn decode_result<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, ReplyError> {
    let result = super::result_or_bare(body).map_err(|_| ReplyError::Unreadable)?;
    check_refusal(&result)?;
    serde_json::from_value(result).map_err(|_| ReplyError::Unreadable)
}

fn check_refusal(result: &Value) -> Result<(), ReplyError> {
    if let Some(error) = result.get("error") {
        let code = error.get("code").ok_or(ReplyError::Unreadable)?;
        let mut code = RefusalCode::deserialize(code).map_err(|_| ReplyError::Unreadable)?;
        if code == RefusalCode::DiscoveryFailed
            && error.get("class").and_then(Value::as_str) == Some("permanent")
        {
            code = RefusalCode::DiscoveryUnusable;
        }
        return Err(ReplyError::Refused {
            code,
            has_message: error.get("message").is_some(),
        });
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Change {
    pub epoch: String,
    pub seq: u64,
    pub version: String,
}

pub fn decode_change(body: &[u8]) -> Result<Change, ReplyError> {
    #[derive(Deserialize)]
    #[serde(tag = "kind", rename_all = "snake_case")]
    enum Event {
        Changed(Change),
    }

    let Event::Changed(change) = decode_result(body)?;
    Ok(change)
}

/// The desktop actions that change a connector or one hand-given grant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action<'a> {
    /// `items` is the reviewed set of a synced name's values, which the
    /// vault requires for one and checks before removing anything.
    Remove {
        id: &'a str,
        items: Option<&'a [super::sync::Item]>,
    },
    /// Only dismisses a lost login's line; cannot remove a live credential.
    DropLostLogin {
        credential_id: &'a str,
    },
    Logout {
        id: &'a str,
    },
    Reactivate {
        id: &'a str,
    },
    SetPlan {
        credential_id: &'a str,
        plan_tier: Option<&'a str>,
        /// Both setting and clearing an override change the synced name.
        items: Option<&'a [super::sync::Item]>,
    },
    ClearCondition {
        credential_id: &'a str,
    },
    /// Keeps a key on this computer alone (`true`) or lets it sync again
    /// (`false`). `items` is a synced key's reviewed set of values, whose
    /// copies on the other computers keeping it here deletes.
    SetThisComputerOnly {
        credential_id: &'a str,
        this_computer_only: bool,
        items: Option<&'a [super::sync::Item]>,
    },
    /// Lets the computer with the member id `to` keep the sign-in from now
    /// on.
    MoveLogin {
        credential_id: &'a str,
        to: &'a str,
    },
    /// Stops the sign-in's move while the other computer hasn't taken it.
    StopLoginMove {
        credential_id: &'a str,
    },
    RevokeGrant(GrantSelector<'a>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GrantSelector<'a> {
    pub principal_kind: &'a str,
    pub principal_id: &'a str,
    pub selector_kind: &'a str,
    pub selector: &'a str,
    pub operation: &'a str,
}

pub fn action_request(action: Action<'_>) -> super::Request {
    use Action::*;
    let params = match action {
        Remove { id, items: None } => json!({"op":"admin.remove", "v":1, "id":id}),
        Remove {
            id,
            items: Some(items),
        } => json!({"op":"admin.remove", "v":1, "id":id, "items":items}),
        DropLostLogin { credential_id } => {
            json!({"op":"admin.lost_login_drop", "v":1, "credential_id":credential_id})
        }
        Logout { id } => json!({"op":"admin.logout", "v":1, "id":id}),
        Reactivate { id } => json!({"op":"admin.reactivate", "v":1, "id":id}),
        SetPlan {
            credential_id,
            plan_tier,
            items,
        } => {
            let mut params = json!({"op":"admin.set_plan", "v":2, "credential_id":credential_id});
            // Omitting the tier removes the override; it is not a null tier.
            if let Some(tier) = plan_tier {
                params["plan_tier"] = json!(tier);
            }
            if let Some(items) = items {
                params["items"] = json!(items);
            }
            params
        }
        ClearCondition { credential_id } => {
            json!({"op":"admin.clear_condition", "v":1, "credential_id":credential_id})
        }
        SetThisComputerOnly {
            credential_id,
            this_computer_only,
            items,
        } => {
            let mut params = json!({"op":"admin.set_this_computer_only", "v":2,
                "credential_id":credential_id, "this_computer_only":this_computer_only});
            if let Some(items) = items {
                params["items"] = json!(items);
            }
            params
        }
        MoveLogin { credential_id, to } => {
            json!({"op":"admin.login_move", "v":2, "credential_id":credential_id, "to":to})
        }
        StopLoginMove { credential_id } => {
            json!({"op":"admin.login_move_cancel", "v":2, "credential_id":credential_id})
        }
        RevokeGrant(grant) => {
            json!({"op":"admin.grant_revoke_v2", "v":2,
                "principal_kind":grant.principal_kind, "principal_id":grant.principal_id,
                "selector_kind":grant.selector_kind, "selector":grant.selector,
                "operation":grant.operation})
        }
    };
    super::request(Op::VaultOperator, &params)
}

/// Local sign-in changes share `operator.op`. The two dismissals only take
/// away a lost row or stop a pending move; neither can prompt. Leave time for
/// a check on the other changes, even when the vault's safety level is unknown.
pub fn operator_action_options(body: &[u8]) -> subc_client_rs::CallOptions {
    let may_ask = !serde_json::from_slice::<Value>(body).is_ok_and(|body| {
        matches!(
            body["params"]["op"].as_str(),
            Some("admin.lost_login_drop" | "admin.login_move_cancel")
        )
    });
    super::operation_options(Op::VaultOperator, super::call_options(), Some(may_ask))
}

/// The list, not the action reply, reports the resulting row and plan.
pub fn decode_ack(body: &[u8]) -> Result<(), ReplyError> {
    let result = super::decode::<Value>(body).map_err(|_| ReplyError::Unreadable)?;
    check_refusal(&result)
}

pub fn decode_lost_login_drop(body: &[u8]) -> Result<(), ReplyError> {
    #[derive(Deserialize)]
    struct Dropped {
        dropped: bool,
    }
    let answer: Dropped = decode_result(body)?;
    answer.dropped.then_some(()).ok_or(ReplyError::Unreadable)
}

#[derive(Debug, PartialEq, Eq)]
pub enum RemoveError {
    Confirmation(super::vault_cards::ConfirmationRefusal),
    Reply(ReplyError),
}

/// An acknowledgement alone does not say the vault deleted the row.
pub fn decode_remove(body: &[u8]) -> Result<(), RemoveError> {
    let result =
        super::decode::<Value>(body).map_err(|_| RemoveError::Reply(ReplyError::Unreadable))?;
    if let Some(error) = result.get("error")
        && let Some(refusal) = error["code"]
            .as_str()
            .and_then(|code| remove_confirmation(code, error))
    {
        return Err(refusal);
    }
    check_refusal(&result).map_err(RemoveError::Reply)?;
    if result["removed"].as_bool() != Some(true) {
        return Err(RemoveError::Reply(ReplyError::Unreadable));
    }
    Ok(())
}

fn remove_confirmation(code: &str, fields: &Value) -> Option<RemoveError> {
    let code = match code {
        "operator_declined" | "approval_declined" => "approval_declined",
        "approval_unavailable" => "approval_unavailable",
        _ => return None,
    };
    Some(
        super::vault_cards::ConfirmationRefusal::decode(code, fields).map_or(
            RemoveError::Reply(ReplyError::Unreadable),
            RemoveError::Confirmation,
        ),
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use subc_protocol::RouteTarget;

    use super::*;
    use crate::wire::{Op, request};

    #[test]
    fn other_computers_lists_are_optional_and_read_rows_independently() {
        let body = fixture!("connectors-v2-other-computers-pretag/other-computers.json");
        let inventory = decode_inventory(body.as_bytes()).unwrap();
        assert_eq!(inventory.rows[0].id, "oauth:anthropic");
        assert_eq!(
            inventory.hidden_logins[0].home_computer_name.as_deref(),
            Some("Mac Studio")
        );
        assert_eq!(inventory.lost_logins.len(), 3);
        assert_eq!(inventory.lost_logins[0].lost_at_ms, 1767657600000);
        assert_eq!(inventory.lost_logins[1].id, "oauth:cursor");
        assert_eq!(inventory.lost_logins[1].sign_in, None);
        assert_eq!(
            inventory.lost_logins[2]
                .sign_in
                .as_ref()
                .unwrap()
                .resource
                .as_deref(),
            Some("https://tools.example.test/mcp")
        );

        let mut bare: Value = serde_json::from_str(body).unwrap();
        let bare = bare["result"].as_object_mut().unwrap();
        bare.get_mut("hidden_logins")
            .unwrap()
            .as_array_mut()
            .unwrap()
            .insert(0, json!({"id":"missing-home"}));
        assert_eq!(
            decode_inventory(&serde_json::to_vec(bare).unwrap()),
            Ok(inventory)
        );
        let old = decode_inventory(br#"{"rows": []}"#).unwrap();
        assert!(old.lost_logins.is_empty() && old.hidden_logins.is_empty());
    }

    #[test]
    fn the_phone_inventory_is_readable_without_phone_management() {
        let sample: Value = serde_json::from_str(fixture!("manage-phone-v1/cases.json")).unwrap();
        let frame = &sample["connectors_list"]["reply"]["body"];
        let rows = decode_list(&serde_json::to_vec(frame).unwrap()).unwrap();
        assert_eq!(rows.len(), 9);
        let row = |id: &str| rows.iter().find(|r| r.id == id).unwrap();
        assert!(row("apikey:openai:manage-fixture").sync.is_none());
        assert!(row("apikey:openai:manage-synced").sync.is_some());
        assert_eq!(
            row("antigravity:google:manage-condition")
                .fusiform_provider_id
                .as_deref(),
            Some("google")
        );
        let denied = &sample["routes"]["desktop"]["reply"]["body"];
        assert_eq!(denied["result"]["error"]["code"], "not_found");
        assert!(decode_list(&serde_json::to_vec(denied).unwrap()).is_err());
    }

    /// The rows here are made up in the shape agreed with the vault. Replace
    /// them with its recorded reply once there is one.
    #[test]
    fn unrecorded_shape_granted_permissions_are_read_and_unknown_when_absent_or_unreadable() {
        let row = |scopes: Option<Value>| {
            let mut row = json!({"id": "oauth:google-workspace", "incarnation": "one",
                "kind": "account", "name": "Google Workspace", "status": {"state": "ok"},
                "setup": [], "permissions": []});
            if let Some(scopes) = scopes {
                row["scopes"] = scopes;
            }
            let body = serde_json::to_vec(&json!({"result": {"rows": [row]}})).unwrap();
            decode_list(&body).unwrap().remove(0).scopes
        };
        assert_eq!(
            row(Some(json!([
                "openid",
                "https://www.googleapis.com/auth/gmail.modify"
            ]))),
            Some(vec![
                "openid".to_owned(),
                "https://www.googleapis.com/auth/gmail.modify".to_owned()
            ])
        );
        assert_eq!(row(Some(json!([]))), Some(Vec::new()), "known to have none");
        for unknown in [
            None,
            Some(json!(null)),
            Some(json!("openid")),
            Some(json!([1])),
        ] {
            assert_eq!(row(unknown.clone()), None, "{unknown:?}");
        }
    }

    #[test]
    fn connectors_list_and_watch_target_the_vaults_management_surface() {
        // Credential Vault's wire contract §16 requires empty params for both calls
        // (https://github.com/cortexkit/claustrum, docs/wire-contract-v1.md).
        for (op, method) in [
            (Op::ConnectorsList, "connectors.list"),
            (Op::ConnectorsWatch, "connectors.watch"),
        ] {
            let (target, _, body) = request(op, &json!({}));
            assert_eq!(
                target,
                RouteTarget::ManagementSurface {
                    module_id: "claustrum".into()
                }
            );
            assert_eq!(
                serde_json::from_slice::<Value>(&body).unwrap(),
                json!({"method": method, "params": {}})
            );
        }
        let change = decode_change(fixture_bytes!("connectors-v1/watch.json")).unwrap();
        assert_eq!(change.seq, 1);
        assert_eq!(change.epoch, "cccccccccccccccccccccccccccccccc");
    }

    #[test]
    fn inventory_preserves_ids_kinds_names_and_order() {
        let sample = fixture_bytes!("connectors-v1/inventory.json");
        let rows = decode_list(sample).unwrap();
        let fields: Vec<_> = rows
            .iter()
            .map(|row| (row.id.as_str(), row.kind, row.name.as_str()))
            .collect();
        assert_eq!(
            fields,
            [
                ("apikey:openai", Kind::ApiKey, "OpenAI (API Key)"),
                ("cookie:damaged", Kind::Account, "cookie:damaged"),
                ("cookie:signed-out", Kind::Account, "cookie:signed-out"),
                ("oauth:anthropic", Kind::Account, "Claude"),
                ("oauth:anthropic:copy", Kind::Account, "Claude"),
                (
                    "opaque:id-is-not-kind",
                    Kind::ApiKey,
                    "opaque:id-is-not-kind"
                ),
            ]
        );
        let reply: Value = serde_json::from_slice(sample).unwrap();
        let bare = serde_json::to_vec(&reply["result"]).unwrap();
        assert_eq!(decode_list(&bare).unwrap(), rows);
        let key = &rows[0];
        assert_eq!(key.status.state, State::KeyRefused);
        assert_eq!((&key.label, key.added_at_ms), (&None, None));
        assert_eq!(key.setup[0].remedy, Some(Remedy::ReplaceKey));
        assert_eq!(key.category.as_deref(), Some("ai_models"));
        assert_eq!(rows[3].identity.as_deref(), Some("person@example.invalid"));
        assert_eq!(rows[3].plan.as_ref().unwrap().tier, "pro");
        assert_eq!(rows[3].plan.as_ref().unwrap().name, None);
        assert_eq!(
            rows[4].home_computer.as_deref(),
            Some("fed-computer:22222222222222222222222222222222")
        );
        assert_eq!(rows[4].setup[1].state, SetupState::Unknown);
    }

    #[test]
    fn inventory_v2_decodes_the_recorded_connector_rows() {
        let body = fixture_bytes!("connectors-v2/inventory.json");
        let rows = decode_list(body).unwrap();
        let envelope: Value = serde_json::from_slice(body).unwrap();
        let bare = serde_json::to_vec(&envelope["result"]).unwrap();
        assert_eq!(decode_list(&bare).unwrap(), rows);
        let [meta, personal, studio, voyage, named, unlisted] = rows.as_slice() else {
            panic!("expected all six rows from the inventory, got {rows:?}");
        };
        assert_eq!(
            (meta.id.as_str(), meta.name.as_str(), meta.status.state),
            ("apikey:muse", "Meta", State::SignedOut)
        );
        assert_eq!(personal.name, "OpenAI");
        assert_eq!(studio.name, "OpenAI");
        assert_eq!(personal.label.as_deref(), Some("personal"));
        assert_eq!(studio.label.as_deref(), Some("studio"));
        assert_eq!(personal.added_at_ms, Some(1_767_225_600_000));
        assert_eq!(studio.added_at_ms, Some(1_767_312_000_000));
        assert_eq!(voyage.category.as_deref(), Some("embeddings"));
        assert_eq!(voyage.label, None);
        let plan = named.plan.as_ref().unwrap();
        assert_eq!(
            (
                plan.tier.as_str(),
                plan.name.as_deref(),
                plan.source.as_str()
            ),
            ("pro", Some("Pro"), "operator")
        );
        let plan = unlisted.plan.as_ref().unwrap();
        assert_eq!(
            (plan.tier.as_str(), plan.name.as_deref()),
            ("unlisted", None)
        );
    }

    #[test]
    fn only_a_received_empty_list_is_empty() {
        assert!(
            decode_list(fixture_bytes!("connectors-v1/empty.json"))
                .unwrap()
                .is_empty()
        );
        assert!(decode_list(fixture_bytes!("connectors-v1/phone-access-off.json")).is_err());
        assert_eq!(
            decode_list(br#"{"result":{"rows":[{"id":"some-id","kind":"api_key"},null]}}"#),
            Err(ReplyError::AllRowsUnreadable),
        );
    }

    #[test]
    fn unreadable_rows_log_only_the_id_or_index_and_leave_siblings_in_order() {
        let sample: Value =
            serde_json::from_slice(fixture_bytes!("connectors-v1/inventory.json")).unwrap();
        let mut first = sample["result"]["rows"][3].clone();
        first["status"]["reason"] = json!("SECRET-MARKER");
        let reply = json!({"result":{"rows":[
            first, {"id":"bad-key", "name": "SECRET-MARKER"},
            {"id":9, "status":{"reason":"SECRET-MARKER"}}, sample["result"]["rows"][0]
        ]}});
        let log = crate::log::capture(|| {
            let rows = decode_list(&serde_json::to_vec(&reply).unwrap())
                .expect("readable siblings must survive");
            assert_eq!(
                rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
                ["oauth:anthropic", "apikey:openai"]
            );
            assert!(!format!("{rows:?}").contains("SECRET-MARKER"));
        });
        assert_eq!(log.len(), 2);
        assert!(log[0].ends_with("connectors.list: unreadable row \"bad-key\"\n"));
        assert!(log[1].ends_with("connectors.list: unreadable row at index 2\n"));
    }

    #[test]
    fn a_suspension_without_a_link_keeps_the_connector_visible() {
        // The two recorded replies are to reports of a suspension, not
        // connectors.list. Model that list row separately.
        let reports: Value =
            serde_json::from_slice(fixture_bytes!("login-conditions-v1/consumer-ops.json"))
                .unwrap();
        assert_eq!(reports["report_suspended"]["result"]["accepted"], true);
        let refused = &reports["report_suspended_with_link"]["result"];
        assert_eq!(refused["accepted"], false);
        assert_eq!(refused["error"]["code"], "condition_link_refused");
        let pins: Value =
            serde_json::from_slice(fixture_bytes!("login-conditions-v1/surfaces.json")).unwrap();
        let mut reply = pins["connectors_condition"].clone();
        reply["result"]["rows"][0]["condition"] =
            json!({"reason":"provider_suspended", "since_ms": 19});
        let rows = decode_list(&serde_json::to_vec(&reply).unwrap()).unwrap();
        assert_eq!(rows.len(), 1);
        let condition = rows[0].condition.as_ref().unwrap();
        assert_eq!(condition.since_ms, 19);
        assert_eq!(condition.action_url, None);
        assert_eq!(condition.reason, ConditionReason::ProviderSuspended);
    }

    #[test]
    fn condition_sample_and_future_discriminators_keep_their_rows() {
        let pins: Value =
            serde_json::from_slice(fixture_bytes!("login-conditions-v1/surfaces.json")).unwrap();
        let mut reply = pins["connectors_condition"].clone();
        let original = decode_list(&serde_json::to_vec(&reply).unwrap())
            .unwrap()
            .remove(0);
        assert_eq!(original.fusiform_provider_id, None);
        assert_eq!(original.status.state, State::Ok);
        assert_eq!(original.permissions.len(), 4);
        let condition = original.condition.unwrap();
        assert_eq!(
            condition.reason,
            ConditionReason::ProviderVerificationRequired
        );
        assert_eq!(condition.since_ms, 7);
        assert!(
            condition
                .action_url
                .as_deref()
                .unwrap()
                .starts_with("https://accounts.google.com/")
        );
        assert!(!format!("{condition:?}").contains("condition-query-not-for-diagnostics"));

        let row = &mut reply["result"]["rows"][0];
        row["kind"] = json!("future_kind");
        row["status"]["state"] = json!("future_state");
        row["setup"][0]["remedy"] = json!("future_remedy");
        row["condition"]["reason"] = json!("future_condition");
        row["fusiform_provider_id"] = json!("google");
        let row = decode_list(&serde_json::to_vec(&reply).unwrap())
            .unwrap()
            .remove(0);
        assert_eq!(row.kind, Kind::Unknown);
        assert_eq!(row.status.state, State::Unknown);
        assert_eq!(row.setup[0].remedy, Some(Remedy::Unknown));
        assert_eq!(row.condition.unwrap().reason, ConditionReason::Unknown);
        assert_eq!(row.fusiform_provider_id.as_deref(), Some("google"));
    }

    #[test]
    fn a_suspension_and_the_vaults_groups_decode_and_unreadable_groups_keep_the_row() {
        // The pinned examples hold suspensions only as report receipts, so
        // the pinned row with a verification condition stands in for one.
        let pins: Value =
            serde_json::from_slice(fixture_bytes!("login-conditions-v1/surfaces.json")).unwrap();
        let mut reply = pins["connectors_condition"].clone();
        let original = decode_list(&serde_json::to_vec(&reply).unwrap())
            .unwrap()
            .remove(0);
        assert_eq!(original.groups, ["antigravity-native"]);

        reply["result"]["rows"][0]["condition"] =
            json!({"reason":"provider_suspended","since_ms":7});
        let row = decode_list(&serde_json::to_vec(&reply).unwrap())
            .unwrap()
            .remove(0);
        let condition = row.condition.as_ref().unwrap();
        assert_eq!(condition.reason, ConditionReason::ProviderSuspended);
        assert_eq!(condition.action_url, None);
        assert_eq!(row.groups, ["antigravity-native"]);

        for groups in [
            None,
            Some(json!(null)),
            Some(json!(["a", 1])),
            Some(json!("a")),
        ] {
            let row = &mut reply["result"]["rows"][0];
            match groups {
                Some(groups) => row["groups"] = groups,
                None => {
                    row.as_object_mut().unwrap().remove("groups");
                }
            }
            let rows = decode_list(&serde_json::to_vec(&reply).unwrap()).unwrap();
            assert_eq!(rows.len(), 1);
            assert!(rows[0].groups.is_empty());
        }
    }

    #[test]
    fn a_gateway_row_carries_its_settings_and_only_its_headers_names() {
        let sample = fixture_bytes!("connectors-v1/gateway.metadata.json");
        let rows = decode_list(sample).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].gateway, None);
        let row = &rows[1];
        assert_eq!(row.id, "apikey:openai-gw-acme");
        assert_eq!(row.category.as_deref(), Some("ai_models"));
        assert_eq!(
            row.gateway,
            Some(Gateway {
                name: "acme".into(),
                vendor: "openai".into(),
                base_url: "https://gateway.example.com/v1".into(),
                auth: GatewayAuth {
                    header: "authorization".into(),
                    scheme: Scheme::Bearer,
                },
                header_names: vec!["x-acme-tenant".into()],
            })
        );
        // The earlier recording of the same vault, before rows carried the
        // gateway's settings, still reads, as a plain key.
        let before = decode_list(fixture_bytes!("connectors-v1/gateway.json")).unwrap();
        assert!(before.iter().all(|row| row.gateway.is_none()));
        assert_eq!(before[1].id, "apikey:openai-gw-acme");

        // Settings the app can't read leave the row, without them.
        let mut reply: Value = serde_json::from_slice(sample).unwrap();
        reply["result"]["rows"][1]["gateway"]["auth"] = json!("bearer");
        reply["result"]["rows"][0]["gateway"]["auth"]["scheme"] = json!("future");
        let log = crate::log::capture(|| {
            let rows = decode_list(&serde_json::to_vec(&reply).unwrap()).unwrap();
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[1].gateway, None);
        });
        assert_eq!(log.len(), 2, "{log:?}");
        let mut reply: Value = serde_json::from_slice(sample).unwrap();
        reply["result"]["rows"][1]["gateway"]["auth"]["scheme"] = json!("future");
        let rows = decode_list(&serde_json::to_vec(&reply).unwrap()).unwrap();
        assert_eq!(
            rows[1].gateway.as_ref().unwrap().auth.scheme,
            Scheme::Unknown
        );
    }

    #[test]
    fn operator_action_requests_follow_the_contract_and_sampled_replies_acknowledge() {
        use Action::*;
        // The recording contains replies only. Credential Vault's wire contract §20
        // gives the action versions and requires the admin body directly in params.
        let sample: Value = serde_json::from_slice(fixture_bytes!(
            "desktop-vault-actions-v1/desktop-vault-actions.json"
        ))
        .unwrap();
        for (action, params) in [
            (
                Remove {
                    id: "key",
                    items: None,
                },
                json!({"op":"admin.remove", "v":1, "id":"key"}),
            ),
            (
                Logout { id: "key" },
                json!({"op":"admin.logout", "v":1, "id":"key"}),
            ),
            (
                Reactivate { id: "key" },
                json!({"op":"admin.reactivate", "v":1, "id":"key"}),
            ),
            (
                SetPlan {
                    credential_id: "key",
                    plan_tier: Some("pro"),
                    items: None,
                },
                json!({"op":"admin.set_plan", "v":2, "credential_id":"key", "plan_tier":"pro"}),
            ),
            (
                SetPlan {
                    credential_id: "key",
                    plan_tier: None,
                    items: None,
                },
                json!({"op":"admin.set_plan", "v":2, "credential_id":"key"}),
            ),
            (
                ClearCondition {
                    credential_id: "key",
                },
                json!({"op":"admin.clear_condition", "v":1, "credential_id":"key"}),
            ),
            (
                RevokeGrant(GrantSelector {
                    principal_kind: "enrolled",
                    principal_id: "module",
                    selector_kind: "exact",
                    selector: "key",
                    operation: "read",
                }),
                json!({"op":"admin.grant_revoke_v2", "v":2, "principal_kind":"enrolled", "principal_id":"module", "selector_kind":"exact", "selector":"key", "operation":"read"}),
            ),
        ] {
            let (target, _, body) = action_request(action);
            assert_eq!(
                target,
                RouteTarget::ManagementSurface {
                    module_id: "claustrum".into()
                }
            );
            assert_eq!(
                serde_json::from_slice::<Value>(&body).unwrap(),
                json!({"method":"operator.op", "params":params})
            );
            let name = params["op"].as_str().unwrap();
            let reply = &sample["operator.op"]["successes"][name]["body"];
            assert_eq!(
                decode_ack(&serde_json::to_vec(reply).unwrap()),
                Ok(()),
                "{name}"
            );
        }
        assert_eq!(decode_ack(br#"{"result":{}}"#), Ok(()));
        assert_eq!(decode_ack(br#"{}"#), Err(ReplyError::Unreadable));
        let reply = &sample["operator.op"]["refusals"]["not_found"]["body"];
        assert_eq!(
            decode_ack(&serde_json::to_vec(reply).unwrap()),
            Err(ReplyError::Refused {
                code: RefusalCode::NotFound,
                has_message: true
            })
        );
        // An untrusted caller is refused on the route itself, before the
        // operation is read: an Error frame the connection hands back as a
        // call error, worded by the shared refusal words, never a reply body.
        let unadmitted = &sample["operator.op"]["refusals"]["unadmitted"];
        assert_eq!(unadmitted["frame"], "Error");
        assert_eq!(unadmitted["body"]["code"], "operator_carrier_required");
        let result = decode_ack(
            br#"{"result":{"error":{"code":"SECRET-MARKER","message":"SECRET-MARKER"}}}"#,
        );
        assert_eq!(
            result,
            Err(ReplyError::Refused {
                code: RefusalCode::Unknown,
                has_message: true
            })
        );
        assert!(!format!("{result:?}").contains("SECRET-MARKER"));
    }

    #[test]
    fn operator_removal_decodes_the_recorded_confirmation_replies() {
        use super::super::vault_cards::ConfirmationRefusal;

        let samples: Value = serde_json::from_slice(fixture_bytes!(
            "desktop-vault-actions-v2/desktop-vault-removal.json"
        ))
        .unwrap();
        let removal = &samples["operator.op"]["admin.remove"];
        for (case, expected) in [
            ("confirmed", Ok(())),
            (
                "declined",
                Err(RemoveError::Confirmation(ConfirmationRefusal::Declined {
                    reason: "person",
                    retry_after_ms: None,
                })),
            ),
            (
                "unavailable",
                Err(RemoveError::Confirmation(
                    ConfirmationRefusal::Unavailable {
                        reason: "no_presence",
                    },
                )),
            ),
        ] {
            assert_eq!(removal[case]["frame"], "Response");
            assert_eq!(
                decode_remove(&serde_json::to_vec(&removal[case]["body"]).unwrap()),
                expected,
                "{case}"
            );
        }
    }

    #[test]
    fn operator_removal_keeps_the_retry_delay_and_requires_a_deletion_receipt() {
        use super::super::vault_cards::ConfirmationRefusal;

        for code in ["approval_declined", "operator_declined"] {
            let body = json!({"result": {"removed": true, "error": {
                "code": code, "class": "permanent", "reason": "backoff", "retry_after_ms": 2001
            }}});
            assert_eq!(
                decode_remove(&serde_json::to_vec(&body).unwrap()),
                Err(RemoveError::Confirmation(ConfirmationRefusal::Declined {
                    reason: "backoff",
                    retry_after_ms: Some(2001),
                }))
            );
        }
        for result in [
            json!({}),
            json!({"removed": false}),
            json!({"removed": "true"}),
        ] {
            let body = json!({"result": result});
            assert_eq!(
                decode_remove(&serde_json::to_vec(&body).unwrap()),
                Err(RemoveError::Reply(ReplyError::Unreadable)),
                "only a deletion receipt can confirm removal: {body}"
            );
        }
    }
}
