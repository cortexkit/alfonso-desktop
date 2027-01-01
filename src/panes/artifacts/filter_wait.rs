//! Keeps the current list and reader on screen while the chosen filter’s results load.

use super::*;
use crate::state::WindowId;
use rune::WakeKey;

const FADE_AFTER: f64 = 0.12;
const WAKE: WakeKey = WakeKey::new(0x4152_5446_494c_5445);

pub(super) struct Pending {
    filter: PlaceFilter,
    pub(super) previous_key: String,
    pub(super) listed: Rc<artifacts_list::List>,
    pub(super) chosen_key: String,
    since: Option<f64>,
    faded: bool,
}

impl Pending {
    pub(super) fn opacity(&self) -> f32 {
        if self.faded { 0.55 } else { 1. }
    }
}

fn ready(s: &App, key: &str) -> bool {
    held(s, key).is_some_and(|joined| !joined.pending)
}

pub(super) fn choose(s: &mut App, window: WindowId, filter: PlaceFilter) {
    let chosen_key = place_key_for(s, window, &filter);
    let previous_key = drawn_place_key(s, window);
    if chosen_key == previous_key || s.sample() || ready(s, &chosen_key) {
        let kept = still_picked(s, window, &previous_key, &chosen_key);
        let views = &mut s.windows.get_mut(window).panes.artifacts;
        views.pending = None;
        views.filter = filter;
        if let Some(id) = kept {
            views.pick(&chosen_key, &id);
        }
    } else if let Some(waiting) = &mut s.windows.get_mut(window).panes.artifacts.pending {
        waiting.filter = filter;
        waiting.chosen_key = chosen_key;
        if !waiting.faded {
            waiting.since = None;
        }
    } else {
        let views = &s.windows.get(window).panes.artifacts;
        let shown = artifacts_list::list(
            &previous_key,
            held(s, &previous_key).as_ref(),
            &s.data.seen_reviews,
            views.held(&previous_key),
            &views.filter,
            s.placed_model(),
        );
        let views = &mut s.windows.get_mut(window).panes.artifacts;
        if let Ok(listed) = shown {
            views.pending = Some(Pending {
                filter,
                previous_key,
                listed: Rc::new(listed),
                chosen_key,
                since: None,
                faded: false,
            });
        } else {
            views.filter = filter;
        }
    }
    s.wake_for_poll();
}

fn still_picked(s: &App, window: WindowId, previous_key: &str, chosen_key: &str) -> Option<String> {
    let picked = s.windows.get(window).panes.artifacts.held(previous_key)?;
    let next = held(s, chosen_key)?;
    next.rows
        .iter()
        .any(|row| row.id == picked)
        .then(|| picked.to_owned())
}

pub(super) fn chosen(views: &Views) -> &PlaceFilter {
    views
        .pending
        .as_ref()
        .map_or(&views.filter, |wait| &wait.filter)
}

pub(super) fn blocks(s: &App, key: &str, tx: &Tx) -> bool {
    s.windows
        .get(tx.window_key())
        .panes
        .artifacts
        .pending
        .as_ref()
        .is_some_and(|wait| wait.previous_key == key)
}

pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let Some(window) = s.windows.id(tx.window_key()) else {
        return false;
    };
    let views = &s.windows.get(window).panes.artifacts;
    let Some(wait) = &views.pending else {
        return false;
    };
    if ready(s, &wait.chosen_key) {
        let kept = still_picked(s, window, &wait.previous_key, &wait.chosen_key);
        let views = &mut s.windows.get_mut(window).panes.artifacts;
        if let Some(wait) = views.pending.take() {
            views.filter = wait.filter;
            if let Some(id) = kept {
                views.pick(&wait.chosen_key, &id);
            }
        }
        return true;
    }
    if wait.faded {
        return false;
    }
    let now = tx.clock();
    let since = match wait.since {
        Some(since) => since,
        None => {
            Shown::quiet(&mut s.windows.get_mut(window).panes.artifacts)
                .pending
                .as_mut()
                .unwrap()
                .since = Some(now);
            now
        }
    };
    let due = since + FADE_AFTER;
    if now < due {
        tx.wake_at_key(WAKE, due);
        return false;
    }
    s.windows
        .get_mut(window)
        .panes
        .artifacts
        .pending
        .as_mut()
        .unwrap()
        .faded = true;
    true
}
