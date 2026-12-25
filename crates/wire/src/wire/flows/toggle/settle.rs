use super::Toggle;
use crate::wire::flows::{Flow, Flows, Overview, Scope, ToggleRead};
use tokio::sync::oneshot;

/// A press stays pending until an overview confirms the state or the one read back ends.
/// Its number keeps a late answer from ending a newer press on the same flow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToggleAttempt {
    number: u64,
    pub id: String,
    pub scope: Scope,
    pub action: Toggle,
}

pub(in crate::wire::flows) struct PendingToggle {
    attempt: ToggleAttempt,
    // Dropping the sender stops the source's wait for the deadline, without
    // waking the window for a flow whose new state is already shown.
    _pending: oneshot::Sender<()>,
}

impl ToggleAttempt {
    fn confirmed(&self, flow: &Flow) -> bool {
        flow.stored()
            && flow.state
                == match self.action {
                    Toggle::Pause => "disabled",
                    Toggle::Resume => "enabled",
                }
    }
}

impl Flows {
    pub fn toggling(&self, id: &str) -> Option<Toggle> {
        self.toggles.get(id).map(|pending| pending.attempt.action)
    }

    pub fn begin_toggle(
        &mut self,
        id: String,
        scope: Scope,
        action: Toggle,
    ) -> Option<(ToggleAttempt, oneshot::Receiver<()>)> {
        if self.toggles.contains_key(&id) || self.uninstalling.as_ref() == Some(&id) {
            return None;
        }
        self.next_toggle += 1;
        let attempt = ToggleAttempt {
            number: self.next_toggle,
            id,
            scope,
            action,
        };
        if self.armed.as_ref().is_some_and(|(id, _)| id == &attempt.id) {
            self.armed = None;
        }
        if self
            .failed
            .as_ref()
            .is_some_and(|(id, _)| id == &attempt.id)
        {
            self.failed = None;
        }
        let (pending, settled) = oneshot::channel();
        self.toggles.insert(
            attempt.id.clone(),
            PendingToggle {
                attempt: attempt.clone(),
                _pending: pending,
            },
        );
        Some((attempt, settled))
    }

    fn toggle_current(&self, attempt: &ToggleAttempt) -> bool {
        self.toggles
            .get(&attempt.id)
            .is_some_and(|pending| &pending.attempt == attempt)
    }

    pub fn refuse_toggle(&mut self, attempt: &ToggleAttempt, reason: String) -> bool {
        if !self.toggle_current(attempt) {
            return false;
        }
        self.toggles.remove(&attempt.id);
        self.failed = Some((attempt.id.clone(), reason));
        true
    }

    pub(in crate::wire::flows) fn confirms_toggle(
        &self,
        scope: &Scope,
        overview: &Overview,
    ) -> bool {
        !self.toggles.is_empty()
            && overview
                .flows
                .iter()
                .any(|flow| self.toggle_confirmed(scope, flow))
    }

    pub(in crate::wire::flows) fn observe_toggles(&mut self, scope: &Scope, overview: &Overview) {
        if self.toggles.is_empty() {
            return;
        }
        for flow in &overview.flows {
            if self.toggle_confirmed(scope, flow) {
                self.toggles.remove(&flow.id);
            }
        }
    }

    fn toggle_confirmed(&self, scope: &Scope, flow: &Flow) -> bool {
        self.toggles.get(&flow.id).is_some_and(|pending| {
            let attempt = &pending.attempt;
            &attempt.scope == scope && attempt.confirmed(flow)
        })
    }

    pub fn begin_toggle_reread(&mut self, attempt: &ToggleAttempt) -> Option<ToggleRead> {
        self.toggle_current(attempt)
            .then(|| self.toggle_read_begins(&attempt.scope))
    }

    pub fn end_toggle_reread(
        &mut self,
        attempt: &ToggleAttempt,
        read: ToggleRead,
        result: Result<(Overview, Vec<String>), String>,
    ) -> bool {
        if !self.toggle_current(attempt) {
            return false;
        }
        self.toggles.remove(&attempt.id);
        if self.toggle_read_counts(&attempt.scope, read) {
            if result.is_err() {
                self.failed = Some((
                    attempt.id.clone(),
                    "Couldn’t check how the flow stands.".into(),
                ));
            } else if let Some(watch) = self.watches.get_mut(&attempt.scope) {
                // This reply has no watch digest. The next notice must be
                // read even if it names the state last read from the watch.
                watch.applied_digest = None;
            }
            self.apply_snapshot(attempt.scope.clone(), result);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::{Op, SnapshotEvent, flows::overview};
    use serde_json::json;

    const ID: &str = "morning";

    // The pinned Basal samples in fixtures/flows-phone-v1 predate Pause and
    // Resume. These rows supply the state that would confirm a press.
    fn snapshot(state: &str, title: &str) -> (Overview, Vec<String>) {
        overview(&json!({"flows": [{"flow_id": ID, "state": state, "title": title}]})).unwrap()
    }

    fn notice(flows: &mut Flows, scope: Scope, state: &str, title: &str) {
        let (overview, unreadable) = snapshot(state, title);
        flows.apply_event(scope, SnapshotEvent::Notice(overview, unreadable));
    }

    #[test]
    fn flow_toggle_watch_confirms_only_the_press_still_pending() {
        let mut flows = Flows::default();
        let scope = Some("owner".into());
        notice(&mut flows, scope.clone(), "enabled", "Morning");
        let (pause, mut settled) = flows
            .begin_toggle(ID.into(), scope.clone(), Toggle::Pause)
            .unwrap();
        assert!(
            flows
                .begin_toggle(ID.into(), scope.clone(), Toggle::Pause)
                .is_none()
        );
        notice(&mut flows, None, "disabled", "Morning");
        notice(&mut flows, scope.clone(), "enabled", "Morning");
        assert_eq!(flows.toggling(ID), Some(Toggle::Pause));
        notice(&mut flows, scope.clone(), "disabled", "Morning");
        assert_eq!(flows.toggling(ID), None);
        assert!(matches!(
            settled.try_recv(),
            Err(oneshot::error::TryRecvError::Closed)
        ));
        assert!(flows.begin_toggle_reread(&pause).is_none());
        let (resume, _) = flows
            .begin_toggle(ID.into(), scope, Toggle::Resume)
            .unwrap();
        assert!(!flows.refuse_toggle(&pause, "Late refusal".into()));
        assert_eq!(flows.toggling(ID), Some(Toggle::Resume));
        assert!(flows.refuse_toggle(&resume, "Refused".into()));
        assert_eq!(flows.failed, Some((ID.into(), "Refused".into())));
    }

    #[test]
    fn flow_toggle_readback_shows_what_basal_says_without_overwriting_a_newer_notice() {
        let mut flows = Flows::default();
        notice(&mut flows, None, "enabled", "Morning");
        flows.watches.get_mut(&None).unwrap().applied_digest = Some("before-press".into());
        let (attempt, _) = flows.begin_toggle(ID.into(), None, Toggle::Pause).unwrap();
        let read = flows.begin_toggle_reread(&attempt).unwrap();
        assert!(flows.end_toggle_reread(&attempt, read, Ok(snapshot("enabled", "No change"))));
        assert_eq!(flows.toggling(ID), None);
        assert_eq!(
            flows.lists[&None].as_ref().unwrap().flows[0].title,
            "No change"
        );
        assert_eq!(
            flows.apply_event(
                None,
                SnapshotEvent::Hint(Op::BasalFlowOverviewWatch, "before-press".into())
            ),
            Some("before-press".into()),
            "read the old digest again: the fallback reply may no longer agree with it",
        );

        let (attempt, _) = flows.begin_toggle(ID.into(), None, Toggle::Pause).unwrap();
        let read = flows.begin_toggle_reread(&attempt).unwrap();
        notice(&mut flows, None, "enabled", "Newer notice");
        assert!(flows.end_toggle_reread(&attempt, read, Ok(snapshot("disabled", "Earlier read"))));
        assert_eq!(
            flows.lists[&None].as_ref().unwrap().flows[0].title,
            "Newer notice"
        );
        assert_eq!(flows.toggling(ID), None);
    }
}
