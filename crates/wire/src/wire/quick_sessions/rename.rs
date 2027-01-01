use serde_json::json;
use subc_client_rs::CallError;

use super::Request;
use super::outcomes::{Failure, call_failure};
use super::replies::{Row, decode_session_receipt};
use crate::wire::Op;

pub const RENAME_CAPABILITY: &str = "session-rename/v1";

/// A null title gives the automatic title back. It is not an omitted field.
pub fn rename(id: &str, title: Option<&str>, request_key: &str) -> Request {
    Request::new(
        Op::CoreSessionRename,
        json!({"id": id, "title": title, "request_key": request_key}),
    )
}

/// The service returns the session as it stands now, even for an old key.
/// Its owner, identity and title are checked by the caller.
pub fn rename_outcome(call: Result<&[u8], &CallError>) -> Result<Row, Failure> {
    let body = call.map_err(|error| match call_failure(error) {
        Failure::Refused(refusal)
            if refusal.code == super::RefusalCode::SessionStoreUnavailable =>
        {
            Failure::Ambiguous
        }
        failure => failure,
    })?;
    decode_session_receipt(body).map_err(|_| Failure::Ambiguous)
}
