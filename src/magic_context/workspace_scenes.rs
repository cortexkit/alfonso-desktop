//! Pictures of a workspace's memories and the two ways to them: the menu
//! with the workspace chosen, its page with a memory open, the line at the
//! end of a project's list, and the page when Magic Context lists none. And
//! of a memory with changes that aren't saved: open, and left for another.
//! And of what removed projects left: the menu with their line folded and
//! open, a page with a memory and one with a note open, the question before
//! everything is deleted, and a very long name.

use crate::source::magic_context::scene;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("mc-workspace-menu", |s| scene(s, "story-workspace-menu")),
    ("mc-workspace-page", |s| scene(s, "story-workspace-page")),
    ("mc-workspace-line", |s| scene(s, "story-workspace-line")),
    ("mc-workspace-long", |s| scene(s, "story-workspace-long")),
    ("mc-workspace-unlisted", |s| {
        scene(s, "story-workspace-unlisted")
    }),
    ("mc-memory-edited", |s| scene(s, "story-edited")),
    ("mc-memory-left", |s| scene(s, "story-left")),
    ("mc-removed-menu", |s| scene(s, "story-removed-menu")),
    ("mc-removed-menu-open", |s| {
        scene(s, "story-removed-menu-open")
    }),
    ("mc-removed-page", |s| scene(s, "story-removed-page")),
    ("mc-removed-notes", |s| scene(s, "story-removed-notes")),
    ("mc-removed-delete", |s| scene(s, "story-removed-delete")),
    ("mc-removed-long", |s| scene(s, "story-removed-long")),
    ("mc-removed-delete-long", |s| {
        scene(s, "story-removed-delete-long")
    }),
];
