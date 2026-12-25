//! The words a preferred account order shows, over the schema Routing serves
//! now (`fixtures/route-settings-schema-v1.2/served.json`): the captions of
//! the order every provider follows and of one provider's own order, what
//! the list does under each selection strategy and direction, and where
//! each shows.

use serde_json::{Value, json};

use super::super::{ORDER, order_edit};
use super::*;
use crate::panes::settings::editing::ListEdit;
use crate::panes::settings::state::SettingsState;
use crate::wire::settings::{DraftKey, EditAction, Level, ShowPair, decode_schema, decode_show};

const MODULE: &str = "router";
const OWN: &str = "/providers/anthropic/accounts/order";
const OWN_DIRECTION: &str = "/providers/anthropic/accounts/ordered";
const DIRECTION: &str = "/accounts/ordered";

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

/// The served schema, with `change` made to the declaration of the
/// strategy every provider follows.
fn served_with(change: impl FnOnce(&mut Value)) -> Schema {
    let mut raw: Value = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/route-settings-schema-v1.2/served.json"
    ))
    .unwrap();
    change(&mut raw["properties"]["accounts"]["properties"]["strategy"]);
    decode_schema(
        json!({"module_id": MODULE, "schema_digest": "d", "schema": raw})
            .to_string()
            .as_bytes(),
    )
    .unwrap()
}

fn served() -> Schema {
    served_with(|_| {})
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

/// The caption of the order at `path` the draft shows now, on the Routing
/// page.
fn shown_caption(state: &mut SettingsState, key: &DraftKey, path: &str) -> String {
    let forms = state.draft_forms(key).unwrap();
    order_caption(PAGE, path, &|at| forms.preview(at), Some(forms.draft())).unwrap()
}

/// The caption of the order at `path` saved as `document`, with no change.
fn saved_caption(document: Value, path: &str) -> String {
    let (mut state, key) = saved(document);
    shown_caption(&mut state, &key, path)
}

/// What the order at `path` does on the Routing page with `document` as
/// each setting's value.
fn about(schema: &Schema, document: &Value, path: &str) -> &'static str {
    order_about(PAGE, schema, path, &|at| document.pointer(at).cloned()).unwrap()
}

fn note(document: &Value, path: &str) -> Option<&'static str> {
    direction_note(PAGE, &served(), path, &|at| document.pointer(at).cloned())
}

/// Account settings at both levels: `global` as every provider's, and
/// `own` as Anthropic's.
fn accounts(global: Value, own: Value) -> Value {
    json!({"accounts": global, "providers": {"anthropic": {"accounts": own}}})
}

#[test]
fn the_order_every_provider_follows_reads_as_what_it_holds() {
    for (stored, words) in [
        (json!({}), "No preference \u{b7} Default"),
        (json!({"order": []}), "No preference"),
        (json!({"order": ["a"]}), "1 account"),
        (json!({"order": ["a", "b"]}), "2 accounts"),
        // Blanks and duplicates are entries as stored, each counted.
        (json!({"order": ["a", "", "a"]}), "3 accounts"),
        (json!({"order": "a"}), "Unreadable"),
        (json!({"order": ["a", 1]}), "Unreadable"),
        (json!({"order": {"0": "a"}}), "Unreadable"),
    ] {
        assert_eq!(
            saved_caption(json!({"accounts": stored}), ORDER),
            words,
            "{stored}"
        );
    }
}

#[test]
fn a_providers_order_reads_as_its_own_or_as_the_default_it_follows() {
    for (global, own, words) in [
        (
            json!({"order": ["a"]}),
            json!({}),
            "Use default \u{b7} 1 account",
        ),
        (
            json!({"order": ["a", "b", "c"]}),
            json!({}),
            "Use default \u{b7} 3 accounts",
        ),
        (
            json!({"order": []}),
            json!({}),
            "Use default \u{b7} No preference",
        ),
        // A default that isn't set prefers no account either.
        (json!({}), json!({}), "Use default \u{b7} No preference"),
        (
            json!({"order": ["a", 1]}),
            json!({}),
            "Use default \u{b7} Unreadable",
        ),
        (
            json!({"order": "a"}),
            json!({}),
            "Use default \u{b7} Unreadable",
        ),
        (
            json!({"order": ["a"]}),
            json!({"order": []}),
            "No preference \u{b7} Overrides default",
        ),
        (
            json!({"order": ["a", "b"]}),
            json!({"order": ["c"]}),
            "1 account \u{b7} Overrides default",
        ),
        (
            json!({}),
            json!({"order": ["c", "d"]}),
            "2 accounts \u{b7} Overrides default",
        ),
        (
            json!({"order": ["a"]}),
            json!({"order": ["c", 1]}),
            "Unreadable \u{b7} Overrides default",
        ),
        // A readable own order over an unreadable default is the provider's.
        (
            json!({"order": ["a", 1]}),
            json!({"order": ["c"]}),
            "1 account \u{b7} Overrides default",
        ),
    ] {
        assert_eq!(
            saved_caption(accounts(global.clone(), own.clone()), OWN),
            words,
            "{global} {own}"
        );
    }
}

#[test]
fn a_waiting_item_makes_the_caption_unreadable() {
    let (mut state, key) = saved(accounts(json!({"order": ["a"]}), json!({})));
    // An item added while the module was any other module (OTHER), where
    // the order is edited as any other list, still waits for its value
    // once the module's page is the Routing page.
    assert!(order_edit(
        &mut state.draft_forms(&key).unwrap(),
        OTHER,
        ORDER,
        ListEdit::Add
    ));
    assert_eq!(shown_caption(&mut state, &key, ORDER), "Unreadable");
    assert_eq!(
        shown_caption(&mut state, &key, OWN),
        "Use default \u{b7} Unreadable"
    );
}

#[test]
fn captions_follow_the_persons_unsaved_changes() {
    let (mut state, key) = saved(accounts(json!({"order": ["a"]}), json!({})));
    let edit = |state: &mut SettingsState, path: &str, e: ListEdit| {
        assert!(order_edit(
            &mut state.draft_forms(&key).unwrap(),
            PAGE,
            path,
            e
        ));
    };
    // A change to the default shows in the provider that follows it, with
    // no change to the provider.
    edit(&mut state, ORDER, ListEdit::Append(json!("b")));
    assert_eq!(shown_caption(&mut state, &key, ORDER), "2 accounts");
    assert_eq!(
        shown_caption(&mut state, &key, OWN),
        "Use default \u{b7} 2 accounts"
    );
    edit(&mut state, OWN, ListEdit::Append(json!("x")));
    assert_eq!(
        shown_caption(&mut state, &key, OWN),
        "1 account \u{b7} Overrides default"
    );
    edit(&mut state, OWN, ListEdit::Remove(0));
    assert_eq!(
        shown_caption(&mut state, &key, OWN),
        "No preference \u{b7} Overrides default"
    );
    assert!(super::super::order_reset(
        &mut state.draft_forms(&key).unwrap(),
        PAGE,
        OWN
    ));
    assert_eq!(
        shown_caption(&mut state, &key, OWN),
        "Use default \u{b7} 2 accounts"
    );
    assert_eq!(shown_caption(&mut state, &key, ORDER), "2 accounts");
}

#[test]
fn captions_show_wherever_the_order_is_routings() {
    let document = accounts(json!({"order": ["a"]}), json!({"order": []}));
    let value_of = |at: &str| document.pointer(at).cloned();
    for role in [PAGE, DECLARES, CONTESTED] {
        assert_eq!(
            order_caption(role, ORDER, &value_of, None).as_deref(),
            Some("1 account")
        );
        assert_eq!(
            order_caption(role, OWN, &value_of, None).as_deref(),
            Some("No preference \u{b7} Overrides default")
        );
        assert_eq!(
            order_caption(role, "/accounts/strategy", &value_of, None),
            None
        );
    }
    // Elsewhere the order is any other list, and its row keeps the words
    // any list has.
    for role in [OTHER, NO_CATALOG] {
        for path in [ORDER, OWN] {
            assert_eq!(order_caption(role, path, &value_of, None), None);
        }
    }
}

#[test]
fn the_order_and_direction_follow_the_same_escaped_provider() {
    let schema = served();
    let document = json!({
        "accounts": {"strategy": "sticky"},
        "providers": {"team/eu~x": {"accounts": {"strategy": "ordered", "ordered": "fallback-first"}}}
    });
    let path = "/providers/team~1eu~0x/accounts/order";
    assert_eq!(about(&schema, &document, path), ORDERED_BOTTOM_UP);
    assert_eq!(
        note(&document, "/providers/team~1eu~0x/accounts/ordered"),
        None
    );
    for level in [
        "not-a-pointer/accounts",
        "/providers//accounts",
        "/providers/ /accounts",
    ] {
        assert_eq!(note(&document, &format!("{level}/ordered")), None);
        assert_eq!(super::super::order_path(&format!("{level}/order")), None);
    }
}

#[test]
fn each_strategy_says_what_the_list_does_in_each_direction() {
    let schema = served();
    for (strategy, main_first, fallback_first) in [
        ("sticky", STICKY, STICKY),
        ("hybrid", HYBRID, HYBRID_BOTTOM_UP),
        ("round_robin", ROUND_ROBIN, ROUND_ROBIN_BOTTOM_UP),
        ("ordered", ORDERED, ORDERED_BOTTOM_UP),
    ] {
        for (direction, words) in [
            ("main-first", main_first),
            ("fallback-first", fallback_first),
        ] {
            let both = json!({"strategy": strategy, "ordered": direction});
            // Set for every provider, and set by the provider itself.
            let global = accounts(both.clone(), json!({}));
            let own = accounts(json!({}), both);
            for document in [&global, &own] {
                for path in [ORDER, OWN] {
                    if document == &own && path == ORDER {
                        continue;
                    }
                    assert_eq!(
                        about(&schema, document, path),
                        words,
                        "{strategy} {direction} {path}"
                    );
                }
            }
        }
    }
}

#[test]
fn the_copy_reads_exactly_as_written() {
    assert_eq!(
        STICKY,
        "For new conversations, Alfonso prefers accounts with more quota left. This list breaks ties. Changing the order won't move existing conversations."
    );
    assert_eq!(
        HYBRID,
        "For new conversations, Alfonso prefers accounts with fewer runs in progress. This list breaks ties."
    );
    assert_eq!(
        ROUND_ROBIN,
        "For each run, Alfonso prefers accounts with fewer runs in progress. This list breaks ties."
    );
    assert_eq!(
        ORDERED,
        "Alfonso tries available accounts in the order shown when it needs a new account. Changing the order won't move existing conversations."
    );
    let bottom_up = " Alfonso reads this list from the bottom up.";
    assert_eq!(HYBRID_BOTTOM_UP, format!("{HYBRID}{bottom_up}"));
    assert_eq!(ROUND_ROBIN_BOTTOM_UP, format!("{ROUND_ROBIN}{bottom_up}"));
    assert_eq!(
        ORDERED_BOTTOM_UP,
        ORDERED.replace("in the order shown", "from the bottom of this list up")
    );
    assert_eq!(
        UNKNOWN,
        "Account selection determines how this list is used."
    );
    assert_eq!(
        DIRECTION_IGNORED,
        "Direction does not affect this selection method."
    );
}

#[test]
fn sticky_reads_the_same_and_notes_direction_whatever_the_direction() {
    let schema = served();
    for direction in [
        json!("main-first"),
        json!("fallback-first"),
        json!("sideways"),
        json!(1),
        Value::Null,
    ] {
        let document = accounts(
            json!({"strategy": "sticky", "ordered": direction.clone()}),
            json!({"ordered": direction.clone()}),
        );
        assert_eq!(about(&schema, &document, ORDER), STICKY, "{direction}");
        assert_eq!(about(&schema, &document, OWN), STICKY, "{direction}");
        assert_eq!(note(&document, DIRECTION), Some(DIRECTION_IGNORED));
        assert_eq!(note(&document, OWN_DIRECTION), Some(DIRECTION_IGNORED));
    }
    // With no direction set anywhere, too.
    let document = accounts(json!({"strategy": "sticky"}), json!({}));
    assert_eq!(note(&document, DIRECTION), Some(DIRECTION_IGNORED));
    assert_eq!(note(&document, OWN_DIRECTION), Some(DIRECTION_IGNORED));
}

#[test]
fn only_sticky_notes_that_direction_does_nothing() {
    for strategy in [
        json!("hybrid"),
        json!("round_robin"),
        json!("ordered"),
        json!("fastest"),
    ] {
        let document = accounts(json!({"strategy": strategy.clone()}), json!({}));
        assert_eq!(note(&document, DIRECTION), None, "{strategy}");
        assert_eq!(note(&document, OWN_DIRECTION), None, "{strategy}");
    }
    // A provider's own strategy decides its own note, not the default's.
    let document = accounts(
        json!({"strategy": "sticky"}),
        json!({"strategy": "ordered"}),
    );
    assert_eq!(note(&document, DIRECTION), Some(DIRECTION_IGNORED));
    assert_eq!(note(&document, OWN_DIRECTION), None);
    let document = accounts(
        json!({"strategy": "ordered"}),
        json!({"strategy": "sticky"}),
    );
    assert_eq!(note(&document, DIRECTION), None);
    assert_eq!(note(&document, OWN_DIRECTION), Some(DIRECTION_IGNORED));
    // Only the direction setting takes the note.
    let document = accounts(json!({"strategy": "sticky"}), json!({}));
    for other in [
        ORDER,
        OWN,
        "/accounts/strategy",
        "/providers/anthropic/accounts/strategy",
    ] {
        assert_eq!(note(&document, other), None, "{other}");
    }
}

#[test]
fn an_unknown_strategy_or_direction_claims_no_ranking() {
    let schema = served();
    for strategy in [
        json!("fastest"),
        json!("Sticky"),
        json!(" sticky"),
        json!(1),
        Value::Null,
    ] {
        let document = accounts(json!({"strategy": strategy.clone()}), json!({}));
        assert_eq!(about(&schema, &document, ORDER), UNKNOWN, "{strategy}");
        assert_eq!(about(&schema, &document, OWN), UNKNOWN, "{strategy}");
    }
    for strategy in ["hybrid", "round_robin", "ordered"] {
        for direction in [json!("sideways"), json!("Main-first"), json!(true)] {
            let document = accounts(
                json!({"strategy": strategy, "ordered": direction.clone()}),
                json!({}),
            );
            assert_eq!(
                about(&schema, &document, ORDER),
                UNKNOWN,
                "{strategy} {direction}"
            );
            assert_eq!(about(&schema, &document, OWN), UNKNOWN);
        }
    }
}

#[test]
fn strategy_and_direction_each_resolve_on_their_own() {
    let schema = served();
    // A provider's own strategy with the direction every provider follows.
    let document = accounts(
        json!({"strategy": "sticky", "ordered": "fallback-first"}),
        json!({"strategy": "hybrid"}),
    );
    assert_eq!(about(&schema, &document, OWN), HYBRID_BOTTOM_UP);
    assert_eq!(about(&schema, &document, ORDER), STICKY);
    // And the converse: its own direction with the default's strategy.
    let document = accounts(
        json!({"strategy": "ordered", "ordered": "main-first"}),
        json!({"ordered": "fallback-first"}),
    );
    assert_eq!(about(&schema, &document, OWN), ORDERED_BOTTOM_UP);
    assert_eq!(about(&schema, &document, ORDER), ORDERED);
    // A provider's own value this app doesn't know is unknown: the
    // default's is never read in its place.
    let document = accounts(
        json!({"strategy": "hybrid", "ordered": "main-first"}),
        json!({"strategy": "fastest"}),
    );
    assert_eq!(about(&schema, &document, OWN), UNKNOWN);
    assert_eq!(about(&schema, &document, ORDER), HYBRID);
    let document = accounts(
        json!({"strategy": "hybrid", "ordered": "main-first"}),
        json!({"ordered": "sideways"}),
    );
    assert_eq!(about(&schema, &document, OWN), UNKNOWN);
    let document = accounts(
        json!({"strategy": "round_robin"}),
        json!({"strategy": Value::Null}),
    );
    assert_eq!(about(&schema, &document, OWN), UNKNOWN);
}

#[test]
fn with_nothing_set_the_declared_default_strategy_applies() {
    let nothing = accounts(json!({}), json!({}));
    // Routing declares sticky, and main-first is the direction.
    assert_eq!(about(&served(), &nothing, ORDER), STICKY);
    assert_eq!(about(&served(), &nothing, OWN), STICKY);
    assert_eq!(note(&nothing, OWN_DIRECTION), Some(DIRECTION_IGNORED));
    let ordered = accounts(json!({"strategy": "ordered"}), json!({}));
    assert_eq!(about(&served(), &ordered, OWN), ORDERED);

    // Another declared default is followed as declared.
    let hybrid = served_with(|strategy| strategy["default"] = json!("hybrid"));
    assert_eq!(about(&hybrid, &nothing, ORDER), HYBRID);
    assert_eq!(about(&hybrid, &nothing, OWN), HYBRID);
    let fallback_first = accounts(json!({"ordered": "fallback-first"}), json!({}));
    assert_eq!(about(&hybrid, &fallback_first, OWN), HYBRID_BOTTOM_UP);

    // No declared default, or one this app doesn't know, is unknown.
    let undeclared = served_with(|strategy| {
        strategy.as_object_mut().unwrap().remove("default");
    });
    assert_eq!(about(&undeclared, &nothing, ORDER), UNKNOWN);
    assert_eq!(about(&undeclared, &nothing, OWN), UNKNOWN);
    let strange = served_with(|strategy| strategy["default"] = json!("fastest"));
    assert_eq!(about(&strange, &nothing, OWN), UNKNOWN);

    // A value that is set but unknown is never taken for absent: the
    // declared default doesn't stand in for it.
    for unknown in [json!("fastest"), json!(1), Value::Null] {
        let global = accounts(json!({"strategy": unknown.clone()}), json!({}));
        assert_eq!(about(&served(), &global, ORDER), UNKNOWN, "{unknown}");
        assert_eq!(about(&served(), &global, OWN), UNKNOWN, "{unknown}");
    }
}

#[test]
fn the_copy_follows_an_unsaved_change_and_its_reset() {
    let (mut state, key) = saved(accounts(
        json!({"strategy": "hybrid", "ordered": "fallback-first", "order": ["a", "b"]}),
        json!({"strategy": "ordered"}),
    ));
    let words = |state: &mut SettingsState, path: &str| {
        let forms = state.draft_forms(&key).unwrap();
        let schema = served();
        (
            order_about(PAGE, &schema, path, &|at| forms.preview(at)),
            direction_note(PAGE, &schema, OWN_DIRECTION, &|at| forms.preview(at)),
        )
    };
    assert_eq!(words(&mut state, OWN), (Some(ORDERED_BOTTOM_UP), None));
    let strategy = "/providers/anthropic/accounts/strategy";
    let stage = |state: &mut SettingsState, path: &str, action| {
        assert!(state.draft_forms(&key).unwrap().stage(path, action));
    };
    stage(&mut state, strategy, EditAction::Set(json!("sticky")));
    assert_eq!(
        words(&mut state, OWN),
        (Some(STICKY), Some(DIRECTION_IGNORED))
    );
    stage(&mut state, strategy, EditAction::Set(json!("round_robin")));
    assert_eq!(words(&mut state, OWN), (Some(ROUND_ROBIN_BOTTOM_UP), None));
    // Taken out, the provider follows the default's strategy again.
    stage(&mut state, strategy, EditAction::Remove);
    assert_eq!(words(&mut state, OWN), (Some(HYBRID_BOTTOM_UP), None));
    assert_eq!(words(&mut state, ORDER).0, Some(HYBRID_BOTTOM_UP));

    // Reading from the bottom up never reverses the list: the account
    // added goes last, as stored.
    assert!(order_edit(
        &mut state.draft_forms(&key).unwrap(),
        PAGE,
        ORDER,
        ListEdit::Append(json!("c"))
    ));
    let order = state.drafts[&key]
        .held()
        .iter()
        .find(|edit| edit.path == ORDER)
        .map(|edit| edit.action.clone());
    assert_eq!(order, Some(EditAction::Set(json!(["a", "b", "c"]))));
}

#[test]
fn the_copy_shows_only_on_the_routing_page() {
    let schema = served();
    let document = accounts(json!({"strategy": "sticky"}), json!({}));
    let value_of = |at: &str| document.pointer(at).cloned();
    for path in [ORDER, OWN] {
        assert_eq!(order_about(PAGE, &schema, path, &value_of), Some(STICKY));
        for role in [DECLARES, CONTESTED, OTHER, NO_CATALOG] {
            assert_eq!(order_about(role, &schema, path, &value_of), None, "{path}");
        }
    }
    for path in [DIRECTION, OWN_DIRECTION] {
        assert_eq!(
            direction_note(PAGE, &schema, path, &value_of),
            Some(DIRECTION_IGNORED)
        );
        for role in [DECLARES, CONTESTED, OTHER, NO_CATALOG] {
            assert_eq!(
                direction_note(role, &schema, path, &value_of),
                None,
                "{path}"
            );
        }
    }
    // No other setting takes what the list does.
    for other in [
        "/accounts/strategy",
        DIRECTION,
        "/accounts/order/0",
        "/models/x/accounts/order",
    ] {
        assert_eq!(
            order_about(PAGE, &schema, other, &value_of),
            None,
            "{other}"
        );
    }
}
