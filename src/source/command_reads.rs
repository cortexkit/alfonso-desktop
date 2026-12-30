//! Reads the commands of visible chats and the previews visible in their lists or sheet.

use std::time::{Duration, Instant};

use alfonso_core::panes::command_sheet as rules;
use alfonso_core::wire::Op;
use alfonso_core::wire::commands::{self, AppPreviewRequest, AppRunRequest, Commands, Failure};
use alfonso_core::wire::conn::Write;
use alfonso_core::wire::transcript::{Key, NotReadable, Readable};

use super::reach::Reached;
use super::{Data, Live};
use crate::state::App;

#[derive(Default)]
pub(crate) struct Inbox {
    pub all: Commands,
    #[cfg(test)]
    pub calls: Option<Calls>,
    #[cfg(test)]
    pub replies: Vec<Update>,
}

type Update = Box<dyn FnOnce(&mut Data) + Send>;

#[cfg(test)]
pub(crate) type Calls = Box<dyn FnMut(Op, serde_json::Value) -> Option<Result<Vec<u8>, Failure>>>;

/// Runs the due reads. The chat list itself is learned even when no popup is open.
///
/// Every look is through a shared borrow, and the commands' cell is borrowed
/// mutably only to start a read or to drop what no longer holds: a mutable
/// borrow is a write, and builds again every pane that shows commands.
pub(crate) fn poll(
    s: &mut App,
    chats: &[Key],
    visible: Vec<AppPreviewRequest>,
) -> (bool, Option<Duration>) {
    #[cfg(test)]
    let changed = !s.data.commands.replies.is_empty() && apply_recorded(&mut s.data);
    #[cfg(not(test))]
    let changed = false;
    if !connected(s.live.as_ref(), &s.data.commands) {
        return (changed, None);
    }
    let live = s.live.as_ref();
    let now = Instant::now();
    let mut due = None;
    let mut next = |at: Option<Instant>| {
        if let Some(at) = at.filter(|at| *at > now) {
            due = Some(due.map_or(at, |current: Instant| current.min(at)));
        }
    };
    for chat in chats {
        let Some(host) = readable(&s.data, chat) else {
            continue;
        };
        if s.data
            .commands
            .all
            .subjects
            .iter()
            .any(|held| &held.chat == chat && held.readable != host)
        {
            s.data.commands.all.set_readable(chat, host);
        }
        let all = &s.data.commands.all;
        if let Some(read) = all.subject_request(chat, host, now) {
            let mut driver = Driver {
                live,
                reached: live.and_then(|live| live.reach_chat(&mut s.data, chat)),
                write: None,
                inbox: &mut s.data.commands,
            };
            driver.inbox.all.begin_subject(&read);
            let body = commands::details_request(&chat.1, &chat.0);
            let chat = chat.clone();
            driver.call(Op::OccipitalSessionDetails, &body, move |bytes| {
                let refusal = match &bytes {
                    Err(Failure::Refused(body)) => NotReadable::from_code(
                        Op::OccipitalSessionDetails.name(),
                        &body.code,
                        &body.message,
                    ),
                    _ => None,
                };
                let answer = bytes.and_then(|body| commands::decode_subject(&body));
                Box::new(move |data| {
                    if let Some(refusal) = refusal {
                        data.refuse_chat_read(&chat, refusal);
                    } else if !data.chat_refused(&chat) {
                        data.commands
                            .all
                            .apply_subject(&read, answer, Instant::now());
                    }
                })
            });
        } else if let Some(subject) = all.subject(chat, host).cloned() {
            let subject = commands::Subject::session(subject);
            if let Some(list) = all.list_request(&subject, now) {
                let mut driver = Driver {
                    live,
                    reached: live.and_then(|live| live.reach_chat(&mut s.data, chat)),
                    write: None,
                    inbox: &mut s.data.commands,
                };
                driver.inbox.all.begin_list(&list);
                let sent = list.clone();
                driver.call(Op::OccipitalCommandsList, &list, move |bytes| {
                    let answer = bytes.and_then(|body| commands::decode_list(&body));
                    Box::new(move |data| {
                        data.commands.all.apply_list(&sent, answer, Instant::now())
                    })
                });
            } else {
                let retry = now + Duration::from_secs(2);
                next(all.list_request(&subject, retry).map(|_| retry));
            }
        } else {
            let retry = now + Duration::from_secs(2);
            next(all.subject_request(chat, host, retry).map(|_| retry));
        }
    }
    for params in visible {
        let all = &s.data.commands.all;
        if all.preview(&params).is_some_and(|held| held.loading) {
            continue;
        }
        if let Some(read) = all.preview_request(&params, now) {
            let chat = all.chat_for_subject(&params.subject).cloned();
            let reached = chat.and_then(|chat| live?.reach_chat(&mut s.data, &chat));
            let mut driver = Driver {
                live,
                reached,
                write: None,
                inbox: &mut s.data.commands,
            };
            driver.inbox.all.begin_preview(&read, now);
            driver.call(Op::OccipitalCommandsPreview, &params, move |bytes| {
                let answer = bytes.and_then(|body| commands::decode(&body));
                Box::new(move |data| data.commands.all.apply_preview(&read, answer))
            });
        } else {
            let throttle = all
                .previews
                .iter()
                .filter(|held| {
                    held.params.subject == params.subject
                        && held.params.module == params.module
                        && held.params.id == params.id
                })
                .map(|held| held.started() + commands::PREVIEW_INTERVAL)
                .max();
            let retry = all
                .preview(&params)
                .filter(|held| held.failed.is_some())
                .map(|held| held.started() + commands::PREVIEW_RETRY);
            let candidate = throttle.into_iter().chain(retry).max();
            next(candidate.filter(|at| all.preview_request(&params, *at).is_some()));
        }
    }
    #[cfg(test)]
    let changed = changed | (!s.data.commands.replies.is_empty() && apply_recorded(&mut s.data));
    (changed, due.map(|at| at.saturating_duration_since(now)))
}

/// Enqueues only the request whose exact operation the input gate admitted.
pub(crate) fn run(s: &mut App, agent: &str, request: AppRunRequest) {
    let write = s
        .live
        .as_ref()
        .and_then(|live| live.write_to(&mut s.data, agent));
    let mut driver = Driver {
        live: s.live.as_ref(),
        reached: None,
        write,
        inbox: &mut s.data.commands,
    };
    driver.inbox.all.begin_run(&request);
    let id = request.request_id.clone();
    if !driver.can_run() {
        driver.inbox.all.apply_run(
            &id,
            Err(Failure::Refused(commands::ErrorBody::new(
                "unavailable",
                alfonso_core::wire::reconnect::NO_LINK_REASON,
            ))),
        );
        return;
    }
    driver.call(Op::OccipitalCommandsRun, &request, move |bytes| {
        let answer = bytes.and_then(|body| commands::decode(&body));
        Box::new(move |data| data.commands.all.apply_run(&id, answer))
    });
}

/// Whether reads can go out: a test's stand-in connection, or Subconscious
/// answering.
fn connected(live: Option<&Live>, inbox: &Inbox) -> bool {
    #[cfg(test)]
    if inbox.calls.is_some() {
        return true;
    }
    #[cfg(not(test))]
    let _ = inbox;
    live.is_some_and(|live| live.here_conn().is_some())
}

struct Driver<'a> {
    live: Option<&'a Live>,
    reached: Option<Reached>,
    write: Option<Write>,
    inbox: &'a mut Inbox,
}

impl Driver<'_> {
    fn can_run(&self) -> bool {
        #[cfg(test)]
        if self.inbox.calls.is_some() {
            return true;
        }
        self.write.is_some()
    }

    fn call(
        &mut self,
        op: Op,
        params: &impl serde::Serialize,
        answer: impl FnOnce(Result<Vec<u8>, Failure>) -> Update + Send + 'static,
    ) {
        let params = serde_json::to_value(params).expect("a command request encodes");
        #[cfg(test)]
        if let Some(calls) = &mut self.inbox.calls {
            if let Some(reply) = calls(op, params) {
                self.inbox.replies.push(answer(reply));
            }
            return;
        }
        let Some(live) = self.live else { return };
        let reached = self.reached.take();
        let write = self.write.take();
        let out = live.out.clone();
        live.runtime.spawn(async move {
            let mut options = alfonso_core::wire::call_options();
            let result = if let Some(write) = write {
                options.timeout = commands::RUN_TIMEOUT;
                let options = alfonso_core::wire::operation_options(op, options, None);
                write.call(op, &params, options).await
            } else if let Some(reached) = &reached {
                reached.conn.call(op, &params, options).await
            } else {
                return;
            };
            let update = answer(result.map_err(Failure::from_call));
            out.change(move |data| {
                if reached.as_ref().is_none_or(|reached| reached.current(data)) {
                    update(data);
                }
            });
        });
    }
}

#[cfg(test)]
fn apply_recorded(data: &mut Data) -> bool {
    let replies = std::mem::take(&mut data.commands.replies);
    let changed = !replies.is_empty();
    for reply in replies {
        reply(data);
    }
    changed
}

/// Whether the runner of a chat takes commands, as far as that is known. None
/// for a chat nothing is read of.
fn readable(data: &Data, chat: &Key) -> Option<Readable> {
    data.chat_readable(chat)
}

pub(crate) fn known<'a>(
    s: &'a App,
    chat: &Key,
) -> Option<(commands::Subject, &'a [commands::ListedCommand])> {
    rules::chat_commands(&s.data.commands.all, chat, readable(&s.data, chat)?)
}
