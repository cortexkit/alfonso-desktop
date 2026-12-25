//! Reading a chat's notices over the connection. What they mean is
//! `alfonso-chat`'s, passed on here.

use std::collections::HashMap;

use subc_client_rs::CallError;

use super::conn::Conn;
use super::transcript::Key;
use super::{Op, call_options};

pub use alfonso_chat::notices::*;

/// Reads the notices of `call_keys` in chat `key`.
pub async fn read(
    conn: &Conn,
    key: &Key,
    call_keys: &[String],
    accept_notice_records: bool,
) -> Result<HashMap<String, Vec<Notice>>, String> {
    let params = params(key, call_keys, accept_notice_records);
    match conn
        .call(Op::OccipitalNotices, &params, call_options())
        .await
    {
        Ok(bytes) => decode(&bytes),
        Err(CallError::Module(refusal)) => Err(refusal.message),
        Err(error) => Err(super::out_of_reach("occipital", &error)),
    }
}

/// The sending module in words: its name for the modules people know, else
/// its id as sent.
pub fn sender_words(sender: &str) -> String {
    crate::module_names::label(sender).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_module_people_know_is_named_and_another_shows_as_sent() {
        assert_eq!(sender_words("magic-context"), "Context and Memory Manager");
        assert_eq!(sender_words("prefrontal-core"), "Agent Coordination");
        assert_eq!(
            sender_words("prefrontal"),
            "Agent Coordination",
            "after the rename"
        );
        assert_eq!(sender_words("aft"), "Agent Foundational Toolkit");
        assert_eq!(sender_words("example-notifier"), "example-notifier");
    }

    #[test]
    fn the_reads_go_out_under_the_recorded_names() {
        for (name, op) in [
            ("02-notices", Op::OccipitalNotices),
            ("03-notices-watch-open", Op::OccipitalNoticesWatch),
        ] {
            let request: serde_json::Value = serde_json::from_slice(
                &std::fs::read(format!(
                    "{}/../../fixtures/phone-reader-notices-v1/{name}.request.json",
                    env!("CARGO_MANIFEST_DIR")
                ))
                .unwrap(),
            )
            .unwrap();
            assert_eq!(request["method"], op.name());
        }
    }
}
