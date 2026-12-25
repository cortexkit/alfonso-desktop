//! Every skill row here is synthetic: no reply of Agent Coordination's that
//! carries a skill inventory has been recorded yet.

use serde_json::{Value, json};

use super::*;
use crate::panes::persona_config::Item;
use crate::wire::agent_configuration::agent_configuration_reply;

mod list;
mod rebase;
mod save;

const ONE: &str = "synthetic:one";
const TWO: &str = "synthetic:two";

const OFF: SkillMode = SkillMode::Off;
const SEARCH: SkillMode = SkillMode::Search;
const PINNED: SkillMode = SkillMode::Pinned;

/// The skill [`ONE`], which follows its default, Search, and may be given
/// any choice, with the members of `over` in place of its own.
fn skill(over: Value) -> Value {
    let mut row = json!({
        "id": ONE, "title": "Synthetic skill",
        "source": {"kind": "shared", "label": "Synthetic source"},
        "effective": "search", "default": "search", "override": null,
        "allowed": ["off", "search", "pinned"], "pinState": "absent",
    });
    for (name, value) in over.as_object().unwrap() {
        row[name] = value.clone();
    }
    row
}

/// A skill whose saved pin is over the limit, as Agent Coordination's
/// contract gives one.
fn over_limit(over: Value) -> Value {
    let mut row = skill(json!({
        "override": "pinned", "allowed": ["off", "search"],
        "reasonCode": "pin_limit", "reason": "Synthetic limit reason",
    }));
    for (name, value) in over.as_object().unwrap() {
        row[name] = value.clone();
    }
    row
}

/// The read of an Alfonso with one tool and `inventory` as its skills.
fn read(revision: u64, inventory: Value) -> Configuration {
    let reply = json!({"result": {
        "persona": {"id": "synthetic"}, "revision": revision,
        "capabilities": [{
            "tag": "toolbox", "title": "Toolbox", "checked": true, "locked": false,
            "need": "optional", "delivery": "direct", "deliveries": ["direct"],
            "state": "served", "candidates": [],
            "tools": [{"name": "one_tool", "unticked": false}],
        }],
        "flows": [], "skillInventory": inventory,
    }});
    agent_configuration_reply(Ok(serde_json::to_vec(&reply).unwrap())).unwrap()
}

fn inventory(rows: &[Value]) -> Value {
    json!({"revision": "synthetic-1", "items": rows, "unavailableSources": []})
}

fn draft(rows: &[Value]) -> Draft {
    let draft = Draft::new(read(1, inventory(rows)));
    assert_eq!(draft.skill_rows().count(), rows.len(), "every row was read");
    draft
}

fn row<'a>(draft: &'a Draft, id: &str) -> SkillRow<'a> {
    draft.skill_rows().find(|row| row.skill.id == id).unwrap()
}

/// The skill changes Save would send, as they go out.
fn sent(draft: &Draft) -> Value {
    serde_json::to_value(draft.skill_changes()).unwrap()
}

/// The one change that gives the skill [`ONE`] the choice `delivery`.
fn only(delivery: &str) -> Value {
    json!([{"kind": "skill", "id": ONE, "delivery": delivery}])
}

/// A skill the person can't change shows a lock and what it stands at, and
/// ignores every pick and a Reset, whatever makes it fixed. The same row
/// without that takes both.
#[test]
fn a_fixed_row_ignores_a_pick_and_a_reset() {
    let open = json!({"override": "off", "effective": "off"});
    let mut control = draft(&[skill(open.clone())]);
    assert!(!row(&control, ONE).locked);
    assert!(control.pick_skill(ONE, PINNED));
    assert!(control.reset_skill(ONE));
    assert_eq!(sent(&control), only("default"));

    let shown_off = Some(OFF);
    for (fixed, selected) in [
        (json!({"reasonCode": "persona_required"}), shown_off),
        (json!({"reasonCode": "permission_required"}), shown_off),
        (json!({"reasonCode": "not_installed"}), shown_off),
        (json!({"reasonCode": "source_unavailable"}), shown_off),
        (json!({"reasonCode": "synthetic_new_code"}), shown_off),
        (json!({"reasonCode": 7}), shown_off),
        (json!({"allowed": []}), shown_off),
        (json!({"allowed": ["synthetic_new_word"]}), shown_off),
        (json!({"allowed": null}), shown_off),
        (json!({"effective": null}), None),
        (json!({"effective": "synthetic_new_word"}), None),
        (json!({"default": "synthetic_new_word"}), None),
        (json!({"override": "synthetic_new_word"}), None),
    ] {
        let mut held = open.clone();
        for (name, value) in fixed.as_object().unwrap() {
            held[name] = value.clone();
        }
        let mut draft = draft(&[skill(held)]);
        for mode in SKILL_MODES {
            assert!(!draft.pick_skill(ONE, mode), "{fixed}: {mode:?}");
            for action in [SkillAction::UseSearch, SkillAction::Keep(mode)] {
                assert!(!draft.confirm_skill(ONE, action), "{fixed}: {action:?}");
            }
        }
        assert!(!draft.reset_skill(ONE), "{fixed}");
        assert_eq!(sent(&draft), json!([]), "{fixed}");
        let shown = row(&draft, ONE);
        assert!(shown.locked, "{fixed}");
        assert_eq!(shown.selected, selected, "{fixed}");
        assert_eq!(shown.unavailable, selected.is_none(), "{fixed}");
        assert_eq!(shown.enabled, [false; 3], "{fixed}");
        assert_eq!((shown.reset_to, shown.action), (None, None), "{fixed}");
        assert_eq!(shown.skill.reason, None, "no reason is made up");
    }
}

/// Following the default, a persona that requires the skill, saved choices
/// that disagree and a pin over the limit lock nothing by themselves.
#[test]
fn an_open_row_takes_the_picks_it_offers() {
    for open in [
        skill(json!({})),
        skill(json!({"override": null, "personaNeed": "mandatory"})),
        skill(json!({"override": "pinned", "effective": "pinned"})),
        skill(json!({"reasonCode": "conflicting_choices"})),
        over_limit(json!({})),
    ] {
        let mut draft = draft(std::slice::from_ref(&open));
        assert!(!row(&draft, ONE).locked, "{open}");
        assert!(draft.pick_skill(ONE, OFF), "{open}");
        assert_eq!(row(&draft, ONE).selected, Some(OFF), "{open}");
        assert_eq!(sent(&draft), only("off"), "{open}");
    }
}

/// A choice the row doesn't offer is refused before any other rule, so what
/// already waits for Save stays: here Pinned is also the saved choice,
/// which would otherwise undo the change waiting.
#[test]
fn a_pick_outside_the_offer_leaves_what_waits_alone() {
    let mut draft = draft(&[skill(json!({
        "override": "pinned", "effective": "pinned", "allowed": ["off", "search"],
    }))]);
    assert_eq!(row(&draft, ONE).enabled, [true, true, false]);
    assert!(!draft.pick_skill(ONE, PINNED));
    assert!(draft.pick_skill(ONE, OFF));
    assert!(!draft.pick_skill(ONE, PINNED));
    assert_eq!(sent(&draft), only("off"));
    assert!(!draft.pick_skill("synthetic:not-listed", OFF));
    assert_eq!(sent(&draft), only("off"));
}

/// Here the saved choice isn't the one in effect, so no other rule would
/// hold the press back.
#[test]
fn pressing_the_selected_choice_with_nothing_waiting_changes_nothing() {
    let mut draft = draft(&[skill(json!({"override": "pinned", "effective": "search"}))]);
    assert_eq!(row(&draft, ONE).selected, Some(SEARCH));
    assert!(!draft.pick_skill(ONE, SEARCH));
    assert_eq!(sent(&draft), json!([]));
    // With a change waiting, the same pick is one like any other.
    assert!(draft.pick_skill(ONE, OFF));
    assert!(draft.pick_skill(ONE, SEARCH));
    assert_eq!(sent(&draft), only("search"));
}

/// Such a skill has no saved choice, and a pick that agrees with its
/// default saves none.
#[test]
fn picking_the_choice_a_skill_already_follows_leaves_it_following() {
    let mut draft = draft(&[skill(json!({"override": null}))]);
    assert!(!draft.pick_skill(ONE, SEARCH));
    assert!(draft.pick_skill(ONE, OFF));
    assert_eq!(sent(&draft), only("off"));
    assert!(draft.pick_skill(ONE, SEARCH));
    assert_eq!(row(&draft, ONE).pending, None);
    assert_eq!(sent(&draft), json!([]));
}

/// The saved choice needs no saving again.
#[test]
fn picking_the_saved_choice_again_undoes_the_change() {
    let mut draft = draft(&[skill(json!({"override": "off", "effective": "off"}))]);
    assert!(draft.pick_skill(ONE, PINNED));
    assert_eq!(sent(&draft), only("pinned"));
    assert!(draft.pick_skill(ONE, OFF));
    assert_eq!(row(&draft, ONE).pending, None);
    assert_eq!(sent(&draft), json!([]));
}

/// A pick that matches the default is saved too when another choice is
/// saved now: it is the person's own, not the default.
#[test]
fn any_other_offered_pick_waits_for_save() {
    let mut draft = draft(&[
        skill(json!({"override": "off", "effective": "off"})),
        skill(json!({"id": TWO})),
    ]);
    assert!(draft.pick_skill(ONE, SEARCH));
    assert!(!draft.pick_skill(ONE, SEARCH), "it waits already");
    assert!(draft.pick_skill(TWO, PINNED));
    let shown = row(&draft, ONE);
    assert_eq!(shown.selected, Some(SEARCH));
    assert_eq!(shown.pending, Some(SkillDelivery::Mode(SEARCH)));
    assert_eq!(
        sent(&draft),
        json!([
            {"kind": "skill", "id": ONE, "delivery": "search"},
            {"kind": "skill", "id": TWO, "delivery": "pinned"},
        ])
    );
}

/// The batch goes by the read as it stands, not by what the row took when
/// the person picked.
#[test]
fn a_change_the_read_doesnt_allow_is_never_sent() {
    let pinned = SkillDelivery::Mode(PINNED);
    for (row, delivery, allowed) in [
        (skill(json!({})), pinned, true),
        (skill(json!({"allowed": ["off", "search"]})), pinned, false),
        (skill(json!({"reasonCode": "not_installed"})), pinned, false),
        (over_limit(json!({})), pinned, false),
        (
            skill(json!({"override": "off"})),
            SkillDelivery::Default,
            true,
        ),
        (
            skill(json!({"override": null})),
            SkillDelivery::Default,
            false,
        ),
    ] {
        let mut draft = draft(std::slice::from_ref(&row));
        let inventory = draft.read.skill_inventory.clone().unwrap();
        let skill = &inventory.items[0];
        assert!(draft.skills.set(&inventory, skill, Some(delivery)));
        assert_eq!(
            draft.skill_changes().len(),
            usize::from(allowed),
            "{row}: {delivery:?}"
        );
        assert_eq!(
            draft.skill_rows().next().unwrap().pending.is_some(),
            allowed
        );
    }
}

/// A Reset takes the saved choice away, even one equal to the default, and
/// shows the default as picked where the row offers it.
#[test]
fn a_reset_goes_back_to_the_default() {
    let mut same = draft(&[skill(json!({"override": "search"}))]);
    assert_eq!(row(&same, ONE).reset_to, Some(SEARCH));
    assert!(same.reset_skill(ONE));
    assert!(!same.reset_skill(ONE), "it waits already");
    assert_eq!(sent(&same), only("default"));
    let shown = row(&same, ONE);
    assert_eq!((shown.selected, shown.default), (Some(SEARCH), None));
    assert_eq!(shown.reset_to, None, "no second Reset is offered");

    // The default isn't among the choices offered: nothing is picked, and
    // the default is there to name.
    let mut unoffered = draft(&[skill(json!({
        "override": "off", "effective": "off", "default": "pinned",
        "allowed": ["off", "search"],
    }))]);
    assert_eq!(row(&unoffered, ONE).default, None, "not before the Reset");
    assert!(unoffered.pick_skill(ONE, SEARCH));
    assert_eq!(
        row(&unoffered, ONE).reset_to,
        Some(PINNED),
        "a pick waiting leaves the Reset offered"
    );
    assert!(unoffered.reset_skill(ONE));
    let shown = row(&unoffered, ONE);
    assert_eq!((shown.selected, shown.default), (None, Some(PINNED)));
    assert!(!shown.unavailable && !shown.locked);
    assert_eq!(sent(&unoffered), only("default"));
    // A pick after it follows the same rules as before: the saved choice
    // undoes it, any other replaces it.
    assert!(unoffered.pick_skill(ONE, OFF));
    assert_eq!(sent(&unoffered), json!([]));
    assert!(unoffered.reset_skill(ONE));
    assert!(unoffered.pick_skill(ONE, SEARCH));
    assert_eq!(sent(&unoffered), only("search"));
}

/// A skill with no saved choice has nothing to take away.
#[test]
fn a_skill_that_follows_its_default_offers_no_reset() {
    let mut draft = draft(&[skill(json!({"override": null}))]);
    assert_eq!(row(&draft, ONE).reset_to, None);
    assert!(!draft.reset_skill(ONE));
    assert!(draft.pick_skill(ONE, OFF));
    assert_eq!(row(&draft, ONE).reset_to, None, "nor while a pick waits");
    assert!(!draft.reset_skill(ONE));
    assert_eq!(sent(&draft), only("off"));
}

/// Search is in effect but Pinned is what is saved: the row says both,
/// and offers to save Search until exactly that waits.
#[test]
fn a_pin_over_the_limit_offers_to_save_search_in_its_place() {
    let mut draft = draft(&[over_limit(json!({}))]);
    let use_search = SkillAction::UseSearch;
    let shown = row(&draft, ONE);
    assert_eq!((shown.selected, shown.saved), (Some(SEARCH), Some(PINNED)));
    assert_eq!(
        shown.skill.reason.as_deref(),
        Some("Synthetic limit reason")
    );
    assert_eq!(shown.enabled, [true, true, false]);
    assert_eq!(shown.action, Some(use_search));
    assert_eq!(sent(&draft), json!([]));

    assert!(draft.confirm_skill(ONE, use_search));
    assert!(!draft.confirm_skill(ONE, use_search), "it waits already");
    assert_eq!(sent(&draft), only("search"));
    let shown = row(&draft, ONE);
    assert_eq!((shown.selected, shown.saved), (Some(SEARCH), Some(PINNED)));
    assert_eq!(shown.action, None);
    assert!(!draft.pick_skill(ONE, PINNED));
    assert_eq!(sent(&draft), only("search"), "Pinned undoes nothing here");

    // A Reset goes to the default, not to Search, even where the default is
    // Search: then Search is still not what is saved.
    assert!(draft.reset_skill(ONE));
    assert_eq!(sent(&draft), only("default"));
    let shown = row(&draft, ONE);
    assert_eq!((shown.selected, shown.saved), (Some(SEARCH), Some(PINNED)));
    assert_eq!(shown.action, Some(use_search));
    assert!(draft.confirm_skill(ONE, use_search));
    assert_eq!(sent(&draft), only("search"));

    assert!(draft.pick_skill(ONE, OFF));
    let shown = row(&draft, ONE);
    assert_eq!((shown.selected, shown.saved), (Some(OFF), Some(PINNED)));
    assert_eq!(shown.action, Some(use_search));
    assert!(draft.confirm_skill(ONE, use_search));
    assert_eq!(sent(&draft), only("search"));
}

/// Pressing the choice shown as picked is a change here, unlike elsewhere:
/// Pinned is what is saved.
#[test]
fn picking_search_over_a_pin_past_the_limit_is_a_change() {
    let mut draft = draft(&[over_limit(json!({}))]);
    assert!(draft.pick_skill(ONE, SEARCH));
    assert_eq!(sent(&draft), only("search"));
}

/// What the row offers still decides: no Off, or no Search to confirm,
/// where it isn't offered, and never Pinned, not even from a reply that
/// contradicts itself by listing it.
#[test]
fn a_pin_over_the_limit_takes_only_what_is_offered() {
    let mut no_off = draft(&[over_limit(json!({"allowed": ["search"]}))]);
    assert_eq!(row(&no_off, ONE).enabled, [false, true, false]);
    assert!(!no_off.pick_skill(ONE, OFF));
    assert_eq!(sent(&no_off), json!([]));

    let mut no_search = draft(&[over_limit(json!({"allowed": ["off"]}))]);
    assert_eq!(row(&no_search, ONE).action, None);
    assert!(!no_search.confirm_skill(ONE, SkillAction::UseSearch));
    assert!(!no_search.pick_skill(ONE, SEARCH));
    assert_eq!(sent(&no_search), json!([]));

    let mut contradictory = draft(&[over_limit(json!({
        "allowed": ["off", "search", "pinned"],
    }))]);
    assert_eq!(row(&contradictory, ONE).enabled, [true, true, false]);
    assert!(contradictory.pick_skill(ONE, OFF));
    assert!(!contradictory.pick_skill(ONE, PINNED));
    assert_eq!(sent(&contradictory), only("off"));
}

/// Search standing in for the pin is never saved by itself: not by
/// showing the page, a read that finds the skills as they were, a change to
/// another skill or to a tool.
#[test]
fn a_pin_over_the_limit_stays_saved_until_the_person_changes_it() {
    let rows = [over_limit(json!({})), skill(json!({"id": TWO}))];
    let mut draft = draft(&rows);
    assert!(draft.pick_skill(TWO, OFF));
    assert!(draft.toggle_tool("toolbox", "one_tool"));
    assert_eq!(draft.skill_rows().count(), 2);
    assert!(draft.reread(read(2, inventory(&rows))));
    assert_eq!(draft.changes().len(), 1, "the tool's change");
    assert_eq!(
        sent(&draft),
        json!([{"kind": "skill", "id": TWO, "delivery": "off"}])
    );
    assert_eq!(row(&draft, ONE).pending, None);
}

/// Older saved choices disagree, and Agent Coordination says which is
/// in effect. Keeping that one is a change to save, under the row's own id;
/// so is every other choice offered, the one the row calls saved included.
#[test]
fn a_conflict_is_settled_by_any_offered_choice() {
    let conflict = |over: Value| {
        let mut row = skill(json!({
            "override": "search", "effective": "off", "reasonCode": "conflicting_choices",
            "reason": "Synthetic conflict reason",
        }));
        for (name, value) in over.as_object().unwrap() {
            row[name] = value.clone();
        }
        row
    };
    let keep_off = SkillAction::Keep(OFF);
    let mut settled = draft(&[conflict(json!({}))]);
    let shown = row(&settled, ONE);
    assert_eq!((shown.selected, shown.action), (Some(OFF), Some(keep_off)));
    assert_eq!(
        shown.skill.reason.as_deref(),
        Some("Synthetic conflict reason")
    );
    assert_eq!(sent(&settled), json!([]), "showing it settles nothing");
    // A control drawn while another choice was in effect.
    assert!(!settled.confirm_skill(ONE, SkillAction::Keep(SEARCH)));
    assert!(!settled.confirm_skill(ONE, SkillAction::UseSearch));
    assert_eq!(sent(&settled), json!([]));

    assert!(settled.confirm_skill(ONE, keep_off));
    assert!(!settled.confirm_skill(ONE, keep_off), "it waits already");
    assert_eq!(sent(&settled), only("off"));
    assert_eq!(row(&settled, ONE).action, None);
    for (mode, word) in [(SEARCH, "search"), (PINNED, "pinned"), (OFF, "off")] {
        assert!(settled.pick_skill(ONE, mode), "{mode:?}");
        assert_eq!(sent(&settled), only(word));
        assert_eq!(row(&settled, ONE).action, (mode != OFF).then_some(keep_off));
    }

    // The choice in effect, picked with nothing waiting: the saved one and
    // the followed one alike are otherwise no change.
    for stored in [json!("search"), json!("off"), json!(null)] {
        let mut pressed = draft(&[conflict(json!({"override": stored}))]);
        assert!(pressed.pick_skill(ONE, OFF), "{stored}");
        assert_eq!(sent(&pressed), only("off"), "{stored}");
    }

    let mut unoffered = draft(&[conflict(json!({"allowed": ["search"]}))]);
    assert_eq!(row(&unoffered, ONE).selected, Some(OFF));
    assert_eq!(row(&unoffered, ONE).action, None);
    assert!(!unoffered.confirm_skill(ONE, keep_off));
    assert_eq!(sent(&unoffered), json!([]));
}

/// What the person picks stays beside the read, which goes on saying each
/// thing about the skill as it came, and one skill's change says nothing
/// about another's.
#[test]
fn a_change_waits_beside_the_read_and_leaves_it_as_it_came() {
    let before = read(
        1,
        inventory(&[
            skill(json!({
                "override": "pinned", "effective": "pinned", "default": "off",
                "allowed": ["search", "pinned"], "pinState": "pending_add",
            })),
            skill(json!({"id": TWO})),
        ]),
    );
    let mut draft = Draft::new(before.clone());
    assert!(draft.pick_skill(ONE, SEARCH));
    assert_eq!(draft.read(), &before);
    assert_eq!(draft.edited().skill_inventory, before.skill_inventory);
    assert!(
        draft.changes().is_empty(),
        "no checked change stands for it"
    );
    let shown = row(&draft, ONE);
    assert_eq!(shown.selected, Some(SEARCH));
    assert_eq!(effective(shown.skill), Some(PINNED));
    assert_eq!(saved(shown.skill), Some(PINNED));
    assert_eq!(shown.skill.default.known(), Some(OFF));
    assert_eq!(shown.skill.allowed, BTreeSet::from([SEARCH, PINNED]));
    assert_eq!(shown.skill.reason_code, None);
    assert_eq!(shown.skill.pin_state, SkillPinState::PendingAdd);
    assert_eq!(row(&draft, TWO).pending, None);
}

/// A choice was made against one inventory and is never sent against
/// another: a read with a different one, none, or one that can't be read
/// forgets every skill change, and the page says so. A read that finds the
/// same inventory keeps them, and a tool's change outlives them all.
#[test]
fn a_read_with_another_inventory_forgets_the_skill_changes() {
    let same = inventory(&[skill(json!({}))]);
    let mut newer = same.clone();
    newer["revision"] = json!("synthetic-2");
    for (inventory, kept) in [
        (same.clone(), true),
        (newer, false),
        (json!(null), false),
        (json!("synthetic, not an inventory"), false),
    ] {
        let mut draft = Draft::new(read(1, same.clone()));
        assert!(draft.pick_skill(ONE, OFF));
        assert!(draft.toggle_tool("toolbox", "one_tool"));
        assert!(draft.reread(read(2, inventory.clone())));
        let left = if kept { only("off") } else { json!([]) };
        assert_eq!(sent(&draft), left, "{inventory}");
        assert_eq!(draft.skills_changed(), !kept, "{inventory}");
        assert!(draft.changed(&Item::capability("toolbox")), "{inventory}");
        // Forgotten for good: the first inventory coming back brings none
        // of them with it.
        draft.reread(read(3, same.clone()));
        assert_eq!(sent(&draft), left, "{inventory}");
    }
}

/// Undoing every change on the page undoes the skills' too.
#[test]
fn resetting_the_draft_forgets_the_skill_changes() {
    let mut draft = draft(&[skill(json!({}))]);
    assert!(!draft.reset());
    assert!(draft.pick_skill(ONE, OFF));
    assert!(draft.reset());
    assert_eq!(sent(&draft), json!([]));
    assert!(!draft.reset());

    // With every change undone there is no choice left to look at again.
    assert!(draft.pick_skill(ONE, OFF));
    assert!(draft.reread(read(2, json!(null))));
    assert!(draft.skills_changed());
    assert!(draft.reset());
    assert!(!draft.skills_changed());
    assert!(!draft.reset());
}

/// Without an inventory there is no skill to show, pick or send.
#[test]
fn no_inventory_gives_no_skills() {
    let mut draft = Draft::new(read(1, json!(null)));
    assert_eq!(draft.skill_rows().count(), 0);
    assert!(!draft.pick_skill(ONE, OFF));
    assert!(!draft.reset_skill(ONE));
    assert_eq!(sent(&draft), json!([]));
}
