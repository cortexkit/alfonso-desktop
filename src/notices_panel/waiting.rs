//! Shows the current All list while the Unread filter searches older pages.

use super::*;
use alfonso_core::wire::user_notices::Notices;

const FADE_AFTER: f64 = 0.12;
const WAKE: rune::WakeKey = rune::WakeKey::new(0x4e4f_5449_4641_4445);

pub(super) struct UnreadWait {
    /// Older pages may answer in several batches. They don't change the All
    /// list underneath the filter as long as that is still the list shown.
    pub rows: Vec<Notice>,
    pub more: bool,
    fade_at: f64,
    pub faded: bool,
}

impl UnreadWait {
    pub(super) fn needed(notices: &Notices, counted: bool) -> bool {
        counted && notices.searching_older() && !notices.has_unread(false)
    }

    pub(super) fn begin(rows: Vec<Notice>, more: bool, tx: &mut Tx) -> Self {
        let fade_at = tx.clock() + FADE_AFTER;
        tx.wake_at_key(WAKE, fade_at);
        Self {
            rows,
            more,
            fade_at,
            faded: false,
        }
    }

    /// The filter and panel controls remain live. Presses belonging to the
    /// old list must not open or change a notice while the filter is pending.
    pub(super) fn blocks(input: &Input) -> bool {
        !matches!(
            input,
            Input::Filter { .. }
                | Input::Escape
                | Input::ReadAll(_)
                | Input::ToggleMutes
                | Input::Unmute(_)
        )
    }
}

pub(super) fn settle(s: &mut App, tx: &mut Tx) -> bool {
    let panel = &s.windows.get(tx.window_key()).notices_panel;
    let Some(waiting) = panel
        .open
        .as_ref()
        .and_then(|held| held.unread_wait.as_ref())
    else {
        return false;
    };
    let ready = !UnreadWait::needed(&s.data.notices, service_counts_unread(s));
    let fade = !waiting.faded && tx.clock() >= waiting.fade_at;
    if !ready && !fade {
        return false;
    }
    let held = s
        .windows
        .get_mut(tx.window_key())
        .notices_panel
        .open
        .as_mut()
        .expect("notices stay open during the poll");
    if ready {
        held.unread_wait = None;
        held.panel
            .apply(Input::Filter { unread_only: true }, &s.data.notices);
    } else if let Some(waiting) = &mut held.unread_wait {
        waiting.faded = true;
    }
    true
}
