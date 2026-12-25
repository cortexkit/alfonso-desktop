//! Reading a chat's wake records over the connection. What they mean is
//! `alfonso-chat`'s, passed on here.

use std::time::Duration;

use serde_json::Value;
use subc_client_rs::CallError;

use super::conn::Conn;
use super::transcript::Key;
use super::{Op, call_options};

pub use alfonso_chat::wake::*;

pub async fn read(
    conn: &Conn,
    key: &Key,
    message_ids: &[String],
    accept_notice_records: bool,
) -> Result<Records, ReadError> {
    let params = params(key, message_ids, accept_notice_records);
    let mut options = call_options();
    options.timeout = DEADLINE;
    read_reply(
        conn.call(Op::OccipitalWakeRecords, &params, options),
        DEADLINE,
    )
    .await
}

async fn read_reply(
    call: impl std::future::Future<Output = Result<Vec<u8>, CallError>>,
    deadline: Duration,
) -> Result<Records, ReadError> {
    match tokio::time::timeout(deadline, call).await {
        Ok(Ok(bytes)) => {
            // Some management surfaces put a refusal in a successful reply's
            // error envelope rather than ending the route with an Error frame.
            if let Ok(value) = serde_json::from_slice::<Value>(&bytes)
                && let Some(code) = value["error"]["code"].as_str()
                && not_served(code)
            {
                return Err(ReadError::NotServed(
                    value["error"]["message"]
                        .as_str()
                        .unwrap_or(code)
                        .to_owned(),
                ));
            }
            decode_records(&bytes).map_err(ReadError::Failed)
        }
        Ok(Err(error)) => Err(classify(error)),
        Err(_) => Err(ReadError::Failed("Wake records read timed out".into())),
    }
}

fn classify(error: CallError) -> ReadError {
    let refusal = match &error {
        CallError::Module(refusal) => Some(refusal),
        other => other.route_open_refusal(),
    };
    if let Some(refusal) = refusal.filter(|refusal| not_served(&refusal.code)) {
        return ReadError::NotServed(refusal.message.clone());
    }
    ReadError::Failed(super::out_of_reach("occipital", &error))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn wake_read_classifies_unserved_methods_and_bounds_waiting() {
        assert!(matches!(
            read_reply(
                async {
                    Ok(br#"{"error":{"code":"unknown_method","message":"not served"}}"#.to_vec())
                },
                DEADLINE
            )
            .await,
            Err(ReadError::NotServed(_))
        ));
        for code in [
            "unknown_method",
            "method_not_found",
            "not_admitted",
            "forbidden",
            "not_permitted",
            "op_not_permitted",
            "capability_forbidden",
        ] {
            let error = CallError::Module(subc_protocol::ErrorBody::new(code, "not available"));
            assert!(
                matches!(
                    read_reply(async { Err(error) }, DEADLINE).await,
                    Err(ReadError::NotServed(_))
                ),
                "{code}"
            );
        }
        let error = CallError::Module(subc_protocol::ErrorBody::new("store_error", "try later"));
        assert!(matches!(classify(error), ReadError::Failed(_)));
        assert_eq!(
            read_reply(async { Ok(sample("02-wake-records.json")) }, DEADLINE)
                .await
                .unwrap()
                .messages
                .len(),
            3
        );
        assert_eq!(DEADLINE, Duration::from_secs(5));
        assert!(
            matches!(read_reply(std::future::pending(), Duration::from_millis(1)).await, Err(ReadError::Failed(reason)) if reason.contains("timed out"))
        );
    }
}
