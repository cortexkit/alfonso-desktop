use serde_json::Value;

use super::*;

const NOW: i64 = 1_800_000_000_000;
const EXPIRY: i64 = 1_800_000_600_000;

struct Row {
    raw: String,
    id: String,
}

impl Row {
    fn migration() -> Self {
        let fixture: Value =
            serde_json::from_str(fixture!("bot-grants-served-v1/cases.json")).unwrap();
        let row = &fixture["cases"][1]["paired_desktop_list"]["reply"]["result"]["records"][0];
        assert_eq!(row["expiresAtMs"], EXPIRY);
        Self {
            raw: row.to_string(),
            id: row["elicitationId"].as_str().unwrap().into(),
        }
    }

    fn variant(&self, id: &str, deadline: i64) -> Self {
        let mut row: Value = serde_json::from_str(&self.raw).unwrap();
        row["elicitationId"] = id.into();
        row["expiresAtMs"] = deadline.into();
        Self {
            raw: row.to_string(),
            id: id.into(),
        }
    }

    fn card(&self) -> Card {
        card_from_bytes(self.raw.as_bytes()).unwrap()
    }
}

fn page(rows: &[&str], more: bool) -> String {
    let continuation = if more {
        r#", "continuation":"next page""#
    } else {
        ""
    };
    format!(
        r#"{{"result":{{"records":[{}]{continuation}}}}}"#,
        rows.join(",")
    )
}

#[derive(Debug, PartialEq)]
struct Display {
    cards: BTreeMap<String, Card>,
    filings: BTreeMap<String, String>,
    lists: BTreeMap<String, super::super::super::Listed>,
    read: bool,
    failed: Option<String>,
    observed: BTreeMap<String, u64>,
    observation: u64,
}

struct Case {
    approvals: Approvals,
    routes: Routes,
    rules: Rules,
}

impl Case {
    fn new() -> Self {
        Self {
            approvals: Approvals::default(),
            routes: Routes::new(),
            rules: rules(),
        }
    }

    fn display(&mut self, cards: Vec<Card>) {
        self.approvals.apply_there(A, Update::All(cards));
    }

    fn shown(&self) -> Display {
        Display {
            cards: self.approvals.cards.clone(),
            filings: self.approvals.there.clone(),
            lists: self.approvals.elsewhere.clone(),
            read: self.approvals.read,
            failed: self.approvals.failed.clone(),
            observed: self.approvals.observed.clone(),
            observation: self.approvals.observation,
        }
    }

    fn begin(&self) -> (ReadStart, GrantListFlight) {
        let route = self.routes.paired(A).unwrap();
        self.approvals
            .begin_grant_list(&route, route.conn().unwrap(), &self.routes, &self.rules)
            .unwrap()
    }

    fn typed(&mut self, kind: ReadKind) -> ReadStart {
        let route = self.routes.paired(A).unwrap();
        self.approvals
            .begin_read(
                &route,
                route.conn().unwrap(),
                kind,
                &self.routes,
                &self.rules,
            )
            .unwrap()
    }

    fn apply_typed(&mut self, start: ReadStart, reply: ObservedRead) -> Option<bool> {
        let route = self.routes.paired(A).unwrap();
        self.approvals.apply_observed(
            &route,
            route.conn().unwrap(),
            start,
            reply,
            &self.routes,
            &self.rules,
        )
    }

    fn typed_list(&mut self, rows: &[&str]) {
        let start = self.typed(ReadKind::List);
        let reply = start.parse_list(&[page(rows, false).as_bytes()]).unwrap();
        assert!(self.apply_typed(start, reply).is_some());
    }

    fn typed_get(&mut self, row: &Row) {
        let start = self.typed(ReadKind::Get(row.id.clone()));
        let wrapped = format!(r#"{{"result":{}}}"#, row.raw);
        let reply = start.parse_get(Some(wrapped.as_bytes())).unwrap();
        assert!(reply.grant_get().is_some());
        assert!(self.apply_typed(start, reply).is_some());
    }

    fn settle(&mut self, start: ReadStart, reply: ObservedRead, now: i64) -> BTreeSet<String> {
        let route = self.routes.paired(A).unwrap();
        let shown = self.shown();
        let result =
            self.approvals
                .settle_grant_list(&route, start, reply, &self.routes, &self.rules, now);
        assert_eq!(
            self.shown(),
            shown,
            "settlement must not change ordinary display state"
        );
        result
    }

    fn complete(&mut self, start: ReadStart, rows: &[&str], now: i64) -> BTreeSet<String> {
        let reply = start.parse_list(&[page(rows, false).as_bytes()]).unwrap();
        self.settle(start, reply, now)
    }

    fn opening(&self, id: &str) -> Option<u64> {
        self.approvals
            .observed_grant(
                &self.routes.paired(A).unwrap(),
                id,
                &self.routes,
                &self.rules,
            )
            .map(|(_, opening)| opening)
    }

    fn eligible(&self, id: &str, now: i64) -> bool {
        self.approvals.grant_eligible(Some(A), id, now)
    }

    fn marker(&self, id: &str) -> GrantVisitMarker {
        self.approvals.grant_visit_marker(Some(A), id)
    }

    fn grant_route(&self) -> &GrantRoute {
        self.approvals.grant_observations.route(Some(A)).unwrap()
    }

    fn barriers(&self) -> (u64, u64, u64, Option<ReadRoute>) {
        let route = self.grant_route();
        (
            route.full_list,
            route.invalidated,
            route.list_failure,
            route.fresh.clone(),
        )
    }
}

#[test]
fn a_press_uses_only_its_own_current_cards_reading_in_a_paged_list() {
    let a = Row::migration();
    let b = a.variant("sibling", EXPIRY);
    let timed = |row: &Row, at| {
        let mut value: Value = serde_json::from_str(&row.raw).unwrap();
        value["servedAtMs"] = Value::from(at);
        value.to_string()
    };
    let mut case = Case::new();
    case.display(vec![a.card(), b.card()]);
    let mut list = ListEvidence::default();
    for (row, sent, served, more) in [(&a, 10, NOW, true), (&b, 70, NOW + 100, false)] {
        list.fold_page(
            page(&[&timed(row, served)], more).as_bytes(),
            ListPageMode::Auxiliary(Some(Tick::at(sent))),
            |_| panic!("a recorded row was skipped"),
        )
        .unwrap();
    }
    let (start, _) = case.begin();
    let reply = start.observed(ReadEvidence::List(list));
    assert_eq!(case.settle(start, reply, NOW).len(), 2);
    let at = |case: &Case, row: &Row| case.grant_route().entries[&row.id].time?.at(Tick::at(80));
    assert_eq!(at(&case, &a), Some(NOW + 70));
    assert_eq!(at(&case, &b), Some(NOW + 110));
    let opening = case.opening(&a.id).unwrap();
    let route = case.routes.paired(A).unwrap();
    assert!(
        case.approvals
            .grant_issued_at(&route, &a.id, opening, &case.routes, &case.rules)
            .is_some()
    );
    assert!(
        case.approvals
            .grant_issued_at(&route, &a.id, opening + 1, &case.routes, &case.rules)
            .is_none()
    );
    let old = case.typed(ReadKind::Get(a.id.clone()));
    let fresh = case.typed(ReadKind::Get(a.id.clone()));
    let body = format!(r#"{{"result":{}}}"#, timed(&a, NOW + 200));
    let read = fresh
        .parse_get_at(Some(body.as_bytes()), Some(Tick::at(75)))
        .unwrap();
    assert!(case.apply_typed(fresh, read).is_some());
    assert_eq!(at(&case, &a), Some(NOW + 205));
    let late = old
        .parse_get_at(Some(body.as_bytes()), Some(Tick::at(20)))
        .unwrap();
    assert!(case.apply_typed(old, late).is_none());
    assert_eq!(at(&case, &a), Some(NOW + 205));
    case.typed_get(&a);
    assert_eq!(at(&case, &a), None);
    assert_eq!(at(&case, &b), Some(NOW + 110));
    case.approvals.apply_there(A, Update::Removed(b.id.clone()));
    assert_eq!(at(&case, &b), None);
}

#[test]
fn a_complete_list_corroborates_exact_displayed_grants_and_their_identical_repeats() {
    let a = Row::migration();
    let b = a.variant("sibling", EXPIRY);
    let mut case = Case::new();
    case.display(vec![
        a.card(),
        b.card(),
        ordinary("missing"),
        ordinary("changed"),
    ]);
    assert!(case.eligible(&a.id, NOW) && case.eligible(&b.id, NOW));
    assert_eq!(case.opening(&a.id), None);
    let marker = case.marker(&a.id);
    let (start, flight) = case.begin();
    assert!(!case.grant_route().issued_read);
    assert!(
        case.approvals
            .can_join_grant_list(&flight.clone(), Some(A), &a.id)
    );
    assert!(case.approvals.can_join_grant_list(&flight, Some(A), &b.id));
    let first = page(
        &[
            &a.raw,
            r#"{"elicitationId":"changed","kind":"consent","state":"pending","options":[]}"#,
        ],
        true,
    );
    let last = page(
        &[
            &a.raw,
            &b.raw,
            r#"{"elicitationId":"new","kind":"consent","state":"pending","options":[]}"#,
        ],
        false,
    );
    let event = start.number;
    let reply = start
        .parse_list(&[first.as_bytes(), last.as_bytes()])
        .unwrap();
    assert_eq!(
        case.settle(start, reply, NOW),
        BTreeSet::from([a.id.clone(), b.id.clone()])
    );
    assert_eq!(case.grant_route().full_list, event);
    assert!(case.grant_route().fresh.is_some());
    assert_eq!(case.grant_route().entries.len(), 2);
    assert!(!case.approvals.can_join_grant_list(&flight, Some(A), &a.id));
    assert_eq!(case.approvals.grant_deadline_ms(A, &a.id), Some(EXPIRY));
    assert!(marker == case.marker(&a.id));
    let opening = case.opening(&a.id).unwrap();
    assert!(case.opening(&b.id).is_some());
    let (repeat, _) = case.begin();
    assert!(
        case.complete(repeat, &[&a.raw, &b.raw], NOW)
            .contains(&a.id)
    );
    assert_eq!(case.opening(&a.id), Some(opening));
    assert!(marker == case.marker(&a.id));
}

#[test]
fn exact_match_checks_raw_fingerprint_and_complete_card_equality() {
    let a = Row::migration();
    let mut case = Case::new();
    let mut changed_display = a.card();
    changed_display.title.push('!');
    assert!(changed_display.has_positive_grant_identity());
    assert_eq!(
        changed_display.grant_frame_fingerprint(),
        a.card().grant_frame_fingerprint()
    );
    case.display(vec![changed_display]);
    assert!(case.eligible(&a.id, NOW));
    let (start, _) = case.begin();
    assert!(case.complete(start, &[&a.raw], NOW).is_empty());

    case.display(vec![a.card()]);
    let different_bytes = a.raw.replacen('{', "{ ", 1);
    assert!(
        card_from_bytes(different_bytes.as_bytes())
            .unwrap()
            .has_positive_grant_identity()
    );
    let (start, _) = case.begin();
    assert!(case.complete(start, &[&different_bytes], NOW).is_empty());
}

#[test]
fn different_missing_conflicting_skipped_and_answered_rows_retire_only_the_displayed_grant() {
    let a = Row::migration();
    let b = a.variant("review", NOW + 1000);
    let longer = a.variant(&b.id, EXPIRY);
    let skipped = r#"{"elicitationId":"review","kind":"consent","state":"answered"}"#;
    let answered = longer.raw.replace(r#""pending""#, r#""answered""#);
    for (first, last, deadline) in [
        (vec![longer.raw.as_str()], vec![], EXPIRY),
        (vec![], vec![], NOW + 1000),
        (vec![b.raw.as_str()], vec![longer.raw.as_str()], EXPIRY),
        (vec![b.raw.as_str()], vec![skipped], NOW + 1000),
        (vec![answered.as_str()], vec![b.raw.as_str()], EXPIRY),
    ] {
        let mut case = Case::new();
        case.typed_list(&[&a.raw, &b.raw]);
        assert!(case.eligible(&a.id, NOW) && case.eligible(&b.id, NOW));
        let marker = case.marker(&b.id);
        let a_opening = case.opening(&a.id).unwrap();
        assert!(case.opening(&b.id).is_some());
        let (start, _) = case.begin();
        let event = start.number;
        let first = page(&first, true);
        let mut last = last;
        last.push(&a.raw);
        let last = page(&last, false);
        let reply = start
            .parse_list(&[first.as_bytes(), last.as_bytes()])
            .unwrap();
        assert_eq!(
            case.settle(start, reply, NOW),
            BTreeSet::from([a.id.clone()])
        );
        assert_eq!(case.opening(&a.id), Some(a_opening));
        assert_eq!(case.opening(&b.id), None);
        assert_eq!(case.approvals.cards.get(&b.id), Some(&b.card()));
        assert_eq!(entry(&case.approvals, Some(A), &b.id).event, event);
        assert_eq!(case.approvals.grant_deadline_ms(A, &b.id), Some(deadline));
        assert!(
            !case.eligible(&b.id, NOW + 1000),
            "retention is not eligibility"
        );
        assert!(marker != case.marker(&b.id));
    }
}

#[test]
fn a_grant_expiring_at_settlement_retires_while_a_still_eligible_sibling_is_corroborated() {
    let a = Row::migration();
    let b = a.variant("expiring", NOW + 1);
    let mut case = Case::new();
    case.typed_list(&[&b.raw]);
    let opened = case.opening(&b.id).unwrap();
    case.approvals
        .apply_there(A, Update::Changed(Box::new(a.card())));
    assert!(case.eligible(&a.id, NOW) && case.eligible(&b.id, NOW));
    assert_eq!(case.opening(&b.id), Some(opened));
    let marker = case.marker(&b.id);
    let (start, _) = case.begin();
    assert!(!case.eligible(&b.id, NOW + 1));
    assert_eq!(
        case.complete(start, &[&a.raw, &b.raw], NOW + 1),
        BTreeSet::from([a.id])
    );
    assert_eq!(case.opening(&b.id), None);
    assert!(marker != case.marker(&b.id));
    assert_eq!(case.approvals.grant_deadline_ms(A, &b.id), Some(NOW + 1));
}

#[test]
fn auxiliary_rows_do_not_create_entries_for_ids_not_displayed_as_grants() {
    let a = Row::migration();
    let absent = a.variant("absent", EXPIRY);
    let absent_conflict = a.variant("absent", NOW + 1);
    let held = a.variant("ordinary", EXPIRY);
    let held_conflict = a.variant("ordinary", NOW + 1);
    let unheld = a.variant("unheld", EXPIRY);
    let skipped = r#"{"elicitationId":"skipped","kind":"consent","state":"answered"}"#;
    let mut case = Case::new();
    case.display(vec![a.card(), ordinary("ordinary")]);
    assert!(case.eligible(&a.id, NOW));
    let (start, _) = case.begin();
    assert_eq!(
        case.complete(
            start,
            &[
                &a.raw,
                &absent.raw,
                &absent_conflict.raw,
                &held.raw,
                &held_conflict.raw,
                &unheld.raw,
                skipped
            ],
            NOW
        ),
        BTreeSet::from([a.id.clone()])
    );
    assert_eq!(
        case.grant_route().entries.keys().collect::<Vec<_>>(),
        vec![&a.id]
    );
    for id in ["absent", "ordinary", "unheld", "skipped"] {
        assert_eq!(case.approvals.grant_deadline_ms(A, id), None);
        assert_eq!(case.opening(id), None);
    }
}

#[test]
fn a_superseded_list_cannot_join_or_extend_deadlines_or_change_barriers() {
    let a = Row::migration();
    let b = a.variant("review", NOW + 1000);
    let extended = a.variant(&b.id, EXPIRY);
    let mut case = Case::new();
    case.display(vec![b.card()]);
    assert!(case.eligible(&b.id, NOW));
    let (old, flight) = case.begin();
    assert!(case.approvals.can_join_grant_list(&flight, Some(A), &b.id));
    case.typed_list(&[&b.raw]);
    assert!(
        !case
            .approvals
            .can_join_grant_list(&flight, Some(A), "no per-id event")
    );
    let opening = case.opening(&b.id).unwrap();
    let state = case.barriers();
    assert!(case.complete(old, &[&extended.raw], NOW).is_empty());
    assert!(case.barriers() == state);
    assert_eq!(case.opening(&b.id), Some(opening));
    assert_eq!(case.approvals.grant_deadline_ms(A, &b.id), Some(NOW + 1000));
}

#[test]
fn a_checked_watch_carrier_for_a_held_grant_keeps_its_longer_deadline_after_reversal_or_removal() {
    use crate::wire::consent::item;

    let a = Row::migration();
    let short = a.variant("review", NOW + 1000);
    let long = a.variant(&short.id, EXPIRY);
    for (facts, remove, full) in [
        (true, false, false),
        (true, true, true),
        (false, false, false),
    ] {
        let mut case = Case::new();
        case.typed_list(&[&short.raw]);
        assert!(case.eligible(&short.id, NOW));
        assert!(case.opening(&short.id).is_some());
        assert_eq!(
            case.approvals.grant_deadline_ms(A, &short.id),
            Some(NOW + 1000)
        );
        let submit = |approvals: &mut Approvals, row: &Row, full| {
            let event = if full {
                let mut list = ListEvidence::default();
                list.fold_page(
                    page(&[&row.raw], false).as_bytes(),
                    super::super::ListPageMode::Display,
                    |_| {},
                )
                .unwrap();
                WatchEvent::All(list)
            } else {
                let json = format!(r#"{{"type":"changed","card":{}}}"#, row.raw);
                item(json.as_bytes()).unwrap().advance(&mut None).unwrap()
            };
            approvals.apply_watch_event(Some(A), facts.then_some(A), event);
        };
        submit(&mut case.approvals, &long, full);
        assert!(case.opening(&short.id).is_none());
        submit(&mut case.approvals, &short, false);
        // The retained deadline controls earlier receipts, not eligibility.
        assert!(!case.eligible(&short.id, NOW + 1000));
        assert!(case.opening(&short.id).is_none());
        if remove {
            case.approvals.apply_watch_event(
                Some(A),
                Some(A),
                WatchEvent::Removed(short.id.clone()),
            );
            assert!(!case.approvals.cards.contains_key(&short.id));
        }
        assert_eq!(
            case.approvals.grant_deadline_ms(A, &short.id),
            Some(if facts { EXPIRY } else { NOW + 1000 }),
        );
    }
}

#[test]
fn list_failure_retires_only_old_observations_and_does_not_restore_freshness() {
    let a = Row::migration();
    let b = a.variant("review", NOW + 1000);
    let extended = a.variant(&b.id, EXPIRY);
    for (good_completion, superseded) in [(true, false), (false, false), (true, true)] {
        let mut case = Case::new();
        case.typed_list(&[&a.raw, &b.raw]);
        assert!(case.eligible(&a.id, NOW) && case.eligible(&b.id, NOW));
        case.approvals
            .apply_there(A, Update::Removed("no observation".into()));
        let unseen = case.marker("no observation");
        let older_get = case.typed(ReadKind::Get(a.id.clone()));
        let (old, flight) = case.begin();
        let event = old.number;
        if superseded {
            case.typed_list(&[&a.raw, &b.raw]);
        } else {
            case.typed_get(&b);
        }
        assert!(!case.approvals.can_join_grant_list(&flight, Some(A), &b.id));
        let b_opening = case.opening(&b.id).unwrap();
        let marker = case.marker(&b.id);
        let barriers = case.barriers();
        if good_completion && !superseded {
            assert_eq!(
                case.complete(old, &[&a.raw, &extended.raw], NOW),
                BTreeSet::from([a.id.clone()])
            );
            assert_eq!(case.grant_route().full_list, event);
        } else {
            let failed = old.list_failed("offline".into()).unwrap();
            assert!(case.settle(old, failed, NOW).is_empty());
            assert!(case.barriers() == barriers);
            if !superseded {
                assert_eq!(case.opening(&a.id), None);
                assert_eq!(entry(&case.approvals, Some(A), &a.id).event, event);
            }
        }
        assert_eq!(case.opening(&b.id), Some(b_opening));
        assert!(case.marker(&b.id) == marker);
        assert!(case.marker("no observation") == unseen);
        assert_eq!(case.approvals.grant_deadline_ms(A, &b.id), Some(NOW + 1000));
        let reply = older_get
            .parse_get(Some(format!(r#"{{"result":{}}}"#, a.raw).as_bytes()))
            .unwrap();
        assert_eq!(case.apply_typed(older_get, reply), None);
    }
}

#[test]
fn an_untrusted_page_raises_the_barriers_without_giving_an_older_typed_list_freshness() {
    let a = Row::migration();
    let b = a.variant("review", EXPIRY);
    for fresh in [false, true] {
        let mut case = Case::new();
        case.display(vec![a.card(), b.card()]);
        if fresh {
            case.typed_list(&[&a.raw, &b.raw]);
        } else {
            case.typed_get(&a);
        }
        assert!(case.eligible(&a.id, NOW) && case.eligible(&b.id, NOW));
        let older = case.typed(ReadKind::List);
        case.approvals
            .apply_there(A, Update::Removed("no observation".into()));
        let stale_get = case.typed(ReadKind::Get(a.id.clone()));
        let (start, flight) = case.begin();
        let event = start.number;
        let marker = case.marker(&b.id);
        let (full, _, _, was_fresh) = case.barriers();
        let well_enveloped = page(&[&a.raw], true);
        let with_untrusted_row = page(&["null", &b.raw], false);
        case.typed_get(&b);
        let b_event = entry(&case.approvals, Some(A), &b.id).event;
        let reply = start
            .parse_list(&[well_enveloped.as_bytes(), with_untrusted_row.as_bytes()])
            .unwrap();
        assert!(case.settle(start, reply, NOW).is_empty());
        assert!(case.barriers() == (full, event, event, was_fresh));
        assert!(marker != case.marker(&b.id));
        assert!(
            !case
                .approvals
                .can_join_grant_list(&flight, Some(A), "unused")
        );
        assert_eq!(case.opening(&a.id), None);
        assert_eq!(entry(&case.approvals, Some(A), &a.id).event, event);
        assert_eq!(
            entry(&case.approvals, Some(A), "no observation").event,
            event
        );
        assert_eq!(entry(&case.approvals, Some(A), &b.id).event, b_event);
        let reply = stale_get
            .parse_get(Some(format!(r#"{{"result":{}}}"#, a.raw).as_bytes()))
            .unwrap();
        assert_eq!(case.apply_typed(stale_get, reply), None);
        let reply = older
            .parse_list(&[page(&[&a.raw, &b.raw], false).as_bytes()])
            .unwrap();
        assert!(case.apply_typed(older, reply).is_some());
        case.typed_get(&b);
        assert_eq!(case.opening(&b.id).is_some(), fresh);
        assert_eq!(case.opening(&a.id), None);
    }
}

#[test]
fn a_typed_list_with_an_untrusted_row_cannot_establish_freshness_for_a_get() {
    let a = Row::migration();
    let mut case = Case::new();
    case.display(vec![a.card()]);
    assert!(case.eligible(&a.id, NOW));
    let old = case.typed(ReadKind::List);
    case.typed_list(&[&a.raw, "null"]);
    let route = case.grant_route();
    assert!(
        route.fresh.is_none(),
        "an untrusted list cannot make a route fresh"
    );
    assert_eq!(route.list_failure, route.invalidated);
    let reply = old
        .parse_list(&[page(&[&a.raw], false).as_bytes()])
        .unwrap();
    assert!(case.apply_typed(old, reply).is_some());
    case.typed_get(&a);
    assert_eq!(case.opening(&a.id), None);
}

#[test]
fn watch_retirement_rejects_an_old_flight_without_changing_existing_freshness() {
    let a = Row::migration();
    for fresh in [false, true] {
        let mut case = Case::new();
        case.display(vec![a.card()]);
        if fresh {
            case.typed_list(&[&a.raw]);
        }
        assert!(case.eligible(&a.id, NOW));
        let (old, _) = case.begin();
        case.approvals.invalidate_watch_item(Some(A), None);
        let barriers = case.barriers();
        case.typed_get(&a);
        let opening = case.opening(&a.id);
        assert_eq!(opening.is_some(), fresh);
        assert!(case.complete(old, &[&a.raw], NOW).is_empty());
        assert!(case.barriers() == barriers);
        assert_eq!(case.opening(&a.id), opening);
    }
}

#[test]
fn a_route_loss_needs_a_new_full_list_even_if_the_same_connection_returns() {
    let a = Row::migration();
    let mut case = Case::new();
    case.typed_list(&[&a.raw]);
    case.approvals
        .apply_there(B, Update::All(vec![grant("other route", 100)]));
    let other = case.approvals.grant_visit_marker(Some(B), "other route");
    assert!(case.eligible(&a.id, NOW));
    let marker = case.marker(&a.id);
    let opening = case.opening(&a.id).unwrap();
    let (old, _) = case.begin();
    let typed = case.typed(ReadKind::List);
    let shown = case.shown();
    case.approvals.retire_grant_route(Some(A));
    assert_eq!(case.shown(), shown);
    let route = case.grant_route();
    assert!(route.invalidated > typed.number);
    assert_eq!(route.list_failure, route.invalidated);
    assert!(route.fresh.is_none());
    assert!(marker != case.marker(&a.id));
    assert!(other == case.approvals.grant_visit_marker(Some(B), "other route"));
    assert!(case.complete(old, &[&a.raw], NOW).is_empty());
    let reply = typed
        .parse_list(&[page(&[&a.raw], false).as_bytes()])
        .unwrap();
    assert!(case.apply_typed(typed, reply).is_some());
    case.typed_get(&a);
    assert_eq!(case.opening(&a.id), None);
    let (new, _) = case.begin();
    assert_eq!(
        case.complete(new, &[&a.raw], NOW),
        BTreeSet::from([a.id.clone()])
    );
    assert!(case.opening(&a.id).unwrap() > opening);
}

#[test]
fn stale_completions_and_display_capable_reads_cannot_settle_as_grant_lists() {
    let a = Row::migration();
    for stale in [
        "unread",
        "failed",
        "owner",
        "reply",
        "connection",
        "pairing",
        "typed",
    ] {
        let mut case = Case::new();
        case.display(vec![a.card()]);
        assert!(case.eligible(&a.id, NOW));
        let start = if stale == "typed" {
            case.typed(ReadKind::List)
        } else {
            case.begin().0
        };
        let other_start = case.begin().0;
        let body = page(&[&a.raw], false);
        let reply = if stale == "reply" {
            &other_start
        } else {
            &start
        }
        .parse_list(&[body.as_bytes()])
        .unwrap();
        match stale {
            "unread" => case.approvals.elsewhere.get_mut(A).unwrap().read = false,
            "failed" => {
                case.approvals
                    .apply_there(A, Update::Failed("offline".into()));
            }
            "owner" => {
                case.approvals = Approvals::default();
                case.display(vec![a.card()]);
            }
            "connection" => {
                case.routes.paired.insert(A, conn(A));
            }
            "pairing" => case.rules.pair(pairing(A, 3)),
            _ => {}
        }
        let state = case.barriers();
        let marker = case.marker(&a.id);
        assert!(case.settle(start, reply, NOW).is_empty(), "{stale}");
        assert!(
            case.barriers() == state && marker == case.marker(&a.id),
            "{stale}"
        );
        assert_eq!(case.opening(&a.id), None);
        assert_eq!(case.approvals.grant_deadline_ms(A, &a.id), None);
    }
}

#[test]
fn auxiliary_begin_validates_the_connection_and_never_changes_issued_read() {
    let mut case = Case::new();
    let a = Row::migration();
    case.display(vec![a.card()]);
    let route = case.routes.paired(A).unwrap();
    assert!(
        case.approvals
            .begin_grant_list(&route, &conn(A), &case.routes, &case.rules)
            .is_none()
    );
    let (aux, _) = case.begin();
    assert!(!case.grant_route().issued_read);
    let reply = aux.parse_list(&[page(&[], false).as_bytes()]).unwrap();
    assert_eq!(case.apply_typed(aux, reply), None);
    assert!(case.approvals.cards.contains_key(&a.id));
    let typed = case.typed(ReadKind::List);
    let (aux, _) = case.begin();
    assert!(aux.number > typed.number);
    assert!(case.grant_route().issued_read);
}

#[test]
fn a_waiting_marker_changes_when_an_older_typed_read_replaces_the_display_before_first_proof() {
    let a = Row::migration();
    let replacement = a.variant(&a.id, NOW + 1000);
    for kind in [ReadKind::List, ReadKind::Get(a.id.clone())] {
        let mut case = Case::new();
        case.display(vec![a.card()]);
        assert!(case.eligible(&a.id, NOW));
        let old = case.typed(kind);
        let marker = case.marker(&a.id);
        let (waiting, _) = case.begin();
        assert_eq!(case.opening(&a.id), None);
        let reply = match old.kind {
            ReadKind::List => old
                .parse_list(&[page(&[&replacement.raw], false).as_bytes()])
                .unwrap(),
            ReadKind::Get(_) => old
                .parse_get(Some(
                    format!(r#"{{"result":{}}}"#, replacement.raw).as_bytes(),
                ))
                .unwrap(),
        };
        assert_eq!(case.apply_typed(old, reply), Some(true));
        assert!(
            marker != case.marker(&a.id),
            "typed replacement must retire a marker captured before first proof"
        );
        assert!(entry(&case.approvals, Some(A), &a.id).retirement > waiting.number);
        case.typed_list(&[&a.raw]);
        let restored = case.marker(&a.id);
        assert!(marker != restored);
        case.typed_get(&a);
        assert!(restored == case.marker(&a.id));
    }
}

#[test]
fn visit_markers_use_identity_and_retirement_not_clock_or_opening_numbers() {
    use std::sync::atomic::Ordering;

    let a = Row::migration();
    let mut case = Case::new();
    let absent = case.marker(&a.id);
    assert!(absent != case.approvals.grant_visit_marker(None, &a.id));
    assert!(absent != case.marker("different id"));
    assert!(absent != Case::new().marker(&a.id));
    case.display(vec![a.card()]);
    let old = case.typed(ReadKind::List);
    let origin = &case.approvals.grant_observations.origin;
    let clock_before_marker = origin.load(Ordering::Relaxed);
    let marker = case.marker(&a.id);
    assert_eq!(origin.load(Ordering::Relaxed), clock_before_marker);
    case.approvals.grant_clock().stamp();
    assert!(marker == case.marker(&a.id));
    let reply = old
        .parse_list(&[page(&[&a.raw], false).as_bytes()])
        .unwrap();
    assert_eq!(case.apply_typed(old, reply), Some(false));
    assert!(case.opening(&a.id).is_some());
    assert!(marker == case.marker(&a.id));

    case.approvals.invalidate_watch_item(Some(A), Some(&a.id));
    let retired = case.marker(&a.id);
    assert!(retired != marker);
    case.typed_get(&a);
    assert!(retired == case.marker(&a.id));
    assert!(case.opening(&a.id).is_some());

    let original_local_filing = case.approvals.grant_visit_marker(None, &a.id);
    let local =
        ReadRoute::selected(&case.routes.here().unwrap(), &case.routes, &case.rules).unwrap();
    let get = case
        .approvals
        .begin_on(local.clone(), ReadKind::Get(a.id.clone()));
    let reply = get
        .parse_get(Some(format!(r#"{{"result":{}}}"#, a.raw).as_bytes()))
        .unwrap();
    assert_eq!(
        case.approvals.apply_on_observed(local, get, reply),
        Some(true)
    );
    assert_eq!(case.approvals.computer_of(&a.id), None);
    assert!(retired != case.marker(&a.id));
    assert!(original_local_filing != case.approvals.grant_visit_marker(None, &a.id));
}
