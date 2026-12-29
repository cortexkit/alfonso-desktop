//! Names models in the message boxes, fallback notes, plan limits, scores and Dreamer runs in sight,
//! without following a chat or writing anything to its session.

use std::time::Instant;

use alfonso_core::analytics::{Tab, plan_models, scores};
use alfonso_core::panes::model_dialog;
use alfonso_core::panes::work_side::{self, SideTab};
use alfonso_core::wire::head_model::Selection;
use alfonso_core::wire::model_names::{self, ModelNames, Names};
use alfonso_core::wire::transcript::{FallbackRound, NextModel};
use tokio::sync::oneshot::{self, Receiver, error::TryRecvError};

use super::Data;
use crate::shown::Shown;
use crate::state::{App, Which};
use crate::views::{Component, NodeView as _};

type Reply = Result<Names, String>;

#[derive(Default)]
pub(super) struct Reads {
    cache: ModelNames,
    pending: Option<Receiver<Reply>>,
}

impl Data {
    /// The same inputs serve the catalog request and the line it names.
    pub(crate) fn chat_model_inputs(&self, agent: &str) -> (Option<&Selection>, Option<NextModel>) {
        let hosted = self
            .details_of(agent)
            .and_then(|details| details.head.as_ref())
            .map(|(_, selection)| selection);
        let reader = self
            .chat_of(agent)
            .and_then(|key| self.chat_now(&key)?.model.clone());
        (hosted, reader)
    }

    /// The fallback round in force on `agent`'s chat, as its session's facts
    /// last said, whatever plan it stands in for.
    pub(crate) fn chat_fallback_round(&self, agent: &str) -> Option<FallbackRound> {
        self.chat_of(agent)
            .and_then(|key| self.chat_now(&key)?.fallback.clone())
    }

    pub(crate) fn begin_model_names(
        &mut self,
        ids: &[String],
        now: Instant,
    ) -> Option<Vec<String>> {
        self.model_name_reads.cache.begin(ids, now)
    }

    pub(crate) fn finish_model_names(&mut self, reply: Reply, now: Instant) -> bool {
        let cache = &mut self.model_name_reads.cache;
        cache.apply(reply, now);
        let held = cache.held(now);
        // Freshness decides when to ask, not when to blank a label. A failed
        // read or an omitted id leaves the last answer on screen.
        if held
            .iter()
            .any(|(id, name)| self.model_names.get(id) != Some(name))
        {
            self.model_names.extend(held);
            true
        } else {
            false
        }
    }
}

/// The catalog ids whose display names something in sight draws.
pub(crate) fn wanted(s: &App, which: impl Which) -> Vec<String> {
    let root = &s.view_of(which).root;
    let shown = s.panes_in_sight(which);
    let mut ids = Vec::new();
    for (pane, component) in &shown {
        if !component.is_chat() {
            continue;
        }
        let Some((_, agent)) = root.pane_subject(*pane) else {
            continue;
        };
        if let Some(row) = s.agent(agent) {
            let (hosted, reader) = s.data.chat_model_inputs(agent);
            let reader = reader.as_ref();
            ids.extend(model_dialog::chat_model_id(hosted, reader, &row.model));
            // While another model answers for the plan's, the line names it
            // and its explanation names the plan's model.
            let round = s.data.chat_fallback_round(agent);
            if let Some(round) =
                model_dialog::shown_round(hosted, reader, &row.model, round.as_ref())
            {
                for id in [&round.answered, &round.requested] {
                    if !ids.contains(id) {
                        ids.push(id.clone());
                    }
                }
            }
        }
        // A saved reply can predate a later choice of provider. Only the exact ids
        // recorded with that reply can name its two models.
        if let Some(chat) = s.chat_reader(which, *pane, agent) {
            for id in chat.fallback_models() {
                if !ids.iter().any(|held| held == id) {
                    ids.push(id.to_owned());
                }
            }
        }
    }
    // The Plans table names the models of each limit. Its ids come from the
    // plans report, which is held only once that tab has been read.
    if shown
        .iter()
        .any(|(_, component)| *component == Component::Analytics)
    {
        let held = &s.data.analytics;
        match held.tab {
            Tab::Scores => {
                let at = crate::panes::analytics::at(s);
                if let Ok(report) = held.score_view(at).table {
                    ids.extend(scores::models(report));
                }
            }
            Tab::Overview | Tab::Explore | Tab::Plans => ids.extend(plan_models(held)),
            // The models the window's Runs list names.
            Tab::Runs => {
                let window = s.windows.id_of(which);
                ids.extend(crate::source::runs_tab::model_ids(s, window));
            }
            // Budgets names no model.
            Tab::Budgets => {}
        }
    }
    if shown
        .iter()
        .any(|(_, component)| *component == Component::Stats)
    {
        let span = s.windows.get(which).panes.stats.span;
        ids.extend(s.data.stats_reads.catalog_ids(span));
    }
    // A Fonso's delegated work, and the chart of a consult or a campaign.
    for (pane, component) in &shown {
        if *component == Component::Work
            && let Some((_, agent)) = root.pane_subject(*pane)
        {
            ids.extend(crate::panes::work::model_ids(s, agent));
        }
    }
    ids.extend(crate::panes::run_chart::model_ids(s, which));
    let mc = s.magic_context(which);
    if super::magic_context::visible(s, which)
        && let Some(run) = mc.run_detail()
        && crate::magic_context::tab_lines_in_sight(mc)
            .into_iter()
            .any(|line| matches!(line, crate::state::magic_context::TabLine::Models))
    {
        ids.extend(run.run.models.iter().cloned());
    }
    // The side of a worker's transcript names the model it runs on.
    if let Some((SideTab::Details, worker)) = crate::dialog::work::side_in_sight(s, which) {
        let facts = s.data.work_facts.of(&worker.key);
        ids.extend(work_side::catalog_id(&worker, facts));
    }
    // The model dialog names and searches every model routing lists for it,
    // and the details dialog's choice of another harness names every model
    // of the harness picked there. They come after everything else in
    // sight, so a long list waits its turn behind the chats' and tables'
    // few; the read asks each id once per batch, and an id the catalog has
    // answered, with a name or without one, is not asked again while that
    // answer is held.
    ids.extend(crate::dialog::model::named_ids(s, which));
    ids.extend(crate::dialog::details::harness::named_ids(s, which));
    ids
}

/// Reads the display names of the models something in sight in any open
/// window draws.
pub(crate) fn poll(s: &mut App) -> bool {
    let now = Instant::now();
    let changed = if let Some(pending) = &mut s.data.model_name_reads.pending {
        let reply = match pending.try_recv() {
            Ok(reply) => reply,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Closed) => Err("The model names read did not finish.".into()),
        };
        s.data.model_name_reads.pending = None;
        let changed = s.data.finish_model_names(reply, now);
        if changed {
            crate::dialog::model::names_changed(s);
        }
        changed
    } else {
        false
    };
    let Some(live) = Shown::peek(&s.live) else {
        return changed;
    };
    let Some(consumer) = live.consumer.get().cloned() else {
        return changed;
    };
    let wanted = s.in_sight(|window| wanted(s, window));
    let Some(ids) = s.data.begin_model_names(&wanted, now) else {
        return changed;
    };

    // A reply can refresh the cache without changing a name. Wake the poll to
    // take it without treating it as a new fleet or chat arrival.
    let (send, pending) = oneshot::channel();
    s.data.model_name_reads.pending = Some(pending);
    let wake = live.out.waker.clone();
    live.runtime.spawn(async move {
        let reply = model_names::read(&consumer, &ids).await;
        if send.send(reply).is_ok() {
            wake();
        }
    });
    changed
}
