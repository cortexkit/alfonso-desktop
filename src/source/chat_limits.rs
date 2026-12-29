use std::collections::HashMap;
use std::sync::{Arc, Weak};

use alfonso_core::wire::bindings::{BindingState, Computer};
use alfonso_core::wire::conn::{Conn, PairedLink};
use alfonso_core::wire::outbox::size::{DEFAULT_LIMIT, Learned, Limit};

use super::Data;
use crate::shown::{Shown, ShownBy};

#[derive(Default)]
pub(super) struct Limits {
    here: Budget,
    paired: HashMap<String, (Weak<dyn PairedLink>, Budget)>,
}

#[derive(Default)]
struct Budget {
    send: Arc<Limit>,
    shown: Option<Learned>,
}

impl Budget {
    fn publish(&mut self) -> bool {
        let value = self.send.reported();
        let changed = self.shown != value;
        self.shown = value;
        changed
    }

    fn bytes(&self, now: i64) -> u64 {
        Learned::current(self.shown, now)
    }
}

impl Limits {
    fn paired(&self, fingerprint: &str, link: &Arc<dyn PairedLink>, now: i64) -> u64 {
        self.paired
            .get(fingerprint)
            .filter(|(held, _)| held.ptr_eq(&Arc::downgrade(link)))
            .map_or(DEFAULT_LIMIT, |(_, budget)| budget.bytes(now))
    }
}

impl Data {
    pub(crate) fn fonso_chat_limit(&self, agent: &str, now: i64) -> u64 {
        match ShownBy::of(&self.bindings, agent).binding(agent) {
            BindingState::Bound(binding) => match &binding.computer {
                Computer::Here => self.chat_limits.here.bytes(now),
                Computer::Paired { fingerprint, link } => {
                    self.chat_limits.paired(fingerprint, link, now)
                }
            },
            BindingState::Undecided => self.chat_limits.here.bytes(now),
            BindingState::Waiting { .. } => DEFAULT_LIMIT,
        }
    }

    pub(crate) fn chat_limit_on(&self, conn: &Conn, now: i64) -> u64 {
        match conn {
            Conn::Here(_) => self.chat_limits.here.bytes(now),
            Conn::Paired {
                fingerprint, link, ..
            } => self.chat_limits.paired(fingerprint, link, now),
        }
    }

    pub(super) fn forget_local_chat_limit(&mut self) {
        Shown::apply(&mut self.chat_limits, |limits| {
            std::mem::take(&mut limits.here).shown.is_some()
        });
    }

    pub(super) fn publish_chat_limits(&mut self) {
        Shown::apply(&mut self.chat_limits, |limits| {
            let mut changed = limits.here.publish();
            limits.paired.retain(|_, (link, budget)| {
                if link.strong_count() == 0 {
                    return false;
                }
                changed |= budget.publish();
                true
            });
            changed
        });
    }

    pub(crate) fn chat_limit_for_send(&mut self, conn: &Conn) -> Arc<Limit> {
        // The entry is invisible until the service reports a different limit.
        let limits = Shown::quiet(&mut self.chat_limits);
        match conn {
            Conn::Here(_) => limits.here.send.clone(),
            Conn::Paired {
                fingerprint, link, ..
            } => {
                let link = Arc::downgrade(link);
                let entry = limits
                    .paired
                    .entry(fingerprint.clone())
                    .or_insert_with(|| (link.clone(), Budget::default()));
                if !entry.0.ptr_eq(&link) {
                    *entry = (link, Budget::default());
                }
                entry.1.send.clone()
            }
        }
    }

    pub(crate) fn scene_chat_limit(&mut self, max: u64, now: i64) {
        self.chat_limits.here.send.learn(max, now);
        self.publish_chat_limits();
    }

    #[cfg(test)]
    pub(crate) fn learn_paired_chat_limit(&mut self, agent: &str, max: u64, now: i64) {
        let BindingState::Bound(binding) = ShownBy::peek(&self.bindings).binding(agent) else {
            panic!("the Fonso has no paired link");
        };
        let Computer::Paired { fingerprint, link } = &binding.computer else {
            panic!("the Fonso is not paired");
        };
        let conn = Conn::Paired {
            fingerprint: fingerprint.clone(),
            link: link.clone(),
            name: None,
        };
        self.chat_limit_for_send(&conn).learn(max, now);
        self.publish_chat_limits();
    }
}
