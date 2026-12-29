//! Adding a key the vault doesn't sign in for: a company AI gateway's key
//! with its fixed settings (`gateway.create`), and a plain key kept under a
//! name (`apikey.create`). Both carry the key itself, so the request body is
//! built straight into memory that is erased when it is dropped. A sign-in
//! made with the person's own OAuth app (`login.start` with the app's id and
//! secret) is built the same way.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use subc_protocol::{BindIdentity, RouteTarget};
use zeroize::Zeroizing;

use super::super::connect::{Answer, Client, Described, Service};
use super::super::connectors::Scheme;
use super::super::{Op, request_route};
use super::{AccountId, Provider, ProviderMode};
use crate::wire::connect::Need;

/// Text moved out of a form field that must not outlive the request: the
/// key, or a fixed header written as `name: value`. It has no way to print,
/// copy or serialize it except into a request body.
pub struct KeyText(Zeroizing<String>);

impl KeyText {
    pub fn new(text: String) -> Self {
        Self(Zeroizing::new(text))
    }

    /// Empty once surrounding spaces are left out, as the vault reads it.
    pub fn is_blank(&self) -> bool {
        self.0.trim().is_empty()
    }

    /// Moves the text back into the form field it was typed in. The field
    /// owns it from then on, and erases it as it erases what is typed.
    pub fn into_field(mut self) -> String {
        std::mem::take(&mut *self.0)
    }

    /// The header's name and value, as [`header`] splits a row's text.
    fn header(&self) -> Option<(&str, &str)> {
        header(&self.0)
    }
}

/// A fixed header row's name and value: the text before the first colon and
/// the text after it, without surrounding spaces. None when either is empty.
pub fn header(text: &str) -> Option<(&str, &str)> {
    let (name, value) = text.split_once(':')?;
    let (name, value) = (name.trim(), value.trim());
    (!name.is_empty() && !value.is_empty()).then_some((name, value))
}

/// The settings of a gateway that aren't secret. The fixed headers' values
/// and the key travel separately, as [`KeyText`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GatewayParams<'a> {
    pub vendor: &'a str,
    pub name: &'a str,
    pub base_url: &'a str,
    pub auth_header: &'a str,
    pub scheme: Scheme,
}

pub type KeyRequest = (RouteTarget, BindIdentity, KeyBody);

/// A request body holding a key. Only the transport reads it; it erases its
/// bytes on drop. A copy is kept only so a request whose answer was lost can
/// be sent again unchanged, and that copy erases itself too.
#[derive(Clone)]
pub struct KeyBody(Zeroizing<Vec<u8>>);

impl AsRef<[u8]> for KeyBody {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

impl std::fmt::Debug for KeyBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("KeyBody([redacted])")
    }
}

/// `gateway.create`. Each header row must split into a name and a value (the
/// form checks this before a press can send); a row that doesn't is left
/// out, and a blank one stands for no header.
pub fn gateway_request(params: GatewayParams<'_>, headers: &[KeyText], key: KeyText) -> KeyRequest {
    #[derive(Serialize)]
    struct Params<'a> {
        vendor: &'a str,
        name: &'a str,
        base_url: &'a str,
        auth: Auth<'a>,
        headers: BTreeMap<&'a str, &'a str>,
        key: &'a str,
    }

    #[derive(Serialize)]
    struct Auth<'a> {
        header: &'a str,
        scheme: &'a str,
    }

    let names: Vec<String> = headers
        .iter()
        .filter_map(KeyText::header)
        .map(|(name, _)| name.to_ascii_lowercase())
        .collect();
    let header_values = headers
        .iter()
        .filter_map(KeyText::header)
        .map(|(_, value)| value);
    let auth_header = params.auth_header.trim().to_ascii_lowercase();
    encode(
        Op::VaultGatewayCreate,
        &Params {
            vendor: params.vendor,
            name: params.name.trim(),
            base_url: params.base_url.trim(),
            auth: Auth {
                header: &auth_header,
                // An unknown way is never offered by the form; the vault
                // refuses the empty word as an `auth` setting if it came.
                scheme: params.scheme.wire_name().unwrap_or(""),
            },
            headers: names
                .iter()
                .map(String::as_str)
                .zip(header_values)
                .collect(),
            key: &key.0,
        },
    )
}

/// `apikey.create`, under `name`: a service, or a service and a label as
/// `service:label`. `media` is the person's answer to whether the key also
/// serves voice and media, sent only where the vault asks it.
pub fn apikey_request(name: &str, key: KeyText, media: Option<bool>) -> KeyRequest {
    #[derive(Serialize)]
    struct Params<'a> {
        name: &'a str,
        key: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        media: Option<bool>,
    }

    encode(
        Op::VaultApiKeyCreate,
        &Params {
            name,
            key: &key.0,
            media,
        },
    )
}

/// Restricting a key to this computer and connecting it to an install
/// are mutually exclusive. The vault rejects even an explicit false.
pub enum Destination<'a> {
    Standalone,
    ThisComputer,
    Install(&'a str),
}

/// `key.create`, for a provider whose key is several values: each value
/// under the field name the vault lists for it, an optional label, and,
/// for a key an install card asks for, the card's reference the key is
/// connected under. A key added from Sign-ins & keys on its own names no
/// reference, so the member is left out rather than sent empty or null.
/// The values travel as [`KeyText`], since a private key is among them.
/// `media` is as for [`apikey_request`].
pub fn fields_request(
    provider: &str,
    label: Option<&str>,
    fields: &[(String, KeyText)],
    destination: Destination<'_>,
    media: Option<bool>,
) -> KeyRequest {
    #[derive(Serialize)]
    struct Params<'a> {
        provider: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        label: Option<&'a str>,
        fields: BTreeMap<&'a str, &'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        connect_ref: Option<&'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        this_computer_only: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        media: Option<bool>,
    }

    encode(
        Op::VaultKeyCreate,
        &Params {
            provider,
            label: label.map(str::trim).filter(|label| !label.is_empty()),
            fields: fields
                .iter()
                .map(|(name, value)| (name.as_str(), value.0.as_str()))
                .collect(),
            connect_ref: match destination {
                Destination::Install(reference) => Some(reference),
                _ => None,
            },
            this_computer_only: matches!(destination, Destination::ThisComputer).then_some(true),
            media,
        },
    )
}

/// `login.complete` with the key of the vault's open key step `session`. It
/// borrows the key, so a form that may have to send it again, once the
/// person gave it another name, still has it.
pub fn complete_request(session: &str, key: &KeyText) -> KeyRequest {
    #[derive(Serialize)]
    struct Params<'a> {
        session: &'a str,
        key: &'a str,
    }

    encode(
        Op::VaultLoginComplete,
        &Params {
            session,
            key: &key.0,
        },
    )
}

/// The providers whose sign-in a person makes with their own OAuth app
/// through [`personal_request`]. Google Workspace is also the only one that
/// can be added on its own, outside an install card.
pub const PERSONAL_PROVIDERS: [&str; 2] = [GOOGLE_WORKSPACE, "slack"];
pub const GOOGLE_WORKSPACE: &str = "google-workspace";

/// The most permissions one personal sign-in asks for.
pub const MOST_SCOPES: usize = 64;

/// A `login.start` made with the person's own OAuth app, in one of the only
/// three shapes the vault accepts for it. Each names its credential id
/// explicitly: a new one from the vault's catalog entry, or the saved
/// account's own. The client values are taken by move and live only until
/// the body is encoded; there is no way to print or copy this value.
pub enum Personal<'a> {
    /// A new Google Workspace sign-in added on its own, under the catalog
    /// entry's id and optional name. It asks for no permissions of its own (`scopes: []`): the
    /// vault adds the identity permissions itself.
    AddNew {
        entry: &'a Provider,
        label: Option<&'a str>,
        client_id: Option<KeyText>,
        client_secret: Option<KeyText>,
    },
    /// A new sign-in an install card needs, under the catalog entry's id,
    /// asking for exactly the permissions the person reviewed. `described`
    /// is the vault's `connect.describe` answer, in which the need's provider
    /// must be a service that takes the person's own app.
    ConnectNew {
        need: &'a Need,
        entry: &'a Provider,
        described: &'a Answer,
        scopes: &'a [String],
        client_id: Option<KeyText>,
        client_secret: Option<KeyText>,
    },
    /// The saved account `id` signed in to again for an install card, asking
    /// for exactly the reviewed permissions. The vault reuses the account's
    /// saved app, so no client values can be given.
    ConnectReplace {
        need: &'a Need,
        described: &'a Answer,
        id: &'a str,
        scopes: &'a [String],
    },
}

/// Why [`personal_request`] built nothing. None of these carry any of the
/// values given, so a refusal can be shown or logged freely.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PersonalRefusal {
    /// The need or the entry names a provider this request isn't for: one
    /// other than the need's, one outside [`PERSONAL_PROVIDERS`], or, when
    /// added on its own, anything but Google Workspace.
    Provider,
    /// The need is for one server address; a personal sign-in has none.
    NeedResource,
    /// The catalog entry doesn't say the person's own app signs in to it.
    EntryClient,
    EntryMode,
    /// The catalog entry asks for an account id, or one this app can't read.
    EntryAccountId,
    EntryResource,
    /// The catalog entry is a key with several values, not a sign-in.
    EntryFields,
    EntryId,
    /// The vault's description has no entry under the need's provider.
    ServiceMissing,
    /// The description names the provider as a per-address server, or as
    /// one the vault doesn't know.
    ServiceNotKnown,
    ServiceClient,
    ServiceMode,
    ServiceFields,
    /// The saved account's id is empty.
    ReplaceId,
    /// An install card's sign-in asks for no permissions.
    NoScopes,
    TooManyScopes,
    BlankScope,
    RepeatedScope,
    MissingClientId,
    MissingClientSecret,
    BlankClientId,
    BlankClientSecret,
}

/// The review, gate and encoder must all name the same account. Only the
/// default Google Workspace entry takes a new label, never a labelled id.
pub fn add_account_id(entry: &Provider, label: Option<&str>) -> Result<String, PersonalRefusal> {
    use super::key_name;
    if let Some(name) = label
        && (entry.id != "oauth:google-workspace" || key_name::name(name) != Ok(Some(name)))
    {
        return Err(PersonalRefusal::EntryId);
    }
    Ok(key_name::start_id(&entry.id, label))
}

/// `login.start` with the person's own OAuth app: the provider, whether it
/// replaces a saved account, the explicit id, the permissions in the order
/// they were reviewed, and on a new sign-in the app's id and secret. It sends
/// no install reference, device choice, address, account id, key fields,
/// synced values or media choice. Every value is sent exactly as given;
/// anything that doesn't fit is refused, never trimmed or left out.
pub fn personal_request(target: Personal<'_>) -> Result<KeyRequest, PersonalRefusal> {
    #[derive(Serialize)]
    struct Params<'a> {
        provider: &'a str,
        replace: bool,
        id: &'a str,
        scopes: &'a [String],
        #[serde(skip_serializing_if = "Option::is_none")]
        client_id: Option<&'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        client_secret: Option<&'a str>,
    }

    match target {
        Personal::AddNew {
            entry,
            label,
            client_id,
            client_secret,
        } => {
            eligible_entry(entry, GOOGLE_WORKSPACE)?;
            let id = add_account_id(entry, label)?;
            let (client_id, client_secret) = client(client_id.as_ref(), client_secret.as_ref())?;
            Ok(encode(
                Op::VaultLoginStart,
                &Params {
                    provider: GOOGLE_WORKSPACE,
                    replace: false,
                    id: &id,
                    scopes: &[],
                    client_id: Some(&client_id.0),
                    client_secret: Some(&client_secret.0),
                },
            ))
        }
        Personal::ConnectNew {
            need,
            entry,
            described,
            scopes,
            client_id,
            client_secret,
        } => {
            let provider = personal_need(need)?;
            eligible_entry(entry, provider)?;
            eligible_service(described, provider)?;
            reviewed_scopes(scopes)?;
            let (client_id, client_secret) = client(client_id.as_ref(), client_secret.as_ref())?;
            Ok(encode(
                Op::VaultLoginStart,
                &Params {
                    provider,
                    replace: false,
                    id: &entry.id,
                    scopes,
                    client_id: Some(&client_id.0),
                    client_secret: Some(&client_secret.0),
                },
            ))
        }
        Personal::ConnectReplace {
            need,
            described,
            id,
            scopes,
        } => {
            let provider = personal_need(need)?;
            eligible_service(described, provider)?;
            if id.is_empty() {
                return Err(PersonalRefusal::ReplaceId);
            }
            reviewed_scopes(scopes)?;
            Ok(encode(
                Op::VaultLoginStart,
                &Params {
                    provider,
                    replace: true,
                    id,
                    scopes,
                    client_id: None,
                    client_secret: None,
                },
            ))
        }
    }
}

/// The provider an install card's need names, when it is one a personal
/// sign-in is made for and the need isn't tied to a server address.
pub fn personal_need(need: &Need) -> Result<&str, PersonalRefusal> {
    if need.resource.is_some() {
        return Err(PersonalRefusal::NeedResource);
    }
    if !PERSONAL_PROVIDERS.contains(&need.provider.as_str()) {
        return Err(PersonalRefusal::Provider);
    }
    Ok(&need.provider)
}

/// A catalog entry for a new browser sign-in to `provider` with the person's
/// own app, needing no account id, address or key fields, under an id.
pub fn eligible_entry(entry: &Provider, provider: &str) -> Result<(), PersonalRefusal> {
    first_failed([
        (entry.provider == provider, PersonalRefusal::Provider),
        (entry.client == Client::Own, PersonalRefusal::EntryClient),
        (
            entry.mode == ProviderMode::Browser,
            PersonalRefusal::EntryMode,
        ),
        (
            entry.account_id == AccountId::None,
            PersonalRefusal::EntryAccountId,
        ),
        (!entry.resource_required, PersonalRefusal::EntryResource),
        (entry.fields.is_empty(), PersonalRefusal::EntryFields),
        (!entry.id.is_empty(), PersonalRefusal::EntryId),
    ])
}

/// The service the vault describes under exactly the key `provider`, as a
/// browser sign-in with the person's own app. Another key's service, however
/// alike, never stands in for it.
pub fn eligible_service<'a>(
    described: &'a Answer,
    provider: &str,
) -> Result<&'a Service, PersonalRefusal> {
    let service = match described.providers.get(provider) {
        None => return Err(PersonalRefusal::ServiceMissing),
        Some(Described::PerAddress(_) | Described::Unknown) => {
            return Err(PersonalRefusal::ServiceNotKnown);
        }
        Some(Described::Known(service)) => service,
    };
    first_failed([
        (
            service.client == Client::Own,
            PersonalRefusal::ServiceClient,
        ),
        (
            service.mode == ProviderMode::Browser,
            PersonalRefusal::ServiceMode,
        ),
        (service.fields.is_empty(), PersonalRefusal::ServiceFields),
    ])?;
    Ok(service)
}

/// The permissions an install card's sign-in asks for, in the reviewed
/// order: at least one, at most [`MOST_SCOPES`], none blank and none twice.
/// They are compared exactly as written.
pub fn reviewed_scopes(scopes: &[String]) -> Result<(), PersonalRefusal> {
    if scopes.is_empty() {
        return Err(PersonalRefusal::NoScopes);
    }
    if scopes.len() > MOST_SCOPES {
        return Err(PersonalRefusal::TooManyScopes);
    }
    for (at, scope) in scopes.iter().enumerate() {
        if scope.trim().is_empty() {
            return Err(PersonalRefusal::BlankScope);
        }
        if scopes[..at].contains(scope) {
            return Err(PersonalRefusal::RepeatedScope);
        }
    }
    Ok(())
}

/// Check the same fields before spending a press and when encoding its request.
/// Borrowing them leaves the only copy with the caller until it is sent.
pub fn client<'a>(
    id: Option<&'a KeyText>,
    secret: Option<&'a KeyText>,
) -> Result<(&'a KeyText, &'a KeyText), PersonalRefusal> {
    let id = id.ok_or(PersonalRefusal::MissingClientId)?;
    let secret = secret.ok_or(PersonalRefusal::MissingClientSecret)?;
    if id.is_blank() {
        return Err(PersonalRefusal::BlankClientId);
    }
    if secret.is_blank() {
        return Err(PersonalRefusal::BlankClientSecret);
    }
    Ok((id, secret))
}

fn first_failed<const N: usize>(
    checks: [(bool, PersonalRefusal); N],
) -> Result<(), PersonalRefusal> {
    match checks.into_iter().find(|(held, _)| !held) {
        Some((_, refusal)) => Err(refusal),
        None => Ok(()),
    }
}

/// A request whose parameters hold a secret, in a body that erases itself.
/// The passkey file's seal sends the passkey's answer this way too.
pub(crate) fn encode(op: Op, params: &impl Serialize) -> KeyRequest {
    #[derive(Serialize)]
    struct Envelope<'a, P> {
        method: &'static str,
        params: &'a P,
    }

    #[derive(Default)]
    struct Size(usize);
    impl std::io::Write for Size {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let message = Envelope {
        method: op.name(),
        params,
    };
    // Sized first, so the buffer never grows and leaves a copy of the key
    // behind in memory it gave up.
    let mut size = Size::default();
    serde_json::to_writer(&mut size, &message).expect("a key request encodes");
    let mut body = Zeroizing::new(Vec::with_capacity(size.0));
    serde_json::to_writer(&mut *body, &message).expect("a key request encodes");
    let (target, identity) = request_route(op);
    (target, identity, KeyBody(body))
}

/// The vault kept the key under this id.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Created {
    pub id: String,
    pub incarnation: String,
    /// The vault was set to ask and the request didn't say yes, so the key
    /// doesn't serve voice and media. Absent when it does, or when the
    /// vault didn't ask; a value that can't be read counts as absent, since
    /// the key was saved either way.
    #[serde(default, deserialize_with = "super::only_true")]
    pub media_dropped: bool,
    /// For a gateway's key: no model of its vendor can be used through a
    /// gateway yet, so the key has no effect. The vault sends the word `none`
    /// for that and leaves the member out in every other case, as a vault
    /// older than the member always does. A word this app doesn't know counts
    /// as absent, since the key was saved either way.
    #[serde(
        default,
        rename = "gateway_model_coverage",
        deserialize_with = "only_none"
    )]
    pub no_gateway_model: bool,
}

/// `true` only for the word `none`; any other value reads as `false`, so it
/// never makes a saved key's answer unreadable.
fn only_none<'de, D: serde::Deserializer<'de>>(value: D) -> Result<bool, D::Error> {
    Ok(Value::deserialize(value)? == "none")
}

/// Why the vault didn't keep the key. Nothing was saved in any of these.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// A gateway setting the vault refused, by its rule.
    Setting(Rule),
    EmptyKey,
    Exists,
    /// `key.create`: the reference the key was to be saved under already has
    /// a key.
    ConnectRefBound,
    /// The name isn't a service, or a service and one label.
    InvalidName,
    /// The name is a gateway's: a gateway is added with its address.
    GatewayName,
    /// The vault's catalog knows the service; its key is added through the
    /// catalog's own sign-in, `login_id`, which checks the key.
    CatalogProvider {
        login_id: Option<String>,
    },
    InvalidParams,
    /// `key.create`: the fields sent aren't exactly the ones the provider
    /// lists.
    InvalidFields,
    /// `key.create`: the vault refused this field's value.
    InvalidField(String),
    /// `key.create`: the provider is signed in to, not given a key.
    WrongProviderMode,
    UnknownProvider,
    NotFound,
    Unknown,
}

/// The gateway setting a refusal names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    Auth,
    BaseUrl,
    BaseUrlLength,
    BaseUrlPath,
    CredentialId,
    HeaderCount,
    HeaderName,
    HeaderValue,
    ProviderId,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Refused(Refusal),
    Unreadable,
}

/// The vault's answer to either request. The refusal's own message is not
/// kept: the app words each refusal itself.
pub fn decode_created(body: &[u8]) -> Result<Created, Failure> {
    let result = super::super::result_or_bare(body).map_err(|_| Failure::Unreadable)?;
    if let Some(error) = result.get("error") {
        let text = |field: &str| error.get(field).and_then(Value::as_str);
        let refusal = match text("code").ok_or(Failure::Unreadable)? {
            "invalid_gateway_settings" => Refusal::Setting(
                error
                    .get("rule")
                    .and_then(|rule| Rule::deserialize(rule).ok())
                    .unwrap_or(Rule::Unknown),
            ),
            "empty_key" => Refusal::EmptyKey,
            "exists" => Refusal::Exists,
            "connect_ref_bound" => Refusal::ConnectRefBound,
            "invalid_name" => Refusal::InvalidName,
            "gateway_name" => Refusal::GatewayName,
            "catalog_provider" => Refusal::CatalogProvider {
                login_id: text("login_id").map(str::to_owned),
            },
            "invalid_params" => Refusal::InvalidParams,
            "invalid_fields" => Refusal::InvalidFields,
            "invalid_field" => match text("field") {
                Some(field) => Refusal::InvalidField(field.to_owned()),
                None => Refusal::InvalidFields,
            },
            "wrong_provider_mode" => Refusal::WrongProviderMode,
            "unknown_provider" => Refusal::UnknownProvider,
            "not_found" => Refusal::NotFound,
            _ => Refusal::Unknown,
        };
        return Err(Failure::Refused(refusal));
    }
    serde_json::from_value(result).map_err(|_| Failure::Unreadable)
}

#[cfg(test)]
mod tests;
