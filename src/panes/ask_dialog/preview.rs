//! The temporary preview on the approval card open in a window: a text
//! Approvals keeps in memory only, such as a Mail draft, which the card
//! opens with `consent.preview_open` before it can be allowed. Core holds
//! the rules (`alfonso_core::panes::ask_dialog::approval::preview`); this
//! runs them on the app.
//!
//! The text is opened from the app's poll, never from a draw, and only for
//! the card on top in the active window that is in sight, which is not
//! driven by a script. Each open, its reply and what is shown are bound to
//! a [`Place`]: the window and its opening of the card, the computer that
//! filed the card with the link it is reached over, and this computer's
//! connection. The text and its challenge live only in the open dialog's
//! memory: they go as soon as the window stops being active or in sight,
//! the card is covered or closed, the place changes, or the card changes,
//! settles or expires. Every such change also gives the card's answers a
//! new revision, so a press or a first press of two made on the card as it
//! was acts on nothing now.

use alfonso_core::panes::ask_dialog::approval::preview::{self as rules, Landed};
use alfonso_core::wire::consent::Card;
use alfonso_core::wire::consent::transient_preview::{OpenFailed, Opened as Text, Reply, Ticket};

use super::{Dialog, Opened};
use crate::source::reach::WritePlace;
use crate::state::{App, Which, WindowId};

/// Where a card's text is opened from and shown in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    /// The window's number, which no later window takes.
    window: u64,
    /// The dialog's opening of the card ([`Opened::serial`]).
    opening: u64,
    /// The paired computer whose list holds the card, with the number of
    /// the link it is reached over; none for this computer's own card.
    computer: Option<(String, u64)>,
    /// How many times this computer's connection to the daemon changed.
    link: u64,
}

/// One opening's temporary preview.
pub(crate) type Preview = rules::Preview<Place>;

#[cfg(test)]
impl Place {
    /// The paired computer the open goes to; none for this computer.
    pub(crate) fn computer(&self) -> Option<&str> {
        self.computer
            .as_ref()
            .map(|(computer, _)| computer.as_str())
    }
}

/// One open sent: the card, where it was asked from and its ticket.
#[derive(Clone, Debug)]
pub(crate) struct Call {
    pub(crate) card: String,
    pub(crate) place: Place,
    pub(crate) ticket: Ticket,
}

/// What came back for an open, waiting for the poll to take it.
pub(crate) struct OpenReply {
    pub(crate) call: Call,
    pub(crate) result: Result<Reply, OpenFailed>,
}

/// How a test stands in for Approvals: given each open as it would be sent,
/// it answers it, or leaves it on its way for the test to land later in
/// [`crate::source::Data::preview_replies`].
#[cfg(test)]
pub(crate) type OpenWire = Box<dyn FnMut(&Call) -> Option<Result<Reply, OpenFailed>>>;

/// The place card `opened` stands in window `which` now, as a draw or a
/// press sees it: none unless the window is active and the card is the
/// dialog on top there, and none while the card's computer can't be
/// reached.
pub(crate) fn place(s: &App, which: impl Which, opened: &Opened) -> Option<Place> {
    let window = s.windows.get(which);
    let on_top = matches!(&*window.dialog, Some(Dialog::Ask(top)) if top.serial == opened.serial);
    if !*window.window_active || !on_top {
        return None;
    }
    let computer = match s.data.ask_place(&opened.id) {
        WritePlace::Here => None,
        WritePlace::Paired {
            fingerprint,
            number,
        } => Some((fingerprint, number)),
        WritePlace::Waiting(_) => return None,
    };
    Some(Place {
        window: s.windows.number(which),
        opening: opened.serial,
        computer,
        link: *s.data.preview_link,
    })
}

/// The place as the poll sees it, which also asks that the window is in
/// sight and is the person's own, not one a script drives. A sample's
/// window opens nothing ([`open_due`]), so what a picture put in place
/// stays while it is drawn.
fn polled_place(s: &App, which: impl Which, opened: &Opened) -> Option<Place> {
    let window = s.windows.get(which);
    if !s.sample() && (!window.on_screen || window.gate.looks_only()) {
        return None;
    }
    place(s, which, opened)
}

/// What the card open in `which` shows in its text's place, as a draw sees
/// it; none for a card without a text to open.
pub(crate) fn shown<'a>(
    s: &'a App,
    which: impl Which,
    opened: &'a Opened,
    card: &Card,
) -> Option<rules::Shown<'a>> {
    let place = rules::Preview::<Place>::marked(card)
        .then(|| place(s, which, opened))
        .flatten();
    opened.preview.shown(
        card,
        place.as_ref(),
        opened.card_now(s),
        s.panes.ask_dialog.preview_refused.holds(card),
    )
}

/// The text an Allow of `card`, open in `which`, may carry the challenge
/// of: shown whole there, for the card as it is.
pub(crate) fn allows<'a>(
    s: &App,
    which: impl Which,
    opened: &'a Opened,
    card: &Card,
) -> Option<&'a Text> {
    let place = place(s, which, opened);
    opened.preview.allows(card, place.as_ref())
}

/// Whether Allow of `card` waits for its text: the card carries one, and
/// it isn't shown whole in `which` now.
pub(crate) fn withholds_allow(s: &App, which: impl Which, opened: &Opened, card: &Card) -> bool {
    card.transient_preview.is_some() && allows(s, which, opened, card).is_none()
}

/// Gives the card's answers a new revision and lets go of a first press:
/// the card shows another text, or none, so a press made on it as it was
/// can't act on it now.
fn renewed(opened: &mut Opened) {
    opened
        .approval_revision
        .set(opened.approval_revision.get() + 1);
    opened.armed = None;
}

/// Runs `change` on the preview of the card open on top in `which`, when
/// `needed` says it would change something. Only then is the dialog
/// written, which builds it again.
fn change_top(
    s: &mut App,
    which: WindowId,
    needed: impl Fn(&Opened) -> bool,
    change: impl FnOnce(&mut Opened) -> bool,
) -> bool {
    if !matches!(&*s.windows.get(which).dialog, Some(Dialog::Ask(opened)) if needed(opened)) {
        return false;
    }
    let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(which).dialog else {
        return false;
    };
    let changed = change(opened);
    if changed {
        renewed(opened);
    }
    changed
}

/// The window `which` stopped being active: the text of the card open in
/// it goes at once, and coming back opens it afresh.
pub(crate) fn window_left(s: &mut App, which: impl Which) {
    let which = s.windows.id_of(which);
    change_top(
        s,
        which,
        |opened| opened.preview.leaves(),
        |opened| opened.preview.leave(),
    );
}

/// Card `opened` is about to be covered by another dialog: its text goes.
pub(crate) fn covered(opened: &mut Opened) {
    if opened.preview.leave() {
        renewed(opened);
    }
}

/// Try again on a text that failed to open: the next poll opens it once
/// more, if the card is still in sight.
pub(crate) fn retry(s: &mut App, which: impl Which) {
    let which = s.windows.id_of(which);
    change_top(s, which, |_| true, |opened| opened.preview.retry());
    s.wake_for_poll();
}

/// The text of open `open` on the card opened as `opening` was laid out
/// whole in `which`, so Allow may go on it. Returns whether that is news:
/// only the first layout of an open writes anything, so scrolling the
/// text builds nothing.
pub(crate) fn laid_out(s: &mut App, which: impl Which, opening: u64, open: u64) -> bool {
    if !matches!(&*s.windows.get(which).dialog, Some(Dialog::Ask(opened))
        if opened.serial == opening && opened.preview.awaits_drawing(open))
    {
        return false;
    }
    match &mut *s.windows.get_mut(which).dialog {
        Some(Dialog::Ask(opened)) => opened.preview.drawn(open),
        _ => false,
    }
}

/// Approvals refused an Allow of card `id`, because the text it carried
/// isn't the one that counts now. The next poll reads the text afresh, and
/// the person presses again on what they then see. If the card itself changed,
/// that read says so, and nothing more is read until the list shows it anew.
pub(crate) fn refused_as_changed(s: &mut App, which: impl Which, id: &str) {
    let which = s.windows.id_of(which);
    change_top(
        s,
        which,
        |opened| opened.id == id,
        |opened| opened.preview.leave(),
    );
    s.wake_for_poll();
}

/// The poll of window `tx`'s frame: lands what came back for any window,
/// lets go of what no longer stands, and opens the text of the card on top
/// here when it is due. Returns whether a dialog changed.
pub(crate) fn poll(s: &mut App, which: WindowId) -> bool {
    let mut changed = land(s);
    if !s.panes.ask_dialog.preview_refused.is_empty() {
        let cards = &s.data.approvals.cards;
        if s.panes
            .ask_dialog
            .preview_refused
            .outdated(|id| cards.get(id))
        {
            let cards = s.data.approvals.cards.clone();
            s.panes
                .ask_dialog
                .preview_refused
                .follow(|id| cards.get(id));
            changed = true;
        }
    }
    for window in s.windows.ids() {
        changed |= settle(s, window);
    }
    changed | open_due(s, which)
}

/// Lets go of what window `which` holds that no longer stands: a covered
/// card's text, and the text of the card on top once the window isn't the
/// active one in sight, the place changed, or the card changed.
fn settle(s: &mut App, which: WindowId) -> bool {
    let now = super::send::card_now(s, which);
    let mut changed = false;
    let any_covered = s
        .windows
        .get(which)
        .covered_dialogs
        .iter()
        .any(|(dialog, _)| matches!(dialog, Dialog::Ask(opened) if opened.preview.leaves()));
    if any_covered {
        for (dialog, _) in s.windows.get_mut(which).covered_dialogs.iter_mut() {
            if let Dialog::Ask(opened) = dialog {
                covered(opened);
            }
        }
        changed = true;
    }
    let (outdated, moved) = match &*s.windows.get(which).dialog {
        Some(Dialog::Ask(opened)) => {
            let card = s.data.approvals.cards.get(&opened.id);
            let moved = opened
                .preview
                .bound()
                .is_some_and(|bound| polled_place(s, which, opened).as_ref() != Some(bound));
            (opened.preview.outdated(card, now), moved)
        }
        _ => (false, false),
    };
    if moved {
        changed |= change_top(s, which, |_| true, |opened| opened.preview.leave());
    }
    if outdated {
        let card = s.data.approvals.cards.get(&top_id(s, which)).cloned();
        changed |= change_top(
            s,
            which,
            |_| true,
            |opened| opened.preview.follow(card.as_ref(), now),
        );
    }
    changed
}

fn top_id(s: &App, which: WindowId) -> String {
    match &*s.windows.get(which).dialog {
        Some(Dialog::Ask(opened)) => opened.id.clone(),
        _ => String::new(),
    }
}

/// Whether an answer to card `id` is being signed or on its way, from any
/// window. Approvals counts only the newest challenge it gave this computer.
/// The window that asks for the password or the fingerprint takes the focus,
/// so the text goes meanwhile, and opening it again as soon as the focus is
/// back would have Approvals refuse the answer that carries the earlier one.
fn answering(s: &App, id: &str) -> bool {
    let sends = |dialog: &Dialog| {
        matches!(dialog, Dialog::Ask(opened)
            if opened.id == id && opened.approval_sending.is_some())
    };
    super::lasting::busy(s, id)
        || s.windows.ids().into_iter().any(|which| {
            let window = s.windows.get(which);
            window.dialog.as_ref().is_some_and(sends)
                || window
                    .covered_dialogs
                    .iter()
                    .any(|(dialog, _)| sends(dialog))
        })
}

/// Opens the text of the card on top in `which` when it is due there. A
/// sample, and a window a script drives, open nothing.
fn open_due(s: &mut App, which: WindowId) -> bool {
    if s.sample() || s.windows.get(which).gate.looks_only() {
        return false;
    }
    let now = super::send::card_now(s, which);
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return false;
    };
    let Some(card) = s.data.approvals.cards.get(&opened.id) else {
        return false;
    };
    if !opened
        .preview
        .due(card, now, &s.panes.ask_dialog.preview_refused)
        || answering(s, &opened.id)
        // The person is confirming a screen reader's press, or a permission
        // review's answer is under way.
        || crate::source::screen_reader::answering_card(s, which, opened.serial())
        || opened.exchange.sending
        || super::approval_view::permission::answering(s, which, opened)
    {
        return false;
    }
    let Some(place) = polled_place(s, which, opened) else {
        return false;
    };
    let card = card.clone();
    let id = card.id.clone();
    let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(which).dialog else {
        return false;
    };
    let Some(ticket) = opened.preview.ask(
        &card,
        place.clone(),
        now,
        &s.panes.ask_dialog.preview_refused,
    ) else {
        return false;
    };
    renewed(opened);
    let call = Call {
        card: id,
        place,
        ticket,
    };
    // When nothing could leave, the card says it is opening until its
    // place changes, such as when the connection comes back, which lets go
    // of this open and asks afresh. Asking again at once would ask on every
    // frame.
    let _ = send(s, call);
    true
}

/// Hands the open to a test's wire, or to the connection over the link
/// its place names.
fn send(s: &mut App, call: Call) -> bool {
    #[cfg(test)]
    if let Some(wire) = &mut s.panes.ask_dialog.preview_wire {
        if let Some(result) = wire(&call) {
            s.data.preview_replies.push(OpenReply { call, result });
        }
        return true;
    }
    let place = match &call.place.computer {
        None => WritePlace::Here,
        Some((fingerprint, number)) => WritePlace::Paired {
            fingerprint: fingerprint.clone(),
            number: *number,
        },
    };
    s.live
        .as_ref()
        .is_some_and(|live| live.open_preview(&mut s.data, call, &place))
}

/// Takes each reply that came back to the window whose card asked for it.
/// A reply no card waits on any more is dropped as it is.
fn land(s: &mut App) -> bool {
    if s.data.preview_replies.is_empty() {
        return false;
    }
    let mut changed = false;
    for OpenReply { call, result } in std::mem::take(&mut *s.data.preview_replies) {
        let Some(window) = s.window_with_dialog(|dialog| {
            matches!(dialog, Dialog::Ask(opened) if opened.preview.asked() == Some(&call.ticket))
        }) else {
            continue;
        };
        let place = match &*s.windows.get(window).dialog {
            Some(Dialog::Ask(opened)) => polled_place(s, window, opened),
            _ => None,
        };
        let card = s.data.approvals.cards.get(&call.card).cloned();
        let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(window).dialog else {
            continue;
        };
        let landed = match &place {
            Some(place) => opened
                .preview
                .receive(&call.ticket, place, card.as_ref(), result),
            None => {
                opened.preview.leave();
                Landed::Ignored
            }
        };
        renewed(opened);
        changed = true;
        // A text that isn't the one the card as listed waits on: Approvals
        // holds a newer version, so it isn't read again until the list
        // shows that version.
        if landed == Landed::Changed
            && let Some(card) = &card
        {
            s.panes.ask_dialog.preview_refused.note(card);
        }
    }
    changed
}

/// What a picture puts in place of an open's reply.
pub(crate) enum Picture<'a> {
    /// Nothing yet: the card says its text is opening.
    Opening,
    /// The recorded `consent.preview_open` reply.
    Text(&'a [u8]),
    Failed,
    Changed,
}

/// Puts `picture` in place of the open of the card on top in `which`, for a
/// picture: nothing is sent. The window is drawn as the active one, as the
/// card shows its text only there.
pub(crate) fn picture(s: &mut App, which: impl Which, picture: Picture<'_>) {
    use alfonso_core::wire::consent::transient_preview::opened as read;
    *s.windows.get_mut(which).window_active = true;
    let now = super::send::card_now(s, which);
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return;
    };
    let (Some(card), Some(place)) = (
        s.data.approvals.cards.get(&opened.id).cloned(),
        place(s, which, opened),
    ) else {
        return;
    };
    let refused = rules::Refused::default();
    let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(which).dialog else {
        return;
    };
    let Some(ticket) = opened.preview.ask(&card, place.clone(), now, &refused) else {
        return;
    };
    let result = match picture {
        Picture::Opening => None,
        Picture::Text(body) => Some(read(&card.id, body)),
        Picture::Failed => Some(Err(OpenFailed::Unreadable)),
        Picture::Changed => {
            opened.preview.changed();
            None
        }
    };
    if let Some(result) = result {
        opened.preview.receive(&ticket, &place, Some(&card), result);
    }
    renewed(opened);
}
