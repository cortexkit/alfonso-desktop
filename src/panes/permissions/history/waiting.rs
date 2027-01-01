//! Keeps a history's displayed rows in place until the new filter is ready.

use super::*;
use alfonso_core::wire::answer_history::held::Standing;
use rune::WakeKey;

const FADE_AFTER: f64 = 0.12;
const WAKE: WakeKey = WakeKey::new(0x4849_5354_4649_4c54);

#[derive(Clone)]
pub(super) struct Filter {
    pub query: Query,
    pub view: Rc<rules::View>,
    pub local_answered: bool,
    fade_at: f64,
    faded: bool,
}

impl Filter {
    pub(super) fn new(s: &App, pick: &Pick, query: Query, tx: &Tx) -> Option<Self> {
        let view = history_view(s, pick, &query);
        if matches!(view.content, Content::Reading | Content::Failed(_)) {
            return None;
        }
        Some(Self {
            local_answered: local_answered(s, &query),
            query,
            view: Rc::new(view),
            fade_at: tx.clock() + FADE_AFTER,
            faded: false,
        })
    }

    pub(super) fn opacity(&self) -> f32 {
        if self.faded { 0.55 } else { 1. }
    }
}

pub(super) fn local_answered(s: &App, query: &Query) -> bool {
    s.data.answer_history.lists.list(query).is_some_and(|list| {
        list.computers()
            .any(|(at, held)| at.is_none() && held.answered())
    })
}

/// A fast computer must not replace the list while another computer is
/// still reading the first page of the same filter.
pub(super) fn ready(s: &App, query: &Query) -> bool {
    s.data.answer_history.lists.list(query).is_some_and(|list| {
        list.computers().next().is_some()
            && list.computers().all(|(_, held)| {
                held.answered()
                    || held.failed().is_some()
                    || !matches!(held.standing(), Standing::Unknown | Standing::Offered(_))
            })
    })
}

pub(super) fn blocks(s: &App, pane: u64, tx: &Tx) -> bool {
    let window = s.windows.get(tx.window_key());
    window
        .panes
        .permissions
        .history
        .panes
        .get(&pane)
        .is_some_and(|pick| pick.waiting.is_some())
}

pub(crate) fn poll_filters(s: &mut App, tx: &mut Tx) -> bool {
    let Some(window) = s.windows.id(tx.window_key()) else {
        return false;
    };
    let mut due = f64::INFINITY;
    let now = tx.clock();
    let mut changed = false;
    for (pane, kind) in s.shown_panes(window) {
        if kind != Component::Permissions || !active(s, window, pane) {
            continue;
        }
        let old = &state(s, window).panes[&pane];
        let Some(wait) = &old.waiting else {
            continue;
        };
        let group = group_alfonso(&s.view_of(window).root, pane);
        if ready(s, &query_of(old, group)) {
            let pick = picks(s, pane, tx);
            pick.waiting = None;
            pick.open = None;
            pick.reached = None;
            tx.scroll_to_instant(part(pane, "scroll"), 0., 0.);
            changed = true;
        } else if !wait.faded {
            if now < wait.fade_at {
                due = due.min(wait.fade_at);
            } else if let Some(wait) = &mut picks(s, pane, tx).waiting {
                wait.faded = true;
                changed = true;
            }
        }
    }
    if due.is_finite() {
        tx.wake_at_key(WAKE, due);
    }
    changed
}
