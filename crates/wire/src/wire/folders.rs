//! Prefrontal's listing of up to 500 immediate children of a folder.

use std::sync::Arc;

use serde::Deserialize;
use subc_client_rs::{CallError, SubcConsumer};

use super::{Op, call_options, request};

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Folder,
    File,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub name: String,
    pub kind: Kind,
    /// Only files report a byte count.
    pub size: Option<u64>,
    pub modified_ms: i64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Listing {
    pub path: String,
    pub entries: Vec<Entry>,
    pub total: usize,
    pub truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Missing,
    NotAFolder,
    Denied,
    NotAbsolute,
    CallerNotPhone,
    InvalidParams,
    Other(String),
}

pub fn decode(reply: Result<Vec<u8>, CallError>) -> Result<Listing, Failure> {
    let bytes = reply.map_err(|error| match error {
        CallError::Module(refusal) => match refusal.code.as_str() {
            "file_missing" => Failure::Missing,
            "not_a_folder" => Failure::NotAFolder,
            "path_denied" => Failure::Denied,
            "path_not_absolute" => Failure::NotAbsolute,
            "caller_not_phone" => Failure::CallerNotPhone,
            "invalid_params" => Failure::InvalidParams,
            _ => Failure::Other(super::read_refusal(
                "prefrontal",
                "this folder",
                &refusal.code,
                &refusal.message,
                false,
                None,
            )),
        },
        other => Failure::Other(super::out_of_reach("prefrontal", &other)),
    })?;
    super::decode(&bytes).map_err(|error| {
        Failure::Other(format!(
            "{module}’s answer could not be read: {error}",
            module = crate::module_names::PREFRONTAL
        ))
    })
}

/// Prefrontal defaults to 500 entries, in listing order.
pub async fn fetch(consumer: Arc<SubcConsumer>, path: &str) -> Result<Listing, Failure> {
    let (target, identity, body) = request(Op::CoreDirList, &serde_json::json!({"path": path}));
    let result = decode(super::call(&consumer, target, identity, body, call_options()).await);
    if let Err(failure) = &result {
        log_line!("folders: {path}: {failure:?}");
    }
    result
}

#[cfg(test)]
mod tests;
