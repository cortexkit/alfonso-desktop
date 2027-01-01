//! The bar at the foot for the changes on the pages of what the Fonso is made
//! of. All of them are one draft with one Save, so the bar stands under every
//! page while any waits, in the place of the keys.

use alfonso_core::panes::details_dialog::window as rules;
use rune::{El, row, text};

use super::super::draw::button;
use crate::dialog::persona_config::{self, Opened as MadeOf};
use crate::dialog::{Weight, hint_line};
use crate::icons;
use crate::state::InWindow;
use crate::ui::icon;
use crate::ui::scale::{BODY, S8, S12, S16};

pub(super) const BAR: &str = "details-save-bar";
pub(super) const DISCARD: &str = "details-discard";
/// The narrowest page that has the keys of Save beside its button.
const WITH_KEYS: f32 = 600.;

/// None while nothing waits and the last Save's words have gone.
/// `width` is the page's: the key's caps give way where there is none for them.
pub(super) fn draw(s: &InWindow, made: &MadeOf, name: &str, tab: i32, width: f32) -> Option<El> {
    let p = &s.palette;
    let bar = row()
        .key(BAR)
        .w_full()
        .min_w(0.)
        .grow(1.)
        .gap(S8)
        .center_y();
    let words = |words: String, ink| {
        text(words)
            .font(BODY.lh(16.))
            .color(ink)
            .min_w(0.)
            .shrink()
            .wrap()
            .max_lines(2)
            .role("status")
    };
    if persona_config::all_saved(made) {
        return persona_config::saved_message(made, name).map(|saved| {
            bar.child(icon(&icons::CIRCLE_CHECK, 15., p.ok).a11y_hidden())
                .child(words(saved, p.ink_2))
        });
    }
    let (note, warning) = persona_config::waiting(s, made)?;
    let ink = if warning { p.danger } else { p.ink };
    let titles = persona_config::changed_titles(s, made);
    let note =
        words(note, ink)
            .key(persona_config::NOTE)
            .opacity(if persona_config::note_dimmed(made) {
                0.55
            } else {
                1.
            });
    let note = if titles.is_empty() {
        note
    } else {
        note.help(titles.join("\n"))
    };
    let discard = button(
        s,
        DISCARD,
        rules::DISCARD,
        Weight::Plain,
        persona_config::can_discard(s, made),
        persona_config::discard,
    )
    .control
    .tab_index(tab);
    Some(
        bar.child(note)
            .child(row().grow(1.))
            .children((width >= WITH_KEYS).then(|| {
                hint_line(s, (persona_config::SAVE_KEYS, rules::SAVE_HINT))
                    .mr(S16 - S8)
                    .shrink_by(0.)
            }))
            .child(discard)
            .children(
                persona_config::save_action(s, made, tab)
                    .map(|save| save.into_control().ml(S12 - S8)),
            ),
    )
}
