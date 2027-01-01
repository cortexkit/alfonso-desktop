//! How one window enters and leaves the Runs tab: the tab's button and its
//! digit, Show runs from Explore, and the window's Back and Forward.
//!
//! Entering Runs by its button or digit while Explore shows replaces the
//! window's Runs filters with Explore's steps down, the committed ones
//! only, and starts with unmanaged usage hidden. From any other tab the
//! window's own last filters stay. Show runs adds the figure's steps too.
//! It is available only for figures from CortexKit.
//! Only the window that entered changes: another window that follows the
//! shared tab keeps its own filters. Nothing here changes Explore's steps
//! down or its pick.

use alfonso_core::analytics::runs::live::{Compared, Kept, Window, range};
use alfonso_core::analytics::runs::transfer::{self, Origin};
use alfonso_core::analytics::spend::{self, Key};
use alfonso_core::analytics::{Shortcut, Span, Tab};
use alfonso_core::history::AnalyticsPlace;
use alfonso_core::wire::analytics::report::Grouping;
use rune::Tx;

use crate::source::runs_tab;
use crate::state::{App, Which, WindowId};
use crate::views::Component;

/// Switches window `window`'s Analytics to `tab`, as its button or digit
/// in `pane` does. Entering Runs from Explore carries the steps down
/// Explore's trail holds into Runs as its filters. A switch is a step back
/// in this window's history.
pub(super) fn show_tab(s: &mut App, window: WindowId, pane: u64, tab: Tab, tx: &mut Tx) {
    let from = s.data.analytics.tab;
    if from == tab {
        return;
    }
    if tab == Tab::Runs && from == Tab::Explore {
        let entry = transfer::from_tab(&s.data.analytics.filters());
        runs_tab::edit(s, window, |runs| runs.enter(entry, None));
    }
    leave_runs(s, from, tab);
    s.data.analytics.apply_shortcut(Shortcut::Tab(tab));
    s.windows.get_mut(window).analytics_switches += 1;
    super::scroll_back(s, window, pane, from, tab, tx);
}

/// The shared tab moving from `from` to `tab`: leaving Runs drops every
/// window's filter draft at once, so none comes back when Runs shows again,
/// even in a window that hasn't drawn in between.
fn leave_runs(s: &mut App, from: Tab, tab: Tab) {
    if from == Tab::Runs && tab != Tab::Runs {
        super::runs_filters::drop_drafts(s);
    }
}

/// The Explore figure a Show runs press was drawn for: the dates,
/// Explore's steps down, and the figure's own steps.
pub(super) struct Figure {
    span: Span,
    drills: Vec<(Grouping, Option<String>)>,
    steps: Vec<(Grouping, Key)>,
}

impl Figure {
    /// The figure whose steps are `steps`, as Explore shows it now.
    pub(super) fn of(s: &App, steps: Vec<(Grouping, Key)>) -> Self {
        let selection = crate::shown::Shown::peek(&s.data.analytics).drawn_selection();
        Figure {
            span: selection.span,
            drills: selection
                .drills
                .iter()
                .map(|drill| (drill.grouping, drill.value.clone()))
                .collect(),
            steps,
        }
    }

    /// Whether window `window` still shows this figure on Explore in
    /// `pane`: the same dates, steps down and pick.
    fn shown(&self, s: &App, window: WindowId, pane: u64) -> bool {
        let held = &s.data.analytics;
        if held.tab != Tab::Explore
            || !held.can_act_on_content()
            || held.unmanaged()
            || !s
                .shown_panes(window)
                .contains(&(pane, Component::Analytics))
            || held.span != self.span
            || held.filters() != self.drills
        {
            return false;
        }
        let names = spend::Names::of(&s.data.fleet);
        spend::explore(held, &names, &s.data.machines(), s.sample())
            .table
            .is_ok_and(|table| table.path.steps == self.steps)
    }
}

/// Show runs from Explore in window `window`: Runs over the same dates,
/// filtered by the steps down and the figure's own steps, which a total
/// leaves out for the axis it totals. Runs then compares its totals with
/// the figure while it can. A press drawn for a figure Explore no longer
/// shows, as when another window changed the tab, dates or selected Explore cell,
/// does nothing.
pub(super) fn show_runs(s: &mut App, window: WindowId, pane: u64, figure: &Figure, tx: &mut Tx) {
    if !figure.shown(s, window, pane) {
        return;
    }
    let held = &s.data.analytics;
    let now = super::at(s);
    let shown = range(held.span, now).ok();
    let entry = transfer::show_runs(&held.filters(), &figure.steps);
    let mut origin = Origin::of(held.metric, held.span, now, shown);
    // Older reports may include outside usage. Even identical dates then
    // leave the two totals incomparable.
    origin.same_bounds &= held.can_switch_usage();
    let compared = Compared {
        origin,
        range: shown,
    };
    runs_tab::edit(s, window, |runs| runs.enter(entry, Some(compared)));
    s.data.analytics.tab = Tab::Runs;
    s.windows.get_mut(window).analytics_switches += 1;
    crate::ui::focus(tx, crate::holder::pane_key(pane));
}

/// Whether window `which` shows an Analytics pane.
fn shows_analytics(s: &App, which: WindowId) -> bool {
    s.shown_panes(which)
        .iter()
        .any(|(_, component)| *component == Component::Analytics)
}

/// Where window `which` is in Analytics, for its history: none while it
/// shows no Analytics pane.
pub(crate) fn place(s: &App, which: impl Which) -> Option<AnalyticsPlace> {
    let window = s.windows.id_of(which);
    shows_analytics(s, window).then(|| AnalyticsPlace {
        tab: s.data.analytics.tab,
        switches: s.windows.get(window).analytics_switches,
        runs: runs_tab::window(s, window)
            .map(Window::kept)
            .unwrap_or_default(),
    })
}

/// After Back or Forward, puts back the Analytics tab and this window's
/// Runs filters that the window's history kept for where it went, and the
/// shared viewport's scroll where that tab is drawn in it again. The tab
/// switch is not counted again: history notes the window as arrived.
pub(crate) fn arrive(s: &mut App, to: Option<&AnalyticsPlace>, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(to) = to.filter(|_| shows_analytics(s, window)) else {
        return;
    };
    let from = s.data.analytics.tab;
    if from != to.tab {
        leave_runs(s, from, to.tab);
        s.data.analytics.tab = to.tab;
        let panes: Vec<u64> = s
            .shown_panes(window)
            .into_iter()
            .filter(|(_, component)| *component == Component::Analytics)
            .map(|(pane, _)| pane)
            .collect();
        for pane in panes {
            super::scroll_back(s, window, pane, from, to.tab, tx);
        }
    }
    let kept: Kept = to.runs.clone();
    runs_tab::edit(s, window, |runs| runs.restore(kept));
}

#[cfg(test)]
tests_in! { analytics:
    #[path = "runs_entry_tests.rs"]
    mod tests;
}
