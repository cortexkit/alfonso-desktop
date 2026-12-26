//! What an update brought to a setting, on its row: the service's sentence
//! under it, a quiet tag beside a new setting's title, and the buttons that
//! take the suggested value into the page's draft or open the review of the
//! changed settings file.

use alfonso_core::panes::settings::approval::{self as rules, RowNote, RowNotes, Use};
use alfonso_core::wire::settings::{DraftKey, EditAction};
use rune::{El, HasPopup, Tx, row};
use serde_json::Value;

use super::{Bound, act_stage, activate, secondary};
use crate::source::settings_reads::Driver;
use crate::state::App;
use crate::ui::action::{self, Size, Weight};
use crate::ui::kit::{self, Tone};
use crate::ui::scale::S8;

pub(in crate::panes::settings) fn use_key(pane: u64, path: &str) -> String {
    format!("settings-note-use-{pane}-{path}")
}

pub(in crate::panes::settings) fn review_key(pane: u64, path: &str) -> String {
    format!("settings-note-review-{pane}-{path}")
}

/// The notes of the row at `path` in `key`'s page.
pub(super) fn of(s: &App, key: &DraftKey, path: &str) -> RowNotes {
    if !rules::notes_on(s.sample()) {
        return RowNotes::default();
    }
    Driver::level_reads(&s.data)
        .shown(&s.data.settings, key)
        .map(|show| rules::row_notes(&show.notes, key, path))
        .unwrap_or_default()
}

/// "New in 1.4.0", beside a setting's title.
pub(super) fn tag(s: &App, words: &str) -> El {
    kit::tag(s, words, Tone::Plain, None)
}

/// The row a note stands on, as its buttons act on it.
pub(super) struct At<'a> {
    pub pane: u64,
    pub path: &'a str,
    pub module: &'a str,
    /// The setting's title, which a button's spoken label names.
    pub title: &'a str,
    /// The value the row shows now, the person's unsaved change included.
    pub value: Option<&'a Value>,
    /// Whether the row takes a change now.
    pub enabled: bool,
    pub target: Bound,
}

pub(super) fn line(s: &App, note: &RowNote, at: &At<'_>) -> El {
    let p = &s.palette;
    let words = secondary(&note.message, p).shrink();
    let button = match &note.offers {
        Use::Nothing => None,
        Use::Value(value) => {
            let label = rules::use_label(value);
            // With the value already in the draft the button would do
            // nothing; it keeps its place.
            let enabled = at.enabled && at.value != Some(value);
            let face = action::button(p, &label, Weight::Plain, Size::Compact, enabled)
                .focus_on_press()
                .label(format!("{label}, {}", at.title));
            let key = use_key(at.pane, at.path);
            let (target, value) = (at.target.clone(), value.clone());
            Some(if enabled {
                activate(face, key, move |s: &mut App, tx: &mut Tx| {
                    act_stage(s, tx.window_key(), &target, EditAction::Set(value.clone()));
                })
            } else {
                face.key(key)
            })
        }
        Use::Review => s.data.settings_waiting.waiting.touches(at.module).then(|| {
            let key = review_key(at.pane, at.path);
            let opener = key.clone();
            activate(
                // Never narrowed: the words beside it wrap instead.
                action::button(p, rules::REVIEW, Weight::Plain, Size::Compact, true)
                    .focus_on_press()
                    .label(format!("{} {}", rules::REVIEW, at.title))
                    .has_popup(HasPopup::Dialog),
                key,
                move |s: &mut App, tx: &mut Tx| {
                    super::super::file_change::open_from(s, opener.clone(), tx)
                },
            )
        }),
    };
    row()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .center_y()
        .child(words)
        .children(button)
}
