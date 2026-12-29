//! What a project's page draws under the program of a Fonso while there is no
//! model to pick, and what its button does. The words and the choice of the
//! button are `alfonso_core::panes::import049::no_model`'s; how it looks is
//! [`crate::dialog::empty_models`]'s.

use alfonso_core::panes::import049::no_model::{Act, NoModel};
use alfonso_core::wire::harness_programs::Write;
use rune::{El, Tx};

use super::{model_key, opened_mut, source};
use crate::dialog::BODY_TAB;
use crate::dialog::empty_models::{self, Why};
use crate::state::{App, InWindow};

/// The key of the words in the place of the model of the Fonso at `place` on
/// its page. The button after them has the Model menu's own key: once there
/// is a model, the menu takes its keyboard.
pub(crate) fn key(place: usize) -> String {
    format!("import049-no-model-{place}")
}

/// `program` and why it has no model, for the Fonso at `place`.
pub(super) fn draw(s: &InWindow, program: El, one: &NoModel, place: usize) -> El {
    let from = model_key(place);
    let words = one.words.clone();
    let why = match one.act.clone() {
        Some((_, Act::Allow(groups))) => Why::withheld(s, words, &from, &groups),
        act => Why {
            words,
            failed: one.failed,
            button: act.map(|(label, act)| {
                empty_models::button(s, from.clone(), &label, move |s, tx| {
                    press(s, &act, &from, tx)
                })
                .tab_index(BODY_TAB)
            }),
            ..Why::default()
        },
    };
    let key = Some(key(place));
    empty_models::draw(s, program, Why { key, ..why })
}

/// Does what the button keyed `from` offers. None of it is a write: the
/// installation asks for a press of its own.
fn press(s: &mut App, act: &Act, from: &str, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    match act {
        Act::Install(program) => {
            if let Some(sheet) = opened_mut(s, tx.window_key()) {
                sheet.returns_to = Some(from.to_owned());
            }
            crate::dialog::harness_program::open(s, program, Write::Install, false, from, tx);
        }
        Act::Open(page) => open_page(s, *page, tx),
        // Its button is drawn, and its press taken, by the shared element.
        Act::Allow(_) => {}
        Act::ReadAgain(harness) => {
            source::read_again(s, harness);
            crate::ui::focus_when_shown(tx, from);
            tx.instant();
        }
    }
}

pub(super) fn open_page(s: &mut App, page: alfonso_core::panes::empty_models::Open, tx: &mut Tx) {
    if !tx.key_repeat() {
        // The sheet keeps its place and rereads empty lists when it opens again.
        s.close_dialog(tx.window_key());
        empty_models::open(s, page, tx);
    }
}
