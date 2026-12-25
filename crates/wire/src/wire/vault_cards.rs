//! Vault statements are the authority for an approval, not the card's summary.
//! Keep their original bytes for the envelope and refuse summaries that disagree.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Map, Value};

use super::secret_rule::Rule;
use super::vault_approval::{self, Duration, MOST_ITEMS, statement_sha256};

mod access;
mod confirmation;
#[cfg(test)]
mod confirmation_samples;
mod flow_entry;
pub mod flow_review;
#[cfg(test)]
mod paired_samples;
pub use confirmation::ConfirmationRefusal;
pub mod home;
pub use access::{Access, AccessGrant, AccessKind, AccessPrincipal, GrantKind};
pub(super) use access::{FEATURE as ACCESS_FEATURE, access_approve_request};

pub(super) const UNREADABLE: &str = "This approval can't be read here, so it can only be declined.";
const MISMATCH: &str =
    "This approval doesn't match what the vault asked, so it can only be declined.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatementVersion {
    V1,
    V2,
    V3,
    /// `ck-secret-local-use-statement/v1`: a program on a computer (sudo's
    /// password, an ssh key) rather than an API key or a login.
    Local,
    /// `ck-secret-use-statement/v4`: an API key or a login the vault of one
    /// computer in the fleet filed. Its `use` is the form a version 2 or 3
    /// statement writes for the same secret, the simple form or the
    /// extended one, so the decoded use says which.
    V4,
    /// `ck-secret-local-use-statement/v2`: the fleet's form of a program on
    /// a computer, with the version 1 shape.
    LocalV2,
}

/// The two fleet statement versions, as their `v` member names them.
const FLEET_USE: &str = "ck-secret-use-statement/v4";
const FLEET_LOCAL_USE: &str = "ck-secret-local-use-statement/v2";

/// The largest integer a JSON reader in any language keeps exactly
/// (2^53 - 1). A fleet statement's times must not be larger.
const MOST_SAFE: u64 = 9_007_199_254_740_991;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coverage {
    AgentAndWorkers,
    Scope,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowIdentity {
    pub code_hash: String,
    pub flow_id: String,
    pub install_id: String,
    pub version: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecretRef {
    pub kind: String,
    pub name: String,
    pub incarnation: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    pub owner: String,
    pub kind: String,
    pub r#ref: String,
    pub epoch: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SecretUse {
    ApiKey {
        rules: Vec<Rule>,
        location: String,
        methods: Vec<String>,
    },
    Login {
        origins: Vec<String>,
    },
    /// A program on a computer uses the secret: sudo's password or an ssh key.
    Local(LocalUse),
    Other(Value),
}

/// What a local-use statement says the program will do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalUse {
    pub program: String,
    pub command: String,
    pub workdir: String,
    pub target: LocalTarget,
    /// sudo's reason and what it expects to see, in the agent's words.
    pub purpose: Option<String>,
    pub expects: Option<String>,
    /// Whether what sudo runs can be undone, as the agent declared it.
    pub undoable: Option<String>,
    /// The ssh key that signs; sudo has none.
    pub key: Option<SshKey>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LocalTarget {
    /// sudo runs the command as this user.
    Sudo { user: String },
    /// ssh logs in as `user` at `host`.
    Ssh {
        user: String,
        host: String,
        port: u64,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SshKey {
    pub credential_id: String,
    pub fingerprint: String,
    pub incarnation: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SecretStatement {
    pub version: StatementVersion,
    pub request_id: String,
    pub agent_id: Option<String>,
    pub flow: Option<FlowIdentity>,
    pub member_id: String,
    pub asking_member_id: Option<String>,
    pub request_expires_at_ms: i64,
    /// The secret named, absent for an ssh key, which the statement names
    /// by its key instead ([`LocalUse::key`]).
    pub secret: Option<SecretRef>,
    pub scope: Option<Scope>,
    pub coverage: Option<Coverage>,
    pub durations: Vec<Duration>,
    pub use_: SecretUse,
    /// A flow statement that names a provider the install connects, rather
    /// than a stored secret: the flow may use whichever key or sign-in the
    /// person connects for it.
    pub connect: Option<ConnectNeed>,
    /// A flow statement that names one stored Sign-ins & keys entry by its
    /// id, such as `tokenkey:appstoreconnect:release`.
    pub credential_id: Option<String>,
}

/// The provider a flow statement asks to have connected, and the install
/// card's reference the connection is made under.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectNeed {
    pub provider: String,
    pub connect_ref: String,
    /// The name the flow uses for the secret it gets from the connection.
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestStatement {
    pub proposal_id: String,
    pub agent_id: String,
    pub app_slug: String,
    pub repo: String,
    pub installation_permissions: Vec<(String, String)>,
    pub manifest_version: u64,
    pub manifest_sha256: String,
    pub prior_version: Option<u64>,
    pub prior_sha256: Option<String>,
    pub expires_at_ms: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Statement {
    pub request_id: String,
    pub statement_b64url: String,
    pub sha256: String,
    pub decoded: SecretStatement,
}

impl Statement {
    /// Whom it lets use which secret, and its own digest, for a press that
    /// names them to the input gate.
    pub fn names(&self) -> [&str; 3] {
        let secret = self.decoded.secret.as_ref();
        [
            self.decoded.agent_id.as_deref().unwrap_or_default(),
            secret.map_or("", |secret| secret.name.as_str()),
            &self.sha256,
        ]
    }
}

/// The computer whose vault filed a fleet card, as Approvals serves it
/// (`secretUse.computer`), resolved the way it names computers on grant
/// cards. The name and its source are for showing; `clash` says only
/// whether the name needs its short id beside it. A member can still be
/// displayed without a route, but only a matched machine can be approved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServedComputer {
    /// The machine hosting this vault, not its member fingerprint.
    pub machine_id: Option<String>,
    /// The shortest prefix of the member fingerprint unique in the list that served
    /// it, eight characters or more.
    pub short_id: String,
    pub name: String,
    /// Where the name comes from; `unknown` when Approvals made one up.
    pub name_source: String,
    pub clash: bool,
}

/// A fleet secret-use card: exactly one fleet statement and the computer
/// whose vault filed it.
///
/// A permission card that offers a choice of records is the same request with
/// more ways to answer it, so it is read as one of these ([`offered_use`]).
#[derive(Clone, Debug, PartialEq)]
pub struct FleetUse {
    pub item: Statement,
    pub computer: ServedComputer,
    /// The signed records behind the longer durations, on a permission card
    /// that offers a choice of them; empty on a secret-use card. Never empty
    /// on the former, so it also tells the two apart.
    pub records: Vec<RecordOffer>,
}

impl FleetUse {
    /// Whether this is a permission card that offers a choice of records.
    pub fn offers_records(&self) -> bool {
        !self.records.is_empty()
    }
}

/// One signed record a permission card offers as a way to answer it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordOffer {
    pub grant_id: String,
    /// The digest of the record as it was served.
    pub digest: String,
    /// [`Duration::Hour`] or [`Duration::Permanent`].
    pub duration: Duration,
    /// Whether it covers the Fonso's workers, too.
    pub workers: bool,
    /// Every computer the record holds on, in the order it signs them.
    pub computers: Vec<ListedComputer>,
}

impl RecordOffer {
    /// How the card's option names how long the record lasts.
    pub(crate) fn option_duration(&self) -> &'static str {
        match self.duration {
            Duration::Hour => "hour",
            _ => "lasting",
        }
    }

    /// The ID of the card's option for this record.
    pub fn choice(&self) -> String {
        format!("grant:{}", self.grant_id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedComputer {
    pub machine_id: String,
    /// Its name, or its short ID where nobody gave it one.
    pub label: String,
}

/// What a permission card that offers a choice of records says of the request
/// it stands for.
pub(crate) struct Offered<'a> {
    pub(crate) card: &'a str,
    pub(crate) agent: &'a str,
    pub(crate) secret: &'a str,
    /// The records' `subject.destination`.
    pub(crate) destination: &'a Value,
    /// The vault's statement for the choices that hold on one computer alone.
    pub(crate) statement: Option<&'a str>,
    pub(crate) local: Vec<Duration>,
    pub(crate) expires_at_ms: i64,
    pub(crate) records: Vec<RecordOffer>,
}

/// The request for a secret that `offered` stands for. Its statement has to
/// name the Fonso, the secret and the destination of the records and offer each
/// of the choices for one computer. Without such choices the card has no
/// statement, and the request is worded from the records alone: it then offers
/// no duration that a statement would answer, so nothing can be signed for it.
pub(crate) fn offered_use(offered: Offered<'_>) -> Read<FleetUse> {
    let Offered {
        destination,
        expires_at_ms,
        ..
    } = offered;
    keys(destination, &["kind", "use"], &[])?;
    let kind = text(&destination["kind"])?;
    let item = match offered.statement {
        Some(encoded) => {
            let statement = statement_json(encoded)?;
            let mut decoded = fleet_statement(encoded)?;
            let secret = decoded.secret.as_ref().ok_or(UNREADABLE)?;
            let scope = decoded.scope.as_ref().ok_or(UNREADABLE)?;
            if decoded.version != StatementVersion::V4
                || decoded.agent_id.as_deref() != Some(offered.agent)
                || secret.name != offered.secret
                || secret.kind != kind
                || statement["use"] != destination["use"]
                || scope.kind != "head"
                || decoded.coverage != Some(Coverage::Scope)
                || offered.local.is_empty()
                || offered
                    .local
                    .iter()
                    .any(|one| !decoded.durations.contains(one))
                || expires_at_ms > decoded.request_expires_at_ms
            {
                return Err(MISMATCH.into());
            }
            // The card may offer fewer of them, and end earlier.
            decoded.durations = offered.local;
            decoded.request_expires_at_ms = expires_at_ms;
            Statement {
                request_id: decoded.request_id.clone(),
                sha256: statement_sha256(encoded)?,
                statement_b64url: encoded.to_owned(),
                decoded,
            }
        }
        None => {
            require(offered.local.is_empty())?;
            let use_ = secret_use(&destination["use"], &kind, StatementVersion::V4, false)?;
            Statement {
                request_id: offered.card.to_owned(),
                sha256: String::new(),
                statement_b64url: String::new(),
                decoded: SecretStatement {
                    version: StatementVersion::V4,
                    request_id: offered.card.to_owned(),
                    agent_id: Some(offered.agent.to_owned()),
                    flow: None,
                    member_id: String::new(),
                    asking_member_id: None,
                    request_expires_at_ms: expires_at_ms,
                    secret: Some(SecretRef {
                        kind: kind.clone(),
                        name: offered.secret.to_owned(),
                        incarnation: String::new(),
                    }),
                    scope: Some(Scope {
                        owner: String::new(),
                        kind: "head".into(),
                        r#ref: String::new(),
                        epoch: 0,
                    }),
                    coverage: Some(Coverage::Scope),
                    durations: Vec::new(),
                    use_,
                    connect: None,
                    credential_id: None,
                },
            }
        }
    };
    require(matches!(kind.as_str(), "agent_api_key" | "site_login"))?;
    Ok(FleetUse {
        item,
        // The card doesn't name the computer that filed it. It is always the
        // one whose list holds the card, which the view knows.
        computer: ServedComputer {
            machine_id: None,
            short_id: String::new(),
            name: String::new(),
            name_source: "unknown".into(),
            clash: false,
        },
        records: offered.records,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub enum VaultCard {
    SecretUse {
        items: Vec<Statement>,
    },
    FlowSecrets {
        flow: FlowIdentity,
        items: Vec<Statement>,
    },
    ManifestBinding {
        statement_b64url: String,
        statement: ManifestStatement,
    },
    Access(Box<Access>),
    /// Kept apart from [`VaultCard::SecretUse`], so no path that grants a
    /// secret-use card's statements takes a fleet card's by mistake.
    FleetSecretUse(Box<FleetUse>),
}

type Read<T> = Result<T, String>;

fn require(condition: bool) -> Read<()> {
    if condition {
        Ok(())
    } else {
        Err(UNREADABLE.into())
    }
}

fn object(value: &Value) -> Read<&Map<String, Value>> {
    value.as_object().ok_or_else(|| UNREADABLE.into())
}

fn keys(value: &Value, required: &[&str], optional: &[&str]) -> Read<()> {
    let map = object(value)?;
    require(
        required.iter().all(|key| map.contains_key(*key))
            && map
                .keys()
                .all(|key| required.contains(&key.as_str()) || optional.contains(&key.as_str())),
    )
}

fn text(value: &Value) -> Read<String> {
    value
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| UNREADABLE.into())
}

fn integer(value: &Value) -> Read<i64> {
    value.as_i64().ok_or_else(|| UNREADABLE.into())
}

fn unsigned(value: &Value) -> Read<u64> {
    value.as_u64().ok_or_else(|| UNREADABLE.into())
}

fn strings(value: &Value) -> Read<Vec<String>> {
    value
        .as_array()
        .ok_or(UNREADABLE)?
        .iter()
        .map(text)
        .collect()
}

fn nullable<T>(value: &Value, read: impl FnOnce(&Value) -> Read<T>) -> Read<Option<T>> {
    if value.is_null() {
        Ok(None)
    } else {
        read(value).map(Some)
    }
}

fn hex_text(value: &Value, len: usize) -> Read<String> {
    let text = text(value)?;
    require(
        text.len() == len
            && text
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
    )?;
    Ok(text)
}

fn member(value: &Value) -> Read<String> {
    let text = text(value)?;
    let fingerprint = text.strip_prefix("fed-computer:").ok_or(UNREADABLE)?;
    hex_text(&Value::String(fingerprint.into()), 32)?;
    Ok(text)
}

// Canonical bytes also rule out duplicate keys: parsing then re-encoding a
// duplicate could otherwise silently approve only the last value of that key.
fn canonical(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut pairs: Vec<_> = map.iter().collect();
            pairs.sort_by(|(a, _), (b, _)| a.encode_utf16().cmp(b.encode_utf16()));
            Value::Object(
                pairs
                    .into_iter()
                    .map(|(k, v)| (k.clone(), canonical(v)))
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.iter().map(canonical).collect()),
        other => other.clone(),
    }
}

fn statement_json(encoded: &str) -> Read<Value> {
    let bytes = URL_SAFE_NO_PAD.decode(encoded).map_err(|_| UNREADABLE)?;
    let super::consent::UniqueJson(value) =
        serde_json::from_slice(&bytes).map_err(|_| UNREADABLE)?;
    require(serde_json::to_vec(&canonical(&value)).map_err(|_| UNREADABLE)? == bytes)?;
    Ok(value)
}

fn flow(value: &Value) -> Read<FlowIdentity> {
    keys(
        value,
        &["code_hash", "flow_id", "install_id", "version"],
        &[],
    )?;
    Ok(FlowIdentity {
        code_hash: hex_text(&value["code_hash"], 64)?,
        flow_id: text(&value["flow_id"])?,
        install_id: text(&value["install_id"])?,
        version: unsigned(&value["version"])?,
    })
}

fn permissions(value: &Value) -> Read<Vec<(String, String)>> {
    object(value)?
        .iter()
        .map(|(name, level)| {
            let level = text(level)?;
            require(matches!(level.as_str(), "read" | "write" | "admin"))?;
            Ok((name.clone(), level))
        })
        .collect()
}

/// A request and its expected reply identities. Sending and retrying it belong
/// to the caller; building it never contacts the vault.
#[derive(Clone, Debug)]
pub struct ApprovalRequest {
    pub op: super::Op,
    pub params: Value,
    ids: Vec<String>,
    access_kind: Option<AccessKind>,
}

impl ApprovalRequest {
    pub(super) fn access_kind(&self) -> Option<&AccessKind> {
        self.access_kind.as_ref()
    }

    /// Approvals use the ordinary call deadline, not the longer list deadline.
    pub fn options(&self) -> subc_client_rs::CallOptions {
        super::call_options()
    }

    pub fn reply(&self, body: &[u8]) -> Result<ApprovalReply, ApprovalError> {
        approval_reply(self.op, &self.ids, self.access_kind.as_ref(), body)
    }
}

pub fn secret_approve_request(envelope_b64url: &str, card_ref: &str) -> Read<ApprovalRequest> {
    require((1..=64).contains(&card_ref.len()) && card_ref.bytes().all(|b| b.is_ascii_graphic()))?;
    secret_request(
        super::Op::VaultSecretApprove,
        envelope_b64url,
        Some(card_ref),
    )
}

/// `secret.approve_batch` for a flow card: each of `envelopes` (one flow
/// statement each) as its own item, in order, with the card's id on the
/// first only, as the vault's recorded success carries it. The vault checks
/// every item, asks the computer's check once for all of them, and applies
/// all or none.
pub fn secret_batch_request(envelopes: &[String], card_ref: &str) -> Read<ApprovalRequest> {
    require(
        !envelopes.is_empty()
            && envelopes.len() <= MOST_ITEMS
            && (1..=64).contains(&card_ref.len())
            && card_ref.bytes().all(|b| b.is_ascii_graphic()),
    )?;
    let mut ids = Vec::with_capacity(envelopes.len());
    let mut items = Vec::with_capacity(envelopes.len());
    for (at, envelope_b64url) in envelopes.iter().enumerate() {
        let envelope = statement_json(envelope_b64url)?;
        for item in envelope["items"].as_array().ok_or(UNREADABLE)? {
            ids.push(text(&item["request_id"])?);
        }
        let mut item = serde_json::json!({"kind": "flow", "envelope_b64url": envelope_b64url});
        if at == 0 {
            item["card_ref"] = card_ref.into();
        }
        items.push(item);
    }
    require(
        ids.len() == envelopes.len()
            && ids.iter().enumerate().all(|(i, id)| !ids[..i].contains(id)),
    )?;
    Ok(ApprovalRequest {
        op: super::Op::VaultSecretApproveBatch,
        params: serde_json::json!({ "items": items }),
        ids,
        access_kind: None,
    })
}

/// Commits deletion with the statement(s) returned by the vault's delete preview.
pub fn secret_delete_request(
    statements: &[vault_approval::Statement],
    issued_at_ms: i64,
    authority: &vault_approval::Authority,
) -> Read<ApprovalRequest> {
    let envelope = vault_approval::delete_envelope(statements, issued_at_ms, authority)?;
    secret_request(super::Op::VaultSecretDelete, &envelope, None)
}

fn secret_request(
    op: super::Op,
    envelope_b64url: &str,
    card_ref: Option<&str>,
) -> Read<ApprovalRequest> {
    let envelope = statement_json(envelope_b64url)?;
    let items = envelope["items"].as_array().ok_or(UNREADABLE)?;
    let ids = items
        .iter()
        .map(|item| text(&item["request_id"]))
        .collect::<Read<Vec<_>>>()?;
    require(
        !ids.is_empty()
            && ids.len() <= MOST_ITEMS
            && ids.iter().enumerate().all(|(i, id)| !ids[..i].contains(id)),
    )?;
    let mut params = serde_json::json!({"envelope_b64url": envelope_b64url});
    if let Some(card_ref) = card_ref {
        params["card_ref"] = card_ref.into();
    }
    Ok(ApprovalRequest {
        op,
        params,
        ids,
        access_kind: None,
    })
}

pub fn manifest_approve_request(envelope_b64url: &str) -> Read<ApprovalRequest> {
    let envelope = statement_json(envelope_b64url)?;
    Ok(ApprovalRequest {
        op: super::Op::VaultManifestApprove,
        params: serde_json::json!({"envelope_b64url": envelope_b64url}),
        ids: vec![text(&envelope["proposal_id"])?],
        access_kind: None,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApprovalOutcome {
    Granted,
    Refused { code: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovalResult {
    pub request_id: String,
    pub outcome: ApprovalOutcome,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApprovalReply {
    Secrets(Vec<ApprovalResult>),
    Manifest {
        proposal_id: String,
        manifest_sha256: String,
        version: u64,
    },
    Access,
    /// Every item of a batch was applied.
    Batch,
}

/// The raw refusal code is retained for the log, apart from the visible sentence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovalError {
    pub code: Option<String>,
    pub message: String,
    pub confirmation: Option<ConfirmationRefusal>,
}

impl ApprovalError {
    pub fn from_code(code: &str) -> Self {
        Self {
            code: Some(code.into()),
            message: match code {
                "not_found" => "The vault isn't taking approvals from this app.",
                _ => "The vault refused this approval.",
            }
            .into(),
            confirmation: None,
        }
    }

    pub fn from_call(error: &subc_client_rs::CallError) -> Self {
        match error {
            subc_client_rs::CallError::Module(refusal) => Self::from_fields(
                &refusal.code,
                refusal.detail.as_ref().unwrap_or(&Value::Null),
            ),
            other => Self {
                code: None,
                message: super::out_of_reach("The vault", other),
                confirmation: None,
            },
        }
    }

    fn from_fields(code: &str, fields: &Value) -> Self {
        let mut error = Self::from_code(code);
        error.confirmation = ConfirmationRefusal::decode(code, fields);
        if error.confirmation.is_none()
            && matches!(
                code,
                "approval_declined" | "approval_unavailable" | "secret_home_elsewhere"
            )
        {
            return Self::unreadable();
        }
        error
    }

    /// Whether the vault answered at all in a shape this app can read.
    fn is_read(&self) -> bool {
        self.code.is_some()
    }

    fn unreadable() -> Self {
        Self {
            code: None,
            message: "The vault's reply couldn't be read. Nothing was confirmed.".into(),
            confirmation: None,
        }
    }
}

/// What the vault said to one approval of the requests `ids`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SignedReply {
    /// Every request is granted.
    Granted,
    /// At least one isn't, for the reason this code names.
    Refused(String),
    /// The vault couldn't look at them now.
    Busy,
    /// Not a reply to these requests that can be read, so it settles nothing.
    Unreadable,
}

/// Reads the vault's reply to one approval of all of `ids`.
pub(crate) fn signed_reply(ids: &[String], body: &[u8]) -> SignedReply {
    match approval_reply(super::Op::VaultSecretApprove, ids, None, body) {
        Ok(ApprovalReply::Secrets(results)) => results
            .into_iter()
            .find_map(|result| match result.outcome {
                ApprovalOutcome::Granted => None,
                ApprovalOutcome::Refused { code } => Some(SignedReply::Refused(code)),
            })
            .unwrap_or(SignedReply::Granted),
        Err(_) if says_transient(body) => SignedReply::Busy,
        Err(error) if error.is_read() => SignedReply::Refused(error.code.unwrap_or_default()),
        Ok(_) | Err(_) => SignedReply::Unreadable,
    }
}

/// Whether an error reply says that trying again later can help.
fn says_transient(body: &[u8]) -> bool {
    let value: Value = serde_json::from_slice(body).unwrap_or_default();
    let reply = value.get("result").unwrap_or(&value);
    reply["error"]["class"] == "transient"
}

fn approval_reply(
    op: super::Op,
    ids: &[String],
    access_kind: Option<&AccessKind>,
    body: &[u8],
) -> Result<ApprovalReply, ApprovalError> {
    let unreadable = ApprovalError::unreadable;
    let value: Value = serde_json::from_slice(body).map_err(|_| unreadable())?;
    // An access success has its own `result` beside the request id, even
    // when the transport did not put another `result` around the reply.
    let value = if op == super::Op::VaultAccessApprove && value.get("request_id").is_some() {
        &value
    } else {
        value.get("result").unwrap_or(&value)
    };
    let error = value.get("error").unwrap_or(value);
    if let Some(code) = error
        .get("code")
        .and_then(Value::as_str)
        .filter(|code| !code.is_empty())
    {
        return Err(ApprovalError::from_fields(code, error));
    }
    let read = || -> Read<ApprovalReply> {
        match op {
            super::Op::VaultSecretApprove | super::Op::VaultSecretDelete => {
                keys(value, &["results"], &[])?;
                let rows = value["results"].as_array().ok_or(UNREADABLE)?;
                let mut results = Vec::with_capacity(rows.len());
                for row in rows {
                    let outcome = match row["outcome"].as_str() {
                        Some("granted") => {
                            keys(row, &["request_id", "outcome"], &[])?;
                            ApprovalOutcome::Granted
                        }
                        Some("refused") => {
                            keys(row, &["request_id", "outcome", "code"], &[])?;
                            ApprovalOutcome::Refused {
                                code: text(&row["code"])?,
                            }
                        }
                        _ => return Err(UNREADABLE.into()),
                    };
                    let request_id = text(&row["request_id"])?;
                    require(
                        ids.contains(&request_id)
                            && !results
                                .iter()
                                .any(|r: &ApprovalResult| r.request_id == request_id),
                    )?;
                    results.push(ApprovalResult {
                        request_id,
                        outcome,
                    });
                }
                require(results.len() == ids.len())?;
                Ok(ApprovalReply::Secrets(results))
            }
            super::Op::VaultManifestApprove => {
                keys(
                    value,
                    &["proposal_id", "manifest_sha256", "version", "status"],
                    &[],
                )?;
                let proposal_id = text(&value["proposal_id"])?;
                require(value["status"] == "approved" && ids == [proposal_id.clone()])?;
                Ok(ApprovalReply::Manifest {
                    proposal_id,
                    manifest_sha256: hex_text(&value["manifest_sha256"], 64)?,
                    version: unsigned(&value["version"])?,
                })
            }
            super::Op::VaultAccessApprove => {
                access::approved(value, ids, access_kind.ok_or(UNREADABLE)?)
            }
            super::Op::VaultSecretApproveBatch => {
                keys(value, &["applied", "status"], &[])?;
                require(
                    value["status"] == "approved"
                        && value["applied"].as_u64() == Some(ids.len() as u64),
                )?;
                Ok(ApprovalReply::Batch)
            }
            _ => Err(UNREADABLE.into()),
        }
    };
    read().map_err(|_| unreadable())
}

fn manifest_statement(encoded: &str) -> Read<ManifestStatement> {
    let value = statement_json(encoded)?;
    keys(
        &value,
        &[
            "v",
            "proposal_id",
            "agent_id",
            "app_slug",
            "repo",
            "installation_permissions",
            "manifest_version",
            "manifest_sha256",
            "prior_version",
            "prior_sha256",
            "expires_at_ms",
        ],
        &[],
    )?;
    require(value["v"] == "ck-manifest-binding-statement/v1")?;
    let prior_version = nullable(&value["prior_version"], unsigned)?;
    let prior_sha256 = nullable(&value["prior_sha256"], |v| hex_text(v, 64))?;
    let manifest_version = unsigned(&value["manifest_version"])?;
    require(
        prior_version.is_some() == prior_sha256.is_some()
            && prior_version.unwrap_or(0).checked_add(1) == Some(manifest_version),
    )?;
    Ok(ManifestStatement {
        proposal_id: text(&value["proposal_id"])?,
        agent_id: text(&value["agent_id"])?,
        app_slug: text(&value["app_slug"])?,
        repo: text(&value["repo"])?,
        installation_permissions: permissions(&value["installation_permissions"])?,
        manifest_version,
        manifest_sha256: hex_text(&value["manifest_sha256"], 64)?,
        prior_version,
        prior_sha256,
        expires_at_ms: integer(&value["expires_at_ms"])?,
    })
}

fn manifest_card(card: &Value) -> Read<VaultCard> {
    let payload = &card["manifestBinding"];
    keys(
        payload,
        &[
            "statement_b64url",
            "statement_sha256",
            "agent_id",
            "app_slug",
            "repo",
            "installation_permissions",
        ],
        &[],
    )?;
    let statement_b64url = text(&payload["statement_b64url"])?;
    let statement = manifest_statement(&statement_b64url)?;
    if statement_sha256(&statement_b64url)? != text(&payload["statement_sha256"])? {
        return Err(MISMATCH.into());
    }
    // These are only consistency checks. The UI receives the decoded facts,
    // never the independently served copies that could describe another grant.
    if text(&payload["agent_id"])? != statement.agent_id
        || text(&payload["app_slug"])? != statement.app_slug
        || text(&payload["repo"])? != statement.repo
        || {
            let mut served = permissions(&payload["installation_permissions"])?;
            let mut signed = statement.installation_permissions.clone();
            served.sort();
            signed.sort();
            served != signed
        }
        || integer(&card["expiresAtMs"])? != statement.expires_at_ms
    {
        return Err(MISMATCH.into());
    }
    Ok(VaultCard::ManifestBinding {
        statement_b64url,
        statement,
    })
}

fn secret_items(
    card: &Value,
    values: &Value,
    identity: Option<&FlowIdentity>,
) -> Read<Vec<Statement>> {
    statement_items(card, values, identity, |encoded| {
        secret_statement(encoded, identity.is_some())
    })
}

/// The card's items, each read with `decode`, and the card's deadline,
/// which must be the earliest of theirs.
fn statement_items(
    card: &Value,
    values: &Value,
    identity: Option<&FlowIdentity>,
    decode: impl Fn(&str) -> Read<SecretStatement>,
) -> Read<Vec<Statement>> {
    let values = values.as_array().ok_or(UNREADABLE)?;
    require(!values.is_empty() && values.len() <= MOST_ITEMS)?;
    let mut items: Vec<Statement> = Vec::with_capacity(values.len());
    for value in values {
        keys(value, &["request_id", "statement_b64url"], &[])?;
        let request_id = text(&value["request_id"])?;
        let statement_b64url = text(&value["statement_b64url"])?;
        let decoded = decode(&statement_b64url)?;
        if decoded.request_id != request_id
            || decoded.flow.as_ref() != identity
            || items.iter().any(|item| {
                item.request_id == request_id
                    || item.decoded.asking_member_id != decoded.asking_member_id
            })
        {
            return Err(MISMATCH.into());
        }
        items.push(Statement {
            request_id,
            sha256: statement_sha256(&statement_b64url)?,
            statement_b64url,
            decoded,
        });
    }
    if items
        .iter()
        .map(|item| item.decoded.request_expires_at_ms)
        .min()
        != Some(integer(&card["expiresAtMs"])?)
    {
        return Err(MISMATCH.into());
    }
    Ok(items)
}

/// Ordinary cards have no vault payload. A malformed vault payload stays on the
/// card as an error, rather than turning into an ordinary, grantable approval.
/// The consent reader has already removed any reply wrapper. Every field
/// here must belong to the same record as the card ID and choices.
pub fn vault_card(card: &Value) -> Option<Read<VaultCard>> {
    let secret = card.get("secretUse").is_some();
    let manifest = card.get("manifestBinding").is_some();
    let access = card.get("vaultAccess").is_some();
    let flow_secrets = card
        .get("flowInstall")
        .and_then(|f| f.get("secrets"))
        .is_some();
    let kind = card["kind"].as_str();
    if !secret
        && !manifest
        && !access
        && !flow_secrets
        && !matches!(
            kind,
            Some("secret_use" | "manifest_binding" | "vault_access")
        )
    {
        return None;
    }
    Some(
        (|| {
            require(
                usize::from(secret)
                    + usize::from(manifest)
                    + usize::from(flow_secrets)
                    + usize::from(access)
                    == 1,
            )?;
            match kind {
                // A card marked as a fleet filing is read only as one: a
                // fleet statement, or a computer, never reads as a legacy
                // card's request.
                Some("secret_use") if secret && fleet_marked(card) => fleet_card(card),
                Some("secret_use") if secret => {
                    keys(&card["secretUse"], &["items"], &[])?;
                    Ok(VaultCard::SecretUse {
                        items: secret_items(card, &card["secretUse"]["items"], None)?,
                    })
                }
                Some("flow_install") if flow_secrets => {
                    // Only the identity and secrets pair is the vault's. The rest
                    // of the install body belongs to the module that filed the
                    // card and is opaque by contract: that module may send its
                    // manifest, script, author and dry run beside the pair, and
                    // may omit the flow's name.
                    let payload = &card["flowInstall"];
                    object(payload)?;
                    let flow = flow(&payload["flow_identity"])?;
                    let items = secret_items(card, &payload["secrets"], Some(&flow))?;
                    Ok(VaultCard::FlowSecrets { flow, items })
                }
                Some("manifest_binding") if manifest => manifest_card(card),
                Some("vault_access") if access => access::card(card),
                _ => Err(UNREADABLE.into()),
            }
        })()
        .map_err(|why| {
            if kind == Some("vault_access") {
                crate::vault_access_view::UNREADABLE.into()
            } else {
                why
            }
        }),
    )
}

/// Whether `card` carries a fleet secret-use filing: its `secretUse` names
/// a computer, or one of its items' statements decodes to a JSON object
/// that is a fleet statement (version 4, local version 2, or
/// `mode: "fleet"`). Whether the card can be read doesn't matter: a marked
/// card takes no ordinary answer but its one Decline.
pub fn fleet_marked(card: &Value) -> bool {
    let Some(served) = card.get("secretUse") else {
        return false;
    };
    served.get("computer").is_some()
        || served
            .get("items")
            .and_then(Value::as_array)
            .is_some_and(|items| {
                items.iter().any(|item| {
                    item.get("statement_b64url")
                        .and_then(Value::as_str)
                        .is_some_and(names_fleet)
                })
            })
}

/// Whether the automation card `card` asks for something that holds on all
/// computers: a permission record, or a statement of such a vault. Whether it
/// can be read doesn't matter.
pub(crate) fn shared_automation(card: &Value) -> bool {
    let entries = card["flowInstall"]["secrets"].as_array();
    entries.into_iter().flatten().any(|entry| {
        entry.get("grant").is_some() || entry["statement_b64url"].as_str().is_some_and(names_fleet)
    })
}

/// Whether one of the automation card `card`'s statements names a Sign-ins &
/// keys entry, by its ID or by the provider to connect.
pub(crate) fn names_entry(card: &Value) -> bool {
    let entries = card["flowInstall"]["secrets"].as_array();
    entries.into_iter().flatten().any(|entry| {
        let statement = entry["statement_b64url"].as_str().map(statement_json);
        statement.is_some_and(|read| {
            read.is_ok_and(|statement| {
                statement.get("credential").is_some() || statement.get("connect").is_some()
            })
        })
    })
}

/// Whether one of the automation card `card`'s statements is of a vault whose
/// permissions hold on all computers.
pub(crate) fn names_shared_statement(card: &Value) -> bool {
    let entries = card["flowInstall"]["secrets"].as_array();
    let mut statements = entries.into_iter().flatten();
    statements.any(|entry| entry["statement_b64url"].as_str().is_some_and(names_fleet))
}

/// Whether a statement's encoded bytes name a fleet statement, whatever
/// else is wrong with them. Padding is tolerated here, since a reader that
/// refuses the statement must still know it for a fleet one.
fn names_fleet(encoded: &str) -> bool {
    use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
    const LENIENT: GeneralPurpose = GeneralPurpose::new(
        &base64::alphabet::URL_SAFE,
        GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
    );
    let Ok(bytes) = LENIENT.decode(encoded) else {
        return false;
    };
    let Ok(Value::Object(statement)) = serde_json::from_slice::<Value>(&bytes) else {
        return false;
    };
    matches!(
        statement.get("v").and_then(Value::as_str),
        Some(FLEET_USE | FLEET_LOCAL_USE)
    ) || statement.get("mode").and_then(Value::as_str) == Some("fleet")
}

/// A fleet card: `secretUse` holds exactly its items and the computer whose
/// vault filed it, and its one item is a fleet statement that names that
/// computer and the card's own subject. Any other shape is unreadable; a
/// statement that disagrees with the card around it is a mismatch.
fn fleet_card(card: &Value) -> Read<VaultCard> {
    let served = &card["secretUse"];
    keys(served, &["items", "computer"], &[])?;
    // The vault files one request per fleet card: several in one card,
    // fleet or not beside it, is a shape it never files.
    require(
        served["items"]
            .as_array()
            .is_some_and(|items| items.len() == 1),
    )?;
    let mut items = statement_items(card, &served["items"], None, fleet_statement)?;
    let item = items.pop().ok_or(UNREADABLE)?;
    let statement = &item.decoded;
    let computer = served_computer(&served["computer"], &statement.member_id)?;
    if !names_subject(card, statement.agent_id.as_deref()) {
        return Err(MISMATCH.into());
    }
    Ok(VaultCard::FleetSecretUse(Box::new(FleetUse {
        item,
        computer,
        records: Vec::new(),
    })))
}

/// Whether the card's subject names the statement's Fonso: the same
/// `subject.agentId` for a named one, and none at all for `agent_id: null`.
fn names_subject(card: &Value, agent: Option<&str>) -> bool {
    let subject = card
        .get("subject")
        .and_then(|subject| subject.get("agentId"));
    match agent {
        Some(agent) => subject.and_then(Value::as_str) == Some(agent),
        None => subject.is_none(),
    }
}

/// `secretUse.computer` exactly as Approvals serves it.
fn served_computer(value: &Value, issuer: &str) -> Read<ServedComputer> {
    keys(
        value,
        &["clash", "member_id", "name", "name_source", "short_id"],
        &["machine_id"],
    )?;
    if member(&value["member_id"])? != issuer {
        return Err(MISMATCH.into());
    }
    let fingerprint = issuer.strip_prefix("fed-computer:").ok_or(UNREADABLE)?;
    let machine_id = value
        .get("machine_id")
        .map(|raw| hex_text(raw, 32))
        .transpose()?;
    let short_id = text(&value["short_id"])?;
    let name = text(&value["name"])?;
    let name_source = text(&value["name_source"])?;
    // The issuing list picks the shortest unambiguous prefix. The name
    // alone cannot establish that it found a computer for this member.
    require(
        (8..=32).contains(&short_id.len())
            && fingerprint.starts_with(&short_id)
            && (machine_id.is_some() || name_source == "unknown")
            && !name.is_empty()
            && !name_source.is_empty(),
    )?;
    Ok(ServedComputer {
        machine_id,
        short_id,
        name,
        name_source,
        clash: value["clash"].as_bool().ok_or(UNREADABLE)?,
    })
}

/// A fleet statement: version 4 or local version 2, `mode: "fleet"`, no
/// asking computer, and the issuing vault as `fed-computer:` and 32
/// lower-case hex.
pub(crate) fn fleet_statement(encoded: &str) -> Read<SecretStatement> {
    let value = statement_json(encoded)?;
    require(value["mode"] == "fleet")?;
    match value["v"].as_str() {
        Some(FLEET_USE) => fleet_use_statement(&value),
        Some(FLEET_LOCAL_USE) => local_statement(&value, true),
        _ => Err(UNREADABLE.into()),
    }
}

/// A version 4 statement: an API key or a login, in the form a version 2
/// or 3 statement writes for it, offering only `once` and `session`.
fn fleet_use_statement(value: &Value) -> Read<SecretStatement> {
    keys(
        value,
        &[
            "v",
            "mode",
            "request_id",
            "agent_id",
            "member_id",
            "request_expires_at_ms",
            "secret",
            "durations",
            "use",
            "scope",
            "coverage",
        ],
        &[],
    )?;
    keys(&value["secret"], &["kind", "name", "incarnation"], &[])?;
    let secret = SecretRef {
        kind: text(&value["secret"]["kind"])?,
        name: text(&value["secret"]["name"])?,
        incarnation: hex_text(&value["secret"]["incarnation"], 32)?,
    };
    // A kind this app can't name would leave the person allowing a use it
    // can't show; the vault files only these two in version 4.
    require(matches!(
        secret.kind.as_str(),
        "agent_api_key" | "site_login"
    ))?;
    let coverage = match value["coverage"].as_str() {
        Some("agent_and_workers") => Coverage::AgentAndWorkers,
        Some("scope") => Coverage::Scope,
        _ => return Err(UNREADABLE.into()),
    };
    let durations = strings(&value["durations"])?
        .iter()
        .map(|text| {
            Duration::parse(text)
                .filter(|duration| matches!(duration, Duration::Once | Duration::Session))
                .ok_or_else(|| UNREADABLE.to_string())
        })
        .collect::<Read<Vec<_>>>()?;
    require(
        !durations.is_empty()
            && durations
                .iter()
                .enumerate()
                .all(|(i, d)| !durations[..i].contains(d)),
    )?;
    let use_ = secret_use(&value["use"], &secret.kind, StatementVersion::V4, false)?;
    Ok(SecretStatement {
        version: StatementVersion::V4,
        request_id: text(&value["request_id"])?,
        agent_id: fleet_agent(&value["agent_id"])?,
        flow: None,
        member_id: member(&value["member_id"])?,
        asking_member_id: None,
        request_expires_at_ms: safe_time(&value["request_expires_at_ms"])?,
        secret: Some(secret),
        scope: Some(scope(&value["scope"])?),
        coverage: Some(coverage),
        durations,
        use_,
        connect: None,
        credential_id: None,
    })
}

/// A fleet statement's Fonso: an id, or `null` for none. An empty id names
/// no one and is not `null`, so it can't be read.
fn fleet_agent(value: &Value) -> Read<Option<String>> {
    let agent = nullable(value, text)?;
    require(agent.as_ref().is_none_or(|agent| !agent.is_empty()))?;
    Ok(agent)
}

/// A time in a fleet statement: a whole number of milliseconds, never
/// negative and never past what every reader keeps exactly.
fn safe_time(value: &Value) -> Read<i64> {
    value
        .as_u64()
        .filter(|ms| *ms <= MOST_SAFE)
        .and_then(|ms| i64::try_from(ms).ok())
        .ok_or_else(|| UNREADABLE.into())
}

fn scope(value: &Value) -> Read<Scope> {
    keys(value, &["owner", "kind", "ref", "epoch"], &[])?;
    Ok(Scope {
        owner: text(&value["owner"])?,
        kind: text(&value["kind"])?,
        r#ref: text(&value["ref"])?,
        epoch: unsigned(&value["epoch"])?,
    })
}

fn secret_statement(encoded: &str, is_flow: bool) -> Read<SecretStatement> {
    let value = statement_json(encoded)?;
    if !is_flow && value["v"] == "ck-secret-local-use-statement/v1" {
        return local_statement(&value, false);
    }
    if is_flow && let Some(statement) = flow_entry::statement(&value) {
        return statement;
    }
    let version = match (is_flow, value["v"].as_str()) {
        (false, Some("ck-secret-use-statement/v1"))
        | (true, Some("ck-secret-flow-statement/v1")) => StatementVersion::V1,
        (false, Some("ck-secret-use-statement/v2"))
        | (true, Some("ck-secret-flow-statement/v2")) => StatementVersion::V2,
        (false, Some("ck-secret-use-statement/v3"))
        | (true, Some("ck-secret-flow-statement/v3")) => StatementVersion::V3,
        _ => return Err(UNREADABLE.into()),
    };
    let mut required = vec![
        "v",
        "request_id",
        "member_id",
        "request_expires_at_ms",
        "secret",
        "durations",
        "use",
    ];
    if is_flow {
        required.push("flow");
    } else {
        required.extend(["agent_id", "scope", "coverage"]);
    }
    if version == StatementVersion::V2 {
        required.push("asking_member_id");
    }
    keys(
        &value,
        &required,
        if version == StatementVersion::V3 {
            &["asking_member_id"]
        } else {
            &[]
        },
    )?;
    let asking_member_id = value.get("asking_member_id").map(member).transpose()?;
    keys(&value["secret"], &["kind", "name", "incarnation"], &[])?;
    let secret = SecretRef {
        kind: text(&value["secret"]["kind"])?,
        name: text(&value["secret"]["name"])?,
        incarnation: hex_text(&value["secret"]["incarnation"], 32)?,
    };
    let scope = if is_flow {
        None
    } else {
        Some({
            let scope = &value["scope"];
            keys(scope, &["owner", "kind", "ref", "epoch"], &[])?;
            Scope {
                owner: text(&scope["owner"])?,
                kind: text(&scope["kind"])?,
                r#ref: text(&scope["ref"])?,
                epoch: unsigned(&scope["epoch"])?,
            }
        })
    };
    let coverage = if is_flow {
        None
    } else {
        Some(match value["coverage"].as_str() {
            Some("agent_and_workers") => Coverage::AgentAndWorkers,
            Some("scope") => Coverage::Scope,
            _ => return Err(UNREADABLE.into()),
        })
    };
    let durations = strings(&value["durations"])?
        .iter()
        .map(|text| Duration::parse(text).ok_or_else(|| UNREADABLE.to_string()))
        .collect::<Read<Vec<_>>>()?;
    require(
        !durations.is_empty()
            && durations
                .iter()
                .enumerate()
                .all(|(i, d)| !durations[..i].contains(d))
            && if is_flow {
                durations == [Duration::Version]
            } else {
                !durations.contains(&Duration::Version)
            },
    )?;
    let use_ = secret_use(&value["use"], &secret.kind, version, is_flow)?;
    Ok(SecretStatement {
        version,
        request_id: text(&value["request_id"])?,
        agent_id: if is_flow {
            None
        } else {
            nullable(&value["agent_id"], text)?
        },
        flow: if is_flow {
            Some(flow(&value["flow"])?)
        } else {
            None
        },
        member_id: {
            let member_id = member(&value["member_id"])?;
            require(asking_member_id.as_ref() != Some(&member_id))?;
            member_id
        },
        asking_member_id,
        request_expires_at_ms: integer(&value["request_expires_at_ms"])?,
        secret: Some(secret),
        scope,
        coverage,
        durations,
        use_,
        connect: None,
        credential_id: None,
    })
}

/// A local-use statement: sudo's password or an ssh key, used by a program
/// on a computer. Decoded as strictly as any statement, its exact key set
/// depending on which of the two it is. A fleet one (local version 2) also
/// carries `mode`, never an asking computer, and offers only `once`.
fn local_statement(value: &Value, fleet: bool) -> Read<SecretStatement> {
    let use_ = text(&value["use"])?;
    let mut common = vec![
        "v",
        "request_id",
        "agent_id",
        "member_id",
        "request_expires_at_ms",
        "durations",
        "use",
        "scope",
        "coverage",
        "program",
        "command",
        "workdir",
        "target",
    ];
    if fleet {
        common.push("mode");
    }
    let asking: &[&str] = if fleet { &[] } else { &["asking_member_id"] };
    let (secret, key, purpose, expects, undoable, target) = match use_.as_str() {
        "sudo_password" => {
            let mut required = common.clone();
            required.extend(["secret", "purpose", "expects", "undoable"]);
            keys(value, &required, asking)?;
            keys(&value["secret"], &["kind", "name", "incarnation"], &[])?;
            keys(&value["target"], &["user"], &[])?;
            let purpose = text(&value["purpose"])?;
            require(!purpose.is_empty())?;
            let undoable = text(&value["undoable"])?;
            require(matches!(undoable.as_str(), "yes" | "no" | "unknown"))?;
            (
                Some(SecretRef {
                    kind: text(&value["secret"]["kind"])?,
                    name: text(&value["secret"]["name"])?,
                    incarnation: hex_text(&value["secret"]["incarnation"], 32)?,
                }),
                None,
                Some(purpose),
                Some(text(&value["expects"])?),
                Some(undoable),
                LocalTarget::Sudo {
                    user: text(&value["target"]["user"])?,
                },
            )
        }
        "ssh_sign" => {
            let mut required = common.clone();
            required.push("key");
            keys(value, &required, asking)?;
            keys(
                &value["key"],
                &["credential_id", "fingerprint", "incarnation"],
                &[],
            )?;
            keys(&value["target"], &["user", "host", "port"], &[])?;
            (
                None,
                Some(SshKey {
                    credential_id: text(&value["key"]["credential_id"])?,
                    fingerprint: ssh_fingerprint(&value["key"]["fingerprint"])?,
                    incarnation: hex_text(&value["key"]["incarnation"], 32)?,
                }),
                None,
                None,
                None,
                LocalTarget::Ssh {
                    user: text(&value["target"]["user"])?,
                    host: text(&value["target"]["host"])?,
                    port: unsigned(&value["target"]["port"])?,
                },
            )
        }
        _ => return Err(UNREADABLE.into()),
    };
    let scope = &value["scope"];
    keys(scope, &["owner", "kind", "ref", "epoch"], &[])?;
    // A program's use covers only what asked, and each program offers
    // exactly its own durations: sudo only once, an ssh key up to a day.
    // In the fleet, either program offers only one use.
    require(value["coverage"] == "scope")?;
    let offered = strings(&value["durations"])?;
    require(match use_.as_str() {
        _ if fleet => offered == ["once"],
        "sudo_password" => offered == ["once"],
        _ => offered == ["once", "hour", "session"],
    })?;
    let durations = offered
        .iter()
        .map(|text| Duration::parse(text).ok_or_else(|| UNREADABLE.to_string()))
        .collect::<Read<Vec<_>>>()?;
    let asking_member_id = value.get("asking_member_id").map(member).transpose()?;
    let member_id = member(&value["member_id"])?;
    require(asking_member_id.as_ref() != Some(&member_id))?;
    Ok(SecretStatement {
        version: if fleet {
            StatementVersion::LocalV2
        } else {
            StatementVersion::Local
        },
        request_id: text(&value["request_id"])?,
        agent_id: if fleet {
            fleet_agent(&value["agent_id"])?
        } else {
            nullable(&value["agent_id"], text)?
        },
        flow: None,
        member_id,
        asking_member_id,
        request_expires_at_ms: if fleet {
            safe_time(&value["request_expires_at_ms"])?
        } else {
            integer(&value["request_expires_at_ms"])?
        },
        secret,
        scope: Some(Scope {
            owner: text(&scope["owner"])?,
            kind: text(&scope["kind"])?,
            r#ref: text(&scope["ref"])?,
            epoch: unsigned(&scope["epoch"])?,
        }),
        coverage: Some(Coverage::Scope),
        durations,
        use_: SecretUse::Local(LocalUse {
            program: text(&value["program"])?,
            command: text(&value["command"])?,
            workdir: text(&value["workdir"])?,
            target,
            purpose,
            expects,
            undoable,
            key,
        }),
        connect: None,
        credential_id: None,
    })
}

/// An ssh key's fingerprint as the vault writes it: `SHA256:` and 43
/// unpadded base64 characters.
fn ssh_fingerprint(value: &Value) -> Read<String> {
    let text = text(value)?;
    let digest = text.strip_prefix("SHA256:").ok_or(UNREADABLE)?;
    require(
        digest.len() == 43
            && digest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/'),
    )?;
    Ok(text)
}

/// The most rules a version 3 API-key statement holds.
const MOST_RULES: usize = 8;
/// The fewest and the most origins a version 3 login statement holds.
const ORIGINS: std::ops::RangeInclusive<usize> = 2..=4;

/// Whether these are rules the vault writes in a version 3 statement. That
/// form exists for what the simple form (one host, one path prefix) can't
/// say: several hosts, or a wildcard. So by the vault's wire contract
/// ("Extended scopes"): one to eight rules; a single rule only when its
/// host is a wildcard, since one fixed host is always the simple form; a
/// host that is not empty, with a `*` only as a leading `*.` before a host;
/// a path prefix that is empty (none) or starts with `/`; and the rules in
/// bytewise order of host, then path prefix, then by the port's number, which
/// also rules out a repeat.
/// Anything else is a statement no vault wrote, and the card can only be
/// declined.
///
/// How a host's labels or a prefix's characters are spelled is not checked
/// here, except for an IP address, which must be in its one short form
/// ([`Rule::read`]). The vault checked that when the scope was stored, and the card
/// shows them as written.
fn extended_rules(rules: &[Rule]) -> bool {
    let wildcard = |host: &str| match host.strip_prefix("*.") {
        Some(rest) => (!rest.is_empty() && !rest.contains('*')).then_some(true),
        None => (!host.is_empty() && !host.contains('*')).then_some(false),
    };
    let Some(wildcards) = rules
        .iter()
        .map(|rule| wildcard(&rule.host))
        .collect::<Option<Vec<bool>>>()
    else {
        return false;
    };
    (1..=MOST_RULES).contains(&rules.len())
        && (rules.len() > 1 || wildcards[0])
        && rules
            .iter()
            .all(|rule| rule.path_prefix.is_empty() || rule.path_prefix.starts_with('/'))
        && rules
            .windows(2)
            .all(|pair| pair[0].order() < pair[1].order())
}

/// Where in a request the vault puts an API key, kept as written. It is one
/// of the five forms the vault writes: `authorization_bearer`; `header:` and
/// a header name (never one the request itself owns: `Host`, `Cookie`,
/// `Content-Length`, `Authorization`, in any case); `query:` and a parameter
/// name; `json_pointer:` and a pointer into the request's JSON body; or
/// `authorization_basic:` and the user name the key is the password of. Any
/// other text is a statement no vault wrote. The card names the place to the
/// person, so a form this app can't name is never shown as if it were known.
fn location(value: &Value) -> Read<String> {
    let text = text(value)?;
    let named = |name: &str, most: usize, allowed: &dyn Fn(u8) -> bool| {
        (1..=most).contains(&name.len()) && name.bytes().all(allowed)
    };
    let known = if text == "authorization_bearer" {
        true
    } else if let Some(name) = text.strip_prefix("header:") {
        // A header name is an HTTP token (RFC 9110).
        named(name, 64, &|b| {
            b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b)
        }) && !["host", "cookie", "content-length", "authorization"]
            .contains(&name.to_ascii_lowercase().as_str())
    } else if let Some(name) = text.strip_prefix("query:") {
        named(name, 64, &|b| {
            b.is_ascii_alphanumeric() || b"._-".contains(&b)
        })
    } else if let Some(pointer) = text.strip_prefix("json_pointer:") {
        // A JSON pointer (RFC 6901): `~` only as the escapes `~0` and `~1`.
        pointer.starts_with('/')
            && named(pointer, 256, &|b| (0x21..=0x7e).contains(&b))
            && pointer
                .split('~')
                .skip(1)
                .all(|after| after.starts_with('0') || after.starts_with('1'))
    } else if let Some(user) = text.strip_prefix("authorization_basic:") {
        named(user, 128, &|b| {
            b.is_ascii_alphanumeric() || b"._@+-".contains(&b)
        })
    } else {
        false
    };
    require(known)?;
    Ok(text)
}

/// Whether these are the request methods a flow's statement names, as the
/// vault writes them: at least one, each one to sixteen capital letters
/// (`GET`, `POST`), in bytewise order with no repeat.
fn flow_methods(methods: &[String]) -> bool {
    !methods.is_empty()
        && methods.iter().all(|method| {
            (1..=16).contains(&method.len()) && method.bytes().all(|b| b.is_ascii_uppercase())
        })
        && methods.windows(2).all(|pair| pair[0] < pair[1])
}

/// Whether these are origins the vault writes in a version 3 login
/// statement, by the same contract: two to four (one origin is the simple
/// form), each `https://` and a host, never a wildcard, in bytewise order
/// as written, and no two the same once a `:443` is dropped (the port
/// `https` has anyway).
fn extended_origins(origins: &[String]) -> bool {
    let canonical = |origin: &str| origin.strip_suffix(":443").unwrap_or(origin).to_string();
    ORIGINS.contains(&origins.len())
        && origins.iter().all(|origin| {
            origin
                .strip_prefix("https://")
                .is_some_and(|host| !host.is_empty() && !host.contains('*'))
        })
        && origins.windows(2).all(|pair| pair[0] < pair[1])
        && origins.iter().enumerate().all(|(index, origin)| {
            origins[..index]
                .iter()
                .all(|earlier| canonical(earlier) != canonical(origin))
        })
}

fn secret_use(
    value: &Value,
    kind: &str,
    version: StatementVersion,
    is_flow: bool,
) -> Read<SecretUse> {
    // Version 3 writes only the extended forms; version 4 writes whichever
    // form a version 2 or 3 statement would for the same secret, and its
    // members say which.
    let extended = match version {
        StatementVersion::V3 => true,
        StatementVersion::V4 => value.get("rules").is_some() || value.get("origins").is_some(),
        _ => false,
    };
    match kind {
        "agent_api_key" => {
            let mut required = if extended {
                vec!["rules", "location"]
            } else {
                vec!["host", "path_prefix", "location"]
            };
            if is_flow {
                required.push("methods");
            }
            let port: &[&str] = if extended { &[] } else { &["port"] };
            keys(value, &required, port)?;
            let rules = if extended {
                let rules = value["rules"]
                    .as_array()
                    .ok_or(UNREADABLE)?
                    .iter()
                    .map(|rule| {
                        keys(rule, &["host", "path_prefix"], &["port"])?;
                        Rule::read(rule).ok_or_else(|| UNREADABLE.into())
                    })
                    .collect::<Read<Vec<_>>>()?;
                require(extended_rules(&rules))?;
                rules
            } else {
                // The simple form names one fixed host. A wildcard is
                // always written in the version 3 form.
                let rule = Rule::read(value).ok_or(UNREADABLE)?;
                require(!rule.host.contains('*'))?;
                vec![rule]
            };
            let methods = if is_flow {
                strings(&value["methods"])?
            } else {
                Vec::new()
            };
            require(!is_flow || flow_methods(&methods))?;
            Ok(SecretUse::ApiKey {
                rules,
                location: location(&value["location"])?,
                methods,
            })
        }
        "site_login" => {
            let origins = if extended {
                keys(value, &["origins"], &[])?;
                let origins = strings(&value["origins"])?;
                require(extended_origins(&origins))?;
                origins
            } else {
                keys(value, &["origin"], &[])?;
                vec![text(&value["origin"])?]
            };
            require(!origins.is_empty())?;
            Ok(SecretUse::Login { origins })
        }
        // Unknown secret kinds are visible as unknown kinds. Their use remains
        // opaque so no known API-key or login claim is invented for them.
        _ => {
            object(value)?;
            Ok(SecretUse::Other(value.clone()))
        }
    }
}

#[cfg(test)]
mod tests {
    /// A local-use statement the phone would refuse is unreadable here
    /// too: an undoability the vault doesn't define, a fingerprint in
    /// another form, or durations other than sudo's and ssh's own.
    #[test]
    fn a_local_use_statement_outside_its_grammar_is_unreadable() {
        let card = |name: &str| -> serde_json::Value {
            let path = format!(
                "{}/../../fixtures/local-secret-cards-served-v1.3/{name}",
                env!("CARGO_MANIFEST_DIR")
            );
            let value: serde_json::Value =
                serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
            value["result"]["records"][0].clone()
        };
        let statement = |card: &serde_json::Value| -> serde_json::Value {
            let encoded = card["secretUse"]["items"][0]["statement_b64url"]
                .as_str()
                .unwrap();
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(encoded).unwrap()).unwrap()
        };
        let with = |card: &serde_json::Value, change: &dyn Fn(&mut serde_json::Value)| {
            let mut statement = statement(card);
            change(&mut statement);
            let bytes = serde_json::to_vec(&canonical(&statement)).unwrap();
            let mut card = card.clone();
            card["secretUse"]["items"][0]["statement_b64url"] =
                URL_SAFE_NO_PAD.encode(bytes).into();
            vault_card(&card)
        };
        let sudo = card("sudo-vault-list-pending.json");
        let ssh = card("ssh-vault-list-pending.json");
        assert!(matches!(vault_card(&sudo), Some(Ok(_))));
        assert!(matches!(vault_card(&ssh), Some(Ok(_))));
        assert!(matches!(
            with(&sudo, &|s| s["undoable"] = "maybe".into()),
            Some(Err(_))
        ));
        assert!(matches!(
            with(&sudo, &|s| s["durations"] =
                serde_json::json!(["once", "hour"])),
            Some(Err(_))
        ));
        assert!(matches!(
            with(&sudo, &|s| s["coverage"] = "agent_and_workers".into()),
            Some(Err(_))
        ));
        assert!(matches!(
            with(&ssh, &|s| s["key"]["fingerprint"] = "MD5:aa:bb".into()),
            Some(Err(_))
        ));
    }

    use super::super::{consent, vault_approval};
    use super::*;

    /// A connection receipt names just that connection, not the saved key
    /// in the same install. In the partial case the latter was refused.
    #[test]
    fn a_connection_receipt_confirms_only_the_named_item() {
        let recording: Value =
            serde_json::from_str(fixture!("connect-flow-v2.2/cases.json")).unwrap();
        let cases = recording["cases"].as_array().unwrap();
        for name in [
            "trusted-desktop-unsigned-granted",
            "paired-desktop-consent-key-granted",
            "desktop-mixed-install-partial-outcome",
        ] {
            let case = cases.iter().find(|r| r["case"] == name).unwrap();
            let calls = case["calls"].as_array().unwrap();
            let approval = calls
                .iter()
                .find(|c| c["reply"]["result"]["results"].is_array())
                .unwrap();
            let request = &approval["request"];
            let params = request.get("params").unwrap_or(request);
            let envelope = params["envelope_b64url"].as_str().unwrap();
            let expected =
                secret_request(crate::wire::Op::VaultSecretApprove, envelope, None).unwrap();
            let reply = serde_json::to_vec(&approval["reply"]).unwrap();
            let ApprovalReply::Secrets(results) = expected.reply(&reply).unwrap() else {
                panic!("{name}")
            };
            assert_eq!(results.len(), 1);
            assert_eq!(results[0].outcome, ApprovalOutcome::Granted);
            if name == "desktop-mixed-install-partial-outcome" {
                assert_eq!(calls[3]["result"]["state"], "refused");
                let saved = calls[0]["reply"]["request_id"].as_str().unwrap();
                assert_ne!(saved, results[0].request_id);
                let mut both = expected;
                both.ids.push(saved.into());
                assert!(both.reply(&reply).is_err());
            }
        }
    }
    use sha2::{Digest as _, Sha256};
    use std::path::PathBuf;

    const SETS: [(&str, &str, usize); 8] = [
        (
            "desktop-dev-cards-v1",
            "ed3252b746318af2f32833288b17c1480da7a89dac8dd1de25d978aed395fcce",
            23,
        ),
        (
            "desktop-dev-approval-vectors-v1",
            "7300ba195f672692d018d7f3c4e5a3bb3fd3e97cb11d800698fda0f4264f9e0b",
            5,
        ),
        (
            "cingulate-flow-install-secrets-v1",
            "68fd2b79c49b6c90a6ece37c22e5a26f7c0e4d8d21744f4a64e14b08ae203aac",
            15,
        ),
        (
            "cingulate-flow-install-secrets-v2",
            "173b9192c4b3fb3e48371251c0bdfa1161b714643a0b0246e3346bf7aeb4b054",
            7,
        ),
        (
            "cingulate-manifest-binding-v1",
            "be66298539e3a61a2f853bbc808f5182f0b5738f69be0b99de8aa8a1472a9539",
            19,
        ),
        (
            "cingulate-secret-statements-v3",
            "1855464dcf42d664dfa96474865318001df6ac37fdcb8118d59ee9465f47a294",
            2,
        ),
        (
            "cingulate-secret-use-approval-v1",
            "c5b31a4a95f7d70f701d2f5d04a81ac1ed5f3d216a6d877355b2fb2d6d2258c5",
            12,
        ),
        (
            "cingulate-secret-use-approval-v2",
            "9e324de3425cbc64d848dc0d6f9eada87386308fbca71e93347a39bda4245dbb",
            9,
        ),
    ];

    fn folder(set: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures")
            .join(set)
    }

    fn sample(set: &str, name: &str) -> Value {
        serde_json::from_slice(&std::fs::read(folder(set).join(name)).unwrap()).unwrap()
    }

    fn desktop_card(kind: &str) -> Value {
        sample("desktop-dev-cards-v1", &format!("{kind}-list.json"))["reply"]["result"]["records"]
            [0]
        .clone()
    }

    fn encoded(value: &Value) -> String {
        URL_SAFE_NO_PAD.encode(serde_json::to_vec(&canonical(value)).unwrap())
    }

    fn change_secret(card: &mut Value, change: impl FnOnce(&mut Value)) {
        let item = &mut card["secretUse"]["items"][0];
        let mut value = statement_json(item["statement_b64url"].as_str().unwrap()).unwrap();
        change(&mut value);
        item["statement_b64url"] = encoded(&value).into();
    }

    /// A pinned set is its producer's bytes: its `SHA256SUMS` has the
    /// sha256 `digest` (the one the set's README here records), lists
    /// `count` files, and every listed file matches its line.
    fn assert_pinned(set: &str, digest: &str, count: usize) {
        let manifest = std::fs::read(folder(set).join("SHA256SUMS")).unwrap();
        assert_eq!(format!("{:x}", Sha256::digest(&manifest)), digest, "{set}");
        let manifest = String::from_utf8(manifest).unwrap();
        assert_eq!(manifest.lines().count(), count, "{set}");
        for line in manifest.lines() {
            let (expected, name) = line.split_once("  ").unwrap();
            let bytes = std::fs::read(folder(set).join(name)).unwrap();
            assert_eq!(
                format!("{:x}", Sha256::digest(bytes)),
                expected,
                "{set}/{name}"
            );
        }
    }

    #[test]
    fn vault_fixture_bytes_match_all_tagged_checksums() {
        for (set, digest, count) in SETS {
            assert_pinned(set, digest, count);
        }
    }

    fn visit_cards<'a>(value: &'a Value, cards: &mut Vec<&'a Value>) {
        if value.get("elicitationId").is_some() && value.get("options").is_some() {
            cards.push(value);
            return;
        }
        match value {
            Value::Object(map) => {
                for value in map.values() {
                    visit_cards(value, cards);
                }
            }
            Value::Array(items) => {
                for value in items {
                    visit_cards(value, cards);
                }
            }
            _ => {}
        }
    }

    /// The envelope this app builds for `card` at the time and for the
    /// duration of the recorded `envelope`, naming the fingerprint that one
    /// names ([`vault_approval::naming`]).
    fn envelope_from_card(card: &VaultCard, envelope: &Value) -> String {
        let issued = envelope["issued_at_ms"].as_i64().unwrap();
        let confirm = vault_approval::Authority::Confirm(vault_approval::CONFIRMING.into());
        let ours = match card {
            VaultCard::SecretUse { items } | VaultCard::FlowSecrets { items, .. } => {
                let statements: Vec<_> = items
                    .iter()
                    .map(|item| vault_approval::Statement {
                        request_id: item.decoded.request_id.clone(),
                        statement_b64url: item.statement_b64url.clone(),
                    })
                    .collect();
                let duration = Duration::parse(envelope["duration"].as_str().unwrap()).unwrap();
                assert!(
                    items
                        .iter()
                        .all(|item| item.decoded.durations.contains(&duration))
                );
                vault_approval::use_envelope(&statements, duration, issued, &confirm).unwrap()
            }
            VaultCard::ManifestBinding {
                statement_b64url,
                statement,
            } => vault_approval::binding_envelope(
                &statement.proposal_id,
                statement_b64url,
                issued,
                &confirm,
            )
            .unwrap(),
            VaultCard::Access(access) => vault_approval::access_envelope(
                &access.request_id,
                &access.statement_b64url,
                issued,
                &confirm,
            )
            .unwrap(),
            VaultCard::FleetSecretUse(_) => panic!("no Cingulate sample is a fleet card"),
        };
        vault_approval::naming(&ours, envelope["device_fingerprint"].as_str().unwrap())
    }

    #[test]
    fn vault_every_served_cingulate_card_decodes_as_documented() {
        for (set, _, _) in SETS {
            if set == "desktop-dev-approval-vectors-v1" || set == "cingulate-secret-statements-v3" {
                continue;
            }
            let manifest = std::fs::read_to_string(folder(set).join("SHA256SUMS")).unwrap();
            let mut count = 0;
            for line in manifest.lines() {
                let (_, name) = line.split_once("  ").unwrap();
                if !name.ends_with(".json") {
                    continue;
                }
                let sample = sample(set, name);
                let mut cards = Vec::new();
                visit_cards(&sample, &mut cards);
                for value in cards {
                    count += 1;
                    let card = consent::card(value).unwrap();
                    let payload = card
                        .vault
                        .as_ref()
                        .unwrap_or_else(|| panic!("{set}/{name}: missing payload"));
                    if name == "phone-refuse-mismatch.json" {
                        assert!(payload.is_err(), "{set}/{name}");
                        assert!(!card.can_grant());
                    } else {
                        let payload = payload
                            .as_ref()
                            .unwrap_or_else(|error| panic!("{set}/{name}: {error}"));
                        assert!(card.can_grant(), "{set}/{name}");
                        if let Some(encoded) = sample
                            .pointer("/params/envelope_b64url")
                            .and_then(Value::as_str)
                        {
                            let envelope = statement_json(encoded).unwrap();
                            if set == "desktop-dev-cards-v1" {
                                assert_eq!(
                                    envelope_from_card(payload, &envelope),
                                    encoded,
                                    "{set}/{name}"
                                );
                            } else {
                                assert_envelope_digests(payload, &envelope);
                            }
                        }
                    }
                }
            }
            assert!(count > 0, "{set}: no cards were tested");
        }
    }

    fn assert_envelope_digests(card: &VaultCard, envelope: &Value) {
        match card {
            VaultCard::Access(access) => {
                assert_eq!(envelope["request_id"], access.request_id);
                assert_eq!(
                    envelope["statement_sha256"],
                    statement_sha256(&access.statement_b64url).unwrap()
                );
            }
            VaultCard::ManifestBinding {
                statement_b64url,
                statement,
            } => {
                assert_eq!(envelope["proposal_id"], statement.proposal_id);
                assert_eq!(
                    envelope["statement_sha256"],
                    statement_sha256(statement_b64url).unwrap()
                );
            }
            VaultCard::SecretUse { items } | VaultCard::FlowSecrets { items, .. } => {
                for item in envelope["items"].as_array().unwrap() {
                    let statement = items
                        .iter()
                        .find(|statement| item["request_id"] == statement.request_id)
                        .unwrap();
                    assert_eq!(item["statement_sha256"], statement.sha256);
                    assert_eq!(
                        statement.sha256,
                        statement_sha256(&statement.statement_b64url).unwrap()
                    );
                }
            }
            VaultCard::FleetSecretUse(_) => panic!("no Cingulate sample is a fleet card"),
        }
    }

    #[test]
    fn vault_manifest_digest_is_required() {
        let mut card = desktop_card("manifest-binding");
        card["manifestBinding"]["statement_sha256"] = "0".repeat(64).into();
        assert!(
            vault_card(&card).unwrap().is_err(),
            "a different digest must block approval"
        );
    }

    #[test]
    fn vault_manifest_served_facts_must_match() {
        let mut card = desktop_card("manifest-binding");
        card["manifestBinding"]["repo"] = "someone/else".into();
        assert!(
            vault_card(&card).unwrap().is_err(),
            "a different repository must block approval"
        );
    }

    #[test]
    fn vault_manifest_checks_every_served_fact_and_exact_expiry() {
        for change in [
            (|v: &mut Value| v["manifestBinding"]["agent_id"] = "someone else".into())
                as fn(&mut Value),
            |v| v["manifestBinding"]["app_slug"] = "another-bot".into(),
            |v| v["manifestBinding"]["installation_permissions"]["contents"] = "admin".into(),
            |v| v["expiresAtMs"] = 1794441700124_i64.into(),
            |v| v["expiresAtMs"] = 1794441700122_i64.into(),
        ] {
            let mut card = desktop_card("manifest-binding");
            change(&mut card);
            assert!(vault_card(&card).unwrap().is_err());
        }
        let mut card = desktop_card("manifest-binding");
        let mut statement = statement_json(
            card["manifestBinding"]["statement_b64url"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        statement["prior_version"] = Value::Null;
        statement["prior_sha256"] = Value::Null;
        statement["manifest_version"] = 1.into();
        let text = encoded(&statement);
        card["manifestBinding"]["statement_sha256"] = statement_sha256(&text).unwrap().into();
        card["manifestBinding"]["statement_b64url"] = text.into();
        let VaultCard::ManifestBinding { statement, .. } = vault_card(&card).unwrap().unwrap()
        else {
            panic!("manifest card")
        };
        assert_eq!(statement.prior_version, None);
        assert_eq!(statement.prior_sha256, None);
    }

    #[test]
    fn vault_unreadable_card_cannot_grant() {
        let mut value = desktop_card("manifest-binding");
        value["manifestBinding"]["statement_b64url"] = "not a statement".into();
        let card = consent::card(&value).unwrap();
        assert!(matches!(card.vault, Some(Err(_))));
        assert!(
            !card.can_grant(),
            "unreadable vault requests must not grant"
        );
        assert!(consent::AnswerRequest::new(&card, "allow", vec![]).is_err());
        assert!(consent::AnswerRequest::new(&card, "decline", vec![]).is_ok());
    }

    #[test]
    fn vault_phone_refuses_the_pinned_manifest_mismatch() {
        let value = sample(
            "cingulate-manifest-binding-v1",
            "phone-refuse-mismatch.json",
        );
        let card = &value["reply"]["result"];
        assert!(vault_card(card).unwrap().is_err());
        assert!(!consent::card(card).unwrap().can_grant());
    }

    #[test]
    fn vault_v1_single_host_becomes_one_rule() {
        let VaultCard::SecretUse { items } =
            vault_card(&desktop_card("secret-use")).unwrap().unwrap()
        else {
            panic!("secret card")
        };
        assert_eq!(items[0].decoded.version, StatementVersion::V1);
        assert_eq!(items[0].decoded.coverage, Some(Coverage::Scope));
        assert_eq!(
            items[0].decoded.use_,
            SecretUse::ApiKey {
                rules: vec![Rule::of("x.test", "/repos/a")],
                location: "header:X-Api-Key".into(),
                methods: vec![],
            }
        );
    }

    #[test]
    fn vault_statements_reject_unknown_keys_versions_durations_and_coverage() {
        for (name, change) in [
            (
                "unknown version",
                (|v: &mut Value| v["v"] = "ck-secret-use-statement/v4".into()) as fn(&mut Value),
            ),
            ("extra key", |v| v["extra"] = true.into()),
            ("extra secret key", |v| v["secret"]["extra"] = true.into()),
            ("extra scope key", |v| v["scope"]["extra"] = true.into()),
            ("extra use key", |v| v["use"]["extra"] = true.into()),
            ("unknown duration", |v| {
                v["durations"] = serde_json::json!(["forever"])
            }),
            ("unknown coverage", |v| v["coverage"] = "all".into()),
            ("wrong deadline type", |v| {
                v["request_expires_at_ms"] = "1700000600000".into()
            }),
            ("missing scope", |v| {
                v.as_object_mut().unwrap().shift_remove("scope");
            }),
            ("flow duration for agent", |v| {
                v["durations"] = serde_json::json!(["version"])
            }),
            ("invalid paired computer", |v| {
                v["v"] = "ck-secret-use-statement/v2".into();
                v["asking_member_id"] = "fed-computer:ABC".into();
            }),
        ] {
            let mut card = desktop_card("secret-use");
            change_secret(&mut card, change);
            assert!(vault_card(&card).unwrap().is_err(), "{name}");
        }
    }

    #[test]
    fn vault_card_and_items_must_describe_the_same_request() {
        for expiry in [1700000599999_i64, 1700000600001] {
            let mut card = desktop_card("secret-use");
            card["expiresAtMs"] = expiry.into();
            assert!(vault_card(&card).unwrap().is_err());
        }
        let mut card = desktop_card("secret-use");
        card["secretUse"]["items"][0]["request_id"] = "another-request".into();
        assert!(vault_card(&card).unwrap().is_err());
        let mut card = desktop_card("secret-use");
        let duplicate = card["secretUse"]["items"][0].clone();
        card["secretUse"]["items"]
            .as_array_mut()
            .unwrap()
            .push(duplicate);
        assert!(vault_card(&card).unwrap().is_err());
        card["secretUse"]["items"] = serde_json::json!([]);
        assert!(vault_card(&card).unwrap().is_err());
        let mut ordinary = desktop_card("flow-install");
        ordinary["flowInstall"]
            .as_object_mut()
            .unwrap()
            .shift_remove("secrets");
        assert!(vault_card(&ordinary).is_none());
        assert!(consent::card(&ordinary).unwrap().can_grant());
        ordinary["flowInstall"]["secrets"] = Value::Null;
        assert!(vault_card(&ordinary).unwrap().is_err());
    }

    /// Basal files flow and package cards itself. Its samples are the
    /// requests it sends to Cingulate, and Cingulate serves a request's
    /// `flow_install` unchanged as the card's `flowInstall`. So the install
    /// body basal builds must read here as it will when served: the vault's
    /// pair where the flow needs secrets, and no vault card where it needs
    /// none, whoever the body names as its author.
    #[test]
    fn basals_install_bodies_read_as_the_vaults_pair_or_as_no_vault_card() {
        let set = "basal-flow-install-cards-v1.6";
        assert_pinned(
            set,
            "0d282ed53ebfc05c1ada76b53e22b7ea53913c9822229b5290bdd8830a43a4e4",
            7,
        );
        let body = |name: &str| sample(set, name)["params"]["flow_install"].clone();

        let secrets = body("flow-secrets.json");
        let deadlines: Vec<i64> = secrets["secrets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| {
                statement_json(item["statement_b64url"].as_str().unwrap()).unwrap()
                    ["request_expires_at_ms"]
                    .as_i64()
                    .unwrap()
            })
            .collect();
        // A served card's expiry stands in here: this reader takes a vault
        // card only when it expires with its earliest statement.
        let card = serde_json::json!({
            "kind": "flow_install",
            "expiresAtMs": deadlines.iter().min().unwrap(),
            "flowInstall": secrets,
        });
        let read = vault_card(&card).expect("a vault card").expect("readable");
        let VaultCard::FlowSecrets { flow, items } = read else {
            panic!("not a flow's secrets: {read:?}");
        };
        assert_eq!((flow.flow_id.as_str(), flow.version), ("sample-vault", 1));
        assert_eq!(items.len(), 2);
        assert!(
            items
                .iter()
                // One fixed host each, so the simple form; version 1
                // because basal asks the vault of the computer the flow
                // is on, so no other computer is named as asking.
                .all(|item| item.decoded.version == StatementVersion::V1
                    && item.decoded.asking_member_id.is_none()
                    && item.decoded.flow.as_ref() == Some(&flow))
        );

        // The author is an agent with a scope, an agent with only an id (a
        // card filed again after the move), or the person. None of them is
        // the vault's business, and none makes a vault card.
        for name in [
            "agent-new.json",
            "agent-update-v2.json",
            "switch-refile-agent.json",
            "operator-install.json",
            "max-explanation.json",
        ] {
            let body = body(name);
            assert!(body["author"].is_object(), "{name} names no author");
            let card = serde_json::json!({"kind": "flow_install", "flowInstall": body});
            assert!(vault_card(&card).is_none(), "{name} read as a vault card");
        }
        let refiled = body("switch-refile-agent.json");
        assert_eq!(refiled["author"]["kind"], "agent");
        assert!(refiled["author"].get("ref").is_none());
        // A package card has no install body at all.
        assert!(body("package-register.json").is_null());
    }

    /// Basal's two install requests for a flow whose manifest caps what one
    /// run may spend on models. The cap is a fact row and a number in the
    /// install body. Cingulate serves a request's facts and its install body
    /// unchanged, so both are put here on a card it served for another
    /// flow: that card must still read whole, show the fact as written, and
    /// not be taken for a vault card because of a member this app doesn't
    /// use.
    #[test]
    fn basals_model_spend_cap_reads_as_a_fact_on_an_ordinary_install_card() {
        let set = "basal-flow-install-cards-v1.7";
        assert_pinned(
            set,
            "d07b7feb0809ab5e65a7897a807037eff32f4e523747d5337442ad0e03953c6e",
            2,
        );
        let served = sample(
            "basal-flow-install-cards-served-v1.2",
            "desktop-list-pending.json",
        );
        let host = served["result"]["records"]
            .as_array()
            .unwrap()
            .iter()
            .find(|record| record["flowInstall"]["author"]["operator"] == true)
            .expect("a served card for a flow the person installs")
            .clone();
        for name in ["model-spend.json", "model-spend-with-presence.json"] {
            let request = sample(set, name)["params"].clone();
            assert_eq!(
                request["flow_install"]["model_cost_nanousd"], 50_000_000,
                "{name}"
            );
            let mut card = host.clone();
            card["facts"] = request["facts"].clone();
            card["flowInstall"] = request["flow_install"].clone();
            assert!(vault_card(&card).is_none(), "{name} read as a vault card");
            let read = consent::card(&card).unwrap();
            assert!(read.can_grant(), "{name}");
            assert!(
                read.facts
                    .contains(&("Model spend".into(), "up to $0.05 per run".into())),
                "{name}: {:?}",
                read.facts
            );
        }
    }

    #[test]
    fn basals_builtin_grant_fixtures_are_pinned() {
        assert_pinned(
            "basal-flow-install-cards-v1.8",
            "78d32ea683fef39f2e6042d61add93b5f4ce22e12785128dab06776fb620cf51",
            7,
        );
    }

    /// Cingulate's served form of basal's seven cards, as this app's own
    /// list call gets them. Every card reads whole with the app's reader:
    /// who asks, what it acts on, the author's words, what a new install can
    /// do or what an update changes, and, for the flow with secrets, the
    /// vault's pair on a card that can be allowed.
    #[test]
    fn basals_served_cards_read_whole_from_this_apps_list() {
        let set = "basal-flow-install-cards-served-v1.2";
        assert_pinned(
            set,
            "32acd8145416b03d84867c1ca00cb8417c1f782cd2ff9d783b50c8a61261c3f4",
            24,
        );
        let page = sample(set, "desktop-list-pending.json");
        let cards: Vec<consent::Card> = page["result"]["records"]
            .as_array()
            .unwrap()
            .iter()
            .map(|record| consent::card(record).unwrap())
            .collect();
        let ids: Vec<&str> = cards.iter().map(|card| card.id.as_str()).collect();
        assert_eq!(
            ids,
            ["el_1", "el_2", "el_3", "el_4", "el_5", "el_6", "el_7"]
        );

        for card in &cards {
            // Basal files on its own connection, so a card names the module,
            // by its plain name, as who asks and has no agent attached: the
            // app lists it with the cards that are from no one agent. The
            // agent that wrote the flow is one of the card's facts.
            assert_eq!(
                (card.requester.as_str(), card.agent.as_deref()),
                (crate::module_names::BASAL, None),
                "{}",
                card.id
            );
            assert_eq!(card.state, "pending");
            assert_eq!(card.explanation.as_ref().unwrap().label, "What it does");
            let effects: Vec<&str> = card.options.iter().map(|o| o.effect.as_str()).collect();
            assert_eq!(effects, ["grant", "decline"], "{}", card.id);
            // Silence declines.
            assert_eq!(card.default.as_deref(), Some(card.options[1].id.as_str()));
            assert!(card.can_grant(), "{}", card.id);
        }
        let by = |id: &str| cards.iter().find(|card| card.id == id).unwrap();
        let fact = |card: &consent::Card, label: &str| {
            card.facts
                .iter()
                .find(|(name, _)| name == label)
                .map(|(_, value)| value.clone())
        };

        let new = by("el_1");
        assert_eq!(
            (new.kind.as_str(), new.title.as_str(), new.prompt.as_str()),
            ("flow_install", "New flow", "Install sample queue?")
        );
        assert_eq!(new.target.as_deref(), Some("sample-queue v1"));
        assert_eq!(new.capabilities.len(), 4);
        assert_eq!(
            new.capabilities[0],
            ("Runs".to_string(), "Every hour".to_string())
        );
        assert!(new.comparison.is_none() && new.changes.is_none() && new.vault.is_none());
        // A card without secrets is served with no expiry.
        assert_eq!(new.expires_at, None);
        // The agent that wrote the flow is named, not given by its id.
        assert_eq!(
            fact(new, "Author").as_deref(),
            Some("Sample Agent (verified)")
        );

        let update = by("el_2");
        assert_eq!(update.title, "Flow update");
        let comparison = update.comparison.as_ref().unwrap();
        assert_eq!(comparison.against, "version 1, which you approved");
        assert_eq!(comparison.rows.len(), 2);
        assert_eq!(comparison.rows[0].label, "Runs");
        assert_eq!(
            comparison.rows[0].change,
            consent::Change::Changed {
                before: Some("Every hour".into()),
                after: "Every 30 minutes".into(),
            }
        );
        assert_eq!(update.changes.as_ref().unwrap().label, "What changed");
        assert!(update.capabilities.is_empty());

        let secrets = by("el_3");
        let Some(Ok(VaultCard::FlowSecrets { flow, items })) = &secrets.vault else {
            panic!("not a flow's secrets: {:?}", secrets.vault);
        };
        assert_eq!(flow.flow_id, "sample-vault");
        assert_eq!(items.len(), 2);
        // Basal asks the vault of the computer the flow runs on, so both
        // statements are the simple form with no other computer asking.
        assert!(items.iter().all(|item| {
            item.decoded.version == StatementVersion::V1 && item.decoded.asking_member_id.is_none()
        }));
        // Basal files this card with no expiry of its own, and Cingulate
        // serves it expiring with its earliest statement, which is what
        // this reader requires of a vault card.
        assert_eq!(secrets.expires_at, Some(1_777_593_660_000));
        assert_eq!(
            secrets.expires_at,
            items
                .iter()
                .map(|item| item.decoded.request_expires_at_ms)
                .min()
        );

        // The longest explanation basal accepts arrives whole.
        let long = &by("el_4").explanation.as_ref().unwrap().text;
        assert_eq!((long.chars().count(), long.len()), (1500, 6000));

        // A flow the person installs themselves names them as "You".
        assert_eq!(fact(by("el_5"), "Author").as_deref(), Some("You"));
        // A template is titled as one, and its schedule, which each agent
        // sets when it uses the template, is worded and not shown as the
        // manifest's placeholder.
        let package = by("el_6");
        assert_eq!(
            (
                package.kind.as_str(),
                package.title.as_str(),
                package.target.as_deref()
            ),
            ("package", "New template", Some("sample-template v1"))
        );
        assert_eq!(
            package.capabilities[0],
            (
                "Runs".to_string(),
                "on an interval each agent sets".to_string()
            )
        );
        assert!(package.vault.is_none());
        // The dry run's token counts, always zero, are on no card.
        for card in &cards {
            assert!(fact(card, "Dry run tokens").is_none(), "{}", card.id);
        }
        assert_eq!(
            fact(by("el_7"), "Author").as_deref(),
            Some("Sample Agent (verified)")
        );

        // Read one at a time, a card is the same as its row on the page.
        for (name, id) in [
            ("agent-new", "el_1"),
            ("agent-update-v2", "el_2"),
            ("max-explanation", "el_4"),
            ("operator-install", "el_5"),
            ("package-register", "el_6"),
            ("switch-refile-agent", "el_7"),
        ] {
            let one = consent::card(&sample(set, &format!("{name}-desktop-get.json"))).unwrap();
            assert_eq!(&one, by(id), "{name}");
        }
        // A release build's local connection is not shown the card with
        // secrets; the sample records that answer.
        assert_eq!(
            sample(set, "flow-secrets-desktop-get-refusal.json")["error"]["code"],
            "elicitation_not_found"
        );
    }

    /// The module filing a flow install may put its own install fields
    /// beside the vault's identity and secrets, and leave out a flow name or
    /// manifest object, as real cards do; the card still reads, from the pair
    /// alone.
    #[test]
    fn a_flow_install_reads_from_its_secrets_whatever_else_its_body_holds() {
        let mut card = desktop_card("flow-install");
        let asked = card["flowInstall"]["secrets"].as_array().unwrap().len();
        let body = card["flowInstall"].as_object_mut().unwrap();
        body.shift_remove("flow");
        body.shift_remove("manifest");
        for (key, value) in [
            (
                "author",
                serde_json::json!({"scope": "81d7ce1bc58777e357ac7d55e3f4d34a"}),
            ),
            ("flow_id", serde_json::json!("daily-fetch")),
            ("manifest_json", serde_json::json!("{\"format\": 1}")),
            ("script", serde_json::json!("// the flow")),
            (
                "dry_run_summary",
                serde_json::json!({"mode": "capture", "runs": []}),
            ),
            ("token_usage", serde_json::json!({"output": 0})),
            ("placement", Value::Null),
            ("warnings", serde_json::json!([])),
        ] {
            body.insert(key.into(), value);
        }
        let read = vault_card(&card).expect("a vault card").expect("readable");
        assert!(matches!(read, VaultCard::FlowSecrets { ref items, .. } if items.len() == asked));
        // The pair itself stays strict.
        card["flowInstall"]
            .as_object_mut()
            .unwrap()
            .shift_remove("flow_identity");
        assert!(vault_card(&card).unwrap().is_err());
    }

    #[test]
    fn vault_batch_expiry_is_the_earliest_signed_deadline() {
        let mut card = desktop_card("secret-use");
        let mut second = card["secretUse"]["items"][0].clone();
        let mut value = statement_json(second["statement_b64url"].as_str().unwrap()).unwrap();
        value["request_id"] = "another-request".into();
        value["request_expires_at_ms"] = 1700000600100_i64.into();
        second["request_id"] = value["request_id"].clone();
        second["statement_b64url"] = encoded(&value).into();
        card["secretUse"]["items"]
            .as_array_mut()
            .unwrap()
            .push(second);
        assert!(vault_card(&card).unwrap().is_ok());
        card["expiresAtMs"] = 1700000600100_i64.into();
        assert!(vault_card(&card).unwrap().is_err());
    }

    fn card_for_statement(value: &Value, encoded: &str, is_flow: bool) -> Value {
        let item =
            serde_json::json!({"request_id": value["request_id"], "statement_b64url": encoded});
        if is_flow {
            serde_json::json!({
                "kind": "flow_install", "expiresAtMs": value["request_expires_at_ms"],
                "flowInstall": {"flow": value["flow"]["flow_id"], "flow_identity": value["flow"], "manifest": {}, "secrets": [item]}
            })
        } else {
            serde_json::json!({"kind": "secret_use", "expiresAtMs": value["request_expires_at_ms"], "secretUse": {"items": [item]}})
        }
    }

    #[test]
    fn vault_v3_statements_preserve_signed_rules_origins_and_asking_computers() {
        for (name, is_flow) in [
            ("secret-approval-v3.json", false),
            ("secret-flow-approval-v3.json", true),
        ] {
            let sample = sample("cingulate-secret-statements-v3", name);
            let mut approvals = 0;
            let mut refusals = 0;
            for case in sample["cases"].as_array().unwrap() {
                let Some(value) = case.get("statement") else {
                    assert_eq!(case["expect"]["code"], "invalid_params");
                    continue;
                };
                let bytes = hex::decode(case["statement_jcs_hex"].as_str().unwrap()).unwrap();
                let encoded = URL_SAFE_NO_PAD.encode(&bytes);
                assert_eq!(statement_json(&encoded).unwrap(), *value);
                assert_eq!(
                    statement_sha256(&encoded).unwrap(),
                    case["statement_sha256"]
                );
                let decoded = secret_statement(&encoded, is_flow).unwrap();
                assert_eq!(decoded.version, StatementVersion::V3);
                assert_eq!(
                    decoded.asking_member_id.as_deref(),
                    value.get("asking_member_id").and_then(Value::as_str)
                );
                match &decoded.use_ {
                    SecretUse::ApiKey {
                        rules,
                        location,
                        methods,
                    } => {
                        let expected: Vec<_> = value["use"]["rules"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|rule| Rule::read(rule).unwrap())
                            .collect();
                        assert_eq!(*rules, expected);
                        assert_eq!(*location, value["use"]["location"]);
                        if is_flow {
                            assert_eq!(serde_json::json!(methods), value["use"]["methods"]);
                        }
                    }
                    SecretUse::Login { origins } => {
                        assert_eq!(serde_json::json!(origins), value["use"]["origins"])
                    }
                    other => panic!("unexpected use {other:?}"),
                }
                let card = card_for_statement(value, &encoded, is_flow);
                assert!(vault_card(&card).unwrap().is_ok(), "{}", case["case"]);
                if case["expect"]["status"] == "approval_required" {
                    approvals += 1;
                } else {
                    // The decoder can't compare the asker with the vault's own
                    // record of the pending request, so the vault decides
                    // whether they match and refuses the approval when not.
                    assert_eq!(case["expect"]["code"], "approval_invalid");
                    assert_eq!(
                        ApprovalError::from_code("approval_invalid").message,
                        "The vault refused this approval."
                    );
                    refusals += 1;
                }
            }
            assert_eq!(approvals, 8);
            assert_eq!(refusals, 3);
        }
    }

    /// The version 3 form is the vault's way to say several hosts, or a
    /// wildcard. Its bounds are the vault's own. A statement outside them is
    /// one no vault wrote, and is unreadable here as it is on the phone.
    #[test]
    fn a_v3_use_outside_the_vaults_bounds_is_unreadable() {
        let sample = sample("cingulate-secret-statements-v3", "secret-approval-v3.json");
        let statements: Vec<&Value> = sample["cases"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|case| case.get("statement"))
            .collect();
        let with_rules = *statements
            .iter()
            .find(|s| s["use"]["rules"].as_array().is_some_and(|r| r.len() == 8))
            .unwrap();
        let with_origins = *statements
            .iter()
            .find(|s| s["use"]["origins"].is_array())
            .unwrap();
        let reads = |base: &Value, member: &str, list: Value| {
            let mut value = base.clone();
            value["use"][member] = list;
            secret_statement(&encoded(&value), false).is_ok()
        };

        let rule =
            |host: &str, prefix: &str| serde_json::json!({"host": host, "path_prefix": prefix});
        let rules = |list: Vec<Value>| reads(with_rules, "rules", Value::Array(list));
        assert!(rules(
            with_rules["use"]["rules"].as_array().unwrap().clone()
        ));
        // One fixed host is always the simple form. One wildcard is this one.
        assert!(!rules(vec![rule("api.x.test", "/v1")]));
        assert!(rules(vec![rule("*.x.test", "")]));
        assert!(rules(vec![rule("*.x.test", "/v1")]));
        // Fixed and wildcard hosts mix, and may overlap.
        assert!(rules(vec![rule("*.x.test", ""), rule("a.x.test", "")]));
        assert!(rules(vec![rule("a.x.test", ""), rule("a.x.test", "/v1")]));
        let nine: Vec<Value> = (0..9)
            .map(|i| rule(&format!("api{i}.x.test"), "/v1"))
            .collect();
        assert!(rules(nine[..8].to_vec()));
        assert!(!rules(nine));
        assert!(!rules(vec![]));
        // Out of order, by host and by prefix, and a repeat.
        assert!(!rules(vec![rule("b.x.test", ""), rule("a.x.test", "")]));
        assert!(!rules(vec![
            rule("a.x.test", "/v2"),
            rule("a.x.test", "/v1")
        ]));
        assert!(!rules(vec![rule("a.x.test", ""), rule("a.x.test", "")]));
        // A host is never empty, and a prefix is nothing or starts with `/`.
        assert!(!rules(vec![rule("", ""), rule("a.x.test", "")]));
        assert!(!rules(vec![rule("a.x.test", "v1"), rule("b.x.test", "")]));
        // A `*` only as a leading `*.` before a host. Each of these sorts
        // before the second rule, so only its own shape refuses it.
        for host in ["*", "*.", "a.*.b", "*a.b", "*.*.b"] {
            assert!(!rules(vec![rule(host, ""), rule("z.x.test", "")]), "{host}");
        }

        let origins = |list: &[&str]| reads(with_origins, "origins", serde_json::json!(list));
        assert!(origins(&["https://a.x.test", "https://b.x.test"]));
        assert!(origins(&[
            "https://a.x.test",
            "https://b.x.test",
            "https://c.x.test",
            "https://d.x.test"
        ]));
        assert!(origins(&["https://a.x.test:443", "https://b.x.test"]));
        // One origin is the simple form, and five are too many.
        assert!(!origins(&["https://a.x.test"]));
        assert!(!origins(&[
            "https://a.x.test",
            "https://b.x.test",
            "https://c.x.test",
            "https://d.x.test",
            "https://e.x.test"
        ]));
        assert!(!origins(&["https://b.x.test", "https://a.x.test"]));
        // The same origin twice, once with the port `https` has anyway.
        assert!(!origins(&["https://a.x.test", "https://a.x.test:443"]));
        // Never a wildcard, and never another scheme. Both sort first.
        assert!(!origins(&["https://*.x.test", "https://b.x.test"]));
        assert!(!origins(&["http://a.x.test", "https://b.x.test"]));
    }

    /// A flow's statement names the request methods the flow may use the key
    /// with, as the vault writes them: capital letters, in order, each once.
    #[test]
    fn a_flow_statements_methods_are_in_the_vaults_own_form() {
        let sample = sample(
            "cingulate-secret-statements-v3",
            "secret-flow-approval-v3.json",
        );
        let base = sample["cases"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|case| case.get("statement"))
            .find(|s| s["use"]["methods"].is_array())
            .unwrap();
        let methods = |list: &[&str]| {
            let mut value = base.clone();
            value["use"]["methods"] = serde_json::json!(list);
            secret_statement(&encoded(&value), true).is_ok()
        };
        assert!(methods(&["GET"]));
        assert!(methods(&["DELETE", "GET", "POST"]));
        // None, out of order, a repeat.
        assert!(!methods(&[]));
        assert!(!methods(&["POST", "GET"]));
        assert!(!methods(&["GET", "GET"]));
        // Capital letters only, and sixteen at most.
        assert!(!methods(&["get"]));
        assert!(!methods(&["GET "]));
        assert!(!methods(&["M-SEARCH"]));
        assert!(methods(&["ABCDEFGHIJKLMNOP"]));
        assert!(!methods(&["ABCDEFGHIJKLMNOPQ"]));
    }

    #[test]
    fn vault_phone_vectors_pin_statement_digests_and_refused_items() {
        let sample = sample(
            "cingulate-secret-use-approval-v1",
            "secret-approval-v1.json",
        );
        let mut refused = 0;
        for vector in sample["vectors"].as_array().unwrap() {
            let envelope = vector["envelope_b64url"].as_str().unwrap();
            let request = secret_approve_request(envelope, "card-1").unwrap();
            let reply = serde_json::json!({"results": vector["results"]});
            let ApprovalReply::Secrets(results) =
                request.reply(&serde_json::to_vec(&reply).unwrap()).unwrap()
            else {
                panic!("secret reply")
            };
            refused += results
                .iter()
                .filter(|result| matches!(result.outcome, ApprovalOutcome::Refused { .. }))
                .count();
            for statement in vector["statements"].as_array().unwrap() {
                let encoded = statement["statement_b64url"].as_str().unwrap();
                assert_eq!(
                    statement_sha256(encoded).unwrap(),
                    statement["statement_sha256"]
                );
                let value = statement_json(encoded).unwrap();
                if vector["case"] == "delete" {
                    assert!(secret_statement(encoded, false).is_err());
                } else {
                    let card = vault_card(&card_for_statement(&value, encoded, false))
                        .unwrap()
                        .unwrap();
                    let envelope = statement_json(envelope).unwrap();
                    let item = envelope["items"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|item| item["request_id"] == statement["request_id"]);
                    if let Some(item) = item {
                        assert_envelope_digests(&card, &serde_json::json!({"items": [item]}));
                    }
                }
            }
        }
        assert_eq!(refused, 1);
    }

    #[test]
    fn vault_v2_vectors_pin_forwarded_statements_and_closed_asking_shapes() {
        for (set, name, is_flow) in [
            (
                "cingulate-secret-use-approval-v2",
                "secret-approval-v2.json",
                false,
            ),
            (
                "cingulate-flow-install-secrets-v2",
                "secret-flow-approval-v2.json",
                true,
            ),
        ] {
            let sample = sample(set, name);
            for vector in sample["vectors"].as_array().unwrap() {
                let encoded = vector["statement_b64url"].as_str().unwrap();
                let value = statement_json(encoded).unwrap();
                assert_eq!(value, vector["statement"]);
                assert_eq!(
                    statement_sha256(encoded).unwrap(),
                    vector["statement_sha256"]
                );
                let decoded = secret_statement(encoded, is_flow).unwrap();
                assert_eq!(decoded.version, StatementVersion::V2);
                assert_eq!(
                    decoded.asking_member_id.as_deref(),
                    Some("fed-computer:11111111111111111111111111111111")
                );
                assert!(
                    vault_card(&card_for_statement(&value, encoded, is_flow))
                        .unwrap()
                        .is_ok()
                );
                for change in [
                    (|v: &mut Value| {
                        v.as_object_mut().unwrap().shift_remove("asking_member_id");
                    }) as fn(&mut Value),
                    |v| v["asking_member_id"] = Value::Null,
                    |v| {
                        v["asking_member_id"] =
                            "fed-computer:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".into()
                    },
                    |v| v["asking_member_id"] = v["member_id"].clone(),
                ] {
                    let mut changed = value.clone();
                    change(&mut changed);
                    assert!(secret_statement(&self::encoded(&changed), is_flow).is_err());
                }
                let mut changed = value.clone();
                changed["v"] = if is_flow {
                    "ck-secret-flow-statement/v1"
                } else {
                    "ck-secret-use-statement/v1"
                }
                .into();
                assert!(secret_statement(&self::encoded(&changed), is_flow).is_err());
            }
        }
    }

    #[test]
    fn vault_mixed_asking_computers_and_flow_identities_are_refused() {
        let mut card = desktop_card("secret-use");
        let mut item = card["secretUse"]["items"][0].clone();
        let mut value = statement_json(item["statement_b64url"].as_str().unwrap()).unwrap();
        value["v"] = "ck-secret-use-statement/v3".into();
        // A use the vault writes in this form, so that only the asking
        // computer can be what refuses the card.
        value["use"] = serde_json::json!({"rules": [{"host": "*.x.test", "path_prefix": ""}], "location": "authorization_basic:reader"});
        value["request_id"] = "another-request".into();
        for asker in [
            Some("fed-computer:11111111111111111111111111111111"),
            Some("fed-computer:33333333333333333333333333333333"),
        ] {
            value["asking_member_id"] = asker.unwrap().into();
            item["request_id"] = value["request_id"].clone();
            item["statement_b64url"] = encoded(&value).into();
            card["secretUse"]["items"]
                .as_array_mut()
                .unwrap()
                .truncate(1);
            card["secretUse"]["items"]
                .as_array_mut()
                .unwrap()
                .push(item.clone());
            assert!(vault_card(&card).unwrap().is_err());
        }
        let mut flow_card = desktop_card("flow-install");
        flow_card["flowInstall"]["flow_identity"]["version"] = 8.into();
        assert!(vault_card(&flow_card).unwrap().is_err());
        let mut flow_card = desktop_card("flow-install");
        let item = &mut flow_card["flowInstall"]["secrets"][0];
        let mut value = statement_json(item["statement_b64url"].as_str().unwrap()).unwrap();
        value["durations"] = serde_json::json!(["hour"]);
        item["statement_b64url"] = encoded(&value).into();
        assert!(vault_card(&flow_card).unwrap().is_err());
    }

    /// The simple form (one host, one path prefix) is for a fixed host. The
    /// vault writes a wildcard only in the version 3 form, so a `*` in the
    /// simple form's host is a statement no vault wrote.
    #[test]
    fn the_simple_form_never_names_a_wildcard_host() {
        let mut card = desktop_card("secret-use");
        let VaultCard::SecretUse { items } = vault_card(&card).unwrap().unwrap() else {
            panic!("secret card")
        };
        assert!(matches!(
            &items[0].decoded.use_,
            SecretUse::ApiKey { rules, .. } if rules.len() == 1
        ));
        assert_ne!(items[0].decoded.version, StatementVersion::V3);
        change_secret(&mut card, |v| v["use"]["host"] = "*.x.test".into());
        assert!(vault_card(&card).unwrap().is_err());
    }

    #[test]
    fn vault_signed_order_raw_locations_and_open_text_are_preserved() {
        let mut card = desktop_card("secret-use");
        change_secret(&mut card, |v| {
            v["v"] = "ck-secret-use-statement/v3".into();
            v["coverage"] = "agent_and_workers".into();
            v["scope"]["kind"] = "future-scope".into();
            v["use"] = serde_json::json!({"rules": [{"host": "a.test", "path_prefix": "/z"}, {"host": "z.test", "path_prefix": "/a"}], "location": "authorization_basic:reader"});
        });
        let VaultCard::SecretUse { items } = vault_card(&card).unwrap().unwrap() else {
            panic!("secret card")
        };
        assert_eq!(items[0].decoded.coverage, Some(Coverage::AgentAndWorkers));
        assert_eq!(
            items[0].decoded.scope.as_ref().unwrap().kind,
            "future-scope"
        );
        assert_eq!(
            items[0].decoded.use_,
            SecretUse::ApiKey {
                // As signed: ordered by host, not by prefix, and not
                // sorted again here.
                rules: vec![Rule::of("a.test", "/z"), Rule::of("z.test", "/a")],
                location: "authorization_basic:reader".into(),
                methods: vec![],
            }
        );
        for location in [
            "header:X-Token",
            "query:key",
            "json_pointer:/auth/key",
            "json_pointer:/a~1b/~0",
            "json_pointer:/",
            "authorization_bearer",
            "authorization_basic:reader",
        ] {
            change_secret(&mut card, |v| v["use"]["location"] = location.into());
            let VaultCard::SecretUse { items } = vault_card(&card).unwrap().unwrap() else {
                panic!("secret card")
            };
            assert!(
                matches!(&items[0].decoded.use_, SecretUse::ApiKey { location: actual, .. } if actual == location)
            );
        }
        // A place the vault has no form for, or a form filled wrongly, is
        // not shown as written: the statement is unreadable.
        for location in [
            "bearer",
            "json:/auth/key",
            "header:",
            "header:Cookie",
            "header:authorization",
            "header:X Token",
            "query:a=b",
            "json_pointer:auth",
            "json_pointer:/a~2",
            "json_pointer:/a b",
            "authorization_basic:",
            "authorization_basic:a:b",
        ] {
            change_secret(&mut card, |v| v["use"]["location"] = location.into());
            assert!(vault_card(&card).unwrap().is_err(), "{location}");
        }
        change_secret(&mut card, |v| {
            v["use"]["location"] = "authorization_basic:reader".into()
        });
        change_secret(&mut card, |v| {
            v["secret"]["kind"] = "future-secret".into();
            v["use"] = serde_json::json!({"opaque": "future use"});
        });
        let VaultCard::SecretUse { items } = vault_card(&card).unwrap().unwrap() else {
            panic!("secret card")
        };
        assert_eq!(
            items[0].decoded.secret.as_ref().unwrap().kind,
            "future-secret"
        );
        assert_eq!(
            items[0].decoded.use_,
            SecretUse::Other(serde_json::json!({"opaque": "future use"}))
        );
        change_secret(&mut card, |v| {
            v["secret"]["kind"] = "site_login".into();
            v["use"] = serde_json::json!({"origins": ["https://a.test", "https://z.test:443"]});
        });
        let VaultCard::SecretUse { items } = vault_card(&card).unwrap().unwrap() else {
            panic!("secret card")
        };
        assert_eq!(
            items[0].decoded.use_,
            SecretUse::Login {
                // As signed, the port kept as it was written.
                origins: vec!["https://a.test".into(), "https://z.test:443".into()]
            }
        );
    }

    #[test]
    fn vault_noncanonical_statements_and_manifest_version_jumps_are_refused() {
        let mut card = desktop_card("secret-use");
        let bytes = URL_SAFE_NO_PAD
            .decode(
                card["secretUse"]["items"][0]["statement_b64url"]
                    .as_str()
                    .unwrap(),
            )
            .unwrap();
        for bytes in [
            [b" ".as_slice(), &bytes].concat(),
            [b"{\"v\":\"different\",".as_slice(), &bytes[1..]].concat(),
        ] {
            card["secretUse"]["items"][0]["statement_b64url"] =
                URL_SAFE_NO_PAD.encode(bytes).into();
            assert!(vault_card(&card).unwrap().is_err());
        }
        let mut card = desktop_card("manifest-binding");
        let mut value = statement_json(
            card["manifestBinding"]["statement_b64url"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        value["manifest_version"] = 31.into();
        let encoded = encoded(&value);
        card["manifestBinding"]["statement_sha256"] = statement_sha256(&encoded).unwrap().into();
        card["manifestBinding"]["statement_b64url"] = encoded.into();
        assert!(vault_card(&card).unwrap().is_err());
    }

    #[test]
    fn vault_requests_and_replies_match_the_vault_samples() {
        for name in ["agent", "flow", "manifest"] {
            let sample = sample("desktop-dev-approval-vectors-v1", &format!("{name}.json"));
            let envelope = sample["request"]["params"]["envelope_b64url"]
                .as_str()
                .unwrap();
            let request = if name == "manifest" {
                manifest_approve_request(envelope).unwrap()
            } else {
                secret_approve_request(envelope, "card-1").unwrap()
            };
            let (target, _, body) = super::super::request(request.op, &request.params);
            assert_eq!(request.op.module(), "claustrum");
            assert!(
                matches!(target, subc_protocol::RouteTarget::ManagementSurface { module_id } if module_id == "claustrum")
            );
            assert_eq!(
                serde_json::from_slice::<Value>(&body).unwrap(),
                sample["request"]
            );
            assert_eq!(
                request.options().timeout,
                std::time::Duration::from_secs(20)
            );
            for reply in [
                sample["reply"].clone(),
                serde_json::json!({"result": sample["reply"]}),
            ] {
                let decoded = request.reply(&serde_json::to_vec(&reply).unwrap()).unwrap();
                if name == "manifest" {
                    assert!(matches!(
                        decoded,
                        ApprovalReply::Manifest { version: 29, .. }
                    ));
                } else {
                    let ApprovalReply::Secrets(results) = decoded else {
                        panic!("secret reply")
                    };
                    assert_eq!(results.len(), 1);
                    assert_eq!(results[0].request_id, request.ids[0]);
                    assert_eq!(results[0].outcome, ApprovalOutcome::Granted);
                }
            }
        }
    }

    #[test]
    fn vault_refused_items_and_route_errors_are_not_grants() {
        let sample = sample("desktop-dev-approval-vectors-v1", "agent.json");
        let envelope = sample["request"]["params"]["envelope_b64url"]
            .as_str()
            .unwrap();
        let request = secret_approve_request(envelope, "card-1").unwrap();
        let refused = serde_json::json!({"result": {"results": [{"request_id": request.ids[0], "outcome": "refused", "code": "request_expired"}]}});
        assert_eq!(
            request
                .reply(&serde_json::to_vec(&refused).unwrap())
                .unwrap(),
            ApprovalReply::Secrets(vec![ApprovalResult {
                request_id: request.ids[0].clone(),
                outcome: ApprovalOutcome::Refused {
                    code: "request_expired".into()
                },
            }])
        );
        let refusals = self::sample("desktop-dev-approval-vectors-v1", "refusals.json");
        for case in refusals.as_array().unwrap() {
            let result = request.reply(&serde_json::to_vec(&case["reply"]).unwrap());
            let error = result.unwrap_err();
            let reply = &case["reply"];
            let code = reply
                .pointer("/result/error/code")
                .or_else(|| reply.get("code"))
                .unwrap()
                .as_str()
                .unwrap();
            assert_eq!(error.code.as_deref(), Some(code), "{}", case["case"]);
            if code == "not_found" {
                assert_eq!(
                    error.message,
                    "The vault isn't taking approvals from this app."
                );
            } else if code == "approval_invalid" {
                assert_eq!(error.message, "The vault refused this approval.");
            }
        }
        let manifest = self::sample("desktop-dev-approval-vectors-v1", "manifest.json");
        let request = manifest_approve_request(
            manifest["request"]["params"]["envelope_b64url"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        let error = request
            .reply(br#"{"result":{"error":{"class":"permanent","code":"not_found"}}}"#)
            .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("not_found"));
    }

    #[test]
    fn vault_replies_need_exactly_one_result_for_every_item() {
        let sample = sample("desktop-dev-approval-vectors-v1", "agent.json");
        let request = secret_approve_request(
            sample["request"]["params"]["envelope_b64url"]
                .as_str()
                .unwrap(),
            "card-1",
        )
        .unwrap();
        let good = sample["reply"]["results"][0].clone();
        for results in [
            serde_json::json!([]),
            serde_json::json!([good, good]),
            serde_json::json!([{"request_id": "other", "outcome": "granted"}]),
            serde_json::json!([{"request_id": request.ids[0], "outcome": "unknown"}]),
            serde_json::json!([{"request_id": request.ids[0], "outcome": "refused"}]),
            serde_json::json!([{"request_id": request.ids[0], "outcome": "granted", "code": "refused"}]),
        ] {
            assert!(
                request
                    .reply(&serde_json::to_vec(&serde_json::json!({"results": results})).unwrap())
                    .is_err()
            );
        }
        for card_ref in [
            "".into(),
            "a".repeat(65),
            "has space".into(),
            "line\nfeed".into(),
            "é".into(),
        ] {
            assert!(
                secret_approve_request(
                    sample["request"]["params"]["envelope_b64url"]
                        .as_str()
                        .unwrap(),
                    &card_ref
                )
                .is_err()
            );
        }
        assert!(
            secret_approve_request(
                sample["request"]["params"]["envelope_b64url"]
                    .as_str()
                    .unwrap(),
                &"!".repeat(64)
            )
            .is_ok()
        );
    }
}
