//! What the app says of an update to the persona a private one builds on,
//! each state a scene of its own: on the Catalog's row and page, and in the
//! editor before and after the newer version is taken.

use alfonso_core::panes::persona_authoring::ComputerId;
use alfonso_core::panes::persona_editor::{Entry, Origin, Start, Tab};

use super::opened_over;
use crate::dialog::{Dialog, persona_save};
use crate::panes::catalog::persona_scenes::COMPUTER;
use crate::panes::catalog::personas::HERE;
use crate::panes::catalog::renewal_scenes::{
    MAJOR, REFUSED, Sample, catalog, kept, list, meal_planner,
};
use crate::state::App;

const TITLE: &str = "Assistant";
/// A title of the 64 bytes the Catalog allows for the persona that Meal
/// planner builds on: too long to stay on one line in a row of the list.
const LONG: &str = "Assistant for errands, travel plans, meals and family paperwork!";

pub(crate) const SCENES: &[crate::Scene] = &[
    ("persona-renewal-major", |s| catalog(s, MAJOR, TITLE)),
    ("persona-renewal-refused", |s| catalog(s, REFUSED, TITLE)),
    ("persona-renewal-updated", |s| {
        catalog(s, Sample::Renewed, TITLE)
    }),
    ("persona-renewal-editor", |s| editor(s, TITLE)),
    ("persona-renewal-editor-taken", |s| {
        editor(s, TITLE);
        take(s);
    }),
    ("persona-renewal-long", |s| catalog(s, REFUSED, LONG)),
    ("persona-renewal-editor-long", |s| editor(s, LONG)),
];

/// The editor open on Meal planner, whose base Assistant, titled `title`, has
/// a new major version. The sample's list and read stand in for the service's
/// answers.
fn editor(s: &mut App, title: &str) {
    catalog(s, MAJOR, title);
    let entry = Entry {
        start: Start::Edit {
            slot: meal_planner(),
            title: "Meal planner".into(),
        },
        computer: ComputerId::new(HERE),
        generation: s.data.persona_list.generation,
        origin: Origin::Catalog,
    };
    let window = s.windows.first_id();
    let opened =
        opened_over(s, window, entry, Some(COMPUTER.into()), String::new()).on(Tab::Advanced);
    let token = opened.token();
    s.open_dialog(window, Dialog::PersonaEditor(Box::new(opened)));
    persona_save::source::land_scene(s, window, token, list(MAJOR), kept(MAJOR));
}

/// Takes the newer version, as a press on its button does.
fn take(s: &mut App) {
    let window = s.windows.scene_mut();
    if let Some(Dialog::PersonaEditor(opened)) = window.dialog.as_mut()
        && let Some(update) = list(MAJOR).rows()[0].update()
    {
        opened.draft.take_base(update);
    }
}
