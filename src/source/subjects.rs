use alfonso_core::model::Place;
use alfonso_core::wire::board::Board;
use alfonso_core::wire::context::{Breakdown, Meta, SessionRef};
use alfonso_core::wire::details::{Details, Older};
use alfonso_core::wire::map_states::MapRead;
use alfonso_core::wire::residence::Residence;
use alfonso_core::wire::summarizer::Summarizer;
use alfonso_core::wire::transcript::{Key, NotReadable, ReadError, Readable};
use serde_json::Value;
use std::time::Duration;

use super::{Data, agent_reads::Page};
use crate::shown::{Shown, ShownBy};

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
            ("Data::refusals", ShownBy::key_ids(&self.refusals)),
            ("Data::chat_lists", ShownBy::key_ids(&self.chat_lists)),
            ("Data::chat_messages", ShownBy::key_ids(&self.chat_messages)),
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

    pub(crate) fn chat_readable(&self, key: &Key) -> Option<Readable> {
        // A read beside the list can be refused before the list hears of it.
        let is_refused = ShownBy::of(&self.refusals, key).is_refused(key);
        if is_refused || self.chat_list_is_forbidden(key) {
            return Some(Readable::NotReadable);
        }
        if self.chat_is_read(key) {
            return Some(Readable::Ready);
        }
        let agent = self.chat_agent(key)?;
        self.chat_list(key)?;
        Some(self.fonso_readable(agent, key))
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
                    failed.is_some()
                        || held
                            .by_agent
                            .get(&agent)
                            .is_none_or(|held| **held != *lanes)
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

    pub(crate) fn chat_refused(&self, key: &Key) -> bool {
        self.chat_readable(key) == Some(Readable::NotReadable)
    }

    pub(crate) fn refuse_chat_read(&mut self, key: &Key, refusal: NotReadable) {
        let mut is_news = false;
        ShownBy::apply_key(&mut self.refusals, key, |held| {
            is_news = held.refuse(key, refusal);
            is_news
        });
        if is_news {
            self.drop_chat_reads(key);
        }
    }

    pub(crate) fn apply_chat_read<T, F>(
        &mut self,
        key: &Key,
        result: Result<T, ReadError<F>>,
        apply: impl FnOnce(&mut Self, Result<T, F>),
    ) {
        if self.chat_refused(key) {
            return;
        }
        match result {
            Ok(answer) => apply(self, Ok(answer)),
            Err(ReadError::Failed(reason)) => apply(self, Err(reason)),
            Err(ReadError::NotReadable(refusal)) => self.refuse_chat_read(key, refusal),
        }
    }

    /// Lets go of what was read beside the list of `key`, once its owner lets no
    /// app read it.
    pub(super) fn follow_refusal(&mut self, key: &Key) {
        if self.chat_list_is_forbidden(key) {
            self.drop_chat_reads(key);
        }
    }

    /// Lets go of what was read beside the list of `key`, now that the app holds
    /// the list no more.
    pub(super) fn forget_beside_list(&mut self, key: &Key) {
        if self.exact_steps.holds(key) {
            self.exact_steps.forget(key);
        }
        self.call_words.forget(key);
    }

    fn drop_chat_reads(&mut self, key: &Key) {
        self.exact_steps.forget(key);
        self.call_cache.forget(key);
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
        Shown::quiet(&mut self.ask_calls).read_over(key);
        if self
            .call_context
            .as_ref()
            .is_some_and(|(held, _)| held == key)
        {
            *self.call_context = None;
        }
    }

    pub(super) fn reset_chat_refusals(&mut self) {
        for key in ShownBy::quiet(&mut self.refusals).new_connection() {
            ShownBy::forget(&mut self.refusals, &key);
        }
    }
}
