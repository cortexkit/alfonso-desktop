//! Marks all notices covered by one press, over the connection it used.

use std::{collections::HashSet, future::Future, time::Duration};

use alfonso_core::wire::{
    Op, call_options, out_of_reach, request,
    user_notices::{self, Action},
};
use serde_json::Value;
use subc_client_rs::{CallError, SubcConsumer};

use super::{Live, no_notice_link};
use crate::state::WindowId;

const MAX_PAGES: usize = 100;
const MAX_TIME: Duration = Duration::from_secs(120);

impl Live {
    pub(crate) fn read_all_notices(
        &self,
        window: WindowId,
        showing: u64,
        through: i64,
    ) -> Result<(), String> {
        let consumer = self
            .consumer
            .get()
            .filter(|_| !self.consumer.asking())
            .ok_or_else(no_notice_link)?
            .clone();
        let epoch = consumer.current_epoch();
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let result = tokio::time::timeout(
                MAX_TIME,
                mark_all(
                    through,
                    |op, params| once(&consumer, epoch, op, params),
                    |id| {
                        out.change(move |data| data.notices.took(&Action::Read(id)));
                    },
                ),
            )
            .await
            .unwrap_or_else(|_| {
                Err("Marking the notices as read took too long. Try again.".into())
            });
            out.change(move |data| {
                *data.notices_reading_all = false;
                match result {
                    Ok(Marked::Bulk) => data.notices.took_read_through(through),
                    Ok(Marked::ById) => {}
                    Err(reason) => data.notice_failures.push((window, showing, reason)),
                }
            });
        });
        Ok(())
    }
}

// The usual call helper can repeat after a route fails. Send each request
// once on its own route, and stop if the connection changes.
async fn once(
    consumer: &SubcConsumer,
    epoch: u64,
    op: Op,
    params: Value,
) -> Result<Vec<u8>, CallError> {
    let changed = || CallError::OutcomeUnknown("the connection changed".into());
    if consumer.current_epoch() != epoch {
        return Err(changed());
    }
    let (target, identity, body) = request(op, &params);
    let options = call_options();
    let route = consumer
        .open_route(target, identity, options.clone())
        .await?;
    if consumer.current_epoch() != epoch {
        return Err(changed());
    }
    consumer.request(&route, body, options).await
}

#[derive(Debug, PartialEq, Eq)]
enum Marked {
    Bulk,
    ById,
}

async fn mark_all<F, Reply>(
    through: i64,
    call: F,
    confirmed: impl Fn(u64),
) -> Result<Marked, String>
where
    F: Fn(Op, Value) -> Reply,
    Reply: Future<Output = Result<Vec<u8>, CallError>>,
{
    match call(
        Op::CoreNoticeRead,
        user_notices::read_through_params(through),
    )
    .await
    {
        Ok(bytes) if user_notices::read_through_confirmed(&bytes, through) => Ok(Marked::Bulk),
        Ok(_) => {
            Err("This computer did not confirm the notices were marked as read. Try again.".into())
        }
        Err(CallError::Module(refusal)) if refusal.code == "notice.not_found" => {
            walk(through, call, confirmed).await?;
            Ok(Marked::ById)
        }
        Err(error) => Err(failed(Op::CoreNoticeRead, error)),
    }
}

async fn walk<F, Reply>(through: i64, call: F, confirmed: impl Fn(u64)) -> Result<(), String>
where
    F: Fn(Op, Value) -> Reply,
    Reply: Future<Output = Result<Vec<u8>, CallError>>,
{
    let mut cursors = HashSet::new();
    let mut seen = HashSet::new();
    let mut pending = Vec::new();
    let mut cursor = None;
    for _ in 0..MAX_PAGES {
        let params = user_notices::read_walk_params(cursor.as_deref());
        let bytes = call(Op::CoreNoticeList, params)
            .await
            .map_err(|error| failed(Op::CoreNoticeList, error))?;
        let (ids, next) = user_notices::read_walk_page(&bytes, through).map_err(|reason| {
            alfonso_core::log_line!("notices: mark all: {reason}");
            "This computer sent a page of notices this app couldn't read. Try again."
        })?;
        pending.extend(ids.into_iter().filter(|id| seen.insert(*id)));
        cursor = next.filter(|next| !next.is_empty() && cursors.insert(next.clone()));
        if cursor.is_none() {
            break;
        }
    }

    // Finish listing before any mark can move a row across a page boundary.
    let mark_one = |id: Option<&u64>| {
        let id = id.copied();
        let (call, confirmed) = (&call, &confirmed);
        async move {
            if let Some(id) = id {
                let action = Action::Read(id);
                call(action.op(), action.params())
                    .await
                    .map_err(|error| failed(action.op(), error))?;
                confirmed(id);
            }
            Ok::<_, String>(())
        }
    };
    for batch in pending.chunks(4) {
        // Let already-started marks report their outcomes before releasing
        // the button, but don't start another batch on any failure.
        let (a, b, c, d) = tokio::join!(
            mark_one(batch.first()),
            mark_one(batch.get(1)),
            mark_one(batch.get(2)),
            mark_one(batch.get(3)),
        );
        a.and(b).and(c).and(d)?;
    }
    if cursor.is_some() {
        return Err("There are more notices to mark as read. Try again.".into());
    }
    Ok(())
}

fn failed(op: Op, error: CallError) -> String {
    match error {
        CallError::Module(refusal) => user_notices::action_refusal(op, &refusal),
        error => format!("{} Try again.", out_of_reach("prefrontal", &error)),
    }
}

#[cfg(test)]
tests_in! { source: mod tests; }
