//! What Service Connections (the Plexus module) knows of the services
//! outside this computer, served to the app on its management surface:
//!
//! - `connections.overview {}`: every connection's health, each Alfonso's
//!   GitHub bot with the repositories it works in, and each web search
//!   provider with its searches this month and the monthly limit the person
//!   set, under one digest of the whole answer.
//! - `connections.watch {digest}`: a stream whose every frame names the
//!   overview's digest as it stands. The app reads the overview again when a
//!   frame names a digest it doesn't hold. The search counts are left out of
//!   the digest, so a frame may repeat the digest after a count changed.
//! - `search.set_monthly_limit {provider, limit}`: sets, replaces or clears
//!   (`limit: null`) one search provider's monthly limit, answering with the
//!   limit before and after.
//!
//! Pinned by `fixtures/connections-app-v1.4`. A refusal comes as an error
//! frame; a refusal in the body, `{"error": {"code", "message"}}`, as Service
//! Connections' other operations send it, is read too. A body is read wrapped
//! in `{"result": …}`, as the management surface sends it, or bare, as the
//! samples hold it.
//!
//! An overview may also list programs in the settings of the adapter that
//! runs local servers which no connection uses yet (`state: "not_added"`,
//! pinned by `fixtures/connections-local-mcp-v1.6`). [`Overview::not_added`]
//! lists these programs separately. They have no connection ID.
//!
//! Which GitHub repositories a project's Fonsos hear about is read in
//! [`coverage`].
//!
//! The tools a plugin's server lists through one connection are read and
//! changed in [`tools`]. A server the person names by its address is added
//! in [`add_mcp`]. Removing an added server, and accepting a local one whose
//! program changed, are in [`local_server`].

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::projects::review::Scope;
use super::{
    Op, Request, log_write_refusal, log_write_refusal_parts, maybe_sent, out_of_reach,
    read_refusal, request, result_or_bare, transient_refusal,
};

pub mod add_mcp;
pub mod ask_for_access;
pub mod bot;
pub mod coverage;
pub mod local_server;
pub mod sign_in_scopes;
pub mod tools;

/// The module, as the person knows it.
pub const MODULE_ID: &str = "plexus";
/// What the overview is, in a failed read's words for the log.
const WHAT: &str = "its connections";

/// The overview of every connection, bot and search provider.
pub fn overview() -> Request {
    request(Op::ConnectionsOverview, &json!({}))
}

/// The watch that names the overview's digest whenever it differs from
/// `digest`, the one the app holds.
pub fn watch(digest: &str) -> Request {
    request(Op::ConnectionsWatch, &json!({ "digest": digest }))
}

/// Sets the monthly limit of the search provider `provider` to `limit`
/// searches, or clears it with `None`.
pub fn set_monthly_limit(provider: &str, limit: Option<u64>) -> Request {
    request(
        Op::SearchSetMonthlyLimit,
        &json!({ "provider": provider, "limit": limit }),
    )
}

/// A connection's health, as Service Connections last found it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Health {
    /// Working.
    Active,
    /// Not checked yet.
    Pending,
    /// The last check failed, possibly because the service couldn't be
    /// reached. Service Connections checks it again by itself.
    Degraded,
    /// There is no usable sign-in, which can also be true on first install.
    AuthRequired,
    /// Switched off for good.
    Revoked,
    /// Switched off.
    Disabled,
    /// A state newer than this app, or none given: nothing is shown for it.
    #[default]
    #[serde(other)]
    Unknown,
}

/// One connection to an outside service.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Connection {
    pub connection_id: String,
    /// The reviewed connection name, absent on overviews from older modules.
    #[serde(default)]
    pub name: Option<String>,
    /// The account's display label, absent when the reference has no label.
    #[serde(default)]
    pub account: Option<String>,
    /// A short text for a person, only on rows that otherwise can't be told
    /// apart.
    #[serde(default, deserialize_with = "text_or_none")]
    pub purpose: Option<String>,
    /// The vault's id of the sign-in or key it uses, which names the row in
    /// Sign-ins & keys; `None` when it uses none the vault keeps. Never a
    /// secret.
    pub credential: Option<String>,
    /// The plugin package (`@scope/name`) whose connection this is; only a
    /// plugin's connection has one.
    pub plugin: Option<String>,
    /// Only newer overviews include the address of a plugin whose server
    /// lists its tools. Sign-ins distinguish the exact address, including
    /// letter case and the final slash, so keep the original string.
    pub url: Option<String>,
    /// How the connection came to be; `None` when the row names nothing,
    /// which means it was not added by its address.
    #[serde(default)]
    pub origin: Option<Origin>,
    /// What runs the server: [`ServerKind::Local`] for a program on this
    /// computer that the adapter for local servers starts. `None` for a
    /// server at an address, whose rows name no kind.
    #[serde(default)]
    pub kind: Option<ServerKind>,
    /// For a local server, the digest of its entry in the adapter's
    /// settings, as the person sees it here. Letting an Alfonso use the
    /// server's plugin names this digest, so the grant is refused if the
    /// program changed since. A value that isn't text reads as none.
    #[serde(default, deserialize_with = "text_or_none")]
    pub server_digest: Option<String>,
    /// For a local server, its slug in the adapter's settings. A value that
    /// isn't text reads as none.
    #[serde(default, deserialize_with = "text_or_none")]
    pub server: Option<String>,
    /// For a local server, the program the adapter starts and its
    /// arguments. A command that isn't text reads as none, and arguments
    /// that aren't a list of text as none at all.
    #[serde(default, deserialize_with = "text_or_none")]
    pub command: Option<String>,
    #[serde(default, deserialize_with = "texts_or_none")]
    pub args: Vec<String>,
    /// For a local server whose settings entry isn't the one the person
    /// accepted, what is known of the difference. None for any other.
    #[serde(default, deserialize_with = "local_server::change_or_none")]
    pub change: Option<local_server::Change>,
    /// How many Fonsos can use the server. Absent, or not a whole number,
    /// when Service Connections doesn't say: then no count is shown, never
    /// a zero.
    #[serde(default, deserialize_with = "count_or_none")]
    pub enabled_for: Option<u64>,
    /// How many of its tools Fonsos can use and how many wait for the
    /// person's approval. Absent on overviews from older modules, for a
    /// connection whose server doesn't list its tools, and while a first
    /// list hasn't been read; then nothing is said about tools.
    #[serde(default, deserialize_with = "tool_counts_or_none")]
    pub tools: Option<ToolCounts>,
    /// For a local server, the code of why its last start failed. `None`
    /// while it starts as it should. A value that isn't text reads as none.
    #[serde(default, deserialize_with = "text_or_none")]
    pub start_error: Option<String>,
    /// With a saved key that couldn't be read (`start_error:
    /// "credential_unavailable"`), the name of the environment variable that
    /// needs it, never its value. A value that isn't text reads as none.
    #[serde(default, deserialize_with = "text_or_none")]
    pub env_var: Option<String>,
    /// The permissions its plugin needs that the saved sign-in named by
    /// `credential` lacks, each by the service's own name for it. Sent only
    /// when some are missing, on a row whose state stays active: what the
    /// sign-in does allow still works. A list this app can't read, or one
    /// longer than a sign-in may ask for, reads as none.
    #[serde(default, deserialize_with = "scopes_or_none")]
    pub missing_scopes: Vec<String>,
    /// The same permissions in the same order, each with its words where
    /// Service Connections has some. Only words: which are missing, and what
    /// a sign-in asks for, is `missing_scopes`' alone to say. Read through
    /// [`Connection::missing`], which leaves a list of other permissions out.
    #[serde(default, deserialize_with = "access_or_none")]
    pub missing_access: Vec<Scope>,
    /// Whether a plugin asks when its sign-in doesn't allow something.
    /// Absent when the connection doesn't offer this preference.
    #[serde(default, deserialize_with = "ask_for_access::preference_or_none")]
    pub ask_for_access: Option<bool>,
    /// The request for more access still waiting for the person, if any.
    #[serde(default, deserialize_with = "ask_for_access::need_or_none")]
    pub needs_access: Option<ask_for_access::Need>,
    /// Why the service can't be reached when this computer's proxy or the
    /// connection's certificate is in the way: a finished sentence that also
    /// says what to do. Only a degraded row has one. The code beside it isn't
    /// kept, because the sentence counts for an unknown one, too.
    #[serde(default, deserialize_with = "problem_or_none")]
    pub problem: Option<String>,
    /// A connection that leaves its state out reads as [`Health::Unknown`],
    /// which shows nothing, rather than as working.
    #[serde(default)]
    pub state: Health,
}

impl Connection {
    /// Whether the person added this server by its address
    /// (`origin: "added"`). A row without an origin, or with any other one,
    /// was not.
    pub fn added(&self) -> bool {
        self.origin == Some(Origin::Added)
    }

    /// The missing permissions, each with its words where it has them.
    pub fn missing(&self) -> Vec<Scope> {
        if self.missing_is_worded() {
            return self.missing_access.clone();
        }
        self.missing_scopes
            .iter()
            .map(|scope| Scope {
                scope: scope.clone(),
                label: None,
            })
            .collect()
    }

    /// Whether `missing_access` names exactly the permissions of
    /// `missing_scopes`, in the same order.
    fn missing_is_worded(&self) -> bool {
        self.missing_access
            .iter()
            .map(|access| &access.scope)
            .eq(&self.missing_scopes)
    }

    /// Whether the server is a program on this computer (`kind: "local"`).
    pub fn local(&self) -> bool {
        self.kind == Some(ServerKind::Local)
    }
}

/// A connection's tools, counted by Service Connections.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct ToolCounts {
    /// Active tools that aren't switched off.
    pub usable: u64,
    /// Tools no Fonso can use until the person approves them. Tools that an
    /// approval can't release aren't counted.
    pub held: u64,
    /// The newest change that the server made to its list. Absent while the
    /// list is still the one first found, and from an older module. A value of
    /// another shape reads as none, too: then nothing is said of a change, and
    /// the two counts above still stand.
    #[serde(default, deserialize_with = "list_change_or_none")]
    pub last_change: Option<ToolListChange>,
}

/// One change of a server's list of tools: when Service Connections found it,
/// and how many tools it touched.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct ToolListChange {
    /// Without its time a change can't be told, so this has no default.
    pub at_ms: i64,
    /// A count that isn't sent reads as 0, because both are left unsaid: the
    /// line about a change names only what there was.
    #[serde(default)]
    pub added: u64,
    /// As `added`.
    #[serde(default)]
    pub changed: u64,
    /// As `added`.
    #[serde(default)]
    pub removed: u64,
}

/// What runs a connection's server, as far as this app tells it apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerKind {
    /// A program on this computer, started by the adapter for local servers.
    Local,
    /// Any other value, including one newer than this app or one that isn't
    /// text. It is never read as local, and never leaves the row out.
    Other,
}

impl<'de> Deserialize<'de> for ServerKind {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match Value::deserialize(deserializer)? {
            Value::String(word) if word == "local" => Self::Local,
            _ => Self::Other,
        })
    }
}

/// The sentence of a member with a cause, or none when it has no such text.
fn problem_or_none<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    let problem = Value::deserialize(deserializer)?;
    let text = problem.get("text").and_then(Value::as_str).map(str::trim);
    Ok(text.filter(|text| !text.is_empty()).map(str::to_owned))
}

/// A member read as text, or as none when it is anything else, so one odd
/// value never leaves the whole row out.
fn text_or_none<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    Ok(match Value::deserialize(deserializer)? {
        Value::String(text) => Some(text),
        _ => None,
    })
}

/// A member read as a list of text, or as an empty list when it is anything
/// else, so one odd value never leaves the whole row out.
fn texts_or_none<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<String>, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(deserializer)?).unwrap_or_default())
}

/// A member read as a whole number of zero or more, or as none when it is
/// anything else, so one odd value never leaves the whole row out.
fn count_or_none<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<u64>, D::Error> {
    Ok(Value::deserialize(deserializer)?.as_u64())
}

/// The member [`Connection::missing_scopes`] is read from.
const MISSING_SCOPES: &str = "missing_scopes";

fn scopes_or_none<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<String>, D::Error> {
    Ok(sign_in_scopes::distinct(&Value::deserialize(deserializer)?).unwrap_or_default())
}

fn access_or_none<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<Scope>, D::Error> {
    let read = |entry: &Value| {
        let text = |key: &str| entry.get(key)?.as_str().map(str::to_owned);
        Some(Scope {
            scope: text("scope")?,
            label: text("label").filter(|label| !label.trim().is_empty()),
        })
    };
    let listed = Value::deserialize(deserializer)?;
    // One entry that can't be read leaves the lists unequal.
    Ok(listed
        .as_array()
        .and_then(|entries| entries.iter().map(read).collect())
        .unwrap_or_default())
}

/// Both tool counts, or none unless both are whole numbers of zero or more,
/// so one odd value never leaves the whole row out.
fn tool_counts_or_none<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<ToolCounts>, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(deserializer)?).ok())
}

/// The change, or none when its value has another shape, so that it never
/// takes the counts beside it away.
fn list_change_or_none<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<ToolListChange>, D::Error> {
    let change = Value::deserialize(deserializer)?;
    // A list of numbers would be read as the members in their order.
    Ok(change
        .is_object()
        .then(|| serde_json::from_value(change).ok())
        .flatten())
}

/// How a connection came to be, as far as this app tells it apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The person added the server by its address.
    Added,
    /// Any other value, including one newer than this app or one that isn't
    /// text. It is never read as added, and never leaves the row out.
    Other,
}

impl<'de> Deserialize<'de> for Origin {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match Value::deserialize(deserializer)? {
            Value::String(word) if word == "added" => Self::Added,
            _ => Self::Other,
        })
    }
}

/// An Alfonso's GitHub bot: the GitHub App it opens pull requests and
/// comments as, in the repositories listed.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Bot {
    pub agent_id: String,
    /// The GitHub App's name.
    pub app: String,
    /// The vault's id of the App's key.
    pub credential: Option<String>,
    pub enabled: bool,
    /// When the bot was last proved to work, in milliseconds since the
    /// epoch; `None` when it never has been.
    pub proved_at_ms: Option<i64>,
    pub repositories: Vec<String>,
}

/// A web search provider, with its searches this month.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Search {
    /// The provider's name in Service Connections, which the monthly limit's
    /// write names.
    pub provider: String,
    /// The provider's connection in the overview's `connections`, by its
    /// `connection_id`; `None` when it has none.
    pub connection_id: Option<String>,
    /// The vault's id of the provider's key, which names its row in
    /// Sign-ins & keys.
    pub credential: Option<String>,
    /// Whether Service Connections has the provider connected to that key.
    /// A provider it lists as not connected may still carry a limit set
    /// earlier, which says nothing about a key. Older overviews leave it
    /// out.
    #[serde(default)]
    pub connected: Option<bool>,
    /// The most searches it may make this month, as the person set it;
    /// `None` when there is no limit.
    pub monthly_limit: Option<u64>,
    /// The searches made since the 1st of this month (UTC). `None` when not
    /// given, which shows a dash, never 0.
    pub used_this_month: Option<u64>,
    /// When the count starts again: midnight UTC on the 1st of next month.
    pub month_starts_again_ms: Option<i64>,
}

/// A program in the settings of the adapter that runs local servers which
/// no connection uses yet: a row with `origin: "adapter"`,
/// `state: "not_added"` and `kind: "local"`. The person sees its program
/// before adding it, and the add names `server_digest`, so a program that
/// changed since is refused rather than added.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct NotAdded {
    /// The server's slug in the adapter's settings.
    pub server: String,
    /// The program the adapter starts, and its arguments, as the settings
    /// entry has them.
    pub command: String,
    pub args: Vec<String>,
    /// The digest of the settings entry as it was read for this overview.
    pub server_digest: String,
}

impl NotAdded {
    /// The program as one line, `command args`, the arguments joined by
    /// single spaces.
    pub fn program(&self) -> String {
        std::iter::once(self.command.as_str())
            .chain(self.args.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Reads `row` as a program not added yet: a `not_added` row with no
    /// connection id, from the adapter, of a local server, naming its slug,
    /// program and digest. Any other row is none.
    fn read(row: &Value) -> Option<Self> {
        if !not_added(row)
            || row.get("origin").and_then(Value::as_str) != Some("adapter")
            || row.get("kind").and_then(Value::as_str) != Some("local")
        {
            return None;
        }
        let read = Self::deserialize(row).ok()?;
        // A slug or digest the add would refuse to name offers nothing to
        // add.
        (add_mcp::slug_ok(&read.server)
            && add_mcp::digest_ok(&read.server_digest)
            && !read.command.is_empty())
        .then_some(read)
    }
}

/// The overview's answer. Each list is read row by row: one row this app
/// can't read is left out and logged while the rest show. No list has a
/// default: an answer without one says nothing about it, and an empty list
/// would read as none at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Overview {
    /// The digest a watch frame names while the overview stays as read.
    pub digest: String,
    /// An unreadable row might repeat a connection name or ID. Do not
    /// assume the surviving labels distinguish two permissions.
    pub connections_complete: bool,
    pub connections: Vec<Connection>,
    /// The programs in the local adapter's settings that no connection uses
    /// yet, in the order the overview lists them. Never connections: none
    /// of them is in `connections`.
    pub not_added: Vec<NotAdded>,
    pub bots: Vec<Bot>,
    pub search: Vec<Search>,
}

/// Which plugin's connection a plugin server's tool list may be read through.
/// It is decided on the overview's `connections` list as it came, before the
/// rows this app can't read are left out of [`Overview::connections`]: a row
/// left out may name the same plugin or repeat the same connection id, and
/// then no connection can be told to be the plugin's own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToolTargets {
    /// Each plugin package with exactly one connection, mapped to that
    /// connection's id.
    by_plugin: HashMap<String, String>,
}

impl ToolTargets {
    /// The one connection of the plugin package `plugin` (`@scope/name`,
    /// matched exactly), or none when the overview names no such connection,
    /// names more than one, or holds a row that might be another.
    pub fn connection(&self, plugin: &str) -> Option<&str> {
        self.by_plugin.get(plugin).map(String::as_str)
    }

    /// The targets in the overview's raw `connections` rows. A plugin has a
    /// target only when exactly one row names it, that row reads as a
    /// [`Connection`], and its nonempty `connection_id` appears in no other
    /// row. A row that doesn't read and whose `plugin` is missing or not a
    /// string might be any plugin's, so then no plugin has a target. A row
    /// for a program in the local adapter's settings that no connection
    /// uses yet is no connection, so it is no plugin's either.
    fn read(rows: &[Value]) -> Self {
        fn text<'a>(row: &'a Value, key: &str) -> Option<&'a str> {
            row.get(key).and_then(Value::as_str)
        }
        let mut ids: HashMap<&str, usize> = HashMap::new();
        let mut plugins: HashMap<&str, usize> = HashMap::new();
        let mut candidates = Vec::new();
        for row in rows {
            if let Some(id) = text(row, "connection_id") {
                *ids.entry(id).or_default() += 1;
            }
            let plugin = text(row, "plugin");
            if let Some(plugin) = plugin {
                *plugins.entry(plugin).or_default() += 1;
            }
            if not_added(row) {
                continue;
            }
            if Connection::deserialize(row).is_err() {
                if plugin.is_none() {
                    return Self::default();
                }
                continue;
            }
            if let (Some(plugin), Some(id)) = (plugin, text(row, "connection_id")) {
                candidates.push((plugin, id));
            }
        }
        let by_plugin = candidates
            .into_iter()
            .filter(|&(plugin, id)| !id.is_empty() && plugins[plugin] == 1 && ids[id] == 1)
            .map(|(plugin, id)| (plugin.to_owned(), id.to_owned()))
            .collect();
        Self { by_plugin }
    }
}

/// Whether `row` stands for a program in the settings of the adapter that
/// runs local servers which no connection uses yet: `state: "not_added"`
/// with no `connection_id`. Such a row names no plugin and no connection.
fn not_added(row: &Value) -> bool {
    row.get("state").and_then(Value::as_str) == Some("not_added")
        && row.get("connection_id").is_none()
}

/// The refusal in a reply's body, if it holds one: its code, message and
/// detail.
fn body_refusal(value: &Value) -> Option<(&str, &str, Option<&Value>)> {
    let error = value.get("error")?;
    let words = |key| error.get(key).and_then(Value::as_str).unwrap_or_default();
    Some((words("code"), words("message"), error.get("detail")))
}

/// Each row of the list `name` that reads as `T`; the rest are left out.
fn rows<T: serde::de::DeserializeOwned>(
    value: &mut Value,
    name: &str,
    log_errors: bool,
) -> Result<Vec<T>, String> {
    Ok(take_rows(value, name)?
        .into_iter()
        .enumerate()
        .filter_map(|(index, row)| read_row(row, name, index, log_errors))
        .collect())
}

fn take_rows(value: &mut Value, name: &str) -> Result<Vec<Value>, String> {
    let Some(Value::Array(rows)) = value.get_mut(name).map(Value::take) else {
        return Err(format!("the answer has no `{name}` list"));
    };
    Ok(rows)
}

fn read_row<T: serde::de::DeserializeOwned>(
    row: Value,
    name: &str,
    index: usize,
    log_errors: bool,
) -> Option<T> {
    serde_json::from_value(row)
        .inspect_err(|error| {
            if log_errors {
                crate::log_line!("connections.overview: unreadable {name} row {index}: {error}");
            }
        })
        .ok()
}

/// An overview's body, or why it can't be shown, for the log.
pub fn decode_overview(body: &[u8]) -> Result<Overview, String> {
    read_overview(body).map(|(overview, _)| overview)
}

/// An overview's body with the plugin connections its tool lists may be read
/// through, or why it can't be shown, for the log.
fn read_overview(body: &[u8]) -> Result<(Overview, ToolTargets), String> {
    let value = result_or_bare(body).map_err(|error| format!("unreadable: {error}"))?;
    if let Some((code, message, _)) = body_refusal(&value) {
        return Err(read_refusal(MODULE_ID, WHAT, code, message, false, None));
    }
    // An unreadable connection may still make another row's target ambiguous.
    let targets = match value.get("connections") {
        Some(Value::Array(rows)) => ToolTargets::read(rows),
        _ => ToolTargets::default(),
    };
    Ok((read_overview_value(value, true)?, targets))
}

fn read_overview_value(mut value: Value, log_errors: bool) -> Result<Overview, String> {
    let digest = value
        .get("digest")
        .and_then(Value::as_str)
        .filter(|digest| !digest.is_empty())
        .ok_or("the answer has no digest")?
        .to_owned();
    // Both kinds share a list. Classify each row before decoding so valid
    // programs don't warn about a missing ID, and errors keep the original index.
    let mut connections = Vec::<Connection>::new();
    let mut programs = Vec::new();
    let mut connections_complete = true;
    for (index, row) in take_rows(&mut value, "connections")?
        .into_iter()
        .enumerate()
    {
        if not_added(&row) {
            if let Some(program) = NotAdded::read(&row) {
                programs.push(program);
            } else if log_errors {
                crate::log_line!(
                    "connections.overview: unreadable local program on connections row {index}"
                );
            }
            continue;
        }
        if log_errors
            && row
                .get(MISSING_SCOPES)
                .is_some_and(|missing| sign_in_scopes::distinct(missing).is_none())
        {
            crate::log_line!(
                "connections.overview: unreadable {MISSING_SCOPES} on connections row {index}"
            );
        }
        if let Some(connection) = read_row(row, "connections", index, log_errors) {
            connections.push(connection);
        } else {
            connections_complete = false;
        }
    }
    if log_errors {
        for row in connections.iter().filter(|row| !row.missing_is_worded()) {
            crate::log_line!(
                "connections.overview: missing_access of {:?} doesn't match its missing_scopes",
                row.connection_id
            );
        }
    }
    Ok(Overview {
        digest,
        connections_complete,
        connections,
        not_added: programs,
        bots: rows(&mut value, "bots", log_errors)?,
        search: rows(&mut value, "search", log_errors)?,
    })
}

/// What the overview's call came to: the overview, or why there is none,
/// for the log. The page says only that Service Connections can't be read.
pub fn overview_reply(reply: Result<Vec<u8>, CallError>) -> Result<Overview, String> {
    overview_and_targets(reply).map(|(overview, _)| overview)
}

/// What the overview's call came to, as [`overview_reply`] reads it, with
/// the plugin connections its tool lists may be read through.
pub fn overview_and_targets(
    reply: Result<Vec<u8>, CallError>,
) -> Result<(Overview, ToolTargets), String> {
    match reply {
        Ok(body) => read_overview(&body),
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

/// The digest one watch frame names.
pub fn frame_digest(body: &[u8]) -> Result<String, String> {
    #[derive(Deserialize)]
    struct Frame {
        digest: String,
    }
    let value = result_or_bare(body).map_err(|error| format!("an unreadable frame: {error}"))?;
    serde_json::from_value::<Frame>(value)
        .map(|frame| frame.digest)
        .map_err(|error| format!("an unreadable frame: {error}"))
}

/// A monthly limit set, replaced or cleared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LimitSet {
    pub previous: Option<u64>,
    pub limit: Option<u64>,
}

/// Why a monthly limit wasn't changed, or may not have been.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LimitRefusal {
    /// Service Connections didn't take the number.
    InvalidRequest,
    /// Service Connections doesn't know the search provider.
    UnknownProvider,
    /// Service Connections couldn't save it, and nothing changed.
    StoreFailure,
    /// Service Connections doesn't take the change from where the call came.
    CallerNotAllowed,
    /// Busy for now, and nothing was written.
    Busy,
    /// Another refusal, logged with its code.
    Other,
    /// The call never left this computer, so nothing changed.
    Unreached,
    /// No answer came, or one this app can't read, so the limit may have
    /// changed.
    Unknown,
}

fn refused_by(code: &str, detail: Option<&Value>) -> LimitRefusal {
    match code {
        "invalid_request" => LimitRefusal::InvalidRequest,
        "unknown_provider" => LimitRefusal::UnknownProvider,
        "store_failure" => LimitRefusal::StoreFailure,
        "caller_not_allowed" => LimitRefusal::CallerNotAllowed,
        _ if transient_refusal(detail) => LimitRefusal::Busy,
        _ => LimitRefusal::Other,
    }
}

/// A monthly limit's answer body, or the refusal it holds.
pub fn decode_limit(body: &[u8]) -> Result<LimitSet, LimitRefusal> {
    // Both members must be there: a missing one would read as no limit.
    #[derive(Deserialize)]
    struct Set {
        #[serde(deserialize_with = "present")]
        previous: Option<u64>,
        #[serde(deserialize_with = "present")]
        limit: Option<u64>,
    }
    let unreadable = || {
        crate::log_line!("search.set_monthly_limit: an answer this app cannot read");
        LimitRefusal::Unknown
    };
    let value = result_or_bare(body).map_err(|_| unreadable())?;
    if let Some((code, message, detail)) = body_refusal(&value) {
        log_write_refusal_parts(
            MODULE_ID,
            Op::SearchSetMonthlyLimit.name(),
            code,
            message,
            detail,
        );
        return Err(refused_by(code, detail));
    }
    serde_json::from_value::<Set>(value)
        .map(|set| LimitSet {
            previous: set.previous,
            limit: set.limit,
        })
        .map_err(|_| unreadable())
}

/// Reads a member that may be `null` but must be there.
fn present<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<u64>, D::Error> {
    Option::<u64>::deserialize(deserializer)
}

/// What a monthly limit's call came to.
pub fn limit_reply(reply: Result<Vec<u8>, CallError>) -> Result<LimitSet, LimitRefusal> {
    match reply {
        Ok(body) => decode_limit(&body),
        Err(CallError::Module(refusal)) => {
            log_write_refusal(MODULE_ID, Op::SearchSetMonthlyLimit.name(), &refusal);
            Err(refused_by(&refusal.code, refusal.detail.as_ref()))
        }
        Err(error) => {
            // The person's words don't name the failure; the log does.
            let _ = out_of_reach(MODULE_ID, &error);
            Err(if maybe_sent(&error) {
                LimitRefusal::Unknown
            } else {
                LimitRefusal::Unreached
            })
        }
    }
}

#[cfg(test)]
mod tests;
