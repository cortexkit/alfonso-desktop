use alfonso_core::model::Place;
use alfonso_core::wire::board::Board;
use alfonso_core::wire::context::{Breakdown, Meta, SessionRef};
use alfonso_core::wire::details::{Details, Older};
use alfonso_core::wire::map_states::MapRead;
use alfonso_core::wire::residence::Residence;
use alfonso_core::wire::summarizer::Summarizer;
use alfonso_core::wire::transcript::{
    Key, NotReadable, ReadError, Readable, Transcript, Transcripts,
};
use serde_json::Value;
use std::time::Duration;

use super::{Data, agent_reads::Page};
use crate::shown::ShownBy;

#[derive(PartialEq, Eq)]
struct RunnerWait {
    run: String,
    reason: Option<String>,
    since_ms: i64,
    attempt: Option<u32>,
}

impl RunnerWait {
    fn of(chat: Option<&Transcript>) -> Option<Self> {
        let run = chat?.last_run.as_ref()?;
        let wait = run.awaits.as_ref().filter(|wait| wait.party == "runner")?;
        // A later reply can omit the next retry time once it has passed,
        // without ending the wait or starting another one.
        Some(Self {
            run: run.run_id.clone(),
            reason: wait.reason.clone(),
            since_ms: wait.since_ms,
            attempt: wait.attempt,
        })
    }

    fn log_change(key: &Key, before: Option<Self>, after: Option<Self>) {
        if before == after {
            return;
        }
        let (wait, verb) = match (before, after) {
            (_, Some(wait)) => (wait, "started"),
            (Some(wait), None) => (wait, "stopped"),
            (None, None) => return,
        };
        alfonso_core::log_line!(
            "transcript: {}/{}: run {} {verb} waiting on the runner, reason {:?}, sinceMs {}, attempt {:?}",
            key.0,
            key.1,
            wait.run,
            wait.reason,
            wait.since_ms,
            wait.attempt
        );
    }
}

impl Data {
    #[cfg(test)]
    pub(crate) fn keyed_cell_names(&self) -> impl Iterator<Item = (u64, &'static str)> {
        [
            ("Data::residences", ShownBy::key_ids(&self.residences)),
            (
                "Data::plan_submissions",
                ShownBy::key_ids(&self.plan_submissions),
            ),
            ("Data::paired_plans", ShownBy::key_ids(&self.paired_plans)),
            ("Data::boards", ShownBy::key_ids(&self.boards)),
            ("Data::details", ShownBy::key_ids(&self.details)),
            ("Data::places", ShownBy::key_ids(&self.places)),
            ("Data::transcripts", ShownBy::key_ids(&self.transcripts)),
            ("Data::breakdowns", ShownBy::key_ids(&self.breakdowns)),
            ("Data::metas", ShownBy::key_ids(&self.metas)),
            ("Data::summarizers", ShownBy::key_ids(&self.summarizers)),
            ("Data::map_states", ShownBy::key_ids(&self.map_states)),
            ("Data::bindings", ShownBy::key_ids(&self.bindings)),
        ]
        .into_iter()
        .flat_map(|(name, ids)| ids.into_iter().map(move |id| (id, name)))
    }

    pub(crate) fn residence(&self, agent: &str) -> Option<&Residence> {
        ShownBy::of(&self.residences, agent).rows.get(agent)
    }

    pub(crate) fn chat_start(
        &self,
        agent: &str,
    ) -> Option<&alfonso_core::wire::start_status::StartStatus> {
        if !alfonso_core::panes::chat_start::offered() && !*self.sample_chat_start {
            return None;
        }
        // The fleet watch can clear a start failure while an earlier
        // details reply still reports it. Prefer the watch's row when present.
        match self.residence(agent) {
            Some(row) => row.status.as_ref(),
            None => self.details_of(agent)?.status.as_ref(),
        }
    }

    pub(crate) fn no_session(&self, agent: &str) -> String {
        alfonso_core::live::no_session(ShownBy::of(&self.residences, agent))
    }

    pub(crate) fn place_of(&self, agent: &str) -> Option<&Place> {
        ShownBy::of(&self.places, agent).by_agent.get(agent)
    }

    pub(crate) fn board_notice(&self, agent: &str) -> String {
        alfonso_core::live::board_notice(agent, ShownBy::of(&self.boards, agent))
    }

    pub(crate) fn details_of(&self, agent: &str) -> Option<&Details> {
        ShownBy::of(&self.details, agent).by_agent.get(agent)
    }

    pub(crate) fn details_notice(&self, agent: &str) -> String {
        alfonso_core::live::details_notice(agent, ShownBy::of(&self.details, agent))
    }

    pub(crate) fn detail_page(&self, page: &Page) -> Option<Value> {
        page.request(ShownBy::of(&self.details, page.agent()))
    }

    pub(crate) fn older_work(&self, agent: &str, kind: Option<&str>) -> Option<&Older> {
        ShownBy::of(&self.details, agent).older(agent, kind)
    }

    pub(crate) fn transcript(&self, key: &Key) -> Option<&Transcript> {
        ShownBy::of(&self.transcripts, key).of(key)
    }

    pub(crate) fn transcript_readable(&self, key: &Key) -> Option<Readable> {
        ShownBy::of(&self.transcripts, key).readable_of(key)
    }

    pub(crate) fn breakdown(&self, session: &SessionRef) -> Option<&Result<Breakdown, String>> {
        ShownBy::of(&self.breakdowns, session).of(session)
    }

    pub(crate) fn meta(&self, session: &SessionRef) -> Option<&Result<Meta, String>> {
        ShownBy::of(&self.metas, session).of(session)
    }

    pub(crate) fn summarizer(&self, session: &SessionRef) -> Option<&Result<Summarizer, String>> {
        ShownBy::of(&self.summarizers, session).of(session)
    }

    pub(crate) fn map_state(&self, session: &SessionRef) -> Option<&MapRead> {
        ShownBy::of(&self.map_states, session).of(session)
    }

    pub(crate) fn apply_board(
        &mut self,
        agent: String,
        answer: Result<Board, String>,
    ) -> Option<Duration> {
        let mut retry = None;
        ShownBy::apply_key(&mut self.boards, agent.as_str(), |held| {
            let failed = held.failed.get(&agent);
            let changed = match &answer {
                Ok(Board::Unchanged) => failed.is_some(),
                Ok(Board::Ready { lanes, .. }) => {
                    failed.is_some() || held.by_agent.get(&agent) != Some(lanes)
                }
                Err(reason) => failed != Some(reason),
            };
            retry = held.apply(agent.clone(), answer);
            changed
        });
        retry
    }

    pub(crate) fn apply_agent_details(
        &mut self,
        agent: String,
        answer: Result<alfonso_core::wire::details::Read, (String, bool)>,
    ) -> Option<Duration> {
        let mut retry = None;
        ShownBy::apply_key(&mut self.details, agent.as_str(), |held| {
            let failed = held.failed.get(&agent);
            let changed = match &answer {
                Ok((read, _)) => failed.is_some() || held.by_agent.get(&agent) != Some(read),
                Err((reason, _)) => failed != Some(reason),
            };
            retry = held.apply(agent.clone(), answer);
            changed
        });
        retry
    }

    pub(crate) fn update_transcript<R>(
        &mut self,
        key: &Key,
        update: impl FnOnce(&mut Transcripts) -> R,
    ) -> R {
        let mut result = None;
        let mut refused = false;
        ShownBy::apply_key(&mut self.transcripts, key, |held| {
            let wait = RunnerWait::of(held.of(key));
            let before = (
                held.is_not_readable(key),
                held.of(key).map(Transcript::revision),
            );
            result = Some(update(held));
            refused = !before.0 && held.is_not_readable(key);
            // Compare what the window applied: a notice can arrive from
            // the old transcript watch after the chat starts a new one.
            if let Some(chat) = held.of(key) {
                RunnerWait::log_change(key, wait, RunnerWait::of(Some(chat)));
            }
            before
                != (
                    held.is_not_readable(key),
                    held.of(key).map(Transcript::revision),
                )
        });
        if refused {
            self.drop_chat_reads(key);
        }
        result.unwrap()
    }

    pub(crate) fn chat_refused(&self, key: &Key) -> bool {
        self.transcript_readable(key) == Some(Readable::NotReadable)
    }

    pub(crate) fn prune_chat_rows(&mut self, key: &Key) {
        let Some(chat) = self.transcripts.of(key) else {
            return;
        };
        if self.exact_steps.holds(key) {
            let kept = chat
                .messages
                .iter()
                .map(|row| row.message_id.as_str())
                .collect();
            self.exact_steps.retain_messages(key, &kept);
        }
        if self.ask_calls.holds(key) {
            let kept = chat
                .messages
                .iter()
                .flat_map(|row| &row.parts)
                .filter_map(alfonso_core::wire::ask_calls::recorded_call)
                .collect();
            self.ask_calls.retain_calls(key, &kept);
        }
    }

    pub(crate) fn refuse_chat_read(&mut self, key: &Key, refusal: NotReadable) {
        self.update_transcript(key, |chats| chats.refuse_read(key, refusal));
    }

    pub(crate) fn apply_chat_read<T, F>(
        &mut self,
        key: &Key,
        result: Result<T, ReadError<F>>,
        apply: impl FnOnce(&mut Self, Result<T, F>),
    ) {
        if ShownBy::peek(&self.transcripts).is_not_readable(key) {
            return;
        }
        match result {
            Ok(answer) => apply(self, Ok(answer)),
            Err(ReadError::Failed(reason)) => apply(self, Err(reason)),
            Err(ReadError::NotReadable(refusal)) => self.refuse_chat_read(key, refusal),
        }
    }

    fn drop_chat_reads(&mut self, key: &Key) {
        self.exact_steps.forget(key);
        self.call_cache.forget(key);
        self.call_live.forget(key);
        self.call_words.forget(key);
        if self
            .commands
            .all
            .subjects
            .iter()
            .any(|held| &held.chat == key)
        {
            self.commands.all.set_readable(key, Readable::NotReadable);
        }
        if self.work_facts.holds(key) {
            self.work_facts.forget(key);
        }
        if self.attachment_details.holds(key) {
            self.attachment_details.forget(key);
        }
        if self.ask_calls.holds(key) {
            self.ask_calls.forget_chat(key);
        }
        if self
            .call_context
            .as_ref()
            .is_some_and(|(held, _)| held == key)
        {
            *self.call_context = None;
        }
    }

    pub(super) fn reset_chat_refusals(&mut self) {
        for key in ShownBy::quiet(&mut self.transcripts).new_connection() {
            ShownBy::forget(&mut self.transcripts, &key);
        }
    }
}
