//! The website rule on Automations' list of hosts it may reach without
//! asking: which texts are host names, which list it applies to, and that
//! only items entered or changed in the draft are judged, item by item.

use std::fs;
use std::path::Path;

use serde_json::json;

use super::complete_add::{Add, Refused};
use super::entry_rules::{EntryRule, rule_at};
use super::host::{INVALID_HOST, is_host};
use super::*;
use crate::wire::settings::{Show, decode_schema, decode_show};

const LIST: &str = "/flow_install/net_hosts";
/// A saved host the rule would refuse: it has capitals.
const BAD: &str = "Bad.Example";
const OK: &str = "ok.example";

/// The module's own schema, as the settings census pinned it.
fn census() -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/settings-census/basal.schema.json");
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn schema(module: &str, raw: &Value, digest: &str) -> Schema {
    decode_schema(
        &serde_json::to_vec(&json!({"module_id": module, "schema_digest": digest, "schema": raw}))
            .unwrap(),
    )
    .unwrap()
}

fn show(module: &str, generation: u64, document: &Value, layers: bool) -> Show {
    let layers = if layers {
        json!([{"layer": "user", "document": document}])
    } else {
        json!([])
    };
    decode_show(
        &serde_json::to_vec(&json!({
            "module_id": module, "base_generation": generation, "project_id": null,
            "effective": document, "sources": {}, "layers": layers, "stamped": true
        }))
        .unwrap(),
    )
    .unwrap()
}

/// What the person's settings hold at Everywhere: `hosts` saved.
fn pair(module: &str, generation: u64, hosts: Value) -> ShowPair {
    let here = json!({"flow_install": {"net_hosts": hosts}});
    ShowPair {
        shown: show(module, generation, &here, true),
        above: show(module, generation, &json!({}), false),
    }
}

fn module_state(module: &str, raw: &Value, hosts: Value) -> (SettingsState, DraftKey) {
    let key = DraftKey::new(module, Level::User);
    let mut state = SettingsState::default();
    crate::panes::settings::state::take_schema(
        &mut state,
        module.into(),
        Ok(schema(module, raw, "census")),
    );
    assert!(state.accept_shows(key.clone(), pair(module, 3, hosts)));
    (state, key)
}

fn state(hosts: Value) -> (SettingsState, DraftKey) {
    module_state("basal", &census(), hosts)
}

fn item_at(index: usize) -> String {
    format!("{LIST}/{index}")
}

/// The draft's one issue, on the list, says `reason` about item `index`.
#[track_caller]
fn refused_item(state: &SettingsState, key: &DraftKey, index: usize, reason: &str) {
    refused_under(state, key, LIST, index, reason);
}

/// The draft's one issue, on the edit at `owner` that carries the list,
/// says `reason` about item `index`.
#[track_caller]
fn refused_under(state: &SettingsState, key: &DraftKey, owner: &str, index: usize, reason: &str) {
    let draft = &state.drafts[key];
    let Some(issue) = draft.issues().get(owner) else {
        panic!("expected an issue at {owner}, found {:?}", draft.issues());
    };
    assert_eq!(
        (issue.path.as_str(), issue.reason.as_str()),
        (item_at(index).as_str(), reason)
    );
    assert_eq!(draft.issues().len(), 1);
    assert!(
        draft.held().is_empty(),
        "a broken list stays out of the plan"
    );
    assert_eq!(
        state.draft_plan_inputs(key),
        None,
        "no review while it holds"
    );
}

/// The draft holds exactly `hosts` for the list, in the plan, with no issue.
#[track_caller]
fn reviewable(state: &SettingsState, key: &DraftKey, hosts: Value) {
    let draft = &state.drafts[key];
    assert_eq!(draft.issues(), &BTreeMap::new());
    assert_eq!(draft.change_at(LIST), Some(&EditAction::Set(hosts.clone())));
    let (_, edits) = state.draft_plan_inputs(key).expect("reviewable");
    assert_eq!(edits.len(), 1);
    assert_eq!(draft.held()[0].path, LIST);
    assert_eq!(draft.held()[0].action, EditAction::Set(hosts));
}

fn edit(state: &mut SettingsState, key: &DraftKey, change: ListEdit<'_>) {
    let mut forms = state.draft_forms(key).unwrap();
    assert!(forms.list_edit(LIST, change));
}

fn append(state: &mut SettingsState, key: &DraftKey, host: &str) {
    edit(state, key, ListEdit::Append(json!(host)));
}

#[test]
fn host_names_are_lowercase_labels_with_a_name_last() {
    let label = |byte: char, len: usize| byte.to_string().repeat(len);
    assert!(is_host(&label('a', 63)));
    assert!(!is_host(&label('a', 64)));
    assert!(is_host(&format!("{}.example", label('a', 63))));
    assert!(!is_host(&format!("{}.example", label('a', 64))));
    let three = format!("{}.{}.{}", label('a', 63), label('b', 63), label('c', 63));
    let at_most = format!("{three}.{}", label('d', 61));
    assert_eq!(at_most.len(), 253);
    assert!(is_host(&at_most));
    let too_long = format!("{three}.{}", label('d', 62));
    assert_eq!(too_long.len(), 254);
    assert!(!is_host(&too_long));

    for name in [
        "localhost",
        "api.example.com",
        "0xteam.example",
        "a1.b2.example",
        "123.example",
        "my-host.example",
        "x",
    ] {
        assert!(is_host(name), "{name} is a host name");
    }
    for name in [
        "",
        "123",
        "0x",
        "0xff",
        "example.0xteam",
        "example.0xff",
        "example.123",
        "192.0.2.1",
        "[::1]",
        "::1",
        "https://api.example.com",
        "api.example.com:443",
        "api.example.com/path",
        "*.example.com",
        "api.example.com.",
        ".example.com",
        "api..example.com",
        "-api.example.com",
        "api-.example.com",
        "Api.example.com",
        "API.EXAMPLE.COM",
        " api.example.com",
        "api.example.com ",
        "api example.com",
        "api.example.com\n",
        "api_host.example",
        "bücher.example",
    ] {
        assert!(!is_host(name), "{name:?} is not a host name");
    }
}

#[test]
fn the_rule_belongs_to_basal_hosts_only_while_they_are_plain_editable_text() {
    let raw = census();
    let key = DraftKey::new("basal", Level::User);
    assert_eq!(
        rule_at(&schema("basal", &raw, "census"), &key, LIST),
        Some(EntryRule::Host)
    );
    // Another list of the same module, or the same pointer in another module.
    assert_eq!(
        rule_at(&schema("basal", &raw, "census"), &key, "/flow_install"),
        None
    );
    let other = DraftKey::new("demo", Level::User);
    assert_eq!(rule_at(&schema("demo", &raw, "census"), &other, LIST), None);
    // A level the list can't be set at.
    let workspace = DraftKey::new("basal", Level::Workspace("w".into()));
    assert_eq!(
        rule_at(&schema("basal", &raw, "census"), &workspace, LIST),
        None
    );

    let items = "/properties/flow_install/properties/net_hosts/items";
    let variant = |change: &dyn Fn(&mut Value)| {
        let mut raw = census();
        change(raw.pointer_mut(items).unwrap());
        rule_at(&schema("basal", &raw, "census"), &key, LIST)
    };
    assert_eq!(variant(&|item| item["x-ck-kind"] = json!("provider")), None);
    assert_eq!(variant(&|item| item["enum"] = json!(["a.example"])), None);
    assert_eq!(
        variant(&|item| item["x-ck-kind"] = json!("model_ref")),
        None
    );
    assert_eq!(variant(&|item| item["type"] = json!("integer")), None);
    // Other item attributes don't matter.
    assert_eq!(
        variant(&|item| {
            item["description"] = json!("Anything.");
            item["x-ck-required"] = json!(false);
            item["x-ck-apply"] = json!("restart");
        }),
        Some(EntryRule::Host)
    );
}

#[test]
fn a_list_without_the_rule_takes_any_text() {
    let (mut state, key) = module_state("demo", &census(), json!([OK]));
    append(&mut state, &key, BAD);
    reviewable(&state, &key, json!([OK, BAD]));
}

#[test]
fn an_entered_host_is_judged_exactly_as_typed_and_never_rewritten() {
    for typed in [
        "API.example.com",
        " api.example.com",
        "api.example.com.",
        "https://a.example",
    ] {
        let (mut state, key) = state(json!([OK]));
        append(&mut state, &key, typed);
        assert_eq!(
            state.drafts[&key].change_at(LIST),
            Some(&EditAction::Set(json!([OK, typed]))),
            "{typed:?} stays exactly as typed"
        );
        refused_item(&state, &key, 1, INVALID_HOST);
    }
    // Typed into an item on the page, too.
    let (mut state, key) = state(json!([OK]));
    edit(&mut state, &key, ListEdit::Type(0, "OK.example"));
    assert_eq!(
        state.drafts[&key].change_at(LIST),
        Some(&EditAction::Set(json!(["OK.example"])))
    );
    refused_item(&state, &key, 0, INVALID_HOST);
    edit(&mut state, &key, ListEdit::Type(0, "fixed.example"));
    reviewable(&state, &key, json!(["fixed.example"]));
}

#[test]
fn an_entered_host_already_in_the_list_uses_the_duplicate_words() {
    let (mut state, key) = state(json!([OK, BAD]));
    let duplicate = words::duplicate_name(OK);
    {
        let forms = state.draft_forms(&key).unwrap();
        assert_eq!(
            forms.entry_refusal(LIST, &json!(OK)),
            Some(duplicate.clone())
        );
        assert_eq!(
            forms.entry_refusal(LIST, &json!(BAD)),
            Some(INVALID_HOST.into())
        );
        assert_eq!(forms.entry_refusal(LIST, &json!("new.example")), None);
    }
    append(&mut state, &key, OK);
    refused_item(&state, &key, 2, &duplicate);
}

#[test]
fn a_saved_non_host_stays_as_saved_beside_a_complete_add() {
    let (mut state, key) = state(json!([BAD, OK]));
    {
        let mut forms = state.draft_forms(&key).unwrap();
        let path = forms
            .complete_add(Add::Item {
                list: LIST,
                value: Some(json!("new.example")),
            })
            .unwrap();
        assert_eq!(path, item_at(2));
    }
    reviewable(&state, &key, json!([BAD, OK, "new.example"]));

    // An invalid host is refused whole, leaving the draft as it was.
    let mut forms = state.draft_forms(&key).unwrap();
    let before = forms.draft().clone();
    match forms.complete_add(Add::Item {
        list: LIST,
        value: Some(json!("Other.example")),
    }) {
        Err(Refused::Invalid(issue)) => {
            assert_eq!(
                (issue.path, issue.reason),
                (item_at(3), INVALID_HOST.into())
            );
        }
        other => panic!("expected the host refused, got {other:?}"),
    }
    assert_eq!(forms.draft(), &before);
}

#[test]
fn a_saved_non_host_can_be_removed_or_corrected_and_blocks_nothing_else() {
    // Another setting of the module changes freely beside it.
    let (mut state, key) = state(json!([BAD]));
    assert!(
        state
            .draft_forms(&key)
            .unwrap()
            .stage("/flow_install/self", EditAction::Set(json!("ask")))
    );
    assert!(state.drafts[&key].issues().is_empty());
    assert!(state.draft_plan_inputs(&key).is_some());

    let (mut state, key) = state_with_bad_first();
    edit(&mut state, &key, ListEdit::Remove(0));
    reviewable(&state, &key, json!([OK]));

    let (mut state, key) = state_with_bad_first();
    edit(&mut state, &key, ListEdit::Type(0, "Still.Bad"));
    refused_item(&state, &key, 0, INVALID_HOST);
    edit(&mut state, &key, ListEdit::Type(0, "bad.example"));
    reviewable(&state, &key, json!(["bad.example", OK]));

    // A conforming saved host changed to a non-host is refused as well.
    let (mut state, key) = state_with_bad_first();
    edit(&mut state, &key, ListEdit::Set(1, json!("Ok.Example")));
    refused_item(&state, &key, 1, INVALID_HOST);
}

fn state_with_bad_first() -> (SettingsState, DraftKey) {
    state(json!([BAD, OK]))
}

#[test]
fn a_removed_saved_item_lends_its_exemption_to_nothing() {
    // Removed, then the same text added again: the new item is judged.
    let (mut state, key) = state_with_bad_first();
    edit(&mut state, &key, ListEdit::Remove(0));
    append(&mut state, &key, BAD);
    refused_item(&state, &key, 1, INVALID_HOST);

    // Removed, then the surviving item changed to the same text: judged as
    // a host, not as a duplicate of the removed one.
    let (mut state, key) = state_with_bad_first();
    edit(&mut state, &key, ListEdit::Remove(0));
    edit(&mut state, &key, ListEdit::Type(0, BAD));
    refused_item(&state, &key, 0, INVALID_HOST);

    let (mut state, key) = state_with_bad_first();
    edit(&mut state, &key, ListEdit::Remove(0));
    edit(&mut state, &key, ListEdit::Set(0, json!(BAD)));
    refused_item(&state, &key, 0, INVALID_HOST);
}

#[test]
fn a_saved_item_keeps_its_exemption_wherever_it_moves() {
    // The saved item moves to the first place: no other item's place.
    let (mut state, key) = state(json!([OK, BAD]));
    edit(&mut state, &key, ListEdit::Remove(0));
    {
        let mut forms = state.draft_forms(&key).unwrap();
        forms.check();
        forms.check();
    }
    reviewable(&state, &key, json!([BAD]));

    let (mut state, key) = state_with_bad_first();
    edit(&mut state, &key, ListEdit::Move { from: 0, to: 1 });
    reviewable(&state, &key, json!([OK, BAD]));
    edit(&mut state, &key, ListEdit::Move { from: 1, to: 0 });
    append(&mut state, &key, "new.example");
    reviewable(&state, &key, json!([BAD, OK, "new.example"]));
}

#[test]
fn a_reset_arrow_forgets_the_record_and_adding_back_is_judged() {
    let (mut state, key) = state_with_bad_first();
    edit(&mut state, &key, ListEdit::Remove(0));
    state.draft_forms(&key).unwrap().revert(LIST);
    let draft = &state.drafts[&key];
    assert!(draft.is_empty());
    assert!(draft.issues().is_empty());
    assert_eq!(draft.provenance, entry_rules::Provenance::default());

    edit(&mut state, &key, ListEdit::Remove(0));
    append(&mut state, &key, BAD);
    refused_item(&state, &key, 1, INVALID_HOST);
}

#[test]
fn a_list_replaced_outside_a_list_edit_keeps_only_items_in_their_saved_places() {
    // The saved non-host still at its own place stays exempt.
    let (mut state, key) = state_with_bad_first();
    assert!(
        state
            .draft_forms(&key)
            .unwrap()
            .stage(LIST, EditAction::Set(json!([BAD, OK, "new.example"])))
    );
    reviewable(&state, &key, json!([BAD, OK, "new.example"]));

    // Moved by a whole-list Set, it is judged.
    let (mut state, key) = state_with_bad_first();
    assert!(
        state
            .draft_forms(&key)
            .unwrap()
            .stage(LIST, EditAction::Set(json!([OK, BAD])))
    );
    refused_item(&state, &key, 1, INVALID_HOST);

    // The same after list edits: a Set that replaces their result starts
    // the record afresh, so the moved item loses its exemption.
    let (mut state, key) = state_with_bad_first();
    edit(&mut state, &key, ListEdit::Move { from: 0, to: 1 });
    reviewable(&state, &key, json!([OK, BAD]));
    assert!(
        state
            .draft_forms(&key)
            .unwrap()
            .stage(LIST, EditAction::Set(json!([OK, BAD, "new.example"])))
    );
    refused_item(&state, &key, 1, INVALID_HOST);
}

#[test]
fn a_set_that_writes_back_the_moved_list_is_a_replacement_not_a_move() {
    // Moved by a list edit, the saved non-host stays exempt; written again,
    // exactly as it stands, by a Set at the list, it is judged by place.
    let (mut state, key) = state_with_bad_first();
    edit(&mut state, &key, ListEdit::Move { from: 0, to: 1 });
    reviewable(&state, &key, json!([OK, BAD]));
    assert!(
        state
            .draft_forms(&key)
            .unwrap()
            .stage(LIST, EditAction::Set(json!([OK, BAD])))
    );
    refused_item(&state, &key, 1, INVALID_HOST);
}

#[test]
fn a_set_around_the_list_replaces_it_but_an_edit_beside_it_does_not() {
    const OWNER: &str = "/flow_install";
    let (mut state, key) = state_with_bad_first();
    // A Set around the list that keeps the saved non-host in its place.
    assert!(state.draft_forms(&key).unwrap().stage(
        OWNER,
        EditAction::Set(json!({"net_hosts": [BAD, OK], "self": "allow"}))
    ));
    assert!(state.drafts[&key].issues().is_empty());
    // Moved inside that Set by a list edit, then a setting beside the list
    // changed in the same Set: the item keeps its exemption.
    edit(&mut state, &key, ListEdit::Move { from: 0, to: 1 });
    assert!(
        state
            .draft_forms(&key)
            .unwrap()
            .stage("/flow_install/self", EditAction::Set(json!("ask")))
    );
    let whole = json!({"net_hosts": [OK, BAD], "self": "ask"});
    let draft = &state.drafts[&key];
    assert_eq!(draft.issues(), &BTreeMap::new());
    assert_eq!(
        draft.change_at(OWNER),
        Some(&EditAction::Set(whole.clone()))
    );
    assert!(state.draft_plan_inputs(&key).is_some());

    // The Set around it written again with the very same value replaces
    // the list: the item out of its saved place is judged.
    assert!(
        state
            .draft_forms(&key)
            .unwrap()
            .stage(OWNER, EditAction::Set(whole))
    );
    refused_under(&state, &key, OWNER, 1, INVALID_HOST);
}

#[test]
fn new_saved_settings_end_the_exemption_of_an_item_they_no_longer_hold() {
    let (mut state, key) = state_with_bad_first();
    append(&mut state, &key, "new.example");
    reviewable(&state, &key, json!([BAD, OK, "new.example"]));

    // The same saved list again, newer: nothing changes.
    assert!(state.accept_shows(key.clone(), pair("basal", 4, json!([BAD, OK]))));
    reviewable(&state, &key, json!([BAD, OK, "new.example"]));

    // Saved settings that no longer hold it: the item is judged.
    assert!(state.accept_shows(key.clone(), pair("basal", 5, json!([OK]))));
    refused_item(&state, &key, 0, INVALID_HOST);

    // Taken to that pair on purpose, it stays judged.
    assert!(state.revise_draft(&key, 5));
    refused_item(&state, &key, 0, INVALID_HOST);
}

#[test]
fn moving_a_draft_onto_saved_settings_that_moved_the_item_judges_it() {
    let (mut state, key) = state_with_bad_first();
    append(&mut state, &key, "new.example");
    // The saved list now holds the same text, but at another index.
    assert!(state.accept_shows(key.clone(), pair("basal", 4, json!([OK, BAD]))));
    assert!(state.revise_draft(&key, 4));
    refused_item(&state, &key, 0, INVALID_HOST);
}

#[test]
fn a_new_schema_that_drops_the_list_edit_drops_its_record() {
    let (mut state, key) = state_with_bad_first();
    edit(&mut state, &key, ListEdit::Remove(0));
    append(&mut state, &key, BAD);
    refused_item(&state, &key, 1, INVALID_HOST);

    // The list may no longer be set here: its edit, and its record, go.
    let mut raw = census();
    raw["properties"]["flow_install"]["properties"]["net_hosts"]["x-ck-layers"] =
        json!(["project"]);
    crate::panes::settings::state::take_schema(
        &mut state,
        "basal".into(),
        Ok(schema("basal", &raw, "second")),
    );
    let draft = &state.drafts[&key];
    assert_eq!(draft.change_at(LIST), None);
    assert!(draft.issues().is_empty());
    assert_eq!(draft.provenance, entry_rules::Provenance::default());

    // Back to the original schema: the saved list is shown, unjudged, and
    // a fresh removal keeps the surviving saved item exempt.
    crate::panes::settings::state::take_schema(
        &mut state,
        "basal".into(),
        Ok(schema("basal", &census(), "third")),
    );
    edit(&mut state, &key, ListEdit::Remove(1));
    reviewable(&state, &key, json!([BAD]));
}
