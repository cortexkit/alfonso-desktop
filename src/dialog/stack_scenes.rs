//! Pictures of a dialog opened over another, drawn from the made-up fleet
//! the app shows with `--sample`.
//! Each scene opens the lower dialog and then the upper one by the path the
//! window takes, so the lower one is kept in `App::covered_dialogs` and drawn,
//! dimmed and inert, under the upper one (see `stack`).

use alfonso_core::history::Document;

use crate::panes::ask_dialog::scenes::{self as ask, ThreadPhotos};
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("stack-chart-step", chart_step),
    ("stack-ask-photo", ask_photo),
];

/// The run chart showing its Steps side, with the first of those steps open
/// over it.
pub(super) fn chart_step(s: &mut App) {
    crate::panes::run_chart::scene::show(s, "seat-steps");
    crate::panes::run_chart::scene::open_first_step(s);
}

/// An ask with photos in its thread, with the first photo open over it in
/// the reader, as pressing that photo's tile opens it.
pub(super) fn ask_photo(s: &mut App) {
    ask::thread_photos(s, ThreadPhotos::Pictures);
    // The thread's first photo is the scene's first preview picture.
    let photo = ask::preview_image(0);
    crate::panes::document::open(
        s,
        Document::Held {
            known: None,
            name: photo.name,
            mime: photo.mime,
            bytes: photo.bytes,
        },
        None,
    );
}
