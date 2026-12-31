//! Writes the Flows and Usage places make. Each function here is called only after
//! the press on its control has passed the input gate (`src/gate.rs`).

use std::path::Path;

use alfonso_core::wire::SnapshotEvent;
use alfonso_core::wire::flows;
use alfonso_core::wire::quota;
use alfonso_core::wire::saved_reset::{self, PreparedReset, ResetFiles, ResetRequest, Target};

use super::{Data, Live};
use crate::state::App;

mod there;
mod toggle_flow;
pub(crate) use there::{Pressed, toggle_there, uninstall_there};
pub(crate) use toggle_flow::toggle;

pub(crate) fn reset_files(config: &Path) -> ResetFiles {
    ResetFiles::new(config.join("saved-resets.json"))
}

/// Sends the uninstall of flow `id`. Uninstall takes two presses; this is
/// called by the second, which the input gate has authorized.
pub(crate) fn uninstall(s: &mut App, id: String) {
    #[cfg(test)]
    if let Some(call) = s.place_write_calls.as_mut() {
        s.data.flows.begin_uninstall(&id);
        if let Some(result) = recorded(flows::send_uninstall_using(&id, async |op, params| {
            reply(call(op, params)).await
        })) {
            s.data.flows.apply_uninstall(&id, result);
        }
        return;
    }
    if let Some(live) = &*s.live
        && live.uninstall(id.clone())
    {
        s.data.flows.begin_uninstall(&id);
    }
}

/// Uses a saved reset, an early restart of the usage limit for `target`.
/// Called only after the input gate has accepted the completed hold or the
/// second assistive activation.
pub(crate) fn reset(s: &mut App, target: Target) {
    let key = target.key();
    let pressed_ms = s.app_clock_ms();
    let attempts = &mut s.data.saved_resets;
    if attempts.account_busy(&target) {
        return;
    }
    let Some(files) = s.reset_files.clone() else {
        attempts.fail(key, "The app couldn’t save the request (there is no configuration folder), so nothing was sent.".into());
        return;
    };
    let Some(prepared) = files.prepare(&key, pressed_ms, attempts) else {
        return;
    };
    let request = match prepared {
        PreparedReset::Send(request) => request,
        PreparedReset::Refresh(expired) => {
            refresh(s, target, files, expired);
            return;
        }
    };
    #[cfg(test)]
    if let Some(call) = s.place_write_calls.as_mut() {
        attempts.start(key.clone());
        if let Some(result) = recorded(saved_reset::send_using(
            &target,
            request.id(),
            pressed_ms,
            async |op, params| reply(call(op, params)).await,
        )) {
            let reread = result.reread();
            files.settle(attempts, key, request, result);
            if reread
                && let Some(event) = recorded(quota::read_once_using(async |op, params| {
                    reply(call(op, params)).await
                }))
            {
                s.data.apply_quota(event);
            }
        }
        return;
    }
    if let Some(live) = &*s.live
        && live.reset(target, files, request, pressed_ms)
    {
        attempts.start(key);
    } else {
        attempts.fail(
            key,
            concat!(
                "Couldn’t reach ",
                alfonso_core::module_name!(INSULA),
                ": ",
                alfonso_core::no_link!(reason),
                ". No saved reset was used."
            )
            .into(),
        );
    }
}

fn refresh(s: &mut App, target: Target, files: ResetFiles, expired: ResetRequest) {
    s.drop_reset_holds(&target);
    super::screen_reader::drop_reset_confirmation(s, &target.operation());
    s.data.saved_resets.start_refresh(target.key());
    #[cfg(test)]
    if let Some(call) = s.place_write_calls.as_mut() {
        if let Some(event) = recorded(quota::read_once_using(async |op, params| {
            reply(call(op, params)).await
        })) {
            finish_refresh(&mut s.data, &target, &files, expired, Some(event));
        }
        return;
    }
    let Some(live) = s.live.as_ref() else {
        finish_refresh(&mut s.data, &target, &files, expired, None);
        return;
    };
    let slot = live.consumer.clone();
    let Some(consumer) = slot.get().filter(|_| !slot.asking()).cloned() else {
        finish_refresh(&mut s.data, &target, &files, expired, None);
        return;
    };
    let epoch = consumer.current_epoch();
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let event = quota::read_once(&consumer).await;
        out.change(move |data| {
            let current = consumer.current_epoch() == epoch
                && !slot.asking()
                && slot.get().is_some()
                && data.link.is_connected();
            finish_refresh(data, &target, &files, expired, current.then_some(event));
        });
    });
}

fn finish_refresh(
    data: &mut Data,
    target: &Target,
    files: &ResetFiles,
    expired: ResetRequest,
    event: Option<quota::Event>,
) {
    if data
        .saved_resets
        .finish_refresh(files, target, expired, event.as_ref())
        && let Some(event) = event
    {
        data.apply_quota(event);
    }
}

impl Live {
    fn uninstall(&self, id: String) -> bool {
        let Some(consumer) = self.consumer.get().cloned() else {
            return false;
        };
        let (out, runtime) = (self.out.clone(), self.runtime.handle().clone());
        self.runtime.spawn(async move {
            let (asked, linked) = (id.clone(), consumer.clone());
            let result = runtime
                .spawn(async move { flows::send_uninstall(&linked, &asked).await })
                .await
                .unwrap_or_else(|error| Err(format!("The uninstall stopped: {error}")));
            out.clone().change(move |data| {
                let scopes = data.flows.apply_uninstall(&id, result);
                for scope in scopes {
                    if data.flows.begin_list(&scope) {
                        let linked = consumer.clone();
                        let arrivals = data.flows.watches.get(&scope).map(|watch| watch.sender());
                        let updates = out.clone();
                        runtime.spawn(async move {
                            let result = flows::fetch_list(&linked, &scope).await;
                            if let Some(arrivals) = arrivals {
                                let _ =
                                    arrivals.send(SnapshotEvent::Read(result.map_err(Into::into)));
                            } else {
                                updates.change(move |data| data.flows.apply_list(scope, result));
                            }
                        });
                    }
                }
                if data.flows.begin_details(&id) {
                    runtime.spawn(async move {
                        let result = flows::fetch_details(&consumer, &id).await;
                        out.change(move |data| data.flows.apply_details(id, result));
                    });
                }
            });
        });
        true
    }

    fn reset(
        &self,
        target: Target,
        files: ResetFiles,
        request: ResetRequest,
        pressed_ms: i64,
    ) -> bool {
        let Some(consumer) = self.consumer.get().cloned() else {
            return false;
        };
        let key = target.key();
        let id = request.id().to_owned();
        let sender = consumer.clone();
        let call = self
            .runtime
            .spawn(async move { saved_reset::send(&sender, &target, &id, pressed_ms).await });
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let settled = call.await.unwrap_or_else(saved_reset::lost);
            let reread = settled.reread();
            out.clone()
                .change(move |data| files.settle(&mut data.saved_resets, key, request, settled));
            // The answer says the rows the reset was drawn from are out of
            // date: read them once so the person sees the rows insula serves
            // now. The reset itself is never sent again.
            if reread {
                let event = quota::read_once(&consumer).await;
                out.change(move |data| data.apply_quota(event));
            }
        });
        true
    }
}

#[cfg(test)]
type Outcome = Result<Vec<u8>, subc_client_rs::CallError>;

#[cfg(test)]
pub(crate) type Calls =
    Box<dyn FnMut(alfonso_core::wire::Op, serde_json::Value) -> Option<Outcome>>;

#[cfg(test)]
async fn reply(result: Option<Outcome>) -> Outcome {
    match result {
        Some(result) => result,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
fn recorded<F: std::future::Future>(future: F) -> Option<F::Output> {
    use std::task::{Context, Poll, Waker};
    match std::pin::pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(answer) => Some(answer),
        Poll::Pending => None,
    }
}
