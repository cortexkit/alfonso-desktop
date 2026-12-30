use alfonso_core::sign_ins::key_import::Step;
pub(super) use alfonso_core::sign_ins::key_import::transfer as rules;
use alfonso_core::sign_ins::recovery::words as key_words;
use alfonso_core::wire::recovery::transfer::{Attempt, Offer};
use rune::{Cursor, El, Tx, col, row, text};

use super::{BODY_TAB, CONTINUE, Foot, InWindow, LEAD, NOTICE, Opened, Weight, allowed, button};
use super::{opened_in, opened_mut, para, words};
use crate::panes::sign_ins::recovery::transfer as receiving;
use crate::state::App;
use crate::ui::{action, choice_card, scale};

pub(in crate::dialog) const ASK: &str = "import-ask-computer";
pub(in crate::dialog) const MENU: &str = "import-giving-computer";
const CANCEL: &str = "import-cancel-request";
const CLOSE: &str = "import-close-request";
const AGAIN: &str = "import-ask-again";
/// The menu under a choice starts where the choice's words do, after its mark.
const BELOW_CHOICE: f32 = 42.;

#[derive(Default)]
pub(super) enum Choice {
    #[default]
    First,
    Computer(String),
    Manual,
}

pub(super) struct Chooser<'a> {
    offers: Vec<&'a Offer>,
    current: Option<&'a Offer>,
    result: Option<&'a Face>,
    pub(super) checking: bool,
}

use rules::Face;

impl<'a> Chooser<'a> {
    pub(super) fn new(s: &'a App, opened: &Opened) -> Self {
        let held = receiving::visible(s);
        let checking = held.is_some_and(receiving::Receiving::checking);
        let mut offers = rules::offers(held.and_then(|held| held.status.as_ref()), &opened.target);
        let checking_offer = held.and_then(receiving::Receiving::chosen_offer);
        if let Some(chosen) = checking_offer
            && !offers.contains(&chosen)
        {
            offers = vec![chosen];
        }
        let current = checking_offer.or_else(|| match &opened.transfer_choice {
            Choice::Manual => None,
            Choice::First => offers.first().copied(),
            Choice::Computer(id) => offers
                .iter()
                .copied()
                .find(|offer| offer.sender.computer == *id)
                .or_else(|| offers.first().copied()),
        });
        Self {
            offers,
            current,
            checking,
            result: held.and_then(|held| held.result.as_ref()),
        }
    }

    pub(super) fn selected(&self) -> Option<&Offer> {
        self.current
    }

    pub(super) fn draw(&self, s: &InWindow, body: &mut Vec<El>) {
        if let Some(first) = self.offers.first() {
            let many = self.offers.len() > 1;
            let selected = self.current.is_some();
            let current = self.current.unwrap_or(first);
            let label = if many {
                rules::ASK_COMPUTER.into()
            } else {
                rules::asking(&first.sender.name)
            };
            let card = choice_card::choice_card(
                s,
                choice_card::Card {
                    key: ASK.into(),
                    label: &label,
                    detail: &[rules::DETAIL.into()],
                    mark: choice_card::Mark::Radio(selected),
                    current: selected,
                    aside: None,
                    note: None,
                    danger: false,
                },
                choose_first,
            )
            .disabled(self.checking)
            .focusable(!self.checking);
            if many {
                let p = &s.palette;
                let selected_name = rules::offer_name(current, &self.offers);
                body.push(
                    col()
                        .w_full()
                        .min_w(0.)
                        .radius(scale::RADIUS_CARD)
                        .fill(if selected { p.sheet_3 } else { p.sheet })
                        .border(1., if selected { p.picked_rule } else { p.rule })
                        .border_layout()
                        .child(card.border(0., p.rule))
                        .child(
                            row()
                                .min_w(0.)
                                .pl(BELOW_CHOICE)
                                .pr(scale::S12)
                                .pb(scale::S10)
                                .child(menu_button(s, &selected_name, !self.checking)),
                        ),
                );
            } else {
                body.push(card);
            }
        }
        if let Some(Face::Choose(Some(line))) = self.result {
            body.push(para(s, line).key("import-transfer-notice"));
        }
    }

    pub(super) fn continue_button(&self, s: &App, opened: &Opened) -> super::super::FootAction {
        if let Some(offer) = self.current {
            let drawn = receiving::intent(s, &opened.target, &offer.sender.computer);
            return button(
                s,
                CONTINUE,
                words::CONTINUE,
                drawn.is_some() && opened.step.ready(),
                move |s, tx| {
                    if let Some(drawn) = &drawn {
                        press_drawn(s, drawn, tx);
                    }
                },
            );
        }
        button(
            s,
            CONTINUE,
            words::CONTINUE,
            !self.checking && opened.step.ready(),
            super::choice_made,
        )
    }
}

fn choose_first(s: &mut App, tx: &mut Tx) {
    choose(s, None, tx);
}

fn choose(s: &mut App, computer: Option<&str>, tx: &mut Tx) {
    let id = s.windows.id_of(tx.window_key());
    let Some(opened) = opened_in(s, id).filter(|opened| {
        matches!(
            opened.step,
            Step::Choose {
                choosing: false,
                ..
            }
        )
    }) else {
        return;
    };
    let chooser = Chooser::new(s, opened);
    if chooser.checking || receiving::visible(s).is_some_and(|held| held.attempt().is_some()) {
        return;
    }
    let current = match computer {
        Some(computer) => chooser
            .offers
            .iter()
            .copied()
            .find(|offer| offer.sender.computer == computer),
        None => chooser.current.or_else(|| chooser.offers.first().copied()),
    };
    let Some(current) = current.map(|offer| offer.sender.computer.clone()) else {
        return;
    };
    if let Some(opened) = opened_mut(s, id) {
        opened.transfer_choice = Choice::Computer(current);
    }
    tx.instant();
}

fn menu_button(s: &InWindow, name: &str, enabled: bool) -> El {
    let open = s
        .window()
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(MENU));
    crate::menu::trigger(
        action::opens_menu(&s.palette, name, action::Size::Compact)
            .key(MENU)
            .role("button")
            .label(format!("{}: {name}", rules::ASK_COMPUTER))
            .min_w(0.)
            .shrink()
            .focusable(enabled)
            .disabled(!enabled)
            .tab_index(BODY_TAB)
            .cursor(if enabled {
                Cursor::Pointer
            } else {
                Cursor::Default
            })
            .press_on_return()
            .on_press(open_menu),
        open,
    )
}

fn open_menu(s: &mut App, tx: &mut Tx) {
    let id = s.windows.id_of(tx.window_key());
    let Some(opened) = opened_in(s, id) else {
        return;
    };
    let chooser = Chooser::new(s, opened);
    if chooser.checking || chooser.offers.len() < 2 {
        return;
    }
    let selected = chooser.current.or_else(|| chooser.offers.first().copied());
    let checked = chooser
        .offers
        .iter()
        .position(|&offer| Some(offer) == selected);
    let items = chooser
        .offers
        .iter()
        .map(|offer| {
            let id = offer.sender.computer.clone();
            crate::menu::Item::action(rules::offer_name(offer, &chooser.offers), move |s, tx| {
                choose(s, Some(&id), tx)
            })
        })
        .collect();
    crate::menu::Opened::new(MENU.into(), rules::ASK_COMPUTER, items)
        .checked(checked)
        .highlight_checked()
        .align_start()
        .show(s, tx);
}

pub(crate) fn press_drawn(s: &mut App, drawn: &rules::Intent, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(opened) = opened_in(s, window).filter(|opened| {
        matches!(
            opened.step,
            Step::Choose {
                choosing: false,
                ..
            }
        )
    }) else {
        return;
    };
    let chooser = Chooser::new(s, opened);
    let current = chooser
        .current
        .and_then(|offer| receiving::intent(s, &opened.target, &offer.sender.computer));
    if current.as_ref() != Some(drawn) {
        return;
    }
    // Keep the ID across the gate's check and second press, but spend it
    // once the call leaves. No reply or timer ever spends it again.
    let id = opened_mut(s, window)
        .expect("import is open")
        .start_id
        .get_or_insert_with(alfonso_fed::batch::request_id)
        .clone();
    if !allowed(s, CONTINUE, Some(drawn.operation(&id)), tx) {
        return;
    }
    opened_mut(s, window).expect("import is open").start_id = None;
    receiving::start(s, drawn.clone(), id, tx);
}

/// Whether the dialog has left the chooser for the vault's receiving report.
pub(super) fn progress(s: &InWindow, body: &mut Vec<El>, foot: &mut Foot) -> bool {
    let Some(held) = receiving::visible(s) else {
        return false;
    };
    if held.checking() {
        return false;
    }
    if let Some(attempt) = held.attempt() {
        let Face::InProgress {
            line,
            where_to_answer,
            deadline,
        } = rules::attempt_face(attempt, false)
        else {
            return false;
        };
        // In minutes, as on the card the other computer shows: this clock moves
        // once a minute, and seconds would stand still in between.
        let time = deadline.map(|ms| alfonso_core::model::left_phrase(ms, s.model.now));
        body.push(
            row()
                .w_full()
                .min_w(0.)
                .gap(scale::S12)
                .items_baseline()
                .child(para(s, &line).grow(1.).min_w(0.).shrink().key(LEAD))
                .children(time.map(|time| {
                    text(time)
                        .font(scale::TEXT)
                        .color(s.palette.ink_3)
                        .nowrap()
                        .key("import-time-left")
                })),
        );
        body.extend(where_to_answer.map(|line| para(s, &line)));
        if rules::cancellable(attempt) {
            let drawn = receiving::cancel_snapshot(s)
                .map(|(boot, attempt)| (boot.to_owned(), attempt.clone()));
            foot.actions.push(
                super::super::foot_action(s, CANCEL, rules::CANCEL, Weight::Plain).bind(|el| {
                    el.focusable(drawn.is_some())
                        .disabled(drawn.is_none())
                        .tab_index(BODY_TAB)
                        .press_on_return()
                        .on_press(move |s: &mut App, tx: &mut Tx| {
                            if let Some((boot, attempt)) = &drawn {
                                cancel(s, boot, attempt, tx);
                            }
                        })
                }),
            );
        }
        foot.hide_escape_hint();
        foot.actions
            .push(button(s, CLOSE, rules::CLOSE, true, super::super::close));
        return true;
    }
    match held.result.as_ref() {
        Some(Face::Again(line)) => {
            body.push(para(s, line).key(NOTICE));
            foot.actions
                .push(button(s, AGAIN, rules::ASK_AGAIN, true, ask_again));
            true
        }
        Some(Face::Unfinished) => {
            body.push(para(s, key_words::UNFINISHED_LINE).key(NOTICE));
            foot.hide_escape_hint();
            foot.actions
                .push(button(s, CLOSE, rules::CLOSE, true, super::super::close));
            true
        }
        _ => false,
    }
}

fn ask_again(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    receiving::clear_result(s);
    receiving::refresh(s);
    let id = s.windows.id_of(tx.window_key());
    if let Some(opened) = opened_mut(s, id) {
        opened.transfer_choice = Choice::First;
    }
    tx.instant();
}

fn cancel(s: &mut App, boot: &str, attempt: &Attempt, tx: &mut Tx) {
    if receiving::cancel_snapshot(s) != Some((boot, attempt)) {
        return;
    }
    if allowed(s, CANCEL, Some(rules::cancel_operation(boot, attempt)), tx) {
        receiving::cancel(s, &attempt.request_id, tx);
    }
}
