//! The opener of an approval is more precise than the focus Rune saved
//! when it opened the modal: the chat button can preserve focus on press.

use alfonso_core::panes::approvals_panel::Review;
use rune::Tx;

use super::{Dialog, SURFACE};
use crate::state::{App, WindowId};

#[derive(Clone, Debug)]
pub(crate) struct Origin {
    window: WindowId,
    page: String,
    pane: u64,
    review: Review,
    before: Option<String>,
    assistive: bool,
}

pub(crate) fn return_to_chat(
    s: &mut App,
    window: WindowId,
    pane: u64,
    review: &Review,
    before: Option<String>,
    assistive: bool,
) {
    let page = s.view_of(window).id.clone();
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(window).dialog
        && opened.id == review.id
    {
        opened.return_focus = Some(Origin {
            window,
            page,
            pane,
            review: review.clone(),
            before,
            assistive,
        });
    }
}

pub(crate) fn answered_close(s: &mut App, window: WindowId, id: &str) {
    if let Some(Dialog::Ask(opened)) = &*s.windows.get(window).dialog
        && opened.id == id
        && let Some(origin) = opened
            .return_focus
            .as_ref()
            .filter(|origin| origin.window == window)
    {
        s.windows.get_mut(window).answered_focus = Some(origin.clone());
    }
    super::sender::close(s, window, id);
}

pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let which = s.windows.id_of(tx.window_key());
    let changed = follow_answer(s, which, tx);
    let Some(origin) = s.windows.get_mut(which).answered_focus.take() else {
        return changed;
    };
    let window = s.windows.get(which);
    if !*window.window_active
        || window.dialog.is_some()
        || s.covered(which)
        || s.view_of(which).id != origin.page
        || !s
            .shown_chat_panes(which)
            .iter()
            .any(|(pane, agent, _)| *pane == origin.pane && *agent == origin.review.agent)
        || (tx.focused().is_some()
            && !tx.focus_within(SURFACE)
            && tx.focused() != origin.before.as_deref())
    {
        return changed;
    }
    let opener = s
        .agent_model(&origin.review.agent)
        .approval_header()
        .is_some_and(|header| header.review == origin.review);
    if opener {
        if origin.assistive {
            crate::ui::focus(tx, crate::chat::approval::key(origin.pane, &origin.review));
        }
    } else {
        crate::ui::focus(
            tx,
            crate::chat::composer::words_key(origin.pane, &origin.review.agent),
        );
    }
    changed
}

/// A system check can activate the window again before the answer finishes.
/// Keep the same visual and keyboard surface, but do not expose it as the
/// screen reader’s focused dialog again until there is something to review.
fn follow_answer(s: &mut App, which: WindowId, tx: &mut Tx) -> bool {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return false;
    };
    // Sample cards can show a check in progress without any window having
    // lost focus to a system prompt.
    if !opened.is_approval() || s.sample() {
        return false;
    }
    let answering = (opened.exchange.sending && opened.approval_sending.is_some())
        || super::approval_view::permission::verifying(s, which, opened)
        || s.data.approval_keys.recovery_transfers.checking(&opened.id)
        || crate::source::screen_reader::answering_card(s, which, opened.serial());
    // Keep the active card accessible before the check takes focus. When
    // focus returns, hold back the card until there is an answer to review.
    let quiet = answering && (!*s.windows.get(which).window_active || opened.quiet_approval_focus);
    if opened.quiet_approval_focus == quiet {
        return false;
    }
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(which).dialog {
        opened.quiet_approval_focus = quiet;
    }
    if !quiet {
        crate::ui::focus(tx, SURFACE);
    }
    true
}

pub(crate) fn check_refused(s: &mut App, window: WindowId, opening: u64, reason: &'static str) {
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(window).dialog
        && opened.serial() == opening
    {
        opened.approval_check_refusal = Some(reason);
    }
}
