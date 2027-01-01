//! Keeps the last automation list in view while loading the chosen owner’s list.

use super::*;
use alfonso_core::wire::flows::Standing;
use rune::WakeKey;

const FADE_AFTER: f64 = 0.12;
const WAKE: WakeKey = WakeKey::new(0x464c_4f57_5343_4f50);

pub(crate) struct ScopeWait {
    scope: Scope,
    from: Scope,
    fade_at: f64,
    faded: bool,
}

impl ScopeWait {
    pub(super) fn opacity(&self) -> f32 {
        if self.faded { 0.55 } else { 1. }
    }
}

pub(crate) fn pending_scope(s: &App) -> Option<&Scope> {
    s.panes.flow_scope.as_ref().map(|wait| &wait.scope)
}

pub(crate) fn chosen_scope(s: &App) -> &Scope {
    pending_scope(s).unwrap_or(&s.data.flows.scope)
}

pub(super) fn cancel(s: &mut App) {
    if Shown::peek(&s.panes.flow_scope).is_some() {
        *s.panes.flow_scope = None;
    }
}

fn ready(s: &App, scope: &Scope) -> bool {
    let sources = sources(s, scope);
    !sources.list.is_empty()
        && sources.list.iter().all(|source| match source.standing {
            Standing::Reading => false,
            Standing::Current => {
                source.held.lists.contains_key(scope)
                    || source.held.overview_damage.contains_key(scope)
            }
            _ => true,
        })
}

pub(super) fn choose(s: &mut App, pane: u64, scope: Scope, tx: &mut Tx) {
    if chosen_scope(s) == &scope {
        return;
    }
    let from = s.data.flows.scope.clone();
    if from == scope {
        cancel(s);
        s.wake_for_poll();
        return;
    }
    let drawn = sources(s, &from)
        .list
        .iter()
        .any(|source| source.held.lists.get(&from).is_some_and(Result::is_ok));
    if !drawn || ready(s, &scope) {
        publish(s, scope);
        tx.scroll_to_y(list_key(pane), 0.);
    } else {
        let faded = s.panes.flow_scope.as_ref().is_some_and(|wait| wait.faded);
        let fade_at = tx.clock() + FADE_AFTER;
        *s.panes.flow_scope = Some(ScopeWait {
            scope,
            from,
            fade_at,
            faded,
        });
        if !faded {
            tx.wake_at_key(WAKE, fade_at);
        }
    }
    s.wake_for_poll();
}

fn publish(s: &mut App, scope: Scope) {
    cancel(s);
    let pick = s
        .data
        .flows
        .picked
        .as_ref()
        .map(|id| (s.data.flows.picked_on.clone(), id.clone()));
    let kept = pick.filter(|(on, id)| {
        sources(s, &scope).list.iter().any(|source| {
            source.computer == on.as_deref()
                && source
                    .held
                    .lists
                    .get(&scope)
                    .and_then(|list| list.as_ref().ok())
                    .is_some_and(|list| {
                        list.flows
                            .iter()
                            .any(|flow| flow.id == *id && flow.state != "removed")
                    })
        })
    });
    if kept.is_none() {
        s.data.disarm_flows();
    }
    let armed = s.data.flows.armed.clone();
    rules::change_scope(&mut s.data.flows, scope);
    if let Some((on, id)) = kept {
        s.data.flows.picked = Some(id);
        s.data.flows.picked_on = on;
        s.data.flows.armed = armed;
    }
    clear_end(s);
}

pub(crate) fn poll_scope(s: &mut App, tx: &mut Tx) -> bool {
    let Some(wait) = Shown::peek(&s.panes.flow_scope).as_ref() else {
        return false;
    };
    if wait.from != s.data.flows.scope || s.data.flows.tab != Tab::Flows {
        cancel(s);
        return true;
    }
    if ready(s, &wait.scope) {
        let scope = wait.scope.clone();
        publish(s, scope);
        for (pane, kind) in s.shown_panes(tx.window_key()) {
            if kind == Component::Flows && group_of(s, tx.window_key(), pane).is_none() {
                tx.scroll_to_y(list_key(pane), 0.);
            }
        }
        return true;
    }
    if !wait.faded && tx.clock() >= wait.fade_at {
        s.panes
            .flow_scope
            .as_mut()
            .expect("the chosen scope is still waiting")
            .faded = true;
        return true;
    }
    false
}
