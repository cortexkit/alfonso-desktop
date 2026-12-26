//! What each pane shows of its own in one window: its cursor, its scroll,
//! what it folded or opened, and the row it picked. The pages are shared by
//! every window, so the same pane, under the same id, can show in two
//! windows at once; each keeps its own place here, keyed by pane id inside
//! the window that draws it, and it goes when the window closes. What a
//! pane read from the daemon, and the writes and choices that are the
//! person's whichever window made them, are shared, and stay in
//! [`App`](crate::state::App)'s `panes`.
//!
//! Each member is its own cell, so a key pressed in one window builds again
//! only that window's panes that read it.

use crate::magic_context::notes;
use crate::panes::{
    analytics, artifacts, asks, backup, board, breakdown, cache, catalog, computers, context_map,
    detail_end, device_approvals, fleet, flow_details, flows, needs, permissions, projects, quotas,
    reader, room_list, room_members, room_posts, settings, shells, stats, status_page, step_log,
    work,
};
use crate::shown::Shown;

#[derive(Default)]
pub struct PaneViews {
    pub(crate) analytics: Shown<analytics::Views>,
    pub(crate) artifacts: Shown<artifacts::Views>,
    pub(crate) asks: Shown<asks::State>,
    pub(crate) backup: Shown<backup::State>,
    pub(crate) board: Shown<board::State>,
    pub(crate) breakdown: Shown<breakdown::State>,
    /// Budgets in Analytics: the computers whose Details are open.
    pub(crate) budgets: Shown<crate::panes::analytics::budgets::Views>,
    pub(crate) cache: Shown<cache::State>,
    pub(crate) catalog: Shown<catalog::State>,
    pub(crate) computers: Shown<computers::Views>,
    pub(crate) context_map: Shown<context_map::State>,
    pub(crate) detail_end: Shown<detail_end::State>,
    pub(crate) device_approvals: Shown<device_approvals::State>,
    pub(crate) fleet: Shown<fleet::State>,
    pub(crate) flow_details: Shown<flow_details::Views>,
    pub(crate) flows: Shown<flows::State>,
    pub(crate) github_connection: Shown<Option<(u64, bool)>>,
    pub(crate) needs: Shown<needs::Views>,
    pub(crate) notes: Shown<notes::Views>,
    pub(crate) notes_hover: Shown<Option<notes::preview::Target>>,
    pub(crate) permissions: Shown<permissions::State>,
    pub(crate) projects: Shown<projects::Views>,
    pub(crate) quotas: Shown<quotas::Views>,
    pub(crate) reader: Shown<reader::Views>,
    pub(crate) room_list: Shown<room_list::State>,
    pub(crate) room_members: Shown<room_members::State>,
    pub(crate) room_posts: Shown<room_posts::Views>,
    pub(crate) settings: Shown<settings::Views>,
    pub(crate) shells: Shown<shells::State>,
    pub(crate) stats: Shown<stats::Views>,
    pub(crate) status_page: Shown<status_page::Views>,
    pub(crate) step_log: Shown<step_log::Logs>,
    pub(crate) work: Shown<work::State>,
}

#[cfg(test)]
impl PaneViews {
    pub(crate) fn cell_versions(
        &self,
        touch: bool,
    ) -> impl IntoIterator<Item = crate::shown_fields::CellVersion> {
        crate::shown_fields::snapshot!(
            PaneViews,
            self,
            touch,
            analytics,
            artifacts,
            asks,
            backup,
            board,
            breakdown,
            budgets,
            cache,
            catalog,
            computers,
            context_map,
            detail_end,
            device_approvals,
            fleet,
            flow_details,
            flows,
            github_connection,
            needs,
            notes,
            notes_hover,
            permissions,
            projects,
            quotas,
            reader,
            room_list,
            room_members,
            room_posts,
            settings,
            shells,
            stats,
            status_page,
            step_log,
            work,
        )
    }
}
