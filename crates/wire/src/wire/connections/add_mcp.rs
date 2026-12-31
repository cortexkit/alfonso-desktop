//! `connections.add_mcp`: adds a server the person names by its exact
//! address to Service Connections on this computer, with the Alfonsos the
//! person picked to use it. Service Connections asks this computer's own
//! check before it adds anything, so the call waits as long as that check
//! may ([`options`]). It is never sent to a paired computer.
//!
//! The server is reached in one of three ways ([`Auth`]): a sign-in through
//! the browser, which Service Connections then waits for at the exact
//! address; a key the vault keeps under a name tied to that address
//! ([`key_name`]), sent in one header; or nothing at all. Only the key's
//! vault id and the header's name travel in the request, never the key.
//!
//! Pinned by `fixtures/connections-app-v1.17`: `mcp-add.json`,
//! `mcp-add-two-picks.json` and `mcp-add-refusals.json`. A success body is
//! read bare, as recorded, or wrapped in `{"result": …}`; a refusal as an
//! error frame or as `{"error": …}` in the body, as for the overview. A
//! body is read member by member, never through a map that keeps only one
//! of two members of the same name: an answer that names a member twice,
//! holds a success beside a refusal, or holds members beside its wrapping
//! settles nothing, and the add's outcome stays unknown.
//!
//! Nothing the person typed and nothing Service Connections wrote goes to
//! the log: only the refusal codes this app knows by name.

use std::collections::HashSet;
use std::fmt;
use std::marker::PhantomData;

use occipital_registry::canon::canonicalize;
use serde::de::{self, Deserialize, Deserializer, IgnoredAny, MapAccess, Visitor};
use serde_json::{Map, Value, json};
use sha2::{Digest as _, Sha256};
use subc_client_rs::{CallError, CallOptions};

use super::{Connection, MODULE_ID, Overview};
use crate::wire::login::server;
use crate::wire::{Op, Request, maybe_sent, not_offered, out_of_reach};

/// The longest address Service Connections takes, in UTF-8 bytes.
pub const MAX_ADDRESS_BYTES: usize = 2048;
/// The most Unicode scalar values a server's name may have.
pub const MAX_NAME_CHARS: usize = 64;
/// The start of the vault's name for the key of an added server.
pub const KEY_PREFIX: &str = "mcp-remote:";
/// The start of the vault's id of any API key, before the key's name.
const APIKEY_PREFIX: &str = "apikey:";

/// Whether `address` may be added: an address a sign-in may be started for
/// ([`server::admissible`]), at most 2,048 bytes, with no backslash and no
/// U+061C (the Arabic letter mark). An address parser reads a backslash as a
/// slash, so `https://a.test\b.test/` reaches `a.test` while it reads as if
/// it named another host; the letter mark can make the text read in an
/// order that hides which server it names. Sign-ins to servers that were
/// not added here keep the wider rule.
pub fn address_ok(address: &str) -> bool {
    address.len() <= MAX_ADDRESS_BYTES
        && server::admissible(address)
        && !address.contains(['\\', '\u{061c}'])
}

/// Whether `name` may name an added server: 1 to 64 Unicode scalar values,
/// with no space at either end, since the name is sent as typed and never
/// trimmed or otherwise changed, and with no control character and no
/// character that changes the order or the lines text reads in.
pub fn name_ok(name: &str) -> bool {
    (1..=MAX_NAME_CHARS).contains(&name.chars().count())
        && name.trim() == name
        && !name.chars().any(crate::wire::disguises_text)
}

/// Whether `name` may name the header a key is sent in: a nonempty HTTP
/// token, as RFC 9110 spells it (`tchar`). Its letter case is kept as typed.
pub fn header_name_ok(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte))
}

/// The vault's name for the key of the server at `address`: `mcp-remote:`
/// and the address's [`server::address_label`], the rule a new sign-in's id
/// follows too. The digits of the whole address tie the key to that one
/// address, so a key entered for one server is never sent to another. None
/// for an address that may not be added ([`address_ok`]).
pub fn key_name(address: &str) -> Option<String> {
    if !address_ok(address) {
        return None;
    }
    Some(format!("{KEY_PREFIX}{}", server::address_label(address)?))
}

/// The vault's id of that key once it is made, `apikey:` and its
/// [`key_name`]: the only credential an add of `address` may name.
pub fn credential_id(address: &str) -> Option<String> {
    Some(format!("{APIKEY_PREFIX}{}", key_name(address)?))
}

/// How the added server is reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Auth<'a> {
    /// Through a sign-in in the browser, which the person starts separately
    /// once the server is added (`auth: oauth`). The add starts none.
    Browser,
    /// With the key the vault keeps as `credential_id`, sent in the header
    /// `header_name` (`auth: key`).
    Key {
        header_name: &'a str,
        credential_id: &'a str,
    },
    /// With no sign-in at all (`auth: none`).
    Anonymous,
}

/// One add, as the person reviewed it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Add<'a> {
    /// The server's name, exactly as typed.
    pub name: &'a str,
    /// The server's exact address, sent byte for byte.
    pub url: &'a str,
    pub auth: Auth<'a>,
    /// The ids of the Alfonsos picked to use the server. None picked is a
    /// valid choice.
    pub picks: &'a [String],
}

/// Why this app refuses to build an add, before anything is sent: Service
/// Connections would refuse it, or it would tie a key to another address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Invalid {
    /// The address may not be added ([`address_ok`]).
    Address,
    /// The name breaks [`name_ok`].
    Name,
    /// A pick is empty or picked twice.
    Picks,
    /// The header breaks [`header_name_ok`].
    HeaderName,
    /// The key isn't the one kept for this address ([`credential_id`]).
    Credential,
    /// A local server's slug breaks [`slug_ok`], or its digest
    /// [`digest_ok`].
    Server,
}

/// The add `add` as a request, or why it may not be sent. The parameters
/// are exactly the recorded ones, in their recorded order; `header_name`
/// and `credential_id` are sent for a key alone.
pub fn request(add: &Add<'_>) -> Result<Request, Invalid> {
    if !address_ok(add.url) {
        return Err(Invalid::Address);
    }
    if !name_ok(add.name) {
        return Err(Invalid::Name);
    }
    let mut picked = HashSet::new();
    if !add
        .picks
        .iter()
        .all(|id| !id.is_empty() && picked.insert(id.as_str()))
    {
        return Err(Invalid::Picks);
    }
    let mut params = Map::new();
    match add.auth {
        Auth::Browser => {
            params.insert("auth".into(), json!("oauth"));
        }
        Auth::Key {
            header_name,
            credential_id: key,
        } => {
            if !header_name_ok(header_name) {
                return Err(Invalid::HeaderName);
            }
            if credential_id(add.url).as_deref() != Some(key) {
                return Err(Invalid::Credential);
            }
            params.insert("auth".into(), json!("key"));
            params.insert("credential_id".into(), json!(key));
            params.insert("header_name".into(), json!(header_name));
        }
        Auth::Anonymous => {
            params.insert("auth".into(), json!("none"));
        }
    }
    params.insert("name".into(), json!(add.name));
    params.insert("picks".into(), json!(add.picks));
    params.insert("url".into(), json!(add.url));
    Ok(crate::wire::request(
        Op::ConnectionsAddMcp,
        &Value::Object(params),
    ))
}

/// Whether `slug` may name a local server, or the name an adopted local
/// server takes: words of lowercase ASCII letters and digits joined by
/// single hyphens, at most 64 characters in all.
pub fn slug_ok(slug: &str) -> bool {
    slug.len() <= MAX_NAME_CHARS
        && slug.split('-').all(|word| {
            !word.is_empty()
                && word
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        })
}

/// Whether `digest` is a settings entry's digest as Service Connections
/// takes it: 64 lowercase hexadecimal digits (SHA-256).
pub fn digest_ok(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// The digest an add names the local server's settings entry `entry` by, as
/// the adapter computes it (`fixtures/mcp-server-entry-v1`): the lowercase
/// SHA-256 of the RFC 8785 JSON of the entry's `command`, `args`, `env` and,
/// when it has one, `cwd`. `args` and `env` are always in it, empty when the
/// entry names none. Nothing else is, so two entries that differ only in
/// their sandbox have the same digest. None for an entry without a program,
/// or one that has no RFC 8785 form.
pub fn server_digest(entry: &Value) -> Option<String> {
    let mut program = Map::new();
    program.insert("command".into(), entry.get("command")?.clone());
    let or_empty = |member: &str, empty: Value| entry.get(member).cloned().unwrap_or(empty);
    program.insert("args".into(), or_empty("args", json!([])));
    program.insert("env".into(), or_empty("env", json!({})));
    if let Some(cwd) = entry.get("cwd") {
        program.insert("cwd".into(), cwd.clone());
    }
    let canonical = canonicalize(&serde_json::to_vec(&program).ok()?).ok()?;
    Some(hex::encode(Sha256::digest(canonical)))
}

/// One add of a program already in the local adapter's settings, as the
/// person reviewed it (`fixtures/connections-local-mcp-v1.6/adopt.json`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Adopt<'a> {
    /// The name the added server takes ([`name_ok`]).
    pub name: &'a str,
    /// The server's slug in the adapter's settings.
    pub server: &'a str,
    /// The digest of the settings entry the person reviewed.
    pub server_digest: &'a str,
    /// The ids of the Alfonsos picked to use the server. None picked is a
    /// valid choice, and then the add asks nothing.
    pub picks: &'a [String],
}

/// The adopt `adopt` as a request, or why it may not be sent. The
/// parameters are exactly the recorded ones: `name`, `picks`, `server` and
/// `server_digest`, and never an address.
pub fn adopt_request(adopt: &Adopt<'_>) -> Result<Request, Invalid> {
    if !slug_ok(adopt.server) || !digest_ok(adopt.server_digest) {
        return Err(Invalid::Server);
    }
    if !name_ok(adopt.name) {
        return Err(Invalid::Name);
    }
    let mut picked = HashSet::new();
    if !adopt
        .picks
        .iter()
        .all(|id| !id.is_empty() && picked.insert(id.as_str()))
    {
        return Err(Invalid::Picks);
    }
    Ok(crate::wire::request(
        Op::ConnectionsAddMcp,
        &json!({
            "name": adopt.name,
            "picks": adopt.picks,
            "server": adopt.server,
            "server_digest": adopt.server_digest,
        }),
    ))
}

/// What an adopt's call came to. A success needs a nonempty
/// `connection_id` in the state `pending`, as a server reached with no
/// sign-in starts in.
pub fn adopt_reply(reply: Result<Vec<u8>, CallError>) -> Outcome {
    self::reply(Auth::Anonymous, reply)
}

/// How long an add waits: Service Connections may wait 290 seconds for this
/// computer's check, and given up sooner, an add the person is still
/// confirming would be said to be lost.
pub fn options() -> CallOptions {
    crate::wire::operation_options(Op::ConnectionsAddMcp, crate::wire::call_options(), None)
}

/// The server Service Connections added.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Added {
    /// Never empty. With the exact address and `origin: added`, it names the
    /// added server's row in the overview ([`seen`]).
    pub connection_id: String,
}

/// Why Service Connections added nothing, in its answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The person declined this computer's check (`outcome: declined`).
    Declined,
    /// The exact address was added before (`server_already_added`), as the
    /// connection `connection_id` when the refusal names it. This add's
    /// name and picks were not applied.
    AlreadyAdded { connection_id: Option<String> },
    /// An Alfonso among the picks is not in the fleet (`unknown_agent`).
    UnknownAgent,
    /// This computer couldn't confirm the add
    /// (`operator_confirmation_unavailable`).
    ConfirmationUnavailable,
    /// Service Connections didn't take the request (`invalid_request`), as
    /// when the vault lists no active API key under the request's id.
    InvalidRequest,
    /// Service Connections isn't running right now (`module_reloading`,
    /// `module_warming`).
    NotRunning,
    /// Service Connections on this computer is older than adding servers.
    TooOld,
    /// The local adapter's settings no longer hold the server
    /// (`server_not_configured`).
    ServerNotConfigured,
    /// The local server's settings entry is not the one reviewed
    /// (`server_changed`).
    ServerChanged,
    /// The program that runs local servers couldn't be used
    /// (`adapter_unavailable`); a fresh press may try again.
    AdapterUnavailable,
    /// The program that runs local servers answered wrongly
    /// (`adapter_protocol_error`).
    AdapterProtocolError,
    /// Another added server already holds the name (`server_name_in_use`).
    NameInUse,
    /// A local server can be added only from the computer that runs it
    /// (`local_server_needs_this_computer`).
    NeedsThisComputer,
    /// Another refusal.
    Other,
}

/// What an add came to. Only [`Outcome::Uncertain`] leaves open whether the
/// server was added.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Added: the answer names the server, in the state its way of being
    /// reached starts in (waiting for the browser sign-in, or pending for a
    /// key or none).
    Added(Added),
    /// Service Connections answered, and added nothing.
    Refused(Refusal),
    /// No answer came, one this app can't read, or a success that doesn't
    /// match the request: the server may have been added or not.
    Uncertain,
    /// The request never left this computer, so nothing was added. `words`
    /// say why, for the person; the client's own wording goes to the log.
    NotSent { words: String },
}

/// What the add's call came to, for an add reached as `auth`. A success
/// needs a nonempty `connection_id` and the state `auth` starts in:
/// `auth_required` for a browser sign-in, `pending` for a key or none.
pub fn reply(auth: Auth<'_>, reply: Result<Vec<u8>, CallError>) -> Outcome {
    match reply {
        Ok(body) => answered(auth, &body),
        Err(CallError::Module(refusal)) => {
            let named = refusal
                .detail
                .as_ref()
                .and_then(|detail| detail.get("connection_id"));
            Outcome::Refused(refused(&refusal.code, named))
        }
        Err(error) => {
            let words = out_of_reach(MODULE_ID, &error);
            if maybe_sent(&error) {
                uncertain("no answer, and it may have been sent")
            } else {
                Outcome::NotSent { words }
            }
        }
    }
}

/// What an answer body came to. Only one settles the add: a refusal alone,
/// `outcome: declined` alone, or a nonempty `connection_id` with the state
/// `auth` starts in and nothing else this app decides by.
fn answered(auth: Auth<'_>, body: &[u8]) -> Outcome {
    let Ok(Object(outer)) = serde_json::from_slice::<Object<Answer>>(body) else {
        return uncertain("an answer this app cannot read, or one naming a member twice");
    };
    // Service Connections wraps the body in `{"result": …}` on the surface
    // it serves this app; the samples hold it bare. A member this app
    // decides by beside the wrapping is a second answer.
    let answer = match outer {
        Answer {
            result: Some(inner),
            connection_id: None,
            state: None,
            outcome: None,
            error: None,
        } => *inner,
        Answer {
            result: Some(_), ..
        } => return uncertain("an answer both wrapped and bare"),
        bare => bare,
    };
    let starts_in = match auth {
        Auth::Browser => "auth_required",
        Auth::Key { .. } | Auth::Anonymous => "pending",
    };
    match answer {
        Answer {
            result: None,
            connection_id: None,
            state: None,
            outcome: None,
            error:
                Some(Fault {
                    code: Some(Value::String(code)),
                    detail,
                }),
        } => {
            let named = detail.and_then(|detail| detail.connection_id);
            Outcome::Refused(refused(&code, named.as_ref()))
        }
        Answer {
            result: None,
            connection_id: None,
            state: None,
            outcome: Some(Value::String(outcome)),
            error: None,
        } if outcome == "declined" => {
            crate::log_line!("{}: declined", Op::ConnectionsAddMcp.name());
            Outcome::Refused(Refusal::Declined)
        }
        Answer {
            result: None,
            connection_id: Some(Value::String(id)),
            state: Some(Value::String(state)),
            outcome: None,
            error: None,
        } if !id.is_empty() && state == starts_in => Outcome::Added(Added { connection_id: id }),
        _ => uncertain("an answer that neither confirms nor rules out the add"),
    }
}

/// One JSON object, read member by member into `T`. Anything but an object
/// is refused, and so is an object that names any member twice: a map
/// would keep one of the two values, and the answer would read as whichever
/// came last.
struct Object<T>(T);

/// The members of one object of an add's answer.
trait Members: Default {
    /// Reads the member `key`'s value from `map`, or skips it when nothing
    /// is decided by it.
    fn member<'de, A: MapAccess<'de>>(&mut self, key: &str, map: &mut A) -> Result<(), A::Error>;
}

impl<'de, T: Members> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Read<T>(PhantomData<T>);

        impl<'de, T: Members> Visitor<'de> for Read<T> {
            type Value = Object<T>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("an object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Object<T>, A::Error> {
                let mut named = HashSet::new();
                let mut members = T::default();
                while let Some(key) = map.next_key::<String>()? {
                    if !named.insert(key.clone()) {
                        return Err(de::Error::custom("a member named twice"));
                    }
                    members.member(&key, &mut map)?;
                }
                Ok(Object(members))
            }
        }

        deserializer.deserialize_map(Read(PhantomData))
    }
}

/// One level of an add's answer: the body, or the `{"result": …}` around
/// it. Each member is kept when it is there at all, `null` included, so a
/// member that shouldn't be there is never mistaken for one left out.
#[derive(Default)]
struct Answer {
    result: Option<Box<Answer>>,
    connection_id: Option<Value>,
    state: Option<Value>,
    outcome: Option<Value>,
    error: Option<Fault>,
}

impl Members for Answer {
    fn member<'de, A: MapAccess<'de>>(&mut self, key: &str, map: &mut A) -> Result<(), A::Error> {
        match key {
            "result" => self.result = Some(Box::new(map.next_value::<Object<Self>>()?.0)),
            "connection_id" => self.connection_id = Some(map.next_value()?),
            "state" => self.state = Some(map.next_value()?),
            "outcome" => self.outcome = Some(map.next_value()?),
            "error" => self.error = Some(map.next_value::<Object<Fault>>()?.0),
            _ => {
                map.next_value::<IgnoredAny>()?;
            }
        }
        Ok(())
    }
}

/// A refusal in the body, `{code, message, detail}`. Its message is never
/// read.
#[derive(Default)]
struct Fault {
    code: Option<Value>,
    detail: Option<Detail>,
}

impl Members for Fault {
    fn member<'de, A: MapAccess<'de>>(&mut self, key: &str, map: &mut A) -> Result<(), A::Error> {
        match key {
            "code" => self.code = Some(map.next_value()?),
            "detail" => {
                self.detail = map
                    .next_value::<Option<Object<Detail>>>()?
                    .map(|detail| detail.0);
            }
            _ => {
                map.next_value::<IgnoredAny>()?;
            }
        }
        Ok(())
    }
}

/// What a refusal's `detail` names: the connection already at the address.
#[derive(Default)]
struct Detail {
    connection_id: Option<Value>,
}

impl Members for Detail {
    fn member<'de, A: MapAccess<'de>>(&mut self, key: &str, map: &mut A) -> Result<(), A::Error> {
        if key == "connection_id" {
            self.connection_id = Some(map.next_value()?);
        } else {
            map.next_value::<IgnoredAny>()?;
        }
        Ok(())
    }
}

/// The refusal Service Connections' `code` means, written to the log, with
/// `connection_id`, the connection its detail names. Only a code this app
/// knows is named in the log: another may hold anything.
fn refused(code: &str, connection_id: Option<&Value>) -> Refusal {
    let (refusal, named) = match code {
        "server_already_added" => (
            Refusal::AlreadyAdded {
                connection_id: connection_id
                    .and_then(Value::as_str)
                    .filter(|id| !id.is_empty())
                    .map(str::to_owned),
            },
            "server_already_added",
        ),
        "unknown_agent" => (Refusal::UnknownAgent, "unknown_agent"),
        "operator_confirmation_unavailable" => (
            Refusal::ConfirmationUnavailable,
            "operator_confirmation_unavailable",
        ),
        "invalid_request" => (Refusal::InvalidRequest, "invalid_request"),
        "module_reloading" => (Refusal::NotRunning, "module_reloading"),
        "module_warming" => (Refusal::NotRunning, "module_warming"),
        "server_not_configured" => (Refusal::ServerNotConfigured, "server_not_configured"),
        "server_changed" => (Refusal::ServerChanged, "server_changed"),
        "adapter_unavailable" => (Refusal::AdapterUnavailable, "adapter_unavailable"),
        "adapter_protocol_error" => (Refusal::AdapterProtocolError, "adapter_protocol_error"),
        "server_name_in_use" => (Refusal::NameInUse, "server_name_in_use"),
        "local_server_needs_this_computer" => (
            Refusal::NeedsThisComputer,
            "local_server_needs_this_computer",
        ),
        _ if not_offered(code) => (Refusal::TooOld, "an operation it doesn’t offer"),
        _ => (Refusal::Other, "a code this app doesn’t know"),
    };
    crate::log_line!("{}: refused ({named})", Op::ConnectionsAddMcp.name());
    refusal
}

/// [`Outcome::Uncertain`], with `why` in the log.
fn uncertain(why: &str) -> Outcome {
    crate::log_line!("{}: not confirmed: {why}", Op::ConnectionsAddMcp.name());
    Outcome::Uncertain
}

/// What an overview shows of the server one add answered for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen<'a> {
    /// The one row holding the add's `connection_id`, added at the exact
    /// address, with no other added row at that address.
    Row(&'a Connection),
    /// An added row at the exact address under another `connection_id`:
    /// the server was removed and added again, or replaced. The add's own
    /// server is gone even if a row with its id is listed beside it.
    Replaced,
    /// More than one row holds the add's `connection_id`, so the overview
    /// can't say which of them, if any, is the add's server. It neither
    /// identifies the server nor shows it removed, and nothing may follow
    /// from it as if it did.
    Ambiguous,
    /// No row holds the add's `connection_id`, or the one that does isn't
    /// added at the exact address. Before the add's row was first seen, it
    /// isn't listed yet; after, it was removed.
    Missing,
}

/// What `overview` shows of the server added as `connection_id` at exactly
/// `url`. The three together name it: the address and `origin: added` alone
/// prove only that some added server is at that address, and a removed
/// server's id may come back for a later add. Rows not added by their
/// address are never this add's, whatever their address. A row is never
/// chosen by its place in the list: when two rows hold the id, neither is
/// the add's server.
pub fn seen<'a>(overview: &'a Overview, connection_id: &str, url: &str) -> Seen<'a> {
    let rows = &overview.connections;
    if rows.iter().any(|row| {
        row.added() && row.url.as_deref() == Some(url) && row.connection_id != connection_id
    }) {
        return Seen::Replaced;
    }
    let mut holders = rows.iter().filter(|row| row.connection_id == connection_id);
    match (holders.next(), holders.next()) {
        (Some(_), Some(_)) => Seen::Ambiguous,
        (Some(row), None) if row.added() && row.url.as_deref() == Some(url) => Seen::Row(row),
        _ => Seen::Missing,
    }
}

/// Whether `overview` lists a server added at exactly `url`, whichever add
/// put it there. After an add whose outcome is unknown, it says the server
/// is in the person's list without saying that add put it there.
pub fn in_list(overview: &Overview, url: &str) -> bool {
    overview
        .connections
        .iter()
        .any(|row| row.added() && row.url.as_deref() == Some(url))
}

#[cfg(test)]
mod tests;
