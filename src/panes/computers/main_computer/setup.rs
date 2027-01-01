//! The hub review widgets inside Setup have their own input handler. They
//! don't offer links, pairing or moves from the regular Computers pane.

use alfonso_core::gate::Operation;
use alfonso_core::panes::computers::{Control, main_computer::Action};
use rune::{El, Tx, col, el};

use super::{QUESTION, S10, Size, TITLE, contents, control_if, words};
use crate::source::setup::enrollment::hub::Review;
use crate::state::{App, InWindow};

pub(crate) fn draw(
    s: &InWindow,
    review: &Review,
    press: impl Fn(&mut App, &str, Action, Option<&Operation>, &mut Tx) + Clone + 'static,
) -> Option<El> {
    let card =
        review
            .held
            .current_card(&review.target, &s.data.computers, &s.data.computer_pairing)?;
    let button = |button: &super::Button| {
        let action = button.action;
        let operation =
            review
                .held
                .operation(&review.target, action, s.data.sign_ins_transport_epoch);
        let key = format!("setup-add-hub-{}", action.name());
        let look = if button.strong {
            Control::Primary
        } else {
            Control::Plain
        };
        let control = control_if(
            button.label.clone(),
            &look,
            Size::Form,
            button.enabled,
            &s.palette,
        )
        .key(key.clone());
        if button.enabled {
            let press = press.clone();
            control
                .focusable(true)
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    press(s, &key, action, operation.as_ref(), tx);
                })
        } else {
            control
        }
    };
    Some(
        col()
            .w_full()
            .min_w(0.)
            .gap(S10)
            .child(words(card.title, TITLE, s.palette.ink))
            .children(
                card.words
                    .map(|line| words(line, QUESTION, s.palette.ink_2)),
            )
            .child(contents(s, &card.body, button, false, |_, _| el())),
    )
}
