use serde_json::{Value, json};

use super::*;
use crate::panes::permissions::{Shown, View, Workers, view};
use crate::permission_sign::samples::{list_for, list_of, recorded};
use crate::wire::permissions::{InventoryRead, Permissions, inventory};

pub(super) fn row(id: &str) -> RowId {
    RowId {
        module: "plexus".into(),
        id: id.into(),
    }
}

pub(super) fn held(reply: &Value) -> Permissions {
    let mut held = Permissions::default();
    held.apply_read(inventory(reply));
    held
}

pub(super) fn read(reply: &Value) -> Inventory {
    match inventory(reply).unwrap().0 {
        InventoryRead::Full(inventory) => inventory,
        InventoryRead::Unchanged { .. } => panic!("a whole list"),
    }
}

/// The page's list over `reply`, marked for the computer `on`.
fn marked(reply: &Value, on: Option<&str>) -> List {
    let model = crate::model::Model::sample(0);
    let held = held(reply);
    let shown = Shown {
        alfonso: None,
        names: &crate::wire::health::ModuleNames::default(),
        computers: None,
        called: &Default::default(),
        connections: Default::default(),
        computer: None,
        zone: crate::clock::Zone::Utc,
    };
    let View::List(mut list) = view(&held, &model, shown, Workers::default(), None, 20_000) else {
        panic!("a list");
    };
    let page = Everywhere {
        computer: on.map(str::to_owned),
        services: [(
            row("mail-local"),
            "@cortexkit/plugin-google-gmail".to_owned(),
        )]
        .into(),
    };
    page.mark(&mut list, held.inventory.as_ref().unwrap(), None, true);
    *list
}

fn find<'a>(list: &'a List, id: &str) -> &'a Row {
    let mut rows = list.given.iter().flat_map(|group| &group.rows);
    rows.find(|one| one.id == row(id)).unwrap()
}

const NO_LINE: &str = "No Fonso may send email with Gmail to press@example.com.";

fn recorded_list(name: &str) -> Value {
    recorded("list", &format!("/{name}/reply"))
}

#[test]
fn the_recorded_list_shows_what_waits_what_is_a_no_and_what_it_stops() {
    let list = marked(&recorded_list("with_the_feature"), None);
    let waiting = find(&list, "mail-1-agent-cedar").standing.as_ref().unwrap();
    assert_eq!(
        *waiting,
        Standing::Waiting {
            line: "Needs your confirmation on this computer".into(),
            computers: "1 of 2 confirmed".into(),
            asks: true,
        }
    );
    assert_eq!(
        waiting.counted().as_deref(),
        Some("Needs your confirmation on this computer, 1 of 2 confirmed")
    );
    assert_eq!(find(&list, "no-2").standing, Some(Standing::No));
    assert_eq!(find(&list, "no-3").standing, Some(Standing::No));
    assert_eq!(Standing::No.counted(), None);
    assert_eq!(
        find(&list, "mail-local").standing,
        Some(Standing::Stopped {
            line: format!("Stopped by \u{201c}{NO_LINE}\u{201d}"),
            by: row("no-2"),
        })
    );
    assert_eq!(find(&list, "mail-local-2").standing, None);
    // One waiting row needs no line for several.
    assert_eq!(list.confirm, None);
    let everyone: Vec<(&str, bool)> = list
        .given
        .iter()
        .map(|group| (group.name.as_str(), group.everyone))
        .collect();
    assert!(everyone.contains(&("Every Fonso", true)));
    assert_eq!(everyone.iter().filter(|(_, all)| *all).count(), 1);
    let service = |id| find(&list, id).service.as_deref();
    assert_eq!(
        service("mail-local"),
        Some("@cortexkit/plugin-google-gmail")
    );
    assert_eq!(service("no-2"), None);
}

/// A "no" is lifted, never removed, and its computers are never a made-up
/// count: while Connected Devices doesn't answer, none of them is known.
#[test]
fn a_no_offers_no_removal_and_counts_only_computers_it_knows() {
    let summary = |name: &str, id: &str| {
        let list = marked(&recorded_list(name), None);
        let Some(SharedRow::Card(card)) = &find(&list, id).shared else {
            panic!("{id} is read completely")
        };
        assert_eq!(card.scopes, None, "{id}");
        assert!(find(&list, id).revoke.is_none());
        card.summary.clone()
    };
    assert_eq!(
        summary("with_the_feature", "no-2"),
        "2 of 3 computers confirmed"
    );
    assert_eq!(summary("with_the_feature", "no-3"), "2 computers");
    assert_eq!(
        summary("connected_devices_does_not_answer", "no-2"),
        "Its computers aren\u{2019}t known right now"
    );
}

#[test]
fn a_no_shows_its_own_sentence_and_without_one_what_its_row_covers() {
    let mut reply = recorded_list("with_the_feature");
    let shown = |reply: &Value| {
        let list = marked(reply, None);
        let no = find(&list, "no-2");
        (no.subject.clone(), no.scope.clone())
    };
    assert_eq!(shown(&reply), (NO_LINE.into(), String::new()));
    let line = |reply: &Value| match find(&marked(reply, None), "mail-local").standing.clone() {
        Some(Standing::Stopped { line, .. }) => Some(line),
        _ => None,
    };
    let no = reply["modules"][0]["grants"][3].as_object_mut().unwrap();
    no.remove("line").unwrap();
    let (subject, scope) = shown(&reply);
    assert_ne!(subject, NO_LINE);
    assert_eq!(scope, "Sending email to press@example.com");
    assert_eq!(
        line(&reply).as_deref(),
        Some("Stopped by a \u{201c}no\u{201d}: Sending email to press@example.com")
    );
    // Without the "no" in the list there is nothing to lead to.
    reply["modules"][0]["grants"]
        .as_array_mut()
        .unwrap()
        .remove(3);
    assert_eq!(line(&reply), None);
}

#[test]
fn an_older_approvals_list_is_marked_nowhere_but_where_it_says_stopped() {
    let list = marked(&recorded_list("without_the_feature"), None);
    assert_eq!(list.confirm, None);
    for id in ["mail-local-2", "no-2", "no-3"] {
        assert_eq!(find(&list, id).standing, None, "{id}");
        assert!(
            find(&list, id).revoke.is_some(),
            "{id} is removed as before"
        );
    }
}

/// `count` rows that wait, each with a record of its own.
pub(super) fn many(count: usize) -> Value {
    let one = list_for(&recorded("confirm", "/one_permission/prepare"));
    let one = &one["modules"][0]["grants"][0];
    let rows: Vec<Value> = (0..count)
        .map(|n| {
            let mut row = one.clone();
            row["id"] = format!("row {n}").into();
            row["fleet"]["record_digest"] = format!("{n:064x}").into();
            row["fleet"]["grant_id"] = format!("{n:032x}").into();
            row
        })
        .collect();
    list_of(&rows)
}

#[test]
fn more_than_one_waiting_row_gets_one_line_for_at_most_thirty_two() {
    assert_eq!(marked(&many(1), Some("studio")).confirm, None);
    let confirm = marked(&many(4), Some("studio")).confirm.unwrap();
    assert_eq!(
        confirm.line,
        "4 permissions need your confirmation on studio"
    );
    assert_eq!(confirm.button, "Confirm all\u{2026}");
    let confirm = marked(&many(40), Some("studio")).confirm.unwrap();
    assert_eq!(
        confirm.line,
        "40 permissions need your confirmation on studio"
    );
    assert_eq!(confirm.button, "Confirm the first 32\u{2026}");
    assert_eq!(confirm.rows.len(), 32);
}

/// A permission whose removal was asked for has nothing left to confirm.
#[test]
fn a_waiting_row_with_a_removal_offers_no_confirmation() {
    let mut reply = many(2);
    reply["modules"][0]["grants"][0]["revoke"] = json!({"scope": "this_computer"});
    let list = marked(&reply, None);
    let asks = |id: &str| match &find(&list, id).standing {
        Some(Standing::Waiting { asks, .. }) => *asks,
        other => panic!("{other:?}"),
    };
    assert!(!asks("row 0"));
    assert!(asks("row 1"));
    assert_eq!(list.confirm, None, "one is left to confirm");
}

/// A plugin and one of its tools that were given with a press on another
/// computer, which this one takes only after the check. Before it neither
/// counts, and after it neither says anything about it any more.
#[test]
fn a_plugin_and_a_tool_given_with_a_press_elsewhere_wait_and_then_count() {
    let page = |name: &str| crate::permission_sign::samples::plugins::page(name);
    fn rows(list: &List) -> Vec<&Row> {
        list.given.iter().flat_map(|group| &group.rows).collect()
    }
    let waiting = marked(&page("page-waiting"), None);
    let shown = rows(&waiting);
    let says = |rows: &[&Row]| -> Vec<(String, String)> {
        let rows = rows.iter();
        rows.map(|row| (row.subject.clone(), row.scope.clone()))
            .collect()
    };
    let words = [
        ("Mail".to_owned(), "Can use Mail.".to_owned()),
        (
            "Mail: Save note".to_owned(),
            "Cedar may use \u{201c}Mail\u{201d} for Save note".to_owned(),
        ),
    ];
    assert_eq!(says(&shown), words);
    for row in &shown {
        assert_eq!(
            row.standing,
            Some(Standing::Waiting {
                line: "Needs your confirmation on this computer".into(),
                computers: "1 of 2 confirmed".into(),
                asks: true,
            }),
            "{}",
            row.subject
        );
    }
    let all = waiting.confirm.as_ref().unwrap();
    assert_eq!(
        all.line,
        "2 permissions need your confirmation on this computer"
    );
    assert_eq!(all.rows.len(), 2);

    let confirmed = marked(&page("page-confirmed"), None);
    let shown = rows(&confirmed);
    assert_eq!(says(&shown), words);
    assert!(shown.iter().all(|row| row.standing.is_none()));
    assert_eq!(confirmed.confirm, None);
}
