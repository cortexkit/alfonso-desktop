//! What a project's page draws in the place of a Fonso's Model menu while
//! there is no model to pick, and what its button does. The words and the
//! choice of the button are `alfonso_core::panes::import049::no_model`'s.

use alfonso_core::panes::import049::no_model::{Act, NoModel};
use alfonso_core::wire::harness_programs::Write;
use rune::{El, Tx, row, text};

use super::{model_key, opened_mut, source};
use crate::dialog::BODY_TAB;
use crate::state::{App, InWindow};
use crate::ui::scale::{CONTROL_FIELD, S12, TEXT};

/// The key of the words in the place of the model of the Fonso at `place` on
/// its page. The button beside them has the Model menu's own key: once there
/// is a model, the menu stands where the button was and takes its keyboard.
pub(crate) fn key(place: usize) -> String {
    format!("import049-no-model-{place}")
}

pub(super) fn draw(s: &InWindow, one: &NoModel, place: usize) -> El {
    let p = &s.palette;
    row()
        .grow(1.)
        .w(0.)
        .min_w(0.)
        // As high as the menu, so that the page stays still when it comes.
        .min_h(CONTROL_FIELD)
        .gap(S12)
        .center_y()
        .child(
            text(one.words.clone())
                .font(TEXT)
                .color(if one.failed { p.danger } else { p.ink_2 })
                .key(key(place))
                .role("status")
                .min_w(0.)
                .shrink()
                .wrap(),
        )
        .children(one.act.clone().map(|(label, act)| {
            let key = model_key(place);
            let from = key.clone();
            crate::ui::action::compact(s, &label, None, true, move |s, tx| {
                press(s, &act, &from, tx)
            })
            .key(key)
            .tab_index(BODY_TAB)
            .press_on_return()
        }))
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
        Act::SignIns => {
            // The sheet keeps everything it holds and reads the list again
            // when it is opened.
            s.close_dialog(tx.window_key());
            s.press_view(crate::panes::sign_ins::TITLE, tx);
            tx.instant();
        }
        Act::ReadAgain(harness) => {
            source::read_again(s, harness);
            crate::ui::focus_when_shown(tx, from);
            tx.instant();
        }
    }
}
