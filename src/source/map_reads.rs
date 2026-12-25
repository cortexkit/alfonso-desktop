//! Read the context states of the messages held by visible maps and chats.
//! The core scheduler decides which batch is next and when another round can start.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use alfonso_core::wire::context::{self, CallMark, SessionRef, States};
use alfonso_core::wire::map_states::{self, MapRequest, MapStates};
use alfonso_core::wire::transcript::{Key, Transcript};

use super::{Data, Live};
use crate::shown::{Shown, ShownBy};

enum Batch {
    Read(MapRequest),
    Wait(Duration),
}

fn due_batch(
    states: &mut MapStates,
    session: &SessionRef,
    held: &Transcript,
    now: Instant,
) -> Option<Batch> {
    if let Some(wait) = states.wait(session, now) {
        return Some(Batch::Wait(wait));
    }
    states.request(session, held, now).map(Batch::Read)
}

impl Data {
    fn show_maps(&mut self, keys: impl IntoIterator<Item = Key>) {
        let sessions: HashSet<_> = keys
            .into_iter()
            .filter_map(|key| self.runners.context_ref(key))
            .collect();
        for session in self.map_sessions.difference(&sessions) {
            ShownBy::quiet(&mut self.map_states).release(session);
            if !self.map_states.reads(session) {
                ShownBy::forget(&mut self.map_states, session);
            }
        }
        for session in sessions.difference(&self.map_sessions) {
            ShownBy::apply_key(&mut self.map_states, session, |held| {
                let new = !held.reads(session);
                held.acquire(session);
                new
            });
        }
        if sessions != *self.map_sessions {
            self.map_overlays.keep(|session| sessions.contains(session));
            // Stored only when it changed: storing an equal set is a write.
            *self.map_sessions = sessions;
        }
    }

    fn show_map_chats(&mut self, keys: impl IntoIterator<Item = Key>) -> HashSet<SessionRef> {
        let chats: HashSet<_> = keys
            .into_iter()
            .filter_map(|key| self.runners.context_ref(key))
            .collect();
        let shown: Vec<_> = chats.iter().cloned().collect();
        if self.map_states.shows_other_than(&shown) {
            // Adding or releasing a chat never changes the states a map holds.
            ShownBy::quiet(&mut self.map_states).show(&shown);
            ShownBy::forget_removed(&mut self.map_states, |session, held| !held.reads(session));
        }
        let sessions: HashSet<_> = self.map_sessions.union(&chats).cloned().collect();
        self.map_revisions
            .retain(|session, _| sessions.contains(session));
        sessions
    }

    pub(crate) fn apply_map_states(
        &mut self,
        session: &SessionRef,
        request: &MapRequest,
        answer: Result<States, String>,
    ) {
        if !self.map_states.reads(session) {
            return;
        }
        let changed = matches!(&answer, Ok(States::Ready { messages, .. }) if messages.iter().any(|m| self.map_states.state(session, &m.message_id) != Some(m)));
        // Maps also draw progress and failures. Chats need only the message
        // states, so round bookkeeping and equal replies don't wake them.
        ShownBy::apply_key(&mut self.map_states, session, |states| {
            let held = states.held(session);
            states.apply(request, answer);
            held
        });
        if changed {
            self.map_revision += 1;
            self.map_revisions
                .insert(session.clone(), self.map_revision);
        }
    }

    pub(crate) fn chat_marks(&self, key: &Key) -> Option<crate::chat::live::Marks<'_>> {
        let session = self.runners.context_ref(key.clone())?;
        let revision = *self.map_revisions.get(&session)?;
        Some(crate::chat::live::Marks {
            states: ShownBy::peek(&self.map_states),
            session,
            revision,
        })
    }

    /// What Magic Context did to the stored call with part key `part_key` in
    /// message `message` of chat `key`, read as the chat's rows read it
    /// ([`Self::chat_marks`]): `None` while the chat's states are not known,
    /// and no mark when they name none for the call. The states are read
    /// through the session's own entry, so whatever is drawn from the mark is
    /// built again when they change.
    pub(crate) fn call_mark(
        &self,
        key: &Key,
        message: &str,
        part_key: Option<&str>,
    ) -> Option<Option<CallMark<'_>>> {
        let marks = self.chat_marks(key)?;
        let states = ShownBy::of(&self.map_states, &marks.session);
        Some(
            states
                .state(&marks.session, message)
                .and_then(|state| state.call_mark(part_key)),
        )
    }

    #[cfg(test)]
    pub(crate) fn map_request_at(
        &mut self,
        session: &SessionRef,
        now: Instant,
    ) -> Option<MapRequest> {
        let key = (session.harness.clone(), session.session.clone());
        let held = self.transcripts.of(&key)?;
        match due_batch(ShownBy::quiet(&mut self.map_states), session, held, now)? {
            Batch::Read(request) => Some(request),
            Batch::Wait(_) => None,
        }
    }
}

impl Live {
    /// Reads the context states of the chats in sight that maps (`maps`) and
    /// chat panes (`chats`) draw. `covered` are the chats of maps (true) and
    /// chat panes on pages a quick session covers: their states are kept for
    /// Back, since letting them go would clear every mark in the chat until a
    /// new read came, and are read only where a chat in sight reads them.
    pub(crate) fn read_map_states<'a>(
        &self,
        data: &mut Data,
        maps: impl IntoIterator<Item = &'a Key>,
        chats: impl IntoIterator<Item = &'a Key>,
        covered: &[(bool, Key)],
    ) {
        let kept = |map: bool| {
            covered
                .iter()
                .filter(move |(is, _)| *is == map)
                .map(|(_, key)| key)
        };
        let (maps, chats): (HashSet<_>, HashSet<_>) =
            (maps.into_iter().collect(), chats.into_iter().collect());
        data.show_maps(maps.iter().copied().chain(kept(true)).cloned());
        let sessions = data.show_map_chats(chats.iter().copied().chain(kept(false)).cloned());
        if self.here_conn().is_none() {
            return;
        }
        let now = Instant::now();
        for session in sessions {
            let key = (session.harness.clone(), session.session.clone());
            // Only a map in sight has older messages and its overlays read.
            let map = maps.contains(&&key);
            if !map && !chats.contains(&&key) || data.transcripts.of(&key).is_none() {
                continue;
            }
            let Some(reached) = self.reach_chat(data, &key) else {
                continue;
            };
            let Some(held) = data.transcripts.of(&key) else {
                continue;
            };
            let states = ShownBy::quiet(&mut data.map_states);
            let older = map && states.needs_older(&session, held);
            let batch = due_batch(states, &session, held, now);
            if map
                && let Some(request) =
                    Shown::quiet(&mut data.map_overlays).states_request(&session, held)
            {
                data.map_overlays.begin_states(&request);
                let sent = request.clone();
                let conn = reached.conn.clone();
                let moves = data.context_moves.on(&conn);
                let task = self
                    .runtime
                    .spawn(async move { context::fetch_states(&conn, &moves, &sent).await });
                let read = task.abort_handle();
                let (out, guard) = (self.out.clone(), reached.clone());
                self.spawn_reached(data, &reached, async move {
                    let answer = task
                        .await
                        .unwrap_or_else(|error| Err(format!("The read stopped: {error}")));
                    out.change(move |data| {
                        if guard.current(data) {
                            data.map_overlays.apply_states(request, answer);
                        }
                    });
                });
                self.close_with(data, &reached, read);
            }
            match batch {
                Some(Batch::Wait(wait)) => {
                    ShownBy::quiet(&mut data.map_states).begin_wait(&session);
                    let (out, session) = (self.out.clone(), session.clone());
                    self.runtime.spawn(async move {
                        tokio::time::sleep(wait).await;
                        out.change(move |data| {
                            ShownBy::quiet(&mut data.map_states).end_wait(&session)
                        });
                    });
                }
                Some(Batch::Read(request)) => {
                    ShownBy::apply_key(&mut data.map_states, &session, |states| {
                        let held = states.held(&session);
                        states.begin(&request, now);
                        held
                    });
                    let sent = request.clone();
                    let conn = reached.conn.clone();
                    let moves = data.context_moves.on(&conn);
                    let task = self
                        .runtime
                        .spawn(async move { map_states::fetch(&conn, &moves, &sent).await });
                    let read = task.abort_handle();
                    let (out, guard) = (self.out.clone(), reached.clone());
                    self.spawn_reached(data, &reached, async move {
                        let answer = task
                            .await
                            .unwrap_or_else(|error| Err(format!("The read stopped: {error}")));
                        out.change(move |data| {
                            if guard.current(data) {
                                data.apply_map_states(&session, &request, answer);
                            }
                        });
                    });
                    self.close_with(data, &reached, read);
                }
                None => {}
            }
            if older {
                self.read_older(data, &key, false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alfonso_core::live_context::Runners;
    use alfonso_core::wire::Link;
    use alfonso_core::wire::context::States;
    use alfonso_core::wire::map_states::ROUND_GAP;

    fn scene() -> (Data, SessionRef, Transcript, Instant) {
        let now = Instant::now();
        let mut data = Data::new(Link::Connecting);
        let key = ("opencode2".to_string(), "s".to_string());
        *data.runners = Runners::knowing(key.clone(), "thalamus-harness".into(), now);
        let mut chat = Transcript::default();
        chat.messages.push(
            serde_json::from_value(serde_json::json!({
                "messageId": "m2", "role": "assistant", "parts": [],
            }))
            .unwrap(),
        );
        data.show_maps([key.clone()]);
        let session = data.runners.context_ref(key).unwrap();
        (data, session, chat, now)
    }

    fn states() -> States {
        let pin: serde_json::Value = serde_json::from_str(include_str!(
            "../../fixtures/mc-app-read-samples-v18/states.json"
        ))
        .unwrap();
        let response = context::result_of(pin["response"].to_string().as_bytes()).unwrap();
        context::states(&response).unwrap()
    }

    #[test]
    fn a_batch_is_asked_once_and_retries_only_after_the_core_gap() {
        let (mut data, session, messages, now) = scene();
        let Some(Batch::Read(first)) = due_batch(&mut data.map_states, &session, &messages, now)
        else {
            panic!("first map batch is due");
        };
        data.map_states.begin(&first, now);
        assert!(
            due_batch(&mut data.map_states, &session, &messages, now).is_none(),
            "a map batch was asked twice while in flight"
        );
        data.map_states.apply(&first, Err("not available".into()));
        assert!(
            matches!(due_batch(&mut data.map_states, &session, &messages, now), Some(Batch::Wait(gap)) if gap == ROUND_GAP)
        );
        data.map_states.begin_wait(&session);
        assert!(
            due_batch(&mut data.map_states, &session, &messages, now).is_none(),
            "the retry timer is already set"
        );
        data.map_states.end_wait(&session);
        let retry_at = now + ROUND_GAP;
        let Some(Batch::Read(retry)) =
            due_batch(&mut data.map_states, &session, &messages, retry_at)
        else {
            panic!("the map batch retries after the gap");
        };
        data.map_states.begin(&retry, retry_at);
        data.map_states.apply(&retry, Ok(states()));
        assert!(
            due_batch(&mut data.map_states, &session, &messages, retry_at).is_none(),
            "a completed batch was asked again"
        );
    }

    #[test]
    fn a_latest_overlay_is_asked_once_until_the_watch_marks_it_changed() {
        let (mut data, session, messages, _) = scene();
        let request = data
            .map_overlays
            .states_request(&session, &messages)
            .expect("the overlay is due");
        data.map_overlays.begin_states(&request);
        assert!(
            data.map_overlays
                .states_request(&session, &messages)
                .is_none(),
            "an overlay was asked twice while in flight"
        );
        assert!(
            data.map_overlays
                .apply_states(request, Err("offline".into()))
        );
        assert!(
            data.map_overlays
                .states_request(&session, &messages)
                .is_none(),
            "an overlay waits for a watch change after a failure"
        );
        data.map_overlays.read_again(&session);
        let retry = data
            .map_overlays
            .states_request(&session, &messages)
            .expect("the overlay retries when the watch marks it changed");
        data.map_overlays.begin_states(&retry);
        assert!(data.map_overlays.apply_states(retry, Ok(states())));
        assert!(
            data.map_overlays
                .states_request(&session, &messages)
                .is_none(),
            "a completed overlay was asked again"
        );
    }

    #[test]
    fn hiding_the_map_releases_both_reads() {
        let (mut data, session, messages, _) = scene();
        let request = data
            .map_overlays
            .states_request(&session, &messages)
            .unwrap();
        data.map_overlays.begin_states(&request);
        data.show_maps([]);
        assert!(!data.map_states.reads(&session));
        assert!(data.map_overlays.of(&session).is_none());
    }
}
