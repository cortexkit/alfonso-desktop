//! Magic Context can keep serving a chat under a different name on the same computer.

use std::{
    collections::{HashMap, HashSet},
    future::Future,
    sync::{Arc, Mutex},
};

use serde_json::Value;
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::{Conn, Op, SessionRef, call_options};

const MAX_HOPS: usize = 3;
const CODE: &str = "session_moved";
pub(super) const FAILED: &str = "Magic Context couldn’t give the context.";

/// A window remembers moves separately for each computer it reads from.
#[derive(Default)]
pub struct WindowMoves(HashMap<Option<String>, SessionMoves>);

impl WindowMoves {
    pub fn on(&mut self, conn: &Conn) -> SessionMoves {
        let computer = match conn {
            Conn::Here(_) => None,
            Conn::Paired { fingerprint, .. } => Some(fingerprint.clone()),
        };
        self.0.entry(computer).or_default().clone()
    }

    pub fn take_changed(
        &self,
    ) -> impl Iterator<Item = (Option<&str>, SessionRef, SessionRef)> + '_ {
        self.0.iter().flat_map(|(computer, moves)| {
            moves
                .take_changed()
                .into_iter()
                .map(move |(from, to)| (computer.as_deref(), from, to))
        })
    }
}

#[derive(Clone, Default)]
pub struct SessionMoves(Arc<Mutex<Known>>);

#[derive(Default)]
struct Known {
    next: HashMap<SessionRef, SessionRef>,
    failures: HashSet<Vec<SessionRef>>,
    changed: Vec<SessionRef>,
}

impl Known {
    fn resolve<'a>(&'a self, mut at: &'a SessionRef) -> (&'a SessionRef, usize) {
        let mut hops = 0;
        while let Some(next) = self.next.get(at) {
            at = next;
            hops += 1;
        }
        (at, hops)
    }

    fn remember(&mut self, from: &SessionRef, to: &SessionRef) -> bool {
        let (end, after) = self.resolve(to);
        if end == from || self.next.contains_key(from) {
            return false;
        }
        // A watch can be replaced between refusals. Bound the whole chain,
        // not just the number of attempts inside one task.
        let aliases: Vec<_> = self
            .next
            .keys()
            .filter_map(|alias| {
                let (end, before) = self.resolve(alias);
                (end == from).then_some((alias, before))
            })
            .collect();
        if aliases.iter().map(|(_, hops)| *hops).max().unwrap_or(0) + 1 + after > MAX_HOPS {
            return false;
        }
        self.changed
            .extend(aliases.into_iter().map(|(alias, _)| alias.clone()));
        self.changed.push(from.clone());
        crate::log_line!("context: moved from {from:?} to {to:?}");
        self.next.insert(from.clone(), to.clone());
        true
    }
}

fn refusal(error: &CallError) -> Option<&ErrorBody> {
    match error {
        CallError::Module(error) if error.code == CODE => Some(error),
        _ => None,
    }
}

fn destination(error: &ErrorBody) -> Option<SessionRef> {
    let to: SessionRef =
        serde_json::from_value(error.detail.as_ref()?.get("moved_to")?.clone()).ok()?;
    (!to.runner.is_empty() && !to.harness.is_empty() && !to.session.is_empty()).then_some(to)
}

fn reported_session(error: &ErrorBody) -> Option<Option<SessionRef>> {
    error
        .detail
        .as_ref()?
        .get("session")
        .map(|named| serde_json::from_value(named.clone()).ok())
}

fn failed() -> CallError {
    CallError::Module(ErrorBody {
        code: CODE.into(),
        message: FAILED.into(),
        detail: None,
    })
}

impl SessionMoves {
    pub fn current(&self, session: &SessionRef) -> SessionRef {
        self.0.lock().unwrap().resolve(session).0.clone()
    }

    /// Also refresh panes holding their original name when the watch names the new one.
    pub fn aliases(&self, current: &SessionRef) -> Vec<SessionRef> {
        let held = self.0.lock().unwrap();
        let at = held.resolve(current).0;
        held.next
            .keys()
            .filter(|alias| held.resolve(alias).0 == at)
            .cloned()
            .chain(std::iter::once(at.clone()))
            .collect()
    }

    fn take_changed(&self) -> Vec<(SessionRef, SessionRef)> {
        let mut held = self.0.lock().unwrap();
        std::mem::take(&mut held.changed)
            .into_iter()
            .map(|old| {
                let current = held.resolve(&old).0.clone();
                (old, current)
            })
            .collect()
    }

    fn redirect(
        &self,
        asked: &[SessionRef],
        from: Option<&SessionRef>,
        error: &ErrorBody,
    ) -> Option<SessionRef> {
        let mut held = self.0.lock().unwrap();
        if let (Some(from), Some(to)) = (from, destination(error)) {
            let current = held.resolve(from).0;
            if current != from {
                return Some(current.clone());
            }
            if held.remember(from, &to) {
                return Some(held.resolve(&to).0.clone());
            }
        }
        if held
            .failures
            .insert(from.map_or_else(|| asked.to_vec(), |from| vec![from.clone()]))
        {
            crate::log_line!("context: {FAILED} {asked:?}: {:?}", error.message);
        }
        None
    }

    /// `Some(true)` tells the window to replace the ended watch with its new scope.
    /// `Some(false)` is a final move refusal; `None` is another watch failure.
    pub async fn watch_refused(
        &self,
        conn: &Conn,
        params: &Value,
        error: &CallError,
    ) -> Option<bool> {
        self.watch_refused_with(params, error, |params| async move {
            conn.call(Op::McContextHead, &params, call_options()).await
        })
        .await
    }

    async fn watch_refused_with<F, Fut>(
        &self,
        params: &Value,
        error: &CallError,
        probe: F,
    ) -> Option<bool>
    where
        F: Fn(Value) -> Fut,
        Fut: Future<Output = Result<Vec<u8>, CallError>>,
    {
        let error = refusal(error)?;
        let asked: Vec<SessionRef> = params
            .get("sessions")
            .and_then(|sessions| serde_json::from_value(sessions.clone()).ok())
            .unwrap_or_default();
        let from = match (
            reported_session(error),
            asked.as_slice(),
            destination(error),
        ) {
            (Some(named), _, _) => named.filter(|named| asked.contains(named)),
            (None, [only], _) => Some(only.clone()),
            (None, several, Some(to)) if !several.is_empty() => {
                // Older servers only named the destination. Read each chat's
                // head until one returns the same refusal.
                let find = async {
                    for session in several {
                        if let Err(error) = probe(serde_json::json!({"session": session})).await
                            && refusal(&error).and_then(destination).as_ref() == Some(&to)
                        {
                            return Some(session.clone());
                        }
                    }
                    None
                };
                tokio::time::timeout(call_options().timeout, find)
                    .await
                    .ok()
                    .flatten()
            }
            _ => None,
        };
        Some(self.redirect(&asked, from.as_ref(), error).is_some())
    }

    /// Sends a Magic Context read and returns the name it actually succeeded under.
    pub async fn read(
        &self,
        conn: &Conn,
        op: Op,
        params: Value,
    ) -> Result<(Vec<u8>, Option<SessionRef>), CallError> {
        self.read_with(op, params, |params| async move {
            conn.call(op, &params, call_options()).await
        })
        .await
    }

    pub(in crate::wire) async fn read_with<F, Fut>(
        &self,
        op: Op,
        mut params: Value,
        call: F,
    ) -> Result<(Vec<u8>, Option<SessionRef>), CallError>
    where
        F: Fn(Value) -> Fut,
        Fut: Future<Output = Result<Vec<u8>, CallError>>,
    {
        let mut at = match op {
            Op::McSessionData
            | Op::McContextStates
            | Op::McContextHead
            | Op::McContextHeadSection
            | Op::McContextCacheWhy
            | Op::McNotesPage
            | Op::McFactsPage => params
                .get("session")
                .and_then(|session| serde_json::from_value::<SessionRef>(session.clone()).ok())
                .map(|session| self.current(&session)),
            _ => return call(params).await.map(|body| (body, None)),
        };
        let mut seen = Vec::new();
        loop {
            if let Some(session) = &at {
                params["session"] = serde_json::json!(session);
            }
            let request = params.clone();
            // A moved session can take another call. Time each answer, not the
            // whole attempt to find the session under its current name.
            let sent =
                matches!(op, Op::McNotesPage | Op::McSessionData).then(tokio::time::Instant::now);
            let answer = call(request).await;
            if let Some(ms) = sent.map(|sent| sent.elapsed().as_millis())
                && ms >= 300
                && let Some(at) = &at
            {
                let (pane, section) = if op == Op::McNotesPage {
                    ("notes", String::new())
                } else {
                    let section = params["section"]
                        .as_str()
                        .map_or_else(String::new, |section| format!(" ({section})"));
                    ("context", section)
                };
                let (action, time) = if answer.is_ok() {
                    ("answered", "in")
                } else {
                    ("failed", "after")
                };
                crate::log_line!(
                    "{pane}: {}: magic-context {action} {}{section} {time} {ms} ms",
                    at.session,
                    op.name(),
                );
            }
            let error = match answer {
                Ok(body) => return Ok((body, at)),
                Err(error) => error,
            };
            let Some(moved) = refusal(&error) else {
                return Err(error);
            };
            let asked = at.as_slice();
            let from = match reported_session(moved) {
                None => at.as_ref(),
                Some(reported) => at.as_ref().filter(|at| Some(*at) == reported.as_ref()),
            };
            if let Some(next) = self.redirect(asked, from, moved)
                && seen.len() < MAX_HOPS
                && !seen.contains(&next)
            {
                seen.extend(at.take());
                at = Some(next);
            } else {
                return Err(failed());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, collections::VecDeque, future::ready, time::Duration};

    use serde_json::json;

    use super::*;
    use crate::log::capture;

    fn chat(harness: &str, session: &str) -> SessionRef {
        SessionRef {
            harness: harness.into(),
            runner: "mock-runner".into(),
            session: session.into(),
        }
    }

    fn pinned() -> ErrorBody {
        serde_json::from_slice(include_bytes!("../../../../../fixtures/mc-app-read-local-move-samples-v2/context-states-session-moved.json")).unwrap()
    }

    /// The same refusal from a server that predates `detail.session`.
    fn older() -> ErrorBody {
        let mut body = pinned();
        body.detail
            .as_mut()
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove("session");
        body
    }

    fn moved_to(session: &SessionRef) -> CallError {
        CallError::Module(ErrorBody {
            code: CODE.into(),
            message: "Detail available to operators only".into(),
            detail: Some(json!({ "moved_to": session })),
        })
    }

    fn check_slow_pane_read(op: Op, section: Option<&str>, pane: &str, operation: &str) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build()
            .unwrap();
        let moves = SessionMoves::default();
        let mut params = json!({"session": chat("mock", "pane-session")});
        if let Some(section) = section {
            params["section"] = json!(section);
        }
        let logs = capture(|| {
            runtime.block_on(async {
                for (ms, answered) in [(299, true), (299, false), (300, true), (420, false)] {
                    let result = moves
                        .read_with(op, params.clone(), |_| async move {
                            tokio::time::advance(Duration::from_millis(ms)).await;
                            if answered {
                                Ok(b"{}".to_vec())
                            } else {
                                Err(CallError::OutcomeUnknown("test timeout".into()))
                            }
                        })
                        .await;
                    assert_eq!(result.is_ok(), answered);
                }
            });
        });
        assert_eq!(logs.len(), 2, "only the slow reads should log: {logs:?}");
        assert!(logs[0].ends_with(&format!(
            "{pane}: pane-session: magic-context answered {operation} in 300 ms\n"
        )));
        assert!(logs[1].ends_with(&format!(
            "{pane}: pane-session: magic-context failed {operation} after 420 ms\n"
        )));
    }

    #[test]
    fn slow_pane_read_notes_logs_once_and_quick_is_quiet() {
        check_slow_pane_read(Op::McNotesPage, None, "notes", "notes.page");
    }

    #[test]
    fn slow_pane_read_context_meta_logs_once_and_quick_is_quiet() {
        check_slow_pane_read(
            Op::McSessionData,
            Some("meta"),
            "context",
            "session_data.read (meta)",
        );
    }

    #[test]
    fn slow_pane_read_context_summarizer_logs_once_and_quick_is_quiet() {
        check_slow_pane_read(
            Op::McSessionData,
            Some("summarizer"),
            "context",
            "session_data.read (summarizer)",
        );
    }

    #[test]
    fn slow_pane_read_context_breakdown_logs_once_and_quick_is_quiet() {
        check_slow_pane_read(
            Op::McSessionData,
            Some("token_breakdown"),
            "context",
            "session_data.read (token_breakdown)",
        );
    }

    #[test]
    fn slow_pane_read_times_attempts_separately_after_a_move() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build()
            .unwrap();
        let old = chat("mock", "former-session");
        let new = chat("mock", "current-session");
        let logs = capture(|| {
            runtime.block_on(async {
                let result = SessionMoves::default()
                    .read_with(Op::McNotesPage, json!({"session": old}), |params| {
                        let moved = params["session"]["session"] == old.session;
                        let next = &new;
                        async move {
                            tokio::time::advance(Duration::from_millis(if moved {
                                240
                            } else {
                                350
                            }))
                            .await;
                            if moved {
                                Err(moved_to(next))
                            } else {
                                Ok(b"{}".to_vec())
                            }
                        }
                    })
                    .await;
                assert_eq!(result.unwrap().1.as_ref(), Some(&new));
            });
        });
        let timings: Vec<_> = logs
            .iter()
            .filter(|line| line.contains("notes: "))
            .collect();
        assert_eq!(timings.len(), 1, "{logs:?}");
        assert!(
            timings[0]
                .ends_with("notes: current-session: magic-context answered notes.page in 350 ms\n")
        );
    }

    #[test]
    fn decodes_the_pinned_context_states_refusal() {
        let body = pinned();
        assert_eq!(body.code, CODE);
        assert_eq!(destination(&body), Some(chat("claude-code", "app-target")));
        assert_eq!(
            reported_session(&body),
            Some(Some(chat("mock", "app-source")))
        );
        assert_eq!(reported_session(&older()), None);
    }

    async fn states_read(
        moves: &SessionMoves,
        old: &SessionRef,
        replies: Vec<Result<Vec<u8>, CallError>>,
    ) -> (Vec<SessionRef>, Result<SessionRef, String>) {
        let asked = RefCell::new(Vec::new());
        let replies = RefCell::new(VecDeque::from(replies));
        let result = moves
            .read_with(
                Op::McContextStates,
                json!({"session": old, "message_ids": ["m1"]}),
                |params| {
                    assert_eq!(params["message_ids"], json!(["m1"]));
                    asked
                        .borrow_mut()
                        .push(serde_json::from_value(params["session"].clone()).unwrap());
                    ready(
                        replies
                            .borrow_mut()
                            .pop_front()
                            .expect("only the expected reads"),
                    )
                },
            )
            .await;
        (
            asked.into_inner(),
            result
                .map(|(_, at)| at.unwrap())
                .map_err(|error| super::super::describe(&error)),
        )
    }

    #[tokio::test]
    async fn states_follows_one_move_and_reuses_it_on_later_reads() {
        let moves = SessionMoves::default();
        let old = chat("mock", "app-source");
        let new = chat("claude-code", "app-target");
        let (asked, answer) = states_read(
            &moves,
            &old,
            vec![Err(CallError::Module(pinned())), Ok(vec![])],
        )
        .await;
        assert_eq!(
            asked,
            [old.clone(), new.clone()],
            "retries the same read on the destination"
        );
        assert_eq!(answer, Ok(new.clone()));
        let (asked, _) = states_read(&moves, &old, vec![Ok(vec![])]).await;
        assert_eq!(asked, [new]);
    }

    #[tokio::test]
    async fn states_follows_two_moves() {
        let moves = SessionMoves::default();
        let old = chat("mock", "old");
        let middle = chat("claude-code", "middle");
        let new = chat("pi", "new");
        let (asked, answer) = states_read(
            &moves,
            &old,
            vec![Err(moved_to(&middle)), Err(moved_to(&new)), Ok(vec![])],
        )
        .await;
        assert_eq!(asked, [old.clone(), middle, new.clone()]);
        assert_eq!(answer, Ok(new.clone()));
        assert_eq!(moves.current(&old), new);
    }

    #[tokio::test]
    async fn states_rejects_a_move_back_to_a_chat_it_has_followed() {
        let moves = SessionMoves::default();
        let old = chat("mock", "old");
        let new = chat("claude-code", "new");
        let (asked, answer) =
            states_read(&moves, &old, vec![Err(moved_to(&new)), Err(moved_to(&old))]).await;
        assert_eq!(asked, [old.clone(), new.clone()]);
        assert_eq!(answer, Err(FAILED.into()));
        assert_eq!(moves.current(&old), new);
    }

    #[tokio::test]
    async fn states_stops_after_three_moves() {
        let moves = SessionMoves::default();
        let sessions: Vec<_> = (0..5).map(|id| chat("mock", &id.to_string())).collect();
        let replies = sessions[1..].iter().map(|to| Err(moved_to(to))).collect();
        let (asked, answer) = states_read(&moves, &sessions[0], replies).await;
        assert_eq!(asked, sessions[..4]);
        assert_eq!(answer, Err(FAILED.into()));
        assert_eq!(moves.current(&sessions[0]), sessions[3]);
    }

    async fn rejects_detail(detail: Value) {
        let moves = SessionMoves::default();
        let old = chat("mock", "old");
        let error = CallError::Module(ErrorBody {
            detail: Some(detail),
            ..pinned()
        });
        let (asked, answer) = states_read(&moves, &old, vec![Err(error)]).await;
        assert_eq!(asked, std::slice::from_ref(&old));
        assert_eq!(answer, Err(FAILED.into()));
        assert_eq!(moves.current(&old), old);
    }

    #[tokio::test]
    async fn states_does_not_follow_without_moved_to() {
        rejects_detail(json!({})).await;
    }

    #[tokio::test]
    async fn states_does_not_follow_an_unreadable_moved_to() {
        rejects_detail(
            json!({"moved_to": {"harness": "claude-code", "session": "missing-runner"}}),
        )
        .await;
    }

    #[tokio::test]
    async fn the_watch_uses_the_session_named_by_the_refusal_without_probing() {
        let moves = SessionMoves::default();
        let sample: Value = serde_json::from_slice(include_bytes!(
            "../../../../../fixtures/mc-app-read-local-move-samples-v2/context-watch-second-session-moved.json"
        ))
        .unwrap();
        let body: ErrorBody = serde_json::from_value(sample["refusal"].clone()).unwrap();
        let params = sample["request"]["params"].clone();
        // The watch named two chats; the refusal says the second one moved.
        let first = chat("claude-code", "app-target");
        let moved = SessionRef {
            runner: "unseen-runner".into(),
            ..chat("mock", "app-source")
        };
        let new = chat("claude-code", "app-target");
        let answer = moves
            .watch_refused_with(
                &params,
                &CallError::Module(body),
                |_| -> std::future::Ready<Result<Vec<u8>, CallError>> {
                    panic!("a named rejection needs no head probe");
                },
            )
            .await;
        assert_eq!(answer, Some(true));
        assert_eq!(moves.current(&first), first);
        assert_eq!(moves.current(&moved), new);
    }

    #[tokio::test]
    async fn an_older_multi_session_watch_refusal_probes_heads_to_find_the_moved_chat() {
        let moves = SessionMoves::default();
        let first = chat("mock", "another");
        let moved = chat("mock", "app-source");
        let new = chat("claude-code", "app-target");
        let params = json!({"sessions": [first, moved]});
        let asked = RefCell::new(Vec::new());
        let answer = moves
            .watch_refused_with(&params, &CallError::Module(older()), |params| {
                let session: SessionRef =
                    serde_json::from_value(params["session"].clone()).unwrap();
                asked.borrow_mut().push(session.clone());
                ready(if session == moved {
                    Err(CallError::Module(older()))
                } else {
                    Ok(vec![])
                })
            })
            .await;
        assert_eq!(answer, Some(true));
        assert_eq!(asked.into_inner(), [first.clone(), moved.clone()]);
        assert_eq!(moves.current(&first), first);
        assert_eq!(moves.current(&moved), new);
    }
}
