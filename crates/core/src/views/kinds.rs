use super::Node;

/// Where the person reaches a view from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// A tab in the title bar: a view of Alfonsos.
    Tab,
    /// The lower part of the rail: a place, a screen about no one Alfonso.
    Rail,
    /// Only the palette and a control that opens it: the title bar's button
    /// for Asks, a consult or campaign in Delegated work for Work.
    Elsewhere,
    /// Only its own button at the rail's foot, its key and its own palette
    /// entries, which open it at a page: Settings.
    Own,
}

/// A template or place: its name, its first panes and where it is reached.
pub type ViewKind = (&'static str, fn() -> Node, Reach);

/// The templates in the order the new-page picker offers them.
pub fn templates() -> [ViewKind; 4] {
    [
        ("Focus", super::focus, Reach::Tab),
        ("Transcripts", super::transcripts, Reach::Tab),
        ("Fleet", super::fleet, Reach::Tab),
        ("Blank", super::blank, Reach::Tab),
    ]
}

/// The displayed name, which can differ from the saved page identity.
pub fn template_title(template: &str) -> &str {
    match template {
        "Transcripts" => "Chats",
        crate::panes::flows::SAVED_PLACE_ID => crate::panes::flows::LIST_TITLE,
        crate::panes::needs::SAVED_PLACE_ID => crate::panes::needs::TITLE,
        other => other,
    }
}

/// Template identities and their display names, in the picker's order.
pub fn page_templates() -> impl Iterator<Item = (&'static str, &'static str)> {
    templates()
        .into_iter()
        .map(|(name, _, _)| (name, template_title(name)))
}

/// The places in the rail's order, then the views reached from elsewhere.
/// Unlike pages, they are fixed: each one's id is its name.
pub fn places() -> [ViewKind; 15] {
    [
        ("Rooms", super::rooms, Reach::Rail),
        ("Artifacts", super::artifacts, Reach::Rail),
        (
            crate::panes::flows::SAVED_PLACE_ID,
            super::flows,
            Reach::Rail,
        ),
        (crate::panes::catalog::TITLE, super::catalog, Reach::Rail),
        ("Computers", super::computers, Reach::Rail),
        (
            "Permissions",
            || Node::pane(2, super::Component::Permissions),
            Reach::Rail,
        ),
        (crate::panes::backup::TITLE, super::backup, Reach::Rail),
        (SIGN_INS_PLACE, sign_ins, Reach::Rail),
        (crate::panes::projects::TITLE, super::projects, Reach::Rail),
        (
            crate::magic_context::place::TITLE,
            super::magic_context,
            Reach::Rail,
        ),
        ("Usage", super::usage, Reach::Rail),
        ("Analytics", super::analytics, Reach::Rail),
        (
            crate::panes::needs::SAVED_PLACE_ID,
            super::needs,
            Reach::Elsewhere,
        ),
        (STATUS_PAGE_PLACE, status_page, Reach::Elsewhere),
        (SETTINGS_PLACE, super::settings, Reach::Own),
    ]
}

pub use crate::wire::health::STATUS_PAGE_PLACE;

pub const SETTINGS_PLACE: &str = "Settings";
pub const SIGN_INS_PLACE: &str = "Sign-ins & keys";

fn sign_ins() -> Node {
    Node::pane(1, super::Component::SignIns)
}

fn status_page() -> Node {
    Node::pane(1, super::Component::StatusPage)
}

/// The pages the app opens with the first time, by template. Each one's id
/// is its template's name.
pub const FIRST_PAGES: [&str; 3] = ["Focus", "Transcripts", "Fleet"];

/// The template or place named `name`.
pub fn kind(name: &str) -> Option<ViewKind> {
    templates()
        .into_iter()
        .chain(places())
        .find(|(n, ..)| *n == name)
}

/// Whether `id` is a place's, rather than a page's.
pub fn is_place(id: &str) -> bool {
    places().iter().any(|(name, ..)| *name == id)
}

#[cfg(test)]
#[test]
fn the_status_page_is_reached_from_elsewhere_and_shows_its_one_pane() {
    let (_, first, reach) = kind(STATUS_PAGE_PLACE).expect("the status page is a place");
    assert_eq!(reach, Reach::Elsewhere);
    assert!(is_place(STATUS_PAGE_PLACE));
    assert_eq!(
        first().panes(),
        vec![(1, super::Component::StatusPage)],
        "the page shows the status page's pane alone"
    );
}

#[cfg(test)]
#[test]
fn magic_context_follows_projects_in_the_rail() {
    let rail: Vec<_> = places()
        .into_iter()
        .filter_map(|(name, _, reach)| (reach == Reach::Rail).then_some(name))
        .collect();
    assert!(
        rail.windows(3)
            .any(|names| names == ["Projects & Workspaces", "Memories", "Usage"])
    );
}
