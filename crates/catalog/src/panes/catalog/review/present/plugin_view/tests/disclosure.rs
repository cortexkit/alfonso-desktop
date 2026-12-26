use super::*;

fn review_rows(rows: Value) -> Reviewed {
    let mut sample = fact(ACTION_ROWS);
    sample["update"]["rows"] = rows;
    review_with(sample, |_| {})
}

fn changed() -> Value {
    let side = json!({"risk":"read", "ask_first":false, "targets":[], "title":"Find messages"});
    json!({"label":"search_messages", "change":"changed", "before":side, "after":side})
}

fn held(review: &Reviewed) {
    assert!(review.approval().is_none());
    assert!(!review.assessment().approvable());
    assert_eq!(unchecked_said(review), ["callout"]);
}

#[test]
fn a_change_with_identical_sides_needs_a_reason_even_beside_a_valid_row() {
    let added = fact(ACTION_ROWS)["update"]["rows"][2].clone();
    held(&review_rows(json!([added, changed()])));
    held(&review_rows(json!([])));
}

#[test]
fn show_shared_facts_once_then_every_reason() {
    let mut row = changed();
    row["also_changed"] = json!(["inputs", "wording"]);
    let reviewed = review_rows(json!([row]));
    assert!(reviewed.approval().is_some());
    let view = view(&reviewed);
    assert_eq!(view.fonso_access, Some(FONSOS_NEED_ACCESS));
    assert_eq!(
        view.groups[0].rows[0].lines,
        [
            "Only reads · Doesn\u{2019}t ask first",
            "Input requirements changed.",
            "Approval wording changed.",
        ]
    );
}

#[test]
fn email_replaces_the_generic_ask_flag_but_not_blocking_reasons_or_risk() {
    let mut row = changed();
    let mut before = json!({"risk":"destructive", "ask_first":true, "targets":[]});
    row["before"] = before.clone();
    row["before"]["unavailable"] = json!(true);
    row["before"]["returns_credentials"] = json!(true);
    for member in ["email_send", "limited_inputs"] {
        before[member] = json!(true);
    }
    row["after"] = before;
    row["also_changed"] = json!(["preview"]);
    let reviewed = review_rows(json!([row]));
    assert!(reviewed.approval().is_some());
    assert_eq!(
        view(&reviewed).groups[0].rows[0].lines,
        [
            "Before: Can delete or overwrite things · Asks first · Blocked",
            "Not available in this version.",
            "Blocked because it can return credentials.",
            "After: Can delete or overwrite things",
            "Sends email. The Fonso asks on a card, unless you allowed the address before.",
            "The plugin sets or limits some inputs.",
            "Approval preview changed.",
        ]
    );
}

#[test]
fn a_changed_title_names_the_action_and_the_earlier_one_stands_with_what_it_did() {
    let mut row = changed();
    row["after"]["title"] = json!("Search inbox");
    let reviewed = review_rows(json!([row]));
    assert!(reviewed.approval().is_some());
    let view = view(&reviewed);
    let changed = &view.groups[0].rows[0];
    assert_eq!(changed.title, "Search inbox");
    assert_eq!(changed.exact.as_deref(), Some("search_messages"));
    assert_eq!(
        changed.lines,
        [
            "Before: Find messages · Only reads · Doesn\u{2019}t ask first",
            "After: Only reads · Doesn\u{2019}t ask first"
        ]
    );
}

#[test]
fn unsupported_flags_and_misplaced_or_unknown_reasons_hold_the_whole_review() {
    for bad in [json!(false), json!(null), json!(1), json!("true")] {
        for flag in [
            "email_send",
            "unavailable",
            "returns_credentials",
            "limited_inputs",
        ] {
            let mut row = changed();
            row["after"][flag] = bad.clone();
            row["also_changed"] = json!(["inputs"]);
            held(&review_rows(json!([row])));
        }
    }
    for bad in [
        json!(null),
        json!([]),
        json!(["new_rule"]),
        json!([{"inputs": null}]),
        json!(["inputs", "inputs"]),
        json!(["wording", "inputs"]),
    ] {
        let mut row = changed();
        row["after"]["risk"] = json!("write");
        row["also_changed"] = bad;
        held(&review_rows(json!([row])));
    }
    for mut row in [
        fact(ACTION_ROWS)["update"]["rows"][0].clone(),
        fact(ACTION_ROWS)["update"]["rows"][2].clone(),
        fact(fixture!("plugin-review-v2/update-url.json"))["update"]["rows"][0].clone(),
    ] {
        row["also_changed"] = json!(["inputs"]);
        held(&review_rows(json!([row])));
    }
}

#[test]
fn mail_sends_need_a_check_and_never_use_generic_targets() {
    for (risk, asks, targets) in [
        ("read", true, json!([])),
        ("write", false, json!([])),
        ("write", true, json!(["email"])),
        ("write", true, json!(["web.host"])),
    ] {
        let mut row = changed();
        row["after"] = json!({"risk":risk, "ask_first":asks, "targets":targets, "email_send":true});
        held(&review_rows(json!([row])));
    }
    let mut row = changed();
    row["after"] = json!({"risk":"write", "ask_first":true, "targets":[], "email_send":true, "unavailable":true});
    held(&review_rows(json!([row])));
}

#[test]
fn a_new_sign_in_method_names_the_unchanged_service_once() {
    let mut sample = fact(SIGN_IN_CHANGED);
    sample["update"]["rows"][0]["before"] = sample["update"]["rows"][0]["after"].clone();
    let reviewed = review_with(sample, |_| {});
    assert!(reviewed.approval().is_some());
    let card = view(&reviewed);
    assert_eq!(card.fonso_access, Some(FONSOS_NEED_ACCESS));
    let lines = shown(&card);
    assert!(lines.contains(&format!("Sign-in: {BOUND}\nSign-in method changed.")));
    assert!(
        !lines
            .iter()
            .any(|l| l.starts_with("Sign-in before:") || l.starts_with("Sign-in after:"))
    );
}

#[test]
fn a_checked_scope_change_discloses_access_before_approval() {
    let reviewed = review_of(WIDENED);
    let view = view(&reviewed);
    assert_eq!(view.card.access, Some(PluginAccess::Changes(vec![])));
    assert_eq!(view.groups[0].caption, ACCESS_CHANGES);
    assert_eq!(view.fonso_access, Some(FONSOS_NEED_ACCESS));
    assert!(reviewed.approval().is_some());
}

#[test]
fn without_a_connection_there_is_no_service_access_to_remove() {
    let mut sample = fact(ACTION_ROWS);
    sample["connector"] = Value::Null;
    sample["update"]["rows"] = json!([]);
    held(&review_with(sample.clone(), |_| {}));
    sample["update"]["keeps_access"] = json!(true);
    let reviewed = review_with(sample, |_| {});
    assert_eq!(view(&reviewed).card.access, Some(PluginAccess::Kept));
    assert_eq!(view(&reviewed).fonso_access, None);
    assert!(reviewed.approval().is_some());
}
