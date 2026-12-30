//! The vault's provider list, sign-in requests and session replies.

use serde::Deserialize;
use serde_json::json;

pub mod create;
pub mod key_name;
pub mod server;

#[cfg(test)]
mod account_change_tests;

use super::connectors::{ReplyError, Scheme, decode_result};
use super::{Op, Request, request};

pub fn providers_request() -> Request {
    request(Op::VaultLoginProviders, &json!({}))
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Provider {
    pub id: String,
    pub provider: String,
    pub display_name: String,
    pub mode: ProviderMode,
    /// Only providers requiring a personal OAuth app declare this for a
    /// new sign-in. An existing login reuses its saved app.
    #[serde(default)]
    pub client: super::connect::Client,
    pub device_option: bool,
    pub account_id: AccountId,
    /// Only a server sign-in needs its address. Older catalogs omit the
    /// flag. If it is present but unreadable, don't offer a plain sign-in.
    #[serde(default, deserialize_with = "requires_address")]
    pub resource_required: bool,
    /// For a provider whose key is several values, the fields `key.create`
    /// takes, in the vault's order. Older vaults and single-key providers
    /// list none.
    #[serde(default)]
    pub fields: Vec<super::connect::Field>,
    /// Whether the vault asks the person if a new key here may also serve
    /// voice and media: only a key row, and only while the vault is set to
    /// ask. Absent means no choice is offered. Read on its own, so a value
    /// this app can't read offers no choice but leaves the rest of the row,
    /// and the catalog, readable.
    #[serde(default, deserialize_with = "only_true")]
    pub media_choice: bool,
    /// What the person must read before a new sign-in with this entry, such
    /// as that the provider doesn't allow its plan in other apps. Most
    /// entries have none, and an older vault sends none. One this app can't
    /// read is kept as [`Warning::Unreadable`]: the sign-in then doesn't
    /// start as if there were none.
    #[serde(default, deserialize_with = "warning")]
    pub warning: Option<Warning>,
    /// Where a person makes this provider's key: an `https` address with a
    /// host and no user name or password. Optional; anything else reads as
    /// absent, so an unreadable address never makes the row unreadable.
    #[serde(default, deserialize_with = "key_url")]
    pub key_url: Option<String>,
    /// What a person reads before typing this provider's key, shown word
    /// for word above the key field. Optional; anything that isn't text,
    /// is empty, or holds a control character reads as absent, so one bad
    /// note never makes the row unreadable.
    #[serde(default, deserialize_with = "note")]
    pub note: Option<String>,
}

/// Reads `note` on its own: only non-blank text with no control characters
/// is kept, exactly as written, with no length limit of its own.
pub(crate) fn note<'de, D: serde::Deserializer<'de>>(value: D) -> Result<Option<String>, D::Error> {
    let value = serde_json::Value::deserialize(value)?;
    Ok(value
        .as_str()
        .filter(|text| !text.trim().is_empty() && !text.chars().any(|ch| ch.is_control()))
        .map(str::to_owned))
}

/// Reads `key_url` on its own: only an `https` page with a host and no user
/// or password is kept, as the address was written.
pub(crate) fn key_url<'de, D: serde::Deserializer<'de>>(
    value: D,
) -> Result<Option<String>, D::Error> {
    let value = serde_json::Value::deserialize(value)?;
    Ok(value.as_str().and_then(https_key_url))
}

fn https_key_url(raw: &str) -> Option<String> {
    let (scheme, rest) = raw.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    // The URL parser drops empty userinfo and browsers treat backslashes as
    // separators, so refuse those before parsing.
    if !scheme.eq_ignore_ascii_case("https")
        || authority.is_empty()
        || authority.contains('@')
        || raw
            .bytes()
            .any(|byte| byte.is_ascii_control() || byte == b'\\')
    {
        return None;
    }
    let url = url::Url::parse(raw).ok()?;
    (url.scheme() == "https"
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| raw.to_owned())
}

/// A catalog entry's warning.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Warning {
    Says {
        text: String,
        rules: Option<Rules>,
        /// The id of the catalog entry that takes an API key instead.
        instead: Option<String>,
    },
    Unreadable,
}

/// The page with the provider's own rules.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Rules {
    pub title: String,
    pub url: String,
}

fn warning<'de, D: serde::Deserializer<'de>>(value: D) -> Result<Option<Warning>, D::Error> {
    let value = serde_json::Value::deserialize(value)?;
    if value.is_null() {
        return Ok(None);
    }
    let Some(text) = value["text"]
        .as_str()
        .filter(|text| !text.trim().is_empty())
    else {
        crate::log_line!("login.providers: unreadable warning");
        return Ok(Some(Warning::Unreadable));
    };
    // The sentence is what must be read; a link or an entry that can't be
    // read only leaves its button out.
    Ok(Some(Warning::Says {
        text: text.to_owned(),
        rules: Rules::deserialize(&value["rules"]).ok(),
        instead: value["instead"].as_str().map(str::to_owned),
    }))
}

fn requires_address<'de, D: serde::Deserializer<'de>>(value: D) -> Result<bool, D::Error> {
    Ok(!matches!(
        serde_json::Value::deserialize(value)?,
        serde_json::Value::Bool(false)
    ))
}

/// `true` only for JSON `true`; any other value reads as `false`, so one
/// flag this app can't read never makes the object around it unreadable.
fn only_true<'de, D: serde::Deserializer<'de>>(value: D) -> Result<bool, D::Error> {
    Ok(matches!(
        serde_json::Value::deserialize(value)?,
        serde_json::Value::Bool(true)
    ))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderMode {
    Key,
    Device,
    Browser,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountId {
    None,
    Required,
    #[serde(other)]
    Unknown,
}

pub fn decode_providers(body: &[u8]) -> Result<Vec<Provider>, ReplyError> {
    decode_catalog(body).map(|catalog| catalog.providers)
}

/// What `login.providers` offers: the catalog's sign-ins and keys, and the
/// choices a company AI gateway's form offers, which an older vault doesn't
/// send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Catalog {
    pub providers: Vec<Provider>,
    pub gateway: Option<GatewayChoices>,
}

/// The gateways the vault names, each with how its key is sent, and the
/// model vendors a gateway can serve, in the vault's order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GatewayChoices {
    pub kinds: Vec<GatewayKind>,
    pub vendors: Vec<Vendor>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct GatewayKind {
    pub name: String,
    pub auth_header: String,
    pub auth_scheme: Scheme,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Vendor {
    pub id: String,
    pub name: String,
}

pub fn decode_catalog(body: &[u8]) -> Result<Catalog, ReplyError> {
    #[derive(Deserialize)]
    struct Reply {
        providers: Vec<Provider>,
        #[serde(default)]
        gateway: Option<serde_json::Value>,
    }

    #[derive(Deserialize)]
    struct Choices {
        kinds: Vec<GatewayKind>,
        vendors: Vec<Vendor>,
    }

    let reply = decode_result::<Reply>(body)?;
    // The gateway's choices are an addition to the catalog: if they can't be
    // read, the catalog's own entries still are.
    let gateway = reply
        .gateway
        .and_then(|value| match Choices::deserialize(value) {
            Ok(choices) => Some(choices),
            Err(_) => {
                crate::log_line!("login.providers: unreadable gateway choices");
                None
            }
        })
        .map(|choices| GatewayChoices {
            // A kind whose key the app couldn't send as the vault expects is
            // left out rather than offered.
            kinds: choices
                .kinds
                .into_iter()
                .filter(|kind| kind.auth_scheme != Scheme::Unknown)
                .collect(),
            vendors: choices.vendors,
        });
    Ok(Catalog {
        providers: reply.providers,
        gateway,
    })
}

/// What replacing a synced name's value names besides its id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Synced<'a> {
    pub provider: Option<&'a str>,
    pub items: &'a [super::sync::Item],
}

/// A row uses the vault's stored id; a new entry supplies both catalog keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Start<'a> {
    /// `items` is a synced name's reviewed set of values, which the vault
    /// checks against `id` when the session starts and again when the new
    /// value is saved; `provider` is the vault catalog's, sent with it.
    Replace {
        id: &'a str,
        synced: Option<Synced<'a>>,
    },
    Add {
        provider: &'a str,
        id: &'a str,
        device: bool,
        account_id: Option<&'a str>,
        /// The person's answer to whether the new key also serves voice
        /// and media, sent only for a row whose catalog entry asks it.
        media: Option<bool>,
    },
    /// The vault refuses an install reference on a browser or device sign-in.
    Connect { provider: &'a str },
    /// Name the key entry even without a media choice. A provider alone
    /// can select a browser sign-in instead of the key the person picked.
    ConnectKey {
        provider: &'a str,
        id: &'a str,
        connect_ref: &'a str,
        media: Option<bool>,
    },
    /// A new sign-in to the generic MCP server at the exact `resource`,
    /// kept under the id [`server::new_id`] names for it. Like any browser
    /// sign-in, it carries no install reference.
    Server { resource: &'a str, id: &'a str },
    /// A stored generic MCP sign-in made again: its own id, with the address
    /// it was made for, so the vault can't sign it in to another server.
    ReplaceServer { id: &'a str, resource: &'a str },
    /// Sign in under the old id without replacing a credential on this computer.
    Restore {
        provider: &'a str,
        id: &'a str,
        resource: Option<&'a str>,
    },
    /// The saved sign-in `id` of `provider` signed in to again to allow the
    /// permissions `scopes` as well, by their plain scope strings. Only the
    /// new ones are sent: the vault asks for them together with the ones
    /// the account already has, and reuses the account's own sign-in app,
    /// so no client is sent. A server's sign-in is named with its exact
    /// address, `resource`; no other has one.
    Rescope {
        provider: &'a str,
        id: &'a str,
        resource: Option<&'a str>,
        scopes: Vec<&'a str>,
    },
}

pub fn start_request(start: Start<'_>) -> Request {
    request(Op::VaultLoginStart, &start_params(start))
}

/// The sign-in `start` again, now with the person's yes to save another
/// account in place of the one the saved sign-in is for. The yes counts for
/// the one session this request opens. None for a start that replaces no
/// saved sign-in: the vault refuses the yes there.
pub fn replace_account_request(start: Start<'_>) -> Option<Request> {
    let mut params = start_params(start);
    if params["replace"] != json!(true) {
        return None;
    }
    params["replace_account"] = json!(true);
    Some(request(Op::VaultLoginStart, &params))
}

fn start_params(start: Start<'_>) -> serde_json::Value {
    match start {
        Start::Replace { id, synced: None } => json!({"id":id, "replace":true}),
        Start::Replace {
            id,
            synced: Some(Synced { provider, items }),
        } => {
            let mut params = json!({"id":id, "replace":true, "items":items});
            if let Some(provider) = provider {
                params["provider"] = json!(provider);
            }
            params
        }
        Start::Add {
            provider,
            id,
            device,
            account_id,
            media,
        } => {
            let mut params = json!({"provider":provider, "id":id, "replace":false});
            if device {
                params["device"] = json!(true);
            }
            if let Some(account_id) = account_id {
                params["account_id"] = json!(account_id);
            }
            if let Some(media) = media {
                params["media"] = json!(media);
            }
            params
        }
        Start::Connect { provider } => json!({"provider":provider}),
        Start::Server { resource, id } => {
            json!({"provider":server::PROVIDER, "resource":resource, "id":id, "replace":false})
        }
        Start::ReplaceServer { id, resource } => {
            json!({"provider":server::PROVIDER, "id":id, "resource":resource, "replace":true})
        }
        Start::Restore {
            provider,
            id,
            resource,
        } => {
            let mut params = json!({"provider":provider, "id":id, "replace":false});
            if let Some(resource) = resource {
                params["resource"] = json!(resource);
            }
            params
        }
        Start::Rescope {
            provider,
            id,
            resource,
            scopes,
        } => {
            let mut params = json!({"provider":provider, "id":id, "replace":true, "scopes":scopes});
            if let Some(resource) = resource {
                params["resource"] = json!(resource);
            }
            params
        }
        Start::ConnectKey {
            provider,
            id,
            connect_ref,
            media,
        } => {
            let mut params = json!({"provider":provider, "id":id, "replace":false,
                                    "connect_ref":connect_ref});
            if let Some(media) = media {
                params["media"] = json!(media);
            }
            params
        }
    }
}

#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct Session {
    pub session: String,
    pub mode: Mode,
    pub url: Option<String>,
    pub url_complete: Option<String>,
    pub user_code: Option<String>,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // URLs may contain the sign-in code or related session data.
        f.debug_struct("Session")
            .field("mode", &self.mode)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Key,
    Device,
    Loopback,
    Paste,
    #[serde(other)]
    Unknown,
}

pub fn decode_start(body: &[u8]) -> Result<Session, ReplyError> {
    decode_result(body)
}

pub fn cancel_request(session: &str) -> Request {
    request(Op::VaultLoginCancel, &json!({"session":session}))
}

pub fn watch_request(session: &str) -> Request {
    request(Op::VaultLoginWatch, &json!({"session":session}))
}

/// Completing or cancelling acknowledges input; the watch decides its outcome.
pub fn decode_ack(body: &[u8]) -> Result<(), ReplyError> {
    super::connectors::decode_ack(body)
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    Waiting,
    Done {
        id: String,
        identity: Identity,
        notes: Vec<Note>,
        /// How many automations used the key that this one replaced and may
        /// not use this one. Absent when there is none. The key was saved
        /// either way, so a count that can't be read counts as none.
        #[serde(default, deserialize_with = "count_or_none")]
        automations_waiting: u64,
        /// How many automations go on with the new key. The key is still saved
        /// if the vault omits the count or sends one the app cannot read.
        #[serde(default, deserialize_with = "count_or_none")]
        automations_kept: u64,
    },
    Failed {
        reason: Failure,
        /// Only an account change uses the vault's explanation. Earlier
        /// versions returned just the reason without naming either account.
        message: Option<String>,
        /// For [`Failure::ScopeNotGranted`], the permissions the account
        /// didn't allow, by their scope strings; empty for every other
        /// reason.
        #[serde(default)]
        missing_scopes: Vec<String>,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Identity {
    pub account_id: Option<String>,
    pub email: Option<String>,
    pub org_name: Option<String>,
}

fn count_or_none<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    Ok(serde_json::Value::deserialize(d)?.as_u64().unwrap_or(0))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Note {
    KeyUnvalidated,
    KeyCheckIncomplete,
    KeyUnchecked,
    PlanUnavailable,
    /// The vault was set to ask and the person didn't say yes, so the new
    /// key doesn't serve voice and media.
    MediaDropped,
    ProviderIdsFailed,
    NoProviderIds,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Failure {
    Cancelled,
    Expired,
    ProviderDenied,
    CallbackInvalid,
    KeyRejected,
    Exists,
    /// The card's or automation's reference the key was to be saved under
    /// already has a key; nothing was saved.
    ConnectRefBound,
    /// The vault has as many sign-ins open as it allows.
    LoginSessionLimit,
    KindMismatch,
    ProviderError,
    StoreError,
    /// The account didn't allow every permission asked for; the event names
    /// the missing ones. The saved sign-in is as it was.
    ScopeNotGranted,
    /// The person signed in to another account than the saved one being
    /// signed in to again. The saved sign-in is as it was.
    AccountChanged,
    /// The provider answered for another sign-in app than the one the saved
    /// account uses. The saved sign-in is as it was.
    ClientMismatch,
    /// The provider gave no lasting sign-in. The saved sign-in is as it was.
    RefreshTokenMissing,
    #[serde(other)]
    Unknown,
}

pub fn decode_event(body: &[u8]) -> Result<Event, ReplyError> {
    decode_result(body)
}

#[cfg(test)]
mod tests {
    use serde_json::Value;
    use subc_protocol::RouteTarget;

    use super::*;
    use crate::wire::connectors::RefusalCode;

    #[test]
    fn other_computers_replacement_samples_distinguish_kept_and_waiting() {
        for (body, kept, waiting) in [
            (
                fixture!("key-replace-kept-v1-pretag/login-replacement.json"),
                1,
                0,
            ),
            (
                fixture!("key-replace-done-v1/confirmed-replacement.json"),
                1,
                0,
            ),
            (
                fixture!("key-replace-done-v1/unavailable-replacement.json"),
                0,
                1,
            ),
        ] {
            let sample: Value = serde_json::from_str(body).unwrap();
            let done = &sample["login.watch"]["replies"][1]["body"];
            assert!(
                matches!(decode_event(&serde_json::to_vec(done).unwrap()), Ok(Event::Done {
                id, automations_kept, automations_waiting, ..
            }) if id == "apikey:openai:work" && automations_kept == kept && automations_waiting == waiting)
            );
        }
    }

    /// The vault's own recording: the two plans whose providers don't allow
    /// them in other apps have a warning, and each names a key's entry of
    /// the same list.
    #[test]
    fn the_vaults_warnings_are_read_whole() {
        let sample: Value =
            serde_json::from_str(fixture!("login-warning-v1/login-providers.json")).unwrap();
        for route in ["desktop", "phone"] {
            let body = serde_json::to_vec(&sample["cases"][route]["body"]).unwrap();
            let providers = decode_providers(&body).unwrap();
            let warned: Vec<_> = providers
                .iter()
                .filter_map(|entry| Some((entry.id.as_str(), entry.warning.as_ref()?)))
                .map(|(id, warning)| {
                    let Warning::Says {
                        text,
                        rules: Some(rules),
                        instead: Some(instead),
                    } = warning
                    else {
                        panic!("{route}: {id} was not read whole: {warning:?}");
                    };
                    assert!(text.contains("doesn't allow"), "{route}: {text}");
                    assert!(rules.url.starts_with("https://"), "{route}: {}", rules.url);
                    let key = providers.iter().find(|entry| entry.id == *instead);
                    assert_eq!(key.map(|entry| entry.mode), Some(ProviderMode::Key));
                    (id, instead.as_str(), rules.title.as_str())
                })
                .collect();
            assert_eq!(
                warned,
                [
                    ("antigravity:google", "apikey:google", "Google's rules"),
                    ("oauth:anthropic", "apikey:anthropic", "Anthropic's rules"),
                ],
                "{route}"
            );
        }
    }

    /// A warning is read for its sentence. What this app can't read of the
    /// rest only leaves its button out, and a warning without a sentence is
    /// still known to be one.
    #[test]
    fn an_entrys_warning_is_never_taken_for_none() {
        let read = |warning: Value| {
            let mut row = json!({"id":"oauth:one","provider":"one","display_name":"One",
                "mode":"browser","account_id":"none","device_option":false});
            if !warning.is_null() {
                row["warning"] = warning;
            }
            let body = serde_json::to_vec(&json!({"result":{"providers":[row]}})).unwrap();
            decode_providers(&body).unwrap().remove(0).warning
        };
        assert_eq!(read(Value::Null), None);
        let full = json!({"text":"Read this.","rules":{"title":"Rules","url":"https://a.example/"},
            "instead":"apikey:one"});
        let says = |rules: Option<Rules>, instead: Option<&str>| {
            Some(Warning::Says {
                text: "Read this.".into(),
                rules,
                instead: instead.map(str::to_owned),
            })
        };
        let rules = Rules {
            title: "Rules".into(),
            url: "https://a.example/".into(),
        };
        assert_eq!(read(full.clone()), says(Some(rules), Some("apikey:one")));
        assert_eq!(read(json!({"text":"Read this."})), says(None, None));
        let mut other = full;
        other["rules"] = json!("https://a.example/");
        other["instead"] = json!(["apikey:one"]);
        assert_eq!(read(other), says(None, None));
        for unread in [
            json!({}),
            json!({"text":" "}),
            json!({"text":1}),
            json!("Read this."),
        ] {
            assert_eq!(read(unread.clone()), Some(Warning::Unreadable), "{unread}");
        }
    }

    /// The tagged catalog with `key_url`: every row's `key_url` reads back
    /// byte for byte as recorded, present on 269 of the 363 key rows (the
    /// key pages the vault knows) and absent on App Store Connect and the 93
    /// other key rows with no page. Both routes, wrapped and bare.
    #[test]
    fn key_url_is_read_exactly_where_the_recorded_catalog_gives_one() {
        let sample: Value =
            serde_json::from_str(fixture!("login-warning-v1/login-providers.json")).unwrap();
        for route in ["desktop", "phone"] {
            let body = &sample["cases"][route]["body"];
            for reply in [body.clone(), body["result"].clone()] {
                let bytes = serde_json::to_vec(&reply).unwrap();
                let entries = decode_providers(&bytes).unwrap();
                let catalog = decode_catalog(&bytes).unwrap();
                assert_eq!(entries, catalog.providers);
                assert_eq!(entries.len(), 382, "{route}");
                let key_rows = entries
                    .iter()
                    .filter(|entry| entry.mode == ProviderMode::Key)
                    .count();
                assert_eq!(key_rows, 363, "{route}");
                let raw_rows = reply.get("result").unwrap_or(&reply)["providers"]
                    .as_array()
                    .unwrap();
                let mut with_url = 0;
                let mut key_without_url = 0;
                for entry in &entries {
                    let raw = raw_rows.iter().find(|row| row["id"] == entry.id).unwrap();
                    assert_eq!(
                        entry.key_url.as_deref(),
                        raw["key_url"].as_str(),
                        "{route} {}",
                        entry.id
                    );
                    if let Some(url) = &entry.key_url {
                        with_url += 1;
                        assert!(url.starts_with("https://"), "{url}");
                    } else if entry.mode == ProviderMode::Key {
                        key_without_url += 1;
                    }
                }
                assert_eq!((with_url, key_without_url), (269, 94), "{route}");
                for id in ["apikey:github", "apikey:openai"] {
                    assert!(
                        entries
                            .iter()
                            .find(|entry| entry.id == id)
                            .unwrap()
                            .key_url
                            .is_some(),
                        "{route} {id} has a key page"
                    );
                }
                let store = entries
                    .iter()
                    .find(|entry| entry.id == "tokenkey:appstoreconnect")
                    .unwrap();
                assert_eq!(store.key_url, None);
                assert!(!store.fields.is_empty());
            }
        }
    }

    /// Only an `https` address with a host and no user or password is taken.
    /// Every other value, of any JSON kind, reads as no address and never
    /// makes the provider row unreadable.
    #[test]
    fn an_unsafe_or_unreadable_key_url_reads_as_absent_and_keeps_the_row() {
        let read = |value: Option<Value>| {
            let mut row = json!({"id":"apikey:one","provider":"one","display_name":"One",
                "mode":"key","account_id":"none","device_option":false});
            if let Some(value) = value {
                row["key_url"] = value;
            }
            let body = serde_json::to_vec(&json!({"result":{"providers":[row]}})).unwrap();
            let entries = decode_providers(&body).unwrap();
            assert_eq!(entries.len(), 1);
            let entry = &entries[0];
            assert_eq!(
                (entry.id.as_str(), entry.mode),
                ("apikey:one", ProviderMode::Key)
            );
            entry.key_url.clone()
        };
        assert_eq!(read(None), None);
        assert_eq!(read(Some(Value::Null)), None);
        assert_eq!(
            read(Some(json!(format!("https://exa{}mple.example/", '\n')))),
            None
        );
        for (raw, kept) in [
            ("https://example.com", true),
            ("https://example.com/a/b?x=1&y=2#top", true),
            ("https://sub.example:8443/path", true),
            ("HTTPS://example.com/path", true),
            ("http://example.com/key", false),
            ("http://127.0.0.1:8080/key", false),
            ("https://user@example.com/key", false),
            ("https://user:pass@example.com/key", false),
            ("https://:pass@example.com/key", false),
            ("https://user:@example.com/key", false),
            ("https://example.com@evil.example/key", false),
            ("https:///no-host", false),
            ("https://", false),
            ("https://?query=1", false),
            ("file:///etc/passwd", false),
            ("javascript:alert(1)", false),
            ("data:text/plain,key", false),
            ("example.com/key", false),
            ("", false),
            ("   ", false),
            ("https://example.com\\@evil.example/", false),
        ] {
            let got = read(Some(json!(raw)));
            assert_eq!(
                got.as_deref(),
                if kept { Some(raw) } else { None },
                "{raw:?}"
            );
        }
        for odd in [
            json!(1),
            json!(true),
            json!(false),
            json!(["https://example.com"]),
            json!({"url": "https://example.com"}),
        ] {
            assert_eq!(read(Some(odd.clone())), None, "{odd}");
        }
    }

    /// The `login-provider-note-v1` hand-over: `note` rides beside `key_url`
    /// on `apikey:google` alone, on both routes and wrapped or bare, and
    /// never on another key row or on the browser sign-in for the same
    /// service (`oauth:google`).
    #[test]
    fn note_is_read_from_the_note_sample_on_both_routes() {
        let sample: Value =
            serde_json::from_str(fixture!("login-provider-note-v1/login-providers.json")).unwrap();
        assert_eq!(sample["method"], Op::VaultLoginProviders.name());
        let expected = "Without billing, Google may use what you send to improve its products, except in the EEA, Switzerland and the UK.";
        for route in ["desktop", "phone"] {
            let body = &sample["cases"][route]["body"];
            for reply in [body.clone(), body["result"].clone()] {
                let bytes = serde_json::to_vec(&reply).unwrap();
                let entries = decode_providers(&bytes).unwrap();
                assert_eq!(entries, decode_catalog(&bytes).unwrap().providers);
                assert_eq!(entries.len(), 382, "{route}");
                let raw_rows = reply.get("result").unwrap_or(&reply)["providers"]
                    .as_array()
                    .unwrap();
                let mut with_note = 0;
                for entry in &entries {
                    let raw = raw_rows.iter().find(|row| row["id"] == entry.id).unwrap();
                    assert_eq!(
                        entry.note.as_deref(),
                        raw["note"].as_str(),
                        "{route} {}",
                        entry.id
                    );
                    if let Some(note) = &entry.note {
                        with_note += 1;
                        assert_eq!(note, expected);
                    }
                }
                assert_eq!(with_note, 1, "{route}: only one row carries a note");
                let by_id = |id: &str| entries.iter().find(|entry| entry.id == id).unwrap();
                assert_eq!(by_id("apikey:google").note.as_deref(), Some(expected));
                assert_eq!(by_id("oauth:google").note, None);
                assert_eq!(by_id("apikey:google-vertex").note, None);
                // A key page and a note are independent members.
                assert!(by_id("apikey:github").key_url.is_some());
                assert_eq!(by_id("apikey:github").note, None);
            }
        }
    }

    /// A note that isn't text, is empty, or holds a control character reads
    /// as absent and never makes its row unreadable; any other text is kept
    /// word for word with no length limit of ours.
    #[test]
    fn an_unreadable_note_reads_as_absent_and_keeps_the_row() {
        let read = |value: Option<Value>| {
            let mut row = json!({"id":"apikey:one","provider":"one","display_name":"One",
                "mode":"key","account_id":"none","device_option":false,
                "key_url":"https://example.com/keys"});
            if let Some(value) = value {
                row["note"] = value;
            }
            let mut kept = Vec::new();
            for reply in [
                json!({"result":{"providers":[row.clone()]}}),
                json!({"providers":[row]}),
            ] {
                let entries = decode_providers(&serde_json::to_vec(&reply).unwrap()).unwrap();
                assert_eq!(entries.len(), 1);
                assert_eq!(entries[0].id, "apikey:one");
                assert_eq!(entries[0].mode, ProviderMode::Key);
                assert_eq!(
                    entries[0].key_url.as_deref(),
                    Some("https://example.com/keys")
                );
                kept.push(entries[0].note.clone());
            }
            assert_eq!(kept[0], kept[1]);
            kept.pop().unwrap()
        };
        assert_eq!(read(None), None);
        for absent in [
            Value::Null,
            json!(""),
            json!("   "),
            json!("\t"),
            json!("\n"),
            json!("\r\n"),
            json!("two\nlines"),
            json!("tab\tinside"),
            json!("nul\0inside"),
            json!("\u{7f}"),
            json!("\u{85}"),
            json!(0),
            json!(42),
            json!(true),
            json!(false),
            json!(["a sentence"]),
            json!({"text": "a sentence"}),
        ] {
            assert_eq!(read(Some(absent.clone())), None, "{absent}");
        }
        for kept in [
            "Read this before entering the key.".to_owned(),
            "  Kept as written.  ".to_owned(),
            "Überall – quotes “like this” and 🌿.".to_owned(),
            "A long sentence without any line breaks. ".repeat(4_000),
        ] {
            assert_eq!(read(Some(json!(kept))), Some(kept.clone()));
        }
    }

    #[test]
    fn personal_app_starts_and_terminal_events_are_distinct() {
        let value: Value =
            serde_json::from_slice(fixture_bytes!("own-client-start-v1/cases.json")).unwrap();
        let cases = value["cases"].as_object().unwrap();
        assert_eq!(cases.len(), 15);
        let mut totals = [0; 4];
        for (case, record) in cases {
            let start = decode_start(&serde_json::to_vec(&record["reply"]["body"]).unwrap());
            if !record["terminal"].is_object() {
                assert!(
                    matches!(
                        start,
                        Err(ReplyError::Refused {
                            code: RefusalCode::InvalidParams,
                            ..
                        })
                    ),
                    "{case}"
                );
                totals[0] += 1;
                continue;
            }
            let s = start.unwrap();
            assert_eq!(s.mode, Mode::Loopback);
            assert!(s.url.is_some());
            let body = &record["terminal"]["body"];
            match decode_event(&serde_json::to_vec(body).unwrap()).unwrap() {
                Event::Done { id, .. } => {
                    assert_eq!(id, record["request"]["params"]["id"], "{case}");
                    totals[1] += 1;
                }
                Event::Failed {
                    reason,
                    missing_scopes,
                    ..
                } => {
                    let (at, expected) = match body["reason"].as_str().unwrap() {
                        "client_mismatch" => (2, Failure::ClientMismatch),
                        "scope_not_granted" => (3, Failure::ScopeNotGranted),
                        _ => panic!("unexpected case {case}"),
                    };
                    assert_eq!(reason, expected, "{case}");
                    assert_eq!(
                        serde_json::to_value(missing_scopes).unwrap(),
                        body.get("missing_scopes")
                            .cloned()
                            .unwrap_or_else(|| serde_json::json!([])),
                        "{case}"
                    );
                    totals[at] += 1;
                }
                _ => panic!("missing outcome for {case}"),
            }
        }
        assert_eq!(totals, [7, 4, 2, 2]);
    }

    #[test]
    fn both_provider_lists_identify_exactly_the_sign_ins_needing_a_personal_app() {
        use crate::wire::connect::Client;
        let sample: Value = serde_json::from_slice(fixture_bytes!(
            "login-providers-own-client-v1/login-providers.json"
        ))
        .unwrap();
        assert_eq!(sample["method"], Op::VaultLoginProviders.name());
        for route in ["desktop", "phone"] {
            let body = &sample["cases"][route]["body"];
            let rows = decode_providers(&serde_json::to_vec(body).unwrap()).unwrap();
            assert_eq!(rows.len(), 380);
            let own: Vec<_> = rows
                .iter()
                .filter(|row| row.client == Client::Own)
                .map(|row| (row.id.as_str(), row.mode))
                .collect();
            assert_eq!(
                own,
                [
                    ("oauth:google-workspace", ProviderMode::Browser),
                    ("oauth:slack", ProviderMode::Browser)
                ]
            );
            for id in ["oauth:notion", "apikey:openai"] {
                let row = rows.iter().find(|row| row.id == id).unwrap();
                assert_eq!(row.client, Client::Unspecified);
            }
        }
    }

    fn encoded(request: Request) -> Value {
        let (target, _, body) = request;
        assert_eq!(
            target,
            RouteTarget::ManagementSurface {
                module_id: "claustrum".into()
            }
        );
        serde_json::from_slice(&body).unwrap()
    }

    fn vectors() -> Value {
        serde_json::from_slice(fixture_bytes!(
            "vault-access-approval-vectors-v1.1/cases.json"
        ))
        .unwrap()
    }

    fn desktop_samples() -> Value {
        serde_json::from_slice(fixture_bytes!(
            "desktop-vault-actions-v1/desktop-vault-actions.json"
        ))
        .unwrap()
    }

    fn case<'a>(vectors: &'a Value, name: &str) -> &'a Value {
        vectors["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["name"] == name)
            .unwrap()
    }

    #[test]
    fn providers_and_row_start_match_recorded_requests() {
        let vectors = vectors();
        let providers = case(&vectors, "login_providers");
        let row_start = case(&vectors, "login_start_by_id");
        for (request, case) in [
            (providers_request(), providers),
            (
                start_request(Start::Replace {
                    id: "apikey:google",
                    synced: None,
                }),
                row_start,
            ),
        ] {
            assert_eq!(
                encoded(request),
                json!({"method":case["method"], "params":case["params"]})
            );
        }
        let entries = decode_providers(&serde_json::to_vec(&providers["body"]).unwrap()).unwrap();
        let openai: Vec<_> = entries
            .iter()
            .filter(|entry| entry.provider == "openai")
            .collect();
        assert!(
            openai
                .iter()
                .any(|entry| entry.id == "apikey:openai" && entry.mode == ProviderMode::Key)
        );
        assert!(openai.iter().any(|entry| entry.id == "chatgpt:openai"
            && entry.mode == ProviderMode::Browser
            && entry.device_option));
        assert_eq!(
            entries
                .iter()
                .find(|entry| entry.id == "apikey:cloudflare-workers-ai")
                .unwrap()
                .account_id,
            AccountId::Required
        );
        assert_eq!(
            decode_start(&serde_json::to_vec(&row_start["body"]).unwrap())
                .unwrap()
                .mode,
            Mode::Key
        );
        let not_found = case(&vectors, "login_start_by_id_no_record");
        assert_eq!(
            decode_start(&serde_json::to_vec(&not_found["body"]).unwrap()),
            Err(ReplyError::Refused {
                code: RefusalCode::NotFound,
                has_message: false
            })
        );
        let requires_provider = case(&vectors, "login_start_by_id_provider_required");
        assert_eq!(
            decode_start(&serde_json::to_vec(&requires_provider["body"]).unwrap()),
            Err(ReplyError::Refused {
                code: RefusalCode::ProviderRequired,
                has_message: true
            })
        );
    }

    #[test]
    fn the_catalog_gives_the_gateway_forms_kinds_and_vendors_in_order() {
        let sample: Value = serde_json::from_slice(fixture_bytes!(
            "vault-access-approval-vectors-v1.1/login-providers.gateway.json"
        ))
        .unwrap();
        assert_eq!(sample["frame"], "response");
        assert_eq!(
            encoded(providers_request()),
            json!({"method":sample["method"], "params":sample["params"]})
        );
        let catalog = decode_catalog(&serde_json::to_vec(&sample["body"]).unwrap()).unwrap();
        let listed = sample["body"]["result"]["providers"].as_array().unwrap();
        assert!(!listed.is_empty());
        assert_eq!(catalog.providers.len(), listed.len());
        let gateway = catalog.gateway.expect("this vault offers gateways");
        assert_eq!(
            gateway
                .kinds
                .iter()
                .map(|kind| (
                    kind.name.as_str(),
                    kind.auth_header.as_str(),
                    kind.auth_scheme
                ))
                .collect::<Vec<_>>(),
            [
                ("LiteLLM", "authorization", Scheme::Bearer),
                ("Portkey", "x-portkey-api-key", Scheme::Raw),
                (
                    "Cloudflare AI Gateway",
                    "cf-aig-authorization",
                    Scheme::Bearer
                ),
            ]
        );
        assert_eq!(gateway.vendors.len(), 16);
        assert_eq!(
            (
                gateway.vendors[0].id.as_str(),
                gateway.vendors[0].name.as_str()
            ),
            ("anthropic", "Anthropic")
        );
        assert_eq!(
            gateway
                .vendors
                .iter()
                .map(|vendor| vendor.id.as_str())
                .collect::<Vec<_>>(),
            [
                "anthropic",
                "alibaba",
                "deepseek",
                "google",
                "inception",
                "meta",
                "minimax",
                "mistral",
                "moonshotai",
                "nvidia",
                "openai",
                "perplexity",
                "stepfun-ai",
                "xai",
                "xiaomi",
                "zhipuai"
            ]
        );
        assert_eq!(gateway.vendors[1].name, "Qwen (Alibaba)");

        // The bare reply inside the live one reads the same.
        let bare = serde_json::to_vec(&sample["body"]["result"]).unwrap();
        assert_eq!(decode_catalog(&bare).unwrap().gateway, Some(gateway));

        // An older vault's catalog has no gateway; one the app can't read
        // keeps the catalog and offers no gateway; a way of sending the key
        // the app doesn't know leaves only that kind out.
        let vectors = vectors();
        let older = case(&vectors, "login_providers");
        assert_eq!(
            decode_catalog(&serde_json::to_vec(&older["body"]).unwrap())
                .unwrap()
                .gateway,
            None
        );
        let mut odd = sample["body"].clone();
        odd["result"]["gateway"]["kinds"][1]["auth_scheme"] = json!("future");
        let kinds = decode_catalog(&serde_json::to_vec(&odd).unwrap())
            .unwrap()
            .gateway
            .unwrap()
            .kinds;
        assert_eq!(
            kinds
                .iter()
                .map(|kind| kind.name.as_str())
                .collect::<Vec<_>>(),
            ["LiteLLM", "Cloudflare AI Gateway"]
        );
        odd["result"]["gateway"] = json!({"kinds": 3});
        let catalog = decode_catalog(&serde_json::to_vec(&odd).unwrap()).unwrap();
        assert_eq!(
            (catalog.providers.len(), catalog.gateway),
            (listed.len(), None)
        );
    }

    #[test]
    fn add_starts_follow_the_catalog_and_keep_only_the_selected_options() {
        // Credential Vault's wire contract §§16a and 21 require both provider and entry id
        // for Add. The desktop action sample records only replies.
        for (provider, id, device, account_id, expected) in [
            (
                "openai",
                "apikey:openai",
                false,
                None,
                json!({"provider":"openai", "id":"apikey:openai", "replace":false}),
            ),
            (
                "openai",
                "chatgpt:openai",
                false,
                None,
                json!({"provider":"openai", "id":"chatgpt:openai", "replace":false}),
            ),
            (
                "openai",
                "chatgpt:openai",
                true,
                None,
                json!({"provider":"openai", "id":"chatgpt:openai", "replace":false, "device":true}),
            ),
            (
                "cloudflare-workers-ai",
                "apikey:cloudflare-workers-ai",
                false,
                Some("123"),
                json!({"provider":"cloudflare-workers-ai", "id":"apikey:cloudflare-workers-ai", "replace":false, "account_id":"123"}),
            ),
        ] {
            let request = start_request(Start::Add {
                provider,
                id,
                device,
                account_id,
                media: None,
            });
            assert_eq!(
                encoded(request),
                json!({"method":"login.start", "params":expected})
            );
        }
    }

    #[test]
    fn login_start_samples_and_unknown_mode_decode_without_printing_codes_or_links() {
        let samples = desktop_samples();
        for (case, expected_mode) in [
            ("key", Mode::Key),
            ("loopback", Mode::Loopback),
            ("paste", Mode::Paste),
            ("device", Mode::Device),
            ("device_with_url_complete", Mode::Device),
        ] {
            let body = &samples["login.start"][case]["body"];
            let reply = decode_start(&serde_json::to_vec(body).unwrap()).unwrap();
            assert_eq!(reply.mode, expected_mode);
            assert_eq!(reply.url.is_some(), expected_mode != Mode::Key);
            assert_eq!(
                reply.user_code.as_deref(),
                (expected_mode == Mode::Device).then_some("TEST-LOGIN")
            );
            assert_eq!(
                reply.url_complete.is_some(),
                case == "device_with_url_complete"
            );
            let debug = format!("{reply:?}");
            assert!(!debug.contains("TEST-LOGIN") && !debug.contains("urn:fixture"));
        }
        let reply =
            decode_start(br#"{"session":"session","mode":"future","url":"https://example.test"}"#)
                .unwrap();
        assert_eq!(reply.mode, Mode::Unknown);
    }

    #[test]
    fn login_watch_and_cancel_use_the_session_and_decode_recorded_events_and_acks() {
        let samples = desktop_samples();
        // The file records replies. Credential Vault's wire contract §21 specifies
        // that watch and cancel pass only the session in params.
        for (request, method) in [
            (watch_request("session"), "login.watch"),
            (cancel_request("session"), "login.cancel"),
        ] {
            assert_eq!(
                encoded(request),
                json!({"method":method, "params":{"session":"session"}})
            );
        }
        for key in ["login.complete", "login.cancel"] {
            assert_eq!(
                decode_ack(&serde_json::to_vec(&samples[key]["body"]).unwrap()),
                Ok(())
            );
        }
        let refused = &samples["login_refusals"]["provider_error"]["body"];
        assert_eq!(
            decode_ack(&serde_json::to_vec(refused).unwrap()),
            Err(ReplyError::Refused {
                code: RefusalCode::ProviderError,
                has_message: true
            })
        );
        for (case, expected) in [
            ("callback_invalid", Failure::CallbackInvalid),
            ("cancelled", Failure::Cancelled),
            ("exists", Failure::Exists),
            ("expired", Failure::Expired),
            ("key_rejected", Failure::KeyRejected),
            ("kind_mismatch", Failure::KindMismatch),
            ("provider_denied", Failure::ProviderDenied),
            ("provider_error", Failure::ProviderError),
            ("store_error", Failure::StoreError),
        ] {
            let stream = &samples["login.watch"][case];
            assert_eq!(
                decode_event(&serde_json::to_vec(&stream[0]["body"]).unwrap()),
                Ok(Event::Waiting)
            );
            assert_eq!(
                decode_event(&serde_json::to_vec(&stream[1]["body"]).unwrap()),
                Ok(Event::Failed {
                    reason: expected,
                    missing_scopes: Vec::new(),
                    message: None,
                })
            );
            assert_eq!(stream[2]["frame"], "StreamEnd");
        }
        let done = &samples["login.watch"]["done_with_notes"][1]["body"];
        assert!(matches!(decode_event(&serde_json::to_vec(done).unwrap()),
            Ok(Event::Done { id, notes, .. }) if id == "apikey:cloudflare-workers-ai" && notes == [Note::KeyCheckIncomplete]));
        let done = &samples["login.watch"]["done_without_notes"][1]["body"];
        assert!(
            matches!(decode_event(&serde_json::to_vec(done).unwrap()), Ok(Event::Done { notes, .. }) if notes.is_empty())
        );
        assert_eq!(
            decode_event(br#"{"event":"failed","reason":"future"}"#),
            Ok(Event::Failed {
                reason: Failure::Unknown,
                missing_scopes: Vec::new(),
                message: None,
            })
        );
        assert_eq!(decode_event(br#"{"event":"future"}"#), Ok(Event::Unknown));
    }

    fn safety_samples() -> Value {
        serde_json::from_slice(fixture_bytes!(
            "vault-safety-settings-v1/vault-safety-settings.json"
        ))
        .unwrap()
    }

    #[test]
    fn the_catalog_offers_the_media_choice_only_on_the_rows_the_vault_asks_about() {
        let samples = safety_samples();
        let asked = &samples["login.providers"]["ask"];
        assert_eq!(
            encoded(providers_request()),
            json!({"method":"login.providers", "params":asked["params"]})
        );
        let body = &asked["reply"]["body"];
        let marked: Vec<&str> = body["result"]["providers"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row.get("media_choice").is_some())
            .map(|row| row["id"].as_str().unwrap())
            .collect();
        assert_eq!(marked.len(), 77);
        for reply in [body.clone(), body["result"].clone()] {
            let entries = decode_providers(&serde_json::to_vec(&reply).unwrap()).unwrap();
            let offered: Vec<&str> = entries
                .iter()
                .filter(|entry| entry.media_choice)
                .map(|entry| entry.id.as_str())
                .collect();
            assert_eq!(offered, marked);
            assert!(
                entries
                    .iter()
                    .filter(|entry| entry.media_choice)
                    .all(|entry| entry.mode == ProviderMode::Key)
            );
            assert!(offered.contains(&"apikey:openai"));
        }

        // At "automatic" no row offers the choice.
        let automatic = &samples["login.providers"]["automatic"]["reply"]["body"];
        let entries = decode_providers(&serde_json::to_vec(automatic).unwrap()).unwrap();
        assert_eq!(entries.len(), 380);
        assert!(entries.iter().all(|entry| !entry.media_choice));

        // A value this app can't read offers no choice and keeps the row.
        for odd in [json!("yes"), json!(null), json!(1)] {
            let mut reply = body.clone();
            let row = reply["result"]["providers"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|row| row["id"] == "apikey:openai")
                .unwrap();
            row["media_choice"] = odd;
            let entries = decode_providers(&serde_json::to_vec(&reply).unwrap()).unwrap();
            assert_eq!(entries.len(), 380);
            let openai = entries
                .iter()
                .find(|entry| entry.id == "apikey:openai")
                .unwrap();
            assert!(!openai.media_choice);
        }
    }

    #[test]
    fn a_key_session_sends_the_recorded_media_answer_and_reads_a_dropped_group() {
        let samples = safety_samples();
        for (case, media, notes) in [
            ("media_true", true, vec![]),
            ("media_false", false, vec![Note::MediaDropped]),
        ] {
            let session = &samples["key_session"][case];
            let start = &session["login.start"];
            assert_eq!(
                encoded(start_request(Start::Add {
                    provider: "openai",
                    id: start["params"]["id"].as_str().unwrap(),
                    device: false,
                    account_id: None,
                    media: Some(media),
                })),
                json!({"method":"login.start", "params":start["params"]})
            );
            let started =
                decode_start(&serde_json::to_vec(&start["reply"]["body"]).unwrap()).unwrap();
            assert_eq!(started.mode, Mode::Key);
            let watch = &session["login.watch"];
            assert_eq!(
                encoded(watch_request(&started.session)),
                json!({"method":"login.watch", "params":watch["params"]})
            );
            let replies = watch["replies"].as_array().unwrap();
            assert_eq!(
                decode_event(&serde_json::to_vec(&replies[0]["body"]).unwrap()),
                Ok(Event::Waiting)
            );
            assert!(matches!(
                decode_event(&serde_json::to_vec(&replies[1]["body"]).unwrap()),
                Ok(Event::Done { notes: read, .. }) if read == notes
            ));
            assert_eq!(replies[2]["frame"], "StreamEnd");
            assert_eq!(
                decode_ack(
                    &serde_json::to_vec(&session["login.complete"]["reply"]["body"]).unwrap()
                ),
                Ok(())
            );
        }
    }

    fn connect_media_samples() -> Value {
        serde_json::from_slice(fixture_bytes!("connect-media-v1/connect-media.json")).unwrap()
    }

    /// A new key a connection card opens sends the person's answer with the
    /// card's reference and the key row's id. For a no, the watch reports
    /// that the vault left the key out of voice and media (`media_dropped`).
    #[test]
    fn a_cards_key_session_sends_the_recorded_media_answer_with_its_reference() {
        let samples = connect_media_samples();
        assert_eq!(samples["v"], "ck-connect-media-samples/v1");
        for (case, media, notes) in [
            ("media_true", true, vec![]),
            ("media_false", false, vec![Note::MediaDropped]),
        ] {
            let session = &samples["key_session"][case];
            let start = &session["login.start"];
            assert_eq!(
                encoded(start_request(Start::ConnectKey {
                    provider: "openai",
                    connect_ref: start["params"]["connect_ref"].as_str().unwrap(),
                    id: "apikey:openai",
                    media: Some(media),
                })),
                json!({"method":"login.start", "params":start["params"]}),
                "{case}"
            );
            assert_eq!(start["reply"]["frame"], "Response");
            let started =
                decode_start(&serde_json::to_vec(&start["reply"]["body"]).unwrap()).unwrap();
            assert_eq!(started.mode, Mode::Key);
            let watch = &session["login.watch"];
            assert_eq!(
                encoded(watch_request(&started.session)),
                json!({"method":"login.watch", "params":watch["params"]})
            );
            let replies = watch["replies"].as_array().unwrap();
            assert_eq!(
                decode_event(&serde_json::to_vec(&replies[0]["body"]).unwrap()),
                Ok(Event::Waiting)
            );
            assert!(
                matches!(
                    decode_event(&serde_json::to_vec(&replies[1]["body"]).unwrap()),
                    Ok(Event::Done { id, notes: read, .. }) if id == "apikey:openai" && read == notes
                ),
                "{case}"
            );
            assert_eq!(replies[2]["frame"], "StreamEnd");
            let complete = &session["login.complete"];
            let (_, _, body) = crate::wire::sealed::SecretText::new(
                complete["params"]["key"].as_str().unwrap().into(),
            )
            .encode_login_complete(&started.session, crate::wire::sealed::LoginSubmission::Key)
            .unwrap();
            assert_eq!(
                serde_json::from_slice::<Value>(body.as_ref()).unwrap(),
                json!({"method":"login.complete", "params":complete["params"]})
            );
            assert_eq!(
                decode_ack(&serde_json::to_vec(&complete["reply"]["body"]).unwrap()),
                Ok(())
            );
        }
    }

    /// The vault refuses `media: null`; no start this app builds carries it:
    /// a start with no answer leaves `media` out.
    #[test]
    fn no_start_sends_a_null_media_answer_and_the_vault_refuses_one() {
        let refused = &connect_media_samples()["login.start"]["media_null"];
        assert_eq!(refused["params"]["media"], Value::Null);
        assert_eq!(
            decode_start(&serde_json::to_vec(&refused["reply"]["body"]).unwrap()),
            Err(ReplyError::Refused {
                code: RefusalCode::InvalidParams,
                has_message: true
            })
        );
        for start in [
            Start::Connect { provider: "notion" },
            Start::ConnectKey {
                provider: "openai",
                id: "apikey:openai",
                connect_ref: "install:media-null",
                media: None,
            },
            Start::Add {
                provider: "openai",
                id: "apikey:openai",
                device: false,
                account_id: None,
                media: None,
            },
            Start::Replace {
                id: "apikey:openai",
                synced: None,
            },
        ] {
            let params = encoded(start_request(start.clone()))["params"].clone();
            assert!(params.get("media").is_none(), "{start:?}");
        }
        // Even when the vault decides about media, this is a key creation.
        assert_eq!(
            encoded(start_request(Start::ConnectKey {
                provider: "openai",
                id: "apikey:openai",
                connect_ref: "install:media-null",
                media: None,
            })),
            json!({"method":"login.start", "params":{"provider":"openai", "id":"apikey:openai", "replace":false, "connect_ref":"install:media-null"}})
        );
    }
}
