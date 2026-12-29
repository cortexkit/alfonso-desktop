//! This desktop's record of the most recent failed turn seen in each chat.

use super::{App, Change, Shown, ShownBy};
use alfonso_core::panes::quick_sessions::{OwnerKey, RowKey};
use alfonso_core::panes::stopped_by_error::{self, Mark};
use alfonso_core::wire::residence::LastTurnFailed;
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
};

pub(super) const FILE: &str = "last-turn-failures-seen.json";
pub(super) const SESSIONS_FILE: &str = "session-turn-failures-seen.json";

/// Saved by computer and then row ID: different computers can use the same ID.
pub(super) type SessionTimes = BTreeMap<String, BTreeMap<String, i64>>;

#[cfg(test)]
tests_in! { screens_chat: mod tests; }

pub(super) struct Seen {
    file: Option<PathBuf>,
    held: ShownBy<String, HashMap<String, i64>>,
    sessions_file: Option<PathBuf>,
    sessions: Shown<HashMap<RowKey, i64>>,
}

impl Seen {
    pub(super) fn load(dir: Option<&Path>) -> Self {
        let file = dir.map(|dir| dir.join(FILE));
        let held: HashMap<String, i64> = file
            .as_deref()
            .and_then(|file| std::fs::read(file).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let sessions_file = dir.map(|dir| dir.join(SESSIONS_FILE));
        let sessions: SessionTimes = sessions_file
            .as_deref()
            .and_then(|file| std::fs::read(file).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let sessions: HashMap<_, _> = sessions
            .into_iter()
            .flat_map(|(owner, rows)| {
                let owner = OwnerKey::new(owner);
                rows.into_iter().map(move |(id, at)| {
                    (
                        RowKey {
                            owner: owner.clone(),
                            id,
                        },
                        at,
                    )
                })
            })
            .collect();
        Self {
            file,
            held: held.into(),
            sessions_file,
            sessions: sessions.into(),
        }
    }
}

impl App {
    pub(crate) fn stopped_by_error(&self, agent: &str) -> Option<Mark> {
        let (failure, working) = self.data.last_turn_failure(agent)?;
        let seen = ShownBy::of(&self.last_turn_seen.held, agent)
            .get(agent)
            .copied();
        stopped_by_error::mark(Some(failure), working, seen)
    }

    fn remembers_turns(&self) -> bool {
        !self.run.looks_only()
            && !self.run.draws_pictures()
            && self.windows.iter().any(|window| !window.gate.looks_only())
    }

    pub(super) fn poll_last_turn_seen(&mut self) -> bool {
        if !self.remembers_turns() {
            return false;
        }
        let fleet = Shown::peek(&self.data.fleet);
        let seen = ShownBy::peek(&self.last_turn_seen.held);
        let gone: Vec<_> = if fleet.read {
            seen.keys()
                .filter(|agent| !fleet.agents.contains_key(*agent))
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        let opened: Vec<_> = self
            .active_fonso_chats()
            .into_iter()
            .filter_map(|agent| {
                if fleet.read && !fleet.agents.contains_key(&agent) {
                    return None;
                }
                let at = self
                    .data
                    .last_turn_failure(&agent)
                    .map(|(failure, _)| failure.at_ms);
                let at = stopped_by_error::newly_seen(at, seen.get(&agent).copied(), true)?;
                Some((agent, at))
            })
            .collect();
        if gone.is_empty() && opened.is_empty() {
            return false;
        }
        let seen = &mut self.last_turn_seen;
        ShownBy::apply(&mut seen.held, |held| {
            for agent in &gone {
                held.remove(agent);
            }
            let mut changed = gone;
            for (agent, at) in opened {
                held.insert(agent.clone(), at);
                changed.push(agent);
            }
            Change::Keys(changed)
        });
        if let Some(file) = &seen.file {
            let bytes =
                serde_json::to_vec_pretty(ShownBy::peek(&seen.held)).expect("the times serialize");
            self.saves.save(file, bytes);
        }
        true
    }

    pub(crate) fn session_failure_seen_version(&self) -> u64 {
        // The list keeps its built rows until this stamp changes, even when
        // no row changed on the wire.
        let _: &HashMap<_, _> = &self.last_turn_seen.sessions;
        Shown::version(&self.last_turn_seen.sessions)
    }

    pub(crate) fn session_stopped_by_error(
        &self,
        key: &RowKey,
        failure: Option<&LastTurnFailed>,
        working: bool,
    ) -> Option<Mark> {
        let seen = self.last_turn_seen.sessions.get(key).copied();
        stopped_by_error::mark(failure, working, seen)
    }

    pub(super) fn poll_session_turn_seen(&mut self) -> bool {
        if !self.remembers_turns() {
            return false;
        }
        let sessions = &self.data.quick_sessions;
        let seen = Shown::peek(&self.last_turn_seen.sessions);
        let gone: Vec<_> = seen
            .keys()
            .filter(|key| sessions.confirmed_absent(key))
            .cloned()
            .collect();
        let opened: Vec<_> = self
            .active_quick_chats()
            .into_iter()
            .filter_map(|key| {
                let at = stopped_by_error::newly_seen(
                    sessions.last_failure_at(&key),
                    seen.get(&key).copied(),
                    true,
                )?;
                Some((key, at))
            })
            .collect();
        if gone.is_empty() && opened.is_empty() {
            return false;
        }
        let seen = &mut self.last_turn_seen;
        Shown::apply(&mut seen.sessions, |sessions| {
            for key in gone {
                sessions.remove(&key);
            }
            sessions.extend(opened);
            true
        });
        if let Some(file) = &seen.sessions_file {
            let mut by_owner: SessionTimes = BTreeMap::new();
            for (key, &at) in Shown::peek(&seen.sessions) {
                by_owner
                    .entry(key.owner.as_str().to_owned())
                    .or_default()
                    .insert(key.id.clone(), at);
            }
            let bytes = serde_json::to_vec_pretty(&by_owner).expect("the times serialize");
            self.saves.save(file, bytes);
        }
        true
    }
}
