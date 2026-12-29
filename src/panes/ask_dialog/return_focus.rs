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

pub(crate) fn poll(s: &mut App, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let Some(origin) = s.windows.get_mut(which).answered_focus.take() else {
        return;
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
        return;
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
}
