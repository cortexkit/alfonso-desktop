//! Runs the user's profile reads on this computer's connection.

use alfonso_core::wire::profile::{self, Demand};

use crate::{shown::Shown, state::App};

#[derive(Default)]
pub(super) struct Driver {
    demand: Demand<(String, u64, String)>,
}

/// Reads the profile when a window comes forward or shows a chat pane that
/// follows the person's level. Every open window counts, as it was at its
/// own last poll, so frames that alternate between windows observe the
/// same thing and start no read.
pub(crate) fn poll(s: &mut App) {
    if s.windows.iter().any(|window| window.gate.looks_only()) || Shown::peek(&s.live).is_none() {
        return;
    }
    let active = s.windows.iter().any(|window| *window.window_active);
    let shown = s
        .windows
        .ids()
        .into_iter()
        .filter(|window| s.windows.get(*window).on_screen)
        .flat_map(|window| s.following_chat_panes(window))
        .collect();
    let live = Shown::quiet(&mut s.live).as_mut().unwrap();
    let data = &mut s.data;
    let connected = data.link.is_connected();
    let restored = std::mem::take(&mut data.profile_restored);
    let demand = &mut live.profile_reads.demand;
    if restored {
        demand.observe(false, false, Default::default());
    }
    demand.observe(connected, active, shown);
    if data.profile_pending {
        return;
    }
    let Some(conn) = live.here_conn() else {
        return;
    };
    if !live.profile_reads.demand.take() {
        return;
    }
    let token = Shown::peek(&data.profile).token().map(str::to_owned);
    let out = live.out.clone();
    data.profile_pending = true;
    live.runtime.spawn(async move {
        let answer = profile::read(&conn, token.as_deref()).await;
        out.change(move |data| {
            data.profile_pending = false;
            Shown::apply(&mut data.profile, |profile| profile.apply(answer.ok()));
        });
    });
}
