//! Follow the context of the home sessions in sight. The data layer owns
//! session names, watch lifetimes, and when a read can be made again.

use std::time::{Duration, Instant};

use alfonso_core::live_context::{ContextSessions, ShownHome};
use alfonso_core::wire::conn::Conn;
use alfonso_core::wire::context::{self, ContextWatch, SessionRead, SessionRef};
use alfonso_core::wire::summarizer::{self, Summarizer};
use alfonso_core::wire::{sessions, transcript};
use tokio::sync::mpsc;

use super::reach::{Away, Reached};
use super::{Data, Live};
use crate::shown::{Shown, ShownBy};

const RENEW_SESSIONS: Duration = Duration::from_secs(5);

#[derive(Debug, PartialEq, Eq)]
enum Section {
    Breakdown,
    Meta,
    /// What Magic Context's summarizer does for the chat, for the Context
    /// pane's line, the chat's end and the "Summarize history" sheet.
    Summarizer,
}

/// The shown Alfonsos with a home session, as `Data::chat_of` says: an
/// Alfonso read from a paired computer has its home from that computer.
fn homes(data: &Data, shown: &[String]) -> Vec<ShownHome> {
    shown
        .iter()
        .filter_map(|agent| {
            Some(ShownHome {
                agent: agent.clone(),
                key: data.chat_of(agent)?,
            })
        })
        .collect()
}

/// Use the current names before checking the sections' demand: a new runner
/// makes the old name obsolete even though the home session hasn't changed.
fn due(data: &Data, shown: &[String]) -> (ContextSessions, Vec<(SessionRef, Section)>) {
    let sessions = ContextSessions::for_homes(&homes(data, shown), &data.runners);
    let mut reads = Vec::new();
    for session in sessions.sessions() {
        if !data.breakdowns.asked(session) {
            reads.push((session.clone(), Section::Breakdown));
        }
        if !data.metas.asked(session) {
            reads.push((session.clone(), Section::Meta));
        }
        if !data.summarizers.asked(session) {
            reads.push((session.clone(), Section::Summarizer));
        }
    }
    (sessions, reads)
}

impl Data {
    pub(crate) fn apply_context_sessions(
        &mut self,
        agent: &str,
        event: alfonso_core::wire::SnapshotEvent<sessions::Notice>,
    ) {
        let paired = self.away(agent).is_some();
        let previous = paired.then(|| self.sessions.head_of(agent)).flatten();
        crate::shown::ShownBy::apply_key(&mut self.sessions, agent, |held| {
            held.agent(agent).apply(event)
        });
        if paired {
            let current = self.sessions.head_of(agent);
            self.home_changed(agent, previous.as_ref(), current.as_ref());
        }
    }

    pub(crate) fn apply_context_runner(
        &mut self,
        key: transcript::Key,
        answer: Result<Option<String>, ()>,
        watched: Option<Option<String>>,
        now: Instant,
    ) {
        Shown::apply(&mut self.runners, |held| {
            held.answered(key, answer, watched, now)
        });
    }

    /// How many context watches are open, one per connection.
    #[cfg(test)]
    pub(crate) fn context_watch_count(&self) -> usize {
        self.context_watch.count() + usize::from(self.magic_context_driver.holds_watch())
    }

    /// Entorhinal's watch on the Alfonso's computer lists `home` as its one
    /// open head session, as a test or a picture sets it up.
    pub(crate) fn scene_head(&mut self, agent: &str, home: &alfonso_core::wire::transcript::Key) {
        let body = serde_json::json!({"kind": "resync", "sessions": [{
            "harness": home.0, "session": home.1, "runner": "broca", "registered_at_ms": 1,
        }]});
        let (notice, _) = sessions::notice(body.to_string().as_bytes()).unwrap();
        self.apply_context_sessions(
            agent,
            alfonso_core::wire::SnapshotEvent::Notice(notice, Vec::new()),
        );
    }

    /// The sessions Entorhinal's watch lists for the Alfonso.
    #[cfg(test)]
    pub(crate) fn sessions_of_agent(
        &self,
        agent: &str,
    ) -> Vec<alfonso_core::wire::transcript::Key> {
        self.sessions.keys_of(agent)
    }

    #[cfg(test)]
    pub(crate) fn apply_breakdown(&mut self, session: &SessionRef, answer: context::Breakdown) {
        self.breakdowns.answered(session, Ok(answer));
    }

    #[cfg(test)]
    pub(crate) fn apply_meta(&mut self, session: &SessionRef, answer: context::Meta) {
        self.metas.answered(session, Ok(answer));
    }

    /// Holds `answer` as the summarizer read of `session`, as a read that
    /// answered would, for a test or a picture.
    pub(crate) fn apply_summarizer(&mut self, session: &SessionRef, answer: Summarizer) {
        self.summarizers.set_asked(session);
        self.summarizers.apply(session, Ok(answer));
    }

    pub(crate) fn read_context_again(&mut self, sessions: Vec<SessionRef>) {
        for session in sessions {
            ShownBy::quiet(&mut self.breakdowns).read_again(&session);
            ShownBy::quiet(&mut self.metas).read_again(&session);
            // The notice names the chat, not what changed in it, so a change
            // to its summarizer comes as any other notice for the chat.
            ShownBy::quiet(&mut self.summarizers).read_again(&session);
            ShownBy::quiet(&mut self.map_states).read_again(&session);
            Shown::quiet(&mut self.map_overlays).read_again(&session);
        }
    }

    /// Ends read demand for sessions no pane shows, keeping the last good
    /// section for each kind of reading a pane can return to.
    fn keep_context(&mut self, sessions: &ContextSessions) {
        // A session another runner serves now is the same chat.
        fn carry<T>(reads: &mut ShownBy<SessionRef, SessionRead<T>>, sessions: &ContextSessions) {
            for session in sessions.sessions() {
                ShownBy::apply_key(reads, session, |held| held.carry(session));
            }
        }
        carry(&mut self.breakdowns, sessions);
        carry(&mut self.metas, sessions);
        carry(&mut self.summarizers, sessions);
        ShownBy::quiet(&mut self.breakdowns).keep_for_revisit(|session| sessions.keeps(session));
        ShownBy::quiet(&mut self.metas).keep_for_revisit(|session| sessions.keeps(session));
        ShownBy::quiet(&mut self.summarizers).keep_for_revisit(|session| sessions.keeps(session));
        ShownBy::forget_removed(&mut self.breakdowns, |session, _| !sessions.keeps(session));
        ShownBy::forget_removed(&mut self.metas, |session, _| !sessions.keeps(session));
        ShownBy::forget_removed(&mut self.summarizers, |session, _| !sessions.keeps(session));
    }
}

/// Magic Context's watches: one per connection a shown session is read
/// through, each over that connection's sessions with its own cap of
/// sessions, since each computer's Magic Context limits its own watches.
#[derive(Default)]
pub(crate) struct ContextWatches(Vec<(Conn, ContextWatch)>);

/// Whether two connections reach the same computer the same way: this
/// computer, or the same live link to a paired one.
fn same_conn(left: &Conn, right: &Conn) -> bool {
    match (left, right) {
        (Conn::Here(_), Conn::Here(_)) => true,
        (Conn::Paired { link: left, .. }, Conn::Paired { link: right, .. }) => {
            std::sync::Arc::ptr_eq(left, right)
        }
        _ => false,
    }
}

impl ContextWatches {
    fn covers(&self, wanted: &[(Conn, Vec<SessionRef>)]) -> bool {
        self.0.len() == wanted.len()
            && wanted.iter().all(|(conn, sessions)| {
                self.0
                    .iter()
                    .any(|(held, watch)| same_conn(held, conn) && watch.covers(sessions))
            })
    }

    /// How many watches are open, one per connection.
    #[cfg(test)]
    pub(crate) fn count(&self) -> usize {
        self.0.len()
    }
}

impl Live {
    /// Asks for the breakdown of a named delegated session rather than an Alfonso's home.
    pub(super) fn work_breakdown(&self, data: &mut Data, reached: &Reached, session: SessionRef) {
        self.read_section(
            data,
            reached,
            session,
            "token_breakdown",
            context::breakdown,
            |data| &mut data.work_breakdowns,
        );
    }

    /// Reads what Magic Context says about the home session of each agent
    /// in `shown`, the agents (Alfonsos) the window shows, each from the
    /// computer it is read from. The built-in design sample has no daemon
    /// connection and never calls this.
    pub fn read_context(&mut self, data: &mut Data, shown: &[String]) {
        if self.here_conn().is_none() {
            return;
        }
        let changed: Vec<_> = data
            .context_moves
            .take_changed()
            .map(|(computer, from, to)| (computer.map(str::to_owned), from, to))
            .collect();
        let homes = homes(data, shown);
        for (computer, session, at) in changed {
            ShownBy::quiet(&mut data.breakdowns).read_if_moved(&session, &at);
            ShownBy::quiet(&mut data.metas).read_if_moved(&session, &at);
            ShownBy::quiet(&mut data.summarizers).read_if_moved(&session, &at);
            if session.harness != at.harness {
                let key = (session.harness, session.session);
                let agent = homes
                    .iter()
                    .find(|home| {
                        home.key == key
                            && data.write_place(&home.agent).fingerprint() == computer.as_deref()
                    })
                    .map(|home| home.agent.as_str())
                    .or_else(|| {
                        data.chat_agent(&key).filter(|agent| {
                            data.chat_of(agent).as_ref() == Some(&key)
                                && data.write_place(agent).fingerprint() == computer.as_deref()
                        })
                    });
                if let Some(agent) = agent.map(str::to_owned) {
                    data.redirected_home(&agent, &key);
                }
            }
        }
        let now = Instant::now();
        // Demand must be renewed even when a quiet window receives no notices.
        if self.renew_sessions_at.is_none_or(|at| now >= at) {
            self.renew_sessions_at = None;
            if !homes.is_empty() {
                self.renew_sessions_at = Some(now + RENEW_SESSIONS);
                self.wake_in(RENEW_SESSIONS);
            }
        }
        // An Alfonso read from a paired computer learns its home from that
        // computer's sessions watch, so the watch is wanted before it has one.
        for agent in shown {
            if data.away(agent) == Some(Away::Paired)
                && !homes.iter().any(|home| &home.agent == agent)
                && let Some(reached) = self.reach(data, agent)
            {
                self.want_sessions(data, &reached, agent);
            }
        }
        for home in homes {
            let Some(reached) = self.reach(data, &home.agent) else {
                continue;
            };
            self.want_sessions(data, &reached, &home.agent);
            self.look_up_runner(data, &reached, home, now);
        }

        let (sessions, reads) = due(data, shown);
        self.watch_context(data, sessions.sessions());
        data.keep_context(&sessions);
        for (session, section) in reads {
            let key = (session.harness.clone(), session.session.clone());
            let Some(reached) = self.reach_chat(data, &key) else {
                continue;
            };
            match section {
                Section::Breakdown => self.read_section(
                    data,
                    &reached,
                    session,
                    "token_breakdown",
                    context::breakdown,
                    |data| &mut data.breakdowns,
                ),
                Section::Meta => {
                    self.read_section(data, &reached, session, "meta", context::meta, |data| {
                        &mut data.metas
                    })
                }
                Section::Summarizer => self.read_section_noted(
                    data,
                    &reached,
                    session,
                    "summarizer",
                    summarizer::summarizer,
                    |data| &mut data.summarizers,
                    note_paused,
                ),
            }
        }
    }

    /// A waiting send needs the open session even when its chat isn't shown.
    pub(crate) fn follow_moving_sessions(&self, data: &mut Data, agent: &str) {
        if let Some(reached) = self.reach(data, agent) {
            self.want_sessions(data, &reached, agent);
        }
    }

    fn want_sessions(&self, data: &mut Data, reached: &Reached, agent: &str) {
        // The sessions watch's state (when it was last wanted, its receiver,
        // its start) is bookkeeping no draw reads, and an Alfonso's entry made
        // here holds no runner yet, which a draw reads the same as no entry.
        let watch = &mut crate::shown::ShownBy::quiet(&mut data.sessions)
            .agent(agent)
            .watch;
        watch.want();
        let updates = watch.receiver();
        let started = watch.start().map(|wanted| (wanted, watch.sender()));
        if let Some(mut updates) = updates {
            let (out, agent, guard) = (self.out.clone(), agent.to_owned(), reached.clone());
            self.spawn_reached(data, reached, async move {
                while let Some(event) = updates.recv().await {
                    let (agent, guard) = (agent.clone(), guard.clone());
                    if !out.change(move |data| {
                        if guard.current(data) {
                            data.apply_context_sessions(&agent, event);
                        }
                    }) {
                        return;
                    }
                }
            });
        }
        if let Some((wanted, sender)) = started {
            self.spawn_reached(
                data,
                reached,
                sessions::follow(reached.conn.clone(), agent.to_owned(), wanted, sender),
            );
        }
    }

    fn look_up_runner(&self, data: &mut Data, reached: &Reached, home: ShownHome, now: Instant) {
        let ShownHome { agent, key } = home;
        let watched = data.sessions.runner(&agent, &key.0, &key.1);
        let Some(next) = data.runners.look_up(&key, watched, true, now) else {
            return;
        };
        let mut ask = false;
        Shown::apply(&mut data.runners, |held| {
            let (due, changed) = held.apply_lookup(&key, next, now);
            ask = due;
            changed
        });
        if !ask {
            return;
        }
        let (guard, out) = (reached.clone(), self.out.clone());
        self.spawn_reached(data, reached, async move {
            let answer = transcript::runner_of(&guard.conn, &key.0, &key.1)
                .await
                .map_err(|reason| {
                    alfonso_core::log_line!(
                        "context: {}: {reason}, so it is named by its harness",
                        key.1
                    )
                });
            out.change(move |data| {
                if !guard.current(data) {
                    return;
                }
                let watched = data.sessions.runner(&agent, &key.0, &key.1);
                data.apply_context_runner(key, answer, watched, Instant::now());
            });
        });
    }

    /// Keeps one watch per connection over that connection's sessions in
    /// `sessions`. A connection's watch is replaced only when its sessions
    /// change, and closed when it has none left.
    fn watch_context(&self, data: &mut Data, sessions: &[SessionRef]) {
        let mut wanted: Vec<(Conn, Vec<SessionRef>)> = Vec::new();
        let mut local = Vec::new();
        let here = self.here_conn();
        for session in sessions {
            let key = (session.harness.clone(), session.session.clone());
            let Some(reached) = self.reach_chat(data, &key) else {
                continue;
            };
            let session = data.context_moves.on(&reached.conn).current(session);
            if here
                .as_ref()
                .is_some_and(|here| same_conn(here, &reached.conn))
            {
                local.push(session);
                continue;
            }
            match wanted
                .iter_mut()
                .find(|(conn, _)| same_conn(conn, &reached.conn))
            {
                Some((_, held)) => {
                    if !held.contains(&session) {
                        held.push(session);
                    }
                }
                None => wanted.push((reached.conn, vec![session])),
            }
        }
        if let Some(here) = here {
            self.watch_magic_context(data, here, &local);
        }
        if data.context_watch.covers(&wanted) {
            return;
        }
        let watches = &mut data.context_watch.0;
        // A connection no session is read through any more closes its watch.
        watches.retain_mut(|(held, watch)| {
            let keep = wanted.iter().any(|(conn, _)| same_conn(conn, held));
            if !keep {
                let _ = watch.replace(Vec::new());
            }
            keep
        });
        for (conn, sessions) in wanted {
            let at = match watches.iter().position(|(held, _)| same_conn(held, &conn)) {
                Some(at) => at,
                None => {
                    watches.push((conn.clone(), ContextWatch::default()));
                    watches.len() - 1
                }
            };
            let watch = &mut watches[at].1;
            if watch.covers(&sessions) {
                continue;
            }
            let Some(follow) = watch.replace(sessions) else {
                continue;
            };
            let (tx, rx) = mpsc::unbounded_channel();
            let moves = data.context_moves.on(&conn);
            let task = self.runtime.spawn(follow.run(conn, moves, tx));
            watch.set_task(task.abort_handle());
            let out = self.out.clone();
            self.runtime
                .spawn(async move { out.forward(rx, Data::read_context_again_there) });
        }
    }

    fn read_section<T: Send + 'static, S: SectionStore<T> + 'static>(
        &self,
        data: &mut Data,
        reached: &Reached,
        session: SessionRef,
        section: &'static str,
        decode: fn(&[u8]) -> Result<T, String>,
        reads: fn(&mut Data) -> &mut S,
    ) {
        self.read_section_noted(data, reached, session, section, decode, reads, |_, _| {});
    }

    /// As `read_section`, with `note` told each answer that lands, for a
    /// section whose answers are worth a log line.
    #[allow(clippy::too_many_arguments)]
    fn read_section_noted<T: Send + 'static, S: SectionStore<T> + 'static>(
        &self,
        data: &mut Data,
        reached: &Reached,
        session: SessionRef,
        section: &'static str,
        decode: fn(&[u8]) -> Result<T, String>,
        reads: fn(&mut Data) -> &mut S,
        note: fn(&SessionRef, &T),
    ) {
        let moves = data.context_moves.on(&reached.conn);
        let sent = moves.current(&session);
        reads(data).begin_read(&session, &sent);
        let (guard, out) = (reached.clone(), self.out.clone());
        self.spawn_reached(data, reached, async move {
            let (at, answer) =
                context::fetch_section(&guard.conn, &moves, section, decode, &session).await;
            out.change(move |data| {
                if !guard.current(data) || moves.current(&session) != at {
                    return;
                }
                let (answer, moved) = match answer {
                    Ok(read) => {
                        note(&session, &read);
                        (Ok(read), None)
                    }
                    Err(failure) => (Err(failure.reason), failure.moved),
                };
                reads(data).landed(&session, &sent, &at, answer);
                if let Some(runner) = moved.filter(|_| session == at) {
                    let mut again = false;
                    Shown::apply(&mut data.runners, |held| {
                        let (due, renamed) = held.take_refusal(&session, runner, Instant::now());
                        again = due && !renamed;
                        renamed
                    });
                    if again {
                        data.read_context_again(vec![session]);
                    }
                }
            });
        });
    }
}

/// Logs a summarizer read that answered paused, naming the chat, so a
/// "Summarizing history is paused" line can be traced to the read that drew
/// it. Magic Context logs the same answer with its cause.
fn note_paused(session: &SessionRef, read: &Summarizer) {
    if let summarizer::State::Paused { until_ms } = read.state {
        alfonso_core::log_line!(
            "context: {}/{}/{}: Magic Context's summarizer read answered paused (until_ms {until_ms:?})",
            session.runner,
            session.harness,
            session.session
        );
    }
}

trait SectionStore<T> {
    fn begin_read(&mut self, session: &SessionRef, at: &SessionRef);
    fn landed(
        &mut self,
        session: &SessionRef,
        sent: &SessionRef,
        at: &SessionRef,
        answer: Result<T, String>,
    );
    #[cfg(test)]
    fn answered(&mut self, session: &SessionRef, answer: Result<T, String>);
}

impl<T: PartialEq> SectionStore<T> for Shown<SessionRead<T>> {
    fn begin_read(&mut self, session: &SessionRef, at: &SessionRef) {
        Shown::quiet(self).set_asked_at(session, at);
    }

    fn landed(
        &mut self,
        session: &SessionRef,
        sent: &SessionRef,
        at: &SessionRef,
        answer: Result<T, String>,
    ) {
        Shown::quiet(self).answer_at(session, sent, at);
        Shown::apply(self, |held| held.apply(session, answer));
    }

    #[cfg(test)]
    fn answered(&mut self, session: &SessionRef, answer: Result<T, String>) {
        Shown::apply(self, |held| held.apply(session, answer));
    }
}

impl<T: PartialEq> SectionStore<T> for ShownBy<SessionRef, SessionRead<T>> {
    fn begin_read(&mut self, session: &SessionRef, at: &SessionRef) {
        ShownBy::quiet(self).set_asked_at(session, at);
    }

    fn landed(
        &mut self,
        session: &SessionRef,
        sent: &SessionRef,
        at: &SessionRef,
        answer: Result<T, String>,
    ) {
        ShownBy::quiet(self).answer_at(session, sent, at);
        ShownBy::apply_key(self, session, |held| held.apply(session, answer));
    }

    #[cfg(test)]
    fn answered(&mut self, session: &SessionRef, answer: Result<T, String>) {
        ShownBy::apply_key(self, session, |held| held.apply(session, answer));
    }
}

#[cfg(test)]
mod tests {
    use alfonso_core::wire::Link;

    use super::*;

    fn home() -> (Data, Vec<String>, SessionRef) {
        let mut data = Data::new(Link::Connecting);
        data.residences.rows.insert(
            "agent".into(),
            serde_json::from_value(serde_json::json!({
                "agentId": "agent", "activity": "idle",
                "residence": {"harness": "opencode", "session": "ses_home", "state": "active"},
            }))
            .unwrap(),
        );
        let shown = vec!["agent".into(), "no-home".into()];
        let session = SessionRef {
            harness: "opencode".into(),
            runner: "thalamus-pi".into(),
            session: "ses_home".into(),
        };
        (data, shown, session)
    }

    fn name_runner(data: &mut Data, session: &SessionRef) {
        data.runners.answered(
            (session.harness.clone(), session.session.clone()),
            Ok(Some(session.runner.clone())),
            None,
            Instant::now(),
        );
    }

    #[test]
    fn context_names_a_shown_home_only_after_the_runner_is_known() {
        let (mut data, shown, session) = home();
        let (sessions, reads) = due(&data, &shown);
        assert!(sessions.sessions().is_empty());
        assert!(reads.is_empty());

        name_runner(&mut data, &session);
        let (sessions, reads) = due(&data, &shown);
        assert_eq!(sessions.sessions(), std::slice::from_ref(&session));
        assert_eq!(
            reads,
            [
                (session.clone(), Section::Breakdown),
                (session.clone(), Section::Meta),
                (session, Section::Summarizer)
            ]
        );
    }

    #[test]
    fn context_sections_are_asked_once_until_the_watch_marks_them() {
        let (mut data, shown, session) = home();
        name_runner(&mut data, &session);
        data.breakdowns.set_asked(&session);
        data.metas.set_asked(&session);
        assert_eq!(
            due(&data, &shown).1,
            [(session.clone(), Section::Summarizer)]
        );
        data.summarizers.set_asked(&session);
        assert!(due(&data, &shown).1.is_empty());

        data.read_context_again(vec![SessionRef {
            session: "another".into(),
            ..session.clone()
        }]);
        assert!(due(&data, &shown).1.is_empty());
        let before = crate::shown::write_stamp();
        data.read_context_again(vec![session.clone()]);
        assert_eq!(
            crate::shown::write_stamp(),
            before,
            "a watch schedules reads without replacing the displayed sections"
        );
        assert_eq!(
            due(&data, &shown).1,
            [
                (session.clone(), Section::Breakdown),
                (session.clone(), Section::Meta),
                (session, Section::Summarizer)
            ]
        );
    }

    #[test]
    fn what_was_read_of_a_home_stays_when_its_runner_changes() {
        let (mut data, shown, session) = home();
        name_runner(&mut data, &session);
        data.summarizers.set_asked(&session);
        data.summarizers.apply(&session, Err("offline".into()));
        data.metas.set_asked(&session);
        let pin: serde_json::Value = serde_json::from_str(include_str!(
            "../../fixtures/mc-app-read/session_data.read/meta.json"
        ))
        .unwrap();
        let meta = || context::meta(pin["response"].to_string().as_bytes()).unwrap();
        data.apply_meta(&session, meta());
        let next = SessionRef {
            runner: "thalamus-harness".into(),
            ..session.clone()
        };
        name_runner(&mut data, &next);
        let (sessions, reads) = due(&data, &shown);
        assert!(reads.contains(&(next.clone(), Section::Meta)));
        data.keep_context(&sessions);
        assert_eq!(data.meta(&next), Some(&Ok(meta())));
        assert!(data.metas.of(&session).is_none());
        assert!(
            due(&data, &shown).1.contains(&(next, Section::Meta)),
            "what went along isn't an answer under the new name"
        );
    }

    #[test]
    fn context_sections_for_a_hidden_home_are_let_go() {
        let (mut data, shown, session) = home();
        name_runner(&mut data, &session);
        data.breakdowns.set_asked(&session);
        data.metas.set_asked(&session);
        data.summarizers.set_asked(&session);
        data.breakdowns
            .apply(&session, Err("breakdown refusal".into()));
        data.metas.apply(&session, Err("meta refusal".into()));
        data.summarizers
            .apply(&session, Err("summarizer refusal".into()));
        let (visible, _) = due(&data, &shown);
        data.keep_context(&visible);
        assert!(data.breakdowns.of(&session).is_some());
        assert!(data.metas.of(&session).is_some());
        assert!(data.summarizers.of(&session).is_some());

        let (hidden, reads) = due(&data, &[]);
        assert!(reads.is_empty());
        data.keep_context(&hidden);
        assert!(data.breakdowns.of(&session).is_none());
        assert!(data.metas.of(&session).is_none());
        assert!(data.summarizers.of(&session).is_none());
        assert_eq!(due(&data, &shown).1.len(), 3);
    }
}
