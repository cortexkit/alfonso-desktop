//! Keep the shared Save bar as drawn until the writes it started answer.

use rune::{Tx, WakeKey};

use super::{Opened, abilities, abilities_now, draw, grant_batch, opened, opened_mut};
use crate::state::{App, WindowId};
use crate::ui::action::Waiting;

const WAKE: WakeKey = WakeKey::new(0x5045_5253_4f4e_4153);

pub(super) struct Shown {
    pub(super) label: String,
    pub(super) note: Option<(String, bool)>,
    pub(super) page: u64,
    pub(super) revision: u64,
    pub(super) feedback: Waiting,
}

impl Shown {
    pub(super) fn before_press(
        s: &App,
        window: WindowId,
        page: &Opened,
        label: String,
    ) -> Option<Self> {
        page.inside().then(|| Self {
            label,
            note: draw::note_now(s, page),
            page: crate::shown::Shown::version(&s.windows.get(window).dialog),
            revision: page.save_button.borrow().revision,
            feedback: Waiting::start(crate::gate::now(s)),
        })
    }

    pub(super) fn pending(&self) -> bool {
        matches!(
            self.feedback,
            Waiting::Pending { .. } | Waiting::Named { .. }
        )
    }
}

pub(super) fn begin(s: &mut App, here: WindowId, feedback: Option<Shown>, tx: &mut Tx) {
    let Some(feedback) = feedback else {
        return;
    };
    feedback.feedback.wake(crate::gate::now(s), WAKE, tx);
    if let Some(page) = opened_mut(s, here) {
        // The waiting face can keep the original path because it can't send.
        // Any next command needs a new revision, even if the draft is unchanged.
        page.save_button.get_mut().last = Default::default();
        page.save_wait = Some(feedback);
    }
}

pub(super) fn poll(s: &mut App, here: WindowId, tx: &mut Tx) -> bool {
    let now = crate::gate::now(s);
    let Some(page) = opened(s, here) else {
        Waiting::Ready.wake(now, WAKE, tx);
        return false;
    };
    let Some(held) = page.save_wait.as_ref() else {
        return false;
    };
    let previous = held.feedback;
    // A grant that nobody knows the end of still counts as sent, but the
    // answer is there: the bar says so and offers to check again.
    let unknown = matches!(page.grant, Some(grant_batch::Progress::Unknown(_)));
    let sending = !unknown
        && (page.sending()
            || page.signing.is_some()
            || matches!(page.grant, Some(grant_batch::Progress::Checking(_))));
    let next = if !sending && held.pending() {
        let label = abilities::save_label(&abilities_now(s, page).pending);
        let same = !page.saved()
            && draw::note_now(s, page).is_some()
            && !page
                .grant
                .as_ref()
                .is_some_and(grant_batch::Progress::unresolved)
            && held.label == label;
        previous.answered(now, same && held.note == draw::note_now(s, page), same)
    } else {
        previous.advance(now)
    };
    next.wake(now, WAKE, tx);
    if next == previous {
        return false;
    }
    if let Some(page) = opened_mut(s, here) {
        if next.busy() {
            page.save_wait.as_mut().unwrap().feedback = next;
        } else {
            page.save_wait = None;
        }
    }
    true
}
