//! Each Alfonso's model steps, as its Cache pane draws them, joined from the
//! step feed and the stored steps of its home session.
//!
//! The feed holds a day of steps, which on a busy computer can be over a
//! hundred thousand, and the model is built again whenever anything it shows
//! changes. So the turns made for an Alfonso are kept, and made again only
//! when what they were made from is no longer the same.

use std::collections::HashMap;
use std::sync::Arc;

use super::Elsewhere;
use crate::model::{Bust, Shared, Turn, ViewRef};
use crate::wire::residence::Residence;
use crate::wire::steps::{Bar, Session, Steps, current::Version, history};

/// The turns last made, by Alfonso.
#[derive(Default)]
pub(super) struct Kept(HashMap<String, Made>);

/// One Alfonso's turns, and what they were made from.
struct Made {
    from: MadeFrom,
    turns: Shared<Vec<Turn>>,
}

/// What an Alfonso's turns are made from. The allocations are held, so none
/// can be freed and its address taken by another.
struct MadeFrom {
    /// The feed's sessions under its home's id, shaped for drawing.
    shaped: Vec<Arc<Session>>,
    /// The number of all the feed's rows of that session, which decide
    /// whether a stored step counts ([`Steps::rows_number`]).
    rows: u64,
    /// The newest and the older stored steps, when they were read.
    stored: Option<[Arc<Vec<Bar>>; 2]>,
    compact: bool,
}

impl PartialEq for MadeFrom {
    /// Whether both are the very same steps, without looking at one.
    fn eq(&self, other: &Self) -> bool {
        fn same<T>(one: &[Arc<T>], other: &[Arc<T>]) -> bool {
            one.len() == other.len() && one.iter().zip(other).all(|(a, b)| Arc::ptr_eq(a, b))
        }
        let stored = match (&self.stored, &other.stored) {
            (Some(stored), Some(then)) => same(stored, then),
            (None, None) => true,
            _ => false,
        };
        stored
            && self.compact == other.compact
            && self.rows == other.rows
            && same(&self.shaped, &other.shaped)
    }
}

impl MadeFrom {
    fn turns(&self, steps: &Steps) -> Vec<Turn> {
        let shaped = self.shaped.iter().flat_map(|session| {
            session
                .bars
                .iter()
                .map(|bar| cache_turn(bar, bar.harness(), &session.session))
        });
        let mut turns: Vec<Turn>;
        if let Some([newest, older]) = &self.stored {
            // Even a feed row without prompt counts replaces the stored
            // copy: counting the old row would undo the feed's correction.
            let live: std::collections::HashSet<_> = if self.compact {
                self.shaped
                    .iter()
                    .flat_map(|session| &session.bars)
                    .map(|bar| (bar.harness(), bar.step_ref()))
                    .collect()
            } else {
                Default::default()
            };
            let stored = |bar: &&Bar| {
                bar.prompt > 0
                    && if self.compact {
                        !live.contains(&(bar.harness(), bar.step_ref()))
                    } else {
                        !steps.contains(bar.harness(), bar.step_ref())
                    }
            };
            let turn = |bar: &Bar| cache_turn(bar, bar.harness(), bar.session());
            turns = newest.iter().filter(stored).map(turn).collect();
            turns.extend(shaped);
            // The older steps can be tens of thousands, and stay out of the
            // model: the Cache pane joins them before these. Only those that
            // a busy day of the feed reaches back over stand among its rows.
            let first = turns.iter().map(|turn| turn.t).min().unwrap_or(i64::MAX);
            let among = older.partition_point(|bar| (bar.at_ms as i64) < first);
            turns.extend(older[among..].iter().filter(stored).map(turn));
        } else {
            turns = shaped.collect();
        }
        turns.sort_by_key(|turn| turn.t);
        turns
    }
}

impl Kept {
    /// Each Alfonso's model steps in the session Prefrontal names as its
    /// home, oldest first. Only the home session counts: entorhinal also names
    /// an Alfonso the owner of the workers and sidekicks it launched, and since
    /// Broca reports their steps too, a worker's smaller prompts would make
    /// the head's own prompt appear to shrink or stop reusing its cache. An
    /// Alfonso with no home session known has no cache chart. An Alfonso read
    /// from a paired computer takes its steps from that computer's feed and
    /// stored steps, in the home session that computer names ([`Elsewhere`]).
    ///
    /// A home session is matched to the step feed by its id alone. Prefrontal
    /// names a session's harness by the runner hosting it now (`opencode2` for
    /// one moved to an OpenCode 2 runner), while Astrocyte labels a step by
    /// the app that stored it (`opencode` for both), so the two can differ for
    /// the same session; its id is the same in both, and unique across
    /// harnesses.
    pub(super) fn by_agent(
        &mut self,
        steps: &Steps,
        stored: &history::History,
        residences: &HashMap<String, Residence>,
        read_elsewhere: &HashMap<String, Elsewhere<'_>>,
    ) -> HashMap<String, Shared<Vec<Turn>>> {
        // Each home: its Alfonso, its session id, how Astrocyte stores its
        // steps, and the feed that carries them.
        let mut homes: Vec<(&str, &str, Option<history::Session>, &Steps)> = residences
            .values()
            .filter(|r| !read_elsewhere.contains_key(&r.agent_id))
            .filter_map(|r| {
                let home = r.residence.as_ref()?;
                Some((home.session.as_deref()?, (r.agent_id.as_str(), home)))
            })
            // One Alfonso per session id, as the feed is matched by id.
            .collect::<HashMap<_, _>>()
            .into_iter()
            .map(|(id, (agent, home))| (agent, id, history::Session::for_home(home), steps))
            .collect();
        homes.extend(read_elsewhere.iter().filter_map(|(agent, there)| {
            let (harness, id) = there.home.as_ref()?;
            Some((
                agent.as_str(),
                id.as_str(),
                history::Session::for_chat(harness, id),
                there.steps?,
            ))
        }));
        let mut kept = std::mem::take(&mut self.0);
        for (agent, id, session, steps) in homes {
            let v1 = steps.chart_version() == Some(Version::V1);
            let compact = steps.chart_version() == Some(Version::V2);
            let full = v1.then(|| steps.cache_scope(id)).flatten();
            let previous_full = steps
                .before_compact(id)
                .filter(|_| v1 && steps.wants_cache(id));
            let stored = if compact {
                stored
                    .compact(agent)
                    .map(|held| [held.newest().clone(), held.older().clone()])
            } else {
                session
                    .filter(|_| !v1 || full.is_some() || previous_full.is_some())
                    .and_then(|session| stored.loaded(agent, &session))
                    .map(|loaded| [loaded.newest().clone(), loaded.older().clone()])
            };
            let input = full.unwrap_or(steps);
            let shaped = if v1 && full.is_none() {
                if let Some(held) = previous_full {
                    vec![held.clone()]
                } else {
                    steps.session(id).cloned().collect()
                }
            } else {
                input.session(id).cloned().collect()
            };
            let from = MadeFrom {
                shaped,
                rows: input.rows_number(id),
                stored,
                compact,
            };
            let made = match kept.remove(agent) {
                Some(made) if made.from == from => made,
                _ => Made {
                    turns: from.turns(input).into(),
                    from,
                },
            };
            self.0.insert(agent.to_owned(), made);
        }
        self.0
            .iter()
            .filter(|(_, made)| !made.turns.is_empty())
            .map(|(agent, made)| (agent.clone(), made.turns.clone()))
            .collect()
    }
}

/// The turn an Alfonso's Cache pane draws for one step of its session. Its
/// number is the step's own, by which it is picked, not its place.
pub(crate) fn cache_turn(bar: &Bar, harness: &str, session: &str) -> Turn {
    Turn {
        turn: bar.id(),
        run_id: bar.cache_turn_key().map(str::to_owned),
        t: bar.at_ms as i64,
        input: bar.prompt,
        cached: bar.cached(),
        bust: bar.bust().then(|| Bust {
            cause: bar.prefix_words(),
            view: bar.changed_view().map(|version| ViewRef {
                harness: harness.to_owned(),
                session: session.to_owned(),
                version,
            }),
        }),
        prompt_estimated: bar.prompt_estimated(),
        cached_estimated: bar.cached_estimated(),
        service_tiers: bar.service_tiers().clone(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::wire::steps::Event;

    fn residences() -> HashMap<String, Residence> {
        HashMap::from([(
            "agent".into(),
            serde_json::from_value(json!({
                "agentId": "agent", "activity": "idle",
                "residence": {"harness": "broca", "session": "ses", "state": "active"}
            }))
            .unwrap(),
        )])
    }

    fn feed_row(number: u64, prompt: u64) -> Event {
        let reply = json!({"through": format!("c{number}"), "rows": [{
            "cursor": format!("c{number}"), "harness": "broca", "source": "runner",
            "step_ref": format!("attempt-{number}"), "session": "ses",
            "occurred_at_ms": number * 1000, "prompt": prompt, "verdict": "stable",
            "prompt_dropped": false
        }]});
        Event::Reply(serde_json::from_value(reply).unwrap())
    }

    fn stored(numbers: std::ops::Range<i64>) -> history::History {
        let steps: Vec<_> = numbers
            .map(|n| {
                json!({
                    "cursor": n, "step_ref": format!("attempt-{n}"), "run_id": null,
                    "occurred_at_ms": n * 1000, "prompt": 100, "cache_read": 90,
                    "verdict": "stable", "prompt_dropped": false, "retention": null
                })
            })
            .collect();
        let reply = json!({
            "harness": "broca", "session": "ses",
            "earlier_steps": false, "undated_steps": 0, "steps": steps
        });
        let mut stored = history::History::default();
        let home = history::Session::for_chat("broca", "ses").unwrap();
        let read = stored.begin("agent".into(), home).unwrap();
        stored.finish(read, history::decode(reply.to_string().as_bytes()));
        stored
    }

    /// Kept turns are always the ones a build from nothing gives, also where
    /// what changed is a feed row the shaped session never shows: one with no
    /// prompt count hides the stored copy of its step, and gives it back once a
    /// feed that starts anew has been read whole without it. Until then the
    /// feed's earlier steps stand.
    #[test]
    fn kept_turns_follow_every_change_that_a_whole_build_sees() {
        let (residences, elsewhere) = (residences(), HashMap::new());
        let (mut steps, mut kept) = (Steps::default(), Kept::default());
        let history = stored(1..4);
        let mut check = |steps: &Steps, stored: &history::History, times: &[i64]| {
            let turns = kept.by_agent(steps, stored, &residences, &elsewhere);
            let whole = Kept::default().by_agent(steps, stored, &residences, &elsewhere);
            assert_eq!(turns, whole);
            let shown: Vec<i64> = turns
                .get("agent")
                .map(|turns| turns.iter().map(|turn| turn.t / 1000).collect())
                .unwrap_or_default();
            assert_eq!(shown, times);
            turns.get("agent").cloned()
        };
        let first = check(&steps, &history, &[1, 2, 3]).unwrap();
        let again = check(&steps, &history, &[1, 2, 3]).unwrap();
        assert!(again.same(&first), "nothing changed, nothing was made");
        steps.apply(feed_row(2, 0));
        assert!(steps.summary.sessions.is_empty(), "no step to draw came");
        check(&steps, &history, &[1, 3]);
        steps.apply(Event::Restart);
        check(&steps, &history, &[1, 3]);
        steps.apply(feed_row(4, 500));
        check(&steps, &history, &[1, 2, 3, 4]);
        check(&steps, &history::History::default(), &[4]);
        check(&steps, &stored(1..3), &[1, 2, 4]);
        check(&Steps::default(), &history::History::default(), &[]);
    }
}
