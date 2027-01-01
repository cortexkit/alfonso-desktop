//! Publishes the ranking and its section state together when a fit answers.

use super::{Picked, page_windows, rules, seen, shown, view_of};
use crate::state::{App, WindowId, window::RankingWait};
use rune::{LiveRegion, Tx, WakeKey};

const FADE_AFTER: f64 = 0.12;
const NAME_AFTER: f64 = 1.;
const WAKE: WakeKey = WakeKey::new(0x4d43_5349_4d57_4149);

/// A fit for a different limit may use the previous fit until it answers.
/// A different project or Fonso must not inherit that ranking.
pub(crate) fn retaining(s: &App, window: WindowId) -> bool {
    let view = view_of(s, window);
    let Some(picked) = shown(s, view) else {
        return false;
    };
    holds(s, window, &picked)
}

fn holds(s: &App, window: WindowId, picked: &Picked) -> bool {
    let Some(held) = picked.held(s) else {
        return false;
    };
    held.answer(picked.query()).is_none()
        && view_of(s, window)
            .simulator
            .landed
            .as_ref()
            .is_some_and(|landed| {
                landed != picked.query()
                    && landed.project == picked.project
                    && landed.session == picked.setting.session
                    && held.ranking(landed).is_some()
            })
}

pub(in super::super) fn advance_display(s: &mut App, tx: &mut Tx) -> bool {
    let Some(window) = s.windows.id(tx.window_key()) else {
        return false;
    };
    let view = view_of(s, window);
    let picked = page_windows(s)
        .contains(&window)
        .then(|| shown(s, view))
        .flatten();
    let was = &view.simulator;
    let now = tx.clock();

    if let Some(picked) = &picked
        && holds(s, window, picked)
    {
        let query = picked.query();
        let wait = was.rank_wait.as_ref().filter(|wait| &wait.query == query);
        let since = wait.map_or(now, |wait| wait.since);
        let faded =
            was.rank_wait.as_ref().is_some_and(|wait| wait.faded) || now >= since + FADE_AFTER;
        let named = now >= since + NAME_AFTER;
        if !faded {
            tx.wake_at_key(WAKE, since + FADE_AFTER);
        } else if !named {
            tx.wake_at_key(WAKE, since + NAME_AFTER);
        }
        if wait.is_some_and(|wait| wait.faded == faded && wait.named == named) {
            return false;
        }
        if named && wait.is_some_and(|wait| !wait.named) {
            tx.announce("Reading…", LiveRegion::Polite);
        }
        s.windows.get_mut(window).magic.simulator.rank_wait = Some(RankingWait {
            query: query.clone(),
            since,
            faded,
            named,
        });
        return true;
    }

    let ready = picked.as_ref().and_then(|picked| {
        let query = picked.query();
        picked.held(s)?.ranking(query)?;
        (was.landed.as_ref() != Some(query)).then(|| query.clone())
    });
    let had_wait = was.rank_wait.is_some();
    if !had_wait && ready.is_none() {
        return false;
    }
    tx.cancel_wake(WAKE);
    let refocus = ready.as_ref().and_then(|_| {
        let key = tx
            .focused()
            .filter(|key| was.row.as_deref() == Some(*key))?;
        let answers = seen(s, view, picked.as_ref()?)?;
        if rules::lines(answers, |_| false)
            .iter()
            .any(|line| line.key() == key)
        {
            return None;
        }
        s.shown_panes(window)
            .into_iter()
            .find_map(|(pane, component)| {
                (component == crate::views::Component::MagicContext).then_some(pane)
            })
    });
    let sim = &mut s.windows.get_mut(window).magic.simulator;
    let named = sim.rank_wait.take().is_some_and(|wait| wait.named);
    if let Some(query) = ready {
        sim.landed = Some(query);
        sim.unfolded.clear();
        sim.sight = 0..0;
        if let Some(pane) = refocus {
            tx.focus(crate::holder::pane_key(pane), false);
        }
        if named {
            tx.announce("Showing the new ranking", LiveRegion::Polite);
        }
    }
    true
}
