//! The Skills page of an existing Alfonso as one list, and what its rows say.

use super::*;
use crate::panes::persona_config::{
    Context, FROM_PERSONA, OTHER_SKILLS, Save, Section, Tab, diff, sections,
};
use crate::wire::agent_configuration::configuration_reply;
use crate::wire::health::ModuleNames;

/// The same skill in both of the older lists, with checks that disagree.
const BOTH: &str = "synthetic:both";

/// The body of a reply that carries the two older lists of skills, which
/// disagree about [`BOTH`], beside `inventory`, or without one.
fn with_older_lists(inventory: Option<Value>) -> Vec<u8> {
    let older = |id: &str, checked: bool, delivery: &str| {
        json!({
            "id": id, "title": "Older synthetic skill", "need": "optional",
            "checked": checked, "locked": false, "delivery": delivery,
            "deliveries": ["pinned", "search"],
        })
    };
    let mut result = json!({
        "persona": {"id": "synthetic"}, "revision": 1,
        "capabilities": [{
            "tag": "toolbox", "title": "Toolbox", "checked": true, "locked": false,
            "need": "optional", "delivery": "direct", "deliveries": ["direct"],
            "state": "served", "candidates": [],
            "tools": [{"name": "one_tool", "unticked": false}],
        }],
        "flows": [],
        "skills": [older(BOTH, true, "pinned")],
        "other": {
            "capabilities": [], "flows": [],
            "skills": [older(BOTH, false, "search"), older(TWO, false, "search")],
        },
    });
    if let Some(inventory) = inventory {
        result["skillInventory"] = inventory;
    }
    serde_json::to_vec(&json!({"result": result})).unwrap()
}

/// The sections with checks that the Skills tab groups the older lists in.
fn older_sections(draft: &Draft) -> Vec<Section> {
    sections(
        Tab::Skills,
        draft,
        &Context {
            name: "Mae",
            names: &ModuleNames::default(),
            runs: &|_| None,
            templates: &[],
            opened: &BTreeSet::new(),
            save: &Save::default(),
        },
    )
}

/// The skills stand in the order they came, whatever their source and
/// whatever the persona asks: one list with no headings and no checks.
#[test]
fn the_rows_are_one_list_in_the_supplied_order() {
    let rows = [
        ("synthetic:d", "shared", json!("optional")),
        ("synthetic:a", "plugin_package", json!("mandatory")),
        ("synthetic:c", "project", json!(null)),
        ("synthetic:b", "package", json!("recommended")),
        ("synthetic:e", "shared", json!("mandatory")),
    ];
    let ids: Vec<&str> = rows.iter().map(|(id, _, _)| *id).collect();
    let rows = rows.clone().map(|(id, kind, need)| {
        skill(json!({
            "id": id, "personaNeed": need,
            "source": {"kind": kind, "label": "Synthetic source"},
        }))
    });
    let mut draft = draft(&rows);
    let shown = |draft: &Draft| -> Vec<String> {
        draft.skill_rows().map(|row| row.skill.id.clone()).collect()
    };
    assert_eq!(shown(&draft), ids);
    assert!(older_sections(&draft).is_empty());
    // A choice moves no row.
    assert!(draft.pick_skill("synthetic:e", OFF));
    assert_eq!(shown(&draft), ids);
}

/// A plugin's guide is a row like any other. A choice for it says nothing
/// of a skill of the same title from the same plugin.
#[test]
fn a_plugins_guide_is_an_ordinary_row() {
    let from_plugin = |id: &str| {
        skill(json!({
            "id": id, "title": "Synthetic guide",
            "source": {"kind": "plugin_package", "label": "Synthetic plugin"},
        }))
    };
    let mut draft = draft(&[from_plugin(ONE), from_plugin(TWO)]);
    assert!(draft.pick_skill(ONE, PINNED));
    assert_eq!(sent(&draft), only("pinned"));
    assert_eq!(row(&draft, ONE).selected, Some(PINNED));
    let sibling = row(&draft, TWO);
    assert_eq!((sibling.selected, sibling.pending), (Some(SEARCH), None));
}

/// A row that can't be read is left out of the list, and nothing is made of
/// its absence: no choice for it, and no change.
#[test]
fn a_skill_left_out_of_the_list_is_never_changed() {
    let unreadable = skill(json!({"id": TWO, "title": ""}));
    let mut draft = Draft::new(read(1, inventory(&[skill(json!({})), unreadable])));
    assert_eq!(draft.skill_rows().count(), 1);
    assert!(!draft.pick_skill(TWO, OFF));
    assert!(!draft.reset_skill(TWO));
    assert!(!draft.dirty());
    assert!(draft.pick_skill(ONE, OFF));
    assert_eq!(sent(&draft), only("off"));
}

#[test]
fn a_row_says_once_what_the_persona_asks() {
    for (need, named, unnamed) in [
        (
            json!("recommended"),
            Some("Recommended by Synthetic persona"),
            Some("Recommended by the persona"),
        ),
        (
            json!("mandatory"),
            Some("Required by Synthetic persona"),
            Some("Required by the persona"),
        ),
        (json!("optional"), None, None),
        (json!("synthetic_new_need"), None, None),
        (json!(7), None, None),
        (json!(null), None, None),
    ] {
        let draft = draft(&[skill(json!({"personaNeed": need}))]);
        let shown = row(&draft, ONE);
        let note = |persona| shown.persona_note(persona);
        assert_eq!(note(Some("Synthetic persona")).as_deref(), named, "{need}");
        assert_eq!(note(None).as_deref(), unnamed, "{need}");
        assert_eq!(note(Some(" ")).as_deref(), unnamed, "{need}");
    }
}

/// Where older saved choices disagree, the row says why, shows the choice
/// in effect, here Off, and offers to keep it, whatever the persona asks.
#[test]
fn a_conflict_is_explained_whatever_the_persona_asks() {
    for need in ["optional", "recommended", "mandatory", "synthetic_new_need"] {
        let draft = draft(&[skill(json!({
            "personaNeed": need, "override": "search", "effective": "off",
            "reasonCode": "conflicting_choices", "reason": "Synthetic conflict reason",
        }))]);
        let shown = row(&draft, ONE);
        assert_eq!(
            shown.skill.reason.as_deref(),
            Some("Synthetic conflict reason"),
            "{need}"
        );
        assert_eq!(shown.selected, Some(OFF), "{need}");
        assert_eq!(shown.enabled, [true; 3], "{need}");
        assert_eq!(shown.action, Some(SkillAction::Keep(OFF)), "{need}");
    }
}

#[test]
fn a_row_says_where_its_shortcut_in_the_prompt_stands() {
    let unknown = Some("Couldn\u{2019}t check whether the prompt has its shortcut.");
    for (state, words) in [
        (json!("absent"), None),
        (json!("present"), None),
        (
            json!("pending_add"),
            Some("Waiting to add the shortcut to the prompt."),
        ),
        (
            json!("pending_remove"),
            Some("Waiting to remove the shortcut from the prompt."),
        ),
        (json!("unknown"), unknown),
        (json!("synthetic_new_state"), unknown),
        (json!(7), unknown),
        (json!(null), unknown),
    ] {
        let mut draft = draft(&[skill(json!({"pinState": state}))]);
        assert_eq!(row(&draft, ONE).prompt_status(), words, "{state}");
        assert!(draft.pick_skill(ONE, OFF), "{state}: it locks nothing");
    }
    let nothing_known = draft(&[skill(json!({
        "effective": null, "allowed": [], "pinState": "unknown",
        "reasonCode": "source_unavailable", "reason": "Synthetic reason",
    }))]);
    let shown = row(&nothing_known, ONE);
    assert!(shown.unavailable);
    assert_eq!(shown.prompt_status(), None, "said once, by its reason");
}

/// A shortcut still in the running prompt gives no access. The row reads as
/// it would without one: off, or not to be used at all.
#[test]
fn a_shortcut_waiting_to_go_gives_no_access() {
    for over in [
        json!({"override": "off", "effective": "off"}),
        json!({
            "override": "pinned", "effective": null, "allowed": [],
            "reasonCode": "permission_required",
        }),
    ] {
        let mut leaving = over.clone();
        leaving["pinState"] = json!("pending_remove");
        let (gone, leaving) = (draft(&[skill(over)]), draft(&[skill(leaving)]));
        let (gone, leaving) = (row(&gone, ONE), row(&leaving, ONE));
        assert!(leaving.prompt_status().is_some());
        assert!(matches!(leaving.selected, None | Some(OFF)));
        let facts = |row: &SkillRow<'_>| {
            (
                (row.locked, row.unavailable, row.selected, row.enabled),
                (row.reset_to, row.action, row.saved),
            )
        };
        assert_eq!(facts(&leaving), facts(&gone));
    }
}

/// An existing Alfonso's skills come from the inventory alone. Without one,
/// or with one that can't be read, the older lists of the same reply stand
/// in for nothing: they give no row, and even two that disagree about one
/// skill give no change. The tools still save, and that Save says nothing
/// of skills.
#[test]
fn the_older_lists_never_reach_an_existing_alfonso() {
    let listed = inventory(&[skill(json!({}))]);
    for (inventory, rows) in [
        (Some(listed), 1),
        (None, 0),
        (Some(json!(null)), 0),
        (Some(json!("synthetic, not an inventory")), 0),
    ] {
        let what = format!("{inventory:?}");
        let read = agent_configuration_reply(Ok(with_older_lists(inventory))).unwrap();
        assert!(diff(&read, &read).is_empty(), "{what}");
        let mut draft = Draft::new(read);
        assert_eq!(draft.skill_rows().count(), rows, "{what}");
        assert!(older_sections(&draft).is_empty(), "{what}");
        assert!(!draft.toggle(&Item::skill(BOTH), false), "{what}");
        assert!(!draft.pick_skill(BOTH, OFF), "{what}");
        assert!(!draft.dirty(), "{what}");

        assert!(draft.toggle_tool("toolbox", "one_tool"), "{what}");
        assert!(draft.skill_changes().is_empty(), "{what}");
        let (_, request) = Save::default()
            .request_batch("agent", &draft.batch().unwrap(), || "key".into())
            .unwrap();
        assert_eq!(
            request.params(),
            &json!({
                "agentId": "agent", "expectedRevision": 1, "requestKey": "key",
                "changes": [{
                    "kind": "capability", "id": "toolbox",
                    "unticked_tools": ["one_tool"],
                }],
            }),
            "{what}"
        );
    }
}

/// Before a hire the older lists are the persona's, shown under their two
/// headings with their checks. A skill they list twice and disagree about
/// reads as no change, and takes none: a change by its id could mean either
/// row. The skill listed once beside it changes as ever.
#[test]
fn a_skill_a_persona_lists_twice_makes_no_change() {
    let body = with_older_lists(Some(inventory(&[skill(json!({}))])));
    let read = configuration_reply(Ok(body)).unwrap();
    assert!(diff(&read, &read).is_empty());
    let mut draft = Draft::new(read);
    assert_eq!(draft.skill_rows().count(), 0, "a persona has no inventory");
    let shown = older_sections(&draft);
    let headings: Vec<(&str, usize)> = shown
        .iter()
        .map(|section| (section.title.as_str(), section.rows.len()))
        .collect();
    assert_eq!(headings, [(FROM_PERSONA, 1), (OTHER_SKILLS, 2)]);

    assert!(!draft.toggle(&Item::skill(BOTH), false));
    assert_eq!(older_sections(&draft), shown);
    assert!(!draft.dirty());
    assert!(draft.toggle(&Item::skill(TWO), false));
    let changed: Vec<String> = draft.changes().into_iter().map(|one| one.id).collect();
    assert_eq!(changed, [TWO]);
}
