//! Where a setting's row stands on a page. A setting only a project can
//! change has a row only on a project's page: Everywhere's and a
//! workspace's pages leave it out, and a search still finds it and offers
//! to pick a project for it. A group of named settings that holds one
//! setting and adds nothing of its own around it is drawn as that
//! setting's row, without the group's heading and inner card.

use crate::wire::settings::{Field, Level, Schema};

use super::super::editing::{allowed_field, known_field};
use super::super::forms::{self, Form, Position};
use super::super::{dependencies, is_form_group};
use super::member_path;

/// Whether only a project can change the setting at `path`: its schema
/// lets a project's layer set it, and neither Everywhere's nor a
/// workspace's. A setting no level can change is not one, nor is one a
/// project shares with another level.
pub fn project_only(schema: &Schema, path: &str) -> bool {
    let can = |level: &Level| allowed_field(schema, level, path).is_some();
    can(&Level::Project(String::new()))
        && !can(&Level::User)
        && !can(&Level::Workspace(String::new()))
}

/// Whether the page of `level` leaves out the setting at `path`: a page
/// that isn't a project's has no row for a setting only a project can
/// change, nor for a group whose every member the module shows is one.
pub fn outside_project(schema: &Schema, level: &Level, path: &str) -> bool {
    !matches!(level, Level::Project(_))
        && (project_only(schema, path)
            || known_field(schema, path)
                .is_some_and(|field| only_project_members(schema, field, path)))
}

/// Whether `field`, the setting at `path`, holds named settings and every
/// one of them its module shows is one only a project can change.
fn only_project_members(schema: &Schema, field: &Field, path: &str) -> bool {
    if !holds_members(field) {
        return false;
    }
    let mut members = field
        .children
        .iter()
        .filter(|child| !dependencies::hidden(child))
        .peekable();
    members.peek().is_some()
        && members.all(|child| {
            let at = member_path(field, path, child);
            project_only(schema, &at) || only_project_members(schema, child, &at)
        })
}

/// Whether a row draws its members inside it: a group of named settings,
/// or of switches.
fn holds_members(field: &Field) -> bool {
    matches!(
        forms::form(field, Position::Row),
        Form::Object | Form::Switches
    )
}

/// Copies of the rows of a module's page at `level` that hold, at any
/// depth, members the page leaves out ([`outside_project`]), with those
/// members taken out. The page lays these copies out in place of the
/// schema's rows, so a group's depth and the count of settings each
/// depth adds read only what the page can show. Empty on a project's
/// page, and for a module with no such row.
pub fn trimmed_rows(schema: &Schema, level: &Level) -> Vec<Field> {
    if matches!(level, Level::Project(_)) {
        return Vec::new();
    }
    schema
        .fields
        .iter()
        .flat_map(|top| {
            if is_form_group(top) {
                top.children.iter().collect::<Vec<_>>()
            } else {
                vec![top]
            }
        })
        .filter(|row| {
            !outside_project(schema, level, &row.pointer)
                && leaves_out(schema, level, row, &row.pointer)
        })
        .map(|row| trimmed(schema, level, row, &row.pointer))
        .collect()
}

/// Whether some member of `field`, the setting at `path`, at any depth,
/// has no row on the page of `level`.
fn leaves_out(schema: &Schema, level: &Level, field: &Field, path: &str) -> bool {
    holds_members(field)
        && field.children.iter().any(|child| {
            let at = member_path(field, path, child);
            outside_project(schema, level, &at) || leaves_out(schema, level, child, &at)
        })
}

/// `field`, the setting at `path`, without the members the page of
/// `level` leaves out, at any depth.
fn trimmed(schema: &Schema, level: &Level, field: &Field, path: &str) -> Field {
    let mut copy = field.clone();
    if holds_members(field) {
        copy.children = field
            .children
            .iter()
            .filter_map(|child| {
                let at = member_path(field, path, child);
                (!outside_project(schema, level, &at)).then(|| trimmed(schema, level, child, &at))
            })
            .collect();
    }
    copy
}

/// The marks a group may carry and still add nothing to its one setting:
/// when a change applies, which levels may set it, its depth, its place
/// among its siblings, and whether setup needs it. A group with any other
/// mark keeps its heading.
const PLAIN_MARKS: [&str; 5] = [
    "x-ck-apply",
    "x-ck-layers",
    "x-ck-level",
    "x-ck-order",
    "x-ck-required",
];

/// The one setting of `field`, a group of named settings, when the group
/// adds nothing of its own around it, so a page draws that setting's row
/// in the group's place. The group declares exactly one member, counted as
/// declared rather than as shown, so a member that comes or goes never
/// moves another in or out of its group, and the member has a control of
/// its own. The group has no feature to set up, no constraint on its
/// members, no mark that shows or hides it apart from its member, nothing
/// setup needs and no other mark this app doesn't read, and says when a
/// change applies only as its member does. What a group says only while
/// it has something to tell (a problem, a need, why it can't be changed
/// at the level shown) is the window's to check when it draws the row.
pub fn single_control(field: &Field) -> Option<&Field> {
    let [child] = field.children.as_slice() else {
        return None;
    };
    let plain = holds_members(field)
        && matches!(forms::form(child, Position::Row), Form::Scalar(_))
        && field.setup.is_none()
        && !field.required
        && !field.deprecated
        && field.required_properties.is_empty()
        && field
            .annotations
            .keys()
            .all(|mark| PLAIN_MARKS.contains(&mark.as_str()))
        && field
            .apply
            .as_deref()
            .is_none_or(|apply| apply == "live" || Some(apply) == child.apply.as_deref())
        && !dependencies::hidden(child)
        && dependencies::shown_when(child).is_none();
    plain.then_some(child)
}

/// The words under the row of `child`, drawn in place of its group
/// `group` ([`single_control`]) whose title is `title`: the member's own
/// description, then the group's once where it says something else. The
/// group's words are left out only when they are empty, repeat its title
/// or repeat the member's words.
pub fn single_control_help(group: &Field, title: &str, child: &Field) -> Option<String> {
    let own = child
        .description
        .as_deref()
        .filter(|text| !text.trim().is_empty());
    let around = group.description.as_deref().filter(|help| {
        !help.trim().is_empty()
            && !help
                .trim()
                .trim_end_matches('.')
                .eq_ignore_ascii_case(title.trim())
            && own.is_none_or(|own| own.trim() != help.trim())
    });
    match (own, around) {
        (Some(own), Some(around)) => Some(format!("{own} {around}")),
        (own, around) => own.or(around).map(str::to_owned),
    }
}
