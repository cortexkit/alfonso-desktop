//! How the foot, the review's names and the comparison speak of a
//! project's personal settings: by each member's own title, with no map
//! and no project id, whichever page holds the edit.

use super::semantics::Case;
use super::*;
use crate::panes::settings::foot::other_pages;
use crate::panes::settings::review::{change_label, compared};

const MAP: &str = "/dreamer/project_settings";
const ENTRY: &str = "/dreamer/project_settings/pj-0123456789abcdef";

fn foot(case: &Case, page: Option<&str>) -> Option<String> {
    let schema = case.state.schemas[MODULE].as_ref().unwrap();
    other_pages(schema, &case.state.drafts[&case.key], page)
}

/// A choice changed on the module's page and a list changed on its own
/// page: the foot on each page names the edit the other page holds, by
/// the member's title alone.
#[test]
fn the_foot_names_a_personal_edit_on_the_other_page_by_its_title() {
    let mut case = Case::saved(json!({}));
    case.set(MAINTENANCE, json!("on"));
    assert_eq!(
        foot(&case, None),
        None,
        "the module's page holds the choice"
    );
    assert_eq!(
        foot(&case, Some(BRANCHES)).as_deref(),
        Some("On other pages: Nightly maintenance.")
    );
    case.set(BRANCHES, json!(["stable"]));
    assert_eq!(
        foot(&case, None).as_deref(),
        Some("Also on other pages: Other live branches.")
    );
    assert_eq!(
        foot(&case, Some(BRANCHES)).as_deref(),
        Some("Also on other pages: Nightly maintenance.")
    );
}

/// Two members titled alike are told apart by the settings above the map,
/// never by the map or the project's id.
#[test]
fn members_titled_alike_take_only_the_settings_above_the_map() {
    let mut case = Case::saved(json!({}));
    let alike = schema(json!({"dreamer":user_only(json!({
        "type":"object", "title":"Background maintenance",
        "properties":{"project_settings":leveled(per_project(json!({
            "first":user_only(json!({"type":"array", "default":[], "title":"Order",
                "items":user_only(json!({"type":"string"}))})),
            "second":user_only(json!({"type":"array", "default":[], "title":"Order",
                "items":user_only(json!({"type":"string"}))}))
        })), "advanced")}
    }))}));
    case.state.schemas.insert(MODULE.into(), Ok(alike));
    case.set(&format!("{ENTRY}/first"), json!(["a"]));
    case.set(&format!("{ENTRY}/second"), json!(["b"]));
    assert_eq!(
        foot(&case, None).as_deref(),
        Some(
            "On other pages: Background maintenance \u{203a} Order and Background \
             maintenance \u{203a} Order."
        )
    );
}

/// A change inside the map is named by the member it changes, and an item
/// of a list after it; the map itself or a whole entry by the map's title.
/// The key between the map and the member, a project id, is never part of
/// a name. Settings elsewhere keep their names.
#[test]
fn a_change_label_inside_the_map_never_holds_the_project_s_id() {
    let schema = mixed();
    for (path, label) in [
        (MAINTENANCE, "Nightly maintenance"),
        (BRANCHES, "Other live branches"),
        (
            &format!("{BRANCHES}/1") as &str,
            "Other live branches \u{b7} item 2",
        ),
        (
            "/dreamer/project_settings/pj-fedcba9876543210/maintenance",
            "Nightly maintenance",
        ),
        (MAP, "Project settings"),
        (ENTRY, "Project settings"),
        ("/language", "Language"),
        (
            "/dreamer/maintenance_default",
            "Nightly maintenance for projects",
        ),
        (
            "/dreamer/tasks/classify-memories/schedule",
            "Memory classification schedule",
        ),
    ] {
        assert_eq!(
            change_label(&schema, path).as_deref(),
            Some(label),
            "{path}"
        );
    }
}

/// The comparison of a draft with the settings saved since names a
/// member's Set and its Reset by the member's title, with no parent for
/// the map or the project's entry.
#[test]
fn the_comparison_names_a_personal_set_and_reset_by_the_member_s_title() {
    let mut case = Case::saved(entry(json!({"maintenance":"on", "branches":["stable"]})));
    case.set(MAINTENANCE, json!("off"));
    assert!(case.forms(|forms| forms.stage(BRANCHES, EditAction::Remove)));
    let changes = compared(&case.state, &case.reads, &case.key);
    let shown: Vec<(&str, &str, &[String])> = changes
        .iter()
        .map(|change| {
            (
                change.path.as_str(),
                change.label.as_str(),
                change.trail.as_slice(),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            (MAINTENANCE, "Nightly maintenance", &[] as &[String]),
            (BRANCHES, "Other live branches", &[] as &[String]),
        ]
    );
    for change in &changes {
        let words = change
            .saved
            .lines
            .iter()
            .chain(&change.draft.lines)
            .chain(change.saved.source.iter())
            .chain(change.draft.source.iter());
        for line in words {
            assert!(!line.contains("pj-"), "{line}");
        }
    }
}
