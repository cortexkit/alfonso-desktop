//! Service Connections' switch of which plugins installed on this computer
//! an Alfonso may use (`plugin_access.*`, served by the Plexus module on its
//! management surface): the list of every installed plugin with the
//! Alfonso's access to each; and turning one on or off. Service Connections
//! handles the computer check for a switch. Neither switch takes a request key. Pinned by
//! `fixtures/plugin-access-v1.8`, and the names of the plugins in the list by
//! `fixtures/plugin-access-v1.14`.
//!
//! Service Connections puts a refusal in the reply's body,
//! `{"error": {"code", "message"}}`, rather than in an error frame. Both
//! are read, and a body is read wrapped in `{"result": …}`, as the
//! management surface sends it, or bare.
//!
//! A plugin can also be turned on for all of the person's computers at once:
//! Service Connections says what to sign ([`prepare`]), the person signs it
//! here ([`crate::permission_sign::plugins`]), and [`grant_signed`] hands it
//! back. Pinned by `fixtures/shared-permissions-writing-v1.1-pretag`, and the
//! record that such a row names by
//! `fixtures/shared-permissions-writing-v1.2`.

use serde::Deserialize;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::agent_details::Request;
use super::{
    Op, log_write_refusal, log_write_refusal_parts, maybe_sent, out_of_reach, read_refusal,
    result_or_bare, transient_refusal,
};

const MODULE_ID: &str = "plexus";
/// What the list is, in a failed read's words.
const WHAT: &str = "the installed plugins";

/// The list of every plugin installed on this computer, with `agent`'s
/// access to each.
pub fn list(agent: &str) -> Request {
    Request::new(Op::PluginAccessList, agent, json!({ "agent_id": agent }))
}

/// Lets `agent` use the installed plugin `package`, once the person has
/// passed this computer's check. A plugin served by a local server (a
/// program on this computer) names `server_digest`, the digest of the
/// server's settings entry the person saw, so a program changed since is
/// refused; a plugin served from an address names none.
pub fn grant(agent: &str, package: &str, server_digest: Option<&str>) -> Request {
    let mut params = json!({ "agent_id": agent, "package": package });
    if let Some(digest) = server_digest {
        params["server_digest"] = json!(digest);
    }
    Request::new(Op::PluginAccessGrant, agent, params)
}

/// Asks what the person would sign so that `agent` may use the installed
/// plugin `package` on all of their computers. Service Connections keeps
/// nothing of it.
pub fn prepare(agent: &str, package: &str) -> Request {
    Request::new(
        Op::PluginAccessPrepare,
        agent,
        json!({ "agent_id": agent, "package": package }),
    )
}

/// Lets `agent` use the installed plugin `package` by the permission the
/// person signed, `container` in base64url. Service Connections asks nothing
/// more, and the same container answers like the first time however often it
/// comes.
pub fn grant_signed(agent: &str, package: &str, container: &str) -> Request {
    Request::new(
        Op::PluginAccessGrant,
        agent,
        json!({ "agent_id": agent, "package": package, "container_b64url": container }),
    )
}

/// Asks Service Connections to stop `agent` using the installed plugin `package`.
pub fn revoke(agent: &str, package: &str) -> Request {
    Request::new(
        Op::PluginAccessRevoke,
        agent,
        json!({ "agent_id": agent, "package": package }),
    )
}

/// An Alfonso's access to one installed plugin.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// It may not use the plugin.
    None,
    Granted,
    /// A state newer than this app, or none given.
    #[default]
    #[serde(other)]
    Other,
}

/// One installed plugin and an Alfonso's access to it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Access {
    /// The plugin's package, `@scope/name`, which names it in every call.
    pub package: String,
    /// A row that leaves its state out reads as [`State::Other`]: the page
    /// still shows the plugin, with a switch the person can't change, rather
    /// than claim it is off.
    #[serde(default)]
    pub state: State,
    /// Whether that access comes from a permission that counts on several of
    /// the person's computers.
    #[serde(default)]
    pub shared: bool,
    /// The plugin's name for people, from its package. None from a Service
    /// Connections that doesn't name its rows, and for a plugin installed
    /// before packages had a name.
    #[serde(default, deserialize_with = "title")]
    pub title: Option<String>,
    /// The signed record a shared access comes from. None for access on this
    /// computer alone, from an earlier Service Connections, and while the
    /// computer can't read its signed records.
    #[serde(default, rename = "fleet", deserialize_with = "record")]
    pub record: Option<Record>,
}

/// The signed record of a permission that counts on several computers, as
/// both the plugin's row and the Permissions row of that access name it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Record {
    pub grant_id: String,
    /// The one permission meant among those of the record.
    pub row_key: String,
    /// The ids of the computers it counts on.
    pub computers: Vec<String>,
}

/// A row's title, where it has words. One of another kind is no title, and
/// doesn't make the list unreadable.
fn title<'de, D: serde::Deserializer<'de>>(row: D) -> Result<Option<String>, D::Error> {
    let title = Value::deserialize(row)?;
    let title = title.as_str().map(str::trim);
    Ok(title.filter(|title| !title.is_empty()).map(str::to_owned))
}

/// A row's record, whole or not at all: one that can't be read names nothing,
/// and doesn't make the list unreadable.
fn record<'de, D: serde::Deserializer<'de>>(row: D) -> Result<Option<Record>, D::Error> {
    let record = Value::deserialize(row)?;
    Ok(serde_json::from_value(record).ok())
}

/// The list's answer. `plugins` has no default: an answer without the list
/// says nothing about what is installed, and an empty list would read as
/// no plugin installed at all.
#[derive(Deserialize)]
struct Listed {
    plugins: Vec<Access>,
}

/// The refusal in a reply's body, if it holds one: its code, message and
/// detail.
pub(crate) fn body_refusal(value: &Value) -> Option<(&str, &str, Option<&Value>)> {
    let error = value.get("error")?;
    let words = |key| error.get(key).and_then(Value::as_str).unwrap_or_default();
    Some((words("code"), words("message"), error.get("detail")))
}

/// The request member a refusal names as wrong: beside the code in a body's
/// refusal, or in an error frame's detail.
fn refused_field<'a>(error: Option<&'a Value>, detail: Option<&'a Value>) -> Option<&'a str> {
    error
        .and_then(|error| error.get("field"))
        .or_else(|| detail.and_then(|detail| detail.get("field")))
        .and_then(Value::as_str)
}

/// A list body, or the refusal it holds, in words for the person.
pub fn listed(body: &[u8]) -> Result<Vec<Access>, String> {
    let unreadable = || {
        crate::log_line!("plugin access: a list this app cannot read");
        concat!(
            crate::module_name!(PLEXUS),
            " gave a list this app can\u{2019}t read."
        )
        .into()
    };
    let value = result_or_bare(body).map_err(|_| unreadable())?;
    if let Some((code, message, _)) = body_refusal(&value) {
        return Err(read_refusal(MODULE_ID, WHAT, code, message, false, None));
    }
    serde_json::from_value::<Listed>(value)
        .map(|listed| listed.plugins)
        .map_err(|_| unreadable())
}

/// What a list's call came to: the installed plugins, or why there is
/// nothing to show, in words for the person.
pub fn list_reply(reply: Result<Vec<u8>, CallError>) -> Result<Vec<Access>, String> {
    match reply {
        Ok(body) => listed(&body),
        Err(CallError::Module(refusal)) => Err(read_refusal(
            MODULE_ID,
            WHAT,
            &refusal.code,
            &refusal.message,
            false,
            None,
        )),
        Err(error) => Err(out_of_reach(MODULE_ID, &error)),
    }
}

/// Why a plugin wasn't switched, or may not have been.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The person declined this computer's check.
    Declined,
    /// Also covers an expired or interrupted prompt. The refusal doesn't
    /// establish whether the computer asked for verification.
    CheckIncomplete,
    /// The package has no reviewed plugin install on this computer.
    NotInstalled,
    /// The plugin's install changed while the check was open.
    InstallChanged,
    /// Service Connections doesn't know the Alfonso.
    UnknownAgent,
    /// Service Connections couldn't read the Alfonsos it would name in the
    /// check.
    FleetUnavailable,
    /// Service Connections couldn't write the change.
    NotWritten,
    /// Service Connections doesn't take the switch from where the call came.
    NotAdmitted,
    /// The plugin is served by a local server whose settings entry isn't the
    /// one the grant named (`server_changed`): the program changed since
    /// the person saw it, or since it was reviewed.
    ServerChanged,
    /// The plugin is served by a local server whose settings this app
    /// couldn't name: Service Connections asked for the digest the grant
    /// left out, or this app held the grant back because it had no digest
    /// to send.
    ServerUnchecked,
    /// Busy for now, and nothing was written.
    Busy,
    /// What the person would sign couldn't be prepared, or isn't exactly for
    /// this Alfonso and this plugin.
    NotPrepared,
    /// What the person signed doesn't count here any more: the plugin was
    /// updated since it was prepared.
    GrantChanged,
    /// Service Connections can't take the signed permission yet, for a reason
    /// that goes away by itself.
    NotYet,
    /// Another refusal, logged with its code.
    Other,
    /// The call never left this computer, in words for the person.
    Unreached(String),
    /// No answer came, or one this app can't read, so the plugin may have
    /// been switched. In words for the person.
    Unknown(String),
}

/// The refusal Service Connections answers `code` with.
fn refused_by(code: &str, detail: Option<&Value>, field: Option<&str>) -> Refusal {
    match code {
        "server_changed" => Refusal::ServerChanged,
        // A grant of a local server's plugin without its digest, recorded
        // as a malformed request that names the `server_digest` member.
        "missing_digest" => Refusal::ServerUnchecked,
        "invalid_request" if field == Some("server_digest") => Refusal::ServerUnchecked,
        "operator_confirmation_declined" => Refusal::Declined,
        "operator_confirmation_unavailable" => Refusal::CheckIncomplete,
        "plugin_not_installed" => Refusal::NotInstalled,
        "plugin_install_changed" => Refusal::InstallChanged,
        "unknown_agent" => Refusal::UnknownAgent,
        "fleet_unavailable" => Refusal::FleetUnavailable,
        "store_failure" => Refusal::NotWritten,
        "operator_authority_required" | "plugin_access_service_required" => Refusal::NotAdmitted,
        _ if transient_refusal(detail) => Refusal::Busy,
        _ => Refusal::Other,
    }
}

/// Why nothing could be prepared for a plugin, by the refusal of [`prepare`].
/// None when Service Connections doesn't know the operation, so that a plugin
/// is still turned on for this computer alone.
pub(crate) fn unprepared(code: &str, detail: Option<&Value>) -> Option<Refusal> {
    if super::not_offered(code) {
        return None;
    }
    crate::log_line!("plugin access: preparing a permission was refused: {code}");
    Some(match refused_by(code, detail, None) {
        Refusal::Other => Refusal::NotPrepared,
        known => known,
    })
}

/// What a [`grant_signed`] came to.
pub fn signed_reply(reply: Result<Vec<u8>, CallError>) -> Result<State, Refusal> {
    let refusal = |code: &str, later: bool| match code {
        "grant_changed" => Some(Refusal::GrantChanged),
        _ if later => Some(Refusal::NotYet),
        _ => None,
    };
    let own = match &reply {
        Ok(body) => result_or_bare(body).ok().and_then(|value| {
            let error = value.get("error")?;
            refusal(error["code"].as_str()?, error["retryable"] == true)
        }),
        Err(CallError::Module(error)) => {
            let later = error
                .detail
                .as_ref()
                .is_some_and(|it| it["retryable"] == true);
            refusal(&error.code, later)
        }
        Err(_) => None,
    };
    match own {
        Some(refusal) => {
            crate::log_line!("plugin access: a signed permission wasn't taken: {refusal:?}");
            Err(refusal)
        }
        None => switch_reply(Op::PluginAccessGrant, reply),
    }
}

/// The plugin's state the answer to `op` names, or the refusal its body
/// holds.
pub fn switched(op: Op, body: &[u8]) -> Result<State, Refusal> {
    #[derive(Deserialize)]
    struct Switched {
        state: State,
    }
    let unreadable = || {
        crate::log_line!("plugin access: a {} answer this app cannot read", op.name());
        Refusal::Unknown("The answer couldn\u{2019}t be read.".to_owned())
    };
    let value = result_or_bare(body).map_err(|_| unreadable())?;
    if let Some((code, message, detail)) = body_refusal(&value) {
        log_write_refusal_parts(MODULE_ID, op.name(), code, message, detail);
        let field = refused_field(value.get("error"), detail);
        return Err(refused_by(code, detail, field));
    }
    serde_json::from_value::<Switched>(value)
        .map(|switched| switched.state)
        .map_err(|_| unreadable())
}

/// What a switch's call (`op`) came to.
pub fn switch_reply(op: Op, reply: Result<Vec<u8>, CallError>) -> Result<State, Refusal> {
    match reply {
        Ok(body) => switched(op, &body),
        Err(CallError::Module(refusal)) => {
            log_write_refusal(MODULE_ID, op.name(), &refusal);
            Err(refused_by(
                &refusal.code,
                refusal.detail.as_ref(),
                refused_field(None, refusal.detail.as_ref()),
            ))
        }
        Err(error) if maybe_sent(&error) => Err(Refusal::Unknown(out_of_reach(MODULE_ID, &error))),
        Err(error) => Err(Refusal::Unreached(out_of_reach(MODULE_ID, &error))),
    }
}

#[cfg(test)]
mod tests;
