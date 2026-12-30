//! The card above the Computers list after this computer changes accounts.

use alfonso_core::panes::computer_check;
use alfonso_core::panes::computers::{Control, shared_permissions as rules};
use rune::{El, Tx, col, row};

use super::main_computer::{note, stands, words};
use super::{control, local_card};
use crate::holder::pane_key;
use crate::state::{App, InWindow};
use crate::ui::action::Size;
use crate::ui::scale::{QUESTION, S4, S10, TEXT};
use rules::{Card, Review};

pub(crate) mod scenes;
#[cfg(test)]
tests_in! { computers: mod tests; }

const CARD: &str = "shared-permissions";
const ALLOW: &str = "shared-permissions/allow";
const DONE: &str = "shared-permissions/done";

pub(super) fn stops(s: &App) -> Option<&'static str> {
    match s.data.shared_permissions.card()? {
        Card::Paused(_) => s.data.shared_permissions.review().map(|_| ALLOW),
        Card::Allowed(_) => Some(DONE),
    }
}

pub(super) fn stop_key(pane: u64, stop: &str) -> Option<String> {
    local_card::stop_key(pane, CARD, stop)
}

pub(super) fn press_stop(s: &mut App, pane: u64, stop: &str, tx: &mut Tx) -> bool {
    if stops(s) != Some(stop) {
        return false;
    }
    if !tx.key_repeat() {
        match stop {
            ALLOW => {
                if let Some(review) = s.data.shared_permissions.review() {
                    allow(s, pane, review, tx);
                }
            }
            DONE => done(s, pane, tx),
            _ => return false,
        }
    }
    true
}

fn allow(s: &mut App, pane: u64, review: Review, tx: &Tx) {
    let operation = review.operation();
    if !crate::gate::strays(s, tx)
        && stands(s, tx.window_key(), pane, CARD, ALLOW, Some(&operation))
    {
        crate::source::shared_permissions::send(s, review, &stop_key(pane, ALLOW).unwrap(), tx);
    }
}

fn done(s: &mut App, pane: u64, tx: &mut Tx) {
    if stops(s) == Some(DONE)
        && !crate::gate::strays(s, tx)
        && stands(s, tx.window_key(), pane, CARD, DONE, None)
    {
        s.data.shared_permissions.done();
        crate::ui::focus(tx, pane_key(pane));
    }
}

pub(super) fn draw(s: &InWindow, pane: u64) -> Option<El> {
    let review = s.data.shared_permissions.review();
    let revision = note(
        s,
        pane,
        CARD,
        stops(s)
            .into_iter()
            .map(|stop| (stop.into(), review.map(Review::operation)))
            .collect(),
    );
    let p = &s.palette;
    let (title, body) = match s.data.shared_permissions.card()? {
        Card::Paused(line) => {
            let badge = computer_check::badge();
            let button = local_card::ring(
                s,
                pane,
                CARD,
                ALLOW,
                control(rules::ALLOW, &Control::Primary, Size::Form, p),
            )
            .label(format!(
                "{}, {}",
                rules::ALLOW,
                computer_check::badge_spoken(badge)
            ));
            let button = match review {
                Some(review) => {
                    button.on_press(move |s: &mut App, tx: &mut Tx| allow(s, pane, review, tx))
                }
                None => button.disabled(true),
            };
            let verify = row()
                .min_w(0.)
                .shrink()
                .gap(S4)
                .center_y()
                .a11y_hidden()
                .child(crate::ui::icon(
                    crate::dialog::presence::fingerprint(),
                    14.,
                    p.ink_3,
                ))
                .child(words(badge, TEXT, p.ink_3).shrink());
            (
                rules::PAUSED,
                col()
                    .gap(S10)
                    .child(words(rules::DETAIL, QUESTION, p.ink_2))
                    .child(
                        row()
                            .min_w(0.)
                            .gap(S10)
                            .center_y()
                            .child(button)
                            .child(verify),
                    )
                    .children(line.map(|line| {
                        words(line, TEXT, p.ink_2)
                            .role("status")
                            .live_region(rune::LiveRegion::Polite)
                    })),
            )
        }
        Card::Allowed(names) => {
            let button = local_card::ring(
                s,
                pane,
                CARD,
                DONE,
                control(rules::DONE, &Control::Plain, Size::Compact, p),
            )
            .on_press(move |s: &mut App, tx: &mut Tx| done(s, pane, tx));
            (
                rules::ALLOWED,
                col()
                    .gap(S10)
                    .child(words(rules::pair_again(names), QUESTION, p.ink_2))
                    .child(row().min_w(0.).child(button)),
            )
        }
    };
    Some(local_card::frame(s, pane, CARD, revision, title, body))
}
