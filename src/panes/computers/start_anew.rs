//! The local identity warning, question before starting over, and next steps.

use alfonso_core::panes::computer_check;
use alfonso_core::panes::computers::{Control, start_anew as rules};
use alfonso_core::wire::{Op, start_anew::IdentityError};
use rune::{El, Tx, col, row};

use super::main_computer::{note, stands, words};
use super::pairing::{command_with_copy, copy};
use super::{control, local_card};
use crate::area::{AreaDialog, DialogKey, Kind};
use crate::dialog::{self, Dialog, Drawing, Weight, forms::OnClosing, one_holder::Held};
use crate::holder::pane_key;
use crate::state::{App, InWindow};
use crate::ui::action::Size;
use crate::ui::scale::{QUESTION, S6, S10, TEXT};
use rules::{Card, Review};

pub(crate) mod scenes;
#[cfg(test)]
tests_in! { computers: mod tests; }

const CARD: &str = "start-anew";
const OPEN: &str = "start-anew/open";
const COPY: &str = "start-anew/copy";
const DONE: &str = "start-anew/done";
const STARTING: &str = "Starting as a new computer…";

fn announces(s: &App, review: Review) -> bool {
    review.issue == IdentityError::AnotherComputer
        || crate::source::verification_words::announce(s, Op::CallosumStartAnew)
}

pub(super) fn stops(s: &App) -> impl Iterator<Item = &'static str> {
    let restart =
        matches!(s.data.start_anew.card(), Some(Card::Started(reply)) if reply.restart_needed);
    [
        s.data.start_anew.review().map(|_| OPEN),
        restart.then_some(COPY),
        matches!(s.data.start_anew.card(), Some(Card::Started(_))).then_some(DONE),
    ]
    .into_iter()
    .flatten()
}

pub(super) fn stop_key(pane: u64, stop: &str) -> Option<String> {
    local_card::stop_key(pane, CARD, stop)
}

pub(super) fn press_stop(s: &mut App, pane: u64, stop: &str, tx: &mut Tx) -> bool {
    if !stops(s).any(|current| current == stop) {
        return false;
    }
    if !tx.key_repeat() {
        match stop {
            OPEN => open(s, pane, tx),
            COPY => copy(s, pane, rules::COMMAND.into(), COPY.into(), None, tx),
            DONE => done(s, pane, tx),
            _ => return false,
        }
    }
    true
}

fn open(s: &mut App, pane: u64, tx: &mut Tx) {
    let Some(review) = s.data.start_anew.review() else {
        return;
    };
    let which = tx.window_key();
    if crate::gate::strays(s, tx) || !stands(s, which, pane, CARD, OPEN, Some(&review.operation()))
    {
        return;
    }
    s.open_dialog(which, Dialog::Of(Box::new(Question { review, pane })));
    tx.instant();
}

fn done(s: &mut App, pane: u64, tx: &mut Tx) {
    if !crate::gate::strays(s, tx) && stands(s, tx.window_key(), pane, CARD, DONE, None) {
        s.data.start_anew.done();
        crate::ui::focus(tx, pane_key(pane));
    }
}

fn ring(s: &InWindow, pane: u64, stop: &str, el: El) -> El {
    local_card::ring(s, pane, CARD, stop, el)
}

pub(super) fn draw(s: &InWindow, pane: u64) -> Option<El> {
    let review = s.data.start_anew.review();
    let revision = note(
        s,
        pane,
        CARD,
        stops(s)
            .map(|name| {
                let operation = review.filter(|_| name == OPEN).map(Review::operation);
                (name.into(), operation)
            })
            .collect(),
    );
    let p = &s.palette;
    let (title, body) = match s.data.start_anew.card()? {
        Card::Issue { issue, line } => {
            let (title, detail) = rules::issue_words(issue);
            let button = ring(
                s,
                pane,
                OPEN,
                control(rules::OPEN, &Control::Primary, Size::Form, p),
            );
            let button = if review.is_some() {
                button.on_press(move |s: &mut App, tx: &mut Tx| open(s, pane, tx))
            } else {
                button.disabled(true)
            };
            let line = s
                .data
                .start_anew
                .sending()
                .filter(|review| review.issue == IdentityError::Missing)
                .map_or(line, |review| {
                    Some(if announces(s, review) {
                        computer_check::WAITING
                    } else {
                        STARTING
                    })
                });
            (
                title,
                col()
                    .gap(S10)
                    .child(words(detail, QUESTION, p.ink_2))
                    .child(words(rules::RESTORE, QUESTION, p.ink_2))
                    .child(row().min_w(0.).child(button))
                    .children(line.map(|line| {
                        words(line, TEXT, p.ink_2)
                            .role("status")
                            .live_region(rune::LiveRegion::Polite)
                    })),
            )
        }
        Card::Started(reply) => {
            let home = dirs::home_dir();
            let path = alfonso_core::panes::folder::shown_path(
                &reply.kept_in,
                home.as_deref().and_then(std::path::Path::to_str),
            );
            let button = ring(
                s,
                pane,
                DONE,
                control(rules::DONE, &Control::Plain, Size::Compact, p),
            )
            .on_press(move |s: &mut App, tx: &mut Tx| done(s, pane, tx));
            (
                rules::STARTED,
                col()
                    .gap(S10)
                    .children(reply.restart_needed.then(|| {
                        col()
                            .gap(S6)
                            .child(words(rules::RESTART, QUESTION, p.ink_2))
                            .child(ring(
                                s,
                                pane,
                                COPY,
                                command_with_copy(
                                    s,
                                    pane,
                                    rules::COMMAND.into(),
                                    COPY.into(),
                                    None,
                                ),
                            ))
                    }))
                    .child(
                        col()
                            .gap(S6)
                            .child(words(rules::NEXT, QUESTION, p.ink_2))
                            .children(rules::STEPS.map(|line| words(line, QUESTION, p.ink_2))),
                    )
                    .child(
                        words(format!("The old data is in {path}."), TEXT, p.ink_3)
                            .selectable(!s.window().gate.looks_only()),
                    )
                    .child(row().min_w(0.).child(button)),
            )
        }
    };
    Some(local_card::frame(s, pane, CARD, revision, title, body))
}

#[derive(Clone, Copy)]
struct Question {
    review: Review,
    pane: u64,
}

impl AreaDialog for Question {
    fn draw(&self, s: &InWindow, _: [f32; 2]) -> Drawing {
        let review = self.review;
        let ready = !self.gone(s);
        let badge = computer_check::badge();
        let show = announces(s, review);
        let confirm = dialog::foot_action(s, dialog::CONFIRM, rules::CONFIRM, Weight::Primary)
            .bind(|button| {
                let button = if show {
                    button.label(format!(
                        "{}, {}",
                        rules::CONFIRM,
                        computer_check::badge_spoken(badge)
                    ))
                } else {
                    button
                };
                button
                    .tab_index(dialog::BODY_TAB)
                    .focusable(ready)
                    .disabled(!ready)
                    .cursor(crate::ui::hand_if(ready))
                    .press_on_return()
                    .on_press(move |s: &mut App, tx: &mut Tx| {
                        if crate::source::start_anew::send(s, review, dialog::CONFIRM, tx) {
                            dialog::close(s, tx);
                        }
                    })
            });
        let mut frame = dialog::held_question(s, rules::QUESTION, rules::CONSEQUENCE, confirm);
        let note = if review.issue == IdentityError::AnotherComputer {
            dialog::permission_review::footer(s, badge)
        } else {
            dialog::permission_review::footer_slot(s, badge, show)
        };
        frame
            .foot
            .actions
            .insert(1, note.bind(|el| el.a11y_hidden()));
        frame.into()
    }

    fn on_key(&self) -> Option<DialogKey> {
        None
    }
    fn kind(&self) -> Kind {
        Kind::Question
    }
    fn on_closing(&self, _: &App) -> OnClosing {
        OnClosing::Nothing
    }
    fn in_front(&self, _: &App) -> bool {
        false
    }
    fn held(&self) -> Option<Held> {
        None
    }
    fn return_focus(&self, _: &App) -> Option<String> {
        Some(pane_key(self.pane))
    }
    fn gone(&self, s: &App) -> bool {
        s.data.start_anew.review() != Some(self.review)
    }
    fn document(&self) -> Option<&crate::panes::document::Opened> {
        None
    }
}
