//! A quick session without a project, for tests and pictures: turns other
//! sample rows and replies into its shape. The shape and the sentences are
//! those Agent Coordination recorded
//! (`fixtures/quick-sessions-v1-no-project-pretag`), which a test compares.

use serde_json::{Value, json};

use super::replies::WITHOUT_PROJECT;

/// The folder a computer makes for one session. Its name holds an id, which
/// no person should be shown.
pub const OWN_FOLDER: &str = "/Data/CortexKit/quick-sessions/qs_7f3a9c21";

/// A folder a person picks for a session without a project.
pub const PICKED_FOLDER: &str = "/Users/ada/Recipes/Bread";

/// Makes `row`, a row of `session.list` or the session of `session.open`, one
/// without a project: no `project_id` at all, and a folder of its own.
pub fn without_project(row: &mut Value) {
    let row = row.as_object_mut().expect("a session row");
    row.remove("project_id");
    row.insert("folder".into(), json!(OWN_FOLDER));
    row.insert("own_folder".into(), json!(true));
}

/// Makes `row` one without a project in [`PICKED_FOLDER`]: no `project_id`
/// and no `own_folder`.
pub fn in_picked_folder(row: &mut Value) {
    let row = row.as_object_mut().expect("a session row");
    row.remove("project_id");
    row.insert("folder".into(), json!(PICKED_FOLDER));
}

/// What refuses a folder picked for a session without a project, each code
/// with a sentence the person is shown as it is.
pub const FOLDER_REFUSALS: [(&str, &str); 3] = [
    (
        "folder_not_found",
        "That folder doesn't exist on this computer. Choose another one, then start the session again.",
    ),
    (
        "folder_too_broad",
        "That's the whole disk or your whole home folder. Choose a folder inside it, then start the session again.",
    ),
    (
        "folder_unavailable",
        "That folder didn't answer. If your computer asks whether CortexKit may open it, allow it, then start the session again.",
    ),
];

/// Makes `result`, the result of `session.personas`, say that the computer
/// opens sessions without a project.
pub fn offers_without_project(result: &mut Value) {
    result[WITHOUT_PROJECT] = json!(true);
}
