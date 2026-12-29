use serde_json::{Value, json};
use subc_client_rs::CallError;
use tokio::time::{Instant, timeout_at};

use super::super::{Conn, Op, call_options, features_on};
use super::{ListEvidence, ListPageMode, ObservedRead, ReadEvidence, ReadKind, ReadStart};

pub(in crate::wire::consent) async fn call_list_page(
    conn: &Conn,
    continuation: Option<Value>,
    features: &[&str],
) -> Result<Vec<u8>, CallError> {
    let mut params = json!({ "clientFeatures": features });
    if let Some(next) = continuation {
        params["continuation"] = next;
    }
    conn.call(Op::ConsentList, &params, call_options()).await
}

const LIST_TIMEOUT: &str = "the pending card list timed out";

/// Reads a complete pending list on the connection that issued `start`.
/// Returns the start with a bound failure if any page could not be checked,
/// or no reply if the supplied start or connection is not for this grant list.
/// Aborting the task drops any partial list. Before applying a completed reply,
/// the window checks that the same connection and pairing are still selected.
pub async fn read_grant_list(
    conn: Conn,
    start: ReadStart,
    settings: bool,
) -> (ReadStart, Option<ObservedRead>) {
    if start.display
        || !matches!(start.kind, ReadKind::List)
        || !start.route.connection.matches_conn(&conn)
    {
        return (start, None);
    }

    let deadline = Instant::now() + call_options().timeout;
    let settings = super::super::include_settings(conn.paired_fingerprint().is_some(), settings);
    let evidence = match timeout_at(deadline, read_grant_pages(&conn, deadline, settings)).await {
        Ok(Ok(list)) if Instant::now() < deadline => ReadEvidence::List(list),
        Ok(Err(reason)) => ReadEvidence::ListFailed(reason),
        Ok(Ok(_)) | Err(_) => ReadEvidence::ListFailed(LIST_TIMEOUT.into()),
    };
    let reply = start.observed(evidence);
    (start, Some(reply))
}

async fn read_grant_pages(
    conn: &Conn,
    deadline: Instant,
    settings: bool,
) -> Result<ListEvidence, String> {
    let features = features_on(settings);
    let mut list = ListEvidence::default();
    let mut continuation = None;
    let mut seen = Vec::new();
    loop {
        if Instant::now() >= deadline {
            return Err(LIST_TIMEOUT.into());
        }
        let next = {
            let sent = std::time::Instant::now();
            let tick = super::Tick::now();
            let bytes = call_list_page(conn, continuation, &features)
                .await
                .map_err(|_| "the pending card list could not be read")?;
            let next = list.fold_page(&bytes, ListPageMode::Auxiliary(tick), |_| {})?;
            list.page_asked_at(sent);
            next
        };
        let Some(next) = next else {
            return Ok(list);
        };
        if seen.contains(&next) {
            return Err("a repeated list continuation".into());
        }
        seen.push(next.clone());
        continuation = Some(next);
        // A ready reply must still leave a chance to abort before the next request.
        tokio::task::yield_now().await;
    }
}

const _: fn() = || {
    fn send_static<T: Send + 'static>() {}
    send_static::<(Conn, ReadStart)>();
    send_static::<(ReadStart, Option<ObservedRead>)>();
};

#[cfg(test)]
mod tests;
