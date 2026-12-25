//! The quiet mark beside a setting's control that says where its value
//! comes from (see core's `rows::source`): nothing for the module's
//! default, a dot for a value set at the level shown, and the icon of the
//! level above that sets it, the same icon the scope button over the page
//! shows for that level.

use alfonso_core::panes::settings::rows::source::{Mark, Quiet};
use rune::{El, el, row};

use crate::icons;
use crate::state::App;
use crate::ui::icon;

/// The room the mark takes on every row with a control, marked or not, so
/// the controls stand at the same place whatever their rows say.
pub(super) const SLOT: f32 = 14.;
/// How far across the dot is.
pub(super) const DOT: f32 = 6.;
/// Points added to the row's own gap between the mark and the control,
/// so the mark stands 8 points from it.
const MORE_GAP: f32 = 2.;

/// The key of the mark of `mark` inside the room keyed `slot`, for a test
/// to tell which one a row draws.
pub(in crate::panes::settings) fn mark_key(slot: &str, mark: Mark) -> String {
    let name = match mark {
        Mark::Dot => "dot",
        Mark::Everywhere => "everywhere",
        Mark::Workspace => "workspace",
    };
    format!("{slot}-{name}")
}

/// The mark's room beside a row's control, keyed `key` so the row's
/// tooltip can stand against it, holding the mark of `quiet` if it has
/// one. A screen reader hears the source from the row's description, so
/// the mark itself is silent.
pub(super) fn slot(s: &App, quiet: Option<&Quiet>, key: String) -> El {
    let p = &s.palette;
    let mark = quiet.and_then(|quiet| quiet.mark).map(|mark| {
        let drawn = match mark {
            Mark::Dot => el().size(DOT, DOT).radius(DOT / 2.).fill(p.picked_mark),
            Mark::Everywhere => icon(&icons::GLOBE, SLOT, p.ink_3),
            Mark::Workspace => icon(&icons::FOLDER, SLOT, p.ink_3),
        };
        drawn.key(mark_key(&key, mark))
    });
    row()
        .key(key)
        .size(SLOT, SLOT)
        .shrink_by(0.)
        .mr(MORE_GAP)
        .center_y()
        .justify_end()
        .a11y_hidden()
        .children(mark)
}
