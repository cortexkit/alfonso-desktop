//! The accessibility tree of a window as a test reads it, which is the tree a
//! screen reader is given.

use serde_json::Value;

pub fn name(node: &Value) -> &str {
    node["name"].as_str().unwrap_or_default().trim()
}

pub fn children(node: &Value) -> impl Iterator<Item = &Value> {
    node["children"].as_array().into_iter().flatten()
}
