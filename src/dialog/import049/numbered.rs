//! What the numbers beside the projects change on a page that is already
//! open: rows can join, leave or move to another folder of their project, so
//! the keyboard, the ticks and the projects set up go with them.

use std::borrow::Cow;

use alfonso_core::panes::import049::Stage;
use alfonso_core::panes::import049::chats::{Place, page, page::Section};
use rune::Tx;

use super::{BACK, go, groups, known, opened, opened_mut, places, programs};
use crate::state::{App, WindowId};

/// The rows of the chats' page, in the arrows' order.
fn rows(s: &App, which: WindowId) -> Option<Vec<Place>> {
    places::order(s, opened(s, which)?)
}

/// The row of the chats' page that holds the keyboard, while an answer waits
/// that can move it.
pub(super) fn focused_row(s: &App, which: WindowId, tx: &Tx) -> Option<Place> {
    let sheet = opened(s, which)?;
    if sheet.stage != Stage::Chats {
        return None;
    }
    let focused = tx.focused()?;
    let held = &s.data.import049;
    // The scan button's key still identifies it after another window has
    // received the scan result and removed the disconnected-drive section.
    if focused == places::section_key(Section::Drive)
        && (held.recounted() || sheet.numbered != held.projects_version)
    {
        return Some(Place::Section(Section::Drive));
    }
    if !held.recounted() {
        return None;
    }
    let order = rows(s, which)?;
    let at = places::focused_at(&order, focused)?;
    order.get(at).cloned()
}

/// Goes with rows that moved. `held` is the row that had the keyboard. True
/// when the window draws something new.
pub(super) fn follow(s: &mut App, which: WindowId, held: Option<Place>, tx: &mut Tx) -> bool {
    let Some(sheet) = opened(s, which) else {
        return false;
    };
    let version = s.data.import049.projects_version;
    if sheet.numbered == version && held.is_none() {
        return false;
    }
    let Some(scan) = programs::scan(s, sheet).map(Cow::into_owned) else {
        return false;
    };
    let known = known(s);
    let groups = groups(s, sheet, &scan, &known);
    let Some(marked) = places::scan(s, sheet).map(Cow::into_owned) else {
        return false;
    };
    let folders = places::folders(s, sheet, &marked, &known).groups;
    let gone = matches!(sheet.stage, Stage::Project(_) | Stage::Review)
        && sheet
            .setup
            .projects
            .iter()
            .any(|project| groups.iter().all(|group| group.key != project.key));
    // The row the keyboard goes to: a project's row may stand under another
    // of its folders now.
    let to = held.map(|held| match held {
        Place::Memories(key) => {
            let home = folders
                .iter()
                .find(|group| group.key == key)
                .and_then(|group| group.elsewhere.as_ref());
            Place::Memories(home.map_or(key, |(home, _)| home.clone()))
        }
        chat => chat,
    });
    let order = page::order(&folders, &sheet.expanded);
    let sheet = opened_mut(s, which).expect("the sheet whose numbers came");
    sheet.numbered = version;
    sheet.picks.moved(&folders);
    if gone {
        // A project without a chat that has nothing left to bring has no page.
        go(s, Stage::Chats, BACK, tx);
        return true;
    }
    if let Some(to) = to {
        let at = order
            .iter()
            .position(|one| *one == to)
            .or_else(|| (to == Place::Section(Section::Drive) && !order.is_empty()).then_some(0));
        crate::ui::focus_when_shown(
            tx,
            at.map_or_else(|| BACK.to_owned(), |at| places::focus_key(&order, at)),
        );
    }
    true
}
