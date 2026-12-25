//! Which page a window shows for a setting's own page under a map keyed by
//! project ids: the member's page while it belongs to the proven project
//! the window shows and the level shows its row, else the module's page.
//! The window's history may hold such a page from another project, a
//! higher level or an older schema; going back to it shows the module.

use super::*;
use crate::panes::settings::Page;
use crate::panes::settings::navigation::{kept_page, named_trail, shown_page, trail};

const MAP: &str = "/dreamer/project_settings";
const ENTRY: &str = "/dreamer/project_settings/pj-0123456789abcdef";
const OTHER_BRANCHES: &str = "/dreamer/project_settings/pj-fedcba9876543210/branches";
const MANAGER: &str = "Context and Memory Manager";

fn values(path: &str) -> Page {
    Page::Values(MODULE.into(), path.into())
}

fn module() -> Page {
    Page::Module(MODULE.into())
}

/// The module's page as [`mixed`] declares it, with `change` made to
/// Background maintenance's declaration first.
fn changed(change: impl FnOnce(&mut Value)) -> Schema {
    let mut dreamer = dreamer();
    change(&mut dreamer);
    schema(json!({
        "language":shared(json!({"type":"string", "default":"en", "title":"Language"})),
        "dreamer":dreamer
    }))
}

/// The declaration of one member of each project's entry.
fn member<'v>(dreamer: &'v mut Value, name: &str) -> &'v mut Value {
    &mut dreamer["properties"]["project_settings"]["patternProperties"][PATTERN]["properties"][name]
}

/// Atlas Web's branches page, held in the window's history, then visited
/// again once the window shows another project, also named Atlas Web: the
/// window shows the module's page, whose rows are the other project's own.
/// Nothing under the map shows for the other project, whatever the page:
/// the map itself, an entry, an item of the list.
#[test]
fn a_page_held_for_one_project_shows_the_module_under_a_same_named_other() {
    let schema = mixed();
    let held = values(BRANCHES);
    assert_eq!(
        shown_page(Some(&schema), &held, Some(PROJECT), Depth::Advanced),
        held
    );
    let raw = [
        values(BRANCHES),
        values(MAP),
        values(ENTRY),
        values(&format!("{BRANCHES}/0")),
    ];
    for page in &raw {
        assert_eq!(
            shown_page(Some(&schema), page, Some(OTHER_PROJECT), Depth::Expert),
            module(),
            "{page:?}"
        );
    }
    // The other project's own member's page shows for it.
    assert_eq!(
        shown_page(
            Some(&schema),
            &values(OTHER_BRANCHES),
            Some(OTHER_PROJECT),
            Depth::Advanced
        ),
        values(OTHER_BRANCHES)
    );
    // The module's page the window falls back to lays out the other
    // project's rows, never Atlas Web's.
    let other = Level::Project(OTHER_PROJECT.into());
    let dreamer = section_of(&page(&schema, &other, NAME, Depth::Advanced), "/dreamer");
    assert!(dreamer.contains(&own_row(OTHER_BRANCHES)), "{dreamer:?}");
    assert!(
        dreamer.iter().all(|line| !line.contains(PROJECT)),
        "{dreamer:?}"
    );
    // A window at Everywhere, at a workspace or at a project not proven
    // current has no project: every page under the map shows the module.
    for page in raw.iter().chain([&values(OTHER_BRANCHES)]) {
        assert_eq!(
            shown_page(Some(&schema), page, None, Depth::Expert),
            module(),
            "{page:?}"
        );
    }
}

/// The only way up from a member's page is to the module: by its title, or
/// within the project by the project's own name. Neither the map nor an id
/// is ever a link.
#[test]
fn the_way_back_from_a_member_s_page_leads_to_the_module() {
    let schema = mixed();
    let page = values(BRANCHES);
    assert_eq!(
        named_trail(Some(&schema), MANAGER, &page, NAME)
            .into_iter()
            .map(|crumb| (crumb.title, crumb.page, crumb.entry))
            .collect::<Vec<_>>(),
        [
            (MANAGER.to_owned(), module(), None),
            (NAME.to_owned(), module(), None),
        ]
    );
    for path in [BRANCHES, MAP, ENTRY, OTHER_BRANCHES] {
        let crumbs = trail(Some(&schema), MANAGER, &values(path));
        assert_eq!(crumbs.len(), 1, "{path}");
        assert_eq!(crumbs[0].page, module());
    }
}

/// A member's page shows only at a level that shows its row: from Advanced
/// on, even though nothing declares a level for it, and later where the
/// member declares a stricter one. Going back to it at a plainer level
/// shows the module.
#[test]
fn a_member_s_page_shows_only_at_a_level_its_row_shows_at() {
    let schema = mixed();
    let page = values(BRANCHES);
    assert_eq!(
        shown_page(Some(&schema), &page, Some(PROJECT), Depth::Simple),
        module()
    );
    for at in [Depth::Advanced, Depth::Expert] {
        assert_eq!(
            shown_page(Some(&schema), &page, Some(PROJECT), at),
            page,
            "{at:?}"
        );
    }
    let strict = changed(|dreamer| {
        member(dreamer, "branches")["x-ck-level"] = json!("expert");
    });
    assert_eq!(
        shown_page(Some(&strict), &page, Some(PROJECT), Depth::Advanced),
        module()
    );
    assert_eq!(
        shown_page(Some(&strict), &page, Some(PROJECT), Depth::Expert),
        page
    );
}

/// The member's page held while the map and the member qualified, shown
/// again after the schema stopped letting one of them qualify: the
/// module's page, never the map's editor. A member that still qualifies
/// keeps its own page.
#[test]
fn a_map_or_member_that_stops_qualifying_shows_the_module_instead() {
    let branches = values(BRANCHES);
    let maintenance = values(MAINTENANCE);
    let restart = changed(|dreamer| {
        member(dreamer, "branches")["x-ck-apply"] = json!("restart");
    });
    assert_eq!(
        shown_page(Some(&restart), &branches, Some(PROJECT), Depth::Expert),
        module()
    );
    assert_eq!(
        shown_page(Some(&restart), &maintenance, Some(PROJECT), Depth::Expert),
        maintenance,
        "the sibling still qualifies"
    );
    let shared_map = changed(|dreamer| {
        dreamer["properties"]["project_settings"]["x-ck-layers"] = json!(["user", "project"]);
    });
    let two_patterns = changed(|dreamer| {
        let map = &mut dreamer["properties"]["project_settings"]["patternProperties"];
        map["^pj-[0-9a-f]+$"] = map[PATTERN].clone();
    });
    for (case, schema) in [("shared map", shared_map), ("two patterns", two_patterns)] {
        for page in [&branches, &maintenance] {
            assert_eq!(
                shown_page(Some(&schema), page, Some(PROJECT), Depth::Expert),
                module(),
                "{case} {page:?}"
            );
        }
    }
}

/// A page the window held while the map was marked goes to the module's
/// page once a new schema drops the mark, so a project's member never
/// turns into an ordinary map's page. A schema that never marked the map
/// keeps the ordinary handling for every page under it.
#[test]
fn losing_the_mark_sends_a_held_page_to_the_module_but_an_unmarked_map_keeps_its_pages() {
    let marked = mixed();
    let unmarked = changed(|dreamer| {
        let map = dreamer["properties"]["project_settings"]
            .as_object_mut()
            .unwrap();
        map.shift_remove("x-ck-key-kind");
    });
    for path in [BRANCHES, MAP, ENTRY, OTHER_BRANCHES] {
        let page = values(path);
        assert_eq!(kept_page(&marked, &unmarked, &page), module(), "{path}");
        // Never marked: the page is an ordinary map's, kept as it was.
        assert_eq!(kept_page(&unmarked, &unmarked, &page), page, "{path}");
        assert_eq!(
            shown_page(Some(&unmarked), &page, None, Depth::Simple),
            page,
            "{path}"
        );
        // Still marked: whether it shows is the page check's to say.
        assert_eq!(kept_page(&marked, &marked, &page), page, "{path}");
    }
    // Gaining the mark keeps the page for the page check, which refuses
    // the map's own path.
    assert_eq!(kept_page(&unmarked, &marked, &values(MAP)), values(MAP));
    assert_eq!(
        shown_page(Some(&marked), &values(MAP), Some(PROJECT), Depth::Expert),
        module()
    );
    // Pages elsewhere in the module are never touched.
    for page in [module(), values("/language")] {
        assert_eq!(kept_page(&marked, &unmarked, &page), page);
    }
}

/// Going back to the same project's member page while it still shows at
/// the window's level keeps the very page, so the window comes back to the
/// row and the scroll it left. Other pages, and a page whose module's
/// schema isn't read, are kept as they are.
#[test]
fn the_same_project_s_member_page_and_other_pages_are_kept() {
    let schema = mixed();
    for page in [values(BRANCHES), values(MAINTENANCE)] {
        assert_eq!(
            shown_page(Some(&schema), &page, Some(PROJECT), Depth::Advanced),
            page
        );
    }
    for page in [
        values("/language"),
        values("/dreamer/tasks"),
        module(),
        Page::Appearance,
    ] {
        assert_eq!(
            shown_page(Some(&schema), &page, Some(OTHER_PROJECT), Depth::Simple),
            page
        );
    }
    assert_eq!(
        shown_page(None, &values(MAP), None, Depth::Simple),
        values(MAP)
    );
}
