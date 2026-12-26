//! The lists are made up in the shape agreed with the service, from its
//! recorded rows: no recording gives a last read yet.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::super::recorded::{self, row};
use super::super::*;
use super::*;
use crate::wire::permissions::{self, Scoped, revoke_params, scoped_revoke_params};

/// 20 December 2026, 18:05 UTC.
const READ_AT: i64 = 1_797_789_900_000;
const HOUR: i64 = 3_600_000;
const VAULT: &str = "claustrum";

/// The recorded list whose rows `cerebellum` gives.
fn answered() -> Value {
    let list: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/permissions-v1/list-all-unreachable.json"
    ))
    .unwrap();
    let mut reply = list["reply"].clone();
    reply["modules"].as_array_mut().unwrap().pop();
    reply
}

/// That list with its module out of reach, giving `last_read`.
fn away(last_read: Option<Value>) -> Value {
    let mut reply = answered();
    let rows = reply["modules"][0]["grants"].take();
    let mut entry = json!({"module": "cerebellum", "status": "unreachable"});
    if let Some(grants) = last_read {
        let grants = if grants.is_null() { rows } else { grants };
        entry["last_read"] = json!({"read_at_ms": READ_AT, "grants": grants});
    }
    reply["modules"][0] = entry;
    reply["version"] = "away".into();
    reply
}

/// The recorded shared row, from a module that answered or from the last
/// read of one that can't be reached.
fn shared(grant: Value, reachable: bool) -> Value {
    if reachable {
        return recorded::listing(vec![grant], "answered");
    }
    json!({"version": "away", "modules": [{
        "module": "plexus", "status": "unreachable",
        "last_read": {"read_at_ms": READ_AT, "grants": [grant]},
    }]})
}

fn list(held: &Permissions, removals: &Removals, alfonso: Option<&str>, open: bool) -> List {
    let names = ModuleNames::default();
    let shown = Shown {
        alfonso,
        names: &names,
        computers: None,
        called: &Default::default(),
        connections: Connections::default(),
        computer: None,
        zone: Zone::Utc,
    };
    let workers = Workers { open };
    match view_of(
        held,
        removals,
        &Model::sample(0),
        shown,
        workers,
        None,
        READ_AT,
    ) {
        View::List(list) => *list,
        _ => panic!("the list is held"),
    }
}

/// A group's name, and each row's subject, scope, detail and Revoke.
type Said = Vec<(String, Vec<(String, String, String, bool)>)>;

fn said(list: &List) -> Said {
    let workers = list.workers.iter().flat_map(|section| &section.groups);
    list.given
        .iter()
        .chain(workers)
        .map(|group| {
            let rows = group.rows.iter().map(|row| {
                (
                    row.subject.clone(),
                    row.scope.clone(),
                    row.detail.clone(),
                    row.revoke.is_some(),
                )
            });
            (group.name.clone(), rows.collect())
        })
        .collect()
}

/// The line for a module out of reach whose last read gives `rows`, on the
/// page about `alfonso` or on the whole page.
fn line_of(
    rows: Option<Value>,
    alfonso: Option<&str>,
    computer: Option<&str>,
    bare: bool,
    now: i64,
) -> Option<String> {
    let mut entry = json!({"module": VAULT, "status": "unreachable"});
    if let Some(rows) = rows {
        entry["last_read"] = json!({"read_at_ms": READ_AT, "grants": rows});
    }
    let inventory = recorded::whole(&json!({"version": "v", "modules": [entry]}));
    let names = ModuleNames::default();
    let shown = Shown {
        alfonso,
        names: &names,
        computers: None,
        called: &Default::default(),
        connections: Connections::default(),
        computer,
        zone: Zone::Utc,
    };
    missing_line(&inventory.missing[0], &inventory, bare, now, &shown)
}

/// One permission from the module, held by the Fonso `agent`.
fn key_of(agent: &str) -> Value {
    json!([{"id": "k", "module": VAULT, "holder": {"kind": "agent", "agent_id": agent}}])
}

#[test]
fn the_line_names_the_time_of_the_read_and_its_day_when_that_is_not_today() {
    const AWAY: &str = "Credential Vault can\u{2019}t be reached right now.";
    for (after, words, first) in [
        (0, "at 18:05", "At 18:05"),
        (5, "at 18:05", "At 18:05"),
        (6, "yesterday at 18:05", "Yesterday at 18:05"),
        (29, "yesterday at 18:05", "Yesterday at 18:05"),
        (30, "on 20 December at 18:05", "On 20 December at 18:05"),
        (
            24 * 20,
            "on 20 December 2026 at 18:05",
            "On 20 December 2026 at 18:05",
        ),
    ] {
        let now = READ_AT + after * HOUR;
        assert_eq!(
            line_of(Some(key_of("ada")), None, None, false, now),
            Some(format!(
                "{AWAY} These are its permissions as read {words}. What you revoke now takes \
                 effect when it\u{2019}s back."
            ))
        );
        assert_eq!(
            line_of(Some(json!([])), None, None, true, now),
            Some(format!(
                "{AWAY} It had no permissions when it was read {words}."
            ))
        );
        assert_eq!(
            line_of(Some(key_of("ada")), Some("mika"), None, true, now),
            Some(format!(
                "{AWAY} {first} it had no permissions for this Fonso."
            ))
        );
    }
    let on = line_of(Some(key_of("ada")), None, Some("Studio"), false, READ_AT).unwrap();
    assert!(on.starts_with("Credential Vault can\u{2019}t be reached on Studio right now. These"));
    assert_eq!(
        line_of(None, Some("ada"), Some("Studio"), false, READ_AT).as_deref(),
        Some("Credential Vault couldn\u{2019}t be read, so its permissions aren\u{2019}t shown."),
        "a module that gives no last read keeps its line everywhere"
    );
}

/// One Fonso's page names the module only over a row of it, or to fill a
/// page that would show nothing.
#[test]
fn a_fonsos_page_names_the_module_only_where_that_says_something() {
    let line = |rows, alfonso, bare| line_of(Some(rows), Some(alfonso), None, bare, READ_AT);
    let own = line(key_of("ada"), "ada", false).unwrap();
    assert!(own.contains("These are its permissions as read at 18:05."));
    assert_eq!(line(key_of("ada"), "mika", false), None);
    assert_eq!(line(json!([]), "mika", false), None);
    assert!(line(json!([]), "mika", true).is_some());

    // On the page itself: nothing of this Fonso's anywhere, then a row of
    // its own from a module that answered.
    let removals = Removals::default();
    let mut reply = away(Some(Value::Null));
    let bare = list(
        &recorded::held(&reply),
        &removals,
        Some("agent-other"),
        true,
    );
    assert_eq!(
        bare.missing,
        [
            "Browser and Computer Use can\u{2019}t be reached right now. At 18:05 it had no \
             permissions for this Fonso."
        ]
    );
    assert!(bare.empty.is_none(), "the line stands in its place");
    reply["modules"].as_array_mut().unwrap().push(json!({
        "module": VAULT, "status": "ok",
        "grants": key_of("agent-other"),
    }));
    let other = list(
        &recorded::held(&reply),
        &removals,
        Some("agent-other"),
        true,
    );
    assert_eq!((other.count.as_str(), other.missing.len()), ("1", 0));
}

/// The page reads the same with its module out of reach as with it there,
/// but for the one line: the rows, their order, their buttons, the counts,
/// one Fonso's own page, the workers' section and the arrow keys.
#[test]
fn the_rows_stay_in_their_places_under_every_filter() {
    let removals = Removals::default();
    let before = recorded::held(&answered());
    let mut held = recorded::held(&answered());
    held.begin_read();
    held.apply_read(permissions::inventory(&away(Some(Value::Null))));
    for alfonso in [None, Some("agent-alf"), Some("agent-other")] {
        for open in [false, true] {
            let was = list(&before, &removals, alfonso, open);
            let now = list(&held, &removals, alfonso, open);
            assert_eq!(said(&now), said(&was), "{alfonso:?}, open {open}");
            assert_eq!(now.count, was.count);
            assert_eq!(
                now.workers.map(|section| section.heading),
                was.workers.map(|section| section.heading)
            );
            assert_eq!((was.missing.len(), now.missing.len()), (0, 1));
            let workers = Workers { open };
            for by in [1, isize::MAX] {
                assert_eq!(
                    step(&held, alfonso, workers, None, by),
                    step(&before, alfonso, workers, None, by)
                );
            }
            for at in 0..6 {
                assert_eq!(
                    picked(&held, alfonso, workers, Some(at)),
                    picked(&before, alfonso, workers, Some(at))
                );
            }
        }
    }
    // One Fonso's rows are there to compare, and another holds none.
    let rows = |alfonso| said(&list(&held, &removals, alfonso, true)).len();
    assert_eq!((rows(Some("agent-alf")), rows(Some("agent-other"))), (2, 0));

    held.apply_read(Err("no answer".into()));
    assert_eq!(
        said(&list(&held, &removals, None, true)),
        said(&list(&before, &removals, None, true)),
        "a list that couldn't be read changes nothing"
    );
    held.apply_read(permissions::inventory(&away(None)));
    let bare = list(&held, &removals, None, true);
    assert_eq!((said(&bare).len(), bare.missing.len()), (0, 1));
    held.apply_read(permissions::inventory(&answered()));
    assert!(list(&held, &removals, None, true).missing.is_empty());
}

/// An ordinary row of a module out of reach is revoked as any other, with
/// the same operation and request, and only once while its removal waits.
#[test]
fn an_ordinary_row_is_revoked_as_any_other_and_then_waits() {
    let before = recorded::held(&answered());
    let mut held = recorded::held(&away(Some(Value::Null)));
    let there = picked(&before, None, Workers::default(), Some(0)).unwrap();
    let row = picked(&held, None, Workers::default(), Some(0)).unwrap();
    assert!(revocable(&held, &row));
    assert_eq!(revoke_operation(&row), revoke_operation(&there));
    assert_eq!(revoke_params(&row), revoke_params(&there));
    held.revoked(&row, Revoke::Sending, None);
    assert!(!revocable(&held, &row));
    held.revoked(&row, Revoke::Pending(None), None);
    for _ in 0..2 {
        held.begin_read();
        held.apply_read(permissions::inventory(&away(Some(Value::Null))));
        assert!(!revocable(&held, &row));
        let list = list(&held, &Removals::default(), None, false);
        let first = &list.given[0].rows[0];
        assert_eq!(first.status.as_deref(), Some("Revoke pending"));
        assert_eq!(first.unchecked, None, "it says so instead");
        assert!(first.revoke.is_none());
        assert_eq!(held.saved.len(), 1);
        assert!(list.saved.is_empty(), "the line over the rows says it");
    }
}

/// A shared row from a last read offers its review with the same words and
/// the same request as when its module was there, and the review of a row
/// doesn't change under the person when its module goes out of reach.
#[test]
fn a_shared_row_can_be_reviewed_and_removed() {
    let removals = Removals::default();
    let there = recorded::held(&shared(row("applied"), true));
    let held = recorded::held(&shared(row("applied"), false));
    let grant = picked(&held, None, Workers::default(), Some(0)).unwrap();
    assert_eq!(grant, recorded::first(&there));
    let model = Model::sample(0);
    for scope in [RemovalScope::AllComputers, RemovalScope::ThisComputer] {
        let review = review_of(
            &held,
            &removals,
            &model,
            &Default::default(),
            &grant,
            scope,
            true,
        )
        .expect("a review");
        assert_eq!(
            Some(&review),
            review_of(
                &there,
                &removals,
                &model,
                &Default::default(),
                &grant,
                scope,
                true
            )
            .as_ref()
        );
        assert!(review.operation().is_some());
        assert_eq!(
            scoped_revoke_params(&grant.identity().unwrap(), scope),
            scoped_revoke_params(&recorded::first(&there).identity().unwrap(), scope)
        );
    }
    let mut failed = held;
    failed.apply_read(Err("no answer".into()));
    assert_eq!(scopes(&failed, &removals, &grant, true), None, "as any row");
}

/// The record of shared removals comes out of the same lists the same with
/// and without a last read, whatever that read says of the row: here that
/// it is untouched, that its removal is complete, and that it failed.
#[test]
fn the_record_of_shared_removals_takes_a_last_read_for_nothing() {
    let applied = recorded::whole(&shared(row("applied"), true));
    let grant = applied.grants[0].clone();
    let id = grant.identity().unwrap();
    let both: BTreeSet<String> = ["a", "b"].map(recorded::machine).into();
    let bare = recorded::whole(&json!({"version": "away",
        "modules": [{"module": "plexus", "status": "unreachable"}]}));
    let mut failed = row("applied");
    failed["revoke"] = json!({"scope": "all_computers", "failed": {"code": "not_found"}});
    for (says, row) in [
        ("untouched", row("applied")),
        ("removed", row("removal-applied")),
        ("failed", failed),
    ] {
        let kept = recorded::whole(&shared(row, false));
        assert_eq!(
            kept.shown().next().and_then(Grant::identity),
            Some(id.clone())
        );
        for outcome in [Scoped::Accepted(None), Scoped::Unknown] {
            let mut records = [Removals::default(), Removals::default()];
            for (removals, away) in records.iter_mut().zip([&bare, &kept]) {
                removals.read(&applied, 1);
                removals.press(&grant, RemovalScope::AllComputers, both.clone());
                removals.read(away, 2);
                removals.answer(&id, outcome.clone(), 2);
                for sequence in 3..5 {
                    removals.read(away, sequence);
                }
            }
            let facts = records.each_ref().map(|removals| {
                (
                    removals.unresolved(&id),
                    removals.blocks(&id),
                    removals.completed(&id).cloned(),
                    removals.failed(&id),
                    removals.local_of(&id).is_some(),
                )
            });
            assert_eq!(facts[0], facts[1], "{says}, {outcome:?}");
            assert_eq!(
                facts[0],
                (true, true, None, false, false),
                "it waits for the module"
            );
            // The same list settles both the same way.
            for removals in &mut records {
                removals.read(&recorded::whole(&recorded::reply("removal-applied")), 5);
            }
            for removals in &records {
                assert!(!removals.unresolved(&id));
                assert_eq!(removals.completed(&id), Some(&both));
            }
        }
    }
}

/// While a shared removal waits for a module out of reach, its row says so
/// itself and no notice repeats it. Without a last read the notice does, as
/// ever.
#[test]
fn a_waiting_shared_removal_is_named_once_on_the_page() {
    let held = recorded::held(&shared(row("applied"), false));
    let bare = recorded::held(&json!({"version": "away",
        "modules": [{"module": "plexus", "status": "unreachable"}]}));
    let grant = picked(&held, None, Workers::default(), Some(0)).unwrap();
    let id = grant.identity().unwrap();
    let both: BTreeSet<String> = ["a", "b"].map(recorded::machine).into();
    for (outcome, message) in [
        (Scoped::Accepted(None), REVOKE_PENDING),
        (Scoped::Unknown, NOT_CONFIRMED),
    ] {
        let mut removals = Removals::default();
        removals.press(&grant, RemovalScope::AllComputers, both.clone());
        removals.answer(&id, outcome, 1);
        removals.read(held.inventory.as_ref().unwrap(), 2);
        let page = list(&held, &removals, None, false);
        assert!(page.given.iter().all(|group| group.notices.is_empty()));
        let Some(SharedRow::Card(card)) = &page.given[0].rows[0].shared else {
            panic!("the row shows its card");
        };
        assert_eq!(card.summary, "Revoke pending");
        assert_eq!(page.given[0].rows[0].unchecked, None);
        assert_eq!(card.message, Some(message));
        assert_eq!(card.scopes, None, "nothing removes it twice");

        // Its sentence gone with a list that gave no rows, the card says
        // what the notice did.
        removals.read(bare.inventory.as_ref().unwrap(), 3);
        let notices = |held| {
            let page = list(held, &removals, None, false);
            page.given.iter().map(|group| group.notices.len()).sum()
        };
        let (gone, kept): (usize, usize) = (notices(&bare), notices(&held));
        assert_eq!((gone, kept), (1, 0));
        let page = list(&held, &removals, None, false);
        let Some(SharedRow::Card(card)) = &page.given[0].rows[0].shared else {
            panic!("the row shows its card");
        };
        assert_eq!(card.message, Some(NOT_CONFIRMED));
    }
}

/// Each row from a last read says since when it wasn't checked, whatever a
/// refused revoke of it said, until a revoke of it may go through. A row
/// its module gave now never does.
#[test]
fn a_row_from_a_last_read_says_since_when_it_was_not_checked() {
    let marks = |held: &Permissions, removals: &Removals, after: i64| {
        let names = ModuleNames::default();
        let shown = Shown {
            alfonso: None,
            names: &names,
            computers: None,
            called: &Default::default(),
            connections: Connections::default(),
            computer: None,
            zone: Zone::Utc,
        };
        let workers = Workers { open: true };
        let model = Model::sample(0);
        let now = READ_AT + after * HOUR;
        let View::List(list) = view_of(held, removals, &model, shown, workers, None, now) else {
            panic!("the list is held");
        };
        let workers = list.workers.into_iter().flat_map(|section| section.groups);
        list.given
            .into_iter()
            .chain(workers)
            .flat_map(|group| group.rows)
            .map(|row| row.unchecked)
            .collect::<Vec<_>>()
    };
    let removals = Removals::default();
    let mut held = recorded::held(&away(Some(Value::Null)));
    for (after, words) in [
        (0, "Not checked since 18:05"),
        (6, "Not checked since yesterday at 18:05"),
        (30, "Not checked since 20 December at 18:05"),
    ] {
        let words = Some(words.to_owned());
        assert_eq!(marks(&held, &removals, after), vec![words; 5]);
    }
    let there = recorded::held(&answered());
    assert_eq!(marks(&there, &removals, 0), vec![None::<String>; 5]);

    let row = picked(&held, None, Workers::default(), Some(0)).unwrap();
    for (outcome, marked) in [
        (Revoke::Unknown, true),
        (Revoke::CheckNotCompleted, true),
        (Revoke::Refused("No.".into()), true),
        (Revoke::Sending, false),
        (Revoke::Revoked, false),
        (Revoke::Pending(None), false),
    ] {
        held.revoked(&row, outcome.clone(), None);
        let marks = marks(&held, &removals, 0);
        assert_eq!(marks[0].is_some(), marked, "{outcome:?}");
        assert!(marks[1..].iter().all(Option::is_some));
    }
    let shared = recorded::held(&shared(recorded::row("applied"), false));
    assert_eq!(
        marks(&shared, &removals, 0),
        [Some("Not checked since 18:05".to_owned())]
    );
}
