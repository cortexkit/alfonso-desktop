//! Where a setting's row stands: a setting only a project can change is
//! left off every other level's page, and a group that holds one setting
//! and adds nothing of its own is drawn as that setting's row. The groups
//! are Agent Coordination's Spec campaigns' Verification, Worker
//! checkouts' Dependencies and Skill search, in the module's words, with
//! the cases that keep a group as it is.

use serde_json::{Value, json};

use super::super::depth::{self, Depth};
use super::super::editing::known_field;
use super::super::form_sections;
use super::*;
use crate::wire::settings::{Level, Schema, decode_schema};

fn schema(properties: Value) -> Schema {
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": "prefrontal", "schema_digest": "sha256:placement",
            "schema": {"type": "object", "properties": properties}
        }))
        .unwrap(),
    )
    .unwrap()
}

fn every() -> Value {
    json!(["user", "workspace", "project"])
}

/// Spec campaigns, Worker checkouts and Skill search as Agent Coordination
/// declares them, with the settings around them.
fn coordination() -> Schema {
    schema(json!({
        "athena": {
            "type": "object", "title": "Spec campaigns", "x-ck-order": 60,
            "description": "Set the most verification a new campaign can require.",
            "x-ck-apply": "live", "x-ck-layers": every(), "x-ck-level": "advanced",
            "properties": {"rigor": {
                "type": "object", "title": "Verification", "x-ck-order": 10,
                "description": "A campaign can use fewer checks than this limit.",
                "default": {"user_ceiling": "r2"},
                "x-ck-apply": "live", "x-ck-layers": every(), "x-ck-level": "advanced",
                "properties": {"user_ceiling": {
                    "type": "string", "title": "Maximum verification", "default": "r2",
                    "description": "Check each part after it is merged, or also review the complete result before closing the campaign.",
                    "oneOf": [
                        {"const": "r1", "title": "No extra checks"},
                        {"const": "r2", "title": "Check each part"},
                        {"const": "r3", "title": "Check each part and the complete result"}
                    ],
                    "x-ck-apply": "live", "x-ck-layers": every(), "x-ck-level": "advanced",
                    "x-ck-order": 10
                }}
            }}
        },
        "worktrees": {
            "type": "object", "title": "Worker checkouts", "x-ck-order": 50,
            "description": "Each coding worker gets a separate copy of the repository.",
            "x-ck-apply": "live", "x-ck-layers": every(), "x-ck-level": "advanced",
            "properties": {
                "root": {
                    "type": "string", "title": "Checkout folder", "x-ck-order": 10,
                    "description": "Leave blank to use the default data folder on this computer.",
                    "x-ck-layers": ["user"], "x-ck-level": "advanced"
                },
                "hydrate": {
                    "type": "object", "title": "Dependencies", "x-ck-order": 20,
                    "description": "Reuse files from the original checkout.",
                    "x-ck-apply": "live", "x-ck-layers": every(), "x-ck-level": "expert",
                    "properties": {"enabled": {
                        "type": "boolean", "title": "Copy local dependencies", "default": true,
                        "description": "Copy dependencies and the files listed in .worktreeinclude so workers can skip reinstalling them.",
                        "x-ck-apply": "live", "x-ck-layers": every(), "x-ck-level": "expert",
                        "x-ck-order": 10, "x-ck-required": false
                    }}
                },
                "prepare": {
                    "type": "array", "title": "Setup commands", "x-ck-order": 30,
                    "items": {"type": "string"},
                    "x-ck-layers": every(), "x-ck-level": "expert"
                },
                "cleanup": {
                    "type": "object", "title": "Disk space", "x-ck-order": 60,
                    "x-ck-layers": ["user"], "x-ck-level": "expert",
                    "properties": {
                        "build_output": {
                            "type": "object", "title": "Generated files", "x-ck-order": 20,
                            "x-ck-layers": ["user"], "x-ck-level": "expert",
                            "properties": {"enabled": {
                                "type": "boolean", "x-ck-order": 10,
                                "title": "Delete finished workers’ build output",
                                "x-ck-layers": ["user"], "x-ck-level": "expert"
                            }}
                        },
                        "inactive_minutes": {
                            "type": "number", "x-ck-order": 10,
                            "title": "Remove inactive checkouts after (minutes)",
                            "x-ck-layers": ["user"], "x-ck-level": "expert"
                        }
                    }
                }
            }
        },
        "knowhow": {
            "type": "object", "title": "Skill search", "x-ck-order": 80,
            "description": "Fonsos can find skills by matching words and meaning.",
            "x-ck-apply": "live", "x-ck-layers": ["user", "project"], "x-ck-level": "advanced",
            "properties": {
                "provider": {
                    "type": "string", "title": "Search by meaning", "x-ck-order": 10,
                    "enum": ["synapse", "off"], "default": "synapse",
                    "x-ck-layers": ["user"], "x-ck-level": "advanced"
                },
                "semantic_ranking": {
                    "type": "boolean", "title": "Use meaning-based search", "x-ck-order": 20,
                    "default": true,
                    "description": "Turn off to keep this project’s searches and skill text out of the embedding service.",
                    "x-ck-layers": ["project"], "x-ck-level": "advanced"
                }
            }
        },
        "release_branches": {
            "type": "array", "title": "Release branches", "x-ck-order": 140,
            "items": {"type": "string"},
            "x-ck-layers": ["project"], "x-ck-level": "advanced"
        }
    }))
}

fn field<'a>(schema: &'a Schema, path: &str) -> &'a Field {
    known_field(schema, path).unwrap_or_else(|| panic!("no setting at {path}"))
}

fn project() -> Level {
    Level::Project("pj-1".into())
}

fn workspace() -> Level {
    Level::Workspace("ws-1".into())
}

/// The pointer of the one setting a group stands in for, if it does.
fn only(schema: &Schema, path: &str) -> Option<String> {
    single_control(field(schema, path)).map(|only| member_path(field(schema, path), path, only))
}

#[test]
fn a_plain_group_of_one_setting_is_drawn_as_that_setting() {
    let schema = coordination();
    assert_eq!(
        only(&schema, "/athena/rigor").as_deref(),
        Some("/athena/rigor/user_ceiling")
    );
    assert_eq!(
        only(&schema, "/worktrees/hydrate").as_deref(),
        Some("/worktrees/hydrate/enabled")
    );
    assert_eq!(
        only(&schema, "/worktrees/cleanup/build_output").as_deref(),
        Some("/worktrees/cleanup/build_output/enabled"),
        "a group inside another group's row stands in for its one setting too"
    );
    // Two declared members keep their group, and so does a setting's own
    // control.
    for kept in [
        "/worktrees/cleanup",
        "/worktrees/root",
        "/worktrees/prepare",
        "/knowhow",
    ] {
        assert_eq!(only(&schema, kept), None, "{kept}");
    }
}

/// The member's words come first and the group's follow once; words that
/// only repeat the group's title, or the member's own, are not said twice.
#[test]
fn the_one_setting_says_its_own_words_then_its_group_s() {
    let schema = coordination();
    let rigor = field(&schema, "/athena/rigor");
    assert_eq!(
        single_control_help(rigor, "Verification", &rigor.children[0]).as_deref(),
        Some(
            "Check each part after it is merged, or also review the complete result before \
             closing the campaign. A campaign can use fewer checks than this limit."
        )
    );
    let hydrate = field(&schema, "/worktrees/hydrate");
    assert_eq!(
        single_control_help(hydrate, "Dependencies", &hydrate.children[0]).as_deref(),
        Some(
            "Copy dependencies and the files listed in .worktreeinclude so workers can skip \
             reinstalling them. Reuse files from the original checkout."
        )
    );
    let words = |group: Option<&str>, own: Option<&str>| {
        let mut group_field = rigor.clone();
        group_field.description = group.map(str::to_owned);
        let mut child = rigor.children[0].clone();
        child.description = own.map(str::to_owned);
        single_control_help(&group_field, "Verification", &child)
    };
    assert_eq!(
        words(Some("Verification."), Some("Own.")).as_deref(),
        Some("Own.")
    );
    assert_eq!(words(Some(" verification "), None), None);
    assert_eq!(
        words(Some("Same."), Some("Same.")).as_deref(),
        Some("Same.")
    );
    assert_eq!(words(Some("Around."), None).as_deref(), Some("Around."));
    assert_eq!(words(Some("  "), Some("Own.")).as_deref(), Some("Own."));
    assert_eq!(words(None, None), None);
}

/// A group that owns anything of its own keeps its heading and inner card:
/// a constraint, a condition on it or on its member, a mark this app
/// doesn't read, a feature, a different time a change applies, being
/// deprecated or needed for setup, a member without a control of its own,
/// or a second member, even one its module hides.
#[test]
fn a_group_that_owns_anything_keeps_its_heading() {
    let member = || json!({"type": "boolean", "title": "Only", "x-ck-apply": "live"});
    let group = |extra: Value, properties: Value| {
        let mut group = json!({"type": "object", "title": "Group", "properties": properties});
        for (name, value) in extra.as_object().unwrap() {
            group[name] = value.clone();
        }
        group
    };
    let cases = [
        ("plain", group(json!({}), json!({"only": member()}))),
        (
            "constraint",
            group(json!({"required": ["only"]}), json!({"only": member()})),
        ),
        (
            "conditional",
            group(
                json!({"x-ck-shown-when": {"setting": "/plain/only", "equals": true}}),
                json!({"only": member()}),
            ),
        ),
        (
            "conditional_member",
            group(
                json!({}),
                json!({"only": {"type": "boolean", "title": "Only",
                    "x-ck-shown-when": {"setting": "/plain/only", "equals": true}}}),
            ),
        ),
        (
            "bounded",
            group(
                json!({"x-ck-bound": "lower_only"}),
                json!({"only": member()}),
            ),
        ),
        (
            "restart",
            group(
                json!({"x-ck-apply": "module_restart"}),
                json!({"only": member()}),
            ),
        ),
        (
            "deprecated",
            group(json!({"deprecated": true}), json!({"only": member()})),
        ),
        (
            "setup",
            group(json!({"x-ck-required": true}), json!({"only": member()})),
        ),
        (
            "list",
            group(
                json!({}),
                json!({"only": {"type": "array", "items": {"type": "string"}}}),
            ),
        ),
        (
            "key",
            group(
                json!({}),
                json!({"only": {"type": "object", "x-ck-kind": "credential_ref"}}),
            ),
        ),
        (
            "hidden_sibling",
            group(
                json!({}),
                json!({"only": member(), "gone": {"type": "boolean", "x-ck-hidden": true}}),
            ),
        ),
        (
            "two",
            group(json!({}), json!({"only": member(), "other": member()})),
        ),
        (
            "hidden_member",
            group(
                json!({}),
                json!({"only": {"type": "boolean", "x-ck-hidden": true}}),
            ),
        ),
    ];
    let mut properties = serde_json::Map::new();
    for (name, value) in &cases {
        properties.insert(
            (*name).to_owned(),
            json!({"type": "object", "title": "Section",
            "properties": {"group": value}}),
        );
    }
    let schema = schema(Value::Object(properties));
    let flat: Vec<&str> = cases
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| only(&schema, &format!("/{name}/group")).is_some())
        .collect();
    assert_eq!(flat, ["plain"]);
}

#[test]
fn only_a_project_s_page_has_a_setting_only_a_project_can_change() {
    let schema = coordination();
    for path in ["/knowhow/semantic_ranking", "/release_branches"] {
        assert!(project_only(&schema, path), "{path}");
        assert!(outside_project(&schema, &Level::User, path), "{path}");
        assert!(outside_project(&schema, &workspace(), path), "{path}");
        assert!(!outside_project(&schema, &project(), path), "{path}");
    }
    // Shared with another level, or changed only under Everywhere, is not
    // a project's alone; nor is a group holding one such setting.
    for path in [
        "/knowhow/provider",
        "/knowhow",
        "/athena/rigor/user_ceiling",
        "/worktrees/root",
    ] {
        assert!(!project_only(&schema, path), "{path}");
        assert!(!outside_project(&schema, &Level::User, path), "{path}");
    }
    // A setting no level may change is no project's.
    let nowhere = self::schema(json!({"locked": {"type": "boolean", "x-ck-layers": []}}));
    assert!(!project_only(&nowhere, "/locked"));
    assert!(!outside_project(&nowhere, &Level::User, "/locked"));
}

/// A group with settings only a project can change among others, and one
/// with nothing else.
fn mixed() -> Schema {
    schema(json!({
        "tools": {
            "type": "object", "title": "Tools", "x-ck-layers": every(),
            "properties": {
                "mixed": {
                    "type": "object", "title": "Mixed", "x-ck-layers": every(),
                    "properties": {
                        "shared": {"type": "integer", "title": "Shared", "x-ck-order": 1,
                            "x-ck-level": "expert"},
                        "pinned": {"type": "integer", "title": "Pinned", "x-ck-order": 2,
                            "x-ck-layers": ["project"], "x-ck-level": "simple"},
                        "inner": {
                            "type": "object", "title": "Inner", "x-ck-order": 3,
                            "properties": {"deep": {"type": "boolean", "title": "Deep",
                                "x-ck-layers": ["project"], "x-ck-level": "simple"}}
                        }
                    }
                },
                "projects": {
                    "type": "object", "title": "Projects", "x-ck-layers": every(),
                    "properties": {
                        "first": {"type": "boolean", "x-ck-layers": ["project"]},
                        "second": {"type": "boolean", "x-ck-layers": ["project"]},
                        "gone": {"type": "boolean", "x-ck-hidden": true}
                    }
                },
                "plain": {"type": "integer", "title": "Plain", "x-ck-level": "simple"}
            }
        }
    }))
}

/// A group whose every shown member only a project can change has no row
/// elsewhere either, at any depth; one with others keeps them, laid out
/// without the rest, so its depth and the count of what other depths add
/// read only what the page shows, and it keeps every declared member when
/// deciding whether it stands in for one.
#[test]
fn a_group_is_laid_out_without_what_only_a_project_changes() {
    let schema = mixed();
    for level in [Level::User, workspace()] {
        assert!(outside_project(&schema, &level, "/tools/projects"));
        assert!(outside_project(&schema, &level, "/tools/mixed/inner"));
        assert!(outside_project(&schema, &level, "/tools/mixed/inner/deep"));
        assert!(!outside_project(&schema, &level, "/tools/mixed"));
        assert!(!outside_project(&schema, &level, "/tools"));
        let trimmed = trimmed_rows(&schema, &level);
        let pointers: Vec<&str> = trimmed.iter().map(|row| row.pointer.as_str()).collect();
        assert_eq!(pointers, ["/tools/mixed"]);
        let members: Vec<&str> = trimmed[0]
            .children
            .iter()
            .map(|child| child.pointer.as_str())
            .collect();
        assert_eq!(members, ["/tools/mixed/shared"]);
        // Laid out as the page shows it, the group is Expert like its one
        // shown member, and Simple shows only Plain and counts the group
        // under Expert.
        let mut sections = form_sections(&schema.fields);
        for section in &mut sections {
            section
                .fields
                .retain(|field| !outside_project(&schema, &level, &field.pointer));
            for field in &mut section.fields {
                if let Some(kept) = trimmed.iter().find(|kept| kept.pointer == field.pointer) {
                    *field = kept;
                }
            }
        }
        let titles: Vec<&str> = depth::shown_rows(&sections[0], Depth::Simple, None)
            .iter()
            .map(|field| field.pointer.as_str())
            .collect();
        assert_eq!(titles, ["/tools/plain"]);
        let left = depth::left_out(&sections, Depth::Simple, None);
        assert_eq!(left.into_iter().collect::<Vec<_>>(), [(Depth::Expert, 1)]);
        // Every declared member counts: the group never stands in for the
        // one member left on this page.
        assert_eq!(single_control(field(&schema, "/tools/mixed")), None);
    }
    assert!(trimmed_rows(&schema, &project()).is_empty());
    assert!(!outside_project(&schema, &project(), "/tools/projects"));
}

/// What a press meets follows the page: no level but a project's draws a
/// setting only a project can change, on its module's page or its own;
/// a search that led to a group drawn as its one setting's row reveals
/// that setting at any depth, and a group of two reveals neither member.
#[test]
fn a_press_and_a_reveal_meet_the_same_rows_the_page_draws() {
    let schema = coordination();
    let value_of = |_: &str| -> Option<Value> { None };
    let sight = |reveal: Option<&'static str>| Sight {
        at: Depth::Simple,
        reveal,
        value_of: &value_of,
    };
    let expert = Sight {
        at: Depth::Expert,
        reveal: None,
        value_of: &value_of,
    };
    let shown = |level: &Level, page: Option<&str>, path: &str, sight: &Sight<'_>| {
        shown_now(&schema, level, page, path, &|_| false, sight)
    };
    for level in [Level::User, workspace()] {
        assert!(!shown(&level, None, "/knowhow/semantic_ranking", &expert));
        assert!(!shown(&level, None, "/release_branches", &expert));
        assert!(!shown(
            &level,
            Some("/release_branches"),
            "/release_branches",
            &expert
        ));
        assert!(!shown(
            &level,
            Some("/release_branches"),
            "/release_branches/0",
            &expert
        ));
    }
    assert!(shown(
        &project(),
        None,
        "/knowhow/semantic_ranking",
        &expert
    ));
    assert!(shown(&project(), None, "/release_branches", &expert));
    assert!(shown(
        &project(),
        Some("/release_branches"),
        "/release_branches/0",
        &expert
    ));

    // At Simple, Verification shows only while a search led to it, and
    // then so does its one setting, which a press reaches.
    let rigor = field(&schema, "/athena/rigor");
    let ceiling = &rigor.children[0];
    assert!(!member_shows(
        &schema,
        "/athena/rigor",
        rigor,
        ceiling,
        &sight(None)
    ));
    assert!(member_shows(
        &schema,
        "/athena/rigor",
        rigor,
        ceiling,
        &sight(Some("/athena/rigor"))
    ));
    assert!(shown(
        &Level::User,
        None,
        "/athena/rigor/user_ceiling",
        &sight(Some("/athena/rigor"))
    ));
    assert!(!shown(
        &Level::User,
        None,
        "/athena/rigor/user_ceiling",
        &sight(None)
    ));
    let cleanup = field(&schema, "/worktrees/cleanup");
    for member in &cleanup.children {
        assert!(
            !member_shows(
                &schema,
                "/worktrees/cleanup",
                cleanup,
                member,
                &sight(Some("/worktrees/cleanup"))
            ),
            "{}",
            member.pointer
        );
    }
}
