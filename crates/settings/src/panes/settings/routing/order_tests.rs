//! The preferred account order's own edits, over the schema Routing serves
//! now (`fixtures/route-settings-schema-v1.2/served.json`): which module
//! may change the order and how, and the plan each change leaves, for the
//! order every provider follows and for one provider's own order.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::*;
use crate::panes::settings::state::SettingsState;
use crate::wire::settings::{DraftKey, Level, ShowPair, decode_schema, decode_show, plan_request};

const MODULE: &str = "router";
const OWN: &str = "/providers/anthropic/accounts/order";

/// The routing provider: its page is the Routing page.
const PAGE: Role = Role {
    provider: true,
    resolved: true,
    declares: true,
};
/// A module that declares routing beside the running provider.
const DECLARES: Role = Role {
    provider: false,
    resolved: true,
    declares: true,
};
/// A module that declares routing while a second one claims it too, so no
/// module is the provider.
const CONTESTED: Role = Role {
    provider: false,
    resolved: false,
    declares: true,
};
/// Any other module while a provider runs.
const OTHER: Role = Role {
    provider: false,
    resolved: true,
    declares: false,
};
/// Every module before the first catalog read.
const NO_CATALOG: Role = Role {
    provider: false,
    resolved: false,
    declares: false,
};

fn served() -> Schema {
    let raw: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/route-settings-schema-v1.2/served.json"
    ))
    .unwrap();
    decode_schema(
        json!({"module_id": MODULE, "schema_digest": "d", "schema": raw})
            .to_string()
            .as_bytes(),
    )
    .unwrap()
}

/// Routing's settings at the user level, saved as `document`.
fn saved(document: Value) -> (SettingsState, DraftKey) {
    let key = DraftKey::new(MODULE, Level::User);
    let reply = |effective: &Value, layers: Value| {
        decode_show(
            &serde_json::to_vec(&json!({
                "module_id": MODULE, "base_generation": 3, "project_id": null,
                "effective": effective, "sources": {}, "layers": layers, "stamped": true
            }))
            .unwrap(),
        )
        .unwrap()
    };
    let pair = ShowPair {
        shown: reply(
            &document,
            json!([{"layer": "user", "document": document.clone()}]),
        ),
        above: reply(&json!({}), json!([])),
    };
    let mut state = SettingsState::default();
    crate::panes::settings::state::take_schema(&mut state, MODULE.into(), Ok(served()));
    assert!(state.accept_shows(key.clone(), pair));
    (state, key)
}

fn edit(state: &mut SettingsState, key: &DraftKey, role: Role, path: &str, e: ListEdit) -> bool {
    order_edit(&mut state.draft_forms(key).unwrap(), role, path, e)
}

fn reset(state: &mut SettingsState, key: &DraftKey, role: Role, path: &str) -> bool {
    order_reset(&mut state.draft_forms(key).unwrap(), role, path)
}

fn append(id: &str) -> ListEdit<'static> {
    ListEdit::Append(json!(id))
}

/// The edits the draft would plan, as they are sent.
fn planned(state: &SettingsState, key: &DraftKey) -> Value {
    let held = state.drafts.get(key).map_or(&[][..], |draft| draft.held());
    plan_request(held, BTreeMap::new())["edits"].clone()
}

/// Whether the draft holds no change at all, planned or not.
fn untouched(state: &SettingsState, key: &DraftKey) -> bool {
    state.drafts.get(key).is_none_or(Draft::is_empty)
}

fn set(path: &str, value: Value) -> Value {
    json!({"layer": "user", "module_id": MODULE, "path": path, "set": value})
}

fn remove(path: &str) -> Value {
    json!({"layer": "user", "module_id": MODULE, "path": path, "remove": true})
}

/// Every kind of list edit, for the cases where each must be refused.
fn every_edit() -> Vec<ListEdit<'static>> {
    vec![
        ListEdit::Add,
        append("new"),
        ListEdit::Set(0, json!("new")),
        ListEdit::Type(0, "new"),
        ListEdit::Remove(0),
        ListEdit::Move { from: 1, to: 0 },
    ]
}

#[test]
fn only_the_two_account_orders_follow_the_rules() {
    assert_eq!(order_path(ORDER), Some(OrderPath::Global));
    assert_eq!(
        order_path("/providers/team~1eu~0x/accounts/order"),
        Some(OrderPath::Provider("team/eu~x".into()))
    );
    assert_eq!(
        provider_order("team/eu~x"),
        "/providers/team~1eu~0x/accounts/order"
    );
    for other in [
        "not-a-pointer/accounts/order",
        "/providers//accounts/order",
        "/providers/ /accounts/order",
        "/accounts",
        "/accounts/order/0",
        "/providers/anthropic/models",
        "/models/anthropic/accounts/order",
    ] {
        assert_eq!(order_path(other), None, "{other}");
        assert_eq!(order_rule(PAGE, other), OrderRule::Generic, "{other}");
    }
    for path in [ORDER, OWN] {
        assert_eq!(order_rule(PAGE, path), OrderRule::Picker);
        assert_eq!(order_rule(DECLARES, path), OrderRule::ReadOnly);
        assert_eq!(order_rule(CONTESTED, path), OrderRule::ReadOnly);
        assert_eq!(order_rule(OTHER, path), OrderRule::Generic);
        assert_eq!(order_rule(NO_CATALOG, path), OrderRule::Generic);
    }
}

#[test]
fn outside_routing_the_order_is_edited_like_any_other_list() {
    for role in [OTHER, NO_CATALOG] {
        for path in [ORDER, OWN] {
            let (mut state, key) = saved(json!({}));
            assert!(edit(&mut state, &key, role, path, ListEdit::Add));
            assert!(state.drafts[&key].list_unfinished(path));
            assert!(edit(
                &mut state,
                &key,
                role,
                path,
                ListEdit::Type(0, "work")
            ));
            assert!(edit(&mut state, &key, role, path, ListEdit::Add));
            assert!(edit(
                &mut state,
                &key,
                role,
                path,
                ListEdit::Type(1, "home")
            ));
            assert!(edit(
                &mut state,
                &key,
                role,
                path,
                ListEdit::Move { from: 1, to: 0 }
            ));
            assert_eq!(
                planned(&state, &key),
                json!([set(path, json!(["home", "work"]))])
            );
            // The reset belongs to the Routing page alone.
            assert!(!reset(&mut state, &key, role, OWN));
        }
    }
}

#[test]
fn a_routing_module_that_is_not_the_provider_changes_nothing() {
    let doc = json!({"accounts": {"order": ["a", "b"]},
        "providers": {"anthropic": {"accounts": {"order": ["c", "d"]}}}});
    for role in [DECLARES, CONTESTED] {
        let (mut state, key) = saved(doc.clone());
        for path in [ORDER, OWN] {
            for e in every_edit() {
                assert!(!edit(&mut state, &key, role, path, e), "{path}");
            }
        }
        assert!(!reset(&mut state, &key, role, OWN));
        assert!(untouched(&state, &key));
    }
}

#[test]
fn an_unreadable_order_is_never_changed_on_the_routing_page() {
    for bad in [json!("a"), json!(["a", 1]), json!({"0": "a"})] {
        for path in [ORDER, OWN] {
            let doc = match path {
                ORDER => json!({"accounts": {"order": bad.clone()}}),
                _ => json!({"providers": {"anthropic": {"accounts": {"order": bad.clone()}}}}),
            };
            let (mut state, key) = saved(doc);
            for e in every_edit() {
                assert!(!edit(&mut state, &key, PAGE, path, e), "{path} {bad}");
            }
            assert!(!reset(&mut state, &key, PAGE, OWN), "{bad}");
            assert!(untouched(&state, &key), "{path} {bad}");
        }
    }
}

#[test]
fn an_item_still_waiting_for_its_value_makes_the_order_unreadable() {
    for path in [ORDER, OWN] {
        let doc = json!({"accounts": {"order": ["a"]},
            "providers": {"anthropic": {"accounts": {"order": ["b"]}}}});
        let (mut state, key) = saved(doc);
        // Added while another module was the order's, before the role moved.
        assert!(edit(&mut state, &key, OTHER, path, ListEdit::Add));
        let before = state.drafts[&key].clone();
        let forms = state.draft_forms(&key).unwrap();
        assert_eq!(
            order_view(&forms, path).unwrap().own,
            Stored::Unreadable,
            "{path}"
        );
        for e in every_edit() {
            assert!(!edit(&mut state, &key, PAGE, path, e), "{path}");
        }
        // A waiting item in the default leaves a provider's own readable
        // order free to reset, so only the provider's own case is refused.
        if path == OWN {
            assert!(!reset(&mut state, &key, PAGE, OWN));
        }
        assert_eq!(state.drafts[&key], before, "{path}");
    }
}

#[test]
fn a_provider_following_an_unreadable_default_takes_no_first_account() {
    for bad in [json!(["a", 1]), json!("a")] {
        let (mut state, key) = saved(json!({"accounts": {"order": bad.clone()}}));
        let forms = state.draft_forms(&key).unwrap();
        let view = order_view(&forms, OWN).unwrap();
        assert_eq!(view.own, Stored::Unset);
        assert_eq!(view.shown(), &Stored::Unreadable);
        assert!(!edit(&mut state, &key, PAGE, OWN, append("new")), "{bad}");
        assert!(!reset(&mut state, &key, PAGE, OWN));
        assert!(untouched(&state, &key));

        // An own order over the same default changes, and the default
        // stays as it was: neither repaired nor copied.
        let (mut state, key) = saved(json!({"accounts": {"order": bad.clone()},
            "providers": {"anthropic": {"accounts": {"order": ["b"]}}}}));
        assert!(edit(&mut state, &key, PAGE, OWN, append("new")));
        assert!(edit(
            &mut state,
            &key,
            PAGE,
            OWN,
            ListEdit::Move { from: 1, to: 0 }
        ));
        assert_eq!(
            planned(&state, &key),
            json!([set(OWN, json!(["new", "b"]))])
        );
        assert!(reset(&mut state, &key, PAGE, OWN));
        assert_eq!(planned(&state, &key), json!([remove(OWN)]));
    }
}

#[test]
fn the_routing_page_never_adds_a_blank_item_or_types_into_one() {
    for path in [ORDER, OWN] {
        let (mut state, key) = saved(json!({"accounts": {"order": ["a"]},
            "providers": {"anthropic": {"accounts": {"order": ["a"]}}}}));
        assert!(!edit(&mut state, &key, PAGE, path, ListEdit::Add), "{path}");
        assert!(!edit(
            &mut state,
            &key,
            PAGE,
            path,
            ListEdit::Set(0, json!("b"))
        ));
        assert!(!edit(&mut state, &key, PAGE, path, ListEdit::Type(0, "b")));
        assert!(untouched(&state, &key), "{path}");
    }
}

#[test]
fn an_account_is_added_once_as_its_exact_id() {
    for path in [ORDER, OWN] {
        let (mut state, key) = saved(json!({"accounts": {"order": ["a"]},
            "providers": {"anthropic": {"accounts": {"order": ["a"]}}}}));
        assert!(!edit(&mut state, &key, PAGE, path, append("")), "{path}");
        assert!(!edit(&mut state, &key, PAGE, path, append(" \t ")));
        assert!(!edit(&mut state, &key, PAGE, path, append("a")));
        assert!(!edit(
            &mut state,
            &key,
            PAGE,
            path,
            ListEdit::Append(json!(5))
        ));
        assert!(untouched(&state, &key), "{path}");

        // An id with spaces around it is not blank, and is kept as sent.
        assert!(edit(&mut state, &key, PAGE, path, append(" b ")));
        assert!(!edit(&mut state, &key, PAGE, path, append(" b ")));
        assert!(edit(&mut state, &key, PAGE, path, append("c")));
        assert!(edit(
            &mut state,
            &key,
            PAGE,
            path,
            ListEdit::Move { from: 2, to: 0 }
        ));
        assert!(!edit(
            &mut state,
            &key,
            PAGE,
            path,
            ListEdit::Move { from: 1, to: 1 }
        ));
        assert!(!edit(
            &mut state,
            &key,
            PAGE,
            path,
            ListEdit::Move { from: 3, to: 0 }
        ));
        assert!(!edit(&mut state, &key, PAGE, path, ListEdit::Remove(3)));
        assert!(edit(&mut state, &key, PAGE, path, ListEdit::Remove(1)));
        assert_eq!(
            planned(&state, &key),
            json!([set(path, json!(["c", " b "]))]),
            "{path}"
        );
    }
}

#[test]
fn stored_duplicates_and_blanks_stay_until_moved_or_removed() {
    let stored = json!(["a", "", "a", " "]);
    for path in [ORDER, OWN] {
        let (mut state, key) = saved(json!({"accounts": {"order": stored.clone()},
            "providers": {"anthropic": {"accounts": {"order": stored.clone()}}}}));
        let forms = state.draft_forms(&key).unwrap();
        assert_eq!(
            order_view(&forms, path).unwrap().own,
            Stored::Ids(vec!["a".into(), "".into(), "a".into(), " ".into()])
        );
        // Adding a duplicate is never allowed, even beside one stored.
        assert!(!edit(&mut state, &key, PAGE, path, append("a")));
        assert!(edit(
            &mut state,
            &key,
            PAGE,
            path,
            ListEdit::Move { from: 2, to: 0 }
        ));
        assert!(edit(
            &mut state,
            &key,
            PAGE,
            path,
            ListEdit::Move { from: 2, to: 3 }
        ));
        assert_eq!(
            planned(&state, &key),
            json!([set(path, json!(["a", "a", " ", ""]))])
        );
        assert!(edit(&mut state, &key, PAGE, path, ListEdit::Remove(3)));
        assert!(edit(&mut state, &key, PAGE, path, ListEdit::Remove(0)));
        assert_eq!(
            planned(&state, &key),
            json!([set(path, json!(["a", " "]))]),
            "{path}"
        );
    }
}

#[test]
fn a_providers_first_account_starts_its_own_list_and_never_copies_the_default() {
    let (mut state, key) = saved(json!({"accounts": {"order": ["x", "y"]}}));
    let forms = state.draft_forms(&key).unwrap();
    let view = order_view(&forms, OWN).unwrap();
    assert_eq!(view.shown(), &Stored::Ids(vec!["x".into(), "y".into()]));
    // The rows the provider follows are not its own to move or remove.
    assert!(!edit(
        &mut state,
        &key,
        PAGE,
        OWN,
        ListEdit::Move { from: 1, to: 0 }
    ));
    assert!(!edit(&mut state, &key, PAGE, OWN, ListEdit::Remove(0)));
    assert!(!reset(&mut state, &key, PAGE, OWN));
    // Already listed counts only the provider's own list.
    assert!(edit(&mut state, &key, PAGE, OWN, append("x")));
    assert_eq!(planned(&state, &key), json!([set(OWN, json!(["x"]))]));
    // Taking out the last own account leaves an empty own list, which
    // still overrides the default: not a reset.
    assert!(edit(&mut state, &key, PAGE, OWN, ListEdit::Remove(0)));
    assert_eq!(planned(&state, &key), json!([set(OWN, json!([]))]));
}

#[test]
fn use_default_order_removes_a_saved_order_and_drops_an_unsaved_one() {
    let (mut state, key) = saved(json!({"accounts": {"order": ["x"]},
        "providers": {"anthropic": {"accounts": {"order": ["a"]}}}}));
    assert!(!reset(&mut state, &key, PAGE, ORDER));
    assert!(!reset(&mut state, &key, DECLARES, OWN));
    assert!(!reset(&mut state, &key, OTHER, OWN));
    assert!(untouched(&state, &key));
    assert!(reset(&mut state, &key, PAGE, OWN));
    assert_eq!(planned(&state, &key), json!([remove(OWN)]));

    let (mut state, key) = saved(json!({"accounts": {"order": ["x"]}}));
    assert!(edit(&mut state, &key, PAGE, OWN, append("a")));
    assert!(reset(&mut state, &key, PAGE, OWN));
    let draft = &state.drafts[&key];
    assert_eq!(draft.change_at(OWN), None);
    assert!(draft.is_empty());
    assert_eq!(planned(&state, &key), json!([]));

    // An own empty list is an own value too.
    let (mut state, key) = saved(json!({"providers": {"anthropic": {"accounts": {"order": []}}}}));
    assert!(reset(&mut state, &key, PAGE, OWN));
    assert_eq!(planned(&state, &key), json!([remove(OWN)]));
}

#[test]
fn inside_a_change_to_the_whole_provider_only_its_order_changes() {
    const PROVIDER: &str = "/providers/anthropic";
    let (mut state, key) = saved(json!({"accounts": {"order": ["x"]}}));
    assert!(
        state
            .draft_forms(&key)
            .unwrap()
            .stage(PROVIDER, EditAction::Set(json!({"pin_only": true})))
    );
    let whole = |state: &SettingsState, order: Option<Value>| {
        let mut value = json!({"pin_only": true});
        if let Some(order) = order {
            value["accounts"] = json!({"order": order});
        } else {
            value["accounts"] = json!({});
        }
        assert_eq!(planned(state, &key), json!([set(PROVIDER, value)]));
        assert_eq!(state.drafts[&key].change_at(OWN), None);
    };
    assert!(edit(&mut state, &key, PAGE, OWN, append("a")));
    whole(&state, Some(json!(["a"])));
    assert!(edit(&mut state, &key, PAGE, OWN, append("b")));
    assert!(edit(
        &mut state,
        &key,
        PAGE,
        OWN,
        ListEdit::Move { from: 1, to: 0 }
    ));
    whole(&state, Some(json!(["b", "a"])));
    assert!(edit(&mut state, &key, PAGE, OWN, ListEdit::Remove(0)));
    assert!(edit(&mut state, &key, PAGE, OWN, ListEdit::Remove(0)));
    whole(&state, Some(json!([])));
    assert!(reset(&mut state, &key, PAGE, OWN));
    whole(&state, None);
}
