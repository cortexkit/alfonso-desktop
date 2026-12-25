//! How fast a chat's model writes, beside the model in the message box.

use alfonso_core::panes::chat_speed as rules;
use alfonso_core::panes::model_dialog;
use alfonso_core::panes::stats::reads::Place;
use alfonso_core::wire::head_model::Selection;
use alfonso_core::wire::transcript::NextModel;
use rune::{El, row, text};

use super::draw::Tones;
use super::pane::{COMPOSER_GAP, COMPOSER_GAP_LEAST, prompt_key};
use crate::source::stats_reads as source;
use crate::state::App;
use crate::ui::scale::{S2, TEXT};

/// The place the speed stands in. It is there, empty, also while the line
/// has no room for the speed, so that its width says which it is.
const SLOT: &str = "model-speed";

/// The speed of the chat's model, or none while it isn't known. `model` is
/// the chat's chosen model, as its runner holds it or its chat reports it.
pub(super) fn beside(
    s: &App,
    pane: u64,
    place: Place,
    (hosted, reader): (Option<&Selection>, Option<&NextModel>),
    c: &Tones,
) -> Option<El> {
    let (model, name) = model_dialog::chat_counted(hosted, reader, &s.data.model_names)?;
    let key = (place, model);
    let speed = source::chat_speed(&s.data, &key)?;
    let words = speed.words();
    let slot = row().key(SLOT).h_full().center_y();
    let wide = rune::text::measure(&words, &[], TEXT, None).0.ceil();
    if !fits(pane, wide) {
        // An empty slot takes no room: it gives back the gap before it.
        return Some(slot.ml(-S2));
    }
    let computer = match &key.0 {
        Place::Here => None,
        Place::Paired(computer) => Some(s.data.approval_computer_name(computer)),
    };
    Some(
        slot.role("label")
            .label(speed.spoken())
            .help(rules::help(&name, computer.as_deref()))
            .child(text(words).font(TEXT).color(c.ink_3).nowrap().a11y_hidden()),
    )
}

/// Whether the line has room for `wide` points beside everything else. Before
/// anything in it is cut short, the gap before Send gives up what it can. So a
/// speed that is drawn stays only while that gap has something left, and one
/// that isn't comes when the gap has room for it and still has a point left
/// then. None is drawn before the line was laid out once.
fn fits(pane: u64, wide: f32) -> bool {
    let scope = prompt_key(pane);
    let width = |key| rune::memo::layout_size_in(&scope, key).map(|[width, _]| width);
    let Some(gap) = width(COMPOSER_GAP) else {
        return false;
    };
    let spare = gap - COMPOSER_GAP_LEAST;
    let is_drawn = width(SLOT).is_some_and(|taken| taken > 0.);
    if is_drawn {
        spare > 0.5
    } else {
        spare >= wide + S2 + 1.
    }
}
