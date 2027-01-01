//! A stopped chat links to its import’s existing page, not another chooser.

use alfonso_core::panes::chat_start;
use alfonso_core::panes::import049::Stage;
use alfonso_core::wire::start_status::ImportRow;
use rune::Tx;

use super::{Opened, held, held_mut, opened, opened_mut, retry_model, row_key};
use crate::dialog::{Dialog, one_holder};
use crate::state::{App, WindowId};

/// Import pages on this computer act only on this computer’s imports.
pub(crate) fn chat_action<'a>(s: &'a App, agent: &str) -> Option<(&'a ImportRow, &'static str)> {
    if s.data.chat_at(agent).place.fingerprint().is_some() {
        return None;
    }
    chat_start::import_action(s.data.chat_start(agent)?)
}

pub(crate) fn open_chat_row(s: &mut App, agent: &str, shown: &ImportRow, tx: &mut Tx) {
    if chat_action(s, agent).is_none_or(|(row, _)| row != shown) {
        return;
    }
    let here = s.windows.id_of(tx.window_key());
    let already = s.windows.ids().into_iter().find(|&which| {
        held(s, which).is_some_and(|sheet| {
            sheet.stage == Stage::Import && sheet.run.as_ref() == Some(&shown.import_id)
        })
    });
    if let Some(window) = already {
        if window != here
            && alfonso_core::one_holder::raised(one_holder::raise(tx, s.windows.key(window)))
        {
            s.windows.get_mut(window).gate.unsettle();
        }
        if let Some(sheet) = held_mut(s, window) {
            sheet.landing = Some(shown.clone());
        }
    } else {
        let kept = s.windows.get_mut(here).import049.take();
        let mut sheet = match kept {
            Some(sheet) if sheet.run.as_ref() == Some(&shown.import_id) => sheet,
            other => {
                *s.windows.get_mut(here).import049 = other;
                Box::new(Opened::new())
            }
        };
        sheet.run = Some(shown.import_id.clone());
        sheet.stage = Stage::Import;
        sheet.landing = Some(shown.clone());
        sheet.returns_to = None;
        s.open_dialog(here, Dialog::Import049(sheet));
        crate::ui::focus_when_shown(tx, crate::dialog::SURFACE);
    }
    s.wake_for_poll();
    tx.instant();
}

pub(super) fn land(s: &mut App, window: WindowId, tx: &mut Tx) -> bool {
    let Some(target) = held(s, window).and_then(|sheet| sheet.landing.clone()) else {
        return false;
    };
    if opened(s, window).is_none() {
        if matches!(
            s.windows.get(window).dialog.as_ref(),
            Some(Dialog::ChooseModel(_))
        ) {
            // Return to the row, leaving an unaccepted pick in the picker.
            crate::dialog::close_now(s, tx);
            s.wake_for_poll();
            return true;
        }
        return false;
    }
    let Some(sheet) = opened(s, window) else {
        return false;
    };
    let Some(row) = retry_model::row(s, sheet, &target.row_id) else {
        return false;
    };
    let has_model = retry_model::offer(sheet, row).is_some();
    let sheet = opened_mut(s, window).expect("the sheet showing the import row");
    sheet.landing = None;
    sheet.row_at = Some(target.row_id.clone());
    let key = row_key(&target.row_id);
    tx.scroll_into_view(key.clone());
    crate::ui::focus_when_shown(
        tx,
        if has_model {
            retry_model::key(&target.row_id)
        } else {
            key
        },
    );
    true
}
