//! A Codex configuration, TOML with one `[mcp_servers.<name>]` table for each
//! server. Its servers are written over as an `mcp.json` and read by the same
//! rules, so whatever those turn away is turned away here too. The one member
//! Codex calls by another name is `http_headers`, which is `headers` there.
//! Everything else in the configuration is passed over.

use serde::Deserialize;
use serde_json::{Map, Value};
use zeroize::{Zeroize as _, Zeroizing};

use super::{Read, json};

/// The table that holds the servers.
const SERVERS: &str = "mcp_servers";

/// Whether a line of `text` starts the servers of a Codex configuration.
pub(super) fn names_servers(text: &str) -> bool {
    text.lines().any(|line| {
        let line = line.trim_start().trim_start_matches('[').trim_start();
        line.strip_prefix(SERVERS)
            .is_some_and(|rest| rest.trim_start().starts_with(['.', ']', '=']))
    })
}

#[derive(Deserialize)]
struct Configuration {
    mcp_servers: Map<String, Value>,
}

/// Reads the servers of a Codex configuration.
pub(super) fn read(text: &str) -> Read {
    let Ok(Configuration {
        mcp_servers: mut servers,
    }) = toml::from_str(text)
    else {
        return Read::Unreadable;
    };
    for server in servers.values_mut().filter_map(Value::as_object_mut) {
        // One with both names stays as it is, and is turned away as a server
        // with a member that isn't known.
        if !server.contains_key("headers")
            && let Some(headers) = server.remove("http_headers")
        {
            server.insert("headers".to_owned(), headers);
        }
    }
    let mut file = Map::new();
    file.insert("mcpServers".to_owned(), Value::Object(servers));
    let mut file = Value::Object(file);
    let text = Zeroizing::new(file.to_string());
    erase(&mut file);
    json(&text)
}

/// Erases every text in `value`, since one may be a key.
fn erase(value: &mut Value) {
    match value {
        Value::String(text) => text.zeroize(),
        Value::Array(items) => items.iter_mut().for_each(erase),
        Value::Object(members) => members.values_mut().for_each(erase),
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

#[cfg(test)]
mod tests;
